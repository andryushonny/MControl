//! MindVision camera SDK (MVCAMSDK_X64.dll), loaded at run time. Only what MControl needs:
//! raw frames straight from the sensor (no ISP on the weak PC), exposure, gain, white balance, trigger.

use libloading::{Library, Symbol};
use mc_proto::errors::{McError, McResult};
use std::ffi::c_void;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DevInfo {
    pub product_series: [u8; 32],
    pub product_name: [u8; 32],
    pub friendly_name: [u8; 32],
    pub link_name: [u8; 32],
    pub driver_version: [u8; 32],
    pub sensor_type: [u8; 32],
    pub port_type: [u8; 32],
    pub sn: [u8; 32],
    pub instance: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct FrameHead {
    pub media_type: u32,
    pub bytes: u32,
    pub width: i32,
    pub height: i32,
    pub width_zoom_sw: i32,
    pub height_zoom_sw: i32,
    pub is_trigger: i32,
    pub timestamp: u32, // 0.1 ms units, camera clock
    pub exp_time_us: u32,
    pub analog_gain: f32,
    pub gamma: i32,
    pub contrast: i32,
    pub saturation: i32,
    pub r_gain: f32,
    pub g_gain: f32,
    pub b_gain: f32,
}

#[cfg(windows)]
macro_rules! cfn { ($($t:ty),*) => { unsafe extern "system" fn($($t),*) -> i32 } }
#[cfg(not(windows))]
macro_rules! cfn { ($($t:ty),*) => { unsafe extern "C" fn($($t),*) -> i32 } }

pub struct Sdk {
    lib: Library,
}

pub struct Cam {
    sdk: Sdk,
    h: i32,
    pub name: String,
    pub sn: String,
}

fn cstr(b: &[u8]) -> String {
    let n = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..n]).trim().to_string()
}

pub fn sdk_error(code: i32, what: &str) -> McError {
    match code {
        -45 | -18 => McError::new("E504", format!("{what}: SDK code {code}")),
        _ => McError::new("E503", format!("{what}: SDK code {code}")),
    }
}

impl Sdk {
    /// Load the DLL from `dir` or the usual install folders.
    pub fn load(dir: Option<&str>) -> McResult<Sdk> {
        #[cfg(windows)]
        let (name, dirs) = ("MVCAMSDK_X64.dll", vec![r"C:\Program Files\MindVision\SDK\X64", r"C:\Program Files (x86)\MindVision\SDK\X64"]);
        #[cfg(not(windows))]
        let (name, dirs) = ("libMVSDK.so", vec!["/lib", "/usr/lib"]);
        let mut tried = Vec::new();
        let mut cands: Vec<std::path::PathBuf> = Vec::new();
        if let Some(d) = dir {
            cands.push(std::path::Path::new(d).join(name));
        }
        cands.push(name.into());
        for d in dirs {
            cands.push(std::path::Path::new(d).join(name));
        }
        for c in cands {
            match unsafe { Library::new(&c) } {
                Ok(lib) => {
                    let s = Sdk { lib };
                    unsafe {
                        if let Ok(f) = s.lib.get::<cfn!(i32)>(b"CameraSdkInit") {
                            f(1);
                        }
                    }
                    return Ok(s);
                }
                Err(e) => tried.push(format!("{}: {e}", c.display())),
            }
        }
        Err(McError::new("E502", format!("{name} not loaded ({})", tried.join("; "))))
    }

    unsafe fn f<T>(&self, n: &[u8]) -> McResult<Symbol<'_, T>> {
        self.lib.get::<T>(n).map_err(|_| McError::new("E503", format!("no {} in the SDK", String::from_utf8_lossy(&n[..n.len() - 1]))))
    }

    pub fn open_first(self) -> McResult<Cam> {
        unsafe {
            let mut list = [std::mem::zeroed::<DevInfo>(); 8];
            let mut n: i32 = 8;
            let r = self.f::<cfn!(*mut DevInfo, *mut i32)>(b"CameraEnumerateDevice\0")?(list.as_mut_ptr(), &mut n);
            if r != 0 || n <= 0 {
                return Err(McError::new("E501", format!("plug in the camera USB (SDK code {r})")));
            }
            let mut h: i32 = 0;
            let r = self.f::<cfn!(*const DevInfo, i32, i32, *mut i32)>(b"CameraInit\0")?(&list[0], -1, -1, &mut h);
            if r != 0 {
                return Err(sdk_error(r, "CameraInit"));
            }
            let name = cstr(&list[0].friendly_name);
            let sn = cstr(&list[0].sn);
            let cam = Cam { sdk: self, h, name: if name.is_empty() { cstr(&list[0].product_name) } else { name }, sn };
            cam.call1(b"CameraSetTriggerMode\0", 0)?; // continuous
            cam.call1(b"CameraSetAeState\0", 0)?; // manual exposure
            let _ = cam.call1(b"CameraSetWbMode\0", 0); // manual white balance (raw anyway)
            let _ = cam.call1(b"CameraSetFrameSpeed\0", 2); // high frame speed
            cam.set_exposure_us(20_000.0)?; // 20 ms, as the Optosky software
            cam.call0(b"CameraPlay\0")?;
            cam.pick_bayer12();
            Ok(cam)
        }
    }
}

impl Cam {
    fn call0(&self, n: &[u8]) -> McResult<()> {
        unsafe {
            let r = self.sdk.f::<cfn!(i32)>(n)?(self.h);
            if r != 0 {
                return Err(sdk_error(r, &String::from_utf8_lossy(&n[..n.len() - 1])));
            }
        }
        Ok(())
    }

    fn call1(&self, n: &[u8], v: i32) -> McResult<()> {
        unsafe {
            let r = self.sdk.f::<cfn!(i32, i32)>(n)?(self.h, v);
            if r != 0 {
                return Err(sdk_error(r, &String::from_utf8_lossy(&n[..n.len() - 1])));
            }
        }
        Ok(())
    }

    pub fn set_exposure_us(&self, us: f64) -> McResult<()> {
        unsafe {
            let r = self.sdk.f::<cfn!(i32, f64)>(b"CameraSetExposureTime\0")?(self.h, us);
            if r != 0 {
                return Err(sdk_error(r, "CameraSetExposureTime"));
            }
        }
        Ok(())
    }

    pub fn exposure_us(&self) -> f64 {
        let mut v = 0f64;
        unsafe {
            if let Ok(f) = self.sdk.f::<cfn!(i32, *mut f64)>(b"CameraGetExposureTime\0") {
                f(self.h, &mut v);
            }
        }
        v
    }

    pub fn set_gain(&self, g: i32) -> McResult<()> {
        self.call1(b"CameraSetAnalogGain\0", g)
    }

    pub fn gain(&self) -> i32 {
        let mut v = 0i32;
        unsafe {
            if let Ok(f) = self.sdk.f::<cfn!(i32, *mut i32)>(b"CameraGetAnalogGain\0") {
                f(self.h, &mut v);
            }
        }
        v
    }

    pub fn set_auto_exposure(&self, on: bool) -> McResult<()> {
        self.call1(b"CameraSetAeState\0", on as i32)
    }

    pub fn white_balance_once(&self) -> McResult<()> {
        self.call0(b"CameraSetOnceWB\0")
    }

    pub fn set_trigger(&self, soft: bool) -> McResult<()> {
        self.call1(b"CameraSetTriggerMode\0", if soft { 1 } else { 0 })
    }

    pub fn soft_trigger(&self) -> McResult<()> {
        self.call0(b"CameraSoftTrigger\0")
    }

    /// Next raw frame (sensor data, before the ISP). The closure sees the buffer before it is released.
    /// The camera's raw output set to 12-bit Bayer, packed (2 pixels in 3 bytes over the camera's link): of
    /// the media types it offers (by index), the first whose frames come as BAYxx12_PACKED; else 12-bit in 16;
    /// else it stays as it was. Frames are unpacked to 16-bit words on arrival (`unpack12`).
    pub fn pick_bayer12(&self) {
        unsafe {
            let (Ok(set), Ok(get)) = (self.sdk.f::<cfn!(i32, i32)>(b"CameraSetMediaType\0"), self.sdk.f::<cfn!(i32, *mut i32)>(b"CameraGetMediaType\0")) else { return };
            let mut was = 0i32;
            get(self.h, &mut was);
            let mut unpacked = None;
            for i in 0..24 {
                if set(self.h, i) != 0 {
                    continue;
                }
                // the type of a frame taken after the change (the first may still be the old one)
                let mut mt = 0;
                for _ in 0..3 {
                    if let Ok(t) = self.grab(1000, |h, _| h.media_type) {
                        mt = t;
                    }
                }
                let id = mt & 0xFFFF;
                if is_packed12(mt) {
                    return;
                }
                if (0x10..=0x13).contains(&id) && unpacked.is_none() {
                    unpacked = Some(i);
                }
            }
            set(self.h, unpacked.unwrap_or(was));
        }
    }

    pub fn grab<R>(&self, timeout_ms: u32, f: impl FnOnce(&FrameHead, &[u8]) -> R) -> McResult<R> {
        unsafe {
            let mut head = FrameHead::default();
            let mut buf: *mut u8 = std::ptr::null_mut();
            let r = self.sdk.f::<cfn!(i32, *mut FrameHead, *mut *mut u8, u32)>(b"CameraGetImageBuffer\0")?(self.h, &mut head, &mut buf, timeout_ms);
            if r != 0 {
                return Err(sdk_error(r, "CameraGetImageBuffer"));
            }
            let data = std::slice::from_raw_parts(buf, head.bytes as usize);
            let out = f(&head, data);
            let _ = self.sdk.f::<cfn!(i32, *mut u8)>(b"CameraReleaseImageBuffer\0").map(|g| g(self.h, buf));
            Ok(out)
        }
    }
}

impl Drop for Cam {
    fn drop(&mut self) {
        unsafe {
            if let Ok(f) = self.sdk.f::<cfn!(i32)>(b"CameraUnInit\0") {
                f(self.h);
            }
        }
    }
}

/// BAYxx12_PACKED: 12 bits, 2 pixels in 3 bytes.
pub fn is_packed12(mt: u32) -> bool {
    (0x2A..=0x2D).contains(&(mt & 0xFFFF)) && (mt >> 16) & 0xFF == 12
}

/// Pixel format name from the SDK media type (CAMERA_MEDIA_TYPE_*), with the bits that carry data (not the
/// bits each pixel occupies: 12-bit Bayer in 16-bit words is 12, as is the packed one once unpacked).
pub fn format_name(mt: u32) -> (String, u32) {
    let id = mt & 0xFFFF;
    let mono = mt & 0x0100_0000 != 0;
    let (pat, bits) = match id {
        0x08 => (Some("gr"), 8),
        0x09 => (Some("rg"), 8),
        0x0A => (Some("gb"), 8),
        0x0B => (Some("bg"), 8),
        0x0C | 0x26 => (Some("gr"), 10),
        0x0D | 0x27 => (Some("rg"), 10),
        0x0E | 0x28 => (Some("gb"), 10),
        0x0F | 0x29 => (Some("bg"), 10),
        0x10 | 0x2A => (Some("gr"), 12),
        0x11 | 0x2B => (Some("rg"), 12),
        0x12 | 0x2C => (Some("gb"), 12),
        0x13 | 0x2D => (Some("bg"), 12),
        0x2E => (Some("gr"), 16),
        0x2F => (Some("rg"), 16),
        0x30 => (Some("gb"), 16),
        0x31 => (Some("bg"), 16),
        _ => (None, (mt >> 16) & 0xFF),
    };
    let name = match (mono, pat) {
        (true, Some(p)) => format!("bayer_{p}{bits}"),
        (true, None) => format!("mono{bits}"),
        _ => format!("raw_0x{mt:08x}"),
    };
    (name, bits)
}

#[allow(dead_code)]
fn _unused(_: *mut c_void) {}

/// 12-bit packed pixels (2 in 3 bytes) to 16-bit little-endian words. Two layouts are in use: GigE Vision's
/// Mono12Packed (byte 0: p0 high 8 bits, byte 1: p0 low 4 | p1 low 4 << 4, byte 2: p1 high 8 bits) and the
/// low nibbles last (byte 0: p0 high, byte 1: p1 high, byte 2: p0 low | p1 low << 4). The one that gives the
/// smoother picture (same-colour Bayer neighbours, two pixels apart) is taken.
pub fn unpack12(px: &[u8], w: usize, h: usize) -> Vec<u8> {
    let n = (w * h).min(px.len() / 3 * 2);
    let dec = |layout: u8, k: usize| -> (u16, u16) {
        let b = &px[3 * k..3 * k + 3];
        match layout {
            0 => (((b[0] as u16) << 4) | (b[1] as u16 & 0x0F), ((b[2] as u16) << 4) | (b[1] as u16 >> 4)),
            _ => (((b[0] as u16) << 4) | (b[2] as u16 & 0x0F), ((b[1] as u16) << 4) | (b[2] as u16 >> 4)),
        }
    };
    // which layout: the roughness of pairs two apart along some rows
    let rough = |layout: u8| -> u64 {
        let mut r = 0u64;
        for y in (0..h).step_by((h / 32).max(1)) {
            let mut prev = [0u16; 2];
            for k in 0..(w / 2).min(400) {
                let i = (y * w) / 2 + k;
                if 3 * i + 3 > px.len() {
                    break;
                }
                let (a, b) = dec(layout, i);
                if k > 0 {
                    r += (a as i32 - prev[0] as i32).unsigned_abs() as u64 + (b as i32 - prev[1] as i32).unsigned_abs() as u64;
                }
                prev = [a, b];
            }
        }
        r
    };
    let layout = if rough(0) <= rough(1) { 0 } else { 1 };
    let mut out = vec![0u8; 2 * w * h];
    for k in 0..n / 2 {
        let (a, b) = dec(layout, k);
        out[4 * k..4 * k + 2].copy_from_slice(&a.to_le_bytes());
        out[4 * k + 2..4 * k + 4].copy_from_slice(&b.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpack12_both_layouts() {
        let (w, h) = (64usize, 64usize);
        let v: Vec<u16> = (0..w * h).map(|i| (((i % w) as f64 * 0.1).sin() * 1500.0 + 2000.0 + (i / w) as f64) as u16).collect();
        for layout in 0..2 {
            let mut p = vec![];
            for c in v.chunks(2) {
                let (a, b) = (c[0], c[1]);
                if layout == 0 {
                    p.extend([(a >> 4) as u8, ((a & 15) | ((b & 15) << 4)) as u8, (b >> 4) as u8]);
                } else {
                    p.extend([(a >> 4) as u8, (b >> 4) as u8, ((a & 15) | ((b & 15) << 4)) as u8]);
                }
            }
            let o = unpack12(&p, w, h);
            let got: Vec<u16> = o.chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
            assert_eq!(got, v, "layout {layout}");
        }
        assert_eq!(format_name(0x010C_002B), ("bayer_rg12".to_string(), 12));
        assert_eq!(format_name(0x0110_0011), ("bayer_rg12".to_string(), 12));
        assert!(is_packed12(0x010C_002B));
    }
}
