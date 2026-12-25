use crate::{
    rendezvous::{Channel, Peer},
    Server,
};
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{SinkExt, StreamExt};
use mesh_protocol::*;
use sodiumoxide::{crypto::box_, randombytes::randombytes_uniform, utils::memcmp};
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};
use tokio::{
    net::TcpStream,
    sync::{mpsc, oneshot},
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    accept_hdr_async_with_config,
    tungstenite::{
        handshake::server::{Request, Response},
        http::StatusCode,
        protocol::WebSocketConfig,
        Message,
    },
    WebSocketStream,
};

type Browser = WebSocketStream<TcpStream>;
const MAX_FRAME: usize = 16 * 1024 * 1024;
const WAIT: Duration = Duration::from_secs(8);

pub fn is_room_path(path: &[u8]) -> bool {
    let path = path.split(|&b| b == b'?').next().unwrap_or(path);
    let room = path.strip_prefix(b"/room/").unwrap_or_default();
    let room = room.strip_suffix(b"/").unwrap_or(room);
    room.len() == 9 && room.iter().all(u8::is_ascii_digit)
}

pub const SERVER_RELEASE: &str = concat!(
    "https://github.com/nulijiazaizhong/pictrelmesh/releases/tag/server-v",
    env!("CARGO_PKG_VERSION")
);

pub fn asset(path: &[u8]) -> Option<(&'static str, &'static [u8])> {
    static INDEX: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        include_str!("../web/index.html").replace("{{SERVER_RELEASE}}", SERVER_RELEASE)
    });
    Some(match path {
        b"/" | b"/index.html" => ("text/html; charset=utf-8", INDEX.as_bytes()),
        b"/icon.svg" => ("image/svg+xml", include_bytes!("../web/icon.svg")),
        b"/app.css" => ("text/css", include_bytes!("../web/app.css")),
        b"/app.js" => ("text/javascript", include_bytes!("../web/app.js")),
        b"/video.js" => ("text/javascript", include_bytes!("../web/video.js")),
        b"/libsodium.js" => ("text/javascript", include_bytes!("../web/libsodium.js")),
        b"/libsodium-wrappers.js" => (
            "text/javascript",
            include_bytes!("../web/libsodium-wrappers.js"),
        ),
        b"/libsodium-license.txt" => (
            "text/plain",
            include_bytes!("../../licenses/libsodium-js.txt"),
        ),
        _ => return None,
    })
}

pub async fn is_upgrade(socket: &TcpStream) -> Result<bool> {
    let mut prefix = [0; 8];
    loop {
        match socket.peek(&mut prefix).await? {
            0 => return Ok(false),
            8 => return Ok(&prefix == b"GET /ws "),
            _ => sleep(Duration::from_millis(5)).await,
        }
    }
}

pub fn valid_token(token: &str) -> bool {
    (32..=256).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic())
}

fn allowed_origin(host: &str, origin: &str) -> bool {
    !host.is_empty()
        && (origin == format!("https://{host}")
            || (matches!(host.split(':').next(), Some("localhost" | "127.0.0.1"))
                && origin == format!("http://{host}")))
}

async fn text(ws: &mut Browser) -> Result<String> {
    loop {
        match ws.next().await.context("browser gone")?? {
            Message::Text(t) if t.len() <= 512 => return Ok(t.to_string()),
            Message::Pong(_) => continue,
            _ => anyhow::bail!("expected command"),
        }
    }
}

async fn notify(ws: &mut Browser, value: &str) -> Result<()> {
    timeout(WAIT, ws.send(Message::text(value))).await??;
    Ok(())
}

fn media_key(s: &str) -> Result<Vec<u8>> {
    let key = STANDARD.decode(s)?;
    ensure!(key.len() == 32);
    Ok(key)
}

impl Server {
    pub async fn browser(&self, socket: TcpStream) -> Result<()> {
        let addr = socket.peer_addr()?;
        socket.set_nodelay(true)?;
        let config = WebSocketConfig::default()
            .max_frame_size(Some(MAX_FRAME))
            .max_message_size(Some(MAX_FRAME));
        let upgrade = accept_hdr_async_with_config(
            socket,
            |req: &Request, response: Response| {
                let header = |name: &str| {
                    req.headers()
                        .get(name)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                };
                if allowed_origin(header("host"), header("origin")) {
                    Ok(response)
                } else {
                    Err(tokio_tungstenite::tungstenite::http::Response::builder()
                        .status(StatusCode::FORBIDDEN)
                        .body(None)
                        .unwrap())
                }
            },
            Some(config),
        );
        let mut ws = timeout(WAIT, upgrade).await??;
        let command = timeout(WAIT, text(&mut ws)).await??;
        let mut req;
        let sk;
        let host = command.starts_with("attach ");
        if let Some(input) = command.strip_prefix("share ") {
            let Some(token) = &self.web_token else {
                return notify(&mut ws, "error 管理员尚未启用网页分享").await;
            };
            if !memcmp(input.as_bytes(), token.as_bytes()) {
                return notify(&mut ws, "error 分享令牌错误，请重新输入").await;
            }
            notify(&mut ws, "authorized").await?;
            let start = timeout(Duration::from_secs(600), async {
                loop {
                    tokio::select! {
                        result = text(&mut ws) => return result,
                        _ = sleep(Duration::from_secs(20)) => ws.send(Message::Ping(Default::default())).await?,
                    }
                }
            }).await??;
            ensure!(start == "room");
            return self.serve_room(&mut ws, addr).await;
        } else if let Some(input) = command.strip_prefix("attach ") {
            let (id, rest) = input.split_once(' ').context("expected room")?;
            let (session, key) = rest.split_once(' ').context("expected invitation")?;
            sk = self
                .peers
                .lock()
                .unwrap()
                .get(id)
                .filter(|peer| peer.until > Instant::now())
                .and_then(|peer| peer.web.as_ref())
                .context("room closed")?
                .1
                .clone();
            req = message(Kind::PunchHoleSent(Default::default()));
            req.session = STANDARD.decode(session)?;
            ensure!(req.session.len() == 24);
            req.media_key = media_key(key)?;
        } else {
            sk = std::sync::Arc::new(box_::gen_keypair().1);
            let (id, key) = command
                .strip_prefix("view ")
                .and_then(|v| v.split_once(' '))
                .context("expected view")?;
            ensure!(id.len() == 9 && id.bytes().all(|b| b.is_ascii_digit()));
            req = message(Kind::PunchHoleRequest(Default::default()));
            req.mut_punch_hole_request().id = id.into();
            req.media_key = media_key(key)?;
        }
        req.challenge = token();
        let (tx, rx) = oneshot::channel();
        let negotiate = self.negotiate(Channel::Browser(addr, tx), sk.public_key(), req);
        let answer = tokio::select! {
            reply = timeout(Duration::from_secs(40), async {
                negotiate.await?;
                Ok::<_, anyhow::Error>(rx.await?)
            }) => reply??,
            _ = ws.next() => return Ok(()),
        };
        let error = &answer.punch_hole_response().other_failure;
        if !error.is_empty() {
            return notify(&mut ws, &format!("error {error}")).await;
        }
        let mut relay = timeout(WAIT, self.web_relay(&sk, &answer.session)).await??;
        notify(
            &mut ws,
            &format!(
                "ready {} {}",
                STANDARD.encode(answer.session),
                STANDARD.encode(answer.media_key)
            ),
        )
        .await?;
        relay
            .codec_mut()
            .set_max_packet_length(if host { 128 } else { MAX_FRAME });
        loop {
            tokio::select! {
                packet = timeout(WAIT, ws.next()) => match packet? {
                    Some(Ok(Message::Binary(data))) if host || data.len() <= 128 => timeout(WAIT, relay.send(data)).await??,
                    _ => break,
                },
                packet = timeout(WAIT, relay.next()) => {
                    let Some(data) = packet? else { break };
                    timeout(WAIT, ws.send(Message::Binary(data?.freeze()))).await??;
                }
            }
        }
        Ok(())
    }

    async fn serve_room(&self, ws: &mut Browser, address: SocketAddr) -> Result<()> {
        let (pk, sk) = box_::gen_keypair();
        let (tx, mut rx) = mpsc::channel(16);
        let id = (100_000_000 + randombytes_uniform(900_000_000)).to_string();
        let limit = Duration::from_secs(65);
        {
            let mut peers = self.peers.lock().unwrap();
            ensure!(peers.len() < 10000 && !peers.contains_key(&id));
            peers.insert(
                id.clone(),
                Peer {
                    pk,
                    address,
                    web: Some((tx, std::sync::Arc::new(sk))),
                    room: true,
                    until: Instant::now() + limit,
                },
            );
        }
        let wait = async {
            notify(ws, &format!("waiting {id}")).await?;
            let mut heartbeat = tokio::time::interval(Duration::from_secs(20));
            let mut last_pong = Instant::now();
            loop {
                tokio::select! {
                    invite = rx.recv() => {
                        let invite = invite.context("expired")?;
                        notify(ws, &format!("request {} {}", STANDARD.encode(invite.session), invite.public_endpoint)).await?;
                    }
                    _ = heartbeat.tick() => {
                        ensure!(last_pong.elapsed() < limit, "room heartbeat expired");
                        self.peers.lock().unwrap().get_mut(&id).filter(|p|p.pk==pk).context("expired")?.until=Instant::now()+limit;
                        timeout(WAIT, ws.send(Message::Ping(Default::default()))).await??;
                    }
                    msg = ws.next() => match msg {
                        Some(Ok(Message::Pong(_))) => last_pong = Instant::now(),
                        Some(Ok(Message::Text(t))) if t.len() <= 64 => {
                            let (action, session) = t.split_once(' ').context("expected decision")?;
                            ensure!(matches!(action,"deny"|"full"));
                            let mut req=message(Kind::PunchHoleSent(Default::default()));
                            req.challenge=token();
                            req.session=STANDARD.decode(session)?;
                            req.full=action=="full";
                            let (tx, _) = oneshot::channel();
                            // A late rejection can race the viewer closing its connection.
                            let _ = self.negotiate(Channel::Browser(address,tx),pk,req).await;
                        }
                        _ => break Ok::<_, anyhow::Error>(()),
                    }
                }
            }
        };
        let result = wait.await;
        self.pending
            .lock()
            .unwrap()
            .retain(|_, request| request.pk != pk);
        let mut peers = self.peers.lock().unwrap();
        if peers.get(&id).is_some_and(|peer| peer.pk == pk) {
            peers.remove(&id);
        }
        result
    }

    async fn web_relay(&self, sk: &Secret, session: &[u8]) -> Result<Wire> {
        let port = self.udp.local_addr()?.port() + 1;
        let mut relay = wire(TcpStream::connect(("127.0.0.1", port)).await?)?;
        let mut req = message(Kind::RequestRelay(Default::default()));
        req.session = session.to_vec();
        send(&mut relay, &seal(&req, &self.key.public_key(), sk)?).await?;
        ensure!(recv(&mut relay).await?.has_relay_response());
        Ok(relay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_sharing_requires_a_token() -> Result<()> {
        use tokio::net::{TcpListener, UdpSocket};
        use tokio_tungstenite::{client_async, tungstenite::client::IntoClientRequest};

        sodiumoxide::init().unwrap();
        let mut server = Server {
            key: box_::gen_keypair().1,
            udp: UdpSocket::bind("127.0.0.1:0").await?,
            forced: false,
            web_token: None,
            used: std::sync::Mutex::new(crate::registrations::Registrations::load()?),
            peers: Default::default(),
            pending: Default::default(),
            tickets: Default::default(),
        };
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let token = "a".repeat(64);
        let view = format!("view 123456789 {}", STANDARD.encode([1; 32]));
        let share = format!("share {token}");
        for (enabled, command, expected) in [
            (false, &share, "error 管理员尚未启用网页分享"),
            (false, &view, "error 分享 ID 已失效或对方离线"),
            (
                true,
                &format!("share {}", "b".repeat(64)),
                "error 分享令牌错误",
            ),
            (true, &view, "error 分享 ID 已失效或对方离线"),
            (true, &share, "authorized"),
        ] {
            server.web_token = enabled.then(|| token.clone());
            let client = async {
                let mut request = format!("ws://{addr}/ws").into_client_request()?;
                request
                    .headers_mut()
                    .insert("Origin", format!("http://{addr}").parse()?);
                let (mut ws, _) = client_async(request, TcpStream::connect(addr).await?).await?;
                notify(&mut ws, command).await?;
                let response = text(&mut ws).await?;
                assert!(response.starts_with(expected), "{response}");
                Ok::<_, anyhow::Error>(())
            };
            let accept = async { server.browser(listener.accept().await?.0).await };
            let (response, served) = timeout(WAIT, async { tokio::join!(client, accept) }).await?;
            response?;
            if expected != "authorized" {
                served?;
            }
            assert!(server.peers.lock().unwrap().is_empty());
        }
        Ok(())
    }

    #[test]
    fn source_link_matches_the_server_release() {
        let (_, html) = asset(b"/").unwrap();
        let html = std::str::from_utf8(html).unwrap();
        assert!(html.contains(&format!("href=\"{SERVER_RELEASE}\"")));
    }

    #[test]
    fn room_links_use_a_single_nine_digit_suffix() {
        assert!(is_room_path(b"/room/123456789"));
        assert!(is_room_path(b"/room/123456789/"));
        assert!(is_room_path(b"/room/123456789?from=share"));
        assert!(!is_room_path(b"/room/12345678"));
        assert!(!is_room_path(b"/room/1234567890"));
        assert!(!is_room_path(b"/room/12345678a"));
        assert!(!is_room_path(b"/rooms/123456789"));
    }

    #[test]
    fn web_requires_secure_same_origin_and_a_configured_token() {
        assert!(allowed_origin("localhost:21116", "http://localhost:21116"));
        assert!(allowed_origin("example.org", "https://example.org"));
        assert!(!allowed_origin("example.org", "http://example.org"));
        assert!(!allowed_origin("example.org", "https://other.org"));
        assert!(!valid_token(""));
        assert!(!valid_token(&" ".repeat(32)));
        assert!(!valid_token(&"x".repeat(31)));
        assert!(valid_token(&"a".repeat(64)));
    }
}
