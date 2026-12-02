//! The Draft editor ("подгонка"): a draft map shown as its frames, each where MStitchX put it plus its own
//! offset in its own pixels. A frame is dragged with the mouse (or moved a pixel at a time with the arrows) onto
//! the drawing's crosses; Shift drags all of them together. Save writes the offsets beside the map
//! (edits.json) and has MStitchX draw the map again from the frames where they now are.

use crate::geom::{self, Affine, P2};
use crate::picture::{Picture, Pyramid, View};
use crate::pixels::Rgb;
use eframe::egui::{self, Color32, Shape, Stroke};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub struct EdFrame {
    pub id: u64,
    /// where MStitchX put its centre (stage um, as stitched: before the selection's fix)
    pub x: P2,
    /// the operator's offset, frame pixels
    pub off: P2,
    pub pic: Picture,
    /// picture pixel -> frame pixel
    k: f64,
}

type Loaded = Result<(Vec<(u64, P2, Arc<Pyramid>, f64)>, HashMap<u64, P2>), String>;

pub struct Editor {
    pub sel: u32,
    pub map: String,
    pub frames_dir: PathBuf,
    pub map_dir: PathBuf,
    /// frame pixel -> stage um (MStitchX's M), and back
    m: [f64; 4],
    minv: [f64; 4],
    w: f64,
    h: f64,
    pub frames: Vec<EdFrame>,
    pub picked: Option<usize>,
    pub dirty: bool,
    /// a drag going on: Some(i) one frame, Some(usize::MAX) all of them
    pub dragging: Option<usize>,
    loading: Option<Arc<Mutex<Option<Loaded>>>>,
    saving: Option<Arc<Mutex<Option<Result<(), String>>>>>,
    pub note: String,
}

impl Editor {
    /// A draft's map as its frames (read in the background). Needs MStitchX's poses beside the map.
    pub fn open(sel: u32, map: &str, map_dir: &Path, frames_dir: &Path) -> Result<Editor, String> {
        let poses: Value = serde_json::from_slice(&std::fs::read(map_dir.join("mstitchx_poses.json")).map_err(|_| "no MStitchX poses beside this map (stitch it with MStitchX first)".to_string())?).map_err(|e| e.to_string())?;
        let mm = &poses["M"];
        let m = [mm[0][0].as_f64().unwrap_or(1.0), mm[0][1].as_f64().unwrap_or(0.0), mm[1][0].as_f64().unwrap_or(0.0), mm[1][1].as_f64().unwrap_or(1.0)];
        let det = m[0] * m[3] - m[1] * m[2];
        let minv = [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det];
        let (w, h) = (poses["w"].as_f64().unwrap_or(0.0), poses["h"].as_f64().unwrap_or(0.0));
        let slot = Arc::new(Mutex::new(None));
        let (fd, md, sl) = (frames_dir.to_path_buf(), map_dir.to_path_buf(), slot.clone());
        std::thread::spawn(move || {
            let r = load(&fd, &md, &poses);
            *sl.lock().unwrap() = Some(r);
        });
        Ok(Editor { sel, map: map.to_string(), frames_dir: frames_dir.to_path_buf(), map_dir: map_dir.to_path_buf(), m, minv, w, h, frames: vec![], picked: None, dirty: false, dragging: None, loading: Some(slot), saving: None, note: "reading the frames...".into() })
    }

    pub fn busy(&self) -> bool {
        self.loading.is_some() || self.saving.is_some()
    }

    /// Picture pixel -> stage, before the selection's fix.
    fn affine(&self, f: &EdFrame) -> Affine {
        let (m, k) = (self.m, f.k);
        let c0 = [(self.w - 1.0) / 2.0, (self.h - 1.0) / 2.0];
        // frame pixel u = k up + (k - 1) / 2 (a picture pixel's centre); stage = x + M (u - c0 + off)
        let u0 = [(k - 1.0) / 2.0 - c0[0] + f.off[0], (k - 1.0) / 2.0 - c0[1] + f.off[1]];
        Affine([m[0] * k, m[1] * k, f.x[0] + m[0] * u0[0] + m[1] * u0[1], m[2] * k, m[3] * k, f.x[1] + m[2] * u0[0] + m[3] * u0[1]])
    }

    /// Stage (as stitched) -> frame pixels of frame i, its offset taken out.
    fn frame_px(&self, i: usize, q: P2) -> P2 {
        let f = &self.frames[i];
        let d = geom::sub(q, f.x);
        let c0 = [(self.w - 1.0) / 2.0, (self.h - 1.0) / 2.0];
        [self.minv[0] * d[0] + self.minv[1] * d[1] + c0[0] - f.off[0], self.minv[2] * d[0] + self.minv[3] * d[1] + c0[1] - f.off[1]]
    }

    /// The frame under a stage point (as stitched): of those covering it, the one whose centre is nearest (as
    /// the map draws).
    pub fn hit(&self, q: P2) -> Option<usize> {
        let mut best: Option<(usize, f64)> = None;
        for i in 0..self.frames.len() {
            let u = self.frame_px(i, q);
            if u[0] >= 0.0 && u[1] >= 0.0 && u[0] <= self.w - 1.0 && u[1] <= self.h - 1.0 {
                let d = ((u[0] - self.w / 2.0) / self.w).powi(2) + ((u[1] - self.h / 2.0) / self.h).powi(2);
                if best.map_or(true, |b| d < b.1) {
                    best = Some((i, d));
                }
            }
        }
        best.map(|b| b.0)
    }

    /// A stage displacement as frame pixels (the fix's turn taken out).
    pub fn stage_to_px(&self, fix: Option<Affine>, d: P2) -> P2 {
        let d = match fix {
            Some(f) => {
                let a = f.0;
                let det = a[0] * a[4] - a[1] * a[3];
                [(a[4] * d[0] - a[1] * d[1]) / det, (-a[3] * d[0] + a[0] * d[1]) / det]
            }
            None => d,
        };
        [self.minv[0] * d[0] + self.minv[1] * d[1], self.minv[2] * d[0] + self.minv[3] * d[1]]
    }

    /// Takes what the background threads finished. Some(message) for the operator; Some(map) once a save is
    /// drawn again (to reload).
    pub fn poll(&mut self) -> (Option<String>, Option<String>) {
        if let Some(slot) = self.loading.clone() {
            if let Some(r) = slot.lock().unwrap().take() {
                self.loading = None;
                match r {
                    Ok((list, offs)) => {
                        self.frames = list
                            .into_iter()
                            .map(|(id, x, pyr, k)| EdFrame { id, x, off: offs.get(&id).copied().unwrap_or([0.0, 0.0]), pic: Picture::new(&format!("ed{}_{id}", self.sel), pyr, Affine([1.0, 0.0, 0.0, 0.0, 1.0, 0.0])), k })
                            .collect();
                        self.note = format!("{} frames: drag one onto the drawing's crosses (arrows: a pixel, Shift: ten); Shift + drag moves all", self.frames.len());
                    }
                    Err(e) => {
                        self.note = format!("could not read the frames: {e}");
                        return (Some(self.note.clone()), None);
                    }
                }
            }
        }
        if let Some(slot) = self.saving.clone() {
            if let Some(r) = slot.lock().unwrap().take() {
                self.saving = None;
                return match r {
                    Ok(()) => {
                        self.dirty = false;
                        self.note = "saved: the map drawn again with the frames where you put them".into();
                        (Some(self.note.clone()), Some(self.map.clone()))
                    }
                    Err(e) => {
                        self.note = format!("could not draw the map again: {e}");
                        (Some(self.note.clone()), None)
                    }
                };
            }
        }
        (None, None)
    }

    pub fn draw(&mut self, ctx: &egui::Context, painter: &egui::Painter, view: &View, fix: Option<Affine>, frame_no: u64, budget: &mut usize) -> bool {
        let mut missing = false;
        let order: Vec<usize> = (0..self.frames.len()).filter(|i| Some(*i) != self.picked).chain(self.picked).collect();
        for &i in &order {
            let a = self.affine(&self.frames[i]);
            let a = fix.map_or(a, |f| a.then(&f));
            let f = &mut self.frames[i];
            f.pic.to_stage = a;
            missing |= f.pic.draw(ctx, painter, view, frame_no, budget);
        }
        // every frame's edge, the picked one bright
        for &i in &order {
            let f = &self.frames[i];
            let (w, h) = f.pic.size();
            let c = [[0.0, 0.0], [w as f64, 0.0], [w as f64, h as f64], [0.0, h as f64], [0.0, 0.0]].map(|p| view.to_screen(f.pic.to_stage.apply(p)));
            let (col, wd) = if Some(i) == self.picked { (Color32::from_rgb(255, 220, 60), 2.0) } else if f.off != [0.0, 0.0] { (Color32::from_rgba_unmultiplied(120, 200, 255, 160), 1.0) } else { (Color32::from_white_alpha(50), 1.0) };
            painter.add(Shape::line(c.to_vec(), Stroke::new(wd, col)));
        }
        missing
    }

    /// Writes the offsets beside the map and has MStitchX draw the map again (in the background).
    pub fn save(&mut self, mstitchx_cmd: &str) {
        let mut offs = serde_json::Map::new();
        for f in &self.frames {
            if f.off != [0.0, 0.0] {
                offs.insert(f.id.to_string(), json!([f.off[0], f.off[1]]));
            }
        }
        if let Err(e) = std::fs::write(self.map_dir.join("edits.json"), serde_json::to_vec_pretty(&json!({"offsets_px": offs})).unwrap()) {
            self.note = format!("could not write edits.json: {e}");
            return;
        }
        let slot = Arc::new(Mutex::new(None));
        let sl = slot.clone();
        let mut parts = crate::stitchx::shell_words(mstitchx_cmd);
        parts.push("rerender".into());
        parts.push(self.frames_dir.to_string_lossy().into_owned());
        parts.push(self.map_dir.to_string_lossy().into_owned());
        std::thread::spawn(move || {
            let r = (|| -> Result<(), String> {
                let mut c = std::process::Command::new(&parts[0]);
                c.args(&parts[1..]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    c.creation_flags(0x0800_0000);
                }
                let out = c.output().map_err(|e| format!("{}: {e}", parts[0]))?;
                if out.status.success() {
                    Ok(())
                } else {
                    Err(String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("failed").to_string())
                }
            })();
            *sl.lock().unwrap() = Some(r);
        });
        self.saving = Some(slot);
        self.note = "drawing the map again...".into();
    }
}

/// frame id -> its file: rRRR_cCCC (id = row * 100000 + col) and the retakes (their x_id)
fn frame_files(dir: &Path) -> HashMap<u64, PathBuf> {
    let mut out = HashMap::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(".json") else { continue };
        let npy = dir.join(format!("{stem}.npy"));
        if !npy.exists() {
            continue;
        }
        if stem.starts_with("retake") {
            if let Some(id) = std::fs::read(e.path()).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()).and_then(|m| m["x_id"].as_u64()) {
                out.insert(id, npy);
            }
            continue;
        }
        if let Some((r, c)) = stem.strip_prefix('r').and_then(|s| s.split_once("_c")) {
            if let (Ok(r), Ok(c)) = (r.parse::<u64>(), c.parse::<u64>()) {
                out.insert(r * 100_000 + c, npy);
            }
        }
    }
    out
}

fn load(frames_dir: &Path, map_dir: &Path, poses: &Value) -> Loaded {
    let files = frame_files(frames_dir);
    let offs: HashMap<u64, P2> = std::fs::read(map_dir.join("edits.json"))
        .ok()
        .and_then(|d| serde_json::from_slice::<Value>(&d).ok())
        .and_then(|v| v["offsets_px"].as_object().cloned())
        .map(|o| o.iter().filter_map(|(k, v)| Some((k.parse().ok()?, [v[0].as_f64()?, v[1].as_f64()?]))).collect())
        .unwrap_or_default();
    let mut out = vec![];
    for f in poses["frames"].as_array().ok_or("no frames in the poses")? {
        let (Some(id), Some(x), Some(y)) = (f["id"].as_u64(), f["x"][0].as_f64(), f["x"][1].as_f64()) else { continue };
        let Some(p) = files.get(&id) else { continue };
        let Ok((img, k)) = read_small(p, 360) else { continue };
        out.push((id, [x, y], Arc::new(Pyramid::new(img)), k));
    }
    if out.is_empty() {
        return Err("none of the frames found beside the map's poses".into());
    }
    Ok((out, offs))
}

/// A frame (.npy: 8-bit grey of a draft, or the sensor's 16 bits) as a small grey picture at most `max_w`
/// wide; and how many frame pixels one of its pixels is.
fn read_small(path: &Path, max_w: usize) -> Result<(Rgb, f64), String> {
    let d = std::fs::read(path).map_err(|e| e.to_string())?;
    if d.len() < 10 || &d[..6] != b"\x93NUMPY" {
        return Err("not a .npy".into());
    }
    let (hl, start) = if d[6] == 1 { (u16::from_le_bytes([d[8], d[9]]) as usize, 10) } else { (u32::from_le_bytes([d[8], d[9], d[10], d[11]]) as usize, 12) };
    let head = String::from_utf8_lossy(&d[start..start + hl]).into_owned();
    let wide = head.contains("u2");
    let shape = head.split("'shape':").nth(1).ok_or("no shape")?;
    let nums: Vec<usize> = shape.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).take(2).filter_map(|s| s.parse().ok()).collect();
    let (h, w) = (*nums.first().ok_or("no shape")?, *nums.get(1).ok_or("no shape")?);
    let data = &d[start + hl..];
    let at = |i: usize| -> f64 {
        if wide {
            u16::from_le_bytes([data[2 * i], data[2 * i + 1]]) as f64
        } else {
            data[i] as f64
        }
    };
    let n = w * h;
    if data.len() < n * if wide { 2 } else { 1 } {
        return Err("short .npy".into());
    }
    // 16-bit sensor values: brought to 8 bits by the largest (12 or 16 bits)
    let scale = if wide {
        let mx = (0..n).step_by(97).map(at).fold(0.0, f64::max);
        if mx > 4095.0 { 1.0 / 256.0 } else { 1.0 / 16.0 }
    } else {
        1.0
    };
    // an even block (a Bayer cell whole), as many as it takes to be at most max_w wide
    let mut k = w.div_ceil(max_w).max(1);
    if wide && k % 2 == 1 {
        k += 1;
    }
    let (sw, sh) = (w / k, h / k);
    let mut img = Rgb::new(sw, sh);
    for y in 0..sh {
        for x in 0..sw {
            let mut a = 0.0;
            for dy in 0..k {
                for dx in 0..k {
                    a += at((y * k + dy) * w + x * k + dx);
                }
            }
            let v = (a / (k * k) as f64 * scale).round().clamp(1.0, 255.0) as u8;
            let i = (y * sw + x) * 3;
            img.px[i] = v;
            img.px[i + 1] = v;
            img.px[i + 2] = v;
        }
    }
    Ok((img, k as f64))
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_found_and_moved_by_pixels() {
        let (fd, md) = (Path::new("/tmp/mcf"), Path::new("/tmp/mcf_map"));
        if !md.join("mstitchx_poses.json").exists() {
            return;
        }
        let mut ed = Editor::open(1, "m", md, fd).unwrap();
        for _ in 0..600 {
            ed.poll();
            if !ed.frames.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(ed.frames.len() > 10, "{}", ed.note);
        // a frame's centre hits that frame; its picture's centre lands on it
        for i in [0, ed.frames.len() / 2] {
            let x = ed.frames[i].x;
            assert_eq!(ed.hit(x), Some(i));
            let a = ed.affine(&ed.frames[i]);
            let (w, h) = ed.frames[i].pic.size();
            let c = a.apply([(w as f64 - 1.0) / 2.0, (h as f64 - 1.0) / 2.0]);
            assert!(geom::len(geom::sub(c, x)) < 2.0 * ed.frames[i].k * a.scale().max(1e-9), "{c:?} vs {x:?}");
        }
        // 10 frame pixels to the right move it by M (10, 0)
        let i = 3;
        let a0 = ed.affine(&ed.frames[i]).apply([0.0, 0.0]);
        ed.frames[i].off = [10.0, 0.0];
        let a1 = ed.affine(&ed.frames[i]).apply([0.0, 0.0]);
        let want = [ed.m[0] * 10.0, ed.m[2] * 10.0];
        assert!(geom::len(geom::sub(geom::sub(a1, a0), want)) < 1e-9);
        // and the stage displacement comes back as those pixels
        let px = ed.stage_to_px(None, want);
        assert!((px[0] - 10.0).abs() < 1e-9 && px[1].abs() < 1e-9);
    }
}
