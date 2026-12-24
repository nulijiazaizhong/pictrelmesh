use crate::{video, App};
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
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

struct Endpoint {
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
    async fn invite(&self, app: &App) -> Result<Msg> {
        let udp = UdpSocket::bind("0.0.0.0:0").await?;
        udp.connect(self.server).await?;
        let mut reg = message(Kind::RegisterPk(Default::default()));
        reg.share_id = (100_000_000 + randombytes_uniform(900_000_000)).to_string();
        let mut last = Instant::now();
        let mut tick = tokio::time::interval(Duration::from_secs(3));
        let mut buf = [0; 2048];
        loop {
            tokio::select! {
                _=tick.tick()=>{
                    ensure!(last.elapsed()<Duration::from_secs(9),"注册失败，请检查服务器公钥和 UDP 端口");
                    reg.challenge=token();
                    udp.send(&packet(&seal(&reg,&self.pk,&self.sk)?)?).await?;
                }
                n=udp.recv(&mut buf)=>{
                    let (_,msg)=open(parse(&buf[..n?])?,&self.sk,Some(self.pk))?;
                    if msg.share_id!=reg.share_id {continue;}
                    if msg.has_register_peer_response() && msg.challenge==reg.challenge {
                        last=Instant::now();
                        reg.set_register_peer(Default::default());
                        app.show(&format!("waiting {}",reg.share_id));
                    } else if msg.has_punch_hole() && msg.session.len()==24 {
                        return Ok(msg);
                    }
                }
            }
        }
    }

    async fn relay(&self, session: &[u8]) -> Result<Wire> {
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
    let addr = timeout(WAIT, lookup_host((hostname, port)))
        .await
        .context("域名解析超时")?
        .context("域名解析失败")?
        .find(SocketAddr::is_ipv4)
        .context("请使用 IPv4 地址或对应域名")?;
    let ep = Endpoint {
        server: addr,
        pk,
        sk: box_::gen_keypair().1,
    };
    let host = id.is_empty();
    let symmetric = matches!(
        timeout(Duration::from_secs(2), nat(addr)).await,
        Ok(Ok(true))
    );
    let mut req;
    let mut approved = true;
    if host {
        let invite = ep.invite(app).await?;
        approved = app.approve(&invite.public_endpoint).await?;
        req = message(Kind::PunchHoleSent(Default::default()));
        req.session = invite.session;
    } else {
        ensure!(
            id.len() == 9 && id.bytes().all(|b| b.is_ascii_digit()),
            "请输入 9 位分享 ID"
        );
        req = message(Kind::PunchHoleRequest(Default::default()));
        req.mut_punch_hole_request().id = id.to_owned();
        app.show("asking");
    }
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
    if approved {
        req.media_key = public.0.to_vec();
    }
    req.challenge = token();
    req.local_endpoint = listener.local_addr()?.to_string();
    if symmetric {
        req.force_relay = true;
    }
    send(&mut control, &seal(&req, &pk, &ep.sk)?).await?;
    if !approved {
        return Ok(());
    }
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
    app.show("connecting");
    let mut direct_wire = None;
    if !answer.force_relay {
        let attempt = async {
            let mut w = direct(host, &answer, local, listener).await?;
            video::verify(&mut w, &keys, &answer.session).await?;
            Ok::<_, anyhow::Error>(w)
        };
        if let Ok(Ok(w)) = timeout(Duration::from_secs(2), attempt).await {
            direct_wire = Some(w);
        }
    }
    let (mut w, mode) = if let Some(w) = direct_wire {
        (w, "direct")
    } else {
        let mut w = timeout(Duration::from_secs(13), ep.relay(&answer.session))
            .await
            .context("中转连接超时")??;
        timeout(WAIT, video::verify(&mut w, &keys, &answer.session))
            .await
            .context("会话验证超时")??;
        (w, "relay")
    };
    w.codec_mut().set_max_packet_length(4 * 1024 * 1024);
    if host {
        app.show(&format!("sharing {mode}"));
        video::capture(w, keys.1).await
    } else {
        app.show(&format!("viewing {mode}"));
        video::render(w, keys.0, app).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;

    #[tokio::test]
    #[ignore = "requires the local Docker server and an unlocked Windows desktop"]
    async fn direct_unavailable_falls_back_to_relay() -> Result<()> {
        sodiumoxide::init().unwrap();
        let server = "127.0.0.1:21116";
        let key = std::env::var("MESH_TEST_PUBLIC_KEY")?;
        let app = App::default();
        let viewer = async {
            let ep = Endpoint {
                server: server.parse()?,
                pk: Public::from_slice(&STANDARD.decode(&key)?).unwrap(),
                sk: box_::gen_keypair().1,
            };
            let id = loop {
                if let Some(id) = app.status.lock().unwrap().strip_prefix("waiting ") {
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
                if let Some(tx) = app.decision.lock().unwrap().take() {
                    tx.send(true).unwrap();
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            let (_, answer) = open(recv(&mut control).await?, &ep.sk, Some(ep.pk))?;
            ensure!(!answer.force_relay && !answer.local_endpoint.is_empty());
            let other = kx::PublicKey::from_slice(&answer.media_key).unwrap();
            let keys = kx::client_session_keys(&public, &secret, &other).unwrap();
            let mut w = ep.relay(&answer.session).await?;
            video::verify(&mut w, &keys, &answer.session).await?;
            w.codec_mut().set_max_packet_length(4 * 1024 * 1024);
            ensure!(w.next().await.context("missing video")??.len() > 16);
            assert_eq!(app.status.lock().unwrap().as_str(), "sharing relay");
            Ok::<_, anyhow::Error>(())
        };
        tokio::select! {
            result=run(&app,server,&key,"")=> {result?;bail!("host stopped");},
            result=timeout(Duration::from_secs(15),viewer)=>result?,
        }
    }
}
