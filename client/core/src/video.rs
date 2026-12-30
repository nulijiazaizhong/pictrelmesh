use crate::{
    gdi::{Capturer, NvEncoder, Selection},
    nodes::{Event, Switch},
    App,
};
use anyhow::{anyhow, ensure, Context, Result};
use futures_util::{SinkExt, StreamExt};
use mesh_protocol::{
    media::{self, MediaCipher},
    nodes::{self, COMMIT, PROBE},
    Wire,
};
use openh264::{
    decoder::Decoder,
    encoder::{BitRate, Complexity, Encoder, EncoderConfig, FrameRate, RateControlMode, UsageType},
    formats::{BgraSliceU8, YUVBuffer, YUVSource},
    OpenH264API,
};
use sodiumoxide::crypto::{kx::SessionKey, secretbox};
use std::{
    collections::VecDeque,
    future::pending,
    sync::{Arc, OnceLock},
    time::Instant,
};
use tokio::{
    sync::mpsc,
    time::{timeout, Duration},
};

const IDLE: Duration = Duration::from_secs(6);
const ROUTE: [&str; 2] = ["direct", "relay"];
const PING: u8 = 255;
const PROFILES: [(usize, u32); 5] = [
    (540, 900_000),
    (720, 2_000_000),
    (1080, 5_000_000),
    (1440, 9_000_000),
    (2160, 18_000_000),
];
const RATES: [u8; 7] = [15, 24, 30, 60, 90, 120, 144];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset(u8);

impl Preset {
    pub fn new(quality: i32, fps: i32) -> Option<Self> {
        let rate = RATES.iter().position(|&n| i32::from(n) == fps)?;
        (0..PROFILES.len() as i32)
            .contains(&quality)
            .then_some(Self((rate as u8) << 4 | quality as u8))
    }
    fn parse(byte: u8) -> Result<Self> {
        ensure!(
            usize::from(byte >> 4) < RATES.len() && usize::from(byte & 15) < PROFILES.len(),
            "无效的画质或帧率"
        );
        Ok(Self(byte))
    }
    fn quality(self) -> usize {
        usize::from(self.0 & 15)
    }
    fn fps(self) -> u32 {
        u32::from(RATES[usize::from(self.0 >> 4)])
    }
    fn limited(self, limit: Self) -> Self {
        Self((self.0 & 0xf0).min(limit.0 & 0xf0) | (self.0 & 15).min(limit.0 & 15))
    }
    fn period(self) -> Duration {
        Duration::from_secs_f64(1.0 / self.fps() as f64)
    }
    fn bitrate(self) -> u32 {
        let base = PROFILES[self.quality()].1;
        (base as f64 * (self.fps() as f64 / 30.0).sqrt().max(1.0)) as u32
    }
    fn encoder(self) -> Result<Encoder> {
        // OpenH264 caps its rate-control timebase at 60. The session clock drives each encode call.
        let fps = self.fps();
        let timebase = fps.min(60);
        let target = self.bitrate();
        let budget = (u64::from(target) * u64::from(timebase) / u64::from(fps)) as u32;
        let config = EncoderConfig::new()
            .bitrate(BitRate::from_bps(budget))
            .rate_control_mode(RateControlMode::Bitrate)
            .max_frame_rate(FrameRate::from_hz(timebase as f32))
            .usage_type(UsageType::ScreenContentRealTime)
            .complexity(Complexity::Low)
            .num_threads(0)
            .adaptive_quantization(false)
            .background_detection(false)
            .skip_frames(true);
        Ok(Encoder::with_api_config(
            OpenH264API::from_source(),
            config,
        )?)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct ShareProfile {
    pub adapter: i32,
    pub limit: Preset,
    game: bool,
}

impl ShareProfile {
    pub fn new(limit: Preset, mode: i32) -> Option<Self> {
        let limit = match mode {
            0 => limit,
            1 => Preset::new(2, 60)?,
            2 => Preset::new(2, 30)?,
            _ => return None,
        };
        Some(Self {
            limit,
            adapter: 0,
            game: mode != 0,
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Preferences {
    pub adapter: i32,
    game: Option<Preset>,
    pub route: usize,
    pub preset: Preset,
    pub screen: u8,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            route: 0,
            adapter: 0,
            game: None,
            preset: Preset::new(2, 60).unwrap(),
            screen: 0,
        }
    }
}

impl Preferences {
    fn effective(self) -> Self {
        Self {
            preset: self.game.unwrap_or(self.preset),
            ..self
        }
    }

    fn follow_game(&mut self, enabled: bool, fps: u32) {
        self.game = match (enabled, fps) {
            (true, 30 | 60) => Preset::new(2, fps as i32),
            (true, 90) => Preset::new(2, 60),
            _ => None,
        };
    }

    fn select(self, available: usize) -> Result<usize> {
        ensure!(available != 0, "连接已断开，请重新发起观看");
        Ok(if available == 2 || (available == 3 && self.route == 2) {
            1
        } else {
            0
        })
    }
}

fn clock_us() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as u64
}

struct Link {
    wire: Wire,
    cipher: MediaCipher,
    last: Instant,
    timed_frames: bool,
}

impl Link {
    fn new(mut wire: Wire, keys: &(SessionKey, SessionKey), host: bool, route: u8) -> Self {
        wire.codec_mut().set_max_packet_length(if host {
            nodes::OFFER_SIZE + secretbox::MACBYTES
        } else {
            16 * 1024 * 1024
        });
        let (rx, tx) = keys;
        Self {
            wire,
            cipher: MediaCipher::new(rx, tx, route),
            last: Instant::now(),
            timed_frames: false,
        }
    }
}

const CANDIDATE: usize = 2;

pub struct Links {
    paths: [Option<Link>; 3],
    auth: (SessionKey, SessionKey),
    retiring: Option<Link>,
    trial: Option<Instant>,
}

impl Links {
    pub fn new(paths: [Option<Wire>; 2], keys: (SessionKey, SessionKey), host: bool) -> Self {
        let [direct, relay] = paths;
        let direct = direct.map(|wire| Link::new(wire, &keys, host, 0));
        let relay = relay.map(|wire| Link::new(wire, &keys, host, 1));
        Self {
            paths: [direct, relay, None],
            auth: keys,
            retiring: None,
            trial: None,
        }
    }
    fn stage(&mut self, c: nodes::Candidate, host: bool) {
        self.paths[CANDIDATE] = Some(Link::new(c.wire, &c.keys, host, 1));
    }
    fn try_relay(&mut self) {
        self.retiring = self.paths[1].take();
        self.paths[1] = self.paths[CANDIDATE].take();
        self.trial = Some(Instant::now());
    }
    fn commit(&mut self, app: &App, index: i32) {
        self.retiring = None;
        self.trial = None;
        app.nodes.lock().unwrap().finish(index);
    }
    fn rollback(&mut self) {
        self.paths[1] = self.retiring.take();
        if let Some(old) = &mut self.paths[1] {
            old.last = Instant::now();
        }
        self.trial = None;
    }
    fn available(&self) -> usize {
        usize::from(self.paths[0].is_some()) + 2 * usize::from(self.paths[1].is_some())
    }
    async fn send(&mut self, i: usize, data: &[u8]) -> bool {
        let Some(link) = &mut self.paths[i] else {
            return false;
        };
        let Ok(encrypted) = link.cipher.seal(data) else {
            self.paths[i] = None;
            return false;
        };
        if matches!(
            timeout(Duration::from_secs(2), link.wire.send(encrypted.into())).await,
            Ok(Ok(()))
        ) {
            return true;
        }
        self.paths[i] = None;
        false
    }
    async fn pong(&mut self, i: usize, mut ping: Vec<u8>) {
        let Some(link) = &mut self.paths[i] else {
            return;
        };
        if ping.len() == 9 && ping.starts_with(media::CLOCK_PREFIX) && ping[8] & 0x80 != 0 {
            link.timed_frames = true;
            ping.extend_from_slice(&clock_us().to_le_bytes());
        }
        self.send(i, &ping).await;
    }
    async fn send_frame(&mut self, mut frame: EncodedFrame, current: bool) -> bool {
        let i = frame.job.route;
        if !current {
            // Retire the outstanding request without sending pixels from the previous screen.
            frame.data.truncate(9);
        } else if frame.data.len() > 9
            && frame.captured_us != u64::MAX
            && self.paths[i].as_ref().is_some_and(|link| link.timed_frames)
        {
            frame.data[0] |= media::TIMED_FRAME;
            frame
                .data
                .extend_from_slice(&frame.captured_us.to_le_bytes());
        }
        self.send(i, &frame.data).await
    }
    async fn read(link: &mut Option<Link>) -> Result<Option<Vec<u8>>> {
        let Some(link) = link else {
            return pending().await;
        };
        let limit = IDLE.saturating_sub(link.last.elapsed());
        let Ok(Some(Ok(packet))) = timeout(limit, link.wire.next()).await else {
            return Ok(None);
        };
        let plain = link.cipher.open(&packet)?;
        link.last = Instant::now();
        Ok(Some(plain))
    }
    async fn next(&mut self) -> Result<Option<(usize, Vec<u8>)>> {
        loop {
            if self
                .trial
                .is_some_and(|start| self.paths[1].is_none() || start.elapsed() >= IDLE)
            {
                self.rollback();
                return Ok(Some((CANDIDATE, Vec::new())));
            }
            if self.available() == 0 {
                return Ok(None);
            }
            let [direct, relay, candidate] = &mut self.paths;
            let (i, packet) = tokio::select! {
                m=Self::read(direct)=>(0,m?),
                m=Self::read(relay)=>(1,m?),
                m=Self::read(candidate)=>(CANDIDATE,m.unwrap_or_default()),
            };
            if let Some(data) = packet {
                return Ok(Some((i, data)));
            }
            self.paths[i] = None;
            if i == CANDIDATE {
                return Ok(Some((i, Vec::new())));
            }
        }
    }
}

enum Codec {
    Nvidia(NvEncoder),
    Media(crate::encode::Hardware),
    Software(Box<Encoder>, YUVBuffer),
}

impl Codec {
    fn software(preset: Preset, screen: &Capturer) -> Result<Self> {
        Ok(Self::Software(
            Box::new(preset.encoder()?),
            YUVBuffer::new(screen.size.0, screen.size.1),
        ))
    }
}

struct Capture {
    codec: Codec,
    screen: Capturer,
    game: bool,
    adapter: i32,
}

impl Capture {
    #[cfg(test)]
    fn new(preset: Preset, source: Arc<Selection>, game: bool) -> Result<Self> {
        Self::with_adapter(preset, source, game, 0)
    }
    fn with_adapter(
        preset: Preset,
        source: Arc<Selection>,
        game: bool,
        adapter: i32,
    ) -> Result<Self> {
        let mut screen = Capturer::new(PROFILES[preset.quality()].0, source)?;
        let media = |kind| {
            crate::encode::Hardware::open(kind, screen.size, preset.fps(), preset.bitrate())
                .map(Codec::Media)
        };
        let nvidia =
            || NvEncoder::new(&screen, preset.fps(), preset.bitrate(), game).map(Codec::Nvidia);
        let hardware = match adapter {
            0 if std::env::var_os("MESH_DISABLE_NVENC").is_some_and(|v| v == "1") => None,
            1 => media(1),
            2 => nvidia().or_else(|| media(2)),
            _ => nvidia().or_else(|| media(1)).or_else(|| media(2)),
        };
        if matches!(hardware, Some(Codec::Media(_))) {
            screen.buffer_readback();
        }
        let codec = match hardware {
            Some(codec) => codec,
            None => Codec::software(preset, &screen)?,
        };
        Ok(Self {
            codec,
            screen,
            game,
            adapter,
        })
    }
    fn submit(&mut self, preset: Preset, key: bool, frame: &mut EncodedFrame) -> Result<bool> {
        if let Codec::Nvidia(hw) = &mut self.codec {
            frame.encoder = hw.name();
            match hw.submit(&mut self.screen, key, &mut frame.captured_us)? {
                1 => return Ok(true),
                0 => return Ok(false),
                _ => self.codec = Codec::software(preset, &self.screen)?,
            }
        }
        if let Codec::Media(hw) = &mut self.codec {
            frame.encoder = if hw.kind == 1 { "igpu" } else { "dgpu" };
            let start = Instant::now();
            let Some(pixels) = self.screen.media_frame(key, &mut frame.captured_us)? else {
                return Ok(false);
            };
            frame.stages[0] = start.elapsed().as_secs_f32() * 1000.0;
            let start = Instant::now();
            if hw.encode(pixels, key, &mut frame.data) {
                frame.stages[2] = start.elapsed().as_secs_f32() * 1000.0;
                ensure!(
                    self.screen.source.valid() && crate::gdi::interactive(),
                    "桌面已锁定或屏幕布局已变化，共享已停止"
                );
                return Ok(false);
            }
            self.codec = Codec::software(preset, &self.screen)?;
        }
        let Codec::Software(encoder, image) = &mut self.codec else {
            unreachable!()
        };
        frame.encoder = "cpu";
        if key {
            encoder.force_intra_frame();
        }
        let size = self.screen.size;
        frame.captured_us = clock_us();
        let pixels = self.screen.frame(&mut frame.captured_us)?;
        image.read_bgra8(BgraSliceU8::new(pixels, size));
        encoder.encode(&*image)?.write_vec(&mut frame.data);
        Ok(false)
    }

    fn receive(&mut self, preset: Preset, frame: &mut EncodedFrame, wait: u32) -> Result<bool> {
        if let Codec::Nvidia(hw) = &mut self.codec {
            match hw.receive(&self.screen, wait, &mut frame.data, &mut frame.stages)? {
                0 => return Ok(false),
                1 | 2 => return Ok(true),
                _ => {
                    frame.data.truncate(9);
                    self.codec = Codec::software(preset, &self.screen)?;
                }
            }
        }
        Ok(true)
    }
}

fn number(data: &[u8]) -> u64 {
    u64::from_le_bytes(data[1..9].try_into().unwrap())
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Request {
    route: usize,
    preset: Preset,
    epoch: u64,
    screen: u8,
}

const SCREENS: &[u8; 9] = b"\xffPMSCRN01";
const STATS: &[u8; 9] = b"\xffPMSTAT01";
const FPS_LIMIT: &[u8; 9] = b"\xffPMFPS001";
const GAME_MODE: &[u8; 9] = b"\xffPMGAME01";

struct View {
    epoch: u64,
    authorized: Arc<Selection>,
    source: Arc<Selection>,
}

impl Request {
    fn header(self) -> Vec<u8> {
        media::header(self.preset.0, self.epoch).to_vec()
    }
}

const PAUSED: &[u8; 9] = b"\xffPMPAUSE1";

fn black_frame(job: Request) -> Result<Vec<u8>> {
    let mut image = YUVBuffer::new(64, 64);
    image.read_bgra8(BgraSliceU8::new(&[0; 64 * 64 * 4], (64, 64)));
    let mut packet = job.header();
    Encoder::new()?.encode(&image)?.write_vec(&mut packet);
    ensure!(packet.len() > 9, "生成暂停画面失败");
    Ok(packet)
}

struct EncodedFrame {
    job: Request,
    captured_us: u64,
    data: Vec<u8>,
    encoder: &'static str,
    size: (usize, usize),
    stages: [f32; 3],
    submitted: bool,
}

impl EncodedFrame {
    fn new(job: Request, size: (usize, usize)) -> Self {
        Self {
            job,
            size,
            data: job.header(),
            captured_us: clock_us(),
            encoder: "-",
            stages: [0.0; 3],
            submitted: false,
        }
    }
}

fn encode_frames(
    mut jobs: mpsc::Receiver<Option<(Request, Arc<Selection>, ShareProfile)>>,
    output: mpsc::Sender<Result<EncodedFrame>>,
) {
    // DXGI/GDI resources stay on their owning thread. Only the network loop touches the sockets.
    let mut encoder: Option<(Request, Capture)> = None;
    let mut pending = VecDeque::<EncodedFrame>::with_capacity(4);
    let send = |frame| {
        output
            .blocking_send(Ok(frame))
            .map_err(|_| anyhow!("观看已结束"))
    };
    let mut run = || -> Result<()> {
        while !output.is_closed() {
            let input = if let Some(frame) = pending.front_mut() {
                let (prev, capture) = encoder.as_mut().context("缺少编码器")?;
                if !frame.submitted || capture.receive(prev.preset, frame, 1)? {
                    send(pending.pop_front().unwrap())?;
                    continue;
                }
                if pending.len() == 4 {
                    continue;
                }
                let Ok(input) = jobs.try_recv() else { continue };
                input
            } else {
                let Some(input) = jobs.blocking_recv() else {
                    break;
                };
                input
            };
            let Some((job, source, profile)) = input else {
                for frame in pending.drain(..) {
                    send(frame)?;
                }
                encoder = None;
                continue;
            };
            let preset = job.preset.limited(profile.limit);
            if encoder.as_ref().is_some_and(|(prev, capture)| {
                prev.preset != preset
                    || capture.game != profile.game
                    || capture.adapter != profile.adapter
                    || !Arc::ptr_eq(&capture.screen.source, &source)
            }) {
                for frame in pending.drain(..) {
                    send(frame)?;
                }
                encoder = None;
            }
            if encoder.is_none() {
                encoder = Some((
                    job,
                    Capture::with_adapter(preset, source, profile.game, profile.adapter)?,
                ));
            }
            let (prev, capture) = encoder.as_mut().unwrap();
            let mut frame = EncodedFrame::new(job, capture.screen.size);
            let submitted = capture.submit(preset, job.epoch != prev.epoch, &mut frame)?;
            *prev = Request { preset, ..job };
            frame.submitted = submitted;
            pending.push_back(frame);
        }
        Ok(())
    };
    if let Err(e) = run() {
        let _ = output.blocking_send(Err(e));
    }
}

pub async fn capture(mut links: Links, app: &App, id: u32) -> Result<()> {
    let _resolution = TimerResolution(unsafe { winapi::um::timeapi::timeBeginPeriod(1) == 0 });
    let (jobs, input) = mpsc::channel(5);
    let (output, mut frames) = mpsc::channel(4);
    tokio::task::spawn_blocking(move || encode_frames(input, output));
    let mut active: Option<Request> = None;
    let mut pending: Option<Request> = None;
    let mut busy: VecDeque<Arc<Selection>> = VecDeque::with_capacity(4);
    let mut paused_at = None;
    let mut view: Option<View> = None;
    let mut next_due = Instant::now();
    let mut announced = None;
    let mut switch = Switch::default();
    loop {
        tokio::select! {
            result=switch.tasks.join_next(),if !switch.tasks.is_empty()=>{
                if let Some(Ok(Ok(Event::Ready(candidate))))=result {
                    links.stage(candidate,true);
                } else {
                    app.nodes.lock().unwrap().fail("");
                    links.send(switch.route,&switch.message(nodes::FAILED)).await;
                }
            }
            frame=frames.recv()=>{
                let frame=frame.context("视频编码线程已停止")??;
                let source=busy.pop_front().context("缺少采集屏幕")?;
                if active==Some(frame.job) {
                    let current=app.display.lock().unwrap().as_ref().is_some_and(|s|Arc::ptr_eq(s,&source));
                    let EncodedFrame{encoder,size,stages,..}=frame;
                    let has_pixels=current && frame.data.len()>9;
                    if links.send_frame(frame,current).await && has_pixels {
                        app.room.lock().unwrap().sent(id,encoder,size,stages);
                    }
                }
            }
            packet=links.next()=>{
                let Some((mut i,request))=packet? else {return Ok(())};
                if i==CANDIDATE {
                    if request.is_empty() {app.nodes.lock().unwrap().fail("");continue;}
                    if request==PROBE {
                        if !links.send(i,PROBE).await {app.nodes.lock().unwrap().fail("");}
                        continue;
                    }
                    if request[0]==PING {links.pong(i,request).await; continue;}
                    ensure!(matches!(request.len(),9|10),"无效切换请求");
                    if active.is_some_and(|r|number(&request)<=r.epoch) {
                        links.paths[CANDIDATE]=None;
                        app.nodes.lock().unwrap().fail("");
                        continue;
                    }
                    links.try_relay();
                    i=1;
                }
                if i==1 && request==COMMIT && links.trial.is_some() {
                    links.commit(app,switch.index);
                    continue;
                }
                if request==nodes::CAPABILITY {links.send(i,nodes::SUPPORTED).await;continue;}
                if request[0]==nodes::OFFER && request.len()==nodes::OFFER_SIZE {
                    if links.trial.is_some() || links.paths[CANDIDATE].is_some() || !switch.accept(app,i,&request,links.auth.clone()) {
                        let mut rejected=vec![nodes::FAILED];
                        rejected.extend(&request[1..25]);
                        rejected.push(1);
                        links.send(i,&rejected).await;
                    }
                    continue;
                }
                if request.len()==17 && request.starts_with(STATS) {
                    if active.is_some_and(|job|job.route==i){
                        let values=std::array::from_fn(|n|u16::from_le_bytes([request[9+n*2],request[10+n*2]]));
                        app.room.lock().unwrap().report(id,values);
                    }
                    continue;
                }
                ensure!(matches!(request.len(),9|10),"会话只允许观看");
                if request[0]==PING {links.pong(i,request).await; continue;}
                let job=Request{route:i,preset:Preset::parse(request[0])?,epoch:number(&request),screen:request.get(9).copied().unwrap_or(0)};
                if let Some(current)=active {
                    if job.epoch<current.epoch {continue;}
                    ensure!(job.epoch!=current.epoch || job==current,"无效的画质请求");
                }
                if active!=Some(job) {
                    active=Some(job);
                    pending=None;
                    next_due=Instant::now();
                    app.room.lock().unwrap().connected(id,ROUTE[i]);
                    links.send(i,STATS).await;
                }
                let profile=app.room.lock().unwrap().profile;
                let limit=profile.limit;
                if announced!=Some((job.epoch,profile)) {
                    announced=Some((job.epoch,profile));
                    next_due=Instant::now();
                    for (tag,value) in [(FPS_LIMIT,limit.fps() as u8),(GAME_MODE,u8::from(profile.game))] {
                        let mut notice=tag.to_vec();
                        notice.extend(job.epoch.to_le_bytes());
                        notice.push(value);
                        links.send(i,&notice).await;
                    }
                }
                // A header-only reply retires a redundant pull before capture. Never drop encoded reference frames.
                if pending.is_some() || Instant::now()+job.preset.limited(limit).period()/3 < next_due {
                    links.send(i,&request[..9]).await;
                }else{pending=Some(job);}
            }
        }
        if busy.is_empty() || (busy.len() < 4 && app.room.lock().unwrap().profile.game) {
            if let Some(job) = pending.take() {
                let profile = app.room.lock().unwrap().profile;
                let period = job.preset.limited(profile.limit).period();
                // Allow one frame of jitter at high rates without accumulating a backlog.
                let slack = if period < Duration::from_millis(16) {
                    period
                } else {
                    period / 3
                };
                next_due = next_due.max(Instant::now() - slack) + period;
                let selected = app.display.lock().unwrap().clone();
                if let Some(authorized) = selected {
                    let source = if let Some(current) = view
                        .as_ref()
                        .filter(|v| v.epoch == job.epoch && Arc::ptr_eq(&v.authorized, &authorized))
                    {
                        current.source.clone()
                    } else {
                        let source = authorized.focus(job.screen)?;
                        let mut notice = SCREENS.to_vec();
                        notice.extend(job.epoch.to_le_bytes());
                        notice.extend(authorized.viewer_layout().as_bytes());
                        if !links.send(job.route, &notice).await {
                            continue;
                        }
                        view = Some(View {
                            epoch: job.epoch,
                            authorized: authorized.clone(),
                            source: source.clone(),
                        });
                        source
                    };
                    jobs.send(Some((job, source, profile)))
                        .await
                        .map_err(|_| anyhow!("无法提交采集请求"))?;
                    busy.push_back(authorized);
                    paused_at = None;
                } else if paused_at != Some(job.epoch) {
                    jobs.send(None)
                        .await
                        .map_err(|_| anyhow!("视频编码线程已停止"))?;
                    // Older viewers ignore the ping extension and display the black keyframe.
                    let mut notice = PAUSED.to_vec();
                    notice.extend(job.epoch.to_le_bytes());
                    let blank = black_frame(job)?;
                    if links.send(job.route, &notice).await && links.send(job.route, &blank).await {
                        paused_at = Some(job.epoch);
                    }
                } else {
                    links.send(job.route, &job.header()).await;
                }
            }
        }
    }
}

#[derive(Default)]
struct Meter {
    frames: u32,
    bytes: usize,
    fps: f64,
    mbps: f64,
    width: usize,
    height: usize,
    decode_ms: f64,
    spare: Vec<u8>,
    hardware: Option<crate::decode::Hardware>,
    tried_hw: bool,
    slow_frames: u8,
    restart: bool,
}
impl Meter {
    fn display(&mut self, app: &App, decoder: &mut Decoder, data: &[u8]) -> Result<bool> {
        if data.is_empty() {
            return Ok(false);
        }
        self.bytes += data.len();
        let start = Instant::now();
        if let Some(hw) = &mut self.hardware {
            if let Some((w, h)) = hw.decode(data, &mut self.spare) {
                self.width = w;
                self.height = h;
                self.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
                self.frames += 1;
                self.spare = app.publish(std::mem::take(&mut self.spare));
                return Ok(true);
            }
            self.hardware = None;
            if self.width != 0 {
                self.restart = true;
                return Ok(false);
            }
        }
        if let Some(image) = decoder.decode(data)? {
            let (width, height) = image.dimensions();
            ensure!(width <= 3840 && height <= 2160, "画面尺寸超限");
            let mut frame = std::mem::take(&mut self.spare);
            frame.resize(8 + width * height * 4, 0);
            frame[..4].copy_from_slice(&(width as u32).to_le_bytes());
            frame[4..8].copy_from_slice(&(height as u32).to_le_bytes());
            image.write_rgba8(&mut frame[8..]);
            self.decode_ms = start.elapsed().as_secs_f64() * 1000.0;
            self.width = width;
            self.height = height;
            self.frames += 1;
            self.spare = app.publish(frame);
            return Ok(true);
        }
        Ok(false)
    }
    fn sample(&mut self, secs: f64) {
        self.fps = self.frames as f64 / secs;
        self.mbps = self.bytes as f64 * 8.0 / 1e6 / secs;
        self.frames = 0;
        self.bytes = 0;
    }
}

struct TimerResolution(bool);
impl Drop for TimerResolution {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                winapi::um::timeapi::timeEndPeriod(1);
            }
        }
    }
}

fn frame_clock(fps: u32) -> tokio::time::Interval {
    let period = Duration::from_secs_f64(1.0 / f64::from(fps));
    let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    tick
}

#[derive(Default)]
struct PathTiming {
    baseline_ms: Option<u32>,
    latest_ms: Option<u32>,
    outstanding: Option<u64>,
}

impl PathTiming {
    fn reply(&mut self, stamp: u64, now: u64) {
        if self.outstanding != Some(stamp) {
            return;
        }
        let elapsed = now.saturating_sub(stamp).div_ceil(1000) as u32;
        self.latest_ms = Some(elapsed);
        self.baseline_ms = Some(self.baseline_ms.map_or(elapsed, |old| old.min(elapsed)));
        self.outstanding = None;
    }

    fn window(&self, fps: u32) -> u32 {
        // Queueing delay must never increase the number of requests being queued.
        let base = self.baseline_ms.unwrap_or(0).min(250);
        let network = (fps * base).div_ceil(1000);
        let congested = self.latest_ms.is_some_and(|ms| ms > base + 20);
        (network + if congested { 0 } else { 2 }).clamp(2, 38)
    }

    fn display(&self) -> i64 {
        self.latest_ms.map_or(-1, i64::from)
    }
}

// Legacy NVENC hosts signal Level 6.x for high refresh rates. OpenH264's
// level table stops at 5.2, which covers the frame dimensions used here.
fn compatible_sps(frame: &mut [u8]) {
    if !frame.starts_with(&[0, 0, 1]) && !frame.starts_with(&[0, 0, 0, 1]) {
        return;
    }
    let mut pos = 0;
    while pos + 7 <= frame.len() {
        let start = if frame.get(pos..pos + 4) == Some(&[0, 0, 0, 1]) {
            4
        } else if frame.get(pos..pos + 3) == Some(&[0, 0, 1]) {
            3
        } else {
            pos += 1;
            continue;
        };
        let nal = pos + start;
        match frame[nal] & 31 {
            1..=5 => break,
            7 if frame.get(nal + 1) == Some(&66)
                && frame
                    .get(nal + 3)
                    .is_some_and(|level| (60..=62).contains(level)) =>
            {
                frame[nal + 3] = 52
            }
            _ => (),
        }
        pos = nal + 1;
    }
}

pub async fn render(mut links: Links, app: &App) -> Result<()> {
    let _resolution = TimerResolution(unsafe { winapi::um::timeapi::timeBeginPeriod(1) == 0 });
    let mut decoder = Decoder::new()?;
    let start = Instant::now();
    let mut sample = start;
    let mut tick = frame_clock(Preferences::default().preset.fps());
    let mut timing = [PathTiming::default(), PathTiming::default()];
    let mut epoch = 0u64;
    let mut inflight = 0;
    let mut active = None;
    let mut meter = Meter::default();
    let mut hardware_disabled = false;
    let mut adapter = 0;
    let mut switch = Switch::default();
    let mut checked = false;
    let mut reporting = false;
    let mut host_fps = 144u32;
    let mut previous_route = 0;
    let mut paused = false;
    let mut blank_next = false;
    loop {
        let switching_trial = links.trial.is_some();
        tokio::select! {
            result=switch.tasks.join_next(),if !switch.tasks.is_empty()=>{
                match result {
                    Some(Ok(Ok(Event::Registered(ep,udp,offer))))=>{
                        let route=app.preferences.lock().unwrap().select(links.available())?;
                        if links.send(route,&offer).await {
                            switch.wait_for_peer(ep,udp,offer,links.auth.clone());
                        } else {app.nodes.lock().unwrap().fail("原线路已断开，请重试");}
                    }
                    Some(Ok(Ok(Event::Ready(candidate))))=>{
                        links.stage(candidate,false);
                        if !links.send(CANDIDATE,PROBE).await {app.nodes.lock().unwrap().fail("新节点验证失败");}
                    }
                    _=>app.nodes.lock().unwrap().fail("节点连接失败，请检查两端网络及公钥"),
                }
            }
            packet=links.next()=>{
                let Some((i,mut data))=packet? else {return Ok(())};
                if i==CANDIDATE {
                    if data==PROBE {
                        previous_route=app.preferences.lock().unwrap().route;
                        app.preferences.lock().unwrap().route=2;
                        links.try_relay();
                        // Invalidate replies still arriving on the old direct path before the next tick.
                        epoch+=1;
                        active=None;
                        timing[1]=PathTiming::default();
                        tick.reset_immediately();
                    } else {
                        links.paths[CANDIDATE]=None;
                        if active.is_some() && switching_trial {
                            app.preferences.lock().unwrap().route=previous_route;
                            epoch+=1;
                            active=None;
                            timing[1]=PathTiming::default();
                            tick.reset_immediately();
                        }
                        app.nodes.lock().unwrap().fail("新节点无响应，已保留原线路");
                    }
                    continue;
                }
                if data==STATS {reporting=true;continue;}
                if data.starts_with(GAME_MODE) {
                    if data.len()==18 && data[9..17]==epoch.to_le_bytes() && data[17]<=1
                        && active.is_some_and(|(route,_,_)|route==i) {
                        app.preferences.lock().unwrap().follow_game(data[17]==1,host_fps);
                    }
                    continue;
                }
                if data.starts_with(FPS_LIMIT) {
                    if data.len()==18 && data[9..17]==epoch.to_le_bytes() && RATES.contains(&data[17])
                        && active.is_some_and(|(route,_,_)|route==i) {
                        let requested=app.preferences.lock().unwrap().effective().preset.fps();
                        let previous=requested.min(host_fps);
                        host_fps=u32::from(data[17]);
                        if requested.min(host_fps)!=previous {tick=frame_clock(requested.min(host_fps));}
                    }
                    continue;
                }
                if data.starts_with(SCREENS) {
                    ensure!((17..=4113).contains(&data.len()), "无效的屏幕列表");
                    if data[9..17] == epoch.to_le_bytes() && active.is_some_and(|(route,_,_)|route==i) {
                        let layout = std::str::from_utf8(&data[17..]).context("无效的屏幕列表")?;
                        let mut remote = app.remote_layout.lock().unwrap();
                        if *remote != layout {
                            app.preferences.lock().unwrap().screen = 0;
                            *remote = layout.to_owned();
                        }
                    }
                    continue;
                }
                if data==nodes::SUPPORTED {app.nodes.lock().unwrap().supported=true;continue;}
                if data[0]==nodes::FAILED && data.get(1..25)==Some(switch.tag.as_slice()) && !switch.tasks.is_empty() {
                    switch.tasks=Default::default();
                    let reason=if data.get(25)==Some(&1) {"分享端未配置相同节点，请核对地址和公钥"} else {"分享端连接目标节点失败"};
                    app.nodes.lock().unwrap().fail(reason);
                    continue;
                }
                if data.starts_with(PAUSED) && data[9..]==epoch.to_le_bytes() && active.is_some_and(|(route,_,_)|route==i) {
                    blank_next=true;
                } else if data[0]==PING {
                    timing[i].reply(number(&data),start.elapsed().as_micros() as u64);
                } else if number(&data)==epoch {
                    ensure!(active.is_some_and(|(route, preset, _)| route == i && preset == data[0]) && inflight>0,"无效画面");
                    inflight-=1;
                    compatible_sps(&mut data[9..]);
                    if blank_next {
                        meter.hardware = None;
                        decoder = Decoder::new()?;
                    } else if !hardware_disabled && !meter.tried_hw && data.len()>9 {
                        meter.tried_hw=true;
                        meter.hardware=crate::decode::Hardware::open(adapter);
                        hardware_disabled=meter.hardware.is_none();
                    }
                    let displayed=meter.display(app,&mut decoder,&data[9..])?;
                    if displayed && meter.hardware.is_some() && adapter == 0 {
                        let target=app.preferences.lock().unwrap().effective().preset.fps().min(host_fps);
                        let budget=1000.0/f64::from(target);
                        meter.slow_frames=if meter.decode_ms>budget {meter.slow_frames+1} else {0};
                    }
                    if meter.restart || meter.slow_frames>=3 {
                        hardware_disabled=true;
                        epoch+=1;
                        active=None;
                        tick.reset_immediately();
                        continue;
                    }
                    if !displayed {continue;}
                    if blank_next {meter.tried_hw=false;meter.slow_frames=0;}
                    if paused != blank_next {
                        paused=blank_next;
                        app.show(&format!("viewing {}{}",ROUTE[i],if paused {" paused"} else {""}));
                    }
                    blank_next=false;
                    if switching_trial && i==1 && links.send(1,COMMIT).await {
                        links.commit(app,switch.index);
                    }
                }
            }
            _=tick.tick()=>{
                let available=links.available();
                if switching_trial && available & 2 == 0 {continue;}
                let prefs=app.preferences.lock().unwrap().effective();
                let i=prefs.select(available)?;
                if !checked {checked=links.send(i,nodes::CAPABILITY).await;}
                switch.start(app);
                let next = (i, prefs.preset.0, prefs.screen);
                let changed=active!=Some(next) || adapter!=prefs.adapter;
                if adapter!=prefs.adapter {
                    adapter=prefs.adapter;
                    hardware_disabled=false;
                }
                if changed {
                    host_fps=144;
                    tick=frame_clock(prefs.preset.fps());
                    active=Some(next);
                    epoch+=1;
                    inflight=0;
                    meter=Meter::default();
                    decoder=Decoder::new()?;
                    sample=Instant::now();
                    blank_next=false;
                    app.show(&format!("viewing {}{}",ROUTE[i],if paused {" paused"} else {""}));
                }
                let secs=sample.elapsed().as_secs_f64();
                if secs>=1.0 || changed {
                    if !changed {
                        meter.sample(secs);
                        if reporting {
                            let mut report=STATS.to_vec();
                            for value in [meter.width as u16,meter.height as u16,meter.fps.round() as u16,timing[i].display() as u16] {
                                report.extend(value.to_le_bytes());
                            }
                            links.send(i,&report).await;
                        }
                    }
                    sample=Instant::now();
                    for (route,path) in timing.iter_mut().enumerate(){
                        if links.paths[route].is_none() || path.outstanding.is_some() {
                            path.latest_ms=None;
                            continue;
                        }
                        let stamp=start.elapsed().as_micros() as u64;
                        path.outstanding=Some(stamp);
                        links.send(route,&media::header(PING, stamp)).await;
                    }
                }
                let window=timing[i].window(prefs.preset.fps().min(host_fps)) + 2 * u32::from(prefs.game.is_some());
                if inflight<window {
                    let mut request=media::header(prefs.preset.0,epoch).to_vec();
                    if prefs.screen != 0 {request.push(prefs.screen);}
                    if links.send(i,&request).await {inflight+=1;}
                }
                let lock = if prefs.game.is_some() { " game" } else { "" };
                let decode = meter.hardware.as_ref().map_or("cpu", |hw| hw.name());
                *app.stats.lock().unwrap()=format!("{} {} {} {} {} {:.1} {:.2} {} {} {:.1} {host_fps} {}{lock} {decode}",
                    available,i,prefs.preset.quality(),timing[0].display(),timing[1].display(),meter.fps,meter.mbps,meter.width,meter.height,meter.decode_ms,prefs.preset.fps());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pair() -> Result<(Wire, Wire)> {
        use mesh_protocol::wire;
        use tokio::net::{TcpListener, TcpStream};
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let client = TcpStream::connect(listener.local_addr()?).await?;
        Ok((wire(listener.accept().await?.0)?, wire(client)?))
    }

    #[tokio::test]
    async fn clock_probe_extends_only_exact_pings_and_keeps_pause_legacy() -> Result<()> {
        sodiumoxide::init().unwrap();
        let (host, mut peer) = pair().await?;
        let (rx, tx) = (SessionKey([1; 32]), SessionKey([2; 32]));
        let mut cipher = MediaCipher::new(&tx, &rx, 0);
        let links = Links::new([Some(host), None], (rx, tx), true);
        let app = App::default();
        let viewer = async {
            for ping in [
                b"\xffPMT6\x04\x03\x02\x81".as_slice(),
                b"\xffPMT7\x04\x03\x02\x01",
                b"\xffPMT7\x04\x03\x02\x01\x00",
            ] {
                peer.send(cipher.seal(ping)?.into()).await?;
                assert_eq!(cipher.open(&peer.next().await.unwrap()?)?, ping);
            }
            let probe = b"\xffPMT7\x04\x03\x02\x81";
            peer.send(cipher.seal(probe)?.into()).await?;
            let reply = cipher.open(&peer.next().await.unwrap()?)?;
            assert_eq!(reply.len(), 17);
            assert_eq!(&reply[..9], probe);

            let pull = media::header(0x32, 7);
            peer.send(cipher.seal(&pull)?.into()).await?;
            for notice in [STATS, FPS_LIMIT, GAME_MODE, PAUSED] {
                assert!(cipher
                    .open(&peer.next().await.unwrap()?)?
                    .starts_with(notice));
            }
            let blank = cipher.open(&peer.next().await.unwrap()?)?;
            assert_eq!(&blank[..9], &pull);
            assert!(blank.len() > 9);
            Ok::<_, anyhow::Error>(())
        };
        tokio::select! {
            result=capture(links,&app,1)=>{result?;anyhow::bail!("capture stopped");},
            result=timeout(IDLE,viewer)=>result?,
        }
    }

    #[tokio::test]
    async fn late_candidate_after_direct_rollback_keeps_capture_alive() -> Result<()> {
        sodiumoxide::init().unwrap();
        let (first, mut direct) = pair().await?;
        let (second, mut candidate) = pair().await?;
        let mut d = MediaCipher::new(&SessionKey([2; 32]), &SessionKey([1; 32]), 0);
        let mut c = MediaCipher::new(&SessionKey([4; 32]), &SessionKey([3; 32]), 1);
        let mut links = Links::new(
            [Some(first), None],
            (SessionKey([1; 32]), SessionKey([2; 32])),
            true,
        );
        links.stage(
            nodes::Candidate {
                wire: second,
                keys: (SessionKey([3; 32]), SessionKey([4; 32])),
            },
            true,
        );
        let app = App::default();
        let viewer = async {
            direct.send(d.seal(&media::header(0x32, 3))?.into()).await?;
            assert_eq!(d.open(&direct.next().await.unwrap()?)?, STATS);
            let probe = b"\xffPMT7\x01\x00\x00\x80";
            candidate.send(c.seal(probe)?.into()).await?;
            let reply = c.open(&candidate.next().await.unwrap()?)?;
            assert_eq!(reply.len(), 17);
            assert_eq!(&reply[..9], probe);
            candidate
                .send(c.seal(&media::header(0x32, 2))?.into())
                .await?;
            assert!(candidate.next().await.is_none());
            let ping = media::header(PING, 100);
            direct.send(d.seal(&ping)?.into()).await?;
            loop {
                if d.open(&direct.next().await.context("direct closed")??)? == ping {
                    break;
                }
            }
            Ok::<_, anyhow::Error>(())
        };
        tokio::select! {
            result=capture(links,&app,1)=>{result?;anyhow::bail!("capture stopped");},
            result=timeout(IDLE,viewer)=>result?,
        }
    }

    #[tokio::test]
    async fn timed_frames_follow_the_negotiated_link_through_trial_and_rollback() -> Result<()> {
        sodiumoxide::init().unwrap();
        let (relay, mut old_peer) = pair().await?;
        let (candidate, mut new_peer) = pair().await?;
        let (rx, tx) = (SessionKey([1; 32]), SessionKey([2; 32]));
        let mut old_cipher = MediaCipher::new(&tx, &rx, 1);
        let mut links = Links::new([None, Some(relay)], (rx, tx), true);
        let (rx, tx) = (SessionKey([3; 32]), SessionKey([4; 32]));
        let mut new_cipher = MediaCipher::new(&tx, &rx, 1);
        links.stage(
            nodes::Candidate {
                wire: candidate,
                keys: (rx, tx),
            },
            true,
        );
        let probe = b"\xffPMT7\x04\x03\x02\x81";
        let before = clock_us();
        links.pong(CANDIDATE, probe.to_vec()).await;
        let reply = new_cipher.open(&new_peer.next().await.unwrap()?)?;
        let stamp = u64::from_le_bytes(reply[9..].try_into()?);
        assert!((before..=clock_us()).contains(&stamp));
        let malformed = b"\xffPMT7\x04\x03\x02\x01\x00";
        links.pong(1, malformed.to_vec()).await;
        assert_eq!(
            old_cipher.open(&old_peer.next().await.unwrap()?)?,
            malformed
        );
        let job = Request {
            route: 1,
            preset: Preset(0x32),
            epoch: 7,
            screen: 0,
        };
        let frame = || {
            let mut frame = EncodedFrame::new(job, (128, 72));
            frame.data.extend_from_slice(&[0, 0, 0, 1, 0x65]);
            frame
        };
        let legacy = [0x32, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0x65];
        assert!(links.send_frame(frame(), true).await);
        assert_eq!(old_cipher.open(&old_peer.next().await.unwrap()?)?, legacy);
        links.try_relay();
        let pending = frame();
        let captured = pending.captured_us;
        assert!(stamp <= captured && captured <= clock_us());
        assert!(links.send_frame(pending, true).await);
        let timed = new_cipher.open(&new_peer.next().await.unwrap()?)?;
        assert_eq!(timed[0], 0xb2);
        assert_eq!(&timed[1..14], &legacy[1..]);
        assert_eq!(&timed[14..], &captured.to_le_bytes());
        let mut cached = frame();
        cached.captured_us = u64::MAX;
        assert!(links.send_frame(cached, true).await);
        assert_eq!(new_cipher.open(&new_peer.next().await.unwrap()?)?, legacy);
        for (response, current) in [(frame(), false), (EncodedFrame::new(job, (128, 72)), true)] {
            assert!(links.send_frame(response, current).await);
            assert_eq!(
                new_cipher.open(&new_peer.next().await.unwrap()?)?,
                &legacy[..9]
            );
        }
        links.rollback();
        assert!(links.send_frame(frame(), true).await);
        assert_eq!(old_cipher.open(&old_peer.next().await.unwrap()?)?, legacy);
        Ok(())
    }

    #[tokio::test]
    async fn candidate_keeps_relay_counters_after_promotion() -> Result<()> {
        use mesh_protocol::wire;
        use sodiumoxide::crypto::secretbox::{Key, Nonce};
        use tokio::net::{TcpListener, TcpStream};

        sodiumoxide::init().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let (local, peer) = tokio::try_join!(
            TcpStream::connect(listener.local_addr()?),
            listener.accept()
        )?;
        let mut peer = wire(peer.0)?;
        let mut links = Links::new(
            [None, None],
            (SessionKey([1; 32]), SessionKey([2; 32])),
            false,
        );
        links.stage(
            nodes::Candidate {
                wire: wire(local)?,
                keys: (SessionKey([3; 32]), SessionKey([4; 32])),
            },
            false,
        );
        for (route, counter) in [(CANDIDATE, 1), (1, 2)] {
            let mut n = [0; 24];
            n[0] = counter;
            n[8] = 1;
            assert!(links.send(route, PROBE).await);
            let packet = timeout(IDLE, peer.next()).await?.unwrap()?;
            assert_eq!(
                &packet[..],
                secretbox::seal(PROBE, &Nonce(n), &Key([4; 32]))
            );
            let reply = secretbox::seal(PROBE, &Nonce(n), &Key([3; 32]));
            peer.send(reply.into()).await?;
            assert_eq!(Links::read(&mut links.paths[route]).await?.unwrap(), PROBE);
            if route == CANDIDATE {
                links.try_relay();
            }
        }
        Ok(())
    }

    #[test]
    fn high_refresh_window_covers_the_path_without_growing_on_congestion() {
        let mut path = PathTiming::default();
        assert_eq!(path.window(144), 2);
        path.baseline_ms = Some(180);
        assert_eq!(path.window(144), 28);
        path.latest_ms = Some(280);
        assert_eq!(path.window(144), 26);
        path.baseline_ms = Some(500);
        assert_eq!(path.window(144), 36);
        path.baseline_ms = Some(20);
        path.latest_ms = Some(20);
        assert_eq!(path.window(144), 5);
    }

    #[test]
    fn presets_round_trip_and_reject_invalid_controls() {
        for quality in 0..5 {
            for fps in RATES {
                let p = Preset::new(quality, fps.into()).unwrap();
                assert_eq!(Preset::parse(p.0).unwrap(), p);
                assert_eq!(p.fps(), u32::from(fps));
                assert_eq!(p.quality(), quality as usize);
            }
        }
        let desktop = Preset::new(4, 24).unwrap();
        let mobile = Preset::new(1, 60).unwrap();
        assert_eq!(desktop.limited(mobile), Preset::new(1, 24).unwrap());
        assert_eq!(mobile.limited(desktop), desktop.limited(mobile));
        assert!(Preset::new(4, 145).is_none());
        assert!(Preset::new(5, 60).is_none());
        assert!(Preset::parse(PING).is_err());
        assert!(Preset::parse(0x70).is_err());
        assert_eq!(Preset::new(4, 144).unwrap().period().as_nanos(), 6_944_444);
    }

    #[test]
    fn game_locks_both_rates_and_restores_manual_settings() {
        let original = Preset::new(1, 24).unwrap();
        let mut viewer = Preferences {
            preset: original,
            ..Preferences::default()
        };
        assert!(ShareProfile::new(original, 3).is_none());
        viewer.follow_game(true, 90);
        assert_eq!(viewer.effective().preset, Preset::new(2, 60).unwrap());
        for (mode, fps) in [(1, 60), (2, 30), (1, 60)] {
            let profile = ShareProfile::new(original, mode).unwrap();
            viewer.follow_game(profile.game, profile.limit.fps());
            assert_eq!(viewer.effective().preset, Preset::new(2, fps).unwrap());
            assert_eq!(profile.limit, viewer.effective().preset);
        }
        viewer.follow_game(false, 144);
        assert_eq!(viewer.effective().preset, original);
    }

    #[test]
    fn pause_replaces_old_pixels_and_resume_decodes_a_fresh_keyframe() -> Result<()> {
        let job = Request {
            route: 0,
            preset: Preset::new(2, 30).unwrap(),
            screen: 0,
            epoch: 7,
        };
        let app = App::default();
        let mut decoder = Decoder::new()?;
        let mut meter = Meter::default();
        let mut image = YUVBuffer::new(128, 72);
        image.read_bgra8(BgraSliceU8::new(&[255; 128 * 72 * 4], (128, 72)));
        let white = job.preset.encoder()?.encode(&image)?.to_vec();
        assert!(meter.display(&app, &mut decoder, &white)?);
        let shown = app.frame.lock().unwrap().clone().unwrap();
        for _ in 0..90 {
            assert!(!meter.display(&app, &mut decoder, &[])?);
        }
        assert!(Arc::ptr_eq(
            &shown,
            app.frame.lock().unwrap().as_ref().unwrap()
        ));
        assert_eq!(meter.frames, 1);
        let blank = black_frame(job)?;
        assert_eq!(&blank[..9], job.header());
        assert!(meter.display(&app, &mut decoder, &blank[9..])?);
        assert!(!meter.display(&app, &mut decoder, &[])?);
        assert!(app.frame.lock().unwrap().as_ref().unwrap()[8..]
            .chunks_exact(4)
            .all(|p| p[..3].iter().all(|&v| v <= 3)));
        assert!(meter.display(&app, &mut decoder, &white)?);
        assert_eq!((meter.width, meter.height), (128, 72));
        assert!(app.frame.lock().unwrap().as_ref().unwrap()[8] > 245);
        Ok(())
    }

    #[test]
    #[ignore = "requires NVIDIA NVENC and an unlocked Windows desktop"]
    fn nvenc_produces_independently_decodable_keyframes() -> Result<()> {
        for (preset, game) in [
            (Preset::new(1, 60).unwrap(), false),
            (Preset::new(2, 60).unwrap(), true),
            (Preset::new(2, 30).unwrap(), true),
        ] {
            let mut capture = Capture::new(preset, crate::gdi::primary(), game)?;
            for key in [false, true] {
                let job = Request {
                    route: 0,
                    preset,
                    epoch: 1,
                    screen: 0,
                };
                let mut frame = EncodedFrame::new(job, capture.screen.size);
                assert!(capture.submit(preset, key, &mut frame)?);
                assert!(capture.receive(preset, &mut frame, 1000)?);
                assert!(matches!(frame.encoder, "gpu" | "nvenc" | "nv12" | "async"));
                let mut decoder = Decoder::new()?;
                let decoded = decoder
                    .decode(&frame.data[9..])?
                    .context("missing keyframe")?;
                assert_eq!(decoded.dimensions(), capture.screen.size);
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires an NVIDIA desktop with asynchronous NVENC"]
    fn nvenc_overlaps_two_pulls_in_order() -> Result<()> {
        let preset = Preset::new(2, 60).unwrap();
        let mut capture = Capture::new(preset, crate::gdi::primary(), true)?;
        let mut frames = Vec::new();
        for epoch in 1..=2 {
            let job = Request {
                route: 0,
                preset,
                epoch,
                screen: 0,
            };
            let mut frame = EncodedFrame::new(job, capture.screen.size);
            assert!(capture.submit(preset, true, &mut frame)?);
            assert!(matches!(frame.encoder, "nv12" | "async"));
            frames.push(frame);
        }
        for mut frame in frames {
            assert!(capture.receive(preset, &mut frame, 1000)?);
            let mut decoder = Decoder::new()?;
            assert_eq!(
                decoder
                    .decode(&frame.data[9..])?
                    .context("missing keyframe")?
                    .dimensions(),
                frame.size
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires Windows DXVA H.264 hardware"]
    fn dxva_decodes_nv12_with_visible_dimensions() -> Result<()> {
        let mut hw = crate::decode::Hardware::open(0).context("DXVA open failed")?;
        let preset = Preset::new(2, 60).unwrap();
        let mut encoder = preset.encoder()?;
        let mut image = YUVBuffer::new(1920, 1080);
        let mut frame = Vec::new();
        for value in [200, 40, 160] {
            image.read_bgra8(BgraSliceU8::new(
                &vec![value; 1920 * 1080 * 4],
                (1920, 1080),
            ));
            let bytes = encoder.encode(&image)?.to_vec();
            if bytes.is_empty() {
                continue;
            }
            assert_eq!(hw.decode(&bytes, &mut frame), Some((1920, 1080)));
            assert!(frame[8].abs_diff(value) < 25, "{} vs {}", frame[8], value);
        }
        assert!(!frame.is_empty());
        Ok(())
    }

    #[test]
    fn legacy_high_refresh_sps_only_changes_baseline_level() {
        for level in [52, 60, 61, 62] {
            let mut stream = [
                0, 0, 1, 9, 0xf0, 0, 0, 0, 1, 0x67, 66, 192, level, 0, 0, 1, 0x65, 66, 192, 61,
            ];
            let mut expected = stream;
            expected[12] = 52;
            compatible_sps(&mut stream);
            assert_eq!(stream, expected);
        }
        let mut truncated = [0, 0, 1, 0x67, 66];
        compatible_sps(&mut truncated);
        assert_eq!(truncated, [0, 0, 1, 0x67, 66]);
    }

    #[test]
    fn round_trip_4k_at_highest_preset() -> Result<()> {
        let mut encoder = Preset::new(4, 144).unwrap().encoder()?;
        let mut decoder = Decoder::new()?;
        let app = App::default();
        let mut meter = Meter::default();
        let mut image = YUVBuffer::new(3840, 2160);
        image.read_bgra8(BgraSliceU8::new(&vec![127; 3840 * 2160 * 4], (3840, 2160)));
        let frame = encoder.encode(&image)?.to_vec();
        meter.display(&app, &mut decoder, &frame)?;
        assert_eq!((meter.width, meter.height), (3840, 2160));
        assert_eq!(
            app.frame.lock().unwrap().as_ref().unwrap().len(),
            3840 * 2160 * 4 + 8
        );
        Ok(())
    }
}
