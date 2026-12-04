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
    /// MStitch's last quality numbers (held-out crosses, chi2, outliers, fails)
    pub quality: Option<Value>,
    /// MStitch's summary window opened (the stitch itself ended then; the rest is the operator's)
    pub summary_at: Option<Instant>,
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
    /// the substrate's lattice, chosen by the operator before the scan: "el56" (e-beam) or "opt30" (optical)
    pub lattice: Option<String>,
    /// the room light of this session: "dark", "white" or "yellow"
    pub ambient: Option<String>,
    /// the map's look: soft seams + brightness matching; cut to one rectangle (Settings)
    pub blend: bool,
    pub crop: bool,
    /// the drawing for MStitch to find and name the crosses on the frames and solve every frame in the
    /// drawing's coordinates (reference/drawing.json)
    pub drawing: Option<DrawingRef>,
    /// MStitch's quality limits changed in Settings: --param key=value
    pub limits: Vec<String>,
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

/// The drawing for a stitch: which built-in drawing, drawing um -> this scan's stage um (the lattice, then this
/// selection's fix undone), the part wanted (this scan's stage um), the resolution to render it at.
#[derive(Clone, Debug)]
pub struct DesignRef {
    pub key: &'static str,
    pub to_scan: Affine,
    pub area: Rect,
    pub um_per_px: f64,
}

/// The reference for a stitch: the map's folder, how its stage coordinates go to this scan's (its fix, then this
/// selection's fix undone), and the part of it wanted (this scan's stage coordinates).
#[derive(Clone, Debug)]
pub struct RefMap {
    pub dir: PathBuf,
    pub to_scan: Affine,
    pub area: Rect,
}

/// Scan `rect` and stitch it: MStitch 2 does both (`mstitch scan`, joining the microscope as the operator's
/// assistant through the same queue): the calibration gate, the snake, the passes, reshoots, the crosses, the
/// global least squares and the strict quality limits. Its events (JSON lines) drive the job shown here.
/// `frames_dir` is not used any more: MStitch keeps its frames in a temporary folder and deletes them.
pub fn start(link: Arc<Link>, selection: u32, mode: Mode, rect: Rect, s: Settings, frames_dir: PathBuf, map_dir: PathBuf) -> Arc<Mutex<Job>> {
    let _ = link;
    let total = frames(&rect, &s.optics, s.overlap, s.step_um);
    let job = Arc::new(Mutex::new(Job {
        selection,
        mode,
        total,
        done: 0,
        phase: Phase::Scanning,
        started: Instant::now(),
        frames_dir,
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
        summary_at: None,
        quality: None,
    }));
    let j2 = job.clone();
    std::thread::Builder::new()
        .name("scan".into())
        .spawn(move || {
            let r = run_mstitch(&s, &rect, &map_dir, &j2);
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

fn mstitch_command(s: &str) -> Result<std::process::Command, String> {
    let all = crate::mstitch_setup::split(s);
    let mut parts = all.iter();
    let exe = parts.next().ok_or("MStitch command is empty (Settings)")?;
    let mut cmd = std::process::Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.args(parts);
    Ok(cmd)
}

fn run_mstitch(s: &Settings, rect: &Rect, map: &Path, job: &Mutex<Job>) -> Result<(), String> {
    use std::io::BufRead;
    let lattice = s.lattice.clone().ok_or("choose the substrate's lattice (e-beam or optical) before the scan")?;
    let ambient = s.ambient.clone().ok_or("say what the room light is before the scan")?;
    let mut cmd = mstitch_command(&s.mstitch)?;
    cmd.arg("scan").arg("--objective").arg(&s.optics.objective).arg("--ambient").arg(&ambient).arg("--lattice").arg(&lattice).arg("--region")
        .args([rect.x0, rect.y0, rect.x1, rect.y1].map(|v| format!("{v:.3}"))).arg("--out").arg(map)
        // the operator's focus points of this objective on this sample: MStitch's focus plane
        .args(["--blend", if s.blend { "on" } else { "off" }, "--crop", if s.crop { "on" } else { "off" }])
        .args(&s.limits)
        .args(["--focus-metric", s.focus.metric.name(), "--hifrac-k", &format!("{:.4}", s.focus.k_cut), "--autofocus", if s.focus.on || !s.focus.marks.is_empty() { "on" } else { "off" }])
        .arg("--focus-points").args(s.focus.marks.iter().flat_map(|p| p.iter().map(|v| format!("{v:.3}"))))
        .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("cannot start MStitch ({}): {e}", s.mstitch))?;
    let out = child.stdout.take().ok_or("no output from MStitch")?;
    let mut failed: Option<String> = None;
    for line in std::io::BufReader::new(out).lines() {
        let Ok(line) = line else { break };
        if job.lock().unwrap().stop {
            let _ = child.kill();
            return Err("stopped".into());
        }
        let Ok(e) = serde_json::from_str::<Value>(&line) else {
            job.lock().unwrap().log.push(line);
            continue;
        };
        let (ev, lvl, msg) = (e["event"].as_str().unwrap_or(""), e["level"].as_str().unwrap_or("info"), e["msg"].as_str().unwrap_or("").to_string());
        let mut j = job.lock().unwrap();
        match ev {
            "frame" => {
                j.done = e["done"].as_u64().unwrap_or(0) as usize;
                j.total = e["total"].as_u64().unwrap_or(j.total as u64) as usize;
                if j.phase != Phase::Scanning {
                    j.phase = Phase::Scanning;
                }
                continue;
            }
            "solve" | "pairs" => {
                if j.phase == Phase::Scanning && msg.starts_with("final") {
                    j.phase = Phase::Stitching;
                    j.stitch_at = Some(Instant::now());
                    j.scan_s = Some(j.started.elapsed().as_secs_f64());
                }
            }
            "quality" => j.quality = Some(e["quality"].clone()),
            "summary" => j.summary_at = Some(Instant::now()),
            "failed" | "refused" => failed = Some(msg.clone()),
            _ => {}
        }
        match lvl {
            "warn" => j.warning = Some(msg.clone()),
            "error" => j.warning = Some(msg.clone()),
            _ => {}
        }
        j.log.push(format!("[{lvl}] {msg}"));
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if let Some(mut err) = child.stderr.take() {
        let mut t = String::new();
        let _ = std::io::Read::read_to_string(&mut err, &mut t);
        job.lock().unwrap().log.extend(t.lines().filter(|l| !l.trim().is_empty()).map(String::from));
    }
    match status.code() {
        Some(0) => Ok(()),
        Some(2) => Err(failed.unwrap_or_else(|| "refused: calibrations missing or stale (Scan -> Calibrations)".into())),
        Some(3) => Err(failed.unwrap_or_else(|| "the stitch did not meet the quality limits".into())),
        _ => Err(failed.unwrap_or_else(|| {
            let j = job.lock().unwrap();
            format!("MStitch failed: {}", j.log.last().cloned().unwrap_or_default())
        })),
    }
}

/// One line of MStitch's gate: an item, whether it passes, why.
#[derive(Clone, Debug)]
pub struct GateItem {
    pub item: String,
    pub ok: bool,
    pub warn: bool,
    pub msg: String,
}

/// Asks MStitch whether a scan would be allowed (every calibration of the objective present and fresh, the
/// lattice chosen, the focus plane covering the region), without moving anything.
pub fn gate(mstitch: &str, objective: &str, ambient: &str, lattice: Option<&str>, rect: Option<&Rect>, exposure_ms: Option<f64>, light: Option<i64>) -> Result<(bool, Vec<GateItem>), String> {
    let mut cmd = mstitch_command(mstitch)?;
    cmd.args(["status", "--json", "--objective", objective, "--ambient", ambient]);
    if let Some(rect) = rect {
        cmd.arg("--region").args([rect.x0, rect.y0, rect.x1, rect.y1].map(|v| format!("{v:.3}")));
    }
    if let Some(l) = lattice {
        cmd.args(["--lattice", l]);
    }
    if let Some(e) = exposure_ms {
        cmd.args(["--exposure-ms", &format!("{e}")]);
    }
    if let Some(l) = light {
        cmd.args(["--light", &format!("{l}")]);
    }
    let out = cmd.output().map_err(|e| format!("cannot start MStitch ({mstitch}): {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let v: Value = text.lines().rev().find_map(|l| serde_json::from_str::<Value>(l).ok().filter(|v| v.get("checks").is_some()))
        .ok_or_else(|| format!("MStitch status: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("no answer")))?;
    let items = v["checks"].as_array().cloned().unwrap_or_default().iter().map(|c| GateItem {
        item: c["item"].as_str().unwrap_or("").into(),
        ok: c["ok"].as_bool().unwrap_or(false),
        warn: c["warn"].as_bool().unwrap_or(false),
        msg: c["msg"].as_str().unwrap_or("").into(),
    }).collect();
    Ok((v["ready"].as_bool().unwrap_or(false), items))
}

/// A calibration run by MStitch on the microscope (`mstitch calibrate ITEM`), watched by the UI.
pub struct CalRun {
    pub item: String,
    pub lines: Vec<String>,
    /// MStitch waits for the operator: what to do (put the stage there, focus...), answered by `answer`
    pub ask: Option<String>,
    /// the step running now of a sequence ("3/10: distortion")
    pub step: String,
    pub done: Option<Result<(), String>>,
    /// the focus calibration's curve (every metric), to be drawn
    pub curve: Option<crate::focus::Curve>,
    stdin: Option<std::process::ChildStdin>,
}

impl CalRun {
    pub fn answer(&mut self, go_on: bool) {
        use std::io::Write;
        if let Some(w) = self.stdin.as_mut() {
            let _ = w.write_all(if go_on { b"y\n" } else { b"n\n" });
            let _ = w.flush();
        }
        self.ask = None;
    }
}

/// A calibration run by MStitch on the microscope (`mstitch calibrate ITEM`, ITEM "all" for every missing one in
/// order). MStitch keeps it on this PC (not in the project): one calibration serves every project. Its questions
/// to the operator come as events and are answered through its stdin.
pub fn calibrate(mstitch: &str, objective: &str, item: &str, ambient: &str, lattice: Option<&str>, rect: Option<&Rect>, focus: (crate::focus::Metric, f64)) -> Arc<Mutex<CalRun>> {
    let st = Arc::new(Mutex::new(CalRun { item: item.into(), lines: vec![], ask: None, step: String::new(), done: None, curve: None, stdin: None }));
    let fk = format!("{:.4}", focus.1);
    let fm = focus.0.name();
    let s2 = st.clone();
    let (m, o, it, l, r, amb) = (mstitch.to_string(), objective.to_string(), item.to_string(), lattice.map(String::from), rect.copied(), ambient.to_string());
    std::thread::spawn(move || {
        use std::io::BufRead;
        let res = (|| -> Result<(), String> {
            let mut cmd = mstitch_command(&m)?;
            cmd.args(["calibrate", &it.replace('_', "-"), "--objective", &o, "--ambient", &amb, "--ask", "stdin", "--focus-metric", fm, "--hifrac-k", &fk]);
            if let Some(r) = r {
                cmd.arg("--region").args([r.x0, r.y0, r.x1, r.y1].map(|v| format!("{v:.3}")));
            }
            if let Some(l) = &l {
                cmd.args(["--lattice", l]);
            }
            cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
            let mut child = cmd.spawn().map_err(|e| e.to_string())?;
            s2.lock().unwrap().stdin = child.stdin.take();
            let out = child.stdout.take().ok_or("no output")?;
            for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                let v = serde_json::from_str::<Value>(&line).ok();
                let msg = v.as_ref().and_then(|v| v["msg"].as_str().map(String::from)).unwrap_or(line.clone());
                let mut c = s2.lock().unwrap();
                match v.as_ref().and_then(|v| v["event"].as_str()) {
                    Some("ask") => c.ask = Some(msg.clone()),
                    Some("step") => c.step = msg.clone(),
                    Some("curve") => {
                        if let Some(v) = v.as_ref() {
                            let f = |x: &Value| x.as_array().map(|a| a.iter().filter_map(|q| q.as_f64()).collect::<Vec<f64>>()).unwrap_or_default();
                            let metric = crate::focus::Metric::ALL.into_iter().find(|m| Some(m.name()) == v["metric"].as_str()).unwrap_or_default();
                            c.curve = Some(crate::focus::Curve {
                                z0: v["z0"].as_f64().unwrap_or(0.0),
                                z: f(&v["z"]),
                                v: crate::focus::Metric::ALL.iter().map(|m| f(&v["v"][m.name()])).collect(),
                                metric,
                                peak: v["peak"].as_f64(),
                            });
                        }
                    }
                    _ => {}
                }
                c.lines.push(msg);
            }
            let ok = child.wait().map_err(|e| e.to_string())?.success();
            if ok { Ok(()) } else { Err(s2.lock().unwrap().lines.last().cloned().unwrap_or_else(|| "failed".into())) }
        })();
        let mut c = s2.lock().unwrap();
        c.ask = None;
        c.done = Some(res);
    });
    st
}

#[allow(dead_code)]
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
/// Maps being read from disk: (folder, tiles read, tiles in all, since when), for a progress bar with the time left.
pub static LOADING: Mutex<Vec<(PathBuf, usize, usize, Instant)>> = Mutex::new(Vec::new());

struct LoadingEntry(PathBuf);
impl Drop for LoadingEntry {
    fn drop(&mut self) {
        LOADING.lock().unwrap().retain(|e| e.0 != self.0);
    }
}

pub fn load_map_max(dir: &Path, max_px: usize) -> Result<(Rgb, Affine, f64, usize), String> {
    let (fw, fh, to_stage, umpp, m) = load_manifest(dir)?;
    let mut div = 1usize;
    while (fw / div).saturating_mul(fh / div) > max_px {
        div *= 2;
    }
    let (w, h) = ((fw / div).max(1), (fh / div).max(1));
    let mut img = Rgb::new(w, h);
    let tiles = m["tiles"].as_array().ok_or("manifest: tiles")?;
    LOADING.lock().unwrap().push((dir.to_path_buf(), 0, tiles.len(), Instant::now()));
    let _gone = LoadingEntry(dir.to_path_buf());
    for (n, t) in tiles.iter().enumerate() {
        if let Some(e) = LOADING.lock().unwrap().iter_mut().find(|e| e.0 == dir) {
            e.1 = n;
        }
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
