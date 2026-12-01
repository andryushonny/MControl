//! MStitch made ready by itself: nothing to install by hand. At start the program asks the Python in
//! Settings → *MStitch command* for MStitch's version; if it has none, MStitch is installed into a folder of
//! its own (%LOCALAPPDATA%\MControl\mstitch): uv (one small exe) is fetched, uv fetches Python 3.12, and the
//! latest MStitch release is installed from its prebuilt wheel (no compiler). That copy is also kept up to
//! date: a newer release is installed at the next start. A Python of the user's own is never changed.

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

const REPO: &str = "andryushonny/MStitch";

#[derive(Default)]
pub struct State {
    /// what it is doing now (shown in the status bar)
    pub stage: String,
    /// done: the command to call MStitch with and what was done, or what went wrong
    pub done: Option<Result<(String, String), String>>,
}

/// The folder of the copy installed here.
pub fn home() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share"))).unwrap_or_else(std::env::temp_dir);
    base.join("MControl").join("mstitch")
}

fn venv_python() -> PathBuf {
    let v = home().join("venv");
    if cfg!(windows) { v.join("Scripts").join("python.exe") } else { v.join("bin").join("python") }
}

/// The command for the copy installed here.
pub fn managed_command() -> String {
    format!("\"{}\" -m mstitch", venv_python().display())
}

pub fn is_managed(cmd: &str) -> bool {
    cmd.contains(&home().display().to_string())
}

fn command(prog: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(prog);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    c
}

fn run(prog: &str, args: &[&str]) -> Result<String, String> {
    let out = command(prog).args(args).output().map_err(|e| format!("{prog}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let last: Vec<&str> = err.lines().filter(|l| !l.trim().is_empty()).collect();
        Err(format!("{prog} {}: {}", args.first().unwrap_or(&""), last.iter().rev().take(3).rev().cloned().collect::<Vec<_>>().join(" | ")))
    }
}

/// The program and its first arguments in a command line such as `"C:\x y\python.exe" -m mstitch`.
pub fn split(cmd: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    for c in cmd.chars() {
        match c {
            '"' => quoted = !quoted,
            ' ' if !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// MStitch's version as the given command sees it (None: not there).
pub fn version(cmd: &str) -> Option<String> {
    let parts = split(cmd);
    // "python -m mstitch" -> ask that python; anything else (a script, an exe): its --version
    let py = parts.iter().position(|p| p == "-m").and_then(|i| (i > 0).then(|| parts[..i].to_vec()));
    let out = match py {
        Some(p) => {
            let mut args: Vec<&str> = p[1..].iter().map(|s| s.as_str()).collect();
            args.extend(["-c", "import mstitch; print(mstitch.__version__)"]);
            run(&p[0], &args).ok()?
        }
        None => {
            let args: Vec<&str> = parts[1..].iter().map(|s| s.as_str()).chain(["--version"]).collect();
            run(parts.first()?, &args).ok()?
        }
    };
    let v = out.trim().lines().last()?.trim().trim_start_matches('v').to_string();
    (!v.is_empty() && v.chars().next()?.is_ascii_digit()).then_some(v)
}

fn newer(a: &str, b: &str) -> bool {
    let p = |s: &str| s.split('.').map(|x| x.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    p(a) > p(b)
}

/// The latest release: its version and the wheel for Python 3.12 on this machine.
fn latest() -> Result<(String, Option<String>), String> {
    let json = run("curl", &["-sSL", "-H", "Accept: application/vnd.github+json", &format!("https://api.github.com/repos/{REPO}/releases/latest")])?;
    let v: serde_json::Value = serde_json::from_str(&json).map_err(|e| format!("releases: {e}"))?;
    let tag = v["tag_name"].as_str().ok_or("no MStitch release yet")?.trim_start_matches('v').to_string();
    let plat = if cfg!(windows) { "win_amd64" } else { "linux_x86_64" };
    let wheel = v["assets"].as_array().into_iter().flatten().filter_map(|a| a["browser_download_url"].as_str()).find(|u| u.ends_with(".whl") && u.contains("cp312") && u.contains(plat)).map(String::from);
    Ok((tag, wheel))
}

/// uv, fetched once into the folder.
fn uv(st: &Arc<Mutex<State>>) -> Result<String, String> {
    let dir = home();
    let exe = dir.join(if cfg!(windows) { "uv.exe" } else { "uv" });
    if exe.exists() {
        return Ok(exe.display().to_string());
    }
    st.lock().unwrap().stage = "MStitch: fetching uv".into();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (name, arc) = if cfg!(windows) { ("uv-x86_64-pc-windows-msvc.zip", "uv.zip") } else { ("uv-x86_64-unknown-linux-gnu.tar.gz", "uv.tar.gz") };
    let a = dir.join(arc);
    run("curl", &["-sSL", "-o", &a.display().to_string(), &format!("https://github.com/astral-sh/uv/releases/latest/download/{name}")])?;
    let d = dir.display().to_string();
    if cfg!(windows) {
        run("tar", &["-xf", &a.display().to_string(), "-C", &d])?;
    } else {
        run("tar", &["-xzf", &a.display().to_string(), "-C", &d, "--strip-components=1"])?;
    }
    let _ = std::fs::remove_file(&a);
    exe.exists().then(|| exe.display().to_string()).ok_or_else(|| "uv not found after unpacking".into())
}

/// Install (or update) the copy here: the latest release.
fn install(st: &Arc<Mutex<State>>, want: &str, wheel: Option<String>) -> Result<(), String> {
    let uv = uv(st)?;
    let dir = home();
    let py = venv_python();
    let env_dir = dir.join("python").display().to_string();
    if !py.exists() {
        st.lock().unwrap().stage = "MStitch: fetching Python 3.12".into();
        let out = command(&uv).args(["venv", "--python", "3.12", &dir.join("venv").display().to_string()]).env("UV_PYTHON_INSTALL_DIR", &env_dir).output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!("uv venv: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("")));
        }
    }
    st.lock().unwrap().stage = format!("MStitch: installing {want}");
    let spec = match wheel {
        Some(u) => format!("mstitch[cuda] @ {u}"),
        None => format!("mstitch[cuda] @ git+https://github.com/{REPO}"), // no wheel: built here (needs a compiler)
    };
    // matplotlib and reportlab too: the lab journal is drawn and set with them
    let out = command(&uv).args(["pip", "install", "--upgrade", "--python", &py.display().to_string(), &spec, "matplotlib", "reportlab"]).env("UV_PYTHON_INSTALL_DIR", &env_dir).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("uv pip install: {}", err.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("")));
    }
    Ok(())
}

/// The oldest MStitchX this program works with: an older copy is updated from its repository at the start.
const MSTITCHX_MIN: &str = "0.3.6";

/// MStitchX (the live stitcher) in the same copy, from its repository.
fn mstitchx(st: &Arc<Mutex<State>>) -> Result<(), String> {
    let py = venv_python().display().to_string();
    st.lock().unwrap().stage = "MStitchX: installing".into();
    let uv = uv(st)?;
    let out = command(&uv).args(["pip", "install", "--upgrade", "--python", &py, "mstitchx @ git+https://github.com/andryushonny/MStitchX"]).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err("MStitchX could not be installed".into()) }
}

fn nvidia() -> bool {
    command("nvidia-smi").arg("-L").output().map(|o| o.status.success()).unwrap_or(false)
}

/// MStitchX there and new enough, with its neural part: torch built for CUDA when there is an NVIDIA card
/// (the stitching runs on it), kornia (LighterGlue), XFeat's code and weights (fetched once, kept by torch).
fn mstitchx_ready(st: &Arc<Mutex<State>>) -> Result<(), String> {
    let py = venv_python().display().to_string();
    let have = run(&py, &["-c", "import mstitchx; print(mstitchx.__version__)"]).ok().map(|v| v.trim().to_string());
    if have.as_deref().map_or(true, |v| newer(MSTITCHX_MIN, v)) {
        mstitchx(st)?;
    }
    let gpu = nvidia();
    let ok = match run(&py, &["-c", "import torch, kornia; print(torch.cuda.is_available())"]) {
        Ok(s) => !gpu || s.trim() == "True",
        Err(_) => false,
    };
    if !ok {
        let uv = uv(st)?;
        st.lock().unwrap().stage = if gpu { "MStitchX: installing torch for the graphics card (CUDA, about 2.5 GB, once)".into() } else { "MStitchX: installing torch".into() };
        let mut args = vec!["pip", "install", "--python", py.as_str(), "--reinstall-package", "torch", "torch"];
        if gpu {
            args.extend(["--index-url", "https://download.pytorch.org/whl/cu126"]);
        }
        let out = command(&uv).args(&args).output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!("torch: {}", err.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("")));
        }
        let out = command(&uv).args(["pip", "install", "--python", &py, "kornia", "tqdm"]).output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err("kornia could not be installed".into());
        }
    }
    let cached = "import torch, os; raise SystemExit(0 if os.path.isdir(os.path.join(torch.hub.get_dir(), 'verlab_accelerated_features_main')) else 1)";
    if run(&py, &["-c", cached]).is_err() {
        st.lock().unwrap().stage = "MStitchX: fetching XFeat (once)".into();
        run(&py, &["-c", "import torch; torch.hub.load('verlab/accelerated_features', 'XFeat', pretrained=True, trust_repo=True)"])?;
    }
    Ok(())
}

/// matplotlib and reportlab in the copy here (for the lab journal), if an older install lacks them.
fn journal_tools(st: &Arc<Mutex<State>>) -> Result<(), String> {
    let py = venv_python().display().to_string();
    if run(&py, &["-c", "import matplotlib, reportlab"]).is_ok() {
        return Ok(());
    }
    st.lock().unwrap().stage = "lab journal: installing matplotlib, reportlab".into();
    let uv = uv(st)?;
    let out = command(&uv).args(["pip", "install", "--python", &py, "matplotlib", "reportlab"]).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err("matplotlib / reportlab could not be installed".into()) }
}

/// Check, and install or update when needed, in the background. `cmd`: the command in Settings.
pub fn start(cmd: String, force: bool) -> Arc<Mutex<State>> {
    let st = Arc::new(Mutex::new(State { stage: "MStitch: checking".into(), done: None }));
    let s2 = st.clone();
    std::thread::spawn(move || {
        let r = (|| -> Result<(String, String), String> {
            let have = version(&cmd);
            let managed = is_managed(&cmd) || have.is_none();
            // the copy here, if the command in Settings has none
            let here = if is_managed(&cmd) { have.clone() } else { version(&managed_command()) };
            let latest = latest();
            match (&have, managed, &latest) {
                // the user's own Python with MStitch: left alone
                (Some(v), false, Ok((l, _))) if newer(l, v) => Ok((cmd.clone(), format!("MStitch {v} (MStitch {l} is out: update it in that Python)"))),
                (Some(v), false, _) if !force => Ok((cmd.clone(), format!("MStitch {v}"))),
                _ => {
                    let (l, wheel) = latest.clone()?;
                    match &here {
                        Some(v) if !newer(&l, v) && !force => {
                            journal_tools(&s2)?;
                            // MStitchX beside it, new enough, with its neural part
                            let x = mstitchx_ready(&s2).err().map(|e| format!("; MStitchX: {e}")).unwrap_or_default();
                            Ok((managed_command(), format!("MStitch {v}, up to date{x}")))
                        }
                        _ => {
                            install(&s2, &l, wheel)?;
                            let _ = mstitchx_ready(&s2);
                            let now = version(&managed_command()).ok_or("installed, but it does not start")?;
                            Ok((managed_command(), match &here {
                                Some(v) => format!("MStitch updated {v} -> {now}"),
                                None => format!("MStitch {now} installed (in {})", home().display()),
                            }))
                        }
                    }
                }
            }
        })();
        let mut s = s2.lock().unwrap();
        s.stage.clear();
        s.done = Some(r);
    });
    st
}

#[cfg(test)]
mod tests {
    #[test]
    fn command_lines() {
        assert_eq!(super::split("\"C:\\a b\\python.exe\" -m mstitch"), vec!["C:\\a b\\python.exe", "-m", "mstitch"]);
        assert!(super::newer("0.6.10", "0.6.9") && !super::newer("0.6.4", "0.6.4"));
    }
}

#[cfg(test)]
mod e2e {
    /// MC_SETUP_E2E=1 HOME=/tmp/x cargo test -p mc-gui setup_from_nothing -- --ignored --nocapture
    #[test]
    #[ignore]
    fn setup_from_nothing() {
        let st = super::start("nothing-here -m mstitch".into(), false);
        loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let s = st.lock().unwrap();
            if let Some(r) = &s.done {
                println!("{r:?}");
                assert!(r.is_ok());
                break;
            }
        }
        assert!(super::version(&super::managed_command()).is_some());
    }
}
