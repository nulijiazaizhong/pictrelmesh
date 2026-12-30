use std::ffi::c_void;

extern "C" {
    fn mft_open(kind: i32, width: u32, height: u32, fps: u32, bitrate: u32) -> *mut c_void;
    fn mft_frame(
        encoder: *mut c_void,
        pixels: *const u8,
        key: bool,
        out: *mut u8,
        capacity: u32,
    ) -> u32;
    fn mft_close(encoder: *mut c_void);
}

pub struct Hardware {
    handle: *mut c_void,
    size: (usize, usize),
    pub kind: i32,
    bytes: Vec<u8>,
}

impl Hardware {
    pub fn open(kind: i32, size: (usize, usize), fps: u32, bitrate: u32) -> Option<Self> {
        let handle = unsafe { mft_open(kind, size.0 as u32, size.1 as u32, fps, bitrate) };
        if handle.is_null() {
            return None;
        }
        Some(Self {
            handle,
            size,
            kind,
            bytes: vec![0; 4 * 1024 * 1024],
        })
    }

    pub fn encode(&mut self, pixels: &[u8], key: bool, data: &mut Vec<u8>) -> bool {
        if pixels.len() != self.size.0 * self.size.1 * 4 {
            return false;
        }
        let len = unsafe {
            mft_frame(
                self.handle,
                pixels.as_ptr(),
                key,
                self.bytes.as_mut_ptr(),
                self.bytes.len() as u32,
            )
        } as usize;
        if len == 0 || len > self.bytes.len() {
            return false;
        }
        data.reserve(len + 8);
        data.extend_from_slice(&self.bytes[..len]);
        true
    }
}
#[test]
#[ignore = "requires a Windows integrated H.264 encoder and decoder"]
fn integrated_round_trip() {
    use openh264::{decoder::Decoder, formats::YUVSource};
    let mut enc = Hardware::open(1, (1920, 1080), 90, 8_000_000).expect("open integrated encoder");
    let mut hw = crate::decode::Hardware::open(1).expect("open integrated decoder");
    assert_eq!(hw.name(), "igpu");
    let mut sw = Decoder::new().unwrap();
    let mut rgba = Vec::new();
    for n in 0..10 {
        let mut data = Vec::new();
        let value = 40 + n * 14;
        assert!(
            enc.encode(&vec![value; 1920 * 1080 * 4], n == 5, &mut data),
            "encode frame {n}"
        );
        if n == 5 {
            sw = Decoder::new().unwrap();
        }
        assert_eq!(
            sw.decode(&data).unwrap().unwrap().dimensions(),
            (1920, 1080)
        );
        assert_eq!(hw.decode(&data, &mut rgba), Some((1920, 1080)));
        assert!(rgba[8].abs_diff(value) < 28);
    }
}

impl Drop for Hardware {
    fn drop(&mut self) {
        unsafe { mft_close(self.handle) };
    }
}
