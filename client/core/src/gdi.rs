use anyhow::{ensure, Result};
const DI_NORMAL: u32 = 3;
const DI_DEFAULTSIZE: u32 = 8;
use std::{
    mem::{size_of, zeroed},
    ptr::null_mut,
    sync::Arc,
};
use winapi::{
    shared::windef::{HBITMAP, HCURSOR, HDC, HMONITOR, LPRECT},
    um::{wingdi::*, winuser::*},
};

pub fn interactive() -> bool {
    unsafe {
        let desk = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desk.is_null() {
            return false;
        }
        let mut name = [0u16; 64];
        let mut bytes = 0;
        let ok = GetUserObjectInformationW(
            desk as _,
            UOI_NAME as i32,
            name.as_mut_ptr() as _,
            128,
            &mut bytes,
        );
        CloseDesktop(desk);
        ok != 0
            && String::from_utf16_lossy(&name)
                .trim_end_matches('\0')
                .eq_ignore_ascii_case("Default")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Bounds {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
impl Bounds {
    fn width(self) -> i32 {
        self.right - self.left
    }
    fn height(self) -> i32 {
        self.bottom - self.top
    }
    fn map(self, x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
        (
            (x - self.left) * w / self.width(),
            (y - self.top) * h / self.height(),
        )
    }
    fn contains(self, x: i32, y: i32) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Monitor {
    handle: usize,
    device: [u16; 32],
    primary: bool,
    bounds: Bounds,
}

fn monitor(handle: usize) -> Option<Monitor> {
    unsafe {
        let mut info: MONITORINFOEXW = zeroed();
        info.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(
            handle as HMONITOR,
            (&mut info as *mut MONITORINFOEXW).cast(),
        ) == 0
        {
            return None;
        }
        let r = info.rcMonitor;
        (r.right > r.left && r.bottom > r.top).then_some(Monitor {
            handle,
            device: info.szDevice,
            primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
            bounds: Bounds {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            },
        })
    }
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn collect(handle: HMONITOR, _: HDC, _: LPRECT, data: isize) -> i32 {
        let Some(screen) = monitor(handle as usize) else {
            return 0;
        };
        (*(data as *mut Vec<Monitor>)).push(screen);
        1
    }
    let mut screens: Vec<Monitor> = Vec::new();
    unsafe {
        if EnumDisplayMonitors(
            null_mut(),
            std::ptr::null(),
            Some(collect),
            &mut screens as *mut _ as isize,
        ) == 0
        {
            return vec![];
        }
    }
    screens.sort_by_key(|s| (!s.primary, s.device));
    screens
}

pub fn layout(screens: &[Monitor]) -> String {
    use std::fmt::Write;
    let mut text = String::new();
    for s in screens {
        let device = String::from_utf16_lossy(&s.device);
        let b = s.bounds;
        writeln!(
            text,
            "{} {} {} {} {} {} {}",
            s.handle,
            b.left,
            b.top,
            b.width(),
            b.height(),
            u8::from(s.primary),
            device.trim_end_matches('\0')
        )
        .unwrap();
    }
    text
}

pub struct Selection {
    screens: Vec<Monitor>,
    bounds: Bounds,
}
impl Selection {
    pub fn new(mut screens: Vec<Monitor>, handle: usize) -> Option<Self> {
        if handle != 0 {
            screens.retain(|s| s.handle == handle);
        } else if screens.len() < 2 {
            return None;
        }
        let mut bounds = screens.first()?.bounds;
        for s in &screens[1..] {
            bounds.left = bounds.left.min(s.bounds.left);
            bounds.top = bounds.top.min(s.bounds.top);
            bounds.right = bounds.right.max(s.bounds.right);
            bounds.bottom = bounds.bottom.max(s.bounds.bottom);
        }
        Some(Self { screens, bounds })
    }
    pub fn viewer_layout(&self) -> String {
        if self.screens.len() < 2 {
            return String::new();
        }
        let mut screens = self.screens.clone();
        for (position, screen) in screens.iter_mut().enumerate() {
            screen.handle = position + 1;
        }
        layout(&screens)
    }

    pub fn focus(self: &Arc<Self>, index: u8) -> Result<Arc<Self>> {
        if index == 0 || self.screens.len() == 1 {
            return Ok(self.clone());
        }
        let screen = self
            .screens
            .get(usize::from(index) - 1)
            .ok_or_else(|| anyhow::anyhow!("所选屏幕超出分享范围"))?;
        Ok(Arc::new(Self {
            screens: vec![screen.clone()],
            bounds: screen.bounds,
        }))
    }

    pub(crate) fn valid(&self) -> bool {
        self.screens
            .iter()
            .all(|s| monitor(s.handle).as_ref() == Some(s))
    }
}

#[cfg(test)]
pub fn primary() -> Arc<Selection> {
    let screens = monitors();
    let id = screens.iter().find(|s| s.primary).unwrap().handle;
    Arc::new(Selection::new(screens, id).unwrap())
}

use std::ffi::c_void;
extern "C" {
    fn desktop_open(target: HMONITOR, sw: u32, sh: u32, w: u32, h: u32) -> *mut c_void;
    fn desktop_read(desktop: *mut c_void, dest: *mut u8, stamp: *mut u64) -> bool;
    fn desktop_buffered(desktop: *mut c_void);
    fn desktop_updated(desktop: *mut c_void) -> bool;
    fn desktop_close(desktop: *mut c_void);
    fn nvenc_open(
        desktop: *mut c_void,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
        game: bool,
        direct: *mut bool,
    ) -> *mut c_void;
    fn nvenc_mode(encoder: *mut c_void) -> i32;
    fn nvenc_submit(
        encoder: *mut c_void,
        desktop: *mut c_void,
        pixels: *const u8,
        cursor: HCURSOR,
        x: i32,
        y: i32,
        key: bool,
    ) -> i32;
    fn nvenc_receive(
        encoder: *mut c_void,
        wait: u32,
        data: *mut *const u8,
        size: *mut u32,
        stages: *mut f32,
    ) -> i32;
    #[cfg(test)]
    fn nvenc_frame(
        encoder: *mut c_void,
        desktop: *mut c_void,
        pixels: *const u8,
        cursor: HCURSOR,
        x: i32,
        y: i32,
        key: bool,
        data: *mut *const u8,
        size: *mut u32,
    ) -> bool;
    fn nvenc_unlock(encoder: *mut c_void) -> bool;
    fn nvenc_close(encoder: *mut c_void);
}

pub struct NvEncoder {
    handle: *mut c_void,
    direct: bool,
}

impl Drop for NvEncoder {
    fn drop(&mut self) {
        unsafe { nvenc_close(self.handle) };
    }
}

impl NvEncoder {
    pub fn new(screen: &Capturer, fps: u32, bitrate: u32, game: bool) -> Option<Self> {
        if std::env::var_os("MESH_DISABLE_NVENC").is_some_and(|v| v == "1") {
            return None;
        }
        let mut direct = false;
        let (w, h) = screen.size;
        let handle = unsafe {
            nvenc_open(
                screen.desktop,
                w as u32,
                h as u32,
                fps,
                bitrate,
                game,
                &mut direct,
            )
        };
        if handle.is_null() {
            None
        } else {
            Some(Self { handle, direct })
        }
    }

    pub fn name(&self) -> &'static str {
        if !self.direct {
            return "nvenc";
        }
        match unsafe { nvenc_mode(self.handle) } {
            2 => "nv12",
            1 => "async",
            _ => "gpu",
        }
    }

    pub fn submit(&mut self, screen: &mut Capturer, key: bool, stamp: &mut u64) -> Result<i32> {
        let (pixels, cursor, x, y) = if self.direct {
            ensure!(interactive(), "桌面已锁定，共享已停止");
            let (cursor, x, y) = screen.cursor();
            (std::ptr::null(), cursor, x, y)
        } else {
            (screen.frame(stamp)?.as_ptr(), null_mut(), 0, 0)
        };
        Ok(unsafe { nvenc_submit(self.handle, screen.desktop, pixels, cursor, x, y, key) })
    }

    pub fn receive(
        &mut self,
        screen: &Capturer,
        wait: u32,
        out: &mut Vec<u8>,
        stages: &mut [f32; 3],
    ) -> Result<i32> {
        let mut bytes = std::ptr::null();
        let mut size = 0;
        unsafe {
            let state = nvenc_receive(
                self.handle,
                wait,
                &mut bytes,
                &mut size,
                stages.as_mut_ptr(),
            );
            if state != 1 {
                return Ok(state);
            }
            let valid = !bytes.is_null() && (5..16 * 1024 * 1024 - 32).contains(&size);
            if valid {
                out.reserve(size as usize + 8);
                out.extend_from_slice(std::slice::from_raw_parts(bytes, size as usize));
            }
            if !nvenc_unlock(self.handle) || !valid {
                return Ok(-1);
            }
        }
        ensure!(
            screen.source.valid() && interactive(),
            "桌面已锁定或屏幕布局已变化，共享已停止"
        );
        Ok(1)
    }
}

pub struct Capturer {
    screen: HDC,
    dc: HDC,
    bitmap: HBITMAP,
    desktop: *mut c_void,
    pub source: Arc<Selection>,
    pub size: (usize, usize),
    pixels: *mut u8,
    last_media: Option<(std::time::Instant, (HCURSOR, i32, i32))>,
}

impl Capturer {
    pub fn new(max_height: usize, source: Arc<Selection>) -> Result<Self> {
        unsafe {
            ensure!(source.valid(), "屏幕布局已变化，请重新选择分享屏幕");
            let sw = source.bounds.width() as usize;
            let sh = source.bounds.height() as usize;
            let scale = 1f64
                .min((max_height * 16 / 9) as f64 / sw as f64)
                .min(max_height as f64 / sh as f64);
            let width = (sw as f64 * scale) as usize & !1;
            let height = (sh as f64 * scale) as usize & !1;
            ensure!(width >= 16 && height >= 16, "屏幕比例超限，请选择单个屏幕");
            let mut c = Self {
                screen: GetDC(null_mut()),
                dc: null_mut(),
                bitmap: null_mut(),
                desktop: null_mut(),
                source,
                size: (width, height),
                pixels: null_mut(),
                last_media: None,
            };
            ensure!(!c.screen.is_null(), "无法读取所选屏幕");
            c.dc = CreateCompatibleDC(c.screen);
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
            bmi.bmiHeader.biWidth = width as i32;
            bmi.bmiHeader.biHeight = -(height as i32);
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut ptr = null_mut();
            c.bitmap = CreateDIBSection(c.screen, &bmi, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
            ensure!(
                !c.dc.is_null() && !c.bitmap.is_null() && !ptr.is_null(),
                "创建画面缓冲区失败"
            );
            c.pixels = ptr.cast();
            let previous = SelectObject(c.dc, c.bitmap as _);
            ensure!(!previous.is_null() && previous != HGDI_ERROR);
            if let [screen] = c.source.screens.as_slice() {
                c.desktop = desktop_open(
                    screen.handle as HMONITOR,
                    sw as _,
                    sh as _,
                    width as _,
                    height as _,
                );
            }
            SetStretchBltMode(c.dc, COLORONCOLOR);
            Ok(c)
        }
    }

    fn cursor(&self) -> (HCURSOR, i32, i32) {
        unsafe {
            let mut info: CURSORINFO = zeroed();
            info.cbSize = size_of::<CURSORINFO>() as _;
            if GetCursorInfo(&mut info) != 0 && info.flags == CURSOR_SHOWING {
                let p = info.ptScreenPos;
                if self
                    .source
                    .screens
                    .iter()
                    .any(|s| s.bounds.contains(p.x, p.y))
                {
                    let (x, y) =
                        self.source
                            .bounds
                            .map(p.x, p.y, self.size.0 as i32, self.size.1 as i32);
                    return (info.hCursor, x, y);
                }
            }
        }
        (null_mut(), 0, 0)
    }

    pub fn buffer_readback(&mut self) {
        if !self.desktop.is_null() {
            unsafe { desktop_buffered(self.desktop) };
        }
    }

    pub fn frame(&mut self, stamp: &mut u64) -> Result<&[u8]> {
        self.media_frame(true, stamp)?
            .ok_or_else(|| anyhow::anyhow!("屏幕采集失败"))
    }

    pub fn media_frame(&mut self, key: bool, stamp: &mut u64) -> Result<Option<&[u8]>> {
        unsafe {
            let (w, h) = (self.size.0 as i32, self.size.1 as i32);
            let area = self.source.bounds;
            ensure!(interactive(), "桌面已锁定，共享已停止");
            if !self.desktop.is_null() && !desktop_read(self.desktop, self.pixels, stamp) {
                desktop_close(self.desktop);
                self.desktop = null_mut();
            }
            if self.desktop.is_null() {
                if self.source.screens.len() > 1 {
                    ensure!(PatBlt(self.dc, 0, 0, w, h, BLACKNESS) != 0, "清空画面失败");
                }
                for screen in &self.source.screens {
                    let b = screen.bounds;
                    let (x, y) = area.map(b.left, b.top, w, h);
                    let (right, bottom) = area.map(b.right, b.bottom, w, h);
                    ensure!(
                        StretchBlt(
                            self.dc,
                            x,
                            y,
                            right - x,
                            bottom - y,
                            self.screen,
                            b.left,
                            b.top,
                            b.width(),
                            b.height(),
                            SRCCOPY | CAPTUREBLT
                        ) != 0,
                        "屏幕采集失败"
                    );
                }
            }
            let (cursor, x, y) = self.cursor();
            if !key
                && !self.desktop.is_null()
                && !desktop_updated(self.desktop)
                && self
                    .last_media
                    .is_some_and(|(t, pos)| t.elapsed().as_millis() < 500 && pos == (cursor, x, y))
            {
                ensure!(self.source.valid(), "屏幕布局已变化，分享已停止");
                return Ok(None);
            }
            self.last_media = Some((std::time::Instant::now(), (cursor, x, y)));
            if !cursor.is_null() {
                DrawIconEx(
                    self.dc,
                    x,
                    y,
                    cursor,
                    0,
                    0,
                    0,
                    null_mut(),
                    DI_NORMAL | DI_DEFAULTSIZE,
                );
            }
            ensure!(GdiFlush() != 0, "屏幕采集失败");
            ensure!(
                self.source.valid(),
                "屏幕布局已变化，分享已停止，请重新选择屏幕"
            );
            Ok(Some(std::slice::from_raw_parts(
                self.pixels,
                self.size.0 * self.size.1 * 4,
            )))
        }
    }
}

impl Drop for Capturer {
    fn drop(&mut self) {
        unsafe {
            desktop_close(self.desktop);
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap as _);
            }
            if !self.screen.is_null() {
                ReleaseDC(null_mut(), self.screen);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires NVIDIA NVENC"]
    fn nvenc_4k_high_refresh_decodes_in_openh264() {
        use openh264::{decoder::Decoder, formats::YUVSource};
        let mut pixels = vec![64u8; 3840 * 2160 * 4];
        let mut failures = Vec::new();
        for fps in [60, 90, 120, 144] {
            let mut direct = false;
            let handle =
                unsafe { nvenc_open(null_mut(), 3840, 2160, fps, 32_000_000, false, &mut direct) };
            assert!(!handle.is_null() && !direct);
            let enc = NvEncoder { handle, direct };
            let mut decoder = Decoder::new().unwrap();
            for n in 0..6 {
                pixels[..3840 * 64].fill(n * 35);
                let mut data = std::ptr::null();
                let mut len = 0;
                let bytes = unsafe {
                    assert!(nvenc_frame(
                        enc.handle,
                        null_mut(),
                        pixels.as_ptr(),
                        null_mut(),
                        0,
                        0,
                        n == 3,
                        &mut data,
                        &mut len
                    ));
                    let bytes = std::slice::from_raw_parts(data, len as usize).to_vec();
                    assert!(nvenc_unlock(enc.handle));
                    bytes
                };
                if n == 0 || n == 3 {
                    assert_eq!(&bytes[..5], &[0, 0, 0, 1, 0x67]);
                    assert!(bytes[7] <= 52, "{fps} FPS signaled level {}", bytes[7]);
                }
                if n == 3 {
                    decoder = Decoder::new().unwrap();
                }
                match decoder.decode(&bytes) {
                    Ok(Some(image)) => assert_eq!(image.dimensions(), (3840, 2160)),
                    Ok(None) => panic!("no decoded image at {fps} fps"),
                    Err(e) => {
                        failures.push((fps, n, e.to_string()));
                        break;
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    }

    fn layout_pair() -> Vec<Monitor> {
        vec![
            Monitor {
                handle: 1,
                device: [0; 32],
                primary: true,
                bounds: Bounds {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                },
            },
            Monitor {
                handle: 2,
                device: [0; 32],
                primary: false,
                bounds: Bounds {
                    left: -1080,
                    top: -420,
                    right: 0,
                    bottom: 1500,
                },
            },
        ]
    }
    #[test]
    fn viewer_can_only_focus_authorized_screens() {
        let mut pair = layout_pair();
        pair[0].handle = 527;
        pair[1].handle = 638;
        let all = Arc::new(Selection::new(pair, 0).unwrap());
        let layout = all.viewer_layout();
        assert!(layout.starts_with("1 0 0 ") && layout.contains("\n2 -1080 -420 "));
        assert!(Arc::ptr_eq(&all, &all.focus(0).unwrap()));
        assert!(all.focus(3).is_err());
        let single = all.focus(2).unwrap();
        assert!(single.viewer_layout().is_empty());
        for index in [0, 1, 2, 255] {
            let view = single.focus(index).unwrap();
            assert_eq!(view.screens.len(), 1);
            assert_eq!(view.screens[0].handle, 638);
        }
    }

    #[test]
    fn select_portrait_or_combine_without_implicit_fallback() {
        assert!(Selection::new(layout_pair(), 3).is_none());
        let single = Selection::new(layout_pair(), 2).unwrap();
        let b = single.bounds;
        assert_eq!((b.width(), b.height()), (1080, 1920));
        assert_eq!(b.map(-540, 540, 540, 960), (270, 480));
        assert!(!b.contains(0, 0));
        assert!(b.contains(-1, 1499));
        let all = Selection::new(layout_pair(), 0).unwrap();
        assert_eq!((all.bounds.width(), all.bounds.height()), (3000, 1920));
        assert_eq!(all.bounds.map(0, 0, 1500, 960), (540, 210));
        assert!(all.screens.iter().all(|s| !s.bounds.contains(100, -300)));
    }
}
