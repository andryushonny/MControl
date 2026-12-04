//! Focus during scans. Every frame gets a sharpness: the squared Sobel gradient of the full-resolution green plane
//! above the sensor's noise (taken off block by block), averaged over the quarter of the frame with most detail, over the squared mean
//! brightness (light and exposure do not change it).
//!
//! Finding focus is a sweep, not a climb: frames from the top of a z range down to its bottom, one step apart, and
//! the sharpest of all of them wins: a small bump on the way (a second surface, dust on the cover) cannot hold
//! the search. The range grows (doubling) while the sharpest frame is at its edge or nothing stands out, up to the
//! limit; then a fine sweep round the best, the peak from a parabola through ln(sharpness), and the frame taken
//! there, approached from above as every frame of the sweeps was (z backlash is the same for all of them).
//! Steps, range, how often and how strict are all in Settings (Detailed), per project: the defaults come from
//! the objective's depth of field, which is an estimate.
//!
//!  * Fast: a sweep only when a frame is clearly less sharp than the last sharp ones.
//!  * Precise: besides, a small sweep (5 fine steps) every few frames, following the surface.
//!
//! The gate: the frame kept must be nearly as sharp as the best frame of the sweep at this place, else it is
//! taken again (the stage had not settled, z slipped); after the retries the sweep's own sharpest frame is kept.
//! Focus still at the edge of the whole range: the scan pauses and asks the operator (Settings).
//! Every frame's x, y, z and sharpness are kept (focus.csv by the scan, surface.csv for the project).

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
    #[serde(alias = "Stacked")]
    Precise,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Fast, Mode::Precise];
    pub fn name(&self) -> &'static str {
        match self {
            Mode::Fast => "Fast",
            Mode::Precise => "Precise",
        }
    }
    pub fn help(&self) -> &'static str {
        match self {
            Mode::Fast => "only clearly blurred frames are refocused, by climbing in z: hardly slower than no autofocus",
            Mode::Precise => "every few frames and whenever sharpness drops: 5 frames around the expected z, the peak fitted to a tenth of the depth of field; about 1 s more per refocus",
        }
    }
}

/// What "sharp" means for the autofocus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Metric {
    /// part of the frame's spectrum above a cut (experiment 05: the clear peak, light does not move it)
    #[default]
    Hifrac,
    /// squared Sobel gradient above the noise, over the squared brightness
    Sobel,
    /// variance of the Laplacian, over the squared brightness
    Laplace,
}

impl Metric {
    pub const ALL: [Metric; 3] = [Metric::Hifrac, Metric::Sobel, Metric::Laplace];
    pub fn name(&self) -> &'static str {
        match self {
            Metric::Hifrac => "hifrac",
            Metric::Sobel => "sobel",
            Metric::Laplace => "laplace",
        }
    }
    pub fn help(&self) -> &'static str {
        match self {
            Metric::Hifrac => "power of the spectrum above the cut over all of it (k > 0.005): brightness cancels. Best in experiment 05",
            Metric::Sobel => "gradient energy above the noise, over brightness squared (the old one)",
            Metric::Laplace => "variance of the Laplacian over brightness squared",
        }
    }
}

/// Part of the power above `k_cut` (cycles per pixel of the 2x2-binned frame) in all of it above 0.005:
/// P_high / P_total. Defocus multiplies the spectrum by |OTF(k)|^2, which takes the high k first; a gain on
/// the frame cancels, an offset goes with the mean.
pub fn hifrac(s: &Sensor, k_cut: f64) -> f64 {
    use rustfft::{num_complex::Complex, FftPlanner};
    let (g, w, h) = s.grey2();
    if w < 16 || h < 16 {
        return 0.0;
    }
    let mean = g.iter().map(|v| *v as f64).sum::<f64>() / g.len() as f64;
    let mut a: Vec<Complex<f32>> = g.iter().map(|v| Complex::new(*v - mean as f32, 0.0)).collect();
    let mut pl = FftPlanner::<f32>::new();
    let fr = pl.plan_fft_forward(w);
    for row in a.chunks_exact_mut(w) {
        fr.process(row);
    }
    let fc = pl.plan_fft_forward(h);
    let mut col = vec![Complex::new(0f32, 0.0); h];
    let (mut hi, mut all) = (0f64, 0f64);
    let f = |i: usize, n: usize| (if i <= n / 2 { i as f64 } else { i as f64 - n as f64 }) / n as f64;
    for x in 0..w {
        for y in 0..h {
            col[y] = a[y * w + x];
        }
        fc.process(&mut col);
        let kx = f(x, w);
        for (y, c) in col.iter().enumerate() {
            let k = kx.hypot(f(y, h));
            if k > 0.005 {
                let p = c.norm_sqr() as f64;
                all += p;
                if k > k_cut {
                    hi += p;
                }
            }
        }
    }
    if all > 0.0 { hi / all } else { 0.0 }
}

/// Sharpness of a frame by the chosen metric.
pub fn sharpness_by(s: &Sensor, m: Metric, k_cut: f64) -> f64 {
    match m {
        Metric::Hifrac => hifrac(s, k_cut),
        Metric::Sobel => sharpness(s),
        Metric::Laplace => sharpness_laplacian(s),
    }
}

/// The peak of a curve: smoothed [1 2 1], then a parabola by least squares through the 5 points round its
/// maximum (the floor of hifrac makes ln-Gaussians wrong here). None: the maximum at the edge.
pub fn curve_peak(z: &[f64], v: &[f64]) -> Option<f64> {
    let n = v.len();
    if n < 5 {
        return None;
    }
    let sm: Vec<f64> = (0..n).map(|i| {
        let (a, c) = (v[i.saturating_sub(1)], v[(i + 1).min(n - 1)]);
        (a + 2.0 * v[i] + c) / 4.0
    }).collect();
    let k = (0..n).max_by(|a, b| sm[*a].partial_cmp(&sm[*b]).unwrap())?;
    if k < 2 || k + 2 >= n {
        return None;
    }
    // y = a t^2 + b t + c, t = z - z_k
    let (mut s, mut m) = ([0f64; 5], [0f64; 3]);
    for i in k - 2..=k + 2 {
        let t = z[i] - z[k];
        let mut p = 1.0;
        for j in 0..5 {
            s[j] += p;
            if j < 3 {
                m[j] += p * sm[i];
            }
            p *= t;
        }
    }
    // normal equations for (c, b, a): [[s0 s1 s2][s1 s2 s3][s2 s3 s4]]
    let mat = [[s[0], s[1], s[2]], [s[1], s[2], s[3]], [s[2], s[3], s[4]]];
    let det = |q: &[[f64; 3]; 3]| q[0][0] * (q[1][1] * q[2][2] - q[1][2] * q[2][1]) - q[0][1] * (q[1][0] * q[2][2] - q[1][2] * q[2][0]) + q[0][2] * (q[1][0] * q[2][1] - q[1][1] * q[2][0]);
    let d = det(&mat);
    if d.abs() < 1e-18 {
        return Some(z[k]);
    }
    let col = |j: usize| {
        let mut q = mat;
        for r in 0..3 {
            q[r][j] = m[r];
        }
        det(&q) / d
    };
    let (b, a) = (col(1), col(2));
    if a >= 0.0 {
        return Some(z[k]);
    }
    Some(z[k] + (-b / (2.0 * a)).clamp(z[k - 2] - z[k], z[k + 2] - z[k]))
}

/// A focus curve: frames from z0 - half to z0 + half, `step` apart, approached from below, every metric.
pub struct Curve {
    pub z0: f64,
    pub z: Vec<f64>,
    /// one row per Metric::ALL
    pub v: Vec<Vec<f64>>,
    pub metric: Metric,
    pub peak: Option<f64>,
}

/// Mean of `n` frames at the place the stage stands: the noise down by sqrt(n). Kept with 4 more bits (x16,
/// a 12-bit camera) so the mean's fraction is not rounded away; every metric is brightness-free, so the factor
/// does not matter.
fn averaged(link: &Link, first: Sensor, n: usize) -> Result<Sensor, String> {
    if n <= 1 {
        return Ok(first);
    }
    let mut acc: Vec<u32> = first.v.iter().map(|v| *v as u32).collect();
    for _ in 1..n {
        let f = link.snap(json!({}))?;
        let s = pixels::unpack(&f.meta, &f.data)?;
        if s.v.len() != acc.len() {
            return Err("frame size changed while averaging".into());
        }
        for (a, v) in acc.iter_mut().zip(&s.v) {
            *a += *v as u32;
        }
    }
    let k = if first.bits <= 12 { 16.0 } else { 1.0 };
    let v = acc.iter().map(|a| ((*a as f64 * k / n as f64).round()).min(65535.0) as u16).collect();
    Ok(Sensor { w: first.w, h: first.h, bits: first.bits, fmt: first.fmt, v })
}

pub fn sweep_curve(link: &Link, x: f64, y: f64, z0: f64, half: f64, step: f64, metric: Metric, k_cut: f64, settle_ms: f64, n_avg: usize, stop: &dyn Fn() -> bool) -> Result<Curve, String> {
    let n = (half / step).round() as i64;
    let back = 2.0 * step;
    link.call(json!({"cmd": "goto", "x": x, "y": y, "z": z0 - n as f64 * step - back}))?;
    let (mut zs, mut v) = (vec![], vec![vec![]; Metric::ALL.len()]);
    for i in -n..=n {
        if stop() {
            return Err("stopped".into());
        }
        let f = link.snap(json!({"x": x, "y": y, "z": z0 + i as f64 * step, "settle_ms": settle_ms}))?;
        let s = averaged(link, pixels::unpack(&f.meta, &f.data)?, n_avg)?;
        zs.push(f.xyz()[2]);
        for (j, m) in Metric::ALL.iter().enumerate() {
            v[j].push(sharpness_by(&s, *m, k_cut));
        }
    }
    let j = Metric::ALL.iter().position(|m| *m == metric).unwrap_or(0);
    let peak = curve_peak(&zs, &v[j]);
    Ok(Curve { z0, z: zs, v, metric, peak })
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

/// Sharpness of a frame (dimensionless, larger is sharper).
pub fn sharpness(s: &Sensor) -> f64 {
    if s.w < 16 || s.h < 16 {
        return 0.0;
    }
    // full resolution: the finest detail is what tells sharp from nearly sharp
    let g = green(s);
    let (w, h) = (s.w, s.h);
    let mean = g.iter().map(|v| *v as f64).sum::<f64>() / g.len() as f64;
    // the noise (Immerkaer: a kernel that cancels smooth picture, |result| averaged); the Sobel gradient squared
    // of pure noise averages 24 sigma^2: that much is taken off every block, not every pixel (a hard threshold
    // per pixel threw the faint edges away with the noise)
    let (mut acc, mut n) = (0f64, 0f64);
    for y in (1..h - 1).step_by(2) {
        for x in (1..w - 1).step_by(2) {
            let i = y * w + x;
            let l = g[i - w - 1] - 2.0 * g[i - w] + g[i - w + 1] - 2.0 * g[i - 1] + 4.0 * g[i] - 2.0 * g[i + 1] + g[i + w - 1] - 2.0 * g[i + w] + g[i + w + 1];
            acc += l.abs() as f64;
            n += 1.0;
        }
    }
    let sigma = (std::f64::consts::PI / 2.0).sqrt() / 6.0 * acc / n.max(1.0);
    let floor = 24.0 * sigma * sigma;
    // 8 x 6 blocks; the quarter with most detail decides (the bare ground does not dilute it)
    let (bx, by) = (8usize, 6usize);
    let mut blocks = vec![0f64; bx * by];
    let mut count = vec![0f64; bx * by];
    for y in 1..h - 1 {
        let r = (y * by / h).min(by - 1) * bx;
        for x in 1..w - 1 {
            let i = y * w + x;
            let gx = (g[i - w + 1] + 2.0 * g[i + 1] + g[i + w + 1]) - (g[i - w - 1] + 2.0 * g[i - 1] + g[i + w - 1]);
            let gy = (g[i + w - 1] + 2.0 * g[i + w] + g[i + w + 1]) - (g[i - w - 1] + 2.0 * g[i - w] + g[i - w + 1]);
            let k = r + (x * bx / w).min(bx - 1);
            blocks[k] += (gx * gx + gy * gy) as f64;
            count[k] += 1.0;
        }
    }
    let mut v: Vec<f64> = blocks.iter().zip(&count).map(|(b, c)| (b / c.max(1.0) - floor).max(0.0)).collect();
    v.sort_by(|a, b| b.partial_cmp(a).unwrap());
    let top = (v.len() / 4).max(1);
    let t = v[..top].iter().sum::<f64>() / top as f64;
    t / mean.max(1.0).powi(2) * 1e2
}

fn smin_of(samples: &[(f64, f64, Arc<Packed>, Sensor)]) -> f64 {
    samples.iter().map(|q| q.1).fold(f64::MAX, f64::min)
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
    /// focus points set by hand for this objective (x, y, z um): each frame starts at the z they give there
    pub marks: Vec<[f64; 3]>,
    /// the sweep's steps, um (0: from the depth of field: coarse 2 x, fine 1/2 x)
    pub coarse_um: f64,
    pub fine_um: f64,
    /// Precise: a small sweep every this many frames
    pub every: usize,
    /// a frame found by a sweep must be this part of the sweep's best (0: no gate), tried again this many times
    pub gate: f64,
    pub retries: usize,
    /// scans: focus still at the edge of the whole range -> pause and ask the operator
    pub ask: bool,
    pub metric: Metric,
    /// hifrac's cut, cycles per binned pixel (per objective)
    pub k_cut: f64,
    /// the z motor's step, um: sweep steps are whole steps of it (0: any)
    pub z_motor_um: f64,
}

impl Settings {
    /// As before the sweep's own settings came: everything from the depth of field.
    pub fn plain(on: bool, drop: f64, max_um: f64, window_um: f64, mode: Mode, dof_um: f64, marks: Vec<[f64; 3]>) -> Settings {
        Settings { on, drop, max_um, settle_ms: 0.0, window_um, mode, dof_um, marks, coarse_um: 0.0, fine_um: 0.0, every: 4, gate: 0.8, retries: 2, ask: false, metric: Metric::Hifrac, k_cut: 0.15, z_motor_um: 0.0 }
    }
}

/// z at (x, y) from the focus points set by hand: the 4 nearest, weighted by 1 / distance (a point under
/// a micron away gives its own z). None without points.
pub fn z_from_marks(marks: &[[f64; 3]], x: f64, y: f64) -> Option<f64> {
    if marks.is_empty() {
        return None;
    }
    let mut d: Vec<(f64, f64)> = marks.iter().map(|m| (((m[0] - x).powi(2) + (m[1] - y).powi(2)).sqrt(), m[2])).collect();
    d.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    if d[0].0 < 1.0 {
        return Some(d[0].1);
    }
    let near = &d[..d.len().min(4)];
    let (mut sw, mut swz) = (0.0, 0.0);
    for (dist, z) in near {
        sw += 1.0 / dist;
        swz += z / dist;
    }
    Some(swz / sw)
}

pub struct Shot {
    pub frame: Arc<Packed>,
    pub sensor: Sensor,
    pub z: f64,
    pub sharpness: f64,
    /// frames taken to find focus (0: none needed)
    pub probes: usize,
    /// the sharpest frame of the whole range was at the range's edge: the surface may lie beyond it
    pub blurred: bool,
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
        if !self.s.marks.is_empty() {
            return self.predict_free(x, y, z0);
        }
        self.clamp(self.predict_free(x, y, z0))
    }

    fn predict_free(&self, x: f64, y: f64, z0: f64) -> f64 {
        // focus points set by hand win: z from the nearest of them
        if let Some(z) = z_from_marks(&self.s.marks, x, y) {
            return z;
        }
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
        let sh = sharpness_by(&s, self.s.metric, self.s.k_cut);
        Ok((f, s, sh))
    }

    /// A frame at (x, y), in focus if focus can be found. `stop`: checked between probes.
    pub fn shot(&mut self, link: &Link, x: f64, y: f64, z_guess: f64, stop: &dyn Fn() -> bool) -> Result<Shot, String> {
        let z_guess = self.clamp(z_guess);
        let dof = self.s.dof_um.max(0.2);
        let coarse = if self.s.coarse_um > 0.0 { self.s.coarse_um } else { 2.0 * dof };
        // whole motor steps: a step the motor cannot make lands twice on the same z
        let q = |v: f64| if self.s.z_motor_um > 0.0 { (v / self.s.z_motor_um).round().max(1.0) * self.s.z_motor_um } else { v };
        let coarse = q(coarse);
        let fine = q((if self.s.fine_um > 0.0 { self.s.fine_um } else { dof / 2.0 }).min(coarse));
        let range = self.s.max_um.max(coarse);
        let (f0, s0, sh0) = self.take(link, x, y, z_guess)?;
        let reference = {
            let mut r: Vec<f64> = self.recent.iter().copied().collect();
            r.sort_by(|a, b| a.partial_cmp(b).unwrap());
            r.get(r.len() / 2).copied()
        };
        let blurred = match reference {
            None => true, // the first frame: find focus once
            Some(r) => sh0 < self.s.drop * r,
        };
        let periodic = self.s.mode != Mode::Fast && self.since_search >= self.s.every.max(1);
        // a plain area (the last sweep found nothing to focus on): not swept again at each of its frames
        let want = self.s.on && ((blurred && self.since_plain >= 3) || periodic);
        let mut samples: Vec<(f64, f64, Arc<Packed>, Sensor)> = vec![(z_guess, sh0, f0, s0)];
        let mut probes = 0usize;
        let mut found = false;
        let mut beyond = false;
        let mut fin: Option<(f64, Arc<Packed>, Sensor)> = None;
        if want {
            self.since_search = 0;
            // frames from `hi` down to `lo`, `step` apart (those taken already left out)
            macro_rules! sweep {
                ($lo:expr, $hi:expr, $step:expr) => {{
                    let (lo, hi, step): (f64, f64, f64) = ($lo, $hi, $step);
                    let mut z = hi;
                    while z >= lo - 1e-9 {
                        if stop() {
                            return Err("stopped".into());
                        }
                        if self.ok(z) && !samples.iter().any(|q| (q.0 - z).abs() < step / 4.0) {
                            let (f, s, sh) = self.take(link, x, y, z)?;
                            probes += 1;
                            samples.push((z, sh, f, s));
                        }
                        z -= step;
                    }
                }};
            }
            let stats = |samples: &Vec<(f64, f64, Arc<Packed>, Sensor)>| {
                let b = samples.iter().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).unwrap();
                (b.0, b.1, samples.iter().map(|q| q.1).fold(f64::MAX, f64::min))
            };
            // something to focus on: the best frame stands out of the worst
            let ratio = if self.s.metric == Metric::Hifrac { 1.03 } else { 1.15 };
            let stands_out = |smax: f64, smin: f64| smax > ratio * smin && smax > 1e-9;
            // 1. the sweep, widening: a frame only a little blurred (or the periodic look) starts small
            let near = !blurred || reference.is_some_and(|r| sh0 > 0.5 * r);
            let (mut step, mut half) = if near { (fine, 2.0 * fine) } else { (coarse, 4.0 * coarse) };
            loop {
                sweep!(z_guess - half, z_guess + half, step);
                let (bz, smax, smin) = stats(&samples);
                let (top, bottom) = (samples.iter().map(|q| q.0).fold(f64::MIN, f64::max), samples.iter().map(|q| q.0).fold(f64::MAX, f64::min));
                let edge = bz >= top - 1e-9 || bz <= bottom + 1e-9;
                if stands_out(smax, smin) && !edge {
                    found = true;
                    break;
                }
                if half >= range - 1e-9 {
                    // the whole range seen: the best of it, if anything stands out (at the range's edge: the
                    // surface may lie beyond; the operator sees it in the log)
                    found = stands_out(smax, smin);
                    beyond = found && edge;
                    break;
                }
                // wider: with the coarse step from the second widening on
                if step < coarse && half >= 4.0 * fine {
                    step = coarse;
                }
                half = (half * 2.0).max(4.0 * step).min(range);
            }
            if !found {
                self.since_plain = 0;
            } else {
                self.since_plain = 99;
                // 2. fine, round the best
                let (bz, _, _) = stats(&samples);
                sweep!(bz - step, bz + step, fine);
                // 3. the peak (a Gaussian through the best and its neighbours), the frame there from above
                samples.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
                let (bi, _) = samples.iter().enumerate().max_by(|a, b| a.1 .1.partial_cmp(&b.1 .1).unwrap()).unwrap();
                let best = samples[bi].1;
                let mut zp = samples[bi].0;
                if bi > 0 && bi + 1 < samples.len() {
                    let (a, b, c) = ((samples[bi - 1].0, samples[bi - 1].1), (samples[bi].0, samples[bi].1), (samples[bi + 1].0, samples[bi + 1].1));
                    let fit = if self.s.metric == Metric::Hifrac { peak((a.0, a.1 - 0.9 * smin_of(&samples)), (b.0, b.1 - 0.9 * smin_of(&samples)), (c.0, c.1 - 0.9 * smin_of(&samples))) } else { peak(a, b, c) };
                    if let Some(p) = fit {
                        if self.ok(p) {
                            zp = p;
                        }
                    }
                }
                for _ in 0..=self.s.retries {
                    if stop() {
                        return Err("stopped".into());
                    }
                    // from above, as in the sweeps: first well over it, then down onto it
                    let over = zp + (2.0 * fine).max(coarse);
                    let _ = self.take(link, x, y, if self.ok(over) { over } else { zp })?;
                    let (f, s, sh) = self.take(link, x, y, zp)?;
                    probes += 2;
                    if fin.as_ref().is_none_or(|q| sh > q.0) {
                        fin = Some((sh, f, s));
                    }
                    // the gate: as sharp as the sweep's best (nearly), else once more
                    if self.s.gate <= 0.0 || sh >= self.s.gate * best {
                        break;
                    }
                }
                // still short of the gate: the sweep's own sharpest frame is kept instead (it is a real frame of
                // this place, only a fraction of a step off the peak)
                if fin.as_ref().is_some_and(|q| self.s.gate > 0.0 && q.0 < self.s.gate * best) {
                    let q = samples.swap_remove(bi);
                    fin = Some((q.1, q.2, q.3));
                }
            }
        } else {
            self.since_plain += 1;
            self.since_search += 1;
        }
        // the frame kept: the one taken at the peak; without a sweep (or nothing found) the one where it was
        let good = found || !blurred;
        let kept = fin.is_some();
        let (mut shk, mut frame, mut sensor) = match fin {
            Some(q) => q,
            None => {
                let k = samples.iter().position(|q| (q.0 - z_guess).abs() < 1e-9).unwrap_or(0);
                let q = samples.swap_remove(k);
                (q.1, q.2, q.3)
            }
        };
        if !kept && probes > 0 {
            // the stage went away for the sweep: back, and the frame again
            let (f, s, sh) = self.take(link, x, y, z_guess)?;
            frame = f;
            sensor = s;
            shk = sh;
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
        Ok(Shot { frame, sensor, z, sharpness: shk, probes, blurred: beyond })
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
    fn hifrac_sharper_and_light_free() {
        let (w, h) = (256, 200);
        let mk = |blur: usize, gain: f64| {
            let mut v = vec![0u16; w * h];
            for y in 0..h {
                for x in 0..w {
                    let mut s = 0.0;
                    for k in 0..=blur {
                        s += if ((x + k) / 16 + y / 16) % 2 == 0 { 180.0 } else { 60.0 };
                    }
                    v[y * w + x] = (gain * s / (blur + 1) as f64) as u16;
                }
            }
            Sensor { w, h, bits: 8, fmt: "mono8".into(), v }
        };
        let (a, b, c) = (hifrac(&mk(0, 1.0), 0.15), hifrac(&mk(12, 1.0), 0.15), hifrac(&mk(0, 0.5), 0.15));
        assert!(a > 1.5 * b, "{a} {b}");
        assert!((a - c).abs() < 0.02 * a, "{a} {c}");
    }

    #[test]
    fn peak_of_a_curve_with_a_floor() {
        let z: Vec<f64> = (-9..=9).map(|i| i as f64 * 5.5556).collect();
        let v: Vec<f64> = z.iter().map(|z| 0.02 + 0.01 * (-(z - 7.0f64).powi(2) / (2.0 * 30.0f64.powi(2))).exp()).collect();
        let p = curve_peak(&z, &v).unwrap();
        assert!((p - 7.0).abs() < 1.5, "{p}");
    }

    #[test]
    fn depth_of_field() {
        assert!((super::dof_um("10x") - 9.7).abs() < 0.3);
        assert!(super::dof_um("50x") < 1.2 && super::dof_um("100x") < 0.8);
    }

    #[test]
    fn surface_plane() {
        let mut f = Focus { s: Settings::plain(true, 0.7, 100.0, 0.0, Mode::Precise, 9.0, vec![]), recent: VecDeque::new(), points: vec![], since_plain: 99, since_search: 99, csv: None, surface: None, tag: String::new(), center: None };
        for (x, y) in [(0.0, 0.0), (100.0, 0.0), (0.0, 100.0), (100.0, 100.0)] {
            f.points.push([x, y, 5.0 + 0.02 * x - 0.01 * y, 1.0]);
        }
        assert!((f.predict(300.0, 200.0, 0.0) - (5.0 + 6.0 - 2.0)).abs() < 1e-9);
    }

    #[test]
    fn focus_points_by_nearest() {
        let m = [[0.0, 0.0, 10.0], [100.0, 0.0, 20.0], [0.0, 100.0, 30.0], [100.0, 100.0, 40.0], [1000.0, 1000.0, 99.0]];
        assert_eq!(z_from_marks(&m, 0.2, 0.0), Some(10.0));
        let c = z_from_marks(&m, 50.0, 50.0).unwrap();
        assert!((c - 25.0).abs() < 1e-9, "{c}"); // the 4 corners, equally far
        let e = z_from_marks(&m, 25.0, 0.0).unwrap();
        assert!(e > 10.0 && e < 20.0);
        assert_eq!(z_from_marks(&[], 1.0, 1.0), None);
    }
}
