//! What was done in the project, when and for how long: one JSON line per event in activity.jsonl in the
//! project folder (`{"t": "2026-11-28 14:02:11", "what": "scan done", ...}`). Read by the lab journal (the
//! history, in order) and for statistics: where the time goes, so the work can be made faster.

use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::time::Instant;

/// Append one event. `extra`: its details (an object).
pub fn log(folder: &Path, what: &str, extra: Value) {
    let mut v = json!({"t": chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(), "what": what});
    if let (Some(o), Some(e)) = (v.as_object_mut(), extra.as_object()) {
        for (k, x) in e {
            o.insert(k.clone(), x.clone());
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("activity.jsonl")) {
        let _ = writeln!(f, "{v}");
    }
}

/// Time spent in each tool (Explore, Select, Lattice) and window: logged when it changes.
pub struct Clock {
    what: String,
    since: Instant,
}

impl Clock {
    pub fn new(what: &str) -> Clock {
        Clock { what: what.into(), since: Instant::now() }
    }

    /// Now in `what`: the time in the previous one is logged (if more than a second).
    pub fn switch(&mut self, folder: &Path, what: &str) {
        if what == self.what {
            return;
        }
        let s = self.since.elapsed().as_secs_f64();
        if s >= 1.0 {
            log(folder, "time", json!({"in": self.what, "s": (s * 10.0).round() / 10.0}));
        }
        self.what = what.into();
        self.since = Instant::now();
    }
}
