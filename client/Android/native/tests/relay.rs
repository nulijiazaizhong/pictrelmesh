// Compile the same session with its private test-only TLS connector.
#[path = "cases/paths.rs"]
mod paths;
#[path = "../src/pull.rs"]
mod pull;
#[path = "../src/session.rs"]
mod session;

use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{SinkExt, StreamExt};
use mesh_protocol::media::{self, MediaCipher};
use rustls::{ClientConfig, RootCertStore, ServerConfig};
use session::{Command, Event};
use sodiumoxide::crypto::kx;
use std::{sync::Arc, time::Duration};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::mpsc,
    task::JoinHandle,
    time::timeout,
};
use tokio_rustls::{server::TlsStream, TlsAcceptor};
use tokio_tungstenite::{
    accept_hdr_async,
    tungstenite::{
        handshake::server::{Request, Response},
        Message,
    },
    Connector, WebSocketStream,
};

const WAIT: Duration = Duration::from_secs(3);
const SESSION: [u8; 24] = [7; 24];
const KEY: &[u8] = &[
    0, 0, 0, 1, 0x67, 66, 0, 30, 0, 0, 1, 0x68, 1, 0, 0, 1, 0x65, 1,
];
const DELTA: &[u8] = &[0, 0, 1, 0x41, 2];

#[tokio::test(start_paused = true)]
async fn window_expires_old_latency_without_reacting_to_one_spike() -> Result<()> {
    let mut p = pull::Pull::new();
    for sample in 0..=8 {
        let ping = p.ping();
        tokio::time::advance(Duration::from_millis(if sample == 0 { 5 } else { 100 })).await;
        p.receive(ping.to_vec())?;
        if sample == 1 {
            assert!(p.request(true).is_some() && p.request(true).is_some());
            assert!(p.request(true).is_none());
            p.reset()?;
        }
    }
    for _ in 0..8 {
        assert!(p.request(true).is_some());
    }
    assert!(p.request(true).is_none());
    Ok(())
}

fn assert_frame(event: Event, expected: &[u8]) {
    let Event::Frame(frame) = event else {
        panic!("expected a frame, got {event:?}");
    };
    assert_eq!(frame.as_slice(), expected);
}

struct Relay {
    ws: WebSocketStream<TlsStream<TcpStream>>,
    peer: kx::PublicKey,
    commands: mpsc::Sender<Command>,
    events: session::EventReceiver,
    task: JoinHandle<Result<()>>,
}

fn tls(name: &str) -> Result<(TlsAcceptor, Connector)> {
    let cert = rcgen::generate_simple_self_signed(vec![name.into()])?;
    let mut roots = RootCertStore::empty();
    roots.add(cert.cert.der().clone())?;
    let server = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.cert.der().clone()],
            rustls::pki_types::PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()).into(),
        )?;
    let client = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok((
        TlsAcceptor::from(Arc::new(server)),
        Connector::Rustls(Arc::new(client)),
    ))
}

impl Relay {
    async fn start() -> Result<Self> {
        Self::with_capacity(1).await
    }

    async fn with_capacity(capacity: usize) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let origin = format!("https://{}", listener.local_addr()?);
        let (acceptor, connector) = tls("127.0.0.1")?;
        let (commands, rx) = mpsc::channel(8);
        let (tx, events) = session::events(capacity);
        let task = tokio::spawn(async move {
            session::run_with(&origin, "012345678", rx, tx, Some(connector)).await
        });
        let stream = timeout(WAIT, listener.accept()).await??.0;
        stream.set_nodelay(true)?;
        let stream = timeout(WAIT, acceptor.accept(stream)).await??;
        let mut ws = timeout(
            WAIT,
            accept_hdr_async(stream, |req: &Request, resp: Response| {
                assert_eq!(req.uri().path_and_query().unwrap(), "/ws");
                assert_eq!(
                    req.headers()["origin"],
                    format!("https://{}", req.headers()["host"].to_str().unwrap())
                );
                Ok(resp)
            }),
        )
        .await??;
        let msg = timeout(WAIT, ws.next()).await?.context("view missing")??;
        let key = msg.to_text()?.strip_prefix("view 012345678 ").unwrap();
        let peer = kx::PublicKey::from_slice(&STANDARD.decode(key)?).unwrap();
        Ok(Self {
            ws,
            peer,
            commands,
            events,
            task,
        })
    }

    async fn event(&mut self) -> Result<Event> {
        timeout(WAIT, self.events.recv())
            .await?
            .context("event missing")
    }

    async fn ready(&mut self, proof_session: &[u8]) -> Result<MediaCipher> {
        assert_eq!(self.event().await?, Event::Waiting);
        let (pk, sk) = kx::gen_keypair();
        let (rx, tx) = kx::server_session_keys(&pk, &sk, &self.peer).unwrap();
        self.ws
            .send(Message::text(format!(
                "ready {} {}",
                STANDARD.encode(SESSION),
                STANDARD.encode(pk.0)
            )))
            .await?;
        assert_eq!(self.event().await?, Event::Negotiating);
        let packet = timeout(WAIT, self.ws.next())
            .await?
            .context("proof missing")??;
        media::verify_proof(&packet.into_data(), &SESSION, 1, &rx)?;
        self.ws
            .send(Message::binary(media::proof(proof_session, 1, &tx)?))
            .await?;
        Ok(MediaCipher::new(&rx, &tx, 1))
    }

    async fn pull(&mut self, cipher: &mut MediaCipher) -> Result<Vec<u8>> {
        timeout(WAIT, async {
            loop {
                let msg = self.ws.next().await.context("pull missing")??;
                let packet = cipher.open(&msg.into_data())?;
                if packet[0] != 255 || packet.len() != 9 {
                    return Ok(packet);
                }
                self.send(cipher, &packet, &[]).await?;
            }
        })
        .await?
    }

    async fn send(&mut self, cipher: &mut MediaCipher, header: &[u8], body: &[u8]) -> Result<()> {
        self.ws
            .send(Message::binary(cipher.seal(&[header, body].concat())?))
            .await?;
        Ok(())
    }

    async fn queue_frames(&mut self, cipher: &mut MediaCipher, frames: &[&[u8]]) -> Result<()> {
        for frame in frames {
            let request = self.pull(cipher).await?;
            self.send(cipher, &request, frame).await?;
        }
        // Refilling the two-request window requires processing the last reply.
        for _ in 0..2 {
            assert_eq!(self.pull(cipher).await?, media::header(0x32, 1));
        }
        Ok(())
    }

    async fn sync(&mut self) -> Result<()> {
        self.ws.send(Message::Ping(Default::default())).await?;
        let reply = timeout(WAIT, self.ws.next())
            .await?
            .context("missing pong")??;
        assert!(reply.is_pong());
        Ok(())
    }

    async fn stop(mut self) -> Result<()> {
        self.commands.send(Command::Stop).await?;
        timeout(WAIT, self.task).await???;
        assert_eq!(self.events.recv().await, None);
        Ok(())
    }
}

#[tokio::test]
async fn view_approved() -> Result<()> {
    let mut r = Relay::start().await?;
    let mut c = r.ready(&SESSION).await?;
    let request = r.pull(&mut c).await?;
    assert_eq!(request, [0x32, 1, 0, 0, 0, 0, 0, 0, 0]);
    r.send(&mut c, b"\xffPMSTAT01", &[]).await?;
    r.send(&mut c, b"\xffPMGAME01", &[1, 0, 0, 0, 0, 0, 0, 0, 1])
        .await?;
    r.send(&mut c, b"\xffPMJPEG01", &request[1..]).await?;
    r.send(
        &mut c,
        b"\xffPMSCRN01",
        &[&request[1..], b"1 0 0 1920 1080 1 DISPLAY1\n"].concat(),
    )
    .await?;
    r.send(&mut c, &request, &[]).await?;
    let request = r.pull(&mut c).await?;
    r.send(&mut c, &request, KEY).await?;
    assert_eq!(r.event().await?, Event::Layout);
    assert_frame(r.event().await?, KEY);
    let request = r.pull(&mut c).await?;
    r.send(&mut c, &request, DELTA).await?;
    assert_frame(r.event().await?, DELTA);
    r.ws.close(None).await?;
    assert_eq!(r.event().await?, Event::Ended);
    timeout(WAIT, r.task).await???;
    Ok(())
}

#[tokio::test]
async fn server_relay_eof_after_approval_is_reported_as_ambiguous() -> Result<()> {
    let mut r = Relay::start().await?;
    let mut c = r.ready(&SESSION).await?;
    r.pull(&mut c).await?;
    drop(r.ws);
    let ended = timeout(WAIT, r.events.recv()).await?;
    assert!(
        matches!(ended, Some(Event::Disconnected(reason)) if reason.contains("分享已结束或连接已中断"))
    );
    Ok(())
}

#[tokio::test]
async fn suspended_stream_timeout_reports_connection_loss() -> Result<()> {
    let mut r = Relay::start().await?;
    let mut c = r.ready(&SESSION).await?;
    r.pull(&mut c).await?;
    session::dispatch(&r.commands, Command::Suspend).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(9)).await;
    assert!(matches!(r.event().await?, Event::Disconnected(_)));
    Ok(())
}

#[tokio::test]
async fn rejected_or_full() -> Result<()> {
    for reason in [
        "观看人数已达上限，请稍后再试",
        "分享者拒绝了观看请求或请求已超时",
        "分享 ID 已失效或对方离线",
    ] {
        let mut r = Relay::start().await?;
        assert_eq!(r.event().await?, Event::Waiting);
        r.ws.send(Message::text(format!("error {reason}"))).await?;
        assert_eq!(r.event().await?, Event::Error(reason.into()));
        assert!(timeout(WAIT, r.task).await??.is_err());
    }
    Ok(())
}

#[tokio::test]
async fn cancel_before_ready() -> Result<()> {
    let mut r = Relay::start().await?;
    assert_eq!(r.event().await?, Event::Waiting);
    r.commands.send(Command::Stop).await?;
    let (pk, _) = kx::gen_keypair();
    let _ =
        r.ws.send(Message::text(format!(
            "ready {} {}",
            STANDARD.encode(SESSION),
            STANDARD.encode(pk.0)
        )))
        .await;
    timeout(WAIT, r.task).await???;
    assert_eq!(r.events.recv().await, None);
    Ok(())
}

#[tokio::test]
async fn ignore_old_epoch() -> Result<()> {
    let mut r = Relay::start().await?;
    let mut c = r.ready(&SESSION).await?;
    let old = r.pull(&mut c).await?;
    r.commands.send(Command::Refresh).await?;
    let new = loop {
        let p = r.pull(&mut c).await?;
        if p != old {
            break p;
        }
    };
    assert_eq!(new, [0x32, 2, 0, 0, 0, 0, 0, 0, 0]);
    r.send(&mut c, b"\xffPMPAUSE1", &old[1..]).await?;
    r.send(&mut c, &old, KEY).await?;
    r.send(&mut c, &new, DELTA).await?;
    let new = r.pull(&mut c).await?;
    let fresh = [KEY, &[99]].concat();
    r.send(&mut c, &new, &fresh).await?;
    assert_frame(r.event().await?, &fresh);
    r.stop().await
}

#[tokio::test]
async fn pause_skips_placeholder_and_waits_for_key() -> Result<()> {
    let mut r = Relay::start().await?;
    let mut c = r.ready(&SESSION).await?;
    let p = r.pull(&mut c).await?;
    r.send(&mut c, &p, KEY).await?;
    assert_frame(r.event().await?, KEY);
    let p = r.pull(&mut c).await?;
    r.send(&mut c, b"\xffPMPAUSE1", &p[1..]).await?;
    assert_eq!(r.event().await?, Event::Blank);
    for body in [&[][..], KEY, DELTA, &[0, 0, 1, 0x65, 2]] {
        r.send(&mut c, &p, body).await?;
        r.pull(&mut c).await?;
    }
    let fresh = [KEY, &[2]].concat();
    r.send(&mut c, &p, &fresh).await?;
    assert_frame(r.event().await?, &fresh);
    r.stop().await
}

#[tokio::test]
async fn bad_proof_ends_before_pull() -> Result<()> {
    let mut r = Relay::start().await?;
    r.ready(&[9; 24]).await?;
    assert!(matches!(r.event().await?,Event::Error(msg) if msg.contains("验证")));
    assert!(timeout(WAIT, r.task).await??.is_err());
    Ok(())
}

#[tokio::test]
async fn truncated_or_invalid_packet() -> Result<()> {
    for packet in [
        vec![1; 8],
        b"\xffPMFPS001\x01".to_vec(),
        b"\xffPMSTAT01abcdefgh".to_vec(),
        vec![0x31, 1, 0, 0, 0, 0, 0, 0, 0],
        vec![0x32, 1, 0, 0, 0, 0, 0, 0, 0, 5],
    ] {
        let mut r = Relay::start().await?;
        let mut c = r.ready(&SESSION).await?;
        r.pull(&mut c).await?;
        r.send(&mut c, &packet, &[]).await?;
        assert!(matches!(r.event().await?, Event::Error(_)));
        assert!(timeout(WAIT, r.task).await??.is_err());
    }
    Ok(())
}

#[tokio::test]
async fn suspend_before_approval_then_resume() -> Result<()> {
    let mut r = Relay::start().await?;
    r.commands.send(Command::Suspend).await?;
    let mut c = r.ready(&SESSION).await?;
    assert!(timeout(Duration::from_millis(100), r.pull(&mut c))
        .await
        .is_err());
    r.commands.send(Command::Resume).await?;
    assert_eq!(r.pull(&mut c).await?, [0x32, 2, 0, 0, 0, 0, 0, 0, 0]);
    r.stop().await
}

#[tokio::test]
async fn backlog_reserves_space_for_in_flight_replies() -> Result<()> {
    let mut r = Relay::with_capacity(3).await?;
    let mut c = r.ready(&SESSION).await?;
    for frame in [KEY, DELTA] {
        let p = r.pull(&mut c).await?;
        r.send(&mut c, &p, frame).await?;
    }
    let last = r.pull(&mut c).await?;
    assert!(timeout(Duration::from_millis(100), r.pull(&mut c))
        .await
        .is_err());
    r.send(&mut c, &last, DELTA).await?;
    assert_frame(r.event().await?, KEY);
    assert_eq!(r.pull(&mut c).await?, last);
    r.stop().await
}

#[tokio::test]
async fn saturation_pauses_pulls_and_renews_after_reference_loss() -> Result<()> {
    let mut r = Relay::start().await?;
    let mut c = r.ready(&SESSION).await?;
    let p = r.pull(&mut c).await?;
    let second = r.pull(&mut c).await?;
    assert_eq!(p, second);
    r.send(&mut c, &p, KEY).await?;
    assert!(timeout(Duration::from_millis(100), r.pull(&mut c))
        .await
        .is_err());
    r.send(&mut c, &second, DELTA).await?;
    let next = r.pull(&mut c).await?;
    assert_eq!(next, [0x32, 2, 0, 0, 0, 0, 0, 0, 0]);
    r.send(&mut c, &next, DELTA).await?;
    let p = r.pull(&mut c).await?;
    let fresh = [KEY, &[77]].concat();
    r.send(&mut c, &p, &fresh).await?;
    assert_frame(r.event().await?, &fresh);
    r.stop().await
}

#[tokio::test]
async fn cancellation_with_full_events() -> Result<()> {
    let mut r = Relay::start().await?;
    r.ws.send(Message::text("error 分享 ID 已失效或对方离线"))
        .await?;
    tokio::task::yield_now().await;
    drop(r.commands);
    timeout(WAIT, r.task).await???;
    assert_eq!(r.events.recv().await, Some(Event::Waiting));
    assert_eq!(r.events.recv().await, None);
    Ok(())
}

#[tokio::test]
async fn cancellation_during_tls() -> Result<()> {
    for close_events in [true, false] {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let origin = format!("https://{}", listener.local_addr()?);
        let (commands, rx) = mpsc::channel(1);
        let (tx, events) = session::events(1);
        let task = tokio::spawn(async move { session::run(&origin, "012345678", rx, tx).await });
        let _stream = timeout(WAIT, listener.accept()).await??;
        if close_events {
            drop(events);
        } else {
            commands.send(Command::Stop).await?;
        }
        timeout(WAIT, task).await???;
    }
    Ok(())
}

#[tokio::test]
async fn rejects_untrusted_chain_and_wrong_hostname() -> Result<()> {
    for trust in [false, true] {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let origin = format!("https://{}", listener.local_addr()?);
        let (acceptor, connector) = tls(if trust { "example.org" } else { "127.0.0.1" })?;
        let (_commands, rx) = mpsc::channel(1);
        let (tx, mut events) = session::events(1);
        let task = tokio::spawn(async move {
            if trust {
                session::run_with(&origin, "012345678", rx, tx, Some(connector)).await
            } else {
                session::run(&origin, "012345678", rx, tx).await
            }
        });
        let stream = timeout(WAIT, listener.accept()).await??.0;
        assert!(timeout(WAIT, acceptor.accept(stream)).await?.is_err());
        assert!(timeout(WAIT, task).await??.is_err());
        assert!(matches!(events.recv().await, Some(Event::Error(_))));
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn window_tracks_rtt_and_host_cap() -> Result<()> {
    let mut p = pull::Pull::new();
    let ping = p.ping();
    tokio::time::advance(Duration::from_millis(100)).await;
    p.receive(ping.to_vec())?;
    p.receive([&b"\xffPMFPS001"[..], &[1, 0, 0, 0, 0, 0, 0, 0, 15]].concat())?;
    let period = p.due - tokio::time::Instant::now();
    assert!((66..=67).contains(&period.as_millis()));
    for _ in 0..4 {
        tokio::time::sleep_until(p.due).await;
        assert!(p.request(true).is_some());
    }
    assert!(p.request(true).is_none());
    for _ in 0..4 {
        assert_eq!(p.receive(vec![0x32, 1, 0, 0, 0, 0, 0, 0, 0])?, None);
    }
    assert!(p.receive(vec![0x32, 1, 0, 0, 0, 0, 0, 0, 0]).is_err());
    p.reset()?;
    p.receive([&b"\xffPMFPS001"[..], &[1, 0, 0, 0, 0, 0, 0, 0, 15]].concat())?;
    assert!(p.request(true).is_some());
    assert!((16..=17).contains(&(p.due - tokio::time::Instant::now()).as_millis()));
    Ok(())
}

#[tokio::test]
async fn queued_media_is_purged_before_dispatch_returns() -> Result<()> {
    for command in [Command::Refresh, Command::Resume] {
        for blank in [false, true] {
            let mut r = Relay::start().await?;
            let mut c = r.ready(&SESSION).await?;
            let old = r.pull(&mut c).await?;
            r.pull(&mut c).await?;
            r.send(&mut c, &old, KEY).await?;
            if blank {
                r.send(&mut c, b"\xffPMPAUSE1", &old[1..]).await?;
            }
            r.sync().await?;
            timeout(WAIT, session::dispatch(&r.commands, command)).await?;
            assert!(timeout(Duration::from_millis(5), r.events.recv())
                .await
                .is_err());
            let new = r.pull(&mut c).await?;
            assert_eq!(new, [0x32, 2, 0, 0, 0, 0, 0, 0, 0]);
            r.send(&mut c, &old, KEY).await?;
            r.send(&mut c, &new, DELTA).await?;
            let fresh = [KEY, &[33]].concat();
            r.pull(&mut c).await?;
            r.send(&mut c, &new, &fresh).await?;
            assert_frame(r.event().await?, &fresh);
            r.stop().await?;
        }
    }
    Ok(())
}

#[tokio::test]
async fn blank_supersedes_queued_video() -> Result<()> {
    let mut r = Relay::start().await?;
    let mut c = r.ready(&SESSION).await?;
    let p = r.pull(&mut c).await?;
    r.pull(&mut c).await?;
    r.send(&mut c, &p, KEY).await?;
    r.send(&mut c, b"\xffPMPAUSE1", &p[1..]).await?;
    r.sync().await?;
    assert_eq!(r.event().await?, Event::Blank);
    r.stop().await
}

#[tokio::test]
async fn malformed_approval_is_terminal() -> Result<()> {
    for (session, key) in [(23, 32), (24, 31), (24, 33)] {
        let mut r = Relay::start().await?;
        assert_eq!(r.event().await?, Event::Waiting);
        r.ws.send(Message::text(format!(
            "ready {} {}",
            STANDARD.encode(vec![1; session]),
            STANDARD.encode(vec![2; key])
        )))
        .await?;
        assert!(matches!(r.event().await?, Event::Error(_)));
        assert!(timeout(WAIT, r.task).await??.is_err());
    }
    Ok(())
}

#[tokio::test]
async fn approval_timeout_and_disconnect() -> Result<()> {
    let mut r = Relay::start().await?;
    assert_eq!(r.event().await?, Event::Waiting);
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(40)).await;
    assert!(matches!(r.event().await?,Event::Error(msg) if msg.contains("超时")));
    assert!(timeout(WAIT, r.task).await??.is_err());
    tokio::time::resume();
    let mut r = Relay::start().await?;
    assert_eq!(r.event().await?, Event::Waiting);
    r.ws.close(None).await?;
    assert!(matches!(r.event().await?,Event::Error(msg) if msg.contains("断开")));
    assert!(timeout(WAIT, r.task).await??.is_err());
    Ok(())
}

#[tokio::test]
async fn public_run_rejects_invalid_targets() -> Result<()> {
    use android_native::session as shipped;
    for (origin, id) in [
        ("http://localhost", "012345678"),
        ("https://evil@localhost", "012345678"),
        ("https://localhost/room/012345678", "012345678"),
        ("https://localhost:65536", "012345678"),
        ("https://localhost", "12345678x"),
    ] {
        let (_tx, commands) = mpsc::channel(1);
        let (events, mut rx) = shipped::events(1);
        assert!(timeout(WAIT, shipped::run(origin, id, commands, events))
            .await?
            .is_err());
        assert!(
            matches!(rx.recv().await,Some(shipped::Event::Error(msg)) if msg.contains("HTTPS") || msg.contains("地址") || msg.contains("数字"))
        );
    }
    Ok(())
}

#[tokio::test]
async fn drain_preserves_approval_and_terminal_states() -> Result<()> {
    let mut r = Relay::start().await?;
    timeout(WAIT, session::dispatch(&r.commands, Command::Suspend)).await?;
    assert_eq!(r.event().await?, Event::Waiting);
    r.ws.close(None).await?;
    assert!(timeout(WAIT, r.task).await??.is_err());
    session::dispatch(&r.commands, Command::Resume).await;
    assert!(matches!(r.events.recv().await, Some(Event::Error(_))));
    Ok(())
}

#[tokio::test]
async fn complete_idr_replaces_queued_frames_before_saturation() -> Result<()> {
    let mut r = Relay::with_capacity(4).await?;
    let mut c = r.ready(&SESSION).await?;
    let fresh = [KEY, &[7]].concat();
    r.queue_frames(&mut c, &[KEY, DELTA, &fresh]).await?;
    assert_frame(r.event().await?, &fresh);
    r.stop().await
}

#[tokio::test]
async fn queued_references_keep_decode_order() -> Result<()> {
    let frames = [
        KEY,
        DELTA,
        &[0, 0, 1, 0x41, 3],
        &[0, 0, 1, 0x67, 1, 0, 0, 1, 0x65, 4],
        &[0, 0, 1, 0x68, 2, 0, 0, 1, 0x65, 5],
        &[0, 0, 1, 0x67, 0, 0, 1, 0x68, 2, 0, 0, 1, 0x65, 6],
        &[0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 0, 0, 0, 1, 0x65, 7],
    ];
    let mut r = Relay::with_capacity(frames.len() + 2).await?;
    let mut c = r.ready(&SESSION).await?;
    r.queue_frames(&mut c, &frames).await?;
    for frame in frames {
        assert_frame(r.event().await?, frame);
    }
    r.stop().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn suspend_discards_video_before_return() -> Result<()> {
    let mut r = Relay::start().await?;
    let mut c = r.ready(&SESSION).await?;
    let p = r.pull(&mut c).await?;
    r.pull(&mut c).await?;
    r.send(&mut c, &p, KEY).await?;
    r.sync().await?;
    timeout(WAIT, session::dispatch(&r.commands, Command::Suspend)).await?;
    r.send(&mut c, &p, DELTA).await?;
    assert!(timeout(Duration::from_millis(50), r.events.recv())
        .await
        .is_err());
    timeout(WAIT, session::dispatch(&r.commands, Command::Resume)).await?;
    let new = r.pull(&mut c).await?;
    assert_eq!(new, [0x32, 2, 0, 0, 0, 0, 0, 0, 0]);
    let fresh = [KEY, &[44]].concat();
    r.send(&mut c, &new, &fresh).await?;
    assert_frame(r.event().await?, &fresh);
    r.stop().await
}

#[tokio::test]
async fn dropped_receiver_cancels_stream() -> Result<()> {
    let mut r = Relay::start().await?;
    let mut c = r.ready(&SESSION).await?;
    r.pull(&mut c).await?;
    drop(r.events);
    timeout(WAIT, r.task).await???;
    Ok(())
}

#[tokio::test]
async fn ended_session_cannot_replay_video_after_dispatch() -> Result<()> {
    let mut r = Relay::with_capacity(3).await?;
    let mut c = r.ready(&SESSION).await?;
    let p = r.pull(&mut c).await?;
    r.send(&mut c, &p, KEY).await?;
    r.ws.close(None).await?;
    timeout(WAIT, r.task).await???;
    session::dispatch(&r.commands, Command::Refresh).await;
    assert_eq!(r.events.recv().await, Some(Event::Ended));
    assert_eq!(r.events.recv().await, None);
    Ok(())
}

const TWO: &[u8] = b"1 -1920 0 1920 1080 1 DISPLAY1\n2 0 0 2560 1440 0 DISPLAY2\n";

#[tokio::test]
async fn malformed_screen_list_is_rejected() {
    for row in [
        &b"0 0 0 1 1 0"[..],
        b"256 0 0 1 1 0",
        b"1 x 0 1 1 0",
        b"1 0 0 0 1 0",
        b"1 0 0 1 -3 0",
        b"1 0 0 1 1 2",
        b"1 0 0 1 1",
        b"1 0 0 1 1 1\n1 0 0 1 1 0",
        b"\xff",
    ] {
        let mut p = pull::Pull::new();
        let layout = [&b"\xffPMSCRN01"[..], &1u64.to_le_bytes(), row].concat();
        assert!(p.receive(layout).is_err(), "{row:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn all_presets_and_live_host_caps() -> Result<()> {
    let mut p = pull::Pull::new();
    for (fps, high) in [
        (15, 0),
        (24, 0x10),
        (30, 0x20),
        (60, 0x30),
        (90, 0x40),
        (120, 0x50),
        (144, 0x60),
    ] {
        for quality in 0..=4 {
            assert!(p.configure(quality, fps, 0));
            let packet = p.request(true).unwrap();
            assert_eq!(packet.len(), 9);
            assert_eq!(packet[0], high + quality as u8);
        }
    }
    let epoch = p.request(true).unwrap();
    for (cap, ms) in [(24, 41), (120, 8)] {
        p.receive([&b"\xffPMFPS001"[..], &epoch[1..], &[cap]].concat())?;
        assert_eq!((p.due - tokio::time::Instant::now()).as_millis(), ms);
        assert_eq!(p.status(), format!("-1 {cap} 0 0"));
    }
    assert!(p.configure(2, 15, 0));
    let epoch = p.request(true).unwrap();
    p.receive([&b"\xffPMFPS001"[..], &epoch[1..], &[90]].concat())?;
    assert_eq!(p.status(), "-1 90 0 0");
    assert_eq!((p.due - tokio::time::Instant::now()).as_millis(), 66);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn consecutive_options_purge_video_and_follow_current_layout() -> Result<()> {
    let mut r = Relay::start().await?;
    let controls = r.events.controls();
    assert_eq!(controls.status(), "-1 -1 0 0");
    let mut c = r.ready(&SESSION).await?;
    let old = r.pull(&mut c).await?;
    r.pull(&mut c).await?;
    assert!(!controls.configure(2, 60, 1));
    r.send(&mut c, b"\xffPMSCRN01", &[&old[1..], TWO].concat())
        .await?;
    r.send(&mut c, &old, KEY).await?;
    r.sync().await?;
    assert_eq!(r.event().await?, Event::Layout);
    assert_eq!(
        controls.status(),
        "-1 -1 0 1 web\n1 1920 1080 1\n2 2560 1440 0"
    );
    for (q, fps, screen) in [
        (-1, 60, 0),
        (5, 60, 0),
        (2, 59, 0),
        (2, 60, -1),
        (2, 60, 257),
        (2, 60, 3),
    ] {
        assert!(!controls.configure(q, fps, screen));
    }
    assert!(controls.configure(1, 30, 1));
    assert!(controls.configure(4, 144, 2));
    assert!(timeout(Duration::from_millis(5), r.events.recv())
        .await
        .is_err());
    let new = loop {
        let packet = r.pull(&mut c).await?;
        if packet[1] != 2 {
            break packet;
        }
        assert_eq!(packet, [0x21, 2, 0, 0, 0, 0, 0, 0, 0, 1]);
    };
    assert_eq!(new, [0x64, 3, 0, 0, 0, 0, 0, 0, 0, 2]);
    r.send(&mut c, b"\xffPMSCRN01", &old[1..]).await?;
    r.send(&mut c, b"\xffPMFPS001", &[&old[1..], &[15]].concat())
        .await?;
    r.send(&mut c, &old, KEY).await?;
    r.send(&mut c, &new[..9], DELTA).await?;
    r.pull(&mut c).await?;
    let fresh = [KEY, &[57]].concat();
    r.send(&mut c, &new[..9], &fresh).await?;
    assert_frame(r.event().await?, &fresh);
    assert_eq!(
        controls.status(),
        "-1 -1 2 1 web\n1 1920 1080 1\n2 2560 1440 0"
    );
    let expanded = [TWO, b"3 0 0 800 600 0 DISPLAY3\n"].concat();
    r.send(&mut c, b"\xffPMSCRN01", &[&new[1..9], &expanded].concat())
        .await?;
    timeout(WAIT, async {
        while !controls.status().ends_with("\n3 800 600 0") {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    r.send(&mut c, b"\xffPMSCRN01", &new[1..9]).await?;
    let all = loop {
        let packet = r.pull(&mut c).await?;
        if packet != new {
            break packet;
        }
    };
    assert_eq!(all, [0x64, 4, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(r.event().await?, Event::Layout);
    assert_eq!(controls.status(), "-1 -1 0 3 web");
    assert!(!controls.configure(2, 60, 2));
    session::dispatch(&r.commands, Command::Suspend).await;
    assert!(controls.configure(0, 24, 0));
    session::dispatch(&r.commands, Command::Resume).await;
    let resumed = loop {
        let packet = r.pull(&mut c).await?;
        if packet != all {
            break packet;
        }
    };
    assert_eq!(resumed, [0x10, 6, 0, 0, 0, 0, 0, 0, 0]);
    r.stop().await
}

#[tokio::test]
async fn advertised_report_keeps_frames_and_uses_probe_rtt() -> Result<()> {
    let mut r = Relay::start().await?;
    let mut c = r.ready(&SESSION).await?;
    let p = r.pull(&mut c).await?;
    r.pull(&mut c).await?;
    let controls = r.events.controls();
    r.send(&mut c, &p, KEY).await?;
    r.sync().await?;
    controls.report(1280, 720, 30);
    r.send(&mut c, b"\xffPMSTAT01", &[]).await?;
    r.sync().await?;
    controls.report(1280, 720, 65535);
    assert_eq!(
        r.pull(&mut c).await?,
        b"\xffPMSTAT01\x00\x05\xd0\x02\xff\xff\xff\xff"
    );
    let msg = timeout(WAIT, r.ws.next()).await?.unwrap()?;
    let probe = c.open(&msg.into_data())?;
    assert_eq!(probe[0], 255);
    r.send(&mut c, &probe, &[]).await?;
    r.sync().await?;
    let rtt = controls
        .status()
        .split_once(' ')
        .unwrap()
        .0
        .parse::<u16>()?;
    controls.report(1920, 1080, 53);
    assert_eq!(
        r.pull(&mut c).await?,
        [
            &b"\xffPMSTAT01\x80\x07\x38\x04\x35\x00"[..],
            &rtt.to_le_bytes()
        ]
        .concat()
    );
    assert_frame(r.event().await?, KEY);
    r.send(&mut c, &p, DELTA).await?;
    assert_frame(r.event().await?, DELTA);
    assert_eq!(r.pull(&mut c).await?, p);
    r.stop().await
}

#[tokio::test(start_paused = true)]
async fn late_probe_cannot_restore_expired_rtt() -> Result<()> {
    let mut p = pull::Pull::new();
    let first = p.ping();
    tokio::time::advance(Duration::from_millis(28)).await;
    p.receive(first.to_vec())?;
    assert_eq!(p.status(), "28 -1 0 0");
    let late = p.ping();
    tokio::time::advance(Duration::from_secs(1)).await;
    let current = p.ping();
    p.receive(late.to_vec())?;
    assert_eq!(p.status(), "-1 -1 0 0");
    tokio::time::advance(Duration::from_millis(9)).await;
    p.receive(current.to_vec())?;
    assert_eq!(p.status(), "9 -1 0 0");
    Ok(())
}

#[tokio::test]
async fn same_epoch_shrink_discards_queued_all_screen_video() -> Result<()> {
    let mut r = Relay::start().await?;
    let mut c = r.ready(&SESSION).await?;
    let p = r.pull(&mut c).await?;
    r.pull(&mut c).await?;
    r.send(&mut c, b"\xffPMSCRN01", &[&p[1..], TWO].concat())
        .await?;
    r.send(&mut c, &p, KEY).await?;
    r.sync().await?;
    r.send(&mut c, b"\xffPMSCRN01", &p[1..]).await?;
    timeout(WAIT, async {
        while r.events.controls().status().contains('\n') {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    assert_eq!(r.event().await?, Event::Layout);
    assert_eq!(r.events.controls().status(), "-1 -1 0 2 web");
    r.send(&mut c, &p, DELTA).await?;
    assert_eq!(r.pull(&mut c).await?, p);
    assert_eq!(r.pull(&mut c).await?, p);
    let fresh = [KEY, &[19]].concat();
    r.send(&mut c, &p, &fresh).await?;
    r.send(&mut c, b"\xffPMSCRN01", &p[1..]).await?;
    r.sync().await?;
    assert_frame(r.event().await?, &fresh);
    r.send(&mut c, &p, DELTA).await?;
    assert_frame(r.event().await?, DELTA);
    r.stop().await
}

#[tokio::test]
async fn restored_layout_retains_fallback_and_revision() -> Result<()> {
    let mut p = pull::Pull::new();
    let layout =
        |epoch: u64, rows: &[u8]| [&b"\xffPMSCRN01"[..], &epoch.to_le_bytes(), rows].concat();
    p.receive(layout(1, TWO))?;
    assert!(p.configure(2, 60, 2));
    p.receive(layout(2, TWO))?;
    p.receive(layout(2, b""))?;
    p.receive(layout(3, TWO))?;
    assert_eq!(p.status(), "-1 -1 0 3\n1 1920 1080 1\n2 2560 1440 0");
    assert_eq!(p.request(true).unwrap(), [0x32, 3, 0, 0, 0, 0, 0, 0, 0]);
    Ok(())
}
