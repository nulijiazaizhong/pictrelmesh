pub use crate::pull::Frame;
use crate::pull::Pull;
use anyhow::{anyhow, bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{SinkExt, StreamExt};
use mesh_protocol::{
    media::{self, MediaCipher},
    message,
    transport::Endpoint,
    Kind, Public, Wire,
};
use sodiumoxide::crypto::kx;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    net::TcpStream,
    sync::{mpsc, Notify},
    time::{interval_at, sleep_until, timeout, Instant, MissedTickBehavior},
};
use tokio_tungstenite::{
    connect_async_tls_with_config,
    tungstenite::{
        client::IntoClientRequest, handshake::client::Request, protocol::WebSocketConfig, Message,
    },
    MaybeTlsStream, WebSocketStream,
};

const LIMIT: usize = 16 * 1024 * 1024;
const WAIT: Duration = Duration::from_secs(8);
const RELAY: u8 = 1;
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum Command {
    Suspend = 1,
    Resume = 2,
    Refresh = 3,
    Stop = 4,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Waiting,
    Negotiating,
    Frame(Frame),
    TrialFrame(u32, Frame),
    Layout,
    Blank,
    Ended,
    Disconnected(String),
    Error(String),
}

#[derive(Debug, Clone, Copy)]
struct Disconnected(&'static str);

impl std::fmt::Display for Disconnected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

struct Queue {
    items: Mutex<VecDeque<Event>>,
    space: Notify,
    capacity: usize,
    pull: Mutex<Pull>,
    network: Mutex<paths::Network>,
    changed: Notify,
}

pub struct Controls(Arc<Queue>);

impl Controls {
    pub fn configure(&self, quality: i32, fps: i32, screen: i32) -> bool {
        let mut pull = self.0.pull.lock().unwrap();
        if self.0.network.lock().unwrap().trial != 0 || !pull.configure(quality, fps, screen) {
            return false;
        }
        discard_video(&mut self.0.items.lock().unwrap());
        self.0.space.notify_one();
        self.0.changed.notify_one();
        true
    }

    pub fn status(&self) -> String {
        self.0.pull.lock().unwrap().status()
    }

    pub fn report(&self, width: i32, height: i32, fps: i32) {
        self.0.pull.lock().unwrap().report(width, height, fps);
        self.0.changed.notify_one();
    }
}

pub struct EventSender {
    queue: Arc<Queue>,
    ready: mpsc::Sender<()>,
}

impl Drop for EventSender {
    fn drop(&mut self) {
        *self.queue.network.lock().unwrap() = paths::Network::default();
    }
}

pub struct EventReceiver {
    queue: Arc<Queue>,
    ready: mpsc::Receiver<()>,
}

pub fn events(capacity: usize) -> (EventSender, EventReceiver) {
    assert!(capacity > 0);
    let queue = Arc::new(Queue {
        items: Mutex::default(),
        space: Notify::new(),
        pull: Mutex::new(Pull::new()),
        network: Mutex::default(),
        changed: Notify::new(),
        capacity,
    });
    let (tx, rx) = mpsc::channel(1);
    (
        EventSender {
            queue: queue.clone(),
            ready: tx,
        },
        EventReceiver { queue, ready: rx },
    )
}

impl EventReceiver {
    pub fn controls(&self) -> Controls {
        Controls(self.queue.clone())
    }

    pub async fn recv(&mut self) -> Option<Event> {
        loop {
            if let Some(event) = self.queue.items.lock().unwrap().pop_front() {
                self.queue.space.notify_one();
                return Some(event);
            }
            self.ready.recv().await?;
        }
    }
}

fn discard_frames(items: &mut VecDeque<Event>) {
    items.retain(|e| !matches!(e, Event::Frame(_) | Event::TrialFrame(..)));
}

fn discard_video(items: &mut VecDeque<Event>) {
    discard_frames(items);
    items.retain(|e| *e != Event::Blank);
}

impl EventSender {
    fn has_room(&self, items: &VecDeque<Event>, pending: u64) -> bool {
        // Layout has its own slot. An empty video queue can use the full RTT window.
        let used = items.len() - usize::from(items.contains(&Event::Layout));
        used == 0 || used + (pending as usize) < self.queue.capacity
    }

    fn has_space(&self, pending: u64) -> bool {
        self.has_room(&self.queue.items.lock().unwrap(), pending)
    }

    async fn send(&self, event: Event) {
        while !self.has_space(0) {
            self.queue.space.notified().await;
        }
        self.queue.items.lock().unwrap().push_back(event);
        let _ = self.ready.try_send(());
    }

    fn video(&self, event: Event, burst_limit: usize) -> bool {
        let mut items = self.queue.items.lock().unwrap();
        match &event {
            Event::Blank => discard_video(&mut items),
            Event::Layout => discard_frames(&mut items),
            Event::Frame(frame) | Event::TrialFrame(_, frame) if frame.key => {
                discard_frames(&mut items);
            }
            _ => {}
        }
        if event == Event::Layout {
            if items.contains(&Event::Layout) {
                return true;
            }
        } else if !self.has_room(&items, 0) {
            // Only absorb replies already in flight. The normal pull threshold stays small.
            let frame_bytes = |e: &Event| match e {
                Event::Frame(f) | Event::TrialFrame(_, f) => f.as_slice().len(),
                _ => 0,
            };
            if items.iter().filter(|e| frame_bytes(e) > 0).count() >= burst_limit
                || frame_bytes(&event) == 0
                || items.iter().map(frame_bytes).sum::<usize>() + frame_bytes(&event) > LIMIT
            {
                discard_frames(&mut items);
                return false;
            }
        }
        items.push_back(event);
        let _ = self.ready.try_send(());
        true
    }
}

pub async fn dispatch(commands: &mpsc::Sender<Command>, command: Command) {
    if commands.send(command).await.is_ok() {
        drop(commands.reserve_many(commands.max_capacity()).await);
    }
}

pub async fn run(
    origin: &str,
    id: &str,
    commands: mpsc::Receiver<Command>,
    events: EventSender,
) -> Result<()> {
    run_with(
        origin,
        id,
        commands,
        events,
        #[cfg(test)]
        None,
    )
    .await
}

pub async fn run_node(
    address: &str,
    key: &str,
    id: &str,
    commands: mpsc::Receiver<Command>,
    events: EventSender,
) -> Result<()> {
    let viewer = async {
        ensure!(
            id.len() == 9 && id.bytes().all(|b| b.is_ascii_digit()),
            "请输入 9 位数字"
        );
        let (host, port) = match address.rsplit_once(':') {
            Some((host, port)) => (host, port.parse::<u16>().context("节点端口格式错误")?),
            None => (address, 21116),
        };
        ensure!(
            !host.is_empty() && (1..65535).contains(&port),
            "请填写有效的节点地址和端口"
        );
        let pk = Public::from_slice(&STANDARD.decode(key).context("节点公钥格式错误")?)
            .context("节点公钥长度错误")?;
        let ep = Endpoint::resolve(host, port, pk).await?;
        let symmetric = ep.symmetric().await;
        let mut req = message(Kind::PunchHoleRequest(Default::default()));
        req.mut_punch_hole_request().id = id.to_owned();
        let (paths, keys) = ep
            .connect(
                req,
                symmetric,
                false,
                events.send(Event::Waiting),
                events.send(Event::Negotiating),
            )
            .await?;
        native_stream(paths, keys, &events).await
    };
    drive(commands, &events, viewer).await
}

pub(crate) async fn run_with(
    origin: &str,
    id: &str,
    commands: mpsc::Receiver<Command>,
    events: EventSender,
    #[cfg(test)] connector: Option<tokio_tungstenite::Connector>,
) -> Result<()> {
    #[cfg(not(test))]
    let connector = None;
    let viewer = async {
        let request = request(origin, id)?;
        let config = WebSocketConfig::default()
            .max_frame_size(Some(LIMIT))
            .max_message_size(Some(LIMIT));
        let connect = connect_async_tls_with_config(request, Some(config), true, connector);
        let (mut ws, _) = timeout(WAIT, connect)
            .await
            .context("连接服务器超时")?
            .context("无法建立安全连接，请检查网络和服务器证书")?;
        let cipher = negotiate(&mut ws, id, &events).await?;
        stream(Link::web(ws, cipher), None, None, &events).await
    };
    drive(commands, &events, viewer).await
}

async fn drive(
    mut commands: mpsc::Receiver<Command>,
    events: &EventSender,
    session: impl std::future::Future<Output = Result<()>>,
) -> Result<()> {
    let viewer = async {
        let result = match sodiumoxide::init() {
            Ok(()) => session.await,
            Err(()) => Err(anyhow!("无法初始化会话加密")),
        };
        let terminal = match &result {
            Ok(()) => Event::Ended,
            Err(error) if error.is::<Disconnected>() => Event::Disconnected(error.to_string()),
            Err(error) => Event::Error(error.to_string()),
        };
        discard_video(&mut events.queue.items.lock().unwrap());
        events.send(terminal).await;
        result
    };
    tokio::pin!(viewer);
    // Keep in-progress writes intact on refresh. Stop or either channel closing drops the whole socket.
    loop {
        tokio::select! {
            biased;
            _ = events.ready.closed() => return Ok(()),
            command = std::future::poll_fn(|cx| {
                // poll_recv wakes dispatch on another thread. Hold both locks until the command is applied.
                let mut pull = events.queue.pull.lock().unwrap();
                let mut items = events.queue.items.lock().unwrap();
                let command = std::task::ready!(commands.poll_recv(cx));
                discard_video(&mut items);
                events.queue.space.notify_one();
                let result = match command {
                    None | Some(Command::Stop) => None,
                    Some(Command::Suspend) => {
                        pull.suspended = true;
                        pull.report = None;
                        Some(Ok(()))
                    }
                    Some(command) => {
                        if command == Command::Resume { pull.suspended = false; }
                        Some(pull.reset())
                    }
                };
                std::task::Poll::Ready(result)
            }) => {
                let Some(result) = command else { return Ok(()) };
                result?;
                events.queue.changed.notify_one();
            }
            result = &mut viewer => return result,
        }
    }
}

fn request(origin: &str, id: &str) -> Result<Request> {
    ensure!(
        id.len() == 9 && id.bytes().all(|b| b.is_ascii_digit()),
        "请输入 9 位数字"
    );
    let authority = origin
        .strip_prefix("https://")
        .context("请使用 HTTPS 站点")?;
    let (host, port) = authority
        .split_once(':')
        .map_or((authority, None), |(h, p)| (h, Some(p)));
    ensure!(
        !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
            && port
                .is_none_or(|p| p.bytes().all(|b| b.is_ascii_digit())
                    && p.parse::<u16>().is_ok_and(|n| n > 0)),
        "无效的服务器地址"
    );
    let mut request = format!("wss://{authority}/ws")
        .into_client_request()
        .context("无效的服务器地址")?;
    request
        .headers_mut()
        .insert("Origin", origin.parse().context("无效的服务器地址")?);
    Ok(request)
}

async fn send(ws: &mut Socket, msg: Message) -> Result<()> {
    timeout(WAIT, ws.send(msg))
        .await
        .context("发送超时")?
        .context("服务器连接已断开")
}

async fn receive(ws: &mut Socket) -> Result<Message> {
    loop {
        let message = ws
            .next()
            .await
            .context("服务器连接已断开")?
            .context("服务器连接已断开")?;
        if !matches!(message, Message::Ping(_) | Message::Pong(_)) {
            return Ok(message);
        }
    }
}

async fn negotiate(ws: &mut Socket, id: &str, events: &EventSender) -> Result<MediaCipher> {
    let (pk, sk) = kx::gen_keypair();
    send(
        ws,
        Message::text(format!("view {id} {}", STANDARD.encode(pk.0))),
    )
    .await?;
    events.send(Event::Waiting).await;
    let reply = timeout(Duration::from_secs(40), receive(ws))
        .await
        .context("等待分享者确认超时")??;
    ensure!(!reply.is_close(), "服务器连接已断开");
    let Message::Text(text) = reply else {
        bail!("无效的服务器响应")
    };
    ensure!(text.len() <= 512, "无效的服务器响应");
    if let Some(reason) = text.strip_prefix("error ") {
        bail!(
            "{}",
            match reason {
                "分享 ID 已失效或对方离线"
                | "分享者正在处理其他请求"
                | "观看人数已达上限，请稍后再试"
                | "分享者拒绝了观看请求或请求已超时" => reason,
                _ => "观看请求失败，请重新申请",
            }
        );
    }
    let (ticket, key) = text
        .strip_prefix("ready ")
        .and_then(|s| s.split_once(' '))
        .context("无效的服务器响应")?;
    let session = STANDARD.decode(ticket).context("无效会话")?;
    ensure!(session.len() == 24, "无效会话");
    let peer = STANDARD.decode(key).context("无效的会话公钥")?;
    let (rx, tx) = media::client_keys(&pk, &sk, &peer)?;
    drop(sk);
    events.send(Event::Negotiating).await;
    send(ws, Message::binary(media::proof(&session, RELAY, &tx)?)).await?;
    let reply = timeout(WAIT, receive(ws)).await.context("会话验证超时")??;
    ensure!(!reply.is_close(), "服务器连接已断开");
    let Message::Binary(packet) = reply else {
        bail!("无效的会话响应")
    };
    media::verify_proof(&packet, &session, RELAY, &rx)?;
    Ok(MediaCipher::new(&rx, &tx, RELAY))
}

#[path = "paths.rs"]
mod paths;
pub(crate) use paths::native_stream;
use paths::{stream, Link};
