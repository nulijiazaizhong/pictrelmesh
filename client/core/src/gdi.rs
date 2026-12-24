use anyhow::{ensure, Result};
const DI_NORMAL: u32 = 3;
const DI_DEFAULTSIZE: u32 = 8;
use std::{
    mem::{size_of, zeroed},
    ptr::null_mut,
};
use winapi::{
    shared::windef::{HBITMAP, HDC},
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

use std::ffi::c_void;
extern "C" {
    fn desktop_open(sw: u32, sh: u32, w: u32, h: u32) -> *mut c_void;
    fn desktop_read(desktop: *mut c_void, dest: *mut u8) -> bool;
    fn desktop_close(desktop: *mut c_void);
}

pub struct Capturer {
    screen: HDC,
    dc: HDC,
    bitmap: HBITMAP,
    desktop: *mut c_void,
    source: (i32, i32),
    pub size: (usize, usize),
    pixels: *mut u8,
}

impl Capturer {
    pub fn new(max_height: usize) -> Result<Self> {
        unsafe {
            let source = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let scale = 1f64
                .min((max_height * 16 / 9) as f64 / source.0 as f64)
                .min(max_height as f64 / source.1 as f64);
            let width = (source.0 as f64 * scale) as usize & !1;
            let height = (source.1 as f64 * scale) as usize & !1;
            ensure!(width >= 16 && height >= 16, "无法识别主屏幕");
            let mut c = Self {
                screen: GetDC(null_mut()),
                dc: null_mut(),
                bitmap: null_mut(),
                desktop: null_mut(),
                source,
                size: (width, height),
                pixels: null_mut(),
            };
            ensure!(!c.screen.is_null(), "无法读取主屏幕");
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
            c.desktop = desktop_open(source.0 as _, source.1 as _, width as _, height as _);
            SetStretchBltMode(c.dc, COLORONCOLOR);
            Ok(c)
        }
    }

    pub fn frame(&mut self) -> Result<&[u8]> {
        unsafe {
            let (w, h) = (self.size.0 as i32, self.size.1 as i32);
            let (sw, sh) = self.source;
            ensure!(
                interactive()
                    && sw == GetSystemMetrics(SM_CXSCREEN)
                    && sh == GetSystemMetrics(SM_CYSCREEN),
                "桌面已锁定或显示器有变化，共享已停止"
            );
            if !self.desktop.is_null() && !desktop_read(self.desktop, self.pixels) {
                desktop_close(self.desktop);
                self.desktop = null_mut();
            }
            if self.desktop.is_null() {
                ensure!(
                    StretchBlt(
                        self.dc,
                        0,
                        0,
                        w,
                        h,
                        self.screen,
                        0,
                        0,
                        sw,
                        sh,
                        SRCCOPY | CAPTUREBLT
                    ) != 0,
                    "屏幕采集失败"
                );
            }
            let mut cursor: CURSORINFO = zeroed();
            cursor.cbSize = size_of::<CURSORINFO>() as _;
            if GetCursorInfo(&mut cursor) != 0 && cursor.flags == CURSOR_SHOWING {
                let p = cursor.ptScreenPos;
                if (0..sw).contains(&p.x) && (0..sh).contains(&p.y) {
                    DrawIconEx(
                        self.dc,
                        p.x * w / sw,
                        p.y * h / sh,
                        cursor.hCursor,
                        0,
                        0,
                        0,
                        null_mut(),
                        DI_NORMAL | DI_DEFAULTSIZE,
                    );
                }
            }
            GdiFlush();
            Ok(std::slice::from_raw_parts(
                self.pixels,
                self.size.0 * self.size.1 * 4,
            ))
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
