use anyhow::{anyhow, ensure, Context, Result};
use sodiumoxide::crypto::{
    kx,
    secretbox::{self, Key, Nonce},
};

pub const TIMED_FRAME: u8 = 0x80;
pub const CLOCK_PREFIX: &[u8; 5] = b"\xffPMT7";

pub fn client_keys(
    public: &kx::PublicKey,
    secret: &kx::SecretKey,
    peer: &[u8],
) -> Result<(kx::SessionKey, kx::SessionKey)> {
    let other = kx::PublicKey::from_slice(peer).context("无效的会话公钥")?;
    kx::client_session_keys(public, secret, &other).map_err(|_| anyhow!("会话密钥协商失败"))
}

fn proof_body(session: &[u8], route: u8) -> Result<Vec<u8>> {
    // A node switch binds two tickets and both fresh public keys to the approved session.
    ensure!(
        matches!((route, session.len()), (0 | 1, 24) | (2, 112)),
        "无效会话"
    );
    Ok([session, &[3, route]].concat())
}

pub fn proof(session: &[u8], route: u8, tx: &kx::SessionKey) -> Result<Vec<u8>> {
    let body = proof_body(session, route)?;
    let nonce = secretbox::gen_nonce();
    let mut packet = nonce.0.to_vec();
    packet.extend(secretbox::seal(&body, &nonce, &Key(tx.0)));
    Ok(packet)
}

pub fn verify_proof(packet: &[u8], session: &[u8], route: u8, rx: &kx::SessionKey) -> Result<()> {
    let expected = proof_body(session, route)?;
    ensure!(
        packet.len() == secretbox::NONCEBYTES + expected.len() + secretbox::MACBYTES,
        "请将分享端和观看端都升级至 0.3.0"
    );
    let (prefix, encrypted) = packet.split_at(secretbox::NONCEBYTES);
    let nonce = Nonce::from_slice(prefix).context("无效会话")?;
    ensure!(
        secretbox::open(encrypted, &nonce, &Key(rx.0)).as_ref() == Ok(&expected),
        "会话验证失败，请确认两端都是 0.3.0"
    );
    Ok(())
}

pub struct MediaCipher {
    route: u8,
    rx: Key,
    tx: Key,
    sent: u64,
    received: u64,
}

fn next_nonce(route: u8, counter: &mut u64) -> Result<Nonce> {
    *counter = counter.checked_add(1).context("会话计数已耗尽")?;
    let mut bytes = [0; secretbox::NONCEBYTES];
    bytes[..8].copy_from_slice(&counter.to_le_bytes());
    bytes[8] = route;
    Ok(Nonce(bytes))
}

impl MediaCipher {
    /// Create once per key pair and media route (0 direct, 1 relay including staged relays).
    pub fn new(rx: &kx::SessionKey, tx: &kx::SessionKey, route: u8) -> Self {
        Self {
            route,
            rx: Key(rx.0),
            tx: Key(tx.0),
            sent: 0,
            received: 0,
        }
    }

    pub fn seal(&mut self, data: &[u8]) -> Result<Vec<u8>> {
        let nonce = next_nonce(self.route, &mut self.sent)?;
        Ok(secretbox::seal(data, &nonce, &self.tx))
    }

    pub fn open(&mut self, packet: &[u8]) -> Result<Vec<u8>> {
        let nonce = next_nonce(self.route, &mut self.received)?;
        let plain =
            secretbox::open(packet, &nonce, &self.rx).map_err(|_| anyhow!("会话数据验证失败"))?;
        ensure!(plain.len() >= 9, "会话数据不完整");
        Ok(plain)
    }
}

pub fn header(preset: u8, epoch: u64) -> [u8; 9] {
    let mut data = [0; 9];
    data[0] = preset;
    data[1..].copy_from_slice(&epoch.to_le_bytes());
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer_proof(session: &[u8], route: u8, key: &kx::SessionKey) -> Vec<u8> {
        let nonce = secretbox::gen_nonce();
        let plain = [session, &[3, route]].concat();
        let mut reply = nonce.0.to_vec();
        reply.extend(secretbox::seal(&plain, &nonce, &Key(key.0)));
        reply
    }

    #[test]
    fn relay_roundtrip() -> Result<()> {
        sodiumoxide::init().unwrap();
        let (public, secret) = kx::gen_keypair();
        let (host, host_secret) = kx::gen_keypair();
        let (host_rx, host_tx) = kx::server_session_keys(&host, &host_secret, &public).unwrap();
        let (rx, tx) = client_keys(&public, &secret, &host.0)?;
        let session = [42; 24];
        let request = proof(&session, 1, &tx)?;
        let nonce = Nonce::from_slice(&request[..24]).unwrap();
        assert_eq!(
            secretbox::open(&request[24..], &nonce, &Key(host_rx.0)).unwrap(),
            [&session[..], &[3, 1]].concat()
        );
        verify_proof(&peer_proof(&session, 1, &host_tx), &session, 1, &rx)?;

        let mut receiver = MediaCipher::new(&rx, &tx, 1);
        let pull = header(0x32, 1);
        assert_eq!(pull, [0x32, 1, 0, 0, 0, 0, 0, 0, 0]);
        let mut n = [0; 24];
        n[0] = 1;
        n[8] = 1;
        assert_eq!(
            receiver.seal(&pull)?,
            secretbox::seal(&pull, &Nonce(n), &Key(host_rx.0))
        );
        let payload = [0x32, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0x65];
        let packet = secretbox::seal(&payload, &Nonce(n), &Key(host_tx.0));
        assert_eq!(receiver.open(&packet)?, payload);
        assert!(receiver.open(&packet).is_err());
        Ok(())
    }

    #[test]
    fn reject_wrong_session() -> Result<()> {
        sodiumoxide::init().unwrap();
        let rx = kx::SessionKey([7; 32]);
        let session = [5; 24];
        let other_session = [6; 24];
        let reply = peer_proof(&session, 1, &rx);
        verify_proof(&reply, &session, 1, &rx)?;
        assert!(verify_proof(&reply, &other_session, 1, &rx).is_err());
        assert!(verify_proof(&reply, &session, 0, &rx).is_err());
        assert!(verify_proof(&reply[..23], &session, 1, &rx).is_err());
        let tag = [5; 112];
        verify_proof(&peer_proof(&tag, 2, &rx), &tag, 2, &rx)?;
        Ok(())
    }

    #[test]
    fn reject_short_packet() {
        sodiumoxide::init().unwrap();
        let rx = kx::SessionKey([1; 32]);
        let tx = kx::SessionKey([2; 32]);
        let mut n = [0; 24];
        n[0] = 1;
        let mut receiver = MediaCipher::new(&rx, &tx, 0);
        let valid = secretbox::seal(&[0; 9], &Nonce(n), &Key(rx.0));
        assert_eq!(receiver.open(&valid).unwrap(), [0; 9]);
        n[0] = 2;
        let packet = secretbox::seal(&[0; 8], &Nonce(n), &Key(rx.0));
        assert!(receiver.open(&packet).is_err());
        assert!(receiver.open(&[]).is_err());
    }
}
