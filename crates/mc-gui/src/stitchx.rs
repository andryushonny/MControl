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

pub struct XProc {
    child: Child,
    stdin: Mutex<ChildStdin>,
    /// the map MStitchX made (its "result"), and its report
    pub result: Arc<Mutex<Option<(PathBuf, Value)>>>,
    /// answers to MStitchX's requests, written back by the next send (one writer)
    answers: Arc<Mutex<Vec<Value>>>,
}

impl XProc {
    /// Starts `cmd serve` (e.g. "python -m mstitchx"), says hello, and reads its messages on a thread of its own.
    pub fn spawn(cmd: &str, job: Arc<Mutex<Job>>, link: Arc<Link>) -> Result<XProc, String> {
        let parts: Vec<String> = shell_words(cmd);
        if parts.is_empty() {
            return Err("MStitchX: no command set".into());
        }
        let mut c = Command::new(&parts[0]);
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
        let x = XProc { child, stdin: Mutex::new(stdin), result: result.clone(), answers };
        std::thread::Builder::new()
            .name("mstitchx".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
                    let reply = handle(&m, &job, &link, &result);
                    if let Some(r) = reply {
                        ans2.lock().unwrap().push(r);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        x.send(&json!({"type": "hello", "version": env!("CARGO_PKG_VERSION")}));
        Ok(x)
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
    pub fn finish(&mut self, limit: Duration) -> Option<(PathBuf, Value)> {
        self.send(&json!({"type": "finish"}));
        let t = Instant::now();
        while t.elapsed() < limit {
            if let Some(r) = self.result.lock().unwrap().take() {
                return Some(r);
            }
            if let Ok(Some(_)) = self.child.try_wait() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        None
    }
}

impl Drop for XProc {
    fn drop(&mut self) {
        let _ = self.child.kill();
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
                "reshoot" | "repeat_row" => {
                    job.lock().unwrap().requests.push(m.clone());
                    Ok(json!({"queued": true}))
                }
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
        "flag" => {
            job.lock().unwrap().log.push(format!("MStitchX: frame {} {}", m["frame"], m["reason"].as_str().unwrap_or("")));
            None
        }
        "log" | "error" => {
            let t = m["msg"].as_str().or(m["error"].as_str()).unwrap_or("").to_string();
            job.lock().unwrap().log.push(format!("MStitchX: {t}"));
            None
        }
        "result" => {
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

fn shell_words(s: &str) -> Vec<String> {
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
