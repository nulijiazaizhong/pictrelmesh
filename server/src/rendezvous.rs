use crate::{relay::Ticket, Server};
use anyhow::{ensure, Context, Result};
use mesh_protocol::*;
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot};

pub enum Channel {
    Desktop(Wire),
    Browser(SocketAddr, oneshot::Sender<Msg>),
}

impl Channel {
    fn address(&self) -> Result<SocketAddr> {
        match self {
            Self::Desktop(w) => Ok(w.get_ref().peer_addr()?),
            Self::Browser(addr, _) => Ok(*addr),
        }
    }

    async fn reply(self, msg: Msg, peer: &Public, key: &Secret) -> Result<()> {
        match self {
            Self::Desktop(mut w) => send(&mut w, &seal(&msg, peer, key)?).await,
            Self::Browser(_, tx) => tx.send(msg).map_err(|_| anyhow::anyhow!("browser gone")),
        }
    }
}

#[derive(Clone)]
pub struct Peer {
    pub pk: Public,
    pub address: SocketAddr,
    pub web: Option<(mpsc::Sender<Msg>, std::sync::Arc<Secret>)>,
    pub room: bool,
    pub until: Instant,
}

pub struct Pending {
    pub pk: Public,
    pub until: Instant,
    answer: oneshot::Sender<(Channel, Msg)>,
}

impl Server {
    pub fn register(&self, data: &[u8], address: SocketAddr) -> Result<Vec<u8>> {
        let (pk, msg) = open(parse(data)?, &self.key, None)?;
        ensure!(msg.has_register_pk() || msg.has_register_peer());
        ensure!(msg.challenge.len() == 24);
        let used = self.used.lock().unwrap();
        let mut peers = self.peers.lock().unwrap();
        let id = msg.share_id;
        let renewing = peers
            .get(&id)
            .is_some_and(|p| p.room && msg.room && p.pk == pk && p.until > Instant::now());
        ensure!(renewing || !used.used(&pk));
        ensure!(id.len() == 9 && id.bytes().all(|c| c.is_ascii_digit()));
        ensure!(peers.len() < 10000 || peers.contains_key(&id));
        if let Some(old) = peers.get(&id) {
            ensure!(old.pk == pk || old.until <= Instant::now());
        }
        peers.insert(
            id.clone(),
            Peer {
                pk,
                address,
                web: None,
                room: msg.room,
                until: Instant::now() + Duration::from_secs(12),
            },
        );
        let mut ack = message(Kind::RegisterPeerResponse(Default::default()));
        ack.challenge = msg.challenge;
        ack.share_id = id;
        ack.room = msg.room;
        packet(&seal(&ack, &pk, &self.key)?)
    }

    pub async fn control(&self, w: Wire, envelope: Msg) -> Result<()> {
        let (pk, incoming) = open(envelope, &self.key, None)?;
        self.negotiate(Channel::Desktop(w), pk, incoming).await
    }

    pub async fn negotiate(&self, w: Channel, pk: Public, mut incoming: Msg) -> Result<()> {
        ensure!(incoming.challenge.len() == 24);
        if incoming.has_punch_hole_sent() {
            let mut pending = self.pending.lock().unwrap();
            ensure!(pending
                .get(&incoming.session)
                .is_some_and(|p| p.pk == pk && p.until > Instant::now()));
            let entry = pending.remove(&incoming.session).context("expired")?;
            return entry
                .answer
                .send((w, incoming))
                .map_err(|_| anyhow::anyhow!("viewer gone"));
        }
        ensure!(incoming.has_punch_hole_request() && incoming.media_key.len() == 32);
        let id = &incoming.punch_hole_request().id;
        let peer = self
            .peers
            .lock()
            .unwrap()
            .get(id)
            .filter(|p| p.until > Instant::now())
            .cloned();
        let mut answer = message(Kind::PunchHoleResponse(Default::default()));
        answer.challenge = incoming.challenge.clone();
        let Some(peer) = peer else {
            answer.mut_punch_hole_response().other_failure = "分享 ID 已失效或对方离线".into();
            return w.reply(answer, &pk, &self.key).await;
        };
        ensure!(pk != peer.pk);
        let session = token();
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(
            session.clone(),
            Pending {
                pk: peer.pk,
                until: Instant::now() + Duration::from_secs(35),
                answer: tx,
            },
        );
        let mut invite = message(Kind::PunchHole(Default::default()));
        invite.session = session.clone();
        invite.share_id = id.clone();
        let viewer_addr = w.address()?;
        invite.public_endpoint = viewer_addr.to_string();
        if let Some((browser, _)) = &peer.web {
            if browser.try_send(invite).is_err() {
                self.pending.lock().unwrap().remove(&session);
                answer.mut_punch_hole_response().other_failure = "分享者正在处理其他请求".into();
                return w.reply(answer, &pk, &self.key).await;
            }
        } else {
            self.udp
                .send_to(&packet(&seal(&invite, &peer.pk, &self.key)?)?, peer.address)
                .await?;
        }
        let (host, mut reply) = rx.await?;
        if peer.web.is_none() {
            let mut used = self.used.lock().unwrap();
            let mut peers = self.peers.lock().unwrap();
            if !peer.room && peers.get(id).is_some_and(|p| p.pk == peer.pk) {
                peers.remove(id);
            }
            if !peer.room || !used.used(&peer.pk) {
                used.retire(peer.pk)?;
            }
        }
        if reply.media_key.is_empty() {
            answer.mut_punch_hole_response().other_failure = if reply.full {
                "观看人数已达上限，请稍后再试"
            } else {
                "分享者拒绝了观看请求或请求已超时"
            }
            .into();
            return w.reply(answer, &pk, &self.key).await;
        }
        ensure!(reply.media_key.len() == 32);
        self.tickets
            .lock()
            .unwrap()
            .insert(session.clone(), Ticket::new(peer.pk, pk));
        let host_addr = host.address()?;
        let local = viewer_addr.ip() == host_addr.ip();
        let relay_only = self.forced || peer.web.is_some() || matches!(w, Channel::Browser(..));
        answer.force_relay = relay_only || (!local && (incoming.force_relay || reply.force_relay));
        answer.session = session;
        let mut accepted = answer.clone();
        accepted.challenge = std::mem::take(&mut reply.challenge);
        for (out, other, addr) in [
            (&mut answer, &mut reply, host_addr),
            (&mut accepted, &mut incoming, viewer_addr),
        ] {
            out.media_key = std::mem::take(&mut other.media_key);
            if !relay_only {
                out.public_endpoint = addr.to_string();
                if local {
                    out.local_endpoint = std::mem::take(&mut other.local_endpoint);
                }
            }
        }
        host.reply(accepted, &peer.pk, &self.key).await?;
        w.reply(answer, &pk, &self.key).await
    }
}
