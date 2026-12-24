use crate::{gdi::CapturerGDI, App};
use anyhow::{ensure, Result};
use futures_util::{SinkExt, StreamExt};
use mesh_protocol::Wire;
use openh264::{
    decoder::Decoder,
    encoder::{BitRate, Encoder, EncoderConfig, FrameRate, UsageType},
    formats::{RgbaSliceU8, YUVBuffer, YUVSource},
    OpenH264API,
};
use sodiumoxide::crypto::{
    kx::SessionKey,
    secretbox::{self, Key, Nonce},
};
use tokio::time::{timeout, Duration};

const IDLE: Duration = Duration::from_secs(6);

pub async fn verify(w: &mut Wire, keys: &(SessionKey, SessionKey), session: &[u8]) -> Result<()> {
    let nonce = secretbox::gen_nonce();
    let mut packet = nonce.0.to_vec();
    packet.extend(secretbox::seal(session, &nonce, &Key(keys.1 .0)));
    w.send(packet.into()).await?;
    let peer = w
        .next()
        .await
        .ok_or_else(|| anyhow::anyhow!("对方已退出"))??;
    ensure!(peer.len() == 24 + session.len() + secretbox::MACBYTES);
    let n = Nonce::from_slice(&peer[..24]).ok_or_else(|| anyhow::anyhow!("无效会话"))?;
    ensure!(
        secretbox::open(&peer[24..], &n, &Key(keys.0 .0)).as_deref() == Ok(session),
        "会话验证失败"
    );
    Ok(())
}

fn nonce(n: u64) -> Nonce {
    let mut bytes = [0; secretbox::NONCEBYTES];
    bytes[..8].copy_from_slice(&n.to_le_bytes());
    Nonce(bytes)
}

pub async fn capture(mut w: Wire, key: SessionKey) -> Result<()> {
    let mut screen = CapturerGDI::new()?;
    let size = screen.size;
    let config = EncoderConfig::new()
        .bitrate(BitRate::from_bps(3_500_000))
        .max_frame_rate(FrameRate::from_hz(15.0))
        .usage_type(UsageType::ScreenContentRealTime)
        .skip_frames(true);
    let mut encoder = Encoder::with_api_config(OpenH264API::from_source(), config)?;
    let mut image = YUVBuffer::new(size.0, size.1);
    let mut tick = tokio::time::interval(Duration::from_millis(67));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let key = Key(key.0);
    w.codec_mut().set_max_packet_length(1);
    for n in 1u64.. {
        tick.tick().await;
        image.read_rgba8(RgbaSliceU8::new(screen.frame()?, size));
        let data = encoder.encode(&image)?.to_vec();
        let ciphertext = secretbox::seal(&data, &nonce(n), &key);
        timeout(IDLE, w.send(ciphertext.into())).await??;
        if n < 3 {
            continue;
        }
        let Some(ack) = timeout(IDLE, w.next()).await? else {
            return Ok(());
        };
        ensure!(ack?.as_ref() == [1], "会话只允许观看");
    }
    Ok(())
}

pub async fn render(mut w: Wire, key: SessionKey, app: &App) -> Result<()> {
    let mut decoder = Decoder::new()?;
    let key = Key(key.0);
    for n in 1u64.. {
        let Some(packet) = timeout(IDLE, w.next()).await? else {
            return Ok(());
        };
        let data = secretbox::open(&packet?, &nonce(n), &key)
            .map_err(|_| anyhow::anyhow!("画面验证失败"))?;
        if !data.is_empty() {
            if let Some(image) = decoder.decode(&data)? {
                let (width, height) = image.dimensions();
                ensure!(width <= 1920 && height <= 1080, "画面尺寸超限");
                let mut frame = vec![0; 8 + width * height * 4];
                frame[..4].copy_from_slice(&(width as u32).to_le_bytes());
                frame[4..8].copy_from_slice(&(height as u32).to_le_bytes());
                image.write_rgba8(&mut frame[8..]);
                *app.frame.lock().unwrap() = Some(frame);
            }
        }
        timeout(IDLE, w.send(vec![1].into())).await??;
    }
    Ok(())
}
