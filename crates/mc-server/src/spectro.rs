//! The Raman spectrometer of the ATR8300: the same controller and serial port as the stage.
//!
//! As the Optosky software (OptoskyRamanMicroscope 5.0, Domain.dll) does it:
//!  * `SET_INTEGRATION_TIME` (0x14): u16 ms, big-endian;
//!  * `START_ACQUIRE` (0x16) `[1, 1]` with the laser on, or `START_ACQUIRE_DARK` (0x23) for the dark, answered `00`;
//!  * after the integration time, `READ_OUT_CCD_DATA` (0x17) `[0]`: `state` then 2048 u16 big-endian counts
//!    (`state` FF: not ready yet, asked again up to 3 times);
//!  * the wavenumber calibration from `GET_CALIBRATION_DATA_INTEGER` (0x31) `[9]`: a u16 byte count, then i32
//!    big-endian values, ended by 0. A first value 10000 (acetonitrile) or 10001 (polystyrene) names the reference;
//!    the rest are the CCD pixels of its peaks. Pixel -> wavelength is linear between those points (and beyond the
//!    ends along the end segments), with the excitation taken as 785 nm whatever the laser, exactly as the Optosky
//!    software, so the Raman shifts here are the ones it shows.

use serde_json::{json, Value};

pub const PIXELS: usize = 2048;

const ACETONITRILE: [f64; 8] = [378.0, 918.0, 1374.0, 2252.0, 2943.0, 3822.0, 4577.0, 5400.0];
const POLYSTYRENE: [f64; 8] = [620.9, 795.8, 1001.4, 1031.8, 1155.3, 1450.5, 1583.1, 1602.3];
const EXCITATION_NM: f64 = 785.0;

#[derive(Clone, Debug, Default)]
pub struct Calibration {
    pub reference: String,
    pub pixels: Vec<f64>,
    pub shifts: Vec<f64>,
}

impl Calibration {
    /// Parse the reply data of GET_CALIBRATION_DATA_INTEGER. None when it holds fewer than 4 points.
    pub fn parse(d: &[u8]) -> Option<Calibration> {
        if d.len() < 6 {
            return None;
        }
        let mut v = vec![];
        for c in d[2..].chunks_exact(4) {
            let x = i32::from_be_bytes([c[0], c[1], c[2], c[3]]);
            if x == 0 {
                break;
            }
            v.push(x);
        }
        let (reference, list): (&str, &[f64]) = match v.first() {
            Some(10000) => {
                v.remove(0);
                ("acetonitrile", &ACETONITRILE)
            }
            Some(10001) => {
                v.remove(0);
                ("polystyrene", &POLYSTYRENE)
            }
            _ => ("acetonitrile", &ACETONITRILE),
        };
        let n = v.len().min(list.len());
        if n < 4 {
            return None;
        }
        Some(Calibration { reference: reference.into(), pixels: v[..n].iter().map(|&p| p as f64).collect(), shifts: list[..n].to_vec() })
    }

    /// Raman shift (1/cm) of every pixel, rounded to 0.01 as the Optosky software.
    pub fn shifts_of(&self, n: usize) -> Vec<f64> {
        let lam: Vec<f64> = self.shifts.iter().map(|s| 1e7 * EXCITATION_NM / (1e7 - EXCITATION_NM * s)).collect();
        let k = self.pixels.len();
        (0..n)
            .map(|x| {
                let x = x as f64;
                // the segment: the one holding x, or the end ones outside
                let mut j = 0;
                while j + 2 < k && x >= self.pixels[j + 1] {
                    j += 1;
                }
                let (p0, p1, l0, l1) = (self.pixels[j], self.pixels[j + 1], lam[j], lam[j + 1]);
                let l = if p1 != p0 { l0 + (x - p0) * (l1 - l0) / (p1 - p0) } else { l0 };
                ((1e7 / EXCITATION_NM - 1e7 / l) * 100.0).round() / 100.0
            })
            .collect()
    }

    pub fn json(&self) -> Value {
        json!({"reference": self.reference, "pixels": self.pixels, "shifts": self.shifts, "excitation_nm": EXCITATION_NM})
    }
}

/// The counts of a READ_OUT_CCD_DATA reply; None while the CCD is not ready (state FF) or the reply is short.
pub fn counts(d: &[u8]) -> Option<Vec<f64>> {
    if d.is_empty() || d[0] == 0xFF || d.len() < 1 + 2 * PIXELS {
        return None;
    }
    Some(d[1..1 + 2 * PIXELS].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]) as f64).collect())
}

/// Simulated calibration: acetonitrile, a typical spread of its peaks over the CCD.
pub fn sim_calibration() -> Vec<u8> {
    let mut v: Vec<i32> = vec![10000];
    v.extend(ACETONITRILE.iter().map(|s| ((s - 150.0) / 1.75).round() as i32));
    let mut d = ((v.len() * 4) as u16).to_be_bytes().to_vec();
    for x in v {
        d.extend_from_slice(&x.to_be_bytes());
    }
    d
}

/// Simulated readout: offset and noise, with the laser the silicon line at 520 1/cm (and its weak overtone).
pub fn sim_counts(laser_mw: u32, int_ms: u32, dark: bool, seed: u64) -> Vec<u8> {
    let cal = Calibration::parse(&sim_calibration()).unwrap();
    let sh = cal.shifts_of(PIXELS);
    let mut r = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    let mut noise = || {
        r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((r >> 33) as f64 / (1u64 << 31) as f64 - 0.5) * 2.0
    };
    let gain = if dark { 0.0 } else { laser_mw as f64 * int_ms as f64 / 1000.0 };
    let mut out = vec![0u8];
    for s in sh {
        let lor = |c: f64, w: f64| 1.0 / (1.0 + ((s - c) / w).powi(2));
        let v = 3000.0 + 0.02 * int_ms as f64 + gain * (40.0 * lor(520.0, 4.0) + 3.0 * lor(960.0, 25.0) + 0.6) + 12.0 * noise();
        out.extend_from_slice(&(v.clamp(0.0, 65535.0) as u16).to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibration_like_optosky() {
        let c = Calibration::parse(&sim_calibration()).unwrap();
        assert_eq!(c.reference, "acetonitrile");
        assert_eq!(c.pixels.len(), 8);
        let s = c.shifts_of(PIXELS);
        // at the calibration pixels the shifts come back
        for (p, want) in c.pixels.iter().zip(&c.shifts) {
            if (*p as usize) < PIXELS {
                assert!((s[*p as usize] - want).abs() < 0.02, "{} vs {want}", s[*p as usize]);
            }
        }
        assert!(s.windows(2).all(|w| w[1] > w[0]));
    }

    #[test]
    fn readout() {
        let d = sim_counts(10, 1000, false, 1);
        let c = counts(&d).unwrap();
        assert_eq!(c.len(), PIXELS);
        let cal = Calibration::parse(&sim_calibration()).unwrap();
        let sh = cal.shifts_of(PIXELS);
        let k = (0..PIXELS).max_by(|&a, &b| c[a].partial_cmp(&c[b]).unwrap()).unwrap();
        assert!((sh[k] - 520.0).abs() < 3.0, "peak at {}", sh[k]);
        assert!(counts(&[0xFF]).is_none());
    }
}
