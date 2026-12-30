mod bytes_codec;
pub mod media;
pub mod nodes;
pub mod transport;
include!(concat!(env!("OUT_DIR"), "/messages/mod.rs"));
pub use rendezvous::{rendezvous_message::Union as Kind, RendezvousMessage as Msg, *};

use anyhow::{ensure, Context, Result};
use futures_util::{SinkExt, StreamExt};
use protobuf::Message;
use sodiumoxide::{crypto::box_, randombytes::randombytes};
use tokio::net::TcpStream;
use tokio_util::codec::Framed;

pub type Wire = Framed<TcpStream, bytes_codec::BytesCodec>;
pub type Public = box_::PublicKey;
pub type Secret = box_::SecretKey;

pub fn wire(stream: TcpStream) -> Result<Wire> {
    stream.set_nodelay(true)?;
    let mut codec = bytes_codec::BytesCodec::new();
    codec.set_max_packet_length(8192);
    Ok(Framed::new(stream, codec))
}

pub fn message(kind: Kind) -> Msg {
    Msg {
        union: Some(kind),
        ..Default::default()
    }
}

pub fn packet(msg: &Msg) -> Result<Vec<u8>> {
    Ok(msg.write_to_bytes()?)
}
pub fn parse(buf: &[u8]) -> Result<Msg> {
    Ok(Msg::parse_from_bytes(buf)?)
}

pub async fn send(w: &mut Wire, msg: &Msg) -> Result<()> {
    w.send(packet(msg)?.into()).await?;
    Ok(())
}

pub async fn recv(w: &mut Wire) -> Result<Msg> {
    parse(&w.next().await.context("连接已关闭")??)
}

pub fn seal(msg: &Msg, to: &Public, sk: &Secret) -> Result<Msg> {
    let nonce = box_::gen_nonce();
    let mut x = KeyExchange::new();
    x.keys = vec![
        sk.public_key().0.to_vec(),
        nonce.0.to_vec(),
        box_::seal(&packet(msg)?, &nonce, to, sk),
    ];
    Ok(message(Kind::KeyExchange(x)))
}

pub fn open(envelope: Msg, sk: &Secret, expected: Option<Public>) -> Result<(Public, Msg)> {
    let keys = &envelope.key_exchange().keys;
    ensure!(keys.len() == 3, "消息格式错误");
    let pk = Public::from_slice(&keys[0]).context("无效公钥")?;
    ensure!(expected.is_none_or(|k| k == pk), "服务器公钥不匹配");
    let nonce = box_::Nonce::from_slice(&keys[1]).context("无效消息")?;
    let plain =
        box_::open(&keys[2], &nonce, &pk, sk).map_err(|_| anyhow::anyhow!("公钥验证失败"))?;
    Ok((pk, parse(&plain)?))
}

pub fn token() -> Vec<u8> {
    randombytes(24)
}

pub async fn nat_reply(w: &mut Wire) -> Result<()> {
    let mut response = TestNatResponse::new();
    response.port = w.get_ref().peer_addr()?.port() as i32;
    send(w, &message(Kind::TestNatResponse(response))).await
}
