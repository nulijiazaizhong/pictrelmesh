use super::*;
use mesh_protocol::{wire, Wire};

#[tokio::test]
async fn native_rejects_invalid_configuration_before_approval() -> Result<()> {
    for (host, key, id, reason) in [
        ("127.0.0.1:65535", "", "123456789", "端口"),
        ("127.0.0.1", "AA==", "123456789", "公钥"),
        ("127.0.0.1", "", "0123", "数字"),
    ] {
        let (_commands, rx) = mpsc::channel(1);
        let (tx, mut events) = session::events(1);
        assert!(session::run_node(host, key, id, rx, tx).await.is_err());
        assert!(matches!(events.recv().await, Some(Event::Error(e)) if e.contains(reason)));
    }
    Ok(())
}

#[tokio::test]
async fn unreachable_node_reports_a_localized_error_before_waiting() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let host = listener.local_addr()?.to_string();
    drop(listener);
    let (_commands, rx) = mpsc::channel(1);
    let (tx, mut events) = session::events(3);
    let result = session::run_node(&host, &STANDARD.encode([3; 32]), "123456789", rx, tx).await;
    assert!(result.is_err());
    let first = events.recv().await;
    assert!(
        matches!(&first, Some(Event::Error(e)) if e.contains("节点")),
        "{first:?} {result:?}"
    );
    Ok(())
}

#[tokio::test]
async fn cancel_during_nat_check_drops_the_control_socket() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let host = listener.local_addr()?.to_string();
    let (commands, rx) = mpsc::channel(1);
    let (tx, mut events) = session::events(1);
    let task = tokio::spawn(async move {
        session::run_node(&host, &STANDARD.encode([3; 32]), "123456789", rx, tx).await
    });
    let mut nat = wire(timeout(WAIT, listener.accept()).await??.0)?;
    assert!(mesh_protocol::recv(&mut nat).await?.has_test_nat_request());
    commands.send(Command::Stop).await?;
    timeout(WAIT, task).await???;
    assert!(events.recv().await.is_none());
    assert!(timeout(WAIT, nat.next()).await?.is_none());
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires a local Docker node on 21116 and MESH_TEST_PUBLIC_KEY"]
async fn local_node_approves_once_and_keeps_relay_while_suspended() -> Result<()> {
    use mesh_protocol::{message, transport::Endpoint, Kind, Public};
    sodiumoxide::init().unwrap();
    let key = std::env::var("MESH_TEST_PUBLIC_KEY")?;
    let host = Endpoint::resolve(
        "127.0.0.1",
        21116,
        Public::from_slice(&STANDARD.decode(&key)?).unwrap(),
    )
    .await?;
    let (udp, mut registration) = host.registration().await?;
    registration.room = true;
    host.register(&udp, &mut registration).await?;
    assert!(timeout(WAIT, host.receive(&udp))
        .await??
        .has_register_peer_response());
    let (commands, rx) = mpsc::channel(1);
    let (tx, mut events) = session::events(3);
    let task = tokio::spawn(async move {
        session::run_node("127.0.0.1", &key, &registration.share_id, rx, tx).await
    });
    let invite = timeout(Duration::from_secs(6), host.receive(&udp)).await??;
    assert!(invite.has_punch_hole());
    assert_eq!(events.recv().await, Some(Event::Waiting));
    let mut reply = message(Kind::PunchHoleSent(Default::default()));
    reply.session = invite.session;
    let ([direct, relay], (rx, tx)) = timeout(
        Duration::from_secs(9),
        host.connect(reply, false, true, async {}, async {}),
    )
    .await??;
    assert_eq!(events.recv().await, Some(Event::Negotiating));
    let mut direct = direct.context("direct missing")?;
    let mut relay = relay.context("relay missing")?;
    let mut primary = MediaCipher::new(&rx, &tx, 0);
    let mut standby = MediaCipher::new(&rx, &tx, 1);
    assert_eq!(packet(&mut direct, &mut primary).await?, b"\xffPMNODE01");
    let pull = packet(&mut direct, &mut primary).await?;
    direct
        .send(primary.seal(&[&pull[..], KEY].concat())?.into())
        .await?;
    assert_frame(timeout(WAIT, events.recv()).await?.unwrap(), KEY);
    session::dispatch(&commands, Command::Suspend).await;
    assert!(!events.controls().route(2));
    let probe = loop {
        let data = packet(&mut direct, &mut primary).await?;
        if data[0] == 255 {
            break data;
        }
    };
    direct.send(primary.seal(&probe)?.into()).await?;
    let controls = events.controls();
    timeout(WAIT, async {
        while controls.status().starts_with("-1 ") {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    let ping = packet(&mut relay, &mut standby).await?;
    assert_eq!(ping, media::header(255, 0));
    assert_ne!(probe, ping);
    relay.send(standby.seal(&ping)?.into()).await?;
    drop(direct);
    assert_eq!(timeout(WAIT, events.recv()).await?, Some(Event::Layout));
    assert_eq!(controls.status(), "-1 -1 0 0 relay");
    let ping = packet(&mut relay, &mut standby).await?;
    assert_eq!(ping[0], 255);
    relay.send(standby.seal(&ping)?.into()).await?;
    session::dispatch(&commands, Command::Resume).await;
    assert_eq!(packet(&mut relay, &mut standby).await?, b"\xffPMNODE01");
    relay.send(standby.seal(b"\xffPMNODEOK")?.into()).await?;
    let next = packet(&mut relay, &mut standby).await?;
    assert_eq!(next, media::header(0x32, 3));
    relay
        .send(standby.seal(&[&next[..], KEY].concat())?.into())
        .await?;
    assert_frame(timeout(WAIT, events.recv()).await?.unwrap(), KEY);
    commands.send(Command::Stop).await?;
    timeout(WAIT, task).await???;
    Ok(())
}

async fn pair() -> Result<(Wire, Wire)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let client = TcpStream::connect(listener.local_addr()?).await?;
    Ok((wire(client)?, wire(listener.accept().await?.0)?))
}

async fn packet(w: &mut Wire, cipher: &mut MediaCipher) -> Result<Vec<u8>> {
    let bytes = timeout(Duration::from_secs(5), w.next())
        .await?
        .context("closed")??;
    cipher.open(&bytes)
}

#[tokio::test]
async fn direct_loss_promotes_live_standby_and_requires_new_idr() -> Result<()> {
    for silent in [false, true] {
        sodiumoxide::init().unwrap();
        let (first, direct) = pair().await?;
        let (second, mut relay) = pair().await?;
        let mut direct = Some(direct);
        let rx = kx::SessionKey([5; 32]);
        let tx = kx::SessionKey([6; 32]);
        let mut primary = MediaCipher::new(&tx, &rx, 0);
        let mut backup = MediaCipher::new(&tx, &rx, 1);
        let (events, mut receiver) = session::events(3);
        let controls = receiver.controls();
        let task = tokio::spawn(async move {
            session::native_stream([Some(first), Some(second)], (rx, tx), &events).await
        });
        let w = direct.as_mut().unwrap();
        assert_eq!(packet(w, &mut primary).await?, b"\xffPMNODE01");
        let old = packet(w, &mut primary).await?;
        assert_eq!(old, media::header(0x32, 1));
        assert!(controls.status().ends_with(" direct"));
        w.send(primary.seal(&[&old[..], KEY].concat())?.into())
            .await?;
        assert_frame(timeout(WAIT, receiver.recv()).await?.unwrap(), KEY);
        let mut probes = 0;
        let new = loop {
            let data = packet(&mut relay, &mut backup).await?;
            if data[0] != 255 {
                break data;
            }
            probes += 1;
            assert!(probes <= 5);
            relay.send(backup.seal(&data)?.into()).await?;
            if !silent {
                direct.take();
            }
        };
        assert!(probes > 0);
        assert_eq!(new, media::header(0x32, 2));
        assert_eq!(timeout(WAIT, receiver.recv()).await?, Some(Event::Layout));
        assert_eq!(controls.status(), "-1 -1 0 0 relay");
        for frame in [DELTA, KEY] {
            if frame == KEY {
                assert_eq!(packet(&mut relay, &mut backup).await?, new);
            }
            relay
                .send(backup.seal(&[&new[..], frame].concat())?.into())
                .await?;
        }
        assert_frame(timeout(WAIT, receiver.recv()).await?.unwrap(), KEY);
        drop(relay);
        assert!(timeout(WAIT, task).await??.is_err());
    }
    Ok(())
}

#[tokio::test]
async fn manual_relay_then_auto_preserves_counters_and_ignores_old_replies() -> Result<()> {
    sodiumoxide::init().unwrap();
    let (first, mut direct) = pair().await?;
    let (second, mut relay) = pair().await?;
    let rx = kx::SessionKey([5; 32]);
    let tx = kx::SessionKey([6; 32]);
    let mut d = MediaCipher::new(&tx, &rx, 0);
    let mut r = MediaCipher::new(&tx, &rx, 1);
    let (events, mut receiver) = session::events(3);
    let controls = receiver.controls();
    let task = tokio::spawn(async move {
        session::native_stream([Some(first), Some(second)], (rx, tx), &events).await
    });
    assert_eq!(packet(&mut direct, &mut d).await?, b"\xffPMNODE01");
    let old = packet(&mut direct, &mut d).await?;
    assert_eq!(controls.network(), "3 0 0 -1 -1 0");
    assert!(!controls.switch_node(1, "example.org", &STANDARD.encode([3; 32])));
    assert!(!controls.route(9));
    assert!(controls.route(2));
    assert_eq!(timeout(WAIT, receiver.recv()).await?, Some(Event::Layout));
    let current = packet(&mut relay, &mut r).await?;
    assert_eq!(current, media::header(0x32, 2));
    direct
        .send(d.seal(&[&old[..], KEY, &[99]].concat())?.into())
        .await?;
    relay
        .send(r.seal(&[&current[..], KEY].concat())?.into())
        .await?;
    assert_frame(timeout(WAIT, receiver.recv()).await?.unwrap(), KEY);
    direct.send(d.seal(b"\xffPMNODEOK")?.into()).await?;
    timeout(Duration::from_millis(500), async {
        while controls.network() != "3 2 1 -1 -1 0" {
            tokio::task::yield_now().await;
        }
    })
    .await
    .context("late capability reply lost")?;
    assert!(controls.route(0));
    assert_eq!(timeout(WAIT, receiver.recv()).await?, Some(Event::Layout));
    let next = loop {
        let p = packet(&mut direct, &mut d).await?;
        if p != old && p[0] != 255 {
            break p;
        }
    };
    assert_eq!(next, media::header(0x32, 3));
    direct
        .send(d.seal(&[&next[..], KEY].concat())?.into())
        .await?;
    assert_frame(timeout(WAIT, receiver.recv()).await?.unwrap(), KEY);
    assert_eq!(controls.network(), "3 0 1 -1 -1 0");
    task.abort();
    let _ = task.await;
    assert_eq!(controls.network(), "0 0 0 -1 -1 0");
    Ok(())
}

#[tokio::test]
#[ignore = "requires Docker nodes on 32500 and 32502 and MESH_TEST_PUBLIC_KEY / MESH_TEST_SECOND_KEY"]
async fn node_switch_waits_for_decode_and_rolls_back_with_original_auth() -> Result<()> {
    use mesh_protocol::nodes::{self, Node};
    sodiumoxide::init().unwrap();
    let key = std::env::var("MESH_TEST_PUBLIC_KEY")?;
    let other = std::env::var("MESH_TEST_SECOND_KEY")?;
    let (first, mut host) = pair().await?;
    let rx = kx::SessionKey([7; 32]);
    let tx = kx::SessionKey([8; 32]);
    let auth = (tx.clone(), rx.clone());
    let mut cipher = MediaCipher::new(&tx, &rx, 1);
    let (events, mut receiver) = session::events(4);
    let controls = receiver.controls();
    let task = tokio::spawn(async move {
        session::native_stream([None, Some(first)], (rx, tx), &events).await
    });
    assert_eq!(packet(&mut host, &mut cipher).await?, nodes::CAPABILITY);
    host.send(cipher.seal(nodes::SUPPORTED)?.into()).await?;
    timeout(WAIT, async {
        while controls.network() != "2 0 1 -1 -1 0" {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    let mut previous = 0;
    for (index, address, key, fail) in [
        (1, "127.0.0.1:32502", &other, 1),
        (1, "127.0.0.1:32502", &other, 2),
        (1, "127.0.0.1:32502", &other, 3),
        (1, "127.0.0.1:32502", &other, 0),
        (0, "127.0.0.1:32500", &key, 0),
    ] {
        assert!(controls.switch_node(index, address, key));
        assert!(!controls.switch_node(index, address, key));
        assert!(!controls.route(0));
        let offer = loop {
            let p = packet(&mut host, &mut cipher).await?;
            if p[0] == nodes::OFFER {
                break p;
            }
        };
        if fail == 1 {
            host.send(
                cipher
                    .seal(&[&[nodes::FAILED][..], &offer[1..25], &[1]].concat())?
                    .into(),
            )
            .await?;
            timeout(WAIT, async {
                while !controls.network().contains("未配置") {
                    tokio::task::yield_now().await;
                }
            })
            .await?;
            continue;
        }
        let candidate =
            nodes::accept(Node::parse(address, key).unwrap(), offer, auth.clone()).await?;
        let mut wire = candidate.wire;
        let mut c = MediaCipher::new(&candidate.keys.0, &candidate.keys.1, 1);
        assert_eq!(packet(&mut wire, &mut c).await?, nodes::PROBE);
        wire.send(c.seal(nodes::PROBE)?.into()).await?;
        assert_eq!(timeout(WAIT, receiver.recv()).await?, Some(Event::Layout));
        let req = packet(&mut wire, &mut c).await?;
        wire.send(c.seal(&[&req[..9], KEY].concat())?.into())
            .await?;
        let Some(Event::TrialFrame(id, bytes)) = timeout(WAIT, receiver.recv()).await? else {
            panic!("no trial frame")
        };
        assert_eq!(bytes.as_slice(), KEY);
        assert!(id > previous);
        let id = if fail == 0 && index == 1 {
            let layout = [
                &b"\xffPMSCRN01"[..],
                &req[1..9],
                b"1 0 0 1280 720 1 Display\n",
            ]
            .concat();
            wire.send(c.seal(&layout)?.into()).await?;
            assert_eq!(timeout(WAIT, receiver.recv()).await?, Some(Event::Layout));
            controls.decoded(id.into(), true);
            let fresh = packet(&mut wire, &mut c).await?;
            assert_eq!(fresh, req);
            wire.send(c.seal(&[&fresh[..9], KEY].concat())?.into())
                .await?;
            let Some(Event::TrialFrame(new_id, _)) = timeout(WAIT, receiver.recv()).await? else {
                panic!("old layout committed")
            };
            assert!(new_id > id);
            new_id
        } else {
            id
        };
        controls.decoded(previous.into(), true);
        if previous != 0 {
            let until = tokio::time::Instant::now() + Duration::from_millis(80);
            while let Ok(p) = tokio::time::timeout_at(until, packet(&mut wire, &mut c)).await {
                assert_ne!(p?, nodes::COMMIT);
            }
        }
        previous = id;
        assert!(controls.network().ends_with(&format!(" {index} {id}")));
        if fail != 3 {
            controls.decoded(id.into(), fail == 0);
        }
        if fail != 0 {
            assert_eq!(
                timeout(Duration::from_secs(6), receiver.recv()).await?,
                Some(Event::Layout)
            );
            assert!(controls.network().contains("已恢复"));
            let next = u64::from_le_bytes(req[1..9].try_into()?) + 1;
            let resumed = loop {
                let p = packet(&mut host, &mut cipher).await?;
                if p == media::header(0x32, next) {
                    break p;
                }
                assert!(p[0] == 255 || u64::from_le_bytes(p[1..9].try_into()?) < next);
            };
            host.send(cipher.seal(&[&resumed[..9], KEY].concat())?.into())
                .await?;
            assert_frame(timeout(WAIT, receiver.recv()).await?.unwrap(), KEY);
        } else {
            loop {
                let p = packet(&mut wire, &mut c).await?;
                if p == nodes::COMMIT {
                    break;
                }
            }
            timeout(WAIT, async {
                while controls.network() != format!("2 2 1 {index} -1 0") {
                    tokio::task::yield_now().await;
                }
            })
            .await?;
            host = wire;
            cipher = c;
        }
    }
    task.abort();
    Ok(())
}
