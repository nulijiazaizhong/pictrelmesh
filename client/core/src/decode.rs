use std::ffi::c_void;

extern "C" {
    fn dxva_open(preference: i32, actual: *mut i32) -> *mut c_void;
    fn dxva_close(handle: *mut c_void);
    fn dxva_decode(
        handle: *mut c_void,
        data: *const u8,
        len: u32,
        width: *mut u32,
        height: *mut u32,
    ) -> bool;
    fn dxva_copy(handle: *mut c_void, rgba: *mut u8, len: usize) -> bool;
}

pub struct Hardware(*mut c_void, i32);

impl Hardware {
    pub fn name(&self) -> &'static str {
        if self.1 == 1 {
            "igpu"
        } else {
            "dgpu"
        }
    }

    pub fn open(preference: i32) -> Option<Self> {
        if std::env::var_os("MESH_DISABLE_DXVA").is_some_and(|v| v == "1") {
            return None;
        }
        let mut actual = 0;
        let handle = unsafe { dxva_open(preference, &mut actual) };
        if handle.is_null() {
            None
        } else {
            Some(Self(handle, actual))
        }
    }

    pub fn decode(&mut self, data: &[u8], frame: &mut Vec<u8>) -> Option<(usize, usize)> {
        let (mut w, mut h) = (0, 0);
        if !unsafe { dxva_decode(self.0, data.as_ptr(), data.len() as u32, &mut w, &mut h) }
            || !(16..=3840).contains(&w)
            || !(16..=2160).contains(&h)
        {
            return None;
        }
        frame.resize(8 + (w * h * 4) as usize, 0);
        frame[..4].copy_from_slice(&w.to_le_bytes());
        frame[4..8].copy_from_slice(&h.to_le_bytes());
        unsafe { dxva_copy(self.0, frame[8..].as_mut_ptr(), frame.len() - 8) }
            .then_some((w as usize, h as usize))
    }
}

impl Drop for Hardware {
    fn drop(&mut self) {
        unsafe { dxva_close(self.0) };
    }
}
