use crate::{room::Admission, video, App};
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{stream::FuturesUnordered, StreamExt};
use mesh_protocol::*;
use sodiumoxide::{
    crypto::{box_, kx},
    randombytes::randombytes_uniform,
};
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::{Duration, Instant},
};
use tokio::{
    net::{lookup_host, TcpListener, TcpSocket, TcpStream, UdpSocket},
    time::timeout,
};

const WAIT: Duration = Duration::from_secs(6);

pub(crate) struct Endpoint {
    server: SocketAddr,
    pk: Public,
    sk: Secret,
}

fn socket(addr: SocketAddr) -> Result<TcpSocket> {
    let s = TcpSocket::new_v4()?;
    s.set_reuseaddr(true)?;
    s.bind(addr)?;
    Ok(s)
}

async fn nat(addr: SocketAddr) -> Result<bool> {
    let mut local = SocketAddr::from(([0; 4], 0));
    let mut ports = [0; 2];
    for (i, p) in ports.iter_mut().enumerate() {
        let mut w = wire(
            socket(local)?
                .connect(SocketAddr::new(addr.ip(), addr.port() + i as u16))
                .await?,
        )?;
        local = w.get_ref().local_addr()?;
        send(&mut w, &message(Kind::TestNatRequest(Default::default()))).await?;
        *p = recv(&mut w).await?.test_nat_response().port;
        ensure!(*p > 0);
    }
    Ok(ports[0] != ports[1])
}

impl Endpoint {
    pub(crate) async fn resolve(hostname: &str, port: u16, pk: Public) -> Result<Self> {
        let server = timeout(WAIT, lookup_host((hostname, port)))
            .await
            .context("域名解析超时")?
            .context("域名解析失败")?
            .find(SocketAddr::is_ipv4)
            .context("请使用 IPv4 地址或对应域名")?;
        Ok(Self {
            server,
            pk,
            sk: box_::gen_keypair().1,
        })
    }

    pub(crate) async fn registration(&self) -> Result<(UdpSocket, Msg)> {
        let udp = UdpSocket::bind("0.0.0.0:0").await?;
        udp.connect(self.server).await?;
        let mut reg = message(Kind::RegisterPk(Default::default()));
        reg.share_id = (100_000_000 + randombytes_uniform(900_000_000)).to_string();
        Ok((udp, reg))
    }

    pub(crate) async fn register(&self, udp: &UdpSocket, reg: &mut Msg) -> Result<()> {
        reg.challenge = token();
        udp.send(&packet(&seal(reg, &self.pk, &self.sk)?)?).await?;
        Ok(())
    }

    pub(crate) async fn receive(&self, udp: &UdpSocket) -> Result<Msg> {
        let mut buf = [0; 2048];
        let n = udp.recv(&mut buf).await?;
        Ok(open(parse(&buf[..n])?, &self.sk, Some(self.pk))?.1)
    }

    async fn serve(&self, app: &App, symmetric: bool) -> Result<()> {
        let (udp, mut reg) = self.registration().await?;
        reg.room = true;
        let mut sessions = FuturesUnordered::new();
        let mut registered = false;
        let mut legacy = false;
        let mut last = Instant::now();
        let mut tick = tokio::time::interval(Duration::from_secs(3));
        loop {
            tokio::select! {
                _=tick.tick()=>{
                    if last.elapsed()>=Duration::from_secs(9) {
                        ensure!(!sessions.is_empty(),"注册失败，请检查服务器公钥和 UDP 端口");
                        app.show("sharing offline");
                    }
                    self.register(&udp,&mut reg).await?;
                }
                result=sessions.next(), if !sessions.is_empty()=>{
                    if let Some(Err(error))=result { eprintln!("观看连接结束：{error}"); }
                }
                result=self.receive(&udp)=>{
                    let msg=result?;
                    if msg.share_id!=reg.share_id {continue;}
                    if msg.has_register_peer_response() && msg.challenge==reg.challenge {
                        last=Instant::now();
                        registered=true;
                        legacy = !msg.room;
                        reg.set_register_peer(Default::default());
                        app.show(&format!("sharing {}",reg.share_id));
                    } else if registered && msg.has_punch_hole() && msg.session.len()==24 {
                        if legacy {
                            app.show("sharing legacy");
                            return self.invited(app,symmetric,msg).await;
                        }
                        if sessions.len() < 32 { sessions.push(self.invited(app,symmetric,msg)); }
                    }
                }
            }
        }
    }

    pub(crate) async fn negotiate(&self, mut req: Msg) -> Result<Msg> {
        let mut channel = wire(TcpStream::connect(self.server).await?)?;
        req.challenge = token();
        req.force_relay = true;
        send(&mut channel, &seal(&req, &self.pk, &self.sk)?).await?;
        let (_, reply) = open(recv(&mut channel).await?, &self.sk, Some(self.pk))?;
        ensure!(
            reply.has_punch_hole_response()
                && reply.challenge == req.challenge
                && reply.session.len() == 24
                && (req.session.is_empty() || req.session == reply.session),
            "节点配对失败"
        );
        Ok(reply)
    }

    pub(crate) async fn relay(&self, session: &[u8]) -> Result<Wire> {
        let target = SocketAddr::new(self.server.ip(), self.server.port() + 1);
        let mut w = wire(TcpStream::connect(target).await?)?;
        let mut req = message(Kind::RequestRelay(Default::default()));
        req.session = session.to_vec();
        send(&mut w, &seal(&req, &self.pk, &self.sk)?).await?;
        ensure!(recv(&mut w).await?.has_relay_response(), "中转配对失败");
        Ok(w)
    }
}

async fn direct(
    host: bool,
    answer: &Msg,
    local: SocketAddr,
    listener: TcpListener,
) -> Result<Wire> {
    if !answer.local_endpoint.is_empty() {
        if host {
            return wire(listener.accept().await?.0);
        }
        let target: SocketAddr = answer.local_endpoint.parse()?;
        ensure!(target.is_ipv4() && target.port() >= 1024);
        return wire(TcpStream::connect(target).await?);
    }
    drop(listener);
    let target: SocketAddr = answer.public_endpoint.parse()?;
    ensure!(target.is_ipv4() && target.port() >= 1024);
    let s = socket(local)?;
    wire(s.connect(target).await?)
}

pub async fn run(app: &App, server: &str, key: &str, id: &str) -> Result<()> {
    let (hostname, port) = match server.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().context("端口格式错误")?),
        None => (server, 21116),
    };
    ensure!(
        !hostname.is_empty() && (1..65535).contains(&port),
        "请填写服务器地址及有效端口"
    );
    let pk = Public::from_slice(&STANDARD.decode(key).context("公钥格式错误")?)
        .context("公钥长度错误")?;
    let ep = Endpoint::resolve(hostname, port, pk).await?;
    let addr = ep.server;
    let host = id.is_empty();
    let symmetric = matches!(
        timeout(Duration::from_secs(2), nat(addr)).await,
        Ok(Ok(true))
    );
    if host {
        return ep.serve(app, symmetric).await;
    }
    ensure!(
        id.len() == 9 && id.bytes().all(|b| b.is_ascii_digit()),
        "请输入 9 位分享 ID"
    );
    let mut req = message(Kind::PunchHoleRequest(Default::default()));
    req.mut_punch_hole_request().id = id.to_owned();
    app.show("asking");
    connect(&ep, app, req, symmetric, None).await
}

impl Endpoint {
    async fn invited(&self, app: &App, symmetric: bool, invite: Msg) -> Result<()> {
        let mut req = message(Kind::PunchHoleSent(Default::default()));
        req.session = invite.session;
        let admission = app
            .room
            .lock()
            .unwrap()
            .admit(invite.public_endpoint, &req.session);
        let Admission::Seat(id, decision, stop) = admission else {
            if matches!(admission, Admission::Duplicate) {
                return Ok(());
            }
            req.full = true;
            return self.reject(req).await;
        };
        let approved = matches!(
            timeout(Duration::from_secs(30), decision).await,
            Ok(Ok(true))
        );
        let result = if approved {
            tokio::select! {
                biased;
                _=stop=>Ok(()),
                result=connect(self,app,req,symmetric,Some(id))=>result,
            }
        } else {
            self.reject(req).await
        };
        app.room.lock().unwrap().remove(id);
        result
    }

    async fn reject(&self, mut req: Msg) -> Result<()> {
        req.challenge = token();
        timeout(WAIT, async {
            let mut channel = wire(TcpStream::connect(self.server).await?)?;
            send(&mut channel, &seal(&req, &self.pk, &self.sk)?).await
        })
        .await?
    }
}

async fn connect(
    ep: &Endpoint,
    app: &App,
    mut req: Msg,
    symmetric: bool,
    viewer: Option<u32>,
) -> Result<()> {
    let host = viewer.is_some();
    let addr = ep.server;
    let pk = ep.pk;
    let mut control = wire(
        timeout(
            WAIT,
            socket(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0))?.connect(addr),
        )
        .await
        .context("连接服务器超时")??,
    )?;
    let local = control.get_ref().local_addr()?;
    let listener = TcpListener::bind(SocketAddr::new(local.ip(), 0)).await?;
    let (public, secret) = kx::gen_keypair();
    req.media_key = public.0.to_vec();
    req.challenge = token();
    req.local_endpoint = listener.local_addr()?.to_string();
    if symmetric {
        req.force_relay = true;
    }
    send(&mut control, &seal(&req, &pk, &ep.sk)?).await?;
    let response = timeout(Duration::from_secs(38), recv(&mut control))
        .await
        .context("等待回应超时")?
        .context("请求结束，请检查公钥或重新发起连接")?;
    let (_, answer) = open(response, &ep.sk, Some(pk))?;
    ensure!(
        answer.has_punch_hole_response() && answer.challenge == req.challenge,
        "无效的服务器响应"
    );
    let failure = &answer.punch_hole_response().other_failure;
    if !failure.is_empty() {
        bail!("{failure}");
    }
    ensure!(answer.session.len() == 24 && (!host || answer.session == req.session));
    let other = kx::PublicKey::from_slice(&answer.media_key).context("无效的会话公钥")?;
    let keys = if host {
        kx::server_session_keys(&public, &secret, &other)
    } else {
        kx::client_session_keys(&public, &secret, &other)
    }
    .map_err(|_| anyhow::anyhow!("会话密钥协商失败"))?;
    drop(control);
    if !host {
        app.show("connecting");
    }
    let connect_direct = async {
        ensure!(!answer.force_relay, "服务端要求中转");
        let mut w = direct(host, &answer, local, listener).await?;
        video::verify(&mut w, &keys, &answer.session, 0).await?;
        Ok::<_, anyhow::Error>(w)
    };
    let connect_relay = async {
        let mut w = ep.relay(&answer.session).await?;
        video::verify(&mut w, &keys, &answer.session, 1).await?;
        Ok::<_, anyhow::Error>(w)
    };
    // The server issues a single short-lived pairing ticket per approval.
    let (direct_result, relay_result) = tokio::join!(
        timeout(Duration::from_secs(3), connect_direct),
        timeout(WAIT, connect_relay)
    );
    let primary = direct_result.ok().and_then(Result::ok);
    let relay = relay_result.context("中转连接超时").and_then(|r| r);
    let standby = if primary.is_some() {
        relay.ok()
    } else {
        Some(relay?)
    };
    let links = video::Links::new([primary, standby], keys, host);
    if let Some(id) = viewer {
        video::capture(links, app, id).await
    } else {
        video::render(links, app).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires the local Docker server and an unlocked Windows desktop"]
    async fn direct_unavailable_falls_back_to_relay() -> Result<()> {
        sodiumoxide::init().unwrap();
        let server = "127.0.0.1:21116";
        let key = std::env::var("MESH_TEST_PUBLIC_KEY")?;
        let app = App::default();
        *app.display.lock().unwrap() = Some(crate::gdi::primary());
        let viewer = async {
            let ep = Endpoint {
                server: server.parse()?,
                pk: Public::from_slice(&STANDARD.decode(&key)?).unwrap(),
                sk: box_::gen_keypair().1,
            };
            let id = loop {
                if let Some(id) = app.status.lock().unwrap().strip_prefix("sharing ") {
                    break id.to_string();
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            };
            let (public, secret) = kx::gen_keypair();
            let mut req = message(Kind::PunchHoleRequest(Default::default()));
            req.mut_punch_hole_request().id = id;
            req.challenge = token();
            req.media_key = public.0.to_vec();
            req.local_endpoint = "127.0.0.1:12345".into();
            let mut control = wire(TcpStream::connect(ep.server).await?)?;
            send(&mut control, &seal(&req, &ep.pk, &ep.sk)?).await?;
            loop {
                if app.room.lock().unwrap().snapshot().contains("request") {
                    app.room.lock().unwrap().act(1, 1);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            let (_, answer) = open(recv(&mut control).await?, &ep.sk, Some(ep.pk))?;
            ensure!(!answer.force_relay && !answer.local_endpoint.is_empty());
            let other = kx::PublicKey::from_slice(&answer.media_key).unwrap();
            let keys = kx::client_session_keys(&public, &secret, &other).unwrap();
            let mut w = ep.relay(&answer.session).await?;
            video::verify(&mut w, &keys, &answer.session, 1).await?;
            let watcher = App::default();
            let links = video::Links::new([None, Some(w)], keys, false);
            tokio::select! {
                result=video::render(links,&watcher)=>{result?; bail!("viewer stopped");},
                _=async {while watcher.frame.lock().unwrap().is_none(){tokio::time::sleep(Duration::from_millis(25)).await;}}=>{}
            }
            assert!(app.room.lock().unwrap().snapshot().contains(" relay "));
            Ok::<_, anyhow::Error>(())
        };
        tokio::select! {
            result=run(&app,server,&key,"")=> {result?;bail!("host stopped");},
            result=timeout(Duration::from_secs(15),viewer)=>result?,
        }
    }
}
