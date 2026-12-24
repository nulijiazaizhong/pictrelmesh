use anyhow::{ensure, Result};
const DI_NORMAL: u32 = 3;
const DI_DEFAULTSIZE: u32 = 8;
use std::{
    mem::{size_of, zeroed},
    ptr::null_mut,
};
use winapi::{
    shared::windef::{HBITMAP, HDC, HGDIOBJ},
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

pub struct CapturerGDI {
    screen: HDC,
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    source: (i32, i32),
    pub size: (usize, usize),
    pixels: Vec<u8>,
}

impl CapturerGDI {
    pub fn new() -> Result<Self> {
        unsafe {
            let source = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let scale = 1f64
                .min(1920.0 / source.0 as f64)
                .min(1080.0 / source.1 as f64);
            let width = (source.0 as f64 * scale) as usize & !1;
            let height = (source.1 as f64 * scale) as usize & !1;
            ensure!(width >= 16 && height >= 16, "无法识别主屏幕");
            let mut c = Self {
                screen: GetDC(null_mut()),
                dc: null_mut(),
                bitmap: null_mut(),
                previous: null_mut(),
                source,
                size: (width, height),
                pixels: vec![0; width * height * 4],
            };
            ensure!(!c.screen.is_null(), "无法读取主屏幕");
            c.dc = CreateCompatibleDC(c.screen);
            c.bitmap = CreateCompatibleBitmap(c.screen, width as _, height as _);
            ensure!(!c.dc.is_null() && !c.bitmap.is_null(), "创建画面缓冲区失败");
            c.previous = SelectObject(c.dc, c.bitmap as _);
            ensure!(!c.previous.is_null() && c.previous != HGDI_ERROR);
            SetStretchBltMode(c.dc, COLORONCOLOR);
            Ok(c)
        }
    }

    pub fn frame(&mut self) -> Result<&mut [u8]> {
        unsafe {
            let (w, h) = (self.size.0 as i32, self.size.1 as i32);
            let (sw, sh) = self.source;
            ensure!(
                interactive()
                    && sw == GetSystemMetrics(SM_CXSCREEN)
                    && sh == GetSystemMetrics(SM_CYSCREEN),
                "桌面已锁定或显示器有变化，共享已停止"
            );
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
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            SelectObject(self.dc, self.previous);
            let lines = GetDIBits(
                self.dc,
                self.bitmap,
                0,
                h as _,
                self.pixels.as_mut_ptr() as _,
                &mut bmi,
                DIB_RGB_COLORS,
            );
            SelectObject(self.dc, self.bitmap as _);
            ensure!(lines == h, "屏幕读取失败");
            for pixel in self.pixels.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
            Ok(&mut self.pixels)
        }
    }
}

impl Drop for CapturerGDI {
    fn drop(&mut self) {
        unsafe {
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
