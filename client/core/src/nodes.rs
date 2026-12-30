use crate::{App, INSTANCE};
use anyhow::Result;
use mesh_protocol::{
    nodes::{self, Candidate, Keys, Node},
    token,
    transport::Endpoint,
};
use std::ffi::{c_char, CStr};
use tokio::{net::UdpSocket, task::JoinSet};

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
        let tag = self.tag.clone();
        self.tasks.spawn(async move {
            let (ep, udp, offer) = node.register(tag).await?;
            Ok(Event::Registered(ep, udp, offer))
        });
    }

    pub fn message(&self, kind: u8) -> Vec<u8> {
        let mut data = vec![kind];
        data.extend(&self.tag);
        data
    }

    pub fn accept(&mut self, app: &App, route: usize, offer: &[u8], auth: Keys) -> bool {
        if !self.tasks.is_empty() {
            return false;
        }
        let mut nodes = app.nodes.lock().unwrap();
        let Some((index, node)) = nodes
            .profiles
            .iter()
            .find(|(_, n)| n.matches_offer(offer))
            .cloned()
        else {
            return false;
        };
        self.index = index;
        self.route = route;
        self.tag = offer[1..25].to_vec();
        nodes.pending = Some(index);
        let offer = offer.to_vec();
        self.tasks
            .spawn(async move { nodes::accept(node, offer, auth).await.map(Event::Ready) });
        true
    }

    pub fn wait_for_peer(&mut self, ep: Endpoint, udp: UdpSocket, offer: Vec<u8>, auth: Keys) {
        self.tasks.spawn(async move {
            nodes::wait_for_peer(ep, udp, offer, auth)
                .await
                .map(Event::Ready)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session;
    use base64::{engine::general_purpose::STANDARD, Engine};
    use mesh_protocol::nodes::{FAILED, OFFER};
    use sodiumoxide::crypto::kx;
    use tokio::time::{sleep, timeout, Duration};

    #[tokio::test]
    async fn rejects_untrusted_or_malformed_offers_before_starting_a_switch() {
        sodiumoxide::init().unwrap();
        let app = App::default();
        let node = Node::parse("east.example.com", &STANDARD.encode([1; 32])).unwrap();
        let mut offer = vec![OFFER];
        offer.extend([0; 24]);
        offer.extend([
            44, 81, 246, 56, 153, 149, 15, 215, 194, 132, 198, 129, 34, 160, 132, 233, 63, 141, 60,
            33, 211, 188, 198, 199, 128, 168, 11, 133, 56, 229, 41, 200,
        ]);
        offer.extend(b"123456789");
        app.nodes.lock().unwrap().profiles.push((1, node));
        let mut switch = Switch::default();
        let auth = (kx::SessionKey([1; 32]), kx::SessionKey([2; 32]));
        for (index, byte) in [(25, 0), (57, b'x'), (0, FAILED)] {
            let mut invalid = offer.clone();
            invalid[index] = byte;
            assert!(!switch.accept(&app, 1, &invalid, auth.clone()));
            assert!(!app.nodes.lock().unwrap().switching());
            assert!(switch.tasks.is_empty());
        }
        assert!(switch.accept(&app, 1, &offer, auth));
        assert_eq!(switch.index, 1);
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
