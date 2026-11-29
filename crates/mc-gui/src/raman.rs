//! Raman spectra: taken where the laser spot is, each with a frame of the place, kept per sample in the project
//! (raman/<sample>/R001_<time>/: frame.png, spectrum.csv as the Optosky software saves it, spectrum.json).

use crate::geom::{Optics, P2};
use crate::link::Link;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Sense, Stroke};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    /// laser power on the sample (mW): BiSbTeSe and other dark flakes burn easily, start low
    pub laser_mw: u32,
    pub integration_ms: u32,
    pub average: u32,
    /// a dark spectrum (laser off) first, subtracted
    pub dark: bool,
    /// where the laser spot is in the frame: from the frame centre, stage um (Find spot)
    pub spot_um: P2,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { laser_mw: 5, integration_ms: 1000, average: 1, dark: true, spot_um: [0.0, 0.0] }
    }
}

impl Settings {
    /// Seconds one spectrum takes (the dark included).
    pub fn seconds(&self) -> f64 {
        self.integration_ms as f64 / 1000.0 * self.average as f64 * if self.dark { 2.0 } else { 1.0 }
    }
}

/// One spectrum in the project.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Spectrum {
    pub id: u32,
    pub name: String,
    /// folder in the project
    pub dir: String,
    /// the laser spot on the stage, um
    pub at_um: P2,
    pub stage_um: [f64; 3],
    pub when: String,
    pub laser_mw: u32,
    pub integration_ms: u32,
    pub average: u32,
    pub objective: String,
    /// the strongest line: Raman shift (1/cm, or pixel without a calibration) and counts over the dark
    #[serde(default)]
    pub peak: Option<P2>,
    #[serde(default)]
    pub comment: String,
}

/// The curves of one spectrum.
#[derive(Clone, Debug, Default)]
pub struct Data {
    pub shift: Option<Vec<f64>>,
    pub counts: Vec<f64>,
    pub dark: Option<Vec<f64>>,
}

impl Data {
    fn from_reply(r: &Value) -> Data {
        let arr = |k: &str| r[k].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect::<Vec<f64>>());
        Data { shift: arr("shift"), counts: arr("counts").unwrap_or_default(), dark: arr("dark") }
    }

    /// Counts over the dark (the raw counts when there is none).
    pub fn net(&self) -> Vec<f64> {
        match &self.dark {
            Some(d) if d.len() == self.counts.len() => self.counts.iter().zip(d).map(|(c, d)| c - d).collect(),
            _ => self.counts.clone(),
        }
    }

    /// x of every pixel: Raman shift if calibrated, else the pixel number.
    pub fn x(&self) -> Vec<f64> {
        self.shift.clone().unwrap_or_else(|| (0..self.counts.len()).map(|i| i as f64).collect())
    }

    /// The strongest line above 100 1/cm (below it the laser's edge filter).
    pub fn peak(&self) -> Option<P2> {
        let (x, y) = (self.x(), self.net());
        let lo = if self.shift.is_some() { 100.0 } else { 0.0 };
        (0..y.len()).filter(|&i| x[i] >= lo).max_by(|&a, &b| y[a].partial_cmp(&y[b]).unwrap()).map(|i| [x[i], y[i]])
    }

    /// spectrum.csv: the Optosky software's columns (pixel, Raman shift, raw, dark, dark subtracted).
    fn write_csv(&self, path: &Path) -> Result<(), String> {
        let net = self.net();
        let mut s = String::from("pixel,raman_shift_cm-1,raw,dark,dark_subtracted\n");
        for i in 0..self.counts.len() {
            let sh = self.shift.as_ref().map(|v| format!("{:.2}", v[i])).unwrap_or_default();
            let dk = self.dark.as_ref().map(|v| format!("{:.2}", v[i])).unwrap_or_default();
            s += &format!("{i},{sh},{:.2},{dk},{:.2}\n", self.counts[i], net[i]);
        }
        std::fs::write(path, s).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn load(dir: &Path) -> Result<Data, String> {
        let t = std::fs::read_to_string(dir.join("spectrum.csv")).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut d = Data::default();
        let (mut sh, mut dk) = (vec![], vec![]);
        for l in t.lines().skip(1) {
            let f: Vec<&str> = l.split(',').collect();
            if f.len() < 5 {
                continue;
            }
            sh.push(f[1].parse::<f64>().ok());
            d.counts.push(f[2].parse().unwrap_or(0.0));
            dk.push(f[3].parse::<f64>().ok());
        }
        if sh.iter().all(|v| v.is_some()) && !sh.is_empty() {
            d.shift = Some(sh.into_iter().flatten().collect());
        }
        if dk.iter().all(|v| v.is_some()) && !dk.is_empty() {
            d.dark = Some(dk.into_iter().flatten().collect());
        }
        Ok(d)
    }
}

pub struct Job {
    pub phase: String,
    pub result: Option<Result<(Spectrum, Data), String>>,
}

/// Take a spectrum here: a frame of the place first (as it is lit now), then the spectrum (the server switches
/// the lamp off, takes the dark, switches the laser on, reads, switches it off and the lamp back).
#[allow(clippy::too_many_arguments)]
pub fn start(link: Arc<Link>, s: Settings, optics: Optics, wb: [f64; 3], project: PathBuf, rel: String, id: u32, name: String) -> Arc<Mutex<Job>> {
    let job = Arc::new(Mutex::new(Job { phase: "frame".into(), result: None }));
    let j = job.clone();
    std::thread::spawn(move || {
        let r = (|| -> Result<(Spectrum, Data), String> {
            let dir = project.join(&rel);
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            let f = link.snap(json!({}))?;
            let xyz = f.xyz();
            let sensor = crate::pixels::unpack(&f.meta, &f.data)?;
            let mut rgb = sensor.rgb(1);
            rgb.balance(wb);
            let mut rgba = Vec::with_capacity(rgb.w * rgb.h * 4);
            for p in rgb.px.chunks_exact(3) {
                rgba.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
            crate::pixels::write_png_rgba(&dir.join("frame.png"), rgb.w, rgb.h, &rgba)?;
            j.lock().unwrap().phase = format!("spectrum, {:.0} s", s.seconds());
            let r = link.call(json!({"cmd": "spectrum", "laser_mw": s.laser_mw, "integration_ms": s.integration_ms, "average": s.average, "dark": s.dark}))?;
            let data = Data::from_reply(&r);
            if data.counts.is_empty() {
                return Err("the server gave no spectrum (an older mc-server? update it)".into());
            }
            data.write_csv(&dir.join("spectrum.csv"))?;
            let at = [xyz[0] + s.spot_um[0], xyz[1] + s.spot_um[1]];
            // where the spot is in frame.png (for whoever looks at it later)
            let spot_px = stage_to_pixel(&optics, s.spot_um);
            let sp = Spectrum {
                id,
                name,
                dir: rel.clone(),
                at_um: at,
                stage_um: xyz,
                when: crate::now_text(),
                laser_mw: s.laser_mw,
                integration_ms: s.integration_ms,
                average: s.average,
                objective: optics.objective.clone(),
                peak: data.peak(),
                comment: String::new(),
            };
            let meta = json!({"spectrum": sp, "spot_px": spot_px, "dark": s.dark, "calibration": r["calibration"],
                              "frame": f.meta, "note": "spectrum.csv: dark_subtracted = raw - dark; Raman shift as the Optosky software computes it"});
            std::fs::write(dir.join("spectrum.json"), serde_json::to_string_pretty(&meta).unwrap()).map_err(|e| e.to_string())?;
            Ok((sp, data))
        })();
        let mut g = j.lock().unwrap();
        g.result = Some(r);
        g.phase = "done".into();
    });
    job
}

/// Stage offset (um, from the frame centre) -> full-resolution frame pixel.
fn stage_to_pixel(o: &Optics, d: P2) -> P2 {
    let [a, b, c, dd] = o.m;
    [o.frame[0] as f64 / 2.0 + a * d[0] + b * d[1], o.frame[1] as f64 / 2.0 + c * d[0] + dd * d[1]]
}

/// Find the laser spot in the frame: the lamp off, the laser on low, one frame, the brightest blob.
/// Its offset from the frame centre, stage um.
pub fn find_spot(link: Arc<Link>, mw: u32, optics: Optics) -> Arc<Mutex<Option<Result<P2, String>>>> {
    let out = Arc::new(Mutex::new(None));
    let o = out.clone();
    std::thread::spawn(move || {
        let (light, _, _) = link.lamps();
        let r = (|| -> Result<P2, String> {
            if light > 0 {
                link.call(json!({"cmd": "light", "level": 0}))?;
            }
            link.call(json!({"cmd": "laser", "mw": mw}))?;
            std::thread::sleep(std::time::Duration::from_millis(300));
            let f = link.snap(json!({"settle_ms": 200}));
            let _ = link.call(json!({"cmd": "laser", "mw": 0}));
            let f = f?;
            let s = crate::pixels::unpack(&f.meta, &f.data)?;
            let (g, w, h) = s.grey2();
            // a 5x5 box against single hot pixels, then the brightest place and the centroid round it
            let mut b = vec![0f32; w * h];
            for y in 2..h.saturating_sub(2) {
                for x in 2..w.saturating_sub(2) {
                    let mut a = 0.0;
                    for dy in 0..5 {
                        for dx in 0..5 {
                            a += g[(y + dy - 2) * w + x + dx - 2];
                        }
                    }
                    b[y * w + x] = a / 25.0;
                }
            }
            let k = (0..b.len()).max_by(|&i, &j| b[i].partial_cmp(&b[j]).unwrap()).ok_or("empty frame")?;
            let mut sorted = b.clone();
            sorted.sort_by(|a, c| a.partial_cmp(c).unwrap());
            let (med, top) = (sorted[sorted.len() / 2], b[k]);
            if top < med * 2.0 + 10.0 {
                return Err(format!("no clear spot (brightest {top:.0} against {med:.0}): more power, or focus on the substrate"));
            }
            let (kx, ky) = ((k % w) as i64, (k / w) as i64);
            let thr = med + (top - med) * 0.5;
            let (mut sx, mut sy, mut sw) = (0.0, 0.0, 0.0);
            for y in (ky - 25).max(0)..(ky + 26).min(h as i64) {
                for x in (kx - 25).max(0)..(kx + 26).min(w as i64) {
                    let v = g[y as usize * w + x as usize];
                    if v > thr {
                        let wgt = (v - thr) as f64;
                        sx += wgt * x as f64;
                        sy += wgt * y as f64;
                        sw += wgt;
                    }
                }
            }
            if sw <= 0.0 {
                return Err("no clear spot".into());
            }
            // half resolution -> full resolution pixels, then stage um from the frame centre
            let (u, v) = (2.0 * (sx / sw + 0.5), 2.0 * (sy / sw + 0.5));
            Ok(optics.pixel_to_stage([0.0, 0.0], u, v))
        })();
        if light > 0 {
            let _ = link.call(json!({"cmd": "light", "level": light}));
        }
        *o.lock().unwrap() = Some(r);
    });
    out
}

/// A spectrum drawn: counts over the dark against the Raman shift, the silicon line marked; hover reads it.
pub fn plot(ui: &mut egui::Ui, d: &Data, height: f32) {
    let (resp, p) = ui.allocate_painter(egui::vec2(ui.available_width(), height), Sense::hover());
    let r = resp.rect;
    p.rect_filled(r, 4.0, Color32::from_gray(18));
    let (x, y) = (d.x(), d.net());
    if x.is_empty() {
        return;
    }
    let area = egui::Rect::from_min_max(r.min + egui::vec2(52.0, 8.0), r.max - egui::vec2(10.0, 22.0));
    let (x0, x1) = (x.iter().cloned().fold(f64::MAX, f64::min), x.iter().cloned().fold(f64::MIN, f64::max));
    let lo = y.iter().cloned().fold(f64::MAX, f64::min);
    let hi = y.iter().cloned().fold(f64::MIN, f64::max);
    let (y0, y1) = (lo - 0.05 * (hi - lo).max(1.0), hi + 0.05 * (hi - lo).max(1.0));
    let sx = |v: f64| area.left() + ((v - x0) / (x1 - x0).max(1e-9)) as f32 * area.width();
    let sy = |v: f64| area.bottom() - ((v - y0) / (y1 - y0).max(1e-9)) as f32 * area.height();
    let grid = Color32::from_gray(45);
    let text = Color32::from_gray(150);
    for t in ticks(x0, x1, 8) {
        p.line_segment([Pos2::new(sx(t), area.top()), Pos2::new(sx(t), area.bottom())], Stroke::new(1.0, grid));
        p.text(Pos2::new(sx(t), area.bottom() + 3.0), Align2::CENTER_TOP, format!("{t:.0}"), FontId::proportional(11.0), text);
    }
    for t in ticks(y0, y1, 5) {
        p.line_segment([Pos2::new(area.left(), sy(t)), Pos2::new(area.right(), sy(t))], Stroke::new(1.0, grid));
        p.text(Pos2::new(area.left() - 4.0, sy(t)), Align2::RIGHT_CENTER, format!("{:.0}", if t.abs() < 1e-9 { 0.0 } else { t }), FontId::proportional(11.0), text);
    }
    if d.shift.is_some() && (x0..=x1).contains(&520.0) {
        let xs = sx(520.0);
        p.line_segment([Pos2::new(xs, area.top()), Pos2::new(xs, area.bottom())], Stroke::new(1.0, Color32::from_rgb(90, 90, 140)));
        p.text(Pos2::new(xs + 3.0, area.top()), Align2::LEFT_TOP, "Si 520", FontId::proportional(11.0), Color32::from_rgb(140, 140, 200));
    }
    let pts: Vec<Pos2> = x.iter().zip(&y).map(|(a, b)| Pos2::new(sx(*a), sy(*b))).collect();
    p.add(egui::Shape::line(pts, Stroke::new(1.3, Color32::from_rgb(120, 220, 140))));
    p.text(Pos2::new(area.right() - 4.0, area.top() + 2.0), Align2::RIGHT_TOP, if d.shift.is_some() { "Raman shift, 1/cm" } else { "pixel" }, FontId::proportional(11.0), text);
    if let Some(h) = resp.hover_pos().filter(|h| area.contains(*h)) {
        let xv = x0 + ((h.x - area.left()) / area.width()) as f64 * (x1 - x0);
        let i = (0..x.len()).min_by(|&a, &b| (x[a] - xv).abs().partial_cmp(&(x[b] - xv).abs()).unwrap()).unwrap();
        let at = Pos2::new(sx(x[i]), sy(y[i]));
        p.circle_stroke(at, 4.0, Stroke::new(1.5, Color32::WHITE));
        p.text(at + egui::vec2(8.0, -8.0), Align2::LEFT_BOTTOM, format!("{:.1}: {:.0}", x[i], y[i]), FontId::monospace(12.0), Color32::WHITE);
    }
}

fn ticks(a: f64, b: f64, n: usize) -> Vec<f64> {
    let span = (b - a).max(1e-9);
    let raw = span / n as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0].iter().map(|k| k * mag).find(|s| *s >= raw).unwrap_or(10.0 * mag);
    let mut t = (a / step).ceil() * step;
    let mut v = vec![];
    while t <= b {
        v.push(t);
        t += step;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_round_trip() {
        let d = Data { shift: Some(vec![100.0, 520.0, 900.0]), counts: vec![3000.0, 5000.0, 3100.0], dark: Some(vec![2990.0, 3000.0, 3005.0]) };
        let dir = std::env::temp_dir().join(format!("mc_raman_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        d.write_csv(&dir.join("spectrum.csv")).unwrap();
        let e = Data::load(&dir).unwrap();
        assert_eq!(e.counts, d.counts);
        assert_eq!(e.shift, d.shift);
        assert_eq!(e.peak(), Some([520.0, 2000.0]));
        let _ = std::fs::remove_dir_all(dir);
    }
}
