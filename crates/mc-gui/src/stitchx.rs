//! MStitchX, the live stitcher: a process of its own, JSON lines both ways over its stdin / stdout
//! (MStitchX's `protocol.py` has the whole contract). This program owns the stage and the camera: MStitchX asks
//! (reshoot a region, change exposure or light, pause, resume), this side decides and does, and answers.
//! Pixels never go through the pipe: each frame is saved first (name.npy + name.json) and only its path sent.

use crate::link::Link;
use crate::scan::Job;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The graphics card and the processor kept busy together: two MStitchX stitches of frames scanned before at
/// once (while one prepares, reads and keeps its books on the processor, the other matches on the card), each
/// with its part of the card's memory. A third waits for a place.
pub struct Slots {
    used: Mutex<usize>,
    cv: std::sync::Condvar,
}
pub static CARD: Slots = Slots { used: Mutex::new(0), cv: std::sync::Condvar::new() };
pub const CARD_SLOTS: usize = 2;
pub struct Slot;
impl Slots {
    pub fn take(&'static self) -> Slot {
        let mut u = self.used.lock().unwrap_or_else(|e| e.into_inner());
        while *u >= CARD_SLOTS {
            u = self.cv.wait(u).unwrap_or_else(|e| e.into_inner());
        }
        *u += 1;
        Slot
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        let mut u = CARD.used.lock().unwrap_or_else(|e| e.into_inner());
        *u = u.saturating_sub(1);
        CARD.cv.notify_one();
    }
}

pub struct XProc {
    child: Mutex<Child>,
    stdin: Mutex<ChildStdin>,
    /// the map MStitchX made (its "result"), and its report
    pub result: Arc<Mutex<Option<(PathBuf, Value)>>>,
    /// answers to MStitchX's requests, written back by the next send (one writer)
    answers: Arc<Mutex<Vec<Value>>>,
    /// the last "live" answer (where the camera's picture is on the map) and "loaded"
    pub live: Arc<Mutex<Option<Value>>>,
    pub loaded: Arc<Mutex<Option<Value>>>,
}

impl XProc {
    /// Starts `cmd serve` (e.g. "python -m mstitchx"), says hello, and reads its messages on a thread of its own.
    pub fn spawn(cmd: &str, job: Arc<Mutex<Job>>, link: Arc<Link>) -> Result<XProc, String> {
        Self::spawn_with(cmd, Some(job), link)
    }

    /// The live companion: no scan of its own; a map loaded, the camera's pictures placed on it.
    pub fn companion(cmd: &str, link: Arc<Link>, frames: &Path, map: &Path, matcher: &str) -> Result<XProc, String> {
        let x = Self::spawn_with(cmd, None, link)?;
        x.send(&json!({"type": "load", "rec": frames, "map": map, "matcher": matcher}));
        Ok(x)
    }

    fn spawn_with(cmd: &str, job: Option<Arc<Mutex<Job>>>, link: Arc<Link>) -> Result<XProc, String> {
        let parts: Vec<String> = shell_words(cmd);
        if parts.is_empty() {
            return Err("MStitchX: no command set".into());
        }
        let mut c = Command::new(&parts[0]);
        // the card's memory in parts: the scan's live stitch and up to two others at once
        c.env("MSTITCHX_VRAM_SHARE", "0.25");
        c.args(&parts[1..]).arg("serve").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000); // no console window
        }
        let mut child = c.spawn().map_err(|e| format!("MStitchX ({cmd}): {e}"))?;
        let stdin = child.stdin.take().ok_or("MStitchX: no stdin")?;
        let stdout = child.stdout.take().ok_or("MStitchX: no stdout")?;
        let result = Arc::new(Mutex::new(None));
        let answers = Arc::new(Mutex::new(Vec::<Value>::new()));
        let ans2 = answers.clone();
        let live = Arc::new(Mutex::new(None));
        let loaded = Arc::new(Mutex::new(None));
        let (live2, loaded2) = (live.clone(), loaded.clone());
        let x = XProc { child: Mutex::new(child), stdin: Mutex::new(stdin), result: result.clone(), answers, live, loaded };
        std::thread::Builder::new()
            .name("mstitchx".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
                    match m["type"].as_str().unwrap_or("") {
                        "live" => {
                            *live2.lock().unwrap() = Some(m);
                            continue;
                        }
                        "loaded" => {
                            *loaded2.lock().unwrap() = Some(m);
                            continue;
                        }
                        _ => {}
                    }
                    let Some(job) = &job else { continue };
                    let reply = handle(&m, job, &link, &result);
                    if let Some(r) = reply {
                        ans2.lock().unwrap().push(r);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        x.send(&json!({"type": "hello", "version": env!("CARGO_PKG_VERSION")}));
        Ok(x)
    }

    pub fn alive(&self) -> bool {
        matches!(self.child.lock().unwrap().try_wait(), Ok(None))
    }

    pub fn send(&self, v: &Value) {
        let mut s = self.stdin.lock().unwrap();
        // answers queued by the reader first
        for a in self.answers.lock().unwrap().drain(..) {
            let _ = writeln!(s, "{a}");
        }
        let _ = writeln!(s, "{v}");
        let _ = s.flush();
    }

    /// "finish", then the map MStitchX made (waits up to `limit`)
    pub fn finish(&self, limit: Duration) -> Option<(PathBuf, Value)> {
        self.send(&json!({"type": "finish"}));
        let t = Instant::now();
        while t.elapsed() < limit {
            if let Some(r) = self.result.lock().unwrap().take() {
                return Some(r);
            }
            if let Ok(Some(_)) = self.child.lock().unwrap().try_wait() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        None
    }
}

impl Drop for XProc {
    fn drop(&mut self) {
        let _ = self.child.lock().unwrap().kill();
    }
}

/// One message from MStitchX: requests done here (or handed to the operator's side), news into the job.
fn handle(m: &Value, job: &Arc<Mutex<Job>>, link: &Arc<Link>, result: &Arc<Mutex<Option<(PathBuf, Value)>>>) -> Option<Value> {
    match m["type"].as_str().unwrap_or("") {
        "request" => {
            let id = m["id"].clone();
            let a = &m["args"];
            let r: Result<Value, String> = match m["op"].as_str().unwrap_or("") {
                "pause" => {
                    job.lock().unwrap().pause = true;
                    Ok(json!({}))
                }
                "resume" => {
                    job.lock().unwrap().pause = false;
                    Ok(json!({}))
                }
                "exposure" => link.call(json!({"cmd": "exposure", "ms": a["ms"].as_f64().unwrap_or(20.0)})).map_err(|e| e.to_string()),
                "light" => link.call(json!({"cmd": "light", "level": a["level"].as_u64().unwrap_or(0)})).map_err(|e| e.to_string()),
                // a region again: the operator's side queues it (Play starts it)
                // no regions queued as selections: the scan takes frames again itself, on the pass back
                "reshoot" | "repeat_row" => Ok(json!({"queued": false})),
                other => Err(format!("unknown request {other}")),
            };
            Some(match r {
                Ok(v) => json!({"type": "response", "re": id, "ok": true, "result": v}),
                Err(e) => json!({"type": "response", "re": id, "ok": false, "error": e}),
            })
        }
        "status" => {
            job.lock().unwrap().x_status = Some(m.clone());
            None
        }
        "preview" => {
            job.lock().unwrap().preview = m["map"].as_str().map(PathBuf::from);
            None
        }
        // single frames flagged: counted in MStitchX's summary lines, not one log line each
        "flag" => None,
        "retake" => {
            job.lock().unwrap().x_retake = Some(m["frames"].as_array().cloned().unwrap_or_default());
            None
        }
        "log" | "error" => {
            let t = m["msg"].as_str().or(m["error"].as_str()).unwrap_or("").to_string();
            job.lock().unwrap().log.push(format!("MStitchX: {t}"));
            None
        }
        "result" => {
            // the gate: what holds and what does not, in the job's log
            let a = &m["report"]["acceptance"];
            if let Some(checks) = a["checks"].as_array() {
                let bad: Vec<String> = checks.iter().filter(|c| c["ok"] == json!(false)).map(|c| format!("{} ({})", c["check"].as_str().unwrap_or(""), c["value"])).collect();
                let line = if a["pass"] == json!(true) { "MStitchX: the map passes every check".to_string() } else { format!("MStitchX: not yet: {}", bad.join("; ")) };
                job.lock().unwrap().log.push(line);
            }
            let p = PathBuf::from(m["map"].as_str().unwrap_or(""));
            *result.lock().unwrap() = Some((p, m["report"].clone()));
            None
        }
        _ => None,
    }
}

/// The session MStitchX needs: the frame's size, its px -> stage um matrix (the frames are saved undistorted
/// and zoomed by `zoom`), how far the stage may be off.
pub fn session(w: usize, h: usize, m_px_per_um: [f64; 4], zoom: f64, sigma_um: f64) -> Value {
    let m = [m_px_per_um[0] / zoom, m_px_per_um[1] / zoom, m_px_per_um[2] / zoom, m_px_per_um[3] / zoom];
    let det = m[0] * m[3] - m[1] * m[2];
    let inv = [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det];
    json!({"camera": {"w": w, "h": h, "um_per_px": det.abs().sqrt().recip(), "matrix": [[inv[0], inv[1]], [inv[2], inv[3]]]},
           // the ATR8300: no encoder, positioning accuracy 1 um by its datasheet; backlash on every axis (not in the
           // datasheet: up to a few um, measured by MStitchX per axis); ~150 ms from a command to the move
           "stage": {"reported_sigma_um": sigma_um, "encoder": false, "motor_um": 1.0 / 0.18, "backlash_max_um": 5.0, "latency_ms": 150.0}})
}

pub fn frame_path(stem: &Path) -> PathBuf {
    stem.with_extension("npy")
}

pub fn shell_words(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut q = false;
    for ch in s.chars() {
        match ch {
            '"' => q = !q,
            ' ' if !q => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
