//! The lab journal: journal.py (kept in the program) run with MStitch's Python at every export; it reads the
//! project (scans, maps, surfaces, objects, notes, activity.jsonl) and writes journal.pdf and journal.md.

use std::path::Path;

const SCRIPT: &str = include_str!("journal.py");

/// `py`: the Python command (program and its first arguments).
pub fn write(py: &[String], project: &Path, out: &Path, sample: usize) -> Result<(), String> {
    let dir = out.join("journal");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let script = std::env::temp_dir().join(format!("mcontrol-journal-{}.py", std::process::id()));
    std::fs::write(&script, SCRIPT).map_err(|e| e.to_string())?;
    let mut c = std::process::Command::new(&py[0]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let o = c.args(&py[1..]).arg(&script).arg(project).arg(&dir).arg(sample.to_string()).output().map_err(|e| format!("{}: {e}", py[0]))?;
    let _ = std::fs::remove_file(&script);
    if o.status.success() {
        Ok(())
    } else {
        let e = String::from_utf8_lossy(&o.stderr);
        Err(e.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("failed").to_string())
    }
}
