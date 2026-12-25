use crate::{
    video::{Preset, ShareProfile},
    INSTANCE,
};
use std::{collections::BTreeMap, fmt::Write, time::Instant};
use tokio::sync::oneshot;

pub enum Admission {
    Duplicate,
    Full,
    Seat(u32, oneshot::Receiver<bool>, oneshot::Receiver<()>),
}

struct Sent {
    size: (usize, usize),
    start: Instant,
    last: Instant,
    frames: u32,
    fps: u16,
}

impl Sent {
    fn new(size: (usize, usize), now: Instant) -> Self {
        Self {
            size,
            start: now,
            last: now,
            frames: 0,
            fps: u16::MAX,
        }
    }
    fn record(&mut self, size: (usize, usize), now: Instant) {
        if self.size != size || now.duration_since(self.last).as_secs() >= 2 {
            *self = Self::new(size, now);
            return;
        }
        self.last = now;
        self.frames += 1;
        let elapsed = now.duration_since(self.start).as_secs_f64();
        if elapsed >= 1.0 {
            self.fps = (self.frames as f64 / elapsed).round() as u16;
            self.frames = 0;
            self.start = now;
        }
    }
}

struct Viewer {
    session: Vec<u8>,
    address: String,
    decision: Option<oneshot::Sender<bool>>,
    stop: Option<oneshot::Sender<()>>,
    joined: Option<Instant>,
    route: &'static str,
    encoder: &'static str,
    stages: [f32; 3],
    sample: Option<(Instant, [u16; 4])>,
    sent: Option<Sent>,
}

pub struct Room {
    viewers: BTreeMap<u32, Viewer>,
    serial: u32,
    limit: usize,
    automatic: bool,
    pub profile: ShareProfile,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            viewers: Default::default(),
            serial: 0,
            limit: 1,
            automatic: false,
            profile: ShareProfile::new(Preset::new(4, 144).unwrap(), 0).unwrap(),
        }
    }
}

impl Room {
    pub fn admit(&mut self, address: String, session: &[u8]) -> Admission {
        if self.viewers.values().any(|v| v.session == session) {
            return Admission::Duplicate;
        }
        if self.viewers.len() >= self.limit {
            return Admission::Full;
        }
        let (decision, rx) = oneshot::channel();
        let (stop, cancel) = oneshot::channel();
        self.serial += 1;
        self.viewers.insert(
            self.serial,
            Viewer {
                session: session.to_vec(),
                address,
                decision: Some(decision),
                stop: Some(stop),
                joined: None,
                route: "-",
                encoder: "-",
                stages: [0.0; 3],
                sample: None,
                sent: None,
            },
        );
        if self.automatic {
            self.act(self.serial, 1);
        }
        Admission::Seat(self.serial, rx, cancel)
    }
    pub fn act(&mut self, id: u32, action: i32) {
        let Some(viewer) = self.viewers.get_mut(&id) else {
            return;
        };
        match action {
            0 | 1 => {
                if let Some(tx) = viewer.decision.take() {
                    let _ = tx.send(action == 1);
                }
            }
            2 => {
                if let Some(tx) = viewer.stop.take() {
                    let _ = tx.send(());
                }
            }
            _ => (),
        }
    }
    pub fn remove(&mut self, id: u32) {
        self.viewers.remove(&id);
    }
    pub fn connected(&mut self, id: u32, route: &'static str) {
        if let Some(v) = self.viewers.get_mut(&id) {
            v.joined.get_or_insert_with(Instant::now);
            v.sample = None;
            v.sent = None;
            v.route = route;
        }
    }
    pub fn sent(&mut self, id: u32, name: &'static str, size: (usize, usize), stages: [f32; 3]) {
        if let Some(v) = self.viewers.get_mut(&id) {
            v.encoder = name;
            if v.sent
                .as_ref()
                .is_none_or(|s| s.size != size || s.start.elapsed().as_secs() >= 1)
            {
                v.stages = stages;
            }
            let now = Instant::now();
            match &mut v.sent {
                Some(sent) => sent.record(size, now),
                None => v.sent = Some(Sent::new(size, now)),
            }
        }
    }
    pub fn report(&mut self, id: u32, values: [u16; 4]) {
        if let Some(v) = self.viewers.get_mut(&id) {
            v.sample = Some((Instant::now(), values));
        }
    }
    pub fn snapshot(&self) -> String {
        let mut out = String::new();
        for (id, v) in &self.viewers {
            let state = if v.decision.is_some() {
                "request"
            } else if v.joined.is_none() {
                "connecting"
            } else {
                v.route
            };
            let seconds = v.joined.map_or(0, |start| start.elapsed().as_secs());
            let sample = v
                .sample
                .filter(|(time, _)| time.elapsed().as_secs() < 4)
                .map(|(_, data)| data);
            let sent = v.sent.as_ref().filter(|s| s.last.elapsed().as_secs() < 2);
            let (source, [width, height, fps, rtt]) = match (sample, sent) {
                (Some([w, h, fps, rtt]), _) if w > 0 && h > 0 && w <= 3840 && h <= 2160 => {
                    ("view", [w, h, fps, rtt])
                }
                (_, Some(s)) => ("sent", [s.size.0 as u16, s.size.1 as u16, s.fps, u16::MAX]),
                _ => ("-", [0, 0, u16::MAX, u16::MAX]),
            };
            writeln!(
                out,
                "{id} {state} {} {seconds} {width} {height} {fps} {rtt} {} {source} {:.1} {:.1} {:.1}",
                v.address, v.encoder, v.stages[0], v.stages[1], v.stages[2]
            )
            .unwrap();
        }
        out
    }
}

#[no_mangle]
pub extern "C" fn mesh_share_settings(quality: i32, fps: i32, limit: i32, automatic: i32) -> i32 {
    mesh_share_options(quality, fps, limit, automatic, 0)
}

#[no_mangle]
pub extern "C" fn mesh_share_options(
    quality: i32,
    fps: i32,
    limit: i32,
    automatic: i32,
    game: i32,
) -> i32 {
    let Some(mut profile) =
        Preset::new(quality, fps).and_then(|preset| ShareProfile::new(preset, game))
    else {
        return 0;
    };
    let instance = INSTANCE.lock().unwrap();
    let Some(app) = instance.as_ref() else {
        return 0;
    };
    let mut room = app.room.lock().unwrap();
    if !(1..=8).contains(&limit) || (limit as usize) < room.viewers.len() {
        return 0;
    }
    room.limit = limit as usize;
    room.automatic = automatic == 1;
    profile.adapter = room.profile.adapter;
    room.profile = profile;
    1
}

#[no_mangle]
pub extern "C" fn mesh_viewer_action(id: u32, action: i32) {
    if let Some(app) = INSTANCE.lock().unwrap().as_ref() {
        app.room.lock().unwrap().act(id, action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pending_slots_and_actions_are_independent() {
        let mut room = Room::default();
        let Admission::Seat(a, mut first, mut stopped) = room.admit("a".into(), &[1]) else {
            panic!()
        };
        assert!(first.try_recv().is_err());
        assert!(matches!(room.admit("a".into(), &[1]), Admission::Duplicate));
        assert!(matches!(room.admit("b".into(), &[2]), Admission::Full));
        room.limit = 2;
        room.automatic = true;
        let Admission::Seat(b, mut second, mut other) = room.admit("b".into(), &[2]) else {
            panic!()
        };
        assert!(second.try_recv().unwrap());
        room.act(a, 1);
        assert!(first.try_recv().unwrap());
        room.connected(b, "relay");
        room.sent(b, "gpu", (1280, 720), [1.0, 0.1, 2.0]);
        assert!(room
            .snapshot()
            .contains("1280 720 65535 65535 gpu sent 1.0 0.1 2.0"));
        room.report(b, [1280, 720, 24, 31]);
        assert!(room.snapshot().contains("1280 720 24 31 gpu view"));
        room.viewers.get_mut(&b).unwrap().sample.as_mut().unwrap().0 -=
            std::time::Duration::from_secs(5);
        room.sent(b, "cpu", (960, 540), [0.0; 3]);
        assert!(room.snapshot().contains("960 540 65535 65535 cpu sent"));
        room.act(a, 2);
        stopped.try_recv().unwrap();
        assert!(other.try_recv().is_err());
        room.remove(a);
        assert!(matches!(room.admit("c".into(), &[3]), Admission::Seat(..)));
    }
}
