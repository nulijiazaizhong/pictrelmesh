mod gdi;
mod nodes;
mod session;
mod video;
use anyhow::{Context, Result};
use std::{
    ffi::{c_char, CStr},
    sync::{Arc, Mutex},
};
use tokio::sync::{oneshot, Notify};

#[derive(Default)]
struct App {
    status: Mutex<String>,
    frame: Mutex<Option<Arc<Vec<u8>>>>,
    stats: Mutex<String>,
    preferences: Mutex<video::Preferences>,
    display: Mutex<Option<Arc<gdi::Selection>>>,
    remote_layout: Mutex<String>,
    nodes: Mutex<nodes::Nodes>,
    decision: Mutex<Option<oneshot::Sender<bool>>>,
    stop: Notify,
}

static FRAME_READY: Mutex<Option<extern "C" fn()>> = Mutex::new(None);

#[no_mangle]
pub extern "C" fn mesh_set_notifier(callback: Option<extern "C" fn()>) {
    *FRAME_READY.lock().unwrap() = callback;
}

#[no_mangle]
unsafe extern "C" fn mesh_acquire(
    pixels: *mut *const u8,
    width: *mut usize,
    height: *mut usize,
) -> *const Vec<u8> {
    let current = INSTANCE.lock().unwrap();
    let Some(app) = current.as_ref() else {
        return std::ptr::null();
    };
    let Some(frame) = app.frame.lock().unwrap().clone() else {
        return std::ptr::null();
    };
    *width = u32::from_le_bytes(frame[..4].try_into().unwrap()) as usize;
    *height = u32::from_le_bytes(frame[4..8].try_into().unwrap()) as usize;
    *pixels = frame.as_ptr().add(8);
    Arc::into_raw(frame)
}

#[no_mangle]
unsafe extern "C" fn mesh_release(frame: *const Vec<u8>) {
    drop(Arc::from_raw(frame));
}

impl App {
    fn publish(&self, frame: Vec<u8>) -> Vec<u8> {
        let previous = self.frame.lock().unwrap().replace(Arc::new(frame));
        if let Some(notify) = *FRAME_READY.lock().unwrap() {
            notify();
        }
        previous.and_then(Arc::into_inner).unwrap_or_default()
    }
    fn show(&self, text: &str) {
        *self.status.lock().unwrap() = text.to_owned();
    }
    async fn approve(&self, addr: &str) -> Result<bool> {
        let (tx, rx) = oneshot::channel();
        *self.decision.lock().unwrap() = Some(tx);
        self.show(&format!("request {addr}"));
        let accepted = tokio::time::timeout(std::time::Duration::from_secs(30), rx)
            .await
            .context("请求已超时")??;
        self.show("connecting");
        Ok(accepted)
    }
}

static INSTANCE: Mutex<Option<Arc<App>>> = Mutex::new(None);

#[no_mangle]
pub extern "C" fn mesh_stop() {
    if let Some(app) = INSTANCE.lock().unwrap().take() {
        app.stop.notify_one();
    }
}

#[no_mangle]
pub extern "C" fn mesh_preferences(route: i32, quality: i32, fps: i32) {
    if !(0..=2).contains(&route) {
        return;
    }
    let Some(preset) = video::Preset::new(quality, fps) else {
        return;
    };
    if let Some(app) = INSTANCE.lock().unwrap().as_ref() {
        let mut prefs = app.preferences.lock().unwrap();
        if !app.nodes.lock().unwrap().switching() {
            prefs.route = route as usize;
        }
        prefs.preset = preset;
    }
}

#[no_mangle]
pub extern "C" fn mesh_view_screen(index: i32) -> i32 {
    let Ok(index) = u8::try_from(index) else {
        return 0;
    };
    let current = INSTANCE.lock().unwrap();
    let Some(app) = current.as_ref() else {
        return 0;
    };
    let layout = app.remote_layout.lock().unwrap();
    if layout.is_empty() || usize::from(index) > layout.lines().count() {
        return 0;
    }
    app.preferences.lock().unwrap().screen = index;
    1
}

#[no_mangle]
unsafe extern "C" fn mesh_displays(output: *mut u8, cap: usize) -> usize {
    let layout = gdi::layout(&gdi::monitors());
    if layout.len() > cap {
        return 0;
    }
    std::ptr::copy_nonoverlapping(layout.as_ptr(), output, layout.len());
    layout.len()
}

#[no_mangle]
unsafe extern "C" fn mesh_select_display(layout: *const c_char, handle: usize) -> i32 {
    let screens = gdi::monitors();
    if CStr::from_ptr(layout).to_bytes() != gdi::layout(&screens).as_bytes() {
        return 0;
    }
    let Some(source) = gdi::Selection::new(screens, handle) else {
        return 0;
    };
    let current = INSTANCE.lock().unwrap();
    let Some(app) = current.as_ref() else {
        return 0;
    };
    *app.display.lock().unwrap() = Some(Arc::new(source));
    1
}

#[no_mangle]
pub extern "C" fn mesh_pause() {
    if let Some(app) = INSTANCE.lock().unwrap().as_ref() {
        app.display.lock().unwrap().take();
    }
}

#[no_mangle]
pub extern "C" fn mesh_decide(value: i32) {
    if let Some(app) = INSTANCE.lock().unwrap().as_ref() {
        if let Some(tx) = app.decision.lock().unwrap().take() {
            let _ = tx.send(value == 1);
        }
    }
}

#[no_mangle]
unsafe extern "C" fn mesh_start(host: *const c_char, key: *const c_char, id: *const c_char) {
    mesh_stop();
    let [host, key, id] = [host, key, id].map(|p| CStr::from_ptr(p).to_string_lossy().into_owned());
    let app = Arc::new(App::default());
    app.show("connecting");
    *INSTANCE.lock().unwrap() = Some(app.clone());
    std::thread::spawn(move || {
        let run = || -> Result<()> {
            sodiumoxide::init().map_err(|_| anyhow::anyhow!("初始化加密模块失败"))?;
            tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
                let mut check=tokio::time::interval(std::time::Duration::from_millis(300));
                let action=session::run(&app,&host,&key,&id);
                tokio::pin!(action);
                loop {tokio::select!{biased;
                    _=app.stop.notified()=>return Ok(()),
                    _=check.tick()=>anyhow::ensure!(gdi::interactive(),"桌面已锁定，连接已结束"),
                    done=&mut action=>return done,
                }}
            })
        };
        let result = std::panic::catch_unwind(run);
        app.frame.lock().unwrap().take();
        match result {
            Ok(Ok(())) => app.show("ended"),
            Ok(Err(e)) => app.show(&format!("error {e}")),
            Err(_) => app.show("error 会话异常终止"),
        }
    });
}

#[no_mangle]
unsafe extern "C" fn mesh_poll(output: *mut u8, cap: usize, video: i32) -> usize {
    let current = INSTANCE.lock().unwrap();
    let Some(app) = current.as_ref() else {
        return 0;
    };
    let copy = |data: &[u8]| {
        if data.len() > cap {
            return 0;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), output, data.len());
        data.len()
    };
    if video == 4 {
        copy(app.remote_layout.lock().unwrap().as_bytes())
    } else if video == 3 {
        copy(app.nodes.lock().unwrap().status().as_bytes())
    } else if video == 2 {
        copy(app.stats.lock().unwrap().as_bytes())
    } else if video == 1 {
        app.frame
            .lock()
            .unwrap()
            .take()
            .map_or(0, |data| copy(&data))
    } else {
        copy(app.status.lock().unwrap().as_bytes())
    }
}
