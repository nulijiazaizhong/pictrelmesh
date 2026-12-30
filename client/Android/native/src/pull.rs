use crate::session::Event;
use anyhow::{bail, ensure, Context, Result};
use mesh_protocol::media::{header, CLOCK_PREFIX, TIMED_FRAME};
use std::{fmt::Write, time::Duration};
use tokio::time::Instant;

const HEADER_LEN: usize = 9;
const PING: u8 = 255;
const RATES: [u8; 7] = [15, 24, 30, 60, 90, 120, 144];

#[derive(Debug, PartialEq, Eq)]
pub struct Frame {
    packet: Vec<u8>,
    pub(crate) key: bool,
    captured: Option<Instant>,
}

impl Frame {
    pub fn age_us(&self) -> Option<u64> {
        let age = Instant::now().checked_duration_since(self.captured?)?;
        (age < Duration::from_secs(8)).then_some(age.as_micros() as u64)
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.packet[HEADER_LEN..]
    }
}

#[derive(PartialEq)]
struct Screen {
    id: u8,
    x: i32,
    y: i32,
    device: String,
    width: i32,
    height: i32,
    primary: u8,
}

fn screens(layout: &[u8]) -> Result<Vec<Screen>> {
    let mut screens = Vec::<Screen>::new();
    for line in std::str::from_utf8(layout)
        .context("无效的屏幕列表")?
        .lines()
    {
        let mut fields = line.split_ascii_whitespace();
        let mut number = || {
            fields
                .next()
                .and_then(|s| s.parse::<i32>().ok())
                .context("无效的屏幕参数")
        };
        let id = u8::try_from(number()?).context("无效的屏幕编号")?;
        ensure!(
            id > 0 && screens.iter().all(|s| s.id != id),
            "无效的屏幕编号"
        );
        let (x, y, width, height, primary) =
            (number()?, number()?, number()?, number()?, number()?);
        ensure!(
            width > 0 && height > 0 && matches!(primary, 0 | 1),
            "无效的屏幕参数"
        );
        screens.push(Screen {
            id,
            x,
            y,
            device: fields.collect::<Vec<_>>().join(" "),
            width,
            height,
            primary: primary as u8,
        });
    }
    Ok(screens)
}

#[derive(Clone, Copy)]
struct ClockSample {
    local: Instant,
    remote_us: u64,
    rtt: Duration,
}

impl ClockSample {
    fn capture(self, stamp: u64) -> Option<Instant> {
        let delta = Duration::from_micros(stamp.abs_diff(self.remote_us));
        if delta > Duration::from_secs(16) {
            return None;
        }
        if stamp >= self.remote_us {
            self.local.checked_add(delta)
        } else {
            self.local.checked_sub(delta)
        }
    }
}

pub(crate) struct Pull {
    pub due: Instant,
    epoch: u64,
    pub suspended: bool,
    pub report: Option<Vec<u8>>,
    reporting: bool,
    screens: Vec<Screen>,
    layout_revision: u64,
    screen: u8,
    preset: u8,
    host_fps: Option<u8>,
    pub waiting: u64,
    outstanding_peak: usize,
    rate: u64,
    need_key: bool,
    skip_placeholder: bool,
    probe: u32,
    clocks: [Option<ClockSample>; 8],
    sent: Option<Instant>,
    samples: [u16; 8],
    pub route: &'static str,
    rtt: Option<u16>,
}

impl Pull {
    pub fn new() -> Self {
        Self {
            due: Instant::now(),
            epoch: 1,
            suspended: false,
            report: None,
            reporting: false,
            screens: Vec::new(),
            layout_revision: 0,
            screen: 0,
            preset: 0x32,
            host_fps: None,
            waiting: 0,
            outstanding_peak: 0,
            rate: 60,
            need_key: true,
            skip_placeholder: false,
            probe: 0,
            clocks: [None; 8],
            sent: None,
            samples: [u16::MAX; 8],
            route: "",
            rtt: None,
        }
    }

    pub fn status(&self) -> String {
        let mut text = format!(
            "{} {} {} {}",
            self.rtt.map_or(-1, i32::from),
            self.host_fps.map_or(-1, i32::from),
            self.screen,
            self.layout_revision
        );
        if !self.route.is_empty() {
            write!(text, " {}", self.route).unwrap();
        }
        for s in &self.screens {
            write!(text, "\n{} {} {} {}", s.id, s.width, s.height, s.primary).unwrap();
        }
        text
    }

    pub fn report(&mut self, width: i32, height: i32, fps: i32) {
        if !self.reporting
            || self.suspended
            || self.need_key
            || !(1..=3840).contains(&width)
            || !(1..=2160).contains(&height)
            || !(0..=65535).contains(&fps)
        {
            return;
        }
        let mut data = b"\xffPMSTAT01".to_vec();
        for n in [
            width as u16,
            height as u16,
            fps as u16,
            self.rtt.unwrap_or(u16::MAX),
        ] {
            data.extend(n.to_le_bytes());
        }
        self.report = Some(data);
    }

    pub fn configure(&mut self, quality: i32, fps: i32, screen: i32) -> bool {
        let Some(index) = RATES.iter().position(|&n| i32::from(n) == fps) else {
            return false;
        };
        if !(0..=4).contains(&quality)
            || (screen != 0 && !self.screens.iter().any(|s| i32::from(s.id) == screen))
        {
            return false;
        }
        self.preset = (index as u8) << 4 | quality as u8;
        self.screen = screen as u8;
        self.reset().is_ok()
    }

    fn requested(&self) -> u64 {
        RATES[(self.preset >> 4) as usize] as u64
    }

    pub fn reset(&mut self) -> Result<()> {
        self.epoch = self.epoch.checked_add(1).context("观看请求次数超限")?;
        self.waiting = 0;
        self.outstanding_peak = 0;
        self.need_key = true;
        self.skip_placeholder = false;
        self.report = None;
        self.host_fps = None;
        self.rate = self.requested();
        self.due = Instant::now();
        Ok(())
    }

    pub fn change_path(&mut self, route: &'static str) -> Result<()> {
        self.reset()?;
        self.sent = None;
        self.rtt = None;
        self.samples.fill(u16::MAX);
        self.clocks.fill(None);
        self.reporting = false;
        self.route = route;
        Ok(())
    }

    pub fn ping(&mut self) -> [u8; 9] {
        // Old viewers send elapsed microseconds, with the top bit clear.
        self.probe = self.probe.wrapping_add(1) | (1 << 31);
        if self.sent.replace(Instant::now()).is_some() && self.rtt.take().is_none() {
            self.samples.fill(u16::MAX);
            self.clocks.fill(None);
        }
        let mut query = [0; 9];
        query[..5].copy_from_slice(CLOCK_PREFIX);
        query[5..].copy_from_slice(&self.probe.to_le_bytes());
        query
    }

    fn pong(&mut self, packet: &[u8]) -> Result<()> {
        ensure!(matches!(packet.len(), 9 | 17), "无效的测时响应");
        if packet[5..9] != self.probe.to_le_bytes() {
            return Ok(());
        }
        let Some(sent) = self.sent.take() else {
            return Ok(());
        };
        let rtt = sent.elapsed();
        self.rtt = u16::try_from(rtt.as_micros().div_ceil(1000)).ok();
        if let Some(ms) = self.rtt {
            self.samples.rotate_right(1);
            self.samples[0] = ms;
        }
        if packet.len() == 9 {
            self.clocks.fill(None);
        } else if rtt < Duration::from_secs(1) {
            let local = sent + rtt / 2;
            let remote_us = u64::from_le_bytes(packet[9..].try_into()?);
            if let Some(old) = self.clocks[0] {
                let drift = old
                    .capture(remote_us)
                    .map(|predicted| predicted.max(local) - predicted.min(local));
                if drift.is_none_or(|d| d > (rtt + old.rtt) / 2 + Duration::from_millis(10)) {
                    self.clocks.fill(None);
                    return Ok(());
                }
            }
            self.clocks.rotate_right(1);
            self.clocks[0] = Some(ClockSample {
                local,
                remote_us,
                rtt,
            });
        }
        Ok(())
    }

    fn period(&self) -> Duration {
        Duration::from_secs_f64(1.0 / self.rate as f64)
    }

    fn window(&self) -> u64 {
        let mut samples = self.samples;
        samples.sort_unstable();
        let n = samples.partition_point(|&v| v != u16::MAX);
        if n == 0 {
            return 2;
        }
        let base = samples[0];
        let median = samples[(n - 1) / 2];
        let upper = samples[(n - 1) * 3 / 4];
        let isolated = self.rtt.is_some_and(|rtt| rtt > upper.saturating_add(20));
        let jitter = (upper - base).min(32);
        let ceiling = if n == 1 { 150 } else { 250 };
        let budget = u64::from(median.saturating_add(jitter).min(ceiling));
        ((self.rate * budget).div_ceil(1000) + if isolated { 0 } else { 2 }).clamp(2, 38)
    }

    pub fn burst_limit(&self) -> usize {
        if self.outstanding_peak > 3 {
            self.outstanding_peak
        } else {
            0
        }
    }

    pub fn request(&mut self, capacity: bool) -> Option<Vec<u8>> {
        let period = self.period();
        self.due = (self.due + period).max(Instant::now() + period / 2);
        if !capacity || self.suspended || self.waiting >= self.window() {
            return None;
        }
        if self.waiting == 0 {
            self.outstanding_peak = 0;
        }
        self.waiting += 1;
        self.outstanding_peak = self.outstanding_peak.max(self.waiting as usize);
        let mut request = header(self.preset, self.epoch).to_vec();
        if self.screen != 0 {
            request.push(self.screen);
        }
        Some(request)
    }

    fn control(&mut self, packet: &[u8]) -> Result<Option<Event>> {
        let tag = &packet[1..HEADER_LEN];
        let body = &packet[HEADER_LEN..];
        if matches!(
            tag,
            b"PMFPS001" | b"PMGAME01" | b"PMJPEG01" | b"PMPAUSE1" | b"PMSCRN01"
        ) && body.len() >= 8
            && (self.suspended || !body.starts_with(&self.epoch.to_le_bytes()))
        {
            return Ok(None);
        }
        match tag {
            b"PMSTAT01" => {
                ensure!(body.is_empty(), "无效的统计通告");
                self.reporting = true;
            }
            b"PMFPS001" => {
                ensure!(
                    body.len() == 9 && RATES.contains(&body[8]),
                    "无效的帧率上限"
                );
                self.host_fps = Some(body[8]);
                let rate = self.requested().min(body[8].into());
                if self.rate != rate {
                    self.rate = rate;
                    self.due = Instant::now() + self.period();
                }
            }
            b"PMGAME01" => ensure!(body.len() == 9 && body[8] <= 1, "无效的游戏模式"),
            b"PMJPEG01" => ensure!(body.len() == 8, "无效的画面通告"),
            b"PMPAUSE1" => {
                ensure!(body.len() == 8, "无效的画面通告");
                self.need_key = true;
                self.report = None;
                self.skip_placeholder = true;
                return Ok(Some(Event::Blank));
            }
            b"PMSCRN01" => {
                ensure!((8..=4104).contains(&body.len()), "无效的屏幕列表");
                let next = screens(&body[8..])?;
                if next == self.screens {
                    return Ok(None);
                }
                self.screens = next;
                self.layout_revision += 1;
                self.need_key = true;
                self.report = None;
                if self.screen != 0 && !self.screens.iter().any(|s| s.id == self.screen) {
                    self.screen = 0;
                    self.reset()?;
                }
                return Ok(Some(Event::Layout));
            }
            _ if packet.starts_with(CLOCK_PREFIX) => self.pong(packet)?,
            _ => ensure!(body.is_empty(), "无效的延迟响应"),
        }
        Ok(None)
    }

    pub fn receive(&mut self, mut packet: Vec<u8>) -> Result<Option<Event>> {
        ensure!(packet.len() >= HEADER_LEN, "画面数据不完整");
        if packet[0] == PING {
            return self.control(&packet);
        }
        if self.suspended || packet[1..HEADER_LEN] != self.epoch.to_le_bytes() {
            return Ok(None);
        }
        ensure!(
            packet[0] & !TIMED_FRAME == self.preset && self.waiting != 0,
            "无效的视频响应"
        );
        let captured = if packet[0] & TIMED_FRAME != 0 {
            ensure!(packet.len() > HEADER_LEN + 8, "缺少测时帧数据");
            let end = packet.len() - 8;
            let stamp = u64::from_le_bytes(packet[end..].try_into()?);
            packet.truncate(end);
            self.clocks
                .iter()
                .flatten()
                .filter(|s| s.local.elapsed() < Duration::from_secs(8))
                .min_by_key(|s| s.rtt)
                .and_then(|s| s.capture(stamp))
                .filter(|&at| at <= Instant::now())
        } else {
            None
        };
        self.waiting -= 1;
        if packet.len() == HEADER_LEN || std::mem::take(&mut self.skip_placeholder) {
            return Ok(None);
        }
        let key = key_frame(&packet[HEADER_LEN..])?;
        if self.need_key && !key {
            return Ok(None);
        }
        self.need_key = false;
        Ok(Some(Event::Frame(Frame {
            packet,
            key,
            captured,
        })))
    }
}

fn key_frame(frame: &[u8]) -> Result<bool> {
    ensure!(
        frame.starts_with(&[0, 0, 1]) || frame.starts_with(&[0, 0, 0, 1]),
        "无效的 H.264 帧头"
    );
    let (mut sps, mut pps) = (false, false);
    let mut starts = frame
        .windows(5)
        .enumerate()
        .filter_map(|(i, w)| (w[..3] == [0, 0, 1]).then_some(i))
        .peekable();
    while let Some(start) = starts.next() {
        let nal = frame[start + 3];
        ensure!(nal & 0x80 == 0, "无效的 H.264 数据");
        match nal & 31 {
            kind @ (7 | 8) => {
                let end = starts.peek().copied().unwrap_or(frame.len());
                if frame[start + 4..end].iter().any(|&byte| byte != 0) {
                    sps |= kind == 7;
                    pps |= kind == 8;
                }
            }
            5 => return Ok(sps && pps),
            1 => return Ok(false),
            _ => {}
        }
    }
    bail!("H.264 画面不完整")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn first_spike_and_missing_probes_do_not_flood_the_connection() -> Result<()> {
        let mut pull = Pull::new();
        for expected in [11, 17] {
            let query = pull.ping();
            tokio::time::advance(Duration::from_millis(250)).await;
            pull.receive(query.to_vec())?;
            assert_eq!(pull.window(), expected);
        }
        for _ in 0..17 {
            assert!(pull.request(true).is_some());
        }
        for _ in 0..3 {
            pull.ping();
            tokio::time::advance(Duration::from_secs(1)).await;
        }
        assert_eq!(pull.window(), 2);
        assert_eq!(pull.burst_limit(), 17);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn repeated_jitter_keeps_enough_requests_but_one_outlier_is_bounded() -> Result<()> {
        let mut p = Pull::new();
        for ms in [65, 80, 70, 90, 75, 88, 71, 95] {
            let q = p.ping();
            tokio::time::advance(Duration::from_millis(ms)).await;
            p.receive(q.to_vec())?;
        }
        let mut count = 0;
        while p.request(true).is_some() {
            count += 1;
        }
        assert!((7..=9).contains(&count), "window {count}");
        p.change_path("relay")?;
        assert!(p.request(true).is_some() && p.request(true).is_some());
        assert!(p.request(true).is_none());
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn clock_maps_remote_capture_to_local_time_and_expires() -> Result<()> {
        let mut pull = Pull::new();
        let query = pull.ping();
        assert_eq!(&query[..5], b"\xffPMT7");
        tokio::time::advance(Duration::from_millis(40)).await;
        pull.receive([query.as_slice(), &1_000_000u64.to_le_bytes()].concat())?;
        let take = |pull: &mut Pull, stamp: u64| -> Result<Frame> {
            let mut data = pull.request(true).unwrap();
            data[0] |= 0x80;
            let payload = [0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 2, 0, 0, 1, 0x65, 3];
            data.extend(payload);
            data.extend(stamp.to_le_bytes());
            let Some(Event::Frame(frame)) = pull.receive(data)? else {
                panic!("missing frame")
            };
            assert_eq!(frame.as_slice(), payload);
            Ok(frame)
        };
        let frame = take(&mut pull, 990_000)?;
        tokio::time::advance(Duration::from_millis(5)).await;
        assert_eq!(frame.age_us(), Some(35_000));
        assert_eq!(take(&mut pull, u64::MAX)?.age_us(), None);
        let future = take(&mut pull, 1_030_000)?;
        tokio::time::advance(Duration::from_millis(10)).await;
        assert_eq!(future.age_us(), None);
        let query = pull.ping();
        pull.receive([query.as_slice(), &1_535_000u64.to_le_bytes()].concat())?;
        assert_eq!(take(&mut pull, 1_030_000)?.age_us(), None);
        tokio::time::advance(Duration::from_secs(12)).await;
        assert_eq!(take(&mut pull, 13_000_000)?.age_us(), None);
        let query = pull.ping();
        pull.receive([query.as_slice(), &13_000_000u64.to_le_bytes()].concat())?;
        pull.change_path("relay")?;
        assert_eq!(take(&mut pull, 13_000_000)?.age_us(), None);
        Ok(())
    }

    #[test]
    fn frame_borrows_payload_at_original_packet_offset() -> Result<()> {
        let mut pull = Pull::new();
        let payload = [0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 2, 0, 0, 1, 0x65, 3];
        let mut packet = pull.request(true).unwrap();
        packet.extend(payload);
        let start = packet.as_ptr().wrapping_add(9);
        let Some(Event::Frame(frame)) = pull.receive(packet)? else {
            panic!("missing frame");
        };
        assert_eq!(frame.as_slice(), payload);
        assert_eq!(frame.as_slice().as_ptr(), start);
        Ok(())
    }
}
