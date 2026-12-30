use super::*;
use futures_util::future::BoxFuture;
use mesh_protocol::{
    nodes::{self, Keys, Node},
    token,
};
use tokio::net::UdpSocket;

#[derive(Default)]
pub(crate) struct Network {
    pub mask: i32,
    pub mode: i32,
    pub supported: bool,
    pub active: Option<i32>,
    pub pending: Option<i32>,
    pub requested: Option<Node>,
    serial: u32,
    pub trial: u32,
    pub decoded: Option<bool>,
    pub error: &'static str,
}

impl Network {
    pub fn new_trial(&mut self) -> Result<()> {
        self.serial = self
            .serial
            .checked_add(1)
            .filter(|&n| n <= i32::MAX as u32)
            .context("切换次数超限")?;
        self.trial = self.serial;
        self.decoded = None;
        Ok(())
    }

    pub fn finish(&mut self, error: &'static str) {
        if error.is_empty() {
            self.active = self.pending;
            self.mode = 2;
        }
        self.pending = None;
        self.requested = None;
        self.decoded = None;
        self.trial = 0;
        self.error = error;
    }
}

impl Controls {
    pub fn network(&self) -> String {
        let n = self.0.network.lock().unwrap();
        let mut text = format!(
            "{} {} {} {} {} {}",
            n.mask,
            n.mode,
            i32::from(n.supported),
            n.active.unwrap_or(-1),
            n.pending.unwrap_or(-1),
            n.trial
        );
        if !n.error.is_empty() {
            text.push(' ');
            text.push_str(n.error);
        }
        text
    }

    pub fn route(&self, mode: i32) -> bool {
        if self.0.pull.lock().unwrap().suspended {
            return false;
        }
        let mut n = self.0.network.lock().unwrap();
        if n.mask == 0 || !(0..=2).contains(&mode) || mode & n.mask != mode || n.pending.is_some() {
            return false;
        }
        n.mode = mode;
        n.error = "";
        self.0.changed.notify_one();
        true
    }

    pub fn switch_node(&self, index: i32, address: &str, key: &str) -> bool {
        if self.0.pull.lock().unwrap().suspended {
            return false;
        }
        let mut n = self.0.network.lock().unwrap();
        if index < 0
            || !n.supported
            || n.pending.is_some()
            || (n.active == Some(index) && n.mask & 2 != 0)
        {
            return false;
        }
        let Some(node) = Node::parse(address, key) else {
            return false;
        };
        n.pending = Some(index);
        n.requested = Some(node);
        n.error = "";
        self.0.changed.notify_one();
        true
    }

    pub fn decoded(&self, trial: i64, ok: bool) {
        let mut n = self.0.network.lock().unwrap();
        if trial > 0 && i64::from(n.trial) == trial && n.decoded.is_none() {
            n.decoded = Some(ok);
            self.0.changed.notify_one();
        }
    }
}

pub(super) enum Step {
    Registered(Endpoint, UdpSocket, Vec<u8>),
    Verified(Link),
}

#[derive(Default)]
pub(super) struct Pairing {
    pub task: Option<BoxFuture<'static, Result<Step>>>,
    pub tag: Vec<u8>,
}

impl Pairing {
    pub fn start(&mut self, node: Node) {
        self.tag = token();
        let tag = self.tag.clone();
        self.task = Some(Box::pin(async move {
            let (ep, udp, offer) = node.register(tag).await?;
            Ok(Step::Registered(ep, udp, offer))
        }));
    }

    pub fn verify(&mut self, ep: Endpoint, udp: UdpSocket, offer: Vec<u8>, auth: Keys) {
        self.task = Some(Box::pin(async move {
            let peer = nodes::wait_for_peer(ep, udp, offer, auth).await?;
            let mut link = Link::tcp(peer.wire, &peer.keys, RELAY);
            timeout(Duration::from_secs(3), async {
                link.write(nodes::PROBE).await?;
                ensure!(link.read().await?.as_deref() == Some(nodes::PROBE.as_slice()));
                Ok::<_, anyhow::Error>(())
            })
            .await??;
            Ok(Step::Verified(link))
        }));
    }
}
