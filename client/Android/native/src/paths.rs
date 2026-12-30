use super::*;
use mesh_protocol::nodes::{self, Keys};
#[path = "network.rs"]
mod network;
pub(crate) use network::Network;
use network::{Pairing, Step};

enum Channel {
    Web(Box<Socket>),
    Tcp(Wire),
}

pub(super) struct Link {
    channel: Channel,
    cipher: MediaCipher,
    route: &'static str,
    last: Instant,
}

impl Link {
    pub(super) fn web(ws: Socket, cipher: MediaCipher) -> Self {
        Self {
            channel: Channel::Web(Box::new(ws)),
            cipher,
            route: "web",
            last: Instant::now(),
        }
    }

    fn tcp(mut wire: Wire, keys: &Keys, route: u8) -> Self {
        wire.codec_mut().set_max_packet_length(LIMIT);
        Self {
            channel: Channel::Tcp(wire),
            cipher: MediaCipher::new(&keys.0, &keys.1, route),
            route: if route == RELAY { "relay" } else { "direct" },
            last: Instant::now(),
        }
    }

    fn mask(&self) -> i32 {
        match self.route {
            "direct" => 1,
            "relay" => 2,
            _ => 0,
        }
    }

    async fn write(&mut self, data: &[u8]) -> Result<()> {
        let packet = self.cipher.seal(data)?;
        match &mut self.channel {
            Channel::Web(ws) => send(ws, Message::binary(packet))
                .await
                .context(Disconnected("服务器连接已断开")),
            Channel::Tcp(w) => timeout(Duration::from_secs(2), w.send(packet.into()))
                .await
                .context(Disconnected("发送超时"))?
                .context(Disconnected("观看连接已断开")),
        }
    }

    async fn read(&mut self) -> Result<Option<Vec<u8>>> {
        let disconnected = Disconnected("分享已结束或连接已中断，请重新申请观看");
        let data = match &mut self.channel {
            Channel::Web(ws) => match receive(ws).await.context(disconnected)? {
                Message::Close(_) => return Ok(None),
                Message::Binary(packet) => self.cipher.open(&packet)?,
                _ => bail!("无效的画面数据"),
            },
            Channel::Tcp(w) => {
                let packet = w
                    .next()
                    .await
                    .context(disconnected)?
                    .context(disconnected)?;
                self.cipher.open(&packet)?
            }
        };
        self.last = Instant::now();
        Ok(Some(data))
    }
}

pub(crate) async fn native_stream(
    [direct, relay]: [Option<Wire>; 2],
    keys: Keys,
    events: &EventSender,
) -> Result<()> {
    let mut standby = relay.map(|w| Link::tcp(w, &keys, RELAY));
    let active = direct
        .map(|w| Link::tcp(w, &keys, 0))
        .or_else(|| standby.take())
        .context("无法建立观看连接")?;
    stream(active, standby, Some(keys), events).await
}

struct Trial {
    deadline: Instant,
    old_relay: Option<Link>,
    was_direct: bool,
}

impl EventSender {
    fn change_path(&self, link: &Link) -> Result<()> {
        let mut pull = self.queue.pull.lock().unwrap();
        pull.change_path(link.route)?;
        self.video(Event::Layout, 0);
        Ok(())
    }

    fn publish(&self, data: Vec<u8>, testing: bool) -> Result<()> {
        let mut pull = self.queue.pull.lock().unwrap();
        if let Some(event) = pull.receive(data)? {
            let event = match event {
                Event::Frame(frame) if testing => {
                    Event::TrialFrame(self.queue.network.lock().unwrap().trial, frame)
                }
                Event::Layout | Event::Blank if testing => {
                    self.queue.network.lock().unwrap().new_trial()?;
                    event
                }
                event => event,
            };
            if !self.video(event, pull.burst_limit()) {
                pull.reset()?;
                if testing {
                    self.queue.network.lock().unwrap().new_trial()?;
                    self.video(Event::Layout, 0);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[tokio::test(start_paused = true)]
async fn burst_retains_in_flight_references_without_pulling_more() -> Result<()> {
    let (tx, mut rx) = events(3);
    tx.video(Event::Layout, 0);
    let ping = tx.queue.pull.lock().unwrap().ping();
    tokio::time::advance(Duration::from_millis(150)).await;
    tx.publish(ping.to_vec(), false)?;
    let mut packets = vec![];
    for n in 0..11 {
        let mut p = tx.queue.pull.lock().unwrap().request(true).unwrap();
        if n == 0 {
            p.extend([0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 2, 0, 0, 1, 0x65, 3]);
        } else {
            p.extend([0, 0, 1, 0x41, n]);
        }
        packets.push(p);
    }
    let fast = tx.queue.pull.lock().unwrap().ping();
    tokio::time::advance(Duration::from_millis(20)).await;
    tx.publish(fast.to_vec(), false)?;
    for p in packets {
        tx.publish(p, false)?;
    }
    assert!(!tx.has_space(0));
    drop(tx);
    assert_eq!(rx.recv().await, Some(Event::Layout));
    for n in 0..11 {
        let Some(Event::Frame(frame)) = rx.recv().await else {
            panic!("lost frame {n}")
        };
        if n != 0 {
            assert_eq!(frame.as_slice()[4], n);
        }
    }
    Ok(())
}

#[cfg(test)]
#[tokio::test]
async fn overflow_during_trial_invalidates_delayed_decode() -> Result<()> {
    let (tx, mut rx) = events(1);
    tx.queue.network.lock().unwrap().new_trial()?;
    for n in 0..2 {
        let mut packet = tx.queue.pull.lock().unwrap().request(true).unwrap();
        if n == 0 {
            packet.extend([0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 2, 0, 0, 1, 0x65, 3]);
        } else {
            packet.extend([0, 0, 1, 0x41, 1]);
        }
        tx.publish(packet, true)?;
    }
    rx.controls().decoded(1, true);
    assert!(tx.queue.network.lock().unwrap().decoded.is_none());
    drop(tx);
    assert_eq!(rx.recv().await, Some(Event::Layout));
    Ok(())
}

#[cfg(test)]
#[tokio::test]
async fn overflow_after_pause_preserves_controls_and_requests_new_epoch() -> Result<()> {
    let (tx, mut rx) = events(2);
    let epoch = 1u64.to_le_bytes();
    tx.publish([&b"\xffPMPAUSE1"[..], &epoch].concat(), false)?;
    tx.publish(
        [&b"\xffPMSCRN01"[..], &epoch, b"1 0 0 1280 720 1"].concat(),
        false,
    )?;
    let key = &[0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 2, 0, 0, 1, 0x65, 3][..];
    for payload in [key, key, &[0, 0, 1, 0x41, 5]] {
        let mut packet = tx.queue.pull.lock().unwrap().request(true).unwrap();
        packet.extend_from_slice(payload);
        tx.publish(packet, false)?;
    }
    let next = tx.queue.pull.lock().unwrap().request(true).unwrap();
    assert_eq!(next, media::header(0x32, 2));
    drop(tx);
    assert_eq!(rx.recv().await, Some(Event::Blank));
    assert_eq!(rx.recv().await, Some(Event::Layout));
    assert_eq!(rx.recv().await, None);
    Ok(())
}

#[cfg(test)]
#[tokio::test]
async fn trial_idr_replaces_full_backlog_but_keeps_controls_and_trial() -> Result<()> {
    let (tx, mut rx) = events(3);
    let epoch = 1u64.to_le_bytes();
    tx.publish(
        [&b"\xffPMSCRN01"[..], &epoch, b"1 0 0 1280 720 1"].concat(),
        true,
    )?;
    tx.publish([&b"\xffPMPAUSE1"[..], &epoch].concat(), true)?;
    let key = &[0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 2, 0, 0, 1, 0x65, 3][..];
    let fresh = [key, &[4]].concat();
    let delta = &[0, 0, 1, 0x41, 5][..];
    for payload in [key, key, delta, &fresh, delta] {
        let mut packet = tx.queue.pull.lock().unwrap().request(true).unwrap();
        packet.extend_from_slice(payload);
        tx.publish(packet, true)?;
    }
    drop(tx);
    assert_eq!(rx.recv().await, Some(Event::Layout));
    assert_eq!(rx.recv().await, Some(Event::Blank));
    for payload in [&fresh[..], delta] {
        let Some(Event::TrialFrame(id, frame)) = rx.recv().await else {
            panic!("missing trial frame");
        };
        assert_eq!(id, 2);
        assert_eq!(frame.as_slice(), payload);
    }
    assert_eq!(rx.recv().await, None);
    Ok(())
}

pub(super) async fn stream(
    mut active: Link,
    mut standby: Option<Link>,
    auth: Option<Keys>,
    events: &EventSender,
) -> Result<()> {
    let queue = &events.queue;
    queue.pull.lock().unwrap().route = active.route;
    let second = Duration::from_secs(1);
    let mut probe = interval_at(Instant::now() + second, second);
    probe.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut pairing = Pairing::default();
    let mut trial: Option<Trial> = None;
    let mut check = auth.is_some();
    loop {
        let (due, suspended) = {
            let pull = queue.pull.lock().unwrap();
            (pull.due, pull.suspended)
        };
        let (mode, request, decoded) = {
            let mut n = queue.network.lock().unwrap();
            n.mask = active.mask() | standby.as_ref().map_or(0, Link::mask);
            if n.mask & n.mode != n.mode {
                n.mode = 0;
            }
            (n.mode, n.requested.take(), n.decoded.take())
        };
        if let Some(node) = request {
            pairing.start(node);
        }
        if suspended && pairing.task.take().is_some() {
            queue.network.lock().unwrap().finish("切换已取消");
        }
        if trial.is_none() && ((mode == 2) != (active.route == "relay")) {
            if let Some(backup) = standby.as_mut() {
                std::mem::swap(&mut active, backup);
                events.change_path(&active)?;
                probe.reset();
                continue;
            }
        }
        let idle = if standby.is_some() {
            Duration::from_secs(3)
        } else {
            WAIT
        };
        let deadline = trial.as_ref().map_or(active.last + idle, |t| t.deadline);
        let result = if check && !suspended {
            check = false;
            active.write(nodes::CAPABILITY).await
        } else if trial.is_some() && (suspended || decoded.is_some()) {
            if !suspended
                && decoded == Some(true)
                && Instant::now() < deadline
                && active.write(nodes::COMMIT).await.is_ok()
            {
                trial = None;
                queue.network.lock().unwrap().finish("");
                continue;
            }
            Err(anyhow!("新节点试播失败"))
        } else {
            tokio::select! {
                biased;
                _ = sleep_until(deadline) => Err(anyhow!(Disconnected("接收画面超时，请重新申请"))),
                _ = queue.changed.notified() => {
                    let report = queue.pull.lock().unwrap().report.take();
                    let Some(data) = report else { continue };
                    active.write(&data).await
                }
                step=async {pairing.task.as_mut().unwrap().await}, if pairing.task.is_some()=>{
                    pairing.task=None;
                    match step {
                        Ok(Step::Registered(ep,udp,offer))=>{
                            if let Err(error) = active.write(&offer).await {
                                queue.network.lock().unwrap().finish("原线路已断开，请重试");
                                Err(error)
                            }else{
                                pairing.verify(ep,udp,offer,auth.as_ref().unwrap().clone());
                                continue;
                            }
                        }
                        Ok(Step::Verified(link))=>{
                            let was_direct = active.route == "direct";
                            let old = std::mem::replace(&mut active, link);
                            let old_relay = if was_direct { standby.replace(old) } else { Some(old) };
                            trial = Some(Trial {
                                deadline: Instant::now() + Duration::from_secs(4),
                                old_relay, was_direct,
                            });
                            queue.network.lock().unwrap().new_trial()?;
                            events.change_path(&active)?;
                            probe.reset();
                            continue;
                        }
                        Err(_)=>{
                            queue.network.lock().unwrap().finish("新节点连接失败，请检查地址、公钥和网络");
                            continue;
                        }
                    }
                }
                _ = probe.tick() => {
                    if let Some(backup) = &mut standby {
                        let keepalive = media::header(255, 0);
                        if backup.last.elapsed() >= Duration::from_secs(4)
                            || !matches!(timeout(Duration::from_millis(20), backup.write(&keepalive)).await, Ok(Ok(()))) {
                            standby = None;
                        }
                    }
                    let ping = queue.pull.lock().unwrap().ping();
                    active.write(&ping).await
                }
                _ = sleep_until(due), if !suspended => {
                    let packet = {
                        let mut pull = queue.pull.lock().unwrap();
                        let space = events.has_space(pull.waiting);
                        pull.request(space)
                    };
                    let Some(packet) = packet else {continue};
                    active.write(&packet).await
                }
                packet = async { standby.as_mut().unwrap().read().await }, if standby.is_some() => {
                    // A former active link may still deliver old frames. Drain them in cipher order.
                    match packet {
                        Ok(Some(data)) if data == nodes::SUPPORTED => queue.network.lock().unwrap().supported = true,
                        Ok(Some(_)) => (),
                        _ => standby = None,
                    }
                    continue;
                }
                packet = active.read() => match packet {
                    Ok(None) => return Ok(()),
                    Ok(Some(data)) => {
                        if auth.is_some() && data==nodes::SUPPORTED {
                            queue.network.lock().unwrap().supported=true;
                            continue;
                        }
                        if auth.is_some() && data[0]==nodes::FAILED {
                            if pairing.task.is_some() && data.get(1..25)==Some(pairing.tag.as_slice()) {
                                pairing.task=None;
                                queue.network.lock().unwrap().finish(if data.get(25)==Some(&1){"分享端未配置相同节点，请核对地址和公钥"}else{"分享端连接目标节点失败"});
                            }
                            continue;
                        }
                        let result = events.publish(data, trial.is_some());
                        if trial.is_none() { result?; continue; }
                        result
                    }
                    Err(error) => Err(error),
                },
            }
        };
        if let Err(error) = result {
            if let Some(t) = trial.take() {
                let direct = standby.take();
                let (first, second) = if t.was_direct {
                    (direct, t.old_relay)
                } else {
                    (t.old_relay, direct)
                };
                standby = second;
                active = first.or_else(|| standby.take()).ok_or(error)?;
                active.last = Instant::now();
                if let Some(link) = &mut standby {
                    link.last = Instant::now();
                }
                queue
                    .network
                    .lock()
                    .unwrap()
                    .finish("新节点试播失败，已恢复原线路");
            } else {
                active = standby.take().ok_or(error)?;
                let mut n = queue.network.lock().unwrap();
                n.mode = 0;
                if pairing.task.take().is_some() {
                    n.finish("原线路已断开，请重试");
                }
                check = !n.supported;
            }
            events.change_path(&active)?;
            probe.reset();
        }
    }
}
