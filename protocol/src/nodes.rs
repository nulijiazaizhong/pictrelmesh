use crate::{
    message,
    transport::{verify, Endpoint},
    Kind, Msg, Public, Wire,
};
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use sodiumoxide::crypto::{hash::sha256, kx};
use std::time::Duration;
use tokio::{net::UdpSocket, time::timeout};

pub const CAPABILITY: &[u8; 9] = b"\xffPMNODE01";
pub const SUPPORTED: &[u8; 9] = b"\xffPMNODEOK";
pub const PROBE: &[u8; 9] = b"\xffPMVERIFY";
pub const COMMIT: &[u8; 9] = b"\xffPMCOMMIT";
pub const OFFER: u8 = 254;
pub const FAILED: u8 = 253;
pub const OFFER_SIZE: usize = 1 + 24 + 32 + 9;
const WAIT: Duration = Duration::from_secs(9);
pub type Keys = (kx::SessionKey, kx::SessionKey);

pub struct Candidate {
    pub wire: Wire,
    pub keys: Keys,
}

#[derive(Clone)]
pub struct Node {
    host: String,
    port: u16,
    pk: Public,
    fingerprint: [u8; 32],
}

fn valid_offer(offer: &[u8]) -> bool {
    offer.len() == OFFER_SIZE && offer[0] == OFFER && offer[57..].iter().all(u8::is_ascii_digit)
}

impl Node {
    pub fn parse(address: &str, key: &str) -> Option<Self> {
        let (host, port) = match address.rsplit_once(':') {
            Some((h, p)) => (h, p.parse::<u16>().ok()?),
            None => (address, 21116),
        };
        if host.is_empty() || !(1..65535).contains(&port) {
            return None;
        }
        let host = host.to_ascii_lowercase();
        let pk = Public::from_slice(&STANDARD.decode(key).ok()?)?;
        let fingerprint = sha256::hash(format!("{host}:{port}/{key}").as_bytes()).0;
        Some(Self {
            host,
            port,
            pk,
            fingerprint,
        })
    }

    pub fn matches_offer(&self, offer: &[u8]) -> bool {
        valid_offer(offer) && self.fingerprint == offer[25..57]
    }

    async fn connect(&self) -> Result<Endpoint> {
        Endpoint::resolve(&self.host, self.port, self.pk).await
    }

    pub async fn register(self, tag: Vec<u8>) -> Result<(Endpoint, UdpSocket, Vec<u8>)> {
        ensure!(tag.len() == 24, "无效的节点切换标识");
        timeout(WAIT, async {
            let endpoint = self.connect().await?;
            let (udp, mut reg) = endpoint.registration().await?;
            for _ in 0..3 {
                endpoint.register(&udp, &mut reg).await?;
                if let Ok(Ok(ack)) = timeout(Duration::from_secs(1), endpoint.receive(&udp)).await {
                    if ack.has_register_peer_response()
                        && ack.challenge == reg.challenge
                        && ack.share_id == reg.share_id
                    {
                        let mut offer = Vec::with_capacity(OFFER_SIZE);
                        offer.push(OFFER);
                        offer.extend(tag);
                        offer.extend(self.fingerprint);
                        offer.extend(reg.share_id.as_bytes());
                        return Ok((endpoint, udp, offer));
                    }
                }
            }
            anyhow::bail!("节点注册失败")
        })
        .await?
    }
}

pub async fn accept(node: Node, offer: Vec<u8>, auth: Keys) -> Result<Candidate> {
    ensure!(node.matches_offer(&offer), "无效的节点切换请求");
    let mut req = message(Kind::PunchHoleRequest(Default::default()));
    req.mut_punch_hole_request().id = std::str::from_utf8(&offer[57..])?.to_owned();
    timeout(WAIT, async {
        let ep = node.connect().await?;
        pair(ep, req, offer[1..25].to_vec(), auth, true).await
    })
    .await?
}

pub async fn wait_for_peer(
    ep: Endpoint,
    udp: UdpSocket,
    offer: Vec<u8>,
    auth: Keys,
) -> Result<Candidate> {
    ensure!(valid_offer(&offer), "无效的节点切换请求");
    timeout(WAIT, async {
        loop {
            let invite = ep.receive(&udp).await?;
            if invite.has_punch_hole()
                && invite.share_id.as_bytes() == &offer[57..]
                && invite.session.len() == 24
            {
                let mut req = message(Kind::PunchHoleSent(Default::default()));
                req.session = invite.session;
                return pair(ep, req, offer[1..25].to_vec(), auth, false).await;
            }
        }
    })
    .await?
}

async fn pair(
    ep: Endpoint,
    mut req: Msg,
    mut tag: Vec<u8>,
    auth: Keys,
    host: bool,
) -> Result<Candidate> {
    let (pk, sk) = kx::gen_keypair();
    req.media_key = pk.0.to_vec();
    let reply = ep.negotiate(req).await?;
    let other = kx::PublicKey::from_slice(&reply.media_key).context("无效的节点会话")?;
    let (a, b) = if host { (pk, other) } else { (other, pk) };
    // Bind the fresh media keys to the already approved peer, independent of the new server.
    tag.extend(reply.session.iter());
    tag.extend(a.0);
    tag.extend(b.0);
    let mut wire = ep.relay(&reply.session).await?;
    verify(&mut wire, &auth, &tag, 2).await?;
    let keys = if host {
        kx::server_session_keys(&pk, &sk, &other)
    } else {
        kx::client_session_keys(&pk, &sk, &other)
    }
    .map_err(|_| anyhow::anyhow!("节点验证失败"))?;
    verify(&mut wire, &keys, &reply.session, 1).await?;
    Ok(Candidate { wire, keys })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{open, packet, parse, recv, seal, send, token, wire};
    use tokio::net::TcpListener;

    async fn listeners() -> Result<(TcpListener, TcpListener, UdpSocket)> {
        // On Windows a free TCP port can be reserved for UDP, and vice versa.
        for _ in 0..32 {
            let port = 20000 + sodiumoxide::randombytes::randombytes_uniform(28000) as u16;
            if let Ok(sockets) = tokio::try_join!(
                TcpListener::bind(("127.0.0.1", port)),
                TcpListener::bind(("127.0.0.1", port + 1)),
                UdpSocket::bind(("127.0.0.1", port)),
            ) {
                return Ok(sockets);
            }
        }
        anyhow::bail!("无法分配本机测试节点的 TCP 和 UDP 端口")
    }
    use futures_util::{SinkExt, StreamExt};
    use sodiumoxide::crypto::box_;

    #[test]
    fn matches_trusted_node_by_address_port_and_public_key() {
        sodiumoxide::init().unwrap();
        let key = STANDARD.encode([1; 32]);
        let fingerprint = |host: &str, key: &str| Node::parse(host, key).unwrap().fingerprint;
        let expected = fingerprint("east.example.com", &key);
        assert_eq!(expected, fingerprint("EAST.example.com:21116", &key));
        assert_ne!(expected, fingerprint("east.example.com:21117", &key));
        assert_ne!(expected, fingerprint("west.example.com", &key));
        assert_ne!(
            expected,
            fingerprint("east.example.com", &STANDARD.encode([2; 32]))
        );
    }

    #[tokio::test]
    async fn rejects_invalid_profiles_tags_and_offers() {
        sodiumoxide::init().unwrap();
        let key = STANDARD.encode([1; 32]);
        for address in ["", ":21116", "a:", "a:0", "a:65535", "a:65536", "a:xyz"] {
            assert!(Node::parse(address, &key).is_none(), "{address}");
        }
        for invalid in [
            "!",
            "",
            &STANDARD.encode([1; 31]),
            &STANDARD.encode([1; 33]),
        ] {
            assert!(Node::parse("a", invalid).is_none());
        }
        let node = Node::parse("127.0.0.1", &key).unwrap();
        assert!(node.clone().register(vec![0; 23]).await.is_err());
        let auth = (kx::SessionKey([1; 32]), kx::SessionKey([2; 32]));
        let mut offer = vec![OFFER];
        offer.extend([0; 24]);
        offer.extend(node.fingerprint);
        offer.extend(b"123456789");
        assert!(node.matches_offer(&offer));
        for invalid in [vec![], offer[..65].to_vec(), vec![0; 67]] {
            assert!(!node.matches_offer(&invalid));
            assert!(accept(node.clone(), invalid, auth.clone()).await.is_err());
        }
    }

    #[tokio::test]
    async fn repeated_pairing_binds_fresh_directional_keys_to_one_approval() -> Result<()> {
        sodiumoxide::init().unwrap();
        let (pk, sk) = box_::gen_keypair();
        let (signal, relay, udp) = listeners().await?;
        let node = Node::parse(&signal.local_addr()?.to_string(), &STANDARD.encode(pk.0)).unwrap();
        let auth = (kx::SessionKey([1; 32]), kx::SessionKey([2; 32]));
        let mut previous = auth.clone();
        for _ in 0..2 {
            let tag = token();
            let clients = async {
                let (ep, socket, offer) = node.clone().register(tag.clone()).await?;
                assert_eq!(offer.len(), 66);
                assert_eq!(offer[0], 254);
                assert_eq!(offer[1..25], tag);
                let host_auth = (auth.1.clone(), auth.0.clone());
                let (viewer, host) = tokio::try_join!(
                    wait_for_peer(ep, socket, offer.clone(), auth.clone()),
                    accept(node.clone(), offer, host_auth),
                )?;
                assert_eq!(viewer.keys.0, host.keys.1);
                assert_eq!(viewer.keys.1, host.keys.0);
                assert_ne!(viewer.keys.0, viewer.keys.1);
                assert_ne!(viewer.keys.0, previous.0);
                assert_ne!(viewer.keys.1, previous.1);
                previous = viewer.keys;
                Ok::<_, anyhow::Error>(())
            };
            let server = async {
                let mut buf = [0; 2048];
                let (len, addr) = udp.recv_from(&mut buf).await?;
                let (viewer, reg) = open(parse(&buf[..len])?, &sk, None)?;
                let mut ack = message(Kind::RegisterPeerResponse(Default::default()));
                ack.challenge = reg.challenge;
                ack.share_id = reg.share_id.clone();
                udp.send_to(&packet(&seal(&ack, &viewer, &sk)?)?, addr)
                    .await?;
                let mut a = wire(signal.accept().await?.0)?;
                let (host, req) = open(recv(&mut a).await?, &sk, None)?;
                assert_eq!(req.punch_hole_request().id, reg.share_id);
                let mut invite = message(Kind::PunchHole(Default::default()));
                invite.share_id = reg.share_id;
                invite.session = token();
                udp.send_to(&packet(&seal(&invite, &viewer, &sk)?)?, addr)
                    .await?;
                let mut b = wire(signal.accept().await?.0)?;
                let (_, sent) = open(recv(&mut b).await?, &sk, Some(viewer))?;
                assert!(sent.has_punch_hole_sent());
                assert_eq!(sent.session, invite.session);
                let binding = [&tag[..], &invite.session, &req.media_key, &sent.media_key].concat();
                for (w, peer, challenge, media_key) in [
                    (&mut a, host, req.challenge, sent.media_key),
                    (&mut b, viewer, sent.challenge, req.media_key),
                ] {
                    let mut reply = message(Kind::PunchHoleResponse(Default::default()));
                    reply.challenge = challenge;
                    reply.session = invite.session.clone();
                    reply.media_key = media_key;
                    send(w, &seal(&reply, &peer, &sk)?).await?;
                }
                let mut a = wire(relay.accept().await?.0)?;
                let mut b = wire(relay.accept().await?.0)?;
                let mut keys = Vec::new();
                for w in [&mut a, &mut b] {
                    let (peer, ticket) = open(recv(w).await?, &sk, None)?;
                    assert_eq!(ticket.session, invite.session);
                    keys.push(if peer == host { &auth.0 } else { &auth.1 });
                    send(w, &message(Kind::RelayResponse(Default::default()))).await?;
                }
                for round in 0..2 {
                    let left = a.next().await.unwrap()?;
                    let right = b.next().await.unwrap()?;
                    if round == 0 {
                        crate::media::verify_proof(&left, &binding, 2, keys[0])?;
                        crate::media::verify_proof(&right, &binding, 2, keys[1])?;
                    }
                    a.send(right.freeze()).await?;
                    b.send(left.freeze()).await?;
                }
                Ok::<_, anyhow::Error>(())
            };
            timeout(Duration::from_secs(5), async {
                tokio::try_join!(clients, server)
            })
            .await??;
        }
        Ok(())
    }
}
