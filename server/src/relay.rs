use crate::Server;
use anyhow::{ensure, Context, Result};
use mesh_protocol::*;
use std::time::{Duration, Instant};
use tokio::{io::copy_bidirectional_with_sizes, sync::oneshot, time::timeout};

pub struct Ticket {
    pub until: Instant,
    host: Option<Public>,
    viewer: Option<Public>,
    waiting: Option<oneshot::Sender<Wire>>,
}

impl Ticket {
    pub fn new(host: Public, viewer: Public) -> Self {
        Self {
            until: Instant::now() + Duration::from_secs(18),
            host: Some(host),
            viewer: Some(viewer),
            waiting: None,
        }
    }
}

impl Server {
    pub async fn relay(&self, mut stream: Wire, packet: Msg) -> Result<()> {
        let (pk, msg) = open(packet, &self.key, None)?;
        ensure!(msg.has_request_relay() && msg.session.len() == 24);
        let (tx, rx) = oneshot::channel();
        {
            let mut tickets = self.tickets.lock().unwrap();
            let ticket = tickets.get_mut(&msg.session).context("expired session")?;
            ensure!(ticket.until > Instant::now());
            if ticket.host == Some(pk) {
                ticket.host = None;
            } else {
                ensure!(ticket.viewer == Some(pk));
                ticket.viewer = None;
            }
            if let Some(first) = ticket.waiting.take() {
                tickets.remove(&msg.session);
                return first.send(stream).map_err(|_| anyhow::anyhow!("peer gone"));
            }
            ticket.waiting = Some(tx);
        }
        let mut peer = timeout(Duration::from_secs(12), rx).await??;
        let ready = message(Kind::RelayResponse(Default::default()));
        send(&mut stream, &ready).await?;
        send(&mut peer, &ready).await?;
        println!("Relay paired");
        let (a, b) =
            copy_bidirectional_with_sizes(stream.get_mut(), peer.get_mut(), 131072, 131072).await?;
        println!("Relay closed, transferred {} bytes", a + b);
        Ok(())
    }
}
