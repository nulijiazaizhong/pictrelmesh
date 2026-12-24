use crate::{session::Endpoint, video, App, INSTANCE};
use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use mesh_protocol::{message, token, Kind, Msg, Public, Wire};
use sodiumoxide::crypto::{hash::sha256, kx};
use std::{
    ffi::{c_char, CStr},
    time::Duration,
};
use tokio::{net::UdpSocket, task::JoinSet, time::timeout};

pub const CAPABILITY: &[u8; 9] = b"\xffPMNODE01";
pub const SUPPORTED: &[u8; 9] = b"\xffPMNODEOK";
pub const OFFER: u8 = 254;
pub const FAILED: u8 = 253;
pub const OFFER_SIZE: usize = 1 + 24 + 32 + 9;
const WAIT: Duration = Duration::from_secs(9);
type Keys = (kx::SessionKey, kx::SessionKey);

#[derive(Clone)]
struct Node {
    host: String,
    port: u16,
    pk: Public,
    fingerprint: [u8; 32],
}

impl Node {
    fn parse(address: &str, key: &str) -> Option<Self> {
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
    async fn connect(&self) -> Result<Endpoint> {
        Endpoint::resolve(&self.host, self.port, self.pk).await
    }
}

#[derive(Default)]
pub struct Nodes {
    profiles: Vec<(i32, Node)>,
    active: i32,
    pub supported: bool,
    requested: Option<i32>,
    pending: Option<i32>,
    error: &'static str,
}

impl Nodes {
    pub fn switching(&self) -> bool {
        self.pending.is_some()
    }
    pub fn status(&self) -> String {
        format!(
            "{} {} {} {}",
            self.active,
            self.pending.unwrap_or(-1),
            u8::from(self.supported),
            self.error
        )
    }
    pub fn finish(&mut self, index: i32) {
        self.active = index;
        self.pending = None;
        self.error = "";
    }
    pub fn fail(&mut self, reason: &'static str) {
        self.pending = None;
        self.error = reason;
    }
}

#[no_mangle]
unsafe extern "C" fn mesh_add_node(
    index: i32,
    address: *const c_char,
    key: *const c_char,
    initial: i32,
) {
    let Some(node) = Node::parse(
        &CStr::from_ptr(address).to_string_lossy(),
        &CStr::from_ptr(key).to_string_lossy(),
    ) else {
        return;
    };
    if let Some(app) = INSTANCE.lock().unwrap().as_ref() {
        let mut nodes = app.nodes.lock().unwrap();
        nodes.profiles.push((index, node));
        if initial == 1 {
            nodes.active = index;
        }
    }
}

#[no_mangle]
pub extern "C" fn mesh_switch_node(index: i32) -> i32 {
    let app = INSTANCE.lock().unwrap();
    let Some(app) = app.as_ref() else { return 0 };
    let mut nodes = app.nodes.lock().unwrap();
    if !nodes.supported
        || nodes.pending.is_some()
        || !nodes.profiles.iter().any(|(i, _)| *i == index)
    {
        return 0;
    }
    nodes.requested = Some(index);
    nodes.pending = Some(index);
    nodes.error = "";
    1
}

pub struct Candidate {
    pub wire: Wire,
    pub keys: Keys,
}

pub enum Event {
    Registered(Endpoint, UdpSocket, Vec<u8>),
    Ready(Candidate),
}

#[derive(Default)]
pub struct Switch {
    pub tasks: JoinSet<Result<Event>>,
    pub tag: Vec<u8>,
    pub index: i32,
    pub route: usize,
}

impl Switch {
    pub fn start(&mut self, app: &App) {
        let mut nodes = app.nodes.lock().unwrap();
        let Some(index) = nodes.requested.take() else {
            return;
        };
        let Some((_, node)) = nodes.profiles.iter().find(|(i, _)| *i == index).cloned() else {
            nodes.fail("节点配置无效");
            return;
        };
        self.index = index;
        self.tag = token();
        let mut offer = self.message(OFFER);
        offer.extend(node.fingerprint);
        self.tasks.spawn(async move {
            timeout(WAIT, async {
                let endpoint = node.connect().await?;
                let (udp, mut reg) = endpoint.registration().await?;
                for _ in 0..3 {
                    endpoint.register(&udp, &mut reg).await?;
                    if let Ok(Ok(ack)) =
                        timeout(Duration::from_secs(1), endpoint.receive(&udp)).await
                    {
                        if ack.has_register_peer_response()
                            && ack.challenge == reg.challenge
                            && ack.share_id == reg.share_id
                        {
                            offer.extend(reg.share_id.as_bytes());
                            return Ok(Event::Registered(endpoint, udp, offer));
                        }
                    }
                }
                anyhow::bail!("节点注册失败")
            })
            .await?
        });
    }

    pub fn message(&self, kind: u8) -> Vec<u8> {
        let mut data = vec![kind];
        data.extend(&self.tag);
        data
    }

    pub fn accept(&mut self, app: &App, route: usize, offer: &[u8], auth: Keys) -> bool {
        if offer.len() != OFFER_SIZE || !self.tasks.is_empty() {
            return false;
        }
        let mut nodes = app.nodes.lock().unwrap();
        let Some((index, node)) = nodes
            .profiles
            .iter()
            .find(|(_, n)| n.fingerprint == offer[25..57])
            .cloned()
        else {
            return false;
        };
        let Some(id) = std::str::from_utf8(&offer[57..])
            .ok()
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
        else {
            return false;
        };
        let mut req = message(Kind::PunchHoleRequest(Default::default()));
        req.mut_punch_hole_request().id = id.to_owned();
        self.index = index;
        self.route = route;
        self.tag = offer[1..25].to_vec();
        nodes.pending = Some(index);
        let tag = self.tag.clone();
        self.tasks.spawn(async move {
            timeout(WAIT, async {
                let ep = node.connect().await?;
                pair(ep, req, tag, auth, true).await
            })
            .await?
        });
        true
    }

    pub fn wait_for_peer(&mut self, ep: Endpoint, udp: UdpSocket, offer: &[u8], auth: Keys) {
        let id = offer[57..].to_vec();
        let tag = self.tag.clone();
        self.tasks.spawn(async move {
            timeout(WAIT, async {
                loop {
                    let invite = ep.receive(&udp).await?;
                    if invite.has_punch_hole()
                        && invite.share_id.as_bytes() == id
                        && invite.session.len() == 24
                    {
                        let mut req = message(Kind::PunchHoleSent(Default::default()));
                        req.session = invite.session;
                        return pair(ep, req, tag, auth, false).await;
                    }
                }
            })
            .await?
        });
    }
}

async fn pair(
    ep: Endpoint,
    mut req: Msg,
    mut tag: Vec<u8>,
    auth: Keys,
    host: bool,
) -> Result<Event> {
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
    video::verify(&mut wire, &auth, &tag, 2).await?;
    let keys = if host {
        kx::server_session_keys(&pk, &sk, &other)
    } else {
        kx::client_session_keys(&pk, &sk, &other)
    }
    .map_err(|_| anyhow::anyhow!("节点验证失败"))?;
    video::verify(&mut wire, &keys, &reply.session, 1).await?;
    Ok(Event::Ready(Candidate { wire, keys }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session;
    use tokio::time::sleep;

    #[test]
    fn matches_trusted_node_by_address_port_and_public_key() {
        let key = STANDARD.encode([1u8; 32]);
        let fingerprint = |host: &str, key: &str| Node::parse(host, key).unwrap().fingerprint;
        let expected = fingerprint("east.example.com", &key);
        assert_eq!(expected, fingerprint("EAST.example.com:21116", &key));
        assert_ne!(expected, fingerprint("east.example.com:21117", &key));
        assert_ne!(expected, fingerprint("west.example.com", &key));
        assert_ne!(
            expected,
            fingerprint("east.example.com", &STANDARD.encode([2u8; 32]))
        );
        assert!(Node::parse("east.example.com:65535", &key).is_none());
    }

    #[tokio::test]
    #[ignore = "requires two local Docker nodes and an unlocked Windows desktop"]
    async fn switch_relay_twice_under_one_approval() -> Result<()> {
        sodiumoxide::init().unwrap();
        let first = "127.0.0.1:32500";
        let second = "127.0.0.1:32502";
        let key = std::env::var("MESH_TEST_PUBLIC_KEY")?;
        let other = std::env::var("MESH_TEST_SECOND_KEY")?;
        let a = Node::parse(first, &key).unwrap();
        let b = Node::parse(second, &other).unwrap();
        let host = App::default();
        *host.display.lock().unwrap() = Some(crate::gdi::primary());
        let viewer = App::default();
        viewer.preferences.lock().unwrap().route = 2;
        host.nodes.lock().unwrap().profiles = vec![(1, b.clone()), (0, a.clone())];
        viewer.nodes.lock().unwrap().profiles = vec![(0, a), (1, b)];
        let watch = async {
            let id = loop {
                if let Some(id) = host.status.lock().unwrap().strip_prefix("sharing ") {
                    break id.to_string();
                }
                sleep(Duration::from_millis(20)).await;
            };
            session::run(&viewer, first, &key, &id).await
        };
        let actions = async {
            loop {
                if host.room.lock().unwrap().snapshot().contains("request") {
                    host.room.lock().unwrap().act(1, 1);
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
            for target in [1, 0] {
                loop {
                    if viewer.nodes.lock().unwrap().supported
                        && viewer.frame.lock().unwrap().is_some()
                    {
                        break;
                    }
                    sleep(Duration::from_millis(20)).await;
                }
                if target == 1 {
                    host.display.lock().unwrap().take();
                    while *viewer.status.lock().unwrap() != "viewing relay paused" {
                        sleep(Duration::from_millis(20)).await;
                    }
                    let frame = viewer.frame.lock().unwrap().clone().unwrap();
                    assert!(frame[8..]
                        .chunks_exact(4)
                        .all(|p| p[..3].iter().all(|&v| v <= 3)));
                }
                {
                    let mut nodes = viewer.nodes.lock().unwrap();
                    nodes.requested = Some(target);
                    nodes.pending = Some(target);
                }
                loop {
                    sleep(Duration::from_millis(20)).await;
                    let nodes = viewer.nodes.lock().unwrap();
                    assert!(nodes.error.is_empty(), "{}", nodes.error);
                    if !nodes.switching() && host.nodes.lock().unwrap().active == target {
                        assert_eq!(nodes.active, target);
                        break;
                    }
                }
                if target == 1 {
                    assert_eq!(*viewer.status.lock().unwrap(), "viewing relay paused");
                    *host.display.lock().unwrap() = Some(crate::gdi::primary());
                    while *viewer.status.lock().unwrap() != "viewing relay" {
                        sleep(Duration::from_millis(20)).await;
                    }
                    assert!(viewer.frame.lock().unwrap().as_ref().unwrap().len() > 64 * 64 * 4 + 8);
                }
                assert_eq!(*viewer.status.lock().unwrap(), "viewing relay");
            }
        };
        tokio::select! {
            r=session::run(&host,first,&key,"")=>{r?;anyhow::bail!("host ended");},
            r=watch=>{r?;anyhow::bail!("viewer ended");},
            r=timeout(Duration::from_secs(30),actions)=>{r?;Ok(())}
        }
    }
}
