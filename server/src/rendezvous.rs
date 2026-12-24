use crate::{relay::Ticket, Server};
use anyhow::{ensure, Context, Result};
use mesh_protocol::*;
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

#[derive(Clone)]
pub struct Peer {
    pk: Public,
    address: SocketAddr,
    pub until: Instant,
}

pub struct Pending {
    pk: Public,
    pub until: Instant,
    answer: oneshot::Sender<(Wire, Msg)>,
}

impl Server {
    pub fn register(&self, data: &[u8], address: SocketAddr) -> Result<Vec<u8>> {
        let (pk, msg) = open(parse(data)?, &self.key, None)?;
        ensure!(msg.has_register_pk() || msg.has_register_peer());
        ensure!(msg.challenge.len() == 24);
        let used = self.used.lock().unwrap();
        ensure!(!used.used(&pk));
        let mut peers = self.peers.lock().unwrap();
        let id = msg.share_id;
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
                until: Instant::now() + Duration::from_secs(12),
            },
        );
        let mut ack = message(Kind::RegisterPeerResponse(Default::default()));
        ack.challenge = msg.challenge;
        ack.share_id = id;
        packet(&seal(&ack, &pk, &self.key)?)
    }

    pub async fn control(&self, mut w: Wire, envelope: Msg) -> Result<()> {
        let (pk, mut incoming) = open(envelope, &self.key, None)?;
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
            return send(&mut w, &seal(&answer, &pk, &self.key)?).await;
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
        invite.public_endpoint = w.get_ref().peer_addr()?.to_string();
        self.udp
            .send_to(&packet(&seal(&invite, &peer.pk, &self.key)?)?, peer.address)
            .await?;
        let (mut host, mut reply) = rx.await?;
        {
            let mut used = self.used.lock().unwrap();
            let mut peers = self.peers.lock().unwrap();
            if peers.get(id).is_some_and(|p| p.pk == peer.pk) {
                peers.remove(id);
            }
            used.retire(peer.pk)?;
        }
        if reply.media_key.is_empty() {
            answer.mut_punch_hole_response().other_failure = "分享者拒绝了观看请求".into();
            return send(&mut w, &seal(&answer, &pk, &self.key)?).await;
        }
        ensure!(reply.media_key.len() == 32);
        self.tickets
            .lock()
            .unwrap()
            .insert(session.clone(), Ticket::new(peer.pk, pk));
        let viewer_addr = w.get_ref().peer_addr()?;
        let host_addr = host.get_ref().peer_addr()?;
        let local = viewer_addr.ip() == host_addr.ip();
        answer.force_relay = self.forced || (!local && (incoming.force_relay || reply.force_relay));
        answer.session = session;
        let mut accepted = answer.clone();
        accepted.challenge = std::mem::take(&mut reply.challenge);
        for (out, other, addr) in [
            (&mut answer, &mut reply, host_addr),
            (&mut accepted, &mut incoming, viewer_addr),
        ] {
            out.media_key = std::mem::take(&mut other.media_key);
            if !self.forced {
                out.public_endpoint = addr.to_string();
                if local {
                    out.local_endpoint = std::mem::take(&mut other.local_endpoint);
                }
            }
        }
        send(&mut host, &seal(&accepted, &peer.pk, &self.key)?).await?;
        send(&mut w, &seal(&answer, &pk, &self.key)?).await
    }
}
