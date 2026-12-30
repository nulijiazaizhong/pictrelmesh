use crate::{
    media, message, open, packet, parse, recv, seal, send, token, wire, Kind, Msg, Public, Secret,
    Wire,
};
use anyhow::{bail, ensure, Context, Result};
use futures_util::{SinkExt, StreamExt};
use sodiumoxide::{
    crypto::{box_, kx},
    randombytes::randombytes_uniform,
};
use std::{future::Future, net::SocketAddr, time::Duration};
use tokio::{
    net::{lookup_host, TcpListener, TcpSocket, TcpStream, UdpSocket},
    time::timeout,
};

const WAIT: Duration = Duration::from_secs(6);

pub struct Endpoint {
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
    pub async fn resolve(hostname: &str, port: u16, pk: Public) -> Result<Self> {
        ensure!(
            !hostname.is_empty() && (1..65535).contains(&port),
            "请填写服务器地址及有效端口"
        );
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

    pub async fn registration(&self) -> Result<(UdpSocket, Msg)> {
        let udp = UdpSocket::bind("0.0.0.0:0").await?;
        udp.connect(self.server).await?;
        let mut reg = message(Kind::RegisterPk(Default::default()));
        reg.share_id = (100_000_000 + randombytes_uniform(900_000_000)).to_string();
        Ok((udp, reg))
    }

    pub async fn register(&self, udp: &UdpSocket, reg: &mut Msg) -> Result<()> {
        reg.challenge = token();
        udp.send(&packet(&seal(reg, &self.pk, &self.sk)?)?).await?;
        Ok(())
    }

    pub async fn receive(&self, udp: &UdpSocket) -> Result<Msg> {
        let mut buf = [0; 2048];
        let n = udp.recv(&mut buf).await?;
        Ok(open(parse(&buf[..n])?, &self.sk, Some(self.pk))?.1)
    }

    pub async fn negotiate(&self, mut req: Msg) -> Result<Msg> {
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

    pub async fn relay(&self, session: &[u8]) -> Result<Wire> {
        let target = SocketAddr::new(self.server.ip(), self.server.port() + 1);
        let mut w = wire(TcpStream::connect(target).await?)?;
        let mut req = message(Kind::RequestRelay(Default::default()));
        req.session = session.to_vec();
        send(&mut w, &seal(&req, &self.pk, &self.sk)?).await?;
        ensure!(recv(&mut w).await?.has_relay_response(), "中转配对失败");
        Ok(w)
    }

    pub async fn reject(&self, mut req: Msg) -> Result<()> {
        req.challenge = token();
        timeout(WAIT, async {
            let mut channel = wire(TcpStream::connect(self.server).await?)?;
            send(&mut channel, &seal(&req, &self.pk, &self.sk)?).await
        })
        .await?
    }

    pub async fn symmetric(&self) -> bool {
        matches!(
            timeout(Duration::from_secs(2), nat(self.server)).await,
            Ok(Ok(true))
        )
    }

    pub async fn connect(
        &self,
        mut req: Msg,
        symmetric: bool,
        host: bool,
        on_sent: impl Future<Output = ()>,
        on_approved: impl Future<Output = ()>,
    ) -> Result<([Option<Wire>; 2], (kx::SessionKey, kx::SessionKey))> {
        let mut control = wire(
            timeout(
                WAIT,
                socket(SocketAddr::from(([0; 4], 0)))
                    .context("无法创建节点连接")?
                    .connect(self.server),
            )
            .await
            .context("连接节点超时")?
            .context("无法连接节点，请检查服务器地址、端口和网络权限")?,
        )
        .context("无法初始化节点连接")?;
        let local = control.get_ref().local_addr().context("无法获取本机地址")?;
        let listener = TcpListener::bind(SocketAddr::new(local.ip(), 0))
            .await
            .context("无法建立本地监听，请检查网络权限")?;
        let (public, secret) = kx::gen_keypair();
        req.media_key = public.0.to_vec();
        req.challenge = token();
        req.local_endpoint = listener
            .local_addr()
            .context("无法获取监听地址")?
            .to_string();
        if symmetric {
            req.force_relay = true;
        }
        timeout(WAIT, send(&mut control, &seal(&req, &self.pk, &self.sk)?))
            .await
            .context("发送配对请求超时")?
            .context("无法向节点发送配对请求")?;
        on_sent.await;
        let response = timeout(Duration::from_secs(38), recv(&mut control))
            .await
            .context("等待回应超时")?
            .context("请求结束，请检查公钥或重新发起连接")?;
        let (_, answer) = open(response, &self.sk, Some(self.pk))?;
        ensure!(
            answer.has_punch_hole_response() && answer.challenge == req.challenge,
            "无效的服务器响应"
        );
        let failure = &answer.punch_hole_response().other_failure;
        if !failure.is_empty() {
            bail!("{failure}");
        }
        ensure!(
            answer.session.len() == 24 && (!host || answer.session == req.session),
            "无效的会话票据"
        );
        let keys = if host {
            let other = kx::PublicKey::from_slice(&answer.media_key).context("无效的会话公钥")?;
            kx::server_session_keys(&public, &secret, &other)
                .map_err(|_| anyhow::anyhow!("会话密钥协商失败"))?
        } else {
            media::client_keys(&public, &secret, &answer.media_key)?
        };
        drop(control);
        on_approved.await;
        let connect_direct = async {
            ensure!(!answer.force_relay, "服务端要求中转");
            let mut w = direct(host, &answer, local, listener).await?;
            verify(&mut w, &keys, &answer.session, 0).await?;
            Ok::<_, anyhow::Error>(w)
        };
        let connect_relay = async {
            let mut w = self
                .relay(&answer.session)
                .await
                .context("中转配对失败，请检查节点中转端口")?;
            verify(&mut w, &keys, &answer.session, 1).await?;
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
        Ok(([primary, standby], keys))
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

pub async fn verify(
    w: &mut Wire,
    keys: &(kx::SessionKey, kx::SessionKey),
    session: &[u8],
    route: u8,
) -> Result<()> {
    let (rx, tx) = keys;
    w.send(media::proof(session, route, tx)?.into())
        .await
        .context("发送会话验证失败")?;
    let peer = w
        .next()
        .await
        .context("对方已退出")?
        .context("接收会话验证失败")?;
    media::verify_proof(&peer, session, route, rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    async fn listeners() -> Result<(TcpListener, TcpListener)> {
        for _ in 0..16 {
            let signal = TcpListener::bind("127.0.0.1:0").await?;
            if let Some(port) = signal.local_addr()?.port().checked_add(1) {
                if let Ok(relay) = TcpListener::bind(("127.0.0.1", port)).await {
                    return Ok((signal, relay));
                }
            }
        }
        bail!("无法分配相邻回环端口")
    }

    #[tokio::test]
    async fn invalid_answers_and_denials_never_trigger_approval() -> Result<()> {
        sodiumoxide::init().unwrap();
        let (pk, sk) = box_::gen_keypair();
        let (signal, _relay) = listeners().await?;
        let ep = Endpoint::resolve("127.0.0.1", signal.local_addr()?.port(), pk).await?;
        for reason in [
            "服务器公钥",
            "响应",
            "会话",
            "会话公钥",
            "分享者拒绝了观看请求",
        ] {
            let mut req = message(Kind::PunchHoleRequest(Default::default()));
            req.mut_punch_hole_request().id = "123456789".into();
            let server = async {
                let mut control = wire(signal.accept().await?.0)?;
                let (viewer, request) = open(recv(&mut control).await?, &sk, None)?;
                let mut answer = message(Kind::PunchHoleResponse(Default::default()));
                answer.challenge = request.challenge;
                answer.session = token();
                answer.media_key = kx::gen_keypair().0 .0.to_vec();
                let mut signer = &sk;
                let other = box_::gen_keypair().1;
                match reason {
                    "服务器公钥" => signer = &other,
                    "响应" => answer.challenge.clear(),
                    "会话" => answer.session.truncate(23),
                    "会话公钥" => answer.media_key.clear(),
                    _ => answer.mut_punch_hole_response().other_failure = reason.into(),
                }
                send(&mut control, &seal(&answer, &viewer, signer)?).await
            };
            let (sent, result) = tokio::join!(
                server,
                ep.connect(req, false, false, async {}, async {
                    panic!("invalid approval")
                })
            );
            sent?;
            let error = result.err().context("错误响应被接受")?;
            assert!(error.to_string().contains(reason), "{error}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn nat_timeout_keeps_direct_eligible() -> Result<()> {
        sodiumoxide::init().unwrap();
        let (signal, _relay) = listeners().await?;
        let ep = Endpoint::resolve(
            "127.0.0.1",
            signal.local_addr()?.port(),
            box_::gen_keypair().0,
        )
        .await?;
        let start = Instant::now();
        assert!(!timeout(Duration::from_secs(4), ep.symmetric()).await?);
        assert!(start.elapsed() >= Duration::from_millis(1900));
        Ok(())
    }

    #[derive(PartialEq)]
    enum Mode {
        Both,
        Forced,
        SilentDirect,
        WrongProof,
    }

    async fn pairing(mode: Mode) -> Result<()> {
        sodiumoxide::init().unwrap();
        let (pk, sk) = box_::gen_keypair();
        let (signal, relay) = listeners().await?;
        let direct = TcpListener::bind("127.0.0.1:0").await?;
        let ep = Endpoint::resolve("127.0.0.1", signal.local_addr()?.port(), pk).await?;
        let mut req = message(Kind::PunchHoleRequest(Default::default()));
        req.mut_punch_hole_request().id = "123456789".into();
        let session = token();
        let mut approved = false;
        let viewer = ep.connect(req, false, false, async {}, async { approved = true });
        let server = async {
            let mut control = wire(signal.accept().await?.0)?;
            let (peer, request) = open(recv(&mut control).await?, &sk, None)?;
            assert_eq!(request.punch_hole_request().id, "123456789");
            assert_eq!(request.challenge.len(), 24);
            let (public, secret) = kx::gen_keypair();
            let other = kx::PublicKey::from_slice(&request.media_key).unwrap();
            let (rx, tx) = kx::server_session_keys(&public, &secret, &other).unwrap();
            let mut answer = message(Kind::PunchHoleResponse(Default::default()));
            answer.session = session.clone();
            answer.media_key = public.0.to_vec();
            answer.challenge = request.challenge;
            answer.local_endpoint = direct.local_addr()?.to_string();
            answer.force_relay = mode == Mode::Forced;
            send(&mut control, &seal(&answer, &peer, &sk)?).await?;
            let lan = async {
                if answer.force_relay {
                    assert!(timeout(Duration::from_millis(200), direct.accept())
                        .await
                        .is_err());
                } else {
                    let mut w = wire(direct.accept().await?.0)?;
                    media::verify_proof(&w.next().await.unwrap()?, &session, 0, &rx)?;
                    if mode == Mode::SilentDirect {
                        assert!(w.next().await.is_none());
                    } else {
                        let route = u8::from(mode == Mode::WrongProof);
                        w.send(media::proof(&session, route, &tx)?.into()).await?;
                    }
                }
                Ok::<_, anyhow::Error>(())
            };
            let backup = async {
                let mut w = wire(relay.accept().await?.0)?;
                let (_, ticket) = open(recv(&mut w).await?, &sk, Some(peer))?;
                assert!(ticket.has_request_relay());
                assert_eq!(ticket.session, session);
                send(&mut w, &message(Kind::RelayResponse(Default::default()))).await?;
                media::verify_proof(&w.next().await.unwrap()?, &session, 1, &rx)?;
                let route = u8::from(mode != Mode::WrongProof);
                w.send(media::proof(&session, route, &tx)?.into()).await?;
                Ok::<_, anyhow::Error>(())
            };
            tokio::try_join!(lan, backup)?;
            Ok::<_, anyhow::Error>((tx, rx))
        };
        let start = Instant::now();
        let (result, server_keys) = timeout(Duration::from_secs(5), async {
            tokio::join!(viewer, server)
        })
        .await?;
        let expected = server_keys?;
        assert!(approved);
        if mode == Mode::WrongProof {
            assert!(result.err().unwrap().to_string().contains("验证失败"));
        } else {
            let ([primary, standby], keys) = result?;
            assert_eq!(keys, expected);
            assert_eq!(primary.is_some(), mode == Mode::Both);
            assert_eq!(standby.unwrap().get_ref().peer_addr()?, relay.local_addr()?);
            if mode == Mode::SilentDirect {
                assert!(start.elapsed() >= Duration::from_millis(2900));
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn one_approval_verifies_both_routes() -> Result<()> {
        pairing(Mode::Both).await
    }

    #[tokio::test]
    async fn forced_relay_skips_direct() -> Result<()> {
        pairing(Mode::Forced).await
    }

    #[tokio::test]
    async fn silent_direct_proof_expires_with_verified_relay() -> Result<()> {
        pairing(Mode::SilentDirect).await
    }

    #[tokio::test]
    async fn swapped_route_proofs_are_rejected() -> Result<()> {
        pairing(Mode::WrongProof).await
    }
}
