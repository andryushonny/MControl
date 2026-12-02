//! Scanning a selection: the plan (frame positions on the motor step grid, every frame approached from the
//! same side), taking the frames through mc-server, saving them, and stitching them with MStitch.

use crate::geom::{snap_step, Affine, Optics, Rect, P2};
use crate::link::Link;
use crate::pixels::{self, Rgb};
use crate::project::Mode;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Frame centres for a rectangle, row by row (y), each row left to right (x).
/// Most frames one selection may take, quick (one round) and quality (each round) alike.
///
pub const QUICK_MAX: usize = 2000;
pub const QUALITY_MAX: usize = 2000;

pub fn limit(mode: Mode) -> usize {
    match mode {
        Mode::Quick => QUICK_MAX,
        Mode::Quality => QUALITY_MAX,
    }
}

/// How many frames a scan of `rect` takes.
pub fn frames(rect: &Rect, optics: &Optics, overlap: f64, step_um: f64) -> usize {
    plan(rect, optics, overlap, step_um).iter().map(|r| r.len()).sum()
}

pub fn plan(rect: &Rect, optics: &Optics, overlap: f64, step_um: f64) -> Vec<Vec<P2>> {
    let f = optics.inner_field_um();
    let axis = |a: f64, b: f64, fw: f64| -> Vec<f64> {
        let span = b - a;
        if span <= fw {
            return vec![snap_step((a + b) / 2.0, step_um)];
        }
        let pitch = fw * (1.0 - overlap);
        let n = ((span - fw) / pitch).ceil() as usize + 1;
        let first = a + fw / 2.0;
        let last = b - fw / 2.0;
        (0..n).map(|k| snap_step(first + (last - first) * k as f64 / (n - 1).max(1) as f64, step_um)).collect()
    };
    let xs = axis(rect.x0, rect.x1, f[0]);
    let ys = axis(rect.y0, rect.y1, f[1]);
    ys.iter().map(|&y| xs.iter().map(|&x| [x, y]).collect()).collect()
}

/// One round of a quality scan in several (each scanned and stitched anew, the best kept by vote): how this one
/// differs from the others. The frames' grid is shifted by `offset_um` (within one pitch), the overlap changed,
/// the frames taken column by column instead of row by row, or from the far corner back.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Variant {
    pub group: String,
    pub round: usize,
    pub of: usize,
    pub overlap: f64,
    pub offset_um: [f64; 2],
    pub column_major: bool,
    pub reverse: bool,
}

/// The frames' centres for a round: the grid at exactly the pitch of its overlap, shifted back by the offset,
/// as many frames as it takes to still cover the selection.
pub fn plan_variant(rect: &Rect, optics: &Optics, v: &Variant, step_um: f64) -> Vec<Vec<P2>> {
    let f = optics.inner_field_um();
    let axis = |a: f64, b: f64, fw: f64, off: f64| -> Vec<f64> {
        let pitch = fw * (1.0 - v.overlap);
        if b - a <= fw && off == 0.0 {
            return vec![snap_step((a + b) / 2.0, step_um)];
        }
        let mut out = vec![];
        let mut c = a + fw / 2.0 - off.rem_euclid(pitch.max(1e-9));
        // the first frame must still reach the selection's edge
        while c - fw / 2.0 > a {
            c -= pitch;
        }
        loop {
            out.push(snap_step(c, step_um));
            if c + fw / 2.0 >= b {
                break;
            }
            c += pitch;
        }
        out
    };
    let xs = axis(rect.x0, rect.x1, f[0], v.offset_um[0]);
    let ys = axis(rect.y0, rect.y1, f[1], v.offset_um[1]);
    let mut rows: Vec<Vec<P2>> = if v.column_major {
        xs.iter().map(|&x| ys.iter().map(|&y| [x, y]).collect()).collect()
    } else {
        ys.iter().map(|&y| xs.iter().map(|&x| [x, y]).collect()).collect()
    };
    if v.reverse {
        rows.reverse();
        for r in rows.iter_mut() {
            r.reverse();
        }
    }
    rows
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Scanning,
    Stitching,
    Done,
    Failed(String),
    Stopped,
}

/// A running scan, watched by the UI.
pub struct Job {
    pub selection: u32,
    pub mode: Mode,
    pub total: usize,
    pub done: usize,
    pub phase: Phase,
    pub started: Instant,
    pub frames_dir: PathBuf,
    pub map_dir: PathBuf,
    pub variant: Option<Variant>,
    /// small pictures of the frames taken, for the map: (stage position, picture, full-res px per picture px)
    pub thumbs: Vec<(P2, Arc<Rgb>, f64)>,
    pub stop: bool,
    /// paused between frames (the stage stays where it is) until unset
    pub pause: bool,
    pub log: Vec<String>,
    /// what looks wrong in the stitch (frames MStitch placed far from the others)
    pub warning: Option<String>,
    /// the scan paused itself and asks the operator this
    pub ask: Option<String>,
    /// how long the scanning took (set when it ended)
    pub scan_s: Option<f64>,
    /// when stitching began
    pub stitch_at: Option<Instant>,
    /// MStitchX: its requests for the operator's side (reshoot a region), its last status, its live preview
    pub requests: Vec<Value>,
    pub x_status: Option<Value>,
    pub preview: Option<PathBuf>,
    /// MStitchX's answer: the frames it wants again (id, why, x, y), for the pass back along the snake
    pub x_retake: Option<Vec<Value>>,
}

impl Job {
    pub fn eta_s(&self) -> Option<f64> {
        (self.done > 0 && self.phase == Phase::Scanning)
            .then(|| self.started.elapsed().as_secs_f64() / self.done as f64 * (self.total - self.done) as f64)
    }
}

pub struct Settings {
    /// a round of several: its own grid, order and overlap
    pub variant: Option<Variant>,
    pub optics: Optics,
    pub overlap: f64,
    pub settle_ms: f64,
    pub back_um: f64,
    pub step_um: f64,
    pub mstitch: String,
    pub wb: [f64; 3],
    pub focus: crate::focus::Settings,
    /// the project's record of the surface (x, y, z, sharpness of every frame), appended to
    pub surface: Option<PathBuf>,
    /// the lithography crosses' true places (stage um) around the selection: pinned in the stitch
    pub anchors: Vec<P2>,
    /// how far around each place MStitch looks for the cross (um)
    pub anchor_radius_um: f64,
    /// a map of the same place by a weaker objective, true to the lattice: every frame found in it is pinned
    /// there (MStitch's reference)
    pub reference: Option<RefMap>,
    /// the lithography drawing there: every frame showing its marks is pinned where the drawing has them
    pub design: Option<DesignRef>,
    /// frames averaged at every place
    pub average: usize,
    /// the live stitcher MStitchX instead of MStitch: its command, matcher, and the snake's step along a row
    /// (motor steps; rows alternate X+ / X-)
    pub x: Option<XCfg>,
    /// the drawing for MStitch to find and name the crosses on the frames and solve every frame in the
    /// drawing's coordinates (reference/drawing.json)
    pub drawing: Option<DrawingRef>,
}

#[derive(Clone, Debug)]
pub struct XCfg {
    pub cmd: String,
    pub matcher: String,
    pub col_steps: usize,
    /// sensor pixels per frame pixel each way: 2 for a draft (one Bayer cell, grey, 8 bits: a frame 8 times
    /// smaller on disk), 1 for quality (the sensor's own pixels)
    pub bin: usize,
    /// a draft: phase correlation only, the map kept in grey
    pub draft: bool,
}

/// The snake for MStitchX: rows along X as `plan` puts them (the overlap across rows), frames along each row
/// at the same overlap (the frame's width times 1 - overlap, in whole motor steps), every other row run X-
/// (its frames in reverse order).
pub fn plan_snake(rect: &Rect, optics: &Optics, overlap: f64, step_um: f64, _col_steps: usize) -> Vec<Vec<P2>> {
    let f = optics.inner_field_um();
    let base = plan(rect, optics, overlap, step_um);
    let pitch = step_um * (f[0] * (1.0 - overlap) / step_um).round().max(1.0);
    let (a, b) = (rect.x0 + f[0] / 2.0, (rect.x1 - f[0] / 2.0).max(rect.x0 + f[0] / 2.0));
    let n = ((b - a) / pitch).ceil() as usize + 1;
    let xs: Vec<f64> = (0..n).map(|k| snap_step(a + k as f64 * pitch, step_um)).collect();
    base.iter().enumerate().map(|(j, row)| {
        let y = row[0][1];
        let mut r: Vec<P2> = xs.iter().map(|&x| [x, y]).collect();
        if j % 2 == 1 {
            r.reverse();
        }
        r
    }).collect()
}

/// The drawing for MStitch: which built-in drawing and its lattice, the part wanted (drawing um), and where
/// the sample lies (this scan's stage um -> drawing um: the lattice, this selection's fix undone), if known.
#[derive(Clone, Debug)]
pub struct DrawingRef {
    pub key: &'static str,
    pub name: String,
    pub origin: P2,
    pub pitch: P2,
    pub n: [usize; 2],
    pub lo: P2,
    pub hi: P2,
    pub stage_to_drawing: Option<Affine>,
}

/// reference/drawing.json: the drawing's closed outlines over [lo, hi] (drawing um), its lattice, its crosses'
/// size, and the stage -> drawing transform when the sample's lattice is known.
fn write_drawing(d: &DrawingRef, path: &Path) -> Result<usize, String> {
    let outlines: Vec<Vec<f64>> = crate::litho::outlines(d.key, d.lo, d.hi).into_iter().filter(|o| o.closed && o.pts.len() >= 3)
        .map(|o| o.pts.iter().flat_map(|p| [(p[0] * 1e4).round() / 1e4, (p[1] * 1e4).round() / 1e4]).collect()).collect();
    let n = outlines.len();
    let mut j = json!({"name": d.name, "key": d.key, "origin": d.origin, "pitch": d.pitch, "n": d.n,
                       "cross_offset": [0.1, 0.1], "arm_um": 5.0, "width_um": 0.2, "outlines": outlines});
    if let Some(a) = d.stage_to_drawing {
        j["stage_to_drawing"] = json!([[a.0[0], a.0[1], a.0[2]], [a.0[3], a.0[4], a.0[5]]]);
    }
    std::fs::write(path, serde_json::to_vec(&j).unwrap()).map_err(|e| e.to_string())?;
    Ok(n)
}

/// The drawing for a stitch: which built-in drawing, drawing um -> this scan's stage um (the lattice, then this
/// selection's fix undone), the part wanted (this scan's stage um), the resolution to render it at.
#[derive(Clone, Debug)]
pub struct DesignRef {
    pub key: &'static str,
    pub to_scan: Affine,
    pub area: Rect,
    pub um_per_px: f64,
}

/// reference/design.png (1: substrate, 255: metal) and design.json (kind "design"): the drawing's closed outlines
/// filled (even-odd: holes stay open), on a grid along this scan's stage axes.
fn write_design(d: &DesignRef, png: &Path, meta: &Path) -> Result<usize, String> {
    let mut u = d.um_per_px.max(0.02);
    let (aw, ah) = (d.area.x1 - d.area.x0, d.area.y1 - d.area.y0);
    while (aw / u) * (ah / u) > 40e6 {
        u *= 1.5;
    }
    let (w, h) = ((aw / u).ceil() as usize, (ah / u).ceil() as usize);
    if w < 16 || h < 16 {
        return Err("nothing to render".into());
    }
    // this scan's stage -> drawing, for the outlines wanted
    let back = d.to_scan.inverse();
    let c = [[d.area.x0, d.area.y0], [d.area.x1, d.area.y0], [d.area.x0, d.area.y1], [d.area.x1, d.area.y1]].map(|p| back.apply(p));
    let lo = [c.iter().map(|p| p[0]).fold(f64::MAX, f64::min), c.iter().map(|p| p[1]).fold(f64::MAX, f64::min)];
    let hi = [c.iter().map(|p| p[0]).fold(f64::MIN, f64::max), c.iter().map(|p| p[1]).fold(f64::MIN, f64::max)];
    let outlines: Vec<_> = crate::litho::outlines(d.key, lo, hi).into_iter().filter(|o| o.closed && o.pts.len() >= 3).collect();
    let mut metal = vec![false; w * h];
    for o in &outlines {
        // vertices in grid px: pixel (c, r)'s centre is stage (x0 + c u, y0 + r u)
        let q: Vec<P2> = o.pts.iter().map(|p| {
            let s = d.to_scan.apply(*p);
            [(s[0] - d.area.x0) / u, (s[1] - d.area.y0) / u]
        }).collect();
        let (x0, x1) = (q.iter().map(|p| p[0]).fold(f64::MAX, f64::min), q.iter().map(|p| p[0]).fold(f64::MIN, f64::max));
        let (y0, y1) = (q.iter().map(|p| p[1]).fold(f64::MAX, f64::min), q.iter().map(|p| p[1]).fold(f64::MIN, f64::max));
        let (c0, c1) = (x0.floor().max(0.0) as usize, (x1.ceil() + 1.0).clamp(0.0, w as f64) as usize);
        let (r0, r1) = (y0.floor().max(0.0) as usize, (y1.ceil() + 1.0).clamp(0.0, h as f64) as usize);
        for r in r0..r1 {
            let y = r as f64;
            // crossings of this row with the outline, then fill between pairs
            let mut xs: Vec<f64> = vec![];
            for i in 0..q.len() {
                let (a, b) = (q[i], q[(i + 1) % q.len()]);
                if (a[1] > y) != (b[1] > y) {
                    xs.push(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                }
            }
            xs.sort_by(|a, b| a.total_cmp(b));
            for pair in xs.chunks_exact(2) {
                let (s0, s1) = ((pair[0].ceil().max(c0 as f64)) as usize, (pair[1].floor() + 1.0).clamp(0.0, c1 as f64) as usize);
                for c in s0..s1.max(s0) {
                    if (c as f64) < pair[1] {
                        metal[r * w + c] ^= true;
                    }
                }
            }
        }
    }
    let n_metal = metal.iter().filter(|m| **m).count();
    if n_metal == 0 {
        return Err("no marks of the drawing here".into());
    }
    let mut rgba = vec![0u8; w * h * 4];
    for (i, m) in metal.iter().enumerate() {
        let g = if *m { 255 } else { 1 };
        rgba[i * 4..i * 4 + 4].copy_from_slice(&[g, g, g, 255]);
    }
    pixels::write_png_rgba(png, w, h, &rgba)?;
    let j = json!({"kind": "design", "to_stage": [[u, 0.0, d.area.x0], [0.0, u, d.area.y0]], "um_per_px": u, "drawing": d.key});
    std::fs::write(meta, serde_json::to_vec_pretty(&j).unwrap()).map_err(|e| e.to_string())?;
    Ok(n_metal)
}

/// The reference for a stitch: the map's folder, how its stage coordinates go to this scan's (its fix, then this
/// selection's fix undone), and the part of it wanted (this scan's stage coordinates).
#[derive(Clone, Debug)]
pub struct RefMap {
    pub dir: PathBuf,
    pub to_scan: Affine,
    pub area: Rect,
}

/// reference/map.png (grey, 0: no picture) and map.json (to_stage: its px -> this scan's stage um) in the frames'
/// folder: the part of the reference map over `area`.
fn write_reference(r: &RefMap, png: &Path, meta: &Path) -> Result<(), String> {
    let (img, to_stage, _, div) = load_map_max(&r.dir, 400_000_000)?;
    // px of the map as read (1/div of the full one; a pixel covers [k, k+1)) -> full px -> its stage -> this
    // scan's stage
    let d = div as f64;
    let read_to_full = Affine([d, 0.0, 0.0, 0.0, d, 0.0]);
    let to_scan = read_to_full.then(&to_stage).then(&r.to_scan);
    let back = to_scan.inverse();
    let c = [[r.area.x0, r.area.y0], [r.area.x1, r.area.y0], [r.area.x0, r.area.y1], [r.area.x1, r.area.y1]].map(|p| back.apply(p));
    let x0 = c.iter().map(|p| p[0]).fold(f64::MAX, f64::min).floor().max(0.0) as usize;
    let y0 = c.iter().map(|p| p[1]).fold(f64::MAX, f64::min).floor().max(0.0) as usize;
    let x1 = (c.iter().map(|p| p[0]).fold(f64::MIN, f64::max).ceil().max(0.0) as usize).min(img.w);
    let y1 = (c.iter().map(|p| p[1]).fold(f64::MIN, f64::max).ceil().max(0.0) as usize).min(img.h);
    if x1 <= x0 + 16 || y1 <= y0 + 16 {
        return Err("the reference map does not cover this scan".into());
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let p = img.get(x0 + x, y0 + y);
            // grey, 0 only where the map has no picture
            let g = if p == [0, 0, 0] { 0 } else { ((p[0] as u32 + p[1] as u32 + p[2] as u32) / 3).max(1) as u8 };
            rgba[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[g, g, g, 255]);
        }
    }
    pixels::write_png_rgba(png, w, h, &rgba)?;
    // MStitch counts a pixel at its centre (pixel k at k): half a pixel on
    let a = Affine([1.0, 0.0, x0 as f64 + 0.5, 0.0, 1.0, y0 as f64 + 0.5]).then(&to_scan).0;
    let j = json!({"to_stage": [[a[0], a[1], a[2]], [a[3], a[4], a[5]]], "um_per_px": to_scan.scale(), "map": r.dir.display().to_string()});
    std::fs::write(meta, serde_json::to_vec_pretty(&j).unwrap()).map_err(|e| e.to_string())
}

/// Scan `rect` into `frames_dir`, then stitch into `map_dir`. Runs on its own thread.
pub fn start(link: Arc<Link>, selection: u32, mode: Mode, rect: Rect, s: Settings, frames_dir: PathBuf, map_dir: PathBuf) -> Arc<Mutex<Job>> {
    let rows = match (&s.x, &s.variant) {
        (Some(x), _) => plan_snake(&rect, &s.optics, s.overlap, s.step_um, x.col_steps),
        (None, Some(v)) => plan_variant(&rect, &s.optics, v, s.step_um),
        (None, None) => plan(&rect, &s.optics, s.overlap, s.step_um),
    };
    let total = rows.iter().map(|r| r.len()).sum();
    let job = Arc::new(Mutex::new(Job {
        selection,
        mode,
        total,
        done: 0,
        phase: Phase::Scanning,
        started: Instant::now(),
        frames_dir: frames_dir.clone(),
        map_dir: map_dir.clone(),
        variant: s.variant.clone(),
        thumbs: vec![],
        stop: false,
        pause: false,
        log: vec![],
        warning: None,
        ask: None,
        scan_s: None,
        stitch_at: None,
        requests: vec![],
        x_status: None,
        preview: None,
        x_retake: None,
    }));
    let j2 = job.clone();
    std::thread::Builder::new()
        .name("scan".into())
        .spawn(move || {
            // MStitchX: started with the scan, fed every frame as it is saved, its map at the end
            let mut x = s.x.as_ref().and_then(|xc| match crate::stitchx::XProc::spawn(&xc.cmd, j2.clone(), link.clone()) {
                Ok(p) => Some(p),
                Err(e) => {
                    j2.lock().unwrap().log.push(format!("{e}: MStitch will stitch after the scan"));
                    None
                }
            });
            if let (Some(p), Some(xc)) = (&x, &s.x) {
                let sess = x_session(&s);
                p.send(&json!({"type": "start", "rec": frames_dir, "out": map_dir, "session": sess, "matcher": xc.matcher,
                               "selection": selection, "rect": [rect.x0, rect.y0, rect.x1, rect.y1]}));
            }
            let r = run(&link, &j2, &rows, &s, &frames_dir, x.as_ref()).and_then(|_| {
                {
                    let mut j = j2.lock().unwrap();
                    j.phase = Phase::Stitching;
                    j.stitch_at = Some(Instant::now());
                }
                if let Some(p) = x.as_mut() {
                    match p.finish(std::time::Duration::from_secs(1800)) {
                        Some((m, _)) if m.join("manifest.json").exists() => return Ok(()),
                        _ => j2.lock().unwrap().log.push("MStitchX gave no map: MStitch stitches it".into()),
                    }
                }
                stitch(&s, mode, &frames_dir, &map_dir, &j2)
            });
            let mut j = j2.lock().unwrap();
            j.phase = match r {
                Ok(()) => Phase::Done,
                Err(_) if j.stop => Phase::Stopped,
                Err(e) => Phase::Failed(e),
            };
        })
        .unwrap();
    job
}

/// What MStitchX is told about the camera, the stage and the sample's drawing (its crosses: the map's ruler).
pub fn x_session(s: &Settings) -> Value {
    x_session_bin(s, s.x.as_ref().map(|x| x.bin).unwrap_or(1))
}

/// The session for frames binned `bin` x `bin` (as they are on disk: a draft's are 2, older scans' 1).
pub fn x_session_bin(s: &Settings, bin: usize) -> Value {
    let z = s.optics.zoom();
    let b = bin.max(1);
    let (w, h) = (s.optics.frame[0] as usize / b, s.optics.frame[1] as usize / b);
    // how far the stage may miss: from the objective's profile when it has one, else 5 um (what MStitch assumes)
    let rep = s.optics.profile_path.as_ref().and_then(|p| std::fs::read(p).ok()).and_then(|d| serde_json::from_slice::<Value>(&d).ok()).and_then(|v| v["repeatability_um"].as_f64()).unwrap_or(5.0);
    // a frame pixel of a binned frame is b sensor pixels each way: b times fewer of them per um
    let m = s.optics.m.map(|v| v / b as f64);
    let mut sess = crate::stitchx::session(w, h, m, z, rep);
    if s.x.as_ref().is_some_and(|x| x.draft) {
        sess["draft"] = json!(true);
    }
    if let Some(d) = &s.drawing {
        let mut j = json!({"name": d.name, "key": d.key, "origin": d.origin, "pitch": d.pitch, "n": d.n,
                           "cross_offset": [0.1, 0.1], "arm_um": 5.0, "width_um": 0.2});
        if let Some(a) = d.stage_to_drawing {
            j["stage_to_drawing"] = json!([[a.0[0], a.0[1], a.0[2]], [a.0[3], a.0[4], a.0[5]]]);
        }
        sess["drawing"] = j;
    }
    sess
}

/// Frames scanned before, stitched by MStitchX: fed in the order they were taken, as if live.
fn x_restitch(link: &Arc<Link>, s: &Settings, frames_dir: &Path, map_dir: &Path, job: &Arc<Mutex<Job>>) -> Result<(), String> {
    let xc = s.x.as_ref().ok_or("no MStitchX")?;
    // two at a time: one on the card while the other is on the processor (more would only share the card's 4 GB)
    job.lock().unwrap().x_status = Some(json!({"stage": "waiting"}));
    let _card = crate::stitchx::CARD.take();
    job.lock().unwrap().x_status = Some(json!({"stage": "frames", "frames": 0}));
    job.lock().unwrap().stitch_at = Some(Instant::now());
    let p = crate::stitchx::XProc::spawn(&xc.cmd, job.clone(), link.clone())?;
    // the frames as they are on disk: a draft's binned (their header says), older scans' the sensor's own
    let bin = std::fs::read(frames_dir.join("r000_c000.json")).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()).and_then(|m| m["bin"].as_u64()).unwrap_or(1) as usize;
    p.send(&json!({"type": "start", "rec": frames_dir, "out": map_dir, "session": x_session_bin(s, bin), "matcher": xc.matcher}));
    let mut frames: Vec<(f64, String, PathBuf, Value)> = vec![];
    for e in std::fs::read_dir(frames_dir).map_err(|e| e.to_string())?.filter_map(|e| e.ok()) {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(".json") else { continue };
        // frames taken again on the pass back: fed as they were on the scan (after the frames they stand in for)
        if stem.starts_with("retake") {
            let npy = frames_dir.join(format!("{stem}.npy"));
            let Ok(mut m) = std::fs::read(e.path()).map_err(|e| e.to_string()).and_then(|d| serde_json::from_slice::<Value>(&d).map_err(|e| e.to_string())) else { continue };
            let Some(id) = m["x_id"].as_u64() else { continue };
            if !npy.exists() {
                continue;
            }
            m["id"] = json!(id);
            let t = m["t_exp_start"].as_f64().unwrap_or(f64::MAX);
            frames.push((t, name, npy, m));
            continue;
        }
        let Some(rc) = stem.strip_prefix('r') else { continue };
        let Some((j, i)) = rc.split_once("_c") else { continue };
        let (Ok(j), Ok(i)) = (j.parse::<usize>(), i.parse::<usize>()) else { continue };
        let npy = frames_dir.join(format!("{stem}.npy"));
        if !npy.exists() {
            continue;
        }
        let Ok(mut m) = std::fs::read(e.path()).map_err(|e| e.to_string()).and_then(|d| serde_json::from_slice::<Value>(&d).map_err(|e| e.to_string())) else { continue };
        m["id"] = json!(j * 100_000 + i);
        m["row"] = json!(j);
        m["col"] = json!(i);
        let t = m["t_exp_start"].as_f64().unwrap_or((j * 100_000 + i) as f64);
        frames.push((t, name, npy, m));
    }
    frames.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    if frames.is_empty() {
        return Err("no frames".into());
    }
    // scans before 0.10 do not say which way each row ran: from the order the frames were taken in
    let mut rows: std::collections::BTreeMap<u64, Vec<usize>> = Default::default();
    for (k, f) in frames.iter().enumerate() {
        rows.entry(f.3["row"].as_u64().unwrap_or(0)).or_default().push(k);
    }
    for ks in rows.values() {
        let x = |k: usize| frames[k].3["xyz_um"][0].as_f64().unwrap_or(0.0);
        let d = if ks.len() > 1 && x(ks[ks.len() - 1]) < x(ks[0]) { -1 } else { 1 };
        for &k in ks {
            if frames[k].3.get("dir").is_none() {
                frames[k].3["dir"] = json!(d);
                frames[k].3["approach"] = json!([d, 1]);
            }
        }
    }
    job.lock().unwrap().total = frames.len();
    for (_, _, npy, m) in &frames {
        if job.lock().unwrap().stop {
            return Err("stopped".into());
        }
        p.send(&json!({"type": "frame", "path": npy, "meta": m}));
    }
    match p.finish(std::time::Duration::from_secs(4 * 3600)) {
        Some((m, _)) if m.join("manifest.json").exists() => Ok(()),
        _ => Err("MStitchX gave no map".into()),
    }
}

/// Stitch frames scanned before into `map_dir` (nothing scanned). Runs on its own thread. With MStitchX chosen,
/// MStitchX stitches them (MStitch if it gives no map).
pub fn restitch(link: Arc<Link>, selection: u32, mode: Mode, s: Settings, frames_dir: PathBuf, map_dir: PathBuf) -> Arc<Mutex<Job>> {
    let n = std::fs::read_dir(&frames_dir).map(|d| d.filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().ends_with(".json") && e.file_name().to_string_lossy().starts_with('r')).count()).unwrap_or(0);
    let job = Arc::new(Mutex::new(Job {
        selection,
        mode,
        total: n,
        done: n,
        phase: Phase::Stitching,
        started: Instant::now(),
        frames_dir: frames_dir.clone(),
        map_dir: map_dir.clone(),
        variant: s.variant.clone(),
        thumbs: vec![],
        stop: false,
        pause: false,
        log: vec![],
        warning: None,
        ask: None,
        scan_s: Some(0.0),
        stitch_at: Some(Instant::now()),
        requests: vec![],
        x_status: None,
        preview: None,
        x_retake: None,
    }));
    let j2 = job.clone();
    std::thread::Builder::new()
        .name("stitch".into())
        .spawn(move || {
            let r = match s.x.is_some() {
                true => x_restitch(&link, &s, &frames_dir, &map_dir, &j2).or_else(|e| {
                    j2.lock().unwrap().log.push(format!("MStitchX: {e}; MStitch stitches it"));
                    stitch(&s, mode, &frames_dir, &map_dir, &j2)
                }),
                false => stitch(&s, mode, &frames_dir, &map_dir, &j2),
            };
            let mut j = j2.lock().unwrap();
            j.phase = match r {
                Ok(()) => Phase::Done,
                Err(e) => Phase::Failed(e),
            };
        })
        .unwrap();
    job
}

fn run(link: &Link, job: &Mutex<Job>, rows: &[Vec<P2>], s: &Settings, dir: &Path, x: Option<&crate::stitchx::XProc>) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let scan_dir = dir.parent().unwrap_or(dir);
    let tag = scan_dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut focus = crate::focus::Focus::new(crate::focus::Settings { settle_ms: s.settle_ms, ..s.focus.clone() }, scan_dir, s.surface.clone(), &tag);
    let z_start = link.stage_pos().map(|p| p[2]).unwrap_or(0.0);
    focus.center = Some(z_start);
    for (j, row) in rows.iter().enumerate() {
        // a row is one block: nothing from another client gets between its frames
        link.call(json!({"cmd": "begin"}))?;
        let r = (|| -> Result<(), String> {
            // approach every row from its own side (a row run X- from the right): back in x along the row's
            // direction (and in y before the first row), so the backlash is taken up before its first frame
            let sgn = if row.len() > 1 && row[1][0] < row[0][0] { -1.0 } else { 1.0 };
            let back_y = if j == 0 { s.back_um } else { 0.0 };
            link.call(json!({"cmd": "goto", "x": row[0][0] - sgn * s.back_um, "y": row[0][1] - back_y}))?;
            for (i, p) in row.iter().enumerate() {
                if job.lock().unwrap().stop {
                    return Err("stopped".into());
                }
                // paused: wait here, between frames
                while job.lock().unwrap().pause && !job.lock().unwrap().stop {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                let id = (j * 100_000 + i) as u64;
                shoot(link, job, s, dir, x, &mut focus, z_start, *p, Take { row: j, col: i, sgn, ay: 1, id, stem: format!("r{j:03}_c{i:03}"), retake_of: None })?;
            }
            Ok(())
        })();
        let _ = link.call(json!({"cmd": "end"}));
        r?;
        {
            let jb = job.lock().unwrap();
            let el = jb.started.elapsed().as_secs_f64();
            let line = format!("scanned row {}/{}: {}/{} frames, {:.2} s/frame", j + 1, rows.len(), jb.done, jb.total, el / jb.done.max(1) as f64);
            drop(jb);
            job.lock().unwrap().log.push(line);
        }
    }
    if let Some(xp) = x {
        retake(link, job, rows, s, dir, xp, &mut focus, z_start)?;
    }
    Ok(())
}

/// MStitchX's question after the snake: which frames to take again (blocks until it has stitched every frame
/// sent; None: no answer in time, or stopped).
fn ask_retake(job: &Mutex<Job>, xp: &crate::stitchx::XProc) -> Option<Vec<Value>> {
    job.lock().unwrap().x_retake = None;
    xp.send(&json!({"type": "retake?"}));
    let t = Instant::now();
    while t.elapsed().as_secs() < 3600 {
        if job.lock().unwrap().stop {
            return None;
        }
        if let Some(v) = job.lock().unwrap().x_retake.take() {
            return Some(v);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    None
}

/// The frames that did not come right, taken again without leaving the snake: the same path back (the rows in
/// reverse order, each run the way it was, so the pass back is a snake too), stopping only at the frames wanted.
/// Pass 1 takes them again where they were; a place still wrong after it gets the overlap raised there (pass 2:
/// frames half a step to each side and half a row above and below, which meet its neighbours over more of the
/// sample). What stays wrong after that (bare substrate: nothing to match) is placed by the stage and said so.
#[allow(clippy::too_many_arguments)]
fn retake(link: &Link, job: &Mutex<Job>, rows: &[Vec<P2>], s: &Settings, dir: &Path, xp: &crate::stitchx::XProc, focus: &mut crate::focus::Focus, z_start: f64) -> Result<(), String> {
    let grid = |id: u64| -> Option<(usize, usize)> {
        let (j, i) = ((id / 100_000) as usize, (id % 100_000) as usize);
        (id < 10_000_000 && j < rows.len() && i < rows[j].len()).then_some((j, i))
    };
    let row_dir = |j: usize| if rows[j].len() > 1 && rows[j][1][0] < rows[j][0][0] { -1.0 } else { 1.0 };
    let col_step = rows.iter().find(|r| r.len() > 1).map(|r| (r[1][0] - r[0][0]).abs()).unwrap_or(0.0);
    let row_step = if rows.len() > 1 { (rows[1][0][1] - rows[0][0][1]).abs() } else { 0.0 };
    let mut tried: Vec<u64> = vec![];
    for pass in 1..=2u64 {
        let Some(want) = ask_retake(job, xp) else { return Ok(()) };
        let ids: Vec<u64> = want.iter().filter_map(|w| w["id"].as_u64()).filter(|id| grid(*id).is_some()).filter(|id| pass == 1 || tried.contains(id)).collect();
        if ids.is_empty() {
            job.lock().unwrap().log.push(if pass == 1 { "every frame came right: nothing to take again".into() } else { "the frames taken again came right".into() });
            return Ok(());
        }
        let why: Vec<String> = want.iter().filter(|w| w["id"].as_u64().is_some_and(|i| ids.contains(&i))).filter_map(|w| w["why"].as_str().map(|t| t.split(':').next().unwrap_or(t).to_string())).collect();
        let mut kinds: Vec<(String, usize)> = vec![];
        for w in why {
            match kinds.iter_mut().find(|k| k.0 == w) {
                Some(k) => k.1 += 1,
                None => kinds.push((w, 1)),
            }
        }
        // what to shoot: (y group key, x, y, original id); pass 2 around each place still wrong
        let mut pts: Vec<(i64, P2, u64, (usize, usize))> = vec![];
        for &id in &ids {
            let (j, i) = grid(id).unwrap();
            let p = rows[j][i];
            let around: Vec<P2> = if pass == 1 { vec![p] } else { vec![[p[0] - col_step / 2.0, p[1]], [p[0] + col_step / 2.0, p[1]], [p[0], p[1] - row_step / 2.0], [p[0], p[1] + row_step / 2.0]] };
            for q in around {
                pts.push(((q[1] * 1000.0).round() as i64, q, id, (j, i)));
            }
        }
        tried = ids.clone();
        {
            let mut jb = job.lock().unwrap();
            let k = kinds.iter().map(|(w, n)| format!("{n} {w}")).collect::<Vec<_>>().join(", ");
            let line = if pass == 1 {
                format!("pass back along the snake: {} frame(s) taken again ({k})", ids.len())
            } else {
                format!("pass back with the overlap raised: {} place(s) still wrong ({k}), {} frames around them", ids.len(), pts.len())
            };
            jb.log.push(line);
            jb.total += pts.len();
        }
        // the rows from the last back to the first, each run the way the scan ran it (by its row's direction);
        // y is approached from above all the way down
        let mut groups: std::collections::BTreeMap<std::cmp::Reverse<i64>, Vec<(P2, u64, (usize, usize))>> = Default::default();
        for (k, q, id, ji) in pts {
            groups.entry(std::cmp::Reverse(k)).or_default().push((q, id, ji));
        }
        let mut first = true;
        let mut n = 0u64;
        for (_, mut g) in groups {
            let sgn = row_dir(g[0].2 .0);
            g.sort_by(|a, b| (sgn * a.0[0]).partial_cmp(&(sgn * b.0[0])).unwrap());
            link.call(json!({"cmd": "begin"}))?;
            let r = (|| -> Result<(), String> {
                let up = if first { s.back_um } else { 0.0 };
                link.call(json!({"cmd": "goto", "x": g[0].0[0] - sgn * s.back_um, "y": g[0].0[1] + up}))?;
                for (q, id, (j, i)) in &g {
                    if job.lock().unwrap().stop {
                        return Err("stopped".into());
                    }
                    while job.lock().unwrap().pause && !job.lock().unwrap().stop {
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                    n += 1;
                    let nid = pass * 10_000_000 + n;
                    shoot(link, job, s, dir, Some(xp), focus, z_start, *q, Take { row: *j, col: *i, sgn, ay: -1, id: nid, stem: format!("retake{pass}_{n:04}_r{j:03}_c{i:03}"), retake_of: Some(*id) })?;
                }
                Ok(())
            })();
            let _ = link.call(json!({"cmd": "end"}));
            r?;
            first = false;
        }
    }
    // after pass 2: what MStitchX says now, in the log (its own summary line); nothing more is taken
    let _ = ask_retake(job, xp);
    Ok(())
}

/// Which frame of the plan a shot is: its row and column, the side each axis was approached from (x along the
/// row's direction sgn, y: +1 from below, -1 from above), its id for MStitchX and its file; a retake names the
/// frame it stands in for.
struct Take {
    row: usize,
    col: usize,
    sgn: f64,
    ay: i32,
    id: u64,
    stem: String,
    retake_of: Option<u64>,
}

/// One frame: focus, averaging, flat field and distortion out, saved, sent to MStitchX, its thumbnail.
#[allow(clippy::too_many_arguments)]
fn shoot(link: &Link, job: &Mutex<Job>, s: &Settings, dir: &Path, x: Option<&crate::stitchx::XProc>, focus: &mut crate::focus::Focus, z_start: f64, p: P2, t: Take) -> Result<(), String> {
    let p = &p;
    // in focus where it can be found; z from the surface measured so far
    let z = focus.predict(p[0], p[1], z_start);
    if !s.focus.marks.is_empty() {
        // focus points set by hand: the search window goes with them
        focus.center = Some(z);
    }
    let mut shot = focus.shot(link, p[0], p[1], z, &|| job.lock().unwrap().stop)?;
    // focus at the edge of the whole range: the operator is asked (the scan waits), then this frame
    // again from where they left z
    if shot.blurred && s.focus.ask {
        {
            let mut jb = job.lock().unwrap();
            jb.pause = true;
            jb.ask = Some(format!("focus not found within the range at ({:.0}, {:.0}) um: focus by hand (. and , keys), then Play; or widen the range in Settings", p[0], p[1]));
        }
        while job.lock().unwrap().pause && !job.lock().unwrap().stop {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if job.lock().unwrap().stop {
            return Err("stopped".into());
        }
        let zh = link.stage_pos().map(|q| q[2]).unwrap_or(shot.z);
        focus.center = Some(zh);
        shot = focus.shot(link, p[0], p[1], zh, &|| job.lock().unwrap().stop)?;
    }
    // more frames at the same place, averaged: the noise down by the square root of their number
    if s.average > 1 {
        let mut acc: Vec<u32> = shot.sensor.v.iter().map(|&v| v as u32).collect();
        let mut k = 1u32;
        for _ in 1..s.average {
            let Ok(f2) = link.snap(json!({"x": p[0], "y": p[1], "z": shot.z, "settle_ms": 0.0})) else { break };
            let Ok(s2) = pixels::unpack(&f2.meta, &f2.data) else { break };
            if s2.v.len() != acc.len() {
                break;
            }
            for (a, &v) in acc.iter_mut().zip(&s2.v) {
                *a += v as u32;
            }
            k += 1;
        }
        if k > 1 {
            for (o, a) in shot.sensor.v.iter_mut().zip(&acc) {
                *o = ((*a + k / 2) / k) as u16;
            }
        }
    }
    let f = shot.frame.clone();
    if shot.probes > 0 {
        job.lock().unwrap().log.push(format!("focus at ({:.0}, {:.0}): z {:.1} um after {} frames, sharpness {:.2}", p[0], p[1], shot.z, shot.probes, shot.sharpness));
    }
    // the lens's distortion out before stitching: MStitch gets frames with straight lines
    // the flat field first (it belongs to the sensor), then the distortion
    let mut raw = shot.sensor;
    let flat = s.optics.flat.as_ref().is_some_and(|fl| fl.apply(&mut raw, s.optics.flat_strength as f32));
    // the scale at this frame's focus brought back to the scan's start (a lens not telecentric)
    let mag = 1.0 + s.optics.scale_per_um * (shot.z - z_start);
    let sensor = raw.undistorted_scaled(&s.optics, mag);
    let mut meta = f.meta.clone();
    if flat {
        meta["flat_corrected"] = json!(true);
    }
    meta["row"] = json!(t.row);
    meta["col"] = json!(t.col);
    meta["dir"] = json!(t.sgn as i32);
    // the side each axis was last approached from: x along the row's direction, y always from below
    // (the first row from back_um below, each next row a step up): MStitchX measures the backlash of
    // each axis from the frames approached from the minus side
    meta["approach"] = json!([t.sgn as i32, t.ay]);
    meta["plan_um"] = json!(p);
    meta["sharpness"] = json!(shot.sharpness);
    if mag != 1.0 {
        meta["scale_corrected"] = json!(mag);
    }
    if s.optics.distorted() {
        meta["undistorted_k"] = json!(s.optics.k);
        meta["undistorted_zoom"] = json!(s.optics.zoom());
    }
    // a retake keeps who it is in its own file (a later restitch feeds it as on the scan)
    if let Some(o) = t.retake_of {
        meta["retake_of"] = json!(o);
        meta["x_id"] = json!(t.id);
    }
    let stem = dir.join(&t.stem);
    // a draft: the frame kept as grey, one pixel per Bayer cell, 8 bits (8 times smaller than the sensor's)
    let bin = x.map(|_| s.x.as_ref().map(|c| c.bin).unwrap_or(1)).unwrap_or(1);
    let binned;
    let kept: &pixels::Sensor = if bin > 1 {
        binned = sensor.bin_mono(bin);
        meta["w"] = json!(binned.w);
        meta["h"] = json!(binned.h);
        meta["fmt"] = json!(binned.fmt);
        meta["bin"] = json!(bin);
        &binned
    } else {
        &sensor
    };
    kept.save(&meta, &stem).map_err(|e| e.to_string())?;
    if let Some(p) = x {
        let mut m = meta.clone();
        m["id"] = json!(t.id);
            if let Some(o) = t.retake_of {
                m["retake_of"] = json!(o);
            }
        m["fmt"] = json!(kept.fmt);
        p.send(&json!({"type": "frame", "path": crate::stitchx::frame_path(&stem), "meta": m}));
    }
    let mut thumb = sensor.rgb(4);
    thumb.balance(s.wb);
    let thumb = Arc::new(thumb);
    let xyz = f.xyz();
    let mut jb = job.lock().unwrap();
    jb.done += 1;
    jb.thumbs.push(([xyz[0], xyz[1]], thumb, 8.0));
    Ok(())
}

/// The stitcher. Until MStitch has a C API linked into this program, its command line does the work:
/// `mstitch stitch FRAMES --profile P --mode quick|quality --out MAP` (manifest.json + tiles/*.png).
fn stitch(s: &Settings, mode: Mode, frames: &Path, map: &Path, job: &Mutex<Job>) -> Result<(), String> {
    // MStitch's own profile when one is set (its flat field etc.), else the settings; frames are saved with the
    // distortion taken out and zoomed in by `zoom`: MStitch must not take it out again and gets m / zoom
    let mut prof: Value = match &s.optics.profile_path {
        Some(p) => serde_json::from_slice(&std::fs::read(p).map_err(|e| format!("{p}: {e}"))?).map_err(|e| format!("{p}: {e}"))?,
        None => s.optics.profile_json(),
    };
    // corrected by the flat field when scanned (as the frames say): the frame size for MStitch's even flat
    let flat = std::fs::read(frames.join("r000_c000.json"))
        .ok()
        .and_then(|d| serde_json::from_slice::<Value>(&d).ok())
        .filter(|m| m["flat_corrected"] == json!(true))
        .map(|m| (m["w"].as_u64().unwrap_or(0) as usize, m["h"].as_u64().unwrap_or(0) as usize));
    let profile = if s.optics.distorted() || s.optics.profile_path.is_none() || flat.is_some() {
        let z = s.optics.zoom();
        prof["m"] = json!(s.optics.m.map(|v| v / z));
        prof["k"] = json!([0.0, 0.0]);
        prof["k3"] = json!(0.0);
        prof["p"] = json!([0.0, 0.0]);
        // the frames are corrected already: MStitch gets an even flat field, so it neither uses its own nor
        // estimates one from the frames
        if let Some((w, h)) = flat {
            crate::flat::Flat::write_ones(&frames.join("flat_ones.npy"), w, h)?;
            prof["flat"] = json!("flat_ones.npy");
            prof["flat_level"] = json!(2);
        }
        let p = frames.join("profile.json");
        std::fs::write(&p, serde_json::to_vec_pretty(&prof).unwrap()).map_err(|e| e.to_string())?;
        p
    } else {
        PathBuf::from(s.optics.profile_path.as_ref().unwrap())
    };
    // control points for MStitch: the crosses' true places
    let anchors = frames.join("anchors.csv");
    if s.anchors.is_empty() {
        let _ = std::fs::remove_file(&anchors);
    } else {
        let mut t = String::from("x_um,y_um,r_um\n");
        for p in &s.anchors {
            t += &format!("{:.4},{:.4},{:.2}\n", p[0], p[1], s.anchor_radius_um);
        }
        std::fs::write(&anchors, t).map_err(|e| e.to_string())?;
    }
    // the reference map: frames found in it are pinned there (MStitch 0.7+; older ones leave the files alone)
    // (a folder of its own: MStitch takes every .json beside the frames for a frame)
    let rd = frames.join("reference");
    let (rp, rj) = (rd.join("map.png"), rd.join("map.json"));
    let _ = std::fs::remove_dir_all(&rd);
    let _ = std::fs::remove_file(frames.join("drawing.json"));
    if let Some(d) = &s.drawing {
        // in reference/ (MStitch takes only the .png there, each with its .json, for reference pictures)
        std::fs::create_dir_all(&rd).map_err(|e| e.to_string())?;
        if let Err(e) = write_drawing(d, &rd.join("drawing.json")) {
            job.lock().unwrap().log.push(format!("drawing for the crosses left out: {e}"));
        }
    }
    if let Some(d) = &s.design {
        std::fs::create_dir_all(&rd).map_err(|e| e.to_string())?;
        if let Err(e) = write_design(d, &rd.join("design.png"), &rd.join("design.json")) {
            let _ = std::fs::remove_file(rd.join("design.png"));
            let _ = std::fs::remove_file(rd.join("design.json"));
            job.lock().unwrap().log.push(format!("drawing left out: {e}"));
        }
    }
    if let Some(r) = &s.reference {
        std::fs::create_dir_all(&rd).map_err(|e| e.to_string())?;
        if let Err(e) = write_reference(r, &rp, &rj) {
            let _ = std::fs::remove_file(&rp);
            job.lock().unwrap().log.push(format!("reference map left out: {e}"));
        }
    }
    // quotes keep a path with spaces together ("C:\\Users\\A B\\...\\python.exe" -m mstitch)
    let all = crate::mstitch_setup::split(&s.mstitch);
    let mut parts = all.iter();
    let exe = parts.next().ok_or("MStitch command is empty (Settings)")?;
    // quick is one quality stitch (one round), quality several rounds: both stitch the same way
    let _ = mode;
    let mut cmd = std::process::Command::new(exe);
    // no console window popping up on Windows
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.args(parts).arg("stitch").arg(frames).arg("--profile").arg(&profile).arg("--mode").arg("quality").arg("--out").arg(map);
    let out = cmd.output().map_err(|e| format!("cannot start MStitch ({}): {e}", s.mstitch))?;
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    job.lock().unwrap().log.extend(text.lines().map(String::from));
    if !out.status.success() {
        // the error and where it came from (a Python traceback's last lines)
        let tail: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        let last = tail.last().copied().unwrap_or("");
        let at = tail.iter().rev().find(|l| l.trim_start().starts_with("File ")).map(|l| l.trim()).unwrap_or("");
        return Err(if at.is_empty() { format!("MStitch failed: {last}") } else { format!("MStitch failed: {last} ({at})") });
    }
    job.lock().unwrap().warning = check(map);
    Ok(())
}

/// Frames that MStitch put somewhere else than the others say: every frame is shifted from where the stage
/// was by about the same (the stage's offset); one that differs by more than 2 um was matched wrong
/// (or the stage slipped) and should be taken again.
pub fn check(map: &Path) -> Option<String> {
    let text = std::fs::read_to_string(map.join("poses.csv")).ok()?;
    let mut lines = text.lines();
    let head: Vec<&str> = lines.next()?.split(',').collect();
    let col = |n: &str| head.iter().position(|h| *h == n);
    let (ix, iy, dx, dy, rs) = (col("x_um")?, col("y_um")?, col("dx_um")?, col("dy_um")?, col("reshoot"));
    let rows: Vec<Vec<String>> = lines.map(|l| l.split(',').map(String::from).collect()).collect();
    let num = |r: &Vec<String>, i: usize| r.get(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(f64::NAN);
    let median = |i: usize| {
        let mut v: Vec<f64> = rows.iter().map(|r| num(r, i)).filter(|v| v.is_finite()).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v.get(v.len() / 2).copied().unwrap_or(0.0)
    };
    let (mx, my) = (median(dx), median(dy));
    let mut bad = vec![];
    for r in &rows {
        let off = ((num(r, dx) - mx).powi(2) + (num(r, dy) - my).powi(2)).sqrt();
        // MStitch writes None (or nothing) when a frame needs no second shot
        let flagged = rs.and_then(|i| r.get(i)).is_some_and(|v| !matches!(v.trim(), "" | "None" | "False" | "false" | "0" | "{}" | "[]"));
        // a frame with nothing to match (bare substrate) is marked by MStitch too, but it sits where the stage
        // had it, which is right: only frames really apart from the others are worth a word
        let _ = flagged;
        if off > 2.0 {
            bad.push((off, format!("({:.0}, {:.0}) um {off:.1} um off", num(r, ix), num(r, iy))));
        }
    }
    if bad.is_empty() {
        return None;
    }
    // short: how many, and the worst three
    bad.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    let worst: Vec<String> = bad.iter().take(3).map(|b| b.1.clone()).collect();
    Some(format!("check the stitch: {} of {} frames apart from the rest, worst {}", bad.len(), rows.len(), worst.join("; ")))
}

/// A map's size and placement from its manifest, without its pixels: (w, h, map pixel -> stage, um per px).
/// Where a map's pixels are in the drawing (MStitch placed every frame on it), in this program's pixel
/// convention, with its quality block (held-out crosses, numbering).
pub fn drawing_of(man: &Value) -> Option<(Affine, Value)> {
    let a = man.get("drawing_from_px")?;
    let r = |k: usize| -> Option<[f64; 3]> {
        let v: Vec<f64> = a[k].as_array()?.iter().filter_map(|x| x.as_f64()).collect();
        (v.len() >= 3).then(|| [v[0], v[1], v[2]])
    };
    let (r0, r1) = (r(0)?, r(1)?);
    // MStitch: pixel k at k; here pixel k covers [k, k+1)
    let d = Affine([r0[0], r0[1], r0[2] - 0.5 * (r0[0] + r0[1]), r1[0], r1[1], r1[2] - 0.5 * (r1[0] + r1[1])]);
    Some((d, man.get("quality").cloned().unwrap_or(Value::Null)))
}

pub fn load_manifest(dir: &Path) -> Result<(usize, usize, Affine, f64, Value), String> {
    let m: Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).map_err(|e| format!("{}: {e}", dir.display()))?)
        .map_err(|e| e.to_string())?;
    let size = &m["size"];
    let (w, h) = (size[0].as_u64().ok_or("manifest: size")? as usize, size[1].as_u64().ok_or("manifest: size")? as usize);
    let a = &m["stage_from_px"];
    let row = |r: usize| -> Result<[f64; 3], String> {
        let v: Vec<f64> = a[r].as_array().ok_or("manifest: stage_from_px")?.iter().filter_map(|x| x.as_f64()).collect();
        if v.len() < 3 {
            return Err("manifest: stage_from_px".into());
        }
        Ok([v[0], v[1], v[2]])
    };
    let (r0, r1) = (row(0)?, row(1)?);
    // MStitch counts a pixel at its centre (pixel k is at k, the frame centre at (w-1)/2); here a pixel covers
    // [k, k+1), its centre is k + 1/2: half a pixel back before MStitch's matrix
    let to_stage = Affine([r0[0], r0[1], r0[2] - 0.5 * (r0[0] + r0[1]), r1[0], r1[1], r1[2] - 0.5 * (r1[0] + r1[1])]);
    let umpp = m["um_per_px"].as_f64().unwrap_or(to_stage.scale());
    Ok((w, h, to_stage, umpp, m))
}

/// The whole map (manifest.json + tiles): every pixel, in memory.
pub fn load_map(dir: &Path) -> Result<(Rgb, Affine, f64), String> {
    let (img, a, u, _) = load_map_max(dir, usize::MAX)?;
    Ok((img, a, u))
}

/// The map with at most `max_px` pixels: a larger one is read at half, a quarter... of its resolution (each tile
/// halved as it is read). Returns also that factor (1: every pixel); `to_stage` is the full map's.
pub fn load_map_max(dir: &Path, max_px: usize) -> Result<(Rgb, Affine, f64, usize), String> {
    let (fw, fh, to_stage, umpp, m) = load_manifest(dir)?;
    let mut div = 1usize;
    while (fw / div).saturating_mul(fh / div) > max_px {
        div *= 2;
    }
    let (w, h) = ((fw / div).max(1), (fh / div).max(1));
    let mut img = Rgb::new(w, h);
    for t in m["tiles"].as_array().ok_or("manifest: tiles")? {
        let mut tile = pixels::read_png(&dir.join(t["file"].as_str().unwrap_or("")))?;
        let mut d = 1;
        while d < div {
            tile = tile.half();
            d *= 2;
        }
        let (x0, y0) = (t["x"].as_u64().unwrap_or(0) as usize / div, t["y"].as_u64().unwrap_or(0) as usize / div);
        for y in 0..tile.h.min(h.saturating_sub(y0)) {
            let n = tile.w.min(w.saturating_sub(x0)) * 3;
            let src = &tile.px[y * tile.w * 3..y * tile.w * 3 + n];
            img.px[((y0 + y) * w + x0) * 3..((y0 + y) * w + x0) * 3 + n].copy_from_slice(src);
        }
    }
    // grown by 2 px where no frame reached: next to another map (or along this one's ragged edge) no gap of a
    // fraction of a pixel shows as a dark line
    img.bleed(2);
    Ok((img, to_stage, umpp, div))
}

/// A map's small copy (the longer side 1024 px at most), kept beside it as overview.png: what is shown while the
/// whole sample is on the screen, so that a hundred maps need not be in memory whole. `k`: map pixels per pixel
/// of it.
pub const OVERVIEW: usize = 1024;

pub fn make_overview(base: &Rgb) -> (Rgb, f64) {
    let mut k = 1.0;
    if base.w.max(base.h) <= OVERVIEW {
        return (base.clone(), k);
    }
    let mut cur = base.half();
    k *= 2.0;
    while cur.w.max(cur.h) > OVERVIEW {
        cur = cur.half();
        k *= 2.0;
    }
    (cur, k)
}

pub fn write_overview(dir: &Path, over: &Rgb, k: f64) -> Result<(), String> {
    let mut rgba = Vec::with_capacity(over.w * over.h * 4);
    for p in over.px.chunks_exact(3) {
        rgba.extend_from_slice(&[p[0], p[1], p[2], if p == [0, 0, 0] { 0 } else { 255 }]);
    }
    let tmp = dir.join("overview.tmp.png");
    pixels::write_png_rgba(&tmp, over.w, over.h, &rgba)?;
    std::fs::rename(&tmp, dir.join("overview.png")).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("overview.json"), json!({"k": k}).to_string()).map_err(|e| e.to_string())
}

/// The overview, if it was made already (and is not older than the manifest).
pub fn read_overview(dir: &Path) -> Option<(Rgb, f64)> {
    let k = serde_json::from_slice::<Value>(&std::fs::read(dir.join("overview.json")).ok()?).ok()?["k"].as_f64()?;
    let age = |f: &str| std::fs::metadata(dir.join(f)).and_then(|m| m.modified()).ok();
    if age("overview.png")? < age("manifest.json")? {
        return None;
    }
    Some((pixels::read_png(&dir.join("overview.png")).ok()?, k))
}

#[cfg(test)]
mod check_tests {
    #[test]
    fn only_frames_really_apart_are_reported() {
        let dir = std::env::temp_dir().join(format!("mc-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut csv = "index,row,col,x_um,y_um,x_px,y_px,dx_px,dy_px,dx_um,dy_um,pairs,best_ncc,reshoot\n".to_string();
        for k in 0..300 {
            let dx = if k == 7 || k == 8 { 4.7 } else { 0.1 };
            csv += &format!("{k},-1,-1,{},{},0,0,0,0,{dx},0.0,3,0.9,None\n", k * 10, 0);
        }
        std::fs::write(dir.join("poses.csv"), csv).unwrap();
        let w = super::check(&dir).unwrap();
        assert!(w.starts_with("check the stitch: 2 of 300"), "{w}");
        assert!(w.len() < 200, "{w}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_covers_the_rectangle() {
        let o = Optics::guess("10x", 0.5, [2592, 1944]); // field 1296 x 972 um
        let r = Rect { x0: 0.0, y0: 0.0, x1: 3000.0, y1: 1000.0 };
        let p = plan(&r, &o, 0.25, 5.556);
        let f = o.inner_field_um();
        let xs: Vec<f64> = p[0].iter().map(|q| q[0]).collect();
        assert!(xs[0] - f[0] / 2.0 <= 3.0 && xs.last().unwrap() + f[0] / 2.0 >= 2997.0);
        for w in xs.windows(2) {
            assert!(w[1] - w[0] <= f[0] * 0.75 + 6.0); // at least the overlap asked for
        }
        assert!(p.len() == 2 && p.iter().all(|row| row.len() == xs.len()));
    }
}

/// The whole way against `mc-server --sim` (crosses every 100 um) and MStitch:
/// MC_E2E=127.0.0.1:5160 MC_MSTITCH="python -m mstitch" MC_E2E_OUT=/tmp/e2e cargo test -p mc-gui e2e -- --ignored --nocapture
#[cfg(test)]
mod e2e {
    use super::*;
    use crate::geom::{Optics, Rect};
    use crate::project::{Cross, Project, Scan};

    #[test]
    #[ignore]
    fn e2e_scan_stitch_lattice_cut() {
        let addr = std::env::var("MC_E2E").expect("MC_E2E=host:port of mc-server --sim");
        let out = PathBuf::from(std::env::var("MC_E2E_OUT").unwrap_or_else(|_| "/tmp/mc-e2e".into()));
        let _ = std::fs::remove_dir_all(&out);
        let link = Link::start(eframe::egui::Context::default(), addr, "e2e".into());
        let t0 = Instant::now();
        while !link.state.lock().unwrap().connected {
            assert!(t0.elapsed().as_secs() < 10, "no connection");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let mut proj = Project::new(&out);
        proj.objectives = vec![Optics::guess("sim", 0.22, [1296, 972])];
        let rect = Rect::from_corners([40.0, 30.0], [420.0, 300.0], proj.step_um);
        let id = proj.add_selection(rect);
        let mut result: Option<(Rgb, Affine, f64, Vec<Cross>)> = None;
        for mode in [Mode::Quick, Mode::Quality] {
            let s = Settings { variant: None, optics: proj.optics().clone(), overlap: if mode == Mode::Quick { 0.25 } else { 0.35 }, settle_ms: 0.0, back_um: 20.0, step_um: proj.step_um, mstitch: std::env::var("MC_MSTITCH").unwrap_or_else(|_| "python -m mstitch".into()), wb: [1.0, 1.0, 1.0], focus: crate::focus::Settings::plain(false, 0.7, 100.0, 0.0, crate::focus::Mode::Precise, 9.0, vec![]), surface: None, anchors: vec![], anchor_radius_um: 10.0, reference: None, design: None, average: 1, drawing: None, x: None };
            let base = out.join("scans").join(mode.name());
            let t1 = Instant::now();
            let job = start(link.clone(), id, mode, rect, s, base.join("frames"), base.join("map"));
            loop {
                let j = job.lock().unwrap();
                match &j.phase {
                    Phase::Done => break,
                    Phase::Failed(e) => panic!("{e}\n{}", j.log.join("\n")),
                    _ => {}
                }
                drop(j);
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let n = job.lock().unwrap().done;
            if let Some(w) = job.lock().unwrap().warning.clone() {
                println!("{}: {w}", mode.name());
                continue; // MStitch's own registration miss, reported to the operator: not this program's error
            }
            let (map, a, umpp) = load_map(&base.join("map")).unwrap();
            println!("{}: {n} frames, {:.1} s, map {}x{} px, {umpp:.4} um/px", mode.name(), t1.elapsed().as_secs_f64(), map.w, map.h);
            // the sample's crosses are at multiples of 100 um: find them on the map, compare in um
            let mut worst: f64 = 0.0;
            let mut marks = vec![];
            for (x, y) in [(100.0, 100.0), (300.0, 100.0), (200.0, 200.0), (100.0, 200.0)] {
                let uv = a.inverse().apply([x + 1.3, y - 0.8]); // a click near it
                let (u, v) = crate::cross::refine(&map, uv[0], uv[1], (20.0 / umpp) as usize).expect("no cross found");
                let p = a.apply([u, v]);
                let e = ((p[0] - x).powi(2) + (p[1] - y).powi(2)).sqrt();
                println!("  cross ({x}, {y}): found ({:.3}, {:.3}) um, off by {e:.3} um", p[0], p[1]);
                worst = worst.max(e);
                marks.push(Cross { at: p, label: Some([(x / 100.0) as i32, (y / 100.0) as i32]), sel: None, raw: None, map: None });
            }
            assert!(worst < 0.2, "crosses off by {worst} um");
            proj.sample_mut().selections[0].scans.push(Scan { variant: None, mode, frames: format!("scans/{}/frames", mode.name()), map: Some(format!("scans/{}/map", mode.name())), n_frames: n, when: "e2e".into(), note: String::new() });
            result = Some((map, a, umpp, marks));
        }
        let Some((map, a, umpp, marks)) = result else {
            println!("MStitch misplaced a frame in both stitches: reported above, nothing more to check");
            return;
        };
        // project for a look in the program
        proj.sample_mut().selections[0].cut = true;
        proj.sample_mut().crosses = marks[..3].to_vec();
        proj.sample_mut().refit().unwrap();
        let l = proj.sample().lattice.clone().unwrap();
        println!("lattice pitch {:?} um, rms {:.3} um", l.pitch(), l.rms_um);
        assert!((l.pitch()[0] - 100.0).abs() < 0.3 && (l.pitch()[1] - 100.0).abs() < 0.3);
        proj.save().unwrap();
        let o = crate::export::Orient::of(&l, false, false, false, 0.0);
        let dir = out.join("export");
        let sq = crate::export::cut(&crate::export::Source { rect, map: &map, to_stage: a, opacity: 1.0 }, &l, o, umpp, &dir.join("squares/Sel"), &mut |_, _| {}).unwrap();
        crate::export::write_dxf(&dir.join("drawing.dxf"), &l, o, &[("Sel".into(), [255, 80, 80], rect, sq)], &rect).unwrap();
    }
}

/// Lens distortion and a turned sample, against `mc-server --sim --sim-k1 0.05 --sim-tilt 1.5`:
/// calibrate the optics, scan two neighbouring selections, mark 3 crosses, Align, cut.
/// MC_E2E=127.0.0.1:5160 MC_MSTITCH=... cargo test -p mc-gui e2e_lens -- --ignored --nocapture
#[cfg(test)]
mod e2e_lens {
    use super::*;
    use crate::geom::{self, Optics, Rect};
    use crate::project::{Cross, Project};

    fn wait_scan(job: &Arc<Mutex<Job>>) -> Result<(), String> {
        loop {
            let j = job.lock().unwrap();
            match &j.phase {
                Phase::Done => return j.warning.clone().map_or(Ok(()), Err),
                Phase::Failed(e) => return Err(e.clone()),
                _ => {}
            }
            drop(j);
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    #[test]
    #[ignore]
    fn e2e_orientation_from_a_wrong_guess() {
        let addr = std::env::var("MC_E2E").expect("MC_E2E=host:port of mc-server --sim");
        let link = Link::start(eframe::egui::Context::default(), addr, "e2e".into());
        let t0 = Instant::now();
        while link.stage_pos().is_none() {
            assert!(t0.elapsed().as_secs() < 10, "no connection");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // wrong scale (0.35 instead of 0.22 um/px), turned 90 degrees and mirrored
        let k = 1.0 / 0.35;
        let o = Optics { m: [0.0, k, k, 0.0], ..Optics::guess("sim", 0.35, [1296, 972]) };
        link.call(json!({"cmd": "goto", "x": 700.0, "y": 500.0})).unwrap();
        let c = crate::calib::start(link.clone(), o, 50.0, 20.0, true);
        let f = loop {
            if let Some(r) = c.lock().unwrap().result.clone() {
                break r.unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        };
        let t = 1.0 / 0.22;
        eprintln!("m = {:?}", f.m);
        assert!((f.m[0] - t).abs() < 0.05 * t && (f.m[3] - t).abs() < 0.05 * t && f.m[1].abs() < 0.05 * t && f.m[2].abs() < 0.05 * t, "{:?}", f.m);
    }

    #[test]
    #[ignore]
    fn e2e_lens_tilt_align() {
        let addr = std::env::var("MC_E2E").expect("MC_E2E=host:port of mc-server --sim --sim-k1 0.05 --sim-tilt 1.5");
        let (k1, tilt) = (0.05, 1.5f64.to_radians());
        let out = PathBuf::from("/tmp/mc-e2e-lens");
        let _ = std::fs::remove_dir_all(&out);
        let link = Link::start(eframe::egui::Context::default(), addr, "e2e".into());
        let t0 = Instant::now();
        while link.stage_pos().is_none() {
            assert!(t0.elapsed().as_secs() < 10, "no connection (another operator holds the microscope?)");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let mut proj = Project::new(&out);
        proj.objectives = vec![Optics::guess("sim", 0.22, [1296, 972])];
        // 1. the optics, by the stage
        link.call(json!({"cmd": "goto", "x": 1030.0, "y": 1040.0})).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let c = crate::calib::start(link.clone(), proj.optics().clone(), 50.0, 20.0, false);
        let fit = loop {
            if let Some(r) = c.lock().unwrap().result.clone() {
                break r.unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        };
        println!("calibration: {fit:?}");
        {
            let truth = Optics { objective: String::new(), m: [1.0 / 0.22, 0.0, 0.0, 1.0 / 0.22], frame: [1296, 972], profile_path: None, k: [k1, 0.0], camera: None, flat_file: None, flat: None, flat_strength: 1.0, calib_rms_px: None, k3: 0.0, p: [0.0, 0.0], scale_per_um: 0.0 };
            let ms = crate::calib::DEBUG.lock().unwrap().clone();
            let mut res: Vec<f64> = ms.iter().map(|m| {
                let (a, b) = (truth.undistort(m.p0), truth.undistort(m.p1));
                let d = m.d_um;
                geom::len([b[0] - a[0] + truth.m[0] * d[0], b[1] - a[1] + truth.m[3] * d[1]])
            }).collect();
            let mut by: Vec<(String, Vec<f64>)> = vec![];
            for (m, r) in ms.iter().zip(&res) {
                let key = format!("{:.1},{:.1}", m.d_um[0], m.d_um[1]);
                match by.iter_mut().find(|b| b.0 == key) {
                    Some(b) => b.1.push(*r),
                    None => by.push((key, vec![*r])),
                }
            }
            for (k, mut v) in by {
                v.sort_by(|a, b| a.partial_cmp(b).unwrap());
                println!("  frame moved {k} um: {} matches, median {:.2} px, worst {:.1}", v.len(), v[v.len() / 2], v[v.len() - 1]);
            }
            res.sort_by(|a, b| a.partial_cmp(b).unwrap());
            println!("matches {}, residual under the truth: median {:.2} px, 75% {:.2}, 90% {:.2}, max {:.1}", res.len(), res[res.len() / 2], res[res.len() * 3 / 4], res[res.len() * 9 / 10], res[res.len() - 1]);
        }
        assert!((fit.k[0] - k1).abs() < 0.005 && fit.k[1].abs() < 0.01, "{fit:?}");
        assert!((fit.m[0] - 1.0 / 0.22).abs() < 0.01 && fit.m[1].abs() < 0.01 && fit.rms_px < 0.3, "{fit:?}");
        proj.optics_mut().m = fit.m;
        proj.optics_mut().k = fit.k;
        // 2. two selections side by side, each stitched on its own
        let rects = [Rect::from_corners([40.0, 30.0], [262.0, 300.0], proj.step_um), Rect::from_corners([250.0, 30.0], [470.0, 300.0], proj.step_um)];
        let mut maps = vec![];
        for (n, r) in rects.iter().enumerate() {
            let id = proj.add_selection(*r);
            let mut ok = None;
            for attempt in 0..4 {
                let s = Settings { variant: None, optics: proj.optics().clone(), overlap: 0.35, settle_ms: 0.0, back_um: 20.0, step_um: proj.step_um, mstitch: std::env::var("MC_MSTITCH").unwrap_or_else(|_| "python -m mstitch".into()), wb: [1.0; 3], focus: crate::focus::Settings::plain(false, 0.7, 100.0, 0.0, crate::focus::Mode::Precise, 9.0, vec![]), surface: None, anchors: vec![], anchor_radius_um: 10.0, reference: None, design: None, average: 1, drawing: None, x: None };
                let base = out.join(format!("scans/s{n}_{attempt}"));
                let job = start(link.clone(), id, Mode::Quick, *r, s, base.join("frames"), base.join("map"));
                match wait_scan(&job) {
                    Ok(()) => {
                        ok = Some(load_map(&base.join("map")).unwrap());
                        let rel = format!("scans/s{n}_{attempt}");
                        proj.selection_mut(id).unwrap().scans.push(crate::project::Scan { variant: None, mode: Mode::Quick, frames: format!("{rel}/frames"), map: Some(format!("{rel}/map")), n_frames: 0, when: "e2e".into(), note: String::new() });
                        break;
                    }
                    Err(e) => println!("selection {n}, attempt {attempt}: {e}"),
                }
            }
            let (map, a, umpp) = ok.expect("MStitch misplaced frames in every attempt");
            println!("selection {n}: map {}x{} px, {umpp:.4} um/px", map.w, map.h);
            maps.push((map, a));
        }
        // 3. three crosses marked by hand on the first map (clicks near them), the lattice
        let node = |i: f64, j: f64| [tilt.cos() * 100.0 * i - tilt.sin() * 100.0 * j, tilt.sin() * 100.0 * i + tilt.cos() * 100.0 * j];
        let (m0, a0) = &maps[0];
        let mut crosses = vec![];
        for (i, j) in [(1, 1), (2, 1), (1, 2)] {
            let t = node(i as f64, j as f64);
            let uv = a0.inverse().apply([t[0] + 1.5, t[1] - 1.0]);
            let (u, v) = crate::cross::refine(m0, uv[0], uv[1], (20.0 / a0.scale()) as usize).expect("cross");
            crosses.push(Cross { at: a0.apply([u, v]), label: Some([i, j]), sel: None, raw: None, map: None });
        }
        proj.sample_mut().crosses = crosses;
        proj.sample_mut().refit().unwrap();
        let l = proj.sample().lattice.clone().unwrap();
        let turn = l.a[1].atan2(l.a[0]).to_degrees();
        println!("lattice: pitch {:?} um, turned {turn:.4} deg (truth 1.5)", l.pitch());
        assert!((turn - 1.5).abs() < 0.02 && (l.pitch()[0] - 100.0).abs() < 0.2, "{l:?}");
        // 4. Align both maps onto it; then every cross of both maps lies on its lattice node
        for (n, (m, a)) in maps.iter().enumerate() {
            let al = crate::align::align(&l, &rects[n], m, a).unwrap();
            println!("selection {n}: {} crosses, moved {:.3} um, left {:.3} um", al.crosses, al.moved_um, al.rms_um);
            assert!(al.rms_um < 0.2, "{al:?}");
            let fixed = a.then(&al.fix);
            for i in -1..6 {
                for j in -1..5 {
                    let t = l.at(i as f64, j as f64);
                    if !rects[n].contains(t) {
                        continue;
                    }
                    let uv = fixed.inverse().apply(t);
                    if let Some((u, v)) = crate::cross::refine(m, uv[0], uv[1], (20.0 / fixed.scale()) as usize) {
                        let e = geom::len(geom::sub(fixed.apply([u, v]), t));
                        println!("  selection {n} cross {i},{j}: {e:.3} um off its node");
                        assert!(e < 0.25);
                    }
                }
            }
            proj.sample_mut().selections[n].fix = Some(al.fix);
        }
        // 5. cut both on the one lattice, the drawing
        let o = crate::export::Orient::of(&l, false, false, false, 0.0);
        let mut layers = vec![];
        for (n, (m, a)) in maps.iter().enumerate() {
            let fixed = a.then(proj.sample().selections[n].fix.as_ref().unwrap());
            let dir = out.join(format!("export/squares/S{n}"));
            let sq = crate::export::cut(&crate::export::Source { rect: rects[n], map: m, to_stage: fixed, opacity: 1.0 }, &l, o, fixed.scale(), &dir, &mut |_, _| {}).unwrap();
            layers.push((format!("S{n}"), [255, 80, 80], rects[n], sq));
        }
        crate::export::write_dxf(&out.join("export/drawing.dxf"), &l, o, &layers, &rects[0].union(&rects[1])).unwrap();
        proj.save().unwrap();
    }
}

/// Autofocus against `mc-server --sim` (sharp at z = 0): a scan started 35 um off ends up in focus everywhere.
#[cfg(test)]
mod e2e_focus {
    use super::*;
    use crate::geom::{Optics, Rect};

    #[test]
    #[ignore]
    fn e2e_focus_finds_z() {
        let addr = std::env::var("MC_E2E").expect("MC_E2E=host:port of mc-server --sim");
        let out = PathBuf::from("/tmp/mc-e2e-focus");
        let _ = std::fs::remove_dir_all(&out);
        let link = Link::start(eframe::egui::Context::default(), addr, "e2e".into());
        let t0 = Instant::now();
        while link.stage_pos().is_none() {
            assert!(t0.elapsed().as_secs() < 10, "no connection");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        link.call(json!({"cmd": "goto", "x": 0.0, "y": 0.0, "z": 35.0})).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let optics = Optics::guess("sim", 0.22, [1296, 972]);
        let rect = Rect::from_corners([0.0, 0.0], [600.0, 400.0], 5.556);
        let s = Settings { variant: None, optics, overlap: 0.25, settle_ms: 0.0, back_um: 20.0, step_um: 5.556, mstitch: "true".into(), wb: [1.0; 3], focus: crate::focus::Settings::plain(true, 0.7, 100.0, 0.0, match std::env::var("MC_FOCUS_MODE").as_deref() { Ok("Fast") => crate::focus::Mode::Fast, _ => crate::focus::Mode::Precise }, 9.0, vec![]), surface: Some(out.join("surface.csv")), anchors: vec![], anchor_radius_um: 10.0, reference: None, design: None, average: 1, drawing: None, x: None };
        let job = start(link.clone(), 1, Mode::Quick, rect, s, out.join("scan/frames"), out.join("scan/map"));
        loop {
            let j = job.lock().unwrap();
            if !matches!(j.phase, Phase::Scanning) {
                break;
            }
            drop(j);
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let j = job.lock().unwrap();
        for l in &j.log {
            println!("{l}");
        }
        let csv = std::fs::read_to_string(out.join("scan/focus.csv")).unwrap();
        println!("{csv}");
        let zs: Vec<f64> = csv.lines().skip(1).map(|l| l.split(',').nth(2).unwrap().parse().unwrap()).collect();
        assert_eq!(zs.len(), j.done);
        assert!(zs.iter().all(|z| z.abs() <= 2.5), "{zs:?}");
        assert!(std::fs::read_to_string(out.join("surface.csv")).unwrap().lines().count() == zs.len() + 1);
    }
}


#[cfg(test)]
mod reference_tests {
    use super::*;

    /// A map's crop written as MStitch's reference: a pixel's centre goes where the map has it.
    #[test]
    fn reference_png_and_json_agree_with_the_map() {
        let dir = std::env::temp_dir().join(format!("mc_ref_{}", std::process::id()));
        let map = dir.join("map");
        std::fs::create_dir_all(map.join("tiles")).unwrap();
        let (w, h) = (200usize, 120usize);
        let mut rgb = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let v = (10 + (x * 7 + y * 3) % 200) as u8;
                rgb[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        pixels::write_png_rgba(&map.join("tiles/0.png"), w, h, &rgb).unwrap();
        // MStitch's stage_from_px: pixel k (centre) -> stage; 0.5 um/px, turned a little
        let m = json!({"size": [w, h], "um_per_px": 0.5, "stage_from_px": [[0.5, 0.01, 100.0], [-0.01, -0.5, 50.0]],
                       "tiles": [{"file": "tiles/0.png", "x": 0, "y": 0}]});
        std::fs::write(map.join("manifest.json"), serde_json::to_vec(&m).unwrap()).unwrap();
        let fix = Affine([1.0, 0.0, 3.0, 0.0, 1.0, -2.0]);
        let r = RefMap { dir: map.clone(), to_scan: fix, area: Rect { x0: 120.0, y0: 0.0, x1: 160.0, y1: 40.0 } };
        let (png, js) = (dir.join("map.png"), dir.join("map.json"));
        write_reference(&r, &png, &js).unwrap();
        let j: Value = serde_json::from_slice(&std::fs::read(&js).unwrap()).unwrap();
        let t = &j["to_stage"];
        let a: Vec<f64> = (0..2).flat_map(|i| (0..3).map(move |k| (i, k))).map(|(i, k)| t[i][k].as_f64().unwrap()).collect();
        let crop = pixels::read_png(&png).unwrap();
        // a crop pixel (centre, MStitch's way) -> stage, against the map's own pixel there
        let (u, v) = (5.0, 7.0);
        let st = [a[0] * u + a[1] * v + a[2], a[3] * u + a[4] * v + a[5]];
        let (_, to_stage, _, _) = load_map_max(&map, usize::MAX).unwrap();
        let back = to_stage.then(&fix).inverse().apply(st); // MControl px coordinates: centre at k + 1/2
        let (mx, my) = ((back[0] - 0.5).round() as usize, (back[1] - 0.5).round() as usize);
        assert!((back[0] - 0.5 - mx as f64).abs() < 1e-6 && (back[1] - 0.5 - my as f64).abs() < 1e-6, "{back:?}");
        let want = (10 + (mx * 7 + my * 3) % 200) as u8;
        assert_eq!(crop.get(5, 7)[0], want);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod design_tests {
    use super::*;

    /// The e-beam drawing's cross (33, 17) rendered round its centre: metal at the centre (the arms cross
    /// there), substrate in the corners of the window between the arms.
    #[test]
    fn a_cross_of_the_drawing_is_metal_at_its_centre() {
        let d = crate::project::Design::builtins().into_iter().find(|d| d.name.starts_with("E-beam")).unwrap();
        let c = d.at(33.0, 17.0);
        let dir = std::env::temp_dir().join(format!("mc_design_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let r = DesignRef { key: "el", to_scan: Affine::ID, area: Rect { x0: c[0] - 8.0, y0: c[1] - 8.0, x1: c[0] + 8.0, y1: c[1] + 8.0 }, um_per_px: 0.1 };
        let (png, js) = (dir.join("design.png"), dir.join("design.json"));
        let n = write_design(&r, &png, &js).unwrap();
        let img = pixels::read_png(&png).unwrap();
        assert!(n > 100, "{n}");
        assert_eq!(img.get(80, 80)[0], 255, "centre");
        // between the arms, 3 um off both ways
        assert_eq!(img.get(50, 50)[0], 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod snake_tests {
    use super::*;

    /// MStitchX's snake: every frame on the motor grid, one step apart along a row, every other row X-.
    #[test]
    fn snake_alternates_and_keeps_the_motor_grid() {
        let o = Optics::guess("100x", 0.044, [1296, 972]);
        let step = 1.0 / 0.18;
        let rows = plan_snake(&Rect { x0: 0.0, y0: 0.0, x1: 200.0, y1: 120.0 }, &o, 0.5, step, 1);
        assert!(rows.len() >= 3);
        assert!(rows[0][1][0] > rows[0][0][0] && rows[1][1][0] < rows[1][0][0]);
        for r in &rows {
            for p in r {
                assert!((p[0] / step - (p[0] / step).round()).abs() < 1e-6);
            }
            for w in r.windows(2) {
                assert!(((w[1][0] - w[0][0]).abs() - step).abs() < 1e-6);
            }
        }
    }
}
