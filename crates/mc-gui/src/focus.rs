//! Focus during scans. Every frame gets a sharpness: Tenengrad, the squared Sobel gradient of the
//! full-resolution green plane above the noise, averaged over the quarter of the frame with most detail
//! (crosses, numbers, flake edges), over the squared mean brightness (light and exposure do not change it).
//! Three ways to focus (Settings, with Autofocus on):
//!  * Fast: only a frame clearly less sharp than the last sharp ones is looked for, by climbing in z
//!    (+-1, 2, 4, 8, 16 depths of field, then halving the step); the peak from a parabola through the best
//!    three.
//!  * Precise: besides, every few frames and whenever sharpness drops a little, 5 frames half a depth of
//!    field apart around the expected z, from the top down; the peak from a parabola through ln(sharpness)
//!    (a Gaussian), and the frame taken there coming from below (no backlash in z).
//!  * Stacked: Precise, and 3 frames (the peak and half a depth of field either side) merged: each 2x2
//!    Bayer cell from the frame sharpest there, so everything is sharp even where the relief is deeper
//!    than the depth of field.
//! Every frame's x, y, z and sharpness are kept (focus.csv by the scan, surface.csv for the project):
//! the surface of the sample. The next frame starts from the plane through the points so far.

use crate::link::{Link, Packed};
use crate::pixels::{self, Sensor};
use serde_json::json;
use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

/// How focus is found while scanning (with Autofocus on).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    Fast,
    #[default]
    Precise,
    Stacked,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Fast, Mode::Precise, Mode::Stacked];
    pub fn name(&self) -> &'static str {
        match self {
            Mode::Fast => "Fast",
            Mode::Precise => "Precise",
            Mode::Stacked => "Stacked",
        }
    }
    pub fn help(&self) -> &'static str {
        match self {
            Mode::Fast => "only clearly blurred frames are refocused, by climbing in z: hardly slower than no autofocus",
            Mode::Precise => "every few frames and whenever sharpness drops: 5 frames around the expected z, the peak fitted to a tenth of the depth of field; about 1 s more per refocus",
            Mode::Stacked => "Precise, and 3 frames per place merged so everything is sharp even on a relief deeper than the depth of field; scans about 3 times longer",
        }
    }
}

/// Depth of field of an objective from its name ("10x", "50x LWD"): d = lambda / NA^2 + e / (M NA), with
/// lambda = 0.55 um, the camera's 2.2 um pixels and the usual NA for that magnification.
pub fn dof_um(objective: &str) -> f64 {
    let m: f64 = objective.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse().unwrap_or(10.0);
    let na = match m as u32 {
        0..=4 => 0.10,
        5..=9 => 0.15,
        10..=14 => 0.25,
        15..=29 => 0.40,
        30..=44 => 0.65,
        45..=59 => 0.75,
        60..=89 => 0.80,
        _ => 0.90,
    };
    0.55 / (na * na) + 2.2 / (m.max(1.0) * na)
}

/// The green plane at full resolution (Bayer: the green pixels as they are, the others the mean of their 4
/// green neighbours; anything else: as it is).
fn green(s: &Sensor) -> Vec<f32> {
    let (w, h) = (s.w, s.h);
    let bayer = s.fmt.starts_with("bayer");
    // green where x + y is odd for RGGB / BGGR, even for GRBG / GBRG
    let odd = matches!(s.fmt.get(6..8), Some("rg") | Some("bg"));
    let mut g = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if !bayer || ((x + y) % 2 == 1) == odd {
                g[i] = s.v[i] as f32;
            } else {
                let (mut a, mut n) = (0f32, 0f32);
                if x > 0 { a += s.v[i - 1] as f32; n += 1.0; }
                if x + 1 < w { a += s.v[i + 1] as f32; n += 1.0; }
                if y > 0 { a += s.v[i - w] as f32; n += 1.0; }
                if y + 1 < h { a += s.v[i + w] as f32; n += 1.0; }
                g[i] = a / n.max(1.0);
            }
        }
    }
    g
}

/// Sharpness of a frame (dimensionless, larger is sharper): Tenengrad over the detailed quarter of the frame.
pub fn sharpness(s: &Sensor) -> f64 {
    let (w, h) = (s.w, s.h);
    if w < 8 || h < 8 {
        return 0.0;
    }
    let g = green(s);
    let mean = g.iter().map(|v| *v as f64).sum::<f64>() / g.len() as f64;
    // squared Sobel gradient
    let mut e = vec![0f32; w * h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            let gx = (g[i - w + 1] + 2.0 * g[i + 1] + g[i + w + 1]) - (g[i - w - 1] + 2.0 * g[i - 1] + g[i + w - 1]);
            let gy = (g[i + w - 1] + 2.0 * g[i + w] + g[i + w + 1]) - (g[i - w - 1] + 2.0 * g[i - w] + g[i - w + 1]);
            e[i] = gx * gx + gy * gy;
        }
    }
    // the sensor's noise (Immerkaer: a kernel that cancels smooth picture, |result| averaged); its Sobel
    // gradient squared averages 24 sigma^2: below 4 times that is noise
    let (mut acc, mut n) = (0f64, 0f64);
    for y in (1..h - 1).step_by(3) {
        for x in (1..w - 1).step_by(3) {
            let i = y * w + x;
            let l = g[i - w - 1] - 2.0 * g[i - w] + g[i - w + 1] - 2.0 * g[i - 1] + 4.0 * g[i] - 2.0 * g[i + 1] + g[i + w - 1] - 2.0 * g[i + w] + g[i + w + 1];
            acc += l.abs() as f64;
            n += 1.0;
        }
    }
    let sigma = (std::f64::consts::PI / 2.0).sqrt() / 6.0 * acc / n.max(1.0);
    let thr = (4.0 * 24.0 * sigma * sigma) as f32;
    // 8 x 6 blocks; the quarter with most detail decides (the background does not dilute the peak)
    let (bx, by) = (8usize, 6usize);
    let mut blocks = vec![0f64; bx * by];
    for y in 1..h - 1 {
        let r = (y * by / h).min(by - 1) * bx;
        for x in 1..w - 1 {
            let v = e[y * w + x];
            if v > thr {
                blocks[r + (x * bx / w).min(bx - 1)] += v as f64;
            }
        }
    }
    blocks.sort_by(|a, b| b.partial_cmp(a).unwrap());
    let top = blocks.len() / 4;
    let per = (w * h) as f64 / (bx * by) as f64;
    let t = blocks[..top.max(1)].iter().sum::<f64>() / (top.max(1) as f64 * per);
    t / mean.max(1.0).powi(2) * 1e2
}

/// The peak of sharpness through three points (z, s): a parabola through ln s, i.e. a Gaussian.
fn peak(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> Option<f64> {
    let (la, lb, lc) = (a.1.max(1e-12).ln(), b.1.max(1e-12).ln(), c.1.max(1e-12).ln());
    let d = (a.0 - b.0) * (a.0 - c.0) * (b.0 - c.0);
    if d.abs() < 1e-12 {
        return None;
    }
    let p = (c.0 * (lb - la) + b.0 * (la - lc) + a.0 * (lc - lb)) / d;
    let q = (c.0 * c.0 * (la - lb) + b.0 * b.0 * (lc - la) + a.0 * a.0 * (lb - lc)) / d;
    if p >= 0.0 {
        return None; // not a maximum
    }
    let z = -q / (2.0 * p);
    let (lo, hi) = (a.0.min(b.0).min(c.0), a.0.max(b.0).max(c.0));
    Some(z.clamp(lo, hi))
}

/// Frames of one place at different z merged: each 2x2 cell from the frame where the green detail round it
/// (a 17 px box) is largest.
fn stack(frames: &[&Sensor]) -> Sensor {
    let (w, h) = (frames[0].w, frames[0].h);
    let r = 8usize;
    let maps: Vec<Vec<f32>> = frames.iter().map(|f| {
        let g = green(f);
        let mut d = vec![0f32; w * h];
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let i = y * w + x;
                d[i] = (4.0 * g[i] - g[i - 1] - g[i + 1] - g[i - w] - g[i + w]).abs();
            }
        }
        // box sum through an integral image
        let mut ii = vec![0f64; (w + 1) * (h + 1)];
        for y in 0..h {
            let mut row = 0f64;
            for x in 0..w {
                row += d[y * w + x] as f64;
                ii[(y + 1) * (w + 1) + x + 1] = ii[y * (w + 1) + x + 1] + row;
            }
        }
        let mut out = vec![0f32; (w / 2) * (h / 2)];
        for cy in 0..h / 2 {
            for cx in 0..w / 2 {
                let (x0, y0) = ((2 * cx).saturating_sub(r), (2 * cy).saturating_sub(r));
                let (x1, y1) = ((2 * cx + 2 + r).min(w), (2 * cy + 2 + r).min(h));
                let s = ii[y1 * (w + 1) + x1] - ii[y0 * (w + 1) + x1] - ii[y1 * (w + 1) + x0] + ii[y0 * (w + 1) + x0];
                out[cy * (w / 2) + cx] = s as f32;
            }
        }
        out
    }).collect();
    let mut v = frames[0].v.clone();
    for cy in 0..h / 2 {
        for cx in 0..w / 2 {
            let c = cy * (w / 2) + cx;
            let k = (0..frames.len()).max_by(|&a, &b| maps[a][c].partial_cmp(&maps[b][c]).unwrap()).unwrap_or(0);
            if k != 0 {
                for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    let i = (2 * cy + dy) * w + 2 * cx + dx;
                    v[i] = frames[k].v[i];
                }
            }
        }
    }
    Sensor { w, h, bits: frames[0].bits, fmt: frames[0].fmt.clone(), v }
}

#[allow(dead_code)]
fn sharpness_laplacian(s: &Sensor) -> f64 {
    let (g, w, h) = s.grey2();
    if w < 3 || h < 3 {
        return 0.0;
    }
    let mean = g.iter().map(|v| *v as f64).sum::<f64>() / g.len() as f64;
    let (mut s1, mut s2, mut n) = (0f64, 0f64, 0f64);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            let l = (4.0 * g[i] - g[i - 1] - g[i + 1] - g[i - w] - g[i + w]) as f64;
            s1 += l;
            s2 += l * l;
            n += 1.0;
        }
    }
    let var = s2 / n - (s1 / n).powi(2);
    var / mean.max(1.0).powi(2) * 1e4
}

#[derive(Clone)]
pub struct Settings {
    pub on: bool,
    /// look for focus when a frame is less sharp than this part of the last sharp ones
    pub drop: f64,
    /// how far from where the frame started it may look, um
    pub max_um: f64,
    pub settle_ms: f64,
    /// z never leaves +- this from where it started (the scan's start, or here for the focus button); 0: no limit
    pub window_um: f64,
    pub mode: Mode,
    /// the objective's depth of field, um: the steps of the search
    pub dof_um: f64,
}

pub struct Shot {
    pub frame: Arc<Packed>,
    pub sensor: Sensor,
    pub z: f64,
    pub sharpness: f64,
    /// frames taken to find focus (0: none needed)
    pub probes: usize,
}

pub struct Focus {
    pub s: Settings,
    /// sharpness of the last sharp frames
    recent: VecDeque<f64>,
    /// x, y, z, sharpness of every frame of this scan
    pub points: Vec<[f64; 4]>,
    /// frames since a search that found nothing better (a plain area: do not search at every frame of it)
    since_plain: usize,
    /// frames since the last search (Precise: one every few frames)
    since_search: usize,
    csv: Option<std::fs::File>,
    surface: Option<std::fs::File>,
    tag: String,
    /// the z the window is around (set by the caller: where it started)
    pub center: Option<f64>,
}

impl Focus {
    pub fn new(s: Settings, scan_dir: &std::path::Path, surface: Option<PathBuf>, tag: &str) -> Focus {
        let _ = std::fs::create_dir_all(scan_dir);
        let csv = std::fs::File::create(scan_dir.join("focus.csv")).ok().map(|mut f| {
            let _ = writeln!(f, "x_um,y_um,z_um,sharpness,probes");
            f
        });
        let surface = surface.and_then(|p| {
            let new = !p.exists();
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p).ok()?;
            if new {
                let _ = writeln!(f, "x_um,y_um,z_um,sharpness,scan");
            }
            Some(f)
        });
        Focus { s, recent: VecDeque::new(), points: vec![], since_plain: 99, since_search: 99, csv, surface, tag: tag.into(), center: None }
    }

    /// Where z should be at (x, y): the plane through the points so far (3 or more, spread out), else the
    /// nearest point, else `z0`.
    /// Within the window around where it started?
    fn ok(&self, z: f64) -> bool {
        match self.center {
            Some(c) if self.s.window_um > 0.0 => (z - c).abs() <= self.s.window_um + 1e-9,
            _ => true,
        }
    }

    /// z brought into the window.
    pub fn clamp(&self, z: f64) -> f64 {
        match self.center {
            Some(c) if self.s.window_um > 0.0 => z.clamp(c - self.s.window_um, c + self.s.window_um),
            _ => z,
        }
    }

    pub fn predict(&self, x: f64, y: f64, z0: f64) -> f64 {
        self.clamp(self.predict_free(x, y, z0))
    }

    fn predict_free(&self, x: f64, y: f64, z0: f64) -> f64 {
        // autofocus off: z stays where it was when the scan began
        if !self.s.on {
            return z0;
        }
        let ps: Vec<&[f64; 4]> = self.points.iter().collect();
        if ps.len() >= 3 {
            // least squares z = a x + b y + c, around the points' centre
            let n = ps.len() as f64;
            let (mx, my, mz) = (ps.iter().map(|p| p[0]).sum::<f64>() / n, ps.iter().map(|p| p[1]).sum::<f64>() / n, ps.iter().map(|p| p[2]).sum::<f64>() / n);
            let (mut sxx, mut sxy, mut syy, mut sxz, mut syz) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for p in &ps {
                let (dx, dy, dz) = (p[0] - mx, p[1] - my, p[2] - mz);
                sxx += dx * dx;
                sxy += dx * dy;
                syy += dy * dy;
                sxz += dx * dz;
                syz += dy * dz;
            }
            let det = sxx * syy - sxy * sxy;
            if det > 1e-6 * (sxx * syy).max(1e-12) && sxx > 1.0 && syy > 1.0 {
                let a = (sxz * syy - syz * sxy) / det;
                let b = (syz * sxx - sxz * sxy) / det;
                return mz + a * (x - mx) + b * (y - my);
            }
        }
        ps.iter().min_by(|p, q| ((p[0] - x).powi(2) + (p[1] - y).powi(2)).partial_cmp(&((q[0] - x).powi(2) + (q[1] - y).powi(2))).unwrap())
            .map(|p| p[2]).unwrap_or(z0)
    }

    fn take(&self, link: &Link, x: f64, y: f64, z: f64) -> Result<(Arc<Packed>, Sensor, f64), String> {
        let f = link.snap(json!({"x": x, "y": y, "z": z, "settle_ms": self.s.settle_ms}))?;
        let s = pixels::unpack(&f.meta, &f.data)?;
        let sh = sharpness(&s);
        Ok((f, s, sh))
    }

    /// A frame at (x, y), in focus if focus can be found. `stop`: checked between probes.
    pub fn shot(&mut self, link: &Link, x: f64, y: f64, z_guess: f64, stop: &dyn Fn() -> bool) -> Result<Shot, String> {
        let z_guess = self.clamp(z_guess);
        let dof = self.s.dof_um.max(0.2);
        let (f0, s0, sh0) = self.take(link, x, y, z_guess)?;
        let reference = {
            let mut r: Vec<f64> = self.recent.iter().copied().collect();
            r.sort_by(|a, b| a.partial_cmp(b).unwrap());
            r.get(r.len() / 2).copied()
        };
        // Fast: only clearly blurred frames; Precise / Stacked: a small drop already, and every 4th frame
        let drop = match self.s.mode {
            Mode::Fast => self.s.drop,
            _ => self.s.drop.max(0.9),
        };
        let blurred = match reference {
            None => true, // the first frame: find focus once
            Some(r) => sh0 < drop * r,
        };
        let periodic = self.s.mode != Mode::Fast && self.since_search >= 4;
        let mut samples: Vec<(f64, f64, Arc<Packed>, Sensor)> = vec![(z_guess, sh0, f0, s0)];
        let mut probes = 0;
        let mut good = !blurred;
        let want = self.s.on && (blurred || periodic) && (self.since_plain >= 3 || periodic);
        if want {
            self.since_search = 0;
            // 1. far out of focus: climb in growing steps until something is sharper
            let mut centre = z_guess;
            let fast = self.s.mode == Mode::Fast;
            let grow: Vec<f64> = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0].iter().map(|k| k * dof).filter(|d| *d <= self.s.max_um).collect();
            let first_close = if fast { true } else { !blurred || reference.is_some_and(|r| sh0 > 0.5 * r) };
            if blurred && (fast || !first_close) {
                let mut found = None;
                'grow: for d in &grow {
                    for z in [z_guess + d, z_guess - d] {
                        if stop() {
                            return Err("stopped".into());
                        }
                        if !self.ok(z) {
                            continue;
                        }
                        let (f, s, sh) = self.take(link, x, y, z)?;
                        probes += 1;
                        samples.push((z, sh, f, s));
                    }
                    let b = samples.iter().map(|q| q.1).fold(0.0, f64::max);
                    if b > sh0 * 1.05 {
                        found = Some(*d);
                        break 'grow;
                    }
                }
                if let Some(d) = found {
                    let best_z = samples.iter().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).unwrap().0;
                    let dir = (best_z - z_guess).signum();
                    // on while it gets sharper
                    let mut zb = best_z;
                    for _ in 0..8 {
                        let z = zb + dir * d;
                        if (z - z_guess).abs() > self.s.max_um || !self.ok(z) || stop() {
                            break;
                        }
                        let (f, s, sh) = self.take(link, x, y, z)?;
                        probes += 1;
                        let better = sh > samples.iter().map(|q| q.1).fold(0.0, f64::max);
                        samples.push((z, sh, f, s));
                        if better { zb = z; } else { break; }
                    }
                    centre = zb;
                    if fast {
                        // halving the step down to half a depth of field
                        let mut step = d / 2.0;
                        while step >= dof / 2.0 && !stop() {
                            for z in [centre + step, centre - step] {
                                if !self.ok(z) {
                                    continue;
                                }
                                let (f, s, sh) = self.take(link, x, y, z)?;
                                probes += 1;
                                samples.push((z, sh, f, s));
                            }
                            centre = samples.iter().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).unwrap().0;
                            step /= 2.0;
                        }
                    }
                } else {
                    // nothing sharper anywhere: a plain spot
                    self.since_plain = 0;
                }
            }
            // 2. Precise / Stacked: 5 frames half a depth of field apart round the centre, from the top down
            //    (the window moves on if the peak is at its edge)
            if !fast && self.since_plain != 0 {
                let step = dof / 2.0;
                let mut lo = centre - 2.0 * step;
                let mut hi = centre + 2.0 * step;
                for _ in 0..4 {
                    let mut z = hi;
                    while z >= lo - 1e-9 {
                        if stop() {
                            return Err("stopped".into());
                        }
                        let near = samples.iter().any(|q| (q.0 - z).abs() < step / 4.0);
                        if self.ok(z) && !near {
                            let (f, s, sh) = self.take(link, x, y, z)?;
                            probes += 1;
                            samples.push((z, sh, f, s));
                        }
                        z -= step;
                    }
                    let bz = samples.iter().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).unwrap().0;
                    if bz >= hi - step / 2.0 && (bz + 2.0 * step - z_guess).abs() <= self.s.max_um && self.ok(bz + 2.0 * step) {
                        lo = hi + step;
                        hi += 2.0 * step;
                    } else if bz <= lo + step / 2.0 && (bz - 2.0 * step - z_guess).abs() <= self.s.max_um && self.ok(bz - 2.0 * step) {
                        hi = lo - step;
                        lo -= 2.0 * step;
                    } else {
                        break;
                    }
                }
            }
            // 3. the peak: a Gaussian through the best and its two neighbours; a frame there, from below
            samples.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            let (bi, _) = samples.iter().enumerate().max_by(|a, b| a.1 .1.partial_cmp(&b.1 .1).unwrap()).unwrap();
            let (smax, smin) = (samples[bi].1, samples.iter().map(|q| q.1).fold(f64::MAX, f64::min));
            if smax < smin * 1.05 {
                // flat: nothing to focus on here
                self.since_plain = 0;
            } else {
                self.since_plain = 99;
                good = true;
                if bi > 0 && bi + 1 < samples.len() {
                    let (a, b, c) = ((samples[bi - 1].0, samples[bi - 1].1), (samples[bi].0, samples[bi].1), (samples[bi + 1].0, samples[bi + 1].1));
                    if let Some(zp) = peak(a, b, c) {
                        if (zp - b.0).abs() > dof / 8.0 && self.ok(zp) && !stop() {
                            // coming from below: from the lowest sample up (the last probe was the lowest in
                            // Precise; otherwise one step under first)
                            let last = samples.iter().map(|q| q.0).fold(f64::MAX, f64::min);
                            if zp < last + 1e-9 || self.s.mode == Mode::Fast {
                                let _ = self.take(link, x, y, zp - dof)?;
                                probes += 1;
                            }
                            let (f, s, sh) = self.take(link, x, y, zp)?;
                            probes += 1;
                            if sh >= 0.97 * b.1 {
                                samples.push((zp, sh.max(b.1), f, s));
                            }
                        }
                    }
                }
            }
        } else {
            self.since_plain += 1;
            self.since_search += 1;
        }
        // the frame kept: the last one at the peak if taken, else the sharpest
        let k = if good {
            let last = samples.len() - 1;
            let bmax = samples.iter().map(|q| q.1).fold(0.0, f64::max);
            if want && samples[last].1 >= 0.97 * bmax { last } else { samples.iter().enumerate().max_by(|a, b| a.1 .1.partial_cmp(&b.1 .1).unwrap()).unwrap().0 }
        } else {
            // nothing better found: the frame where it was (taken again if the stage moved away)
            samples.iter().position(|q| (q.0 - z_guess).abs() < 1e-9).unwrap_or(0)
        };
        let (zk, mut shk, mut frame, mut sensor) = samples.swap_remove(k);
        if !good && probes > 0 {
            let (f, s, sh) = self.take(link, x, y, z_guess)?;
            frame = f;
            sensor = s;
            shk = sh;
        }
        // Stacked: half a depth of field either side, merged
        if self.s.on && self.s.mode == Mode::Stacked && good && !stop() {
            let mut others = vec![];
            for z in [zk - dof / 2.0, zk + dof / 2.0] {
                if self.ok(z) {
                    let (_, s, _) = self.take(link, x, y, z)?;
                    probes += 1;
                    others.push(s);
                }
            }
            // back to the peak (the frame's metadata says so)
            if !others.is_empty() {
                let mut all: Vec<&Sensor> = vec![&sensor];
                all.extend(others.iter());
                sensor = stack(&all);
                shk = sharpness(&sensor);
            }
        }
        if good {
            self.recent.push_back(shk);
            if self.recent.len() > 12 {
                self.recent.pop_front();
            }
        }
        let z = frame.xyz()[2];
        self.points.push([x, y, z, shk]);
        if let Some(c) = self.csv.as_mut() {
            let _ = writeln!(c, "{x:.3},{y:.3},{z:.3},{shk:.4},{probes}");
        }
        if let Some(c) = self.surface.as_mut() {
            let _ = writeln!(c, "{x:.3},{y:.3},{z:.3},{shk:.4},{}", self.tag);
        }
        Ok(Shot { frame, sensor, z, sharpness: shk, probes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sharper_scores_higher_and_light_does_not_matter() {
        let (w, h) = (200, 160);
        let mk = |blur: usize, gain: f64| {
            let mut v = vec![0u16; w * h];
            for y in 0..h {
                for x in 0..w {
                    // stripes, box-blurred by `blur`
                    let mut s = 0.0;
                    for k in 0..=blur {
                        s += if ((x + k) / 6) % 2 == 0 { 180.0 } else { 60.0 };
                    }
                    v[y * w + x] = (gain * s / (blur + 1) as f64) as u16;
                }
            }
            Sensor { w, h, bits: 8, fmt: "mono8".into(), v }
        };
        let (a, b, c) = (sharpness(&mk(0, 1.0)), sharpness(&mk(5, 1.0)), sharpness(&mk(0, 0.5)));
        assert!(a > 3.0 * b, "{a} {b}");
        assert!((a - c).abs() < 0.05 * a, "{a} {c}");
    }

    #[test]
    fn the_peak_of_a_gaussian() {
        let g = |z: f64| (-(z - 1.3f64).powi(2) / 8.0).exp() * 5.0;
        let p = super::peak((-1.0, g(-1.0)), (1.0, g(1.0)), (3.0, g(3.0))).unwrap();
        assert!((p - 1.3).abs() < 1e-9, "{p}");
    }

    #[test]
    fn a_stack_takes_each_place_from_its_sharp_frame() {
        // left half sharp in a, right half sharp in b: the merge is sharper than either
        let (w, h) = (160, 120);
        let mk = |sharp_left: bool| {
            let mut v = vec![0u16; w * h];
            for y in 0..h {
                for x in 0..w {
                    let sharp = (x < w / 2) == sharp_left;
                    let edge = if ((x / 5) + (y / 5)) % 2 == 0 { 200.0 } else { 50.0 };
                    v[y * w + x] = if sharp { edge as u16 } else { 125 };
                }
            }
            Sensor { w, h, bits: 8, fmt: "mono8".into(), v }
        };
        let (a, b) = (mk(true), mk(false));
        let m = super::stack(&[&a, &b]);
        // away from the middle each side comes from the frame sharp there
        for y in 0..h {
            for x in (0..w / 2 - 12).chain(w / 2 + 12..w) {
                let want = if x < w / 2 { a.v[y * w + x] } else { b.v[y * w + x] };
                assert_eq!(m.v[y * w + x], want, "{x},{y}");
            }
        }
    }

    #[test]
    fn depth_of_field() {
        assert!((super::dof_um("10x") - 9.7).abs() < 0.3);
        assert!(super::dof_um("50x") < 1.2 && super::dof_um("100x") < 0.8);
    }

    #[test]
    fn surface_plane() {
        let mut f = Focus { s: Settings { on: true, drop: 0.7, max_um: 100.0, settle_ms: 0.0, window_um: 0.0, mode: Mode::Precise, dof_um: 9.0 }, recent: VecDeque::new(), points: vec![], since_plain: 99, since_search: 99, csv: None, surface: None, tag: String::new(), center: None };
        for (x, y) in [(0.0, 0.0), (100.0, 0.0), (0.0, 100.0), (100.0, 100.0)] {
            f.points.push([x, y, 5.0 + 0.02 * x - 0.01 * y, 1.0]);
        }
        assert!((f.predict(300.0, 200.0, 0.0) - (5.0 + 6.0 - 2.0)).abs() < 1e-9);
    }
}
