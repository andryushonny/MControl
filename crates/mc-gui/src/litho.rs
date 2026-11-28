//! The lithography drawings the crosses come from, kept in the program: every outline of the original DXF as a
//! flat polyline (blocks exploded, arcs to points, hatches to their boundaries; made by litho/flatten.py), in the
//! drawing's own coordinates, the same as the export's. Goes under the pictures in the exported DXF.

use crate::geom::P2;

static OPT: &[u8] = include_bytes!("litho/opt.zst");
static EL: &[u8] = include_bytes!("litho/el.zst");

pub struct Outline {
    pub layer: String,
    pub closed: bool,
    pub pts: Vec<P2>,
}

/// The drawing of a built-in design, by its name ("Optical ..." / "E-beam ..."); None for any other.
pub fn key(design_name: &str) -> Option<&'static str> {
    let n = design_name.to_ascii_lowercase();
    if n.contains("opt_7x7") || n.starts_with("optical") {
        Some("opt")
    } else if n.contains("el_lit") || n.starts_with("e-beam") {
        Some("el")
    } else {
        None
    }
}

/// Every outline of drawing `key`, with its box; unpacked once.
fn all(key: &str) -> &'static [(Outline, P2, P2)] {
    use std::sync::OnceLock;
    static A: OnceLock<Vec<(Outline, P2, P2)>> = OnceLock::new();
    static B: OnceLock<Vec<(Outline, P2, P2)>> = OnceLock::new();
    match key {
        "opt" => A.get_or_init(|| parse(OPT)),
        "el" => B.get_or_init(|| parse(EL)),
        _ => &[],
    }
}

/// The outlines of drawing `key` whose box meets [lo, hi].
pub fn outlines(key: &str, lo: P2, hi: P2) -> Vec<Outline> {
    all(key)
        .iter()
        .filter(|(_, a, b)| !(b[0] < lo[0] || b[1] < lo[1] || a[0] > hi[0] || a[1] > hi[1]))
        .map(|(o, _, _)| Outline { layer: o.layer.clone(), closed: o.closed, pts: o.pts.clone() })
        .collect()
}

fn parse(data: &[u8]) -> Vec<(Outline, P2, P2)> {
    let Ok(text) = zstd::stream::decode_all(data) else { return vec![] };
    let text = String::from_utf8_lossy(&text);
    let mut out = vec![];
    let mut layer = String::new();
    for l in text.lines() {
        if let Some(n) = l.strip_prefix("L ") {
            layer = n.trim().to_string();
            continue;
        }
        let v: Vec<&str> = l.split_ascii_whitespace().collect();
        if v.len() < 2 {
            continue;
        }
        let xs: Vec<f64> = v[2..].iter().filter_map(|q| q.parse().ok()).collect();
        let pts: Vec<P2> = xs.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
        if pts.len() < 2 {
            continue;
        }
        let (mut a, mut b) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in &pts {
            a = [a[0].min(p[0]), a[1].min(p[1])];
            b = [b[0].max(p[0]), b[1].max(p[1])];
        }
        out.push((Outline { layer: layer.clone(), closed: v[0] == "1", pts }, a, b));
    }
    out
}

fn inside(p: P2, poly: &[P2]) -> bool {
    let mut c = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            c = !c;
        }
    }
    c
}

fn blur(v: &mut [f64], n: usize) {
    for _ in 0..2 {
        let s = v.to_vec();
        for y in 0..n {
            for x in 0..n {
                let (mut a, mut k) = (0.0, 0.0);
                for dy in -1i64..=1 {
                    for dx in -1i64..=1 {
                        let (xx, yy) = (x as i64 + dx, y as i64 + dy);
                        if xx >= 0 && yy >= 0 && (xx as usize) < n && (yy as usize) < n {
                            a += s[yy as usize * n + xx as usize];
                            k += 1.0;
                        }
                    }
                }
                v[y * n + x] = a / k;
            }
        }
    }
}

/// How much the map round these crosses looks like the drawing there if the crosses are where lattice `l`
/// puts them (the numbers next to each cross are not symmetric: a lattice mirrored against the sample scores
/// low): the mean correlation, -1..1. `grey`: the map's brightness at a stage point (None: no picture).
pub fn likeness(key: &str, d: &crate::project::Design, l: &crate::geom::Lattice, crosses: &[[i32; 2]], step_um: f64, grey: &dyn Fn(P2) -> Option<f64>) -> Option<f64> {
    let half_um = 18.0;
    let h = (half_um / step_um).round().max(8.0) as i64;
    let n = (2 * h + 1) as usize;
    let mut scores = vec![];
    for c in crosses {
        let at = d.at(c[0] as f64, c[1] as f64);
        let polys: Vec<Outline> = outlines(key, [at[0] - half_um - 2.0, at[1] - half_um - 2.0], [at[0] + half_um + 2.0, at[1] + half_um + 2.0]).into_iter().filter(|o| o.closed).collect();
        if polys.is_empty() {
            continue;
        }
        let (mut g, mut m) = (vec![0.0; n * n], vec![0.0; n * n]);
        let mut ok = true;
        'px: for iy in 0..n {
            for ix in 0..n {
                let (dx, dy) = ((ix as i64 - h) as f64 * step_um, (h - iy as i64) as f64 * step_um);
                let s = l.at(c[0] as f64 + dx / d.pitch[0], c[1] as f64 + dy / d.pitch[1]);
                match grey(s) {
                    Some(v) => g[iy * n + ix] = v,
                    None => {
                        ok = false;
                        break 'px;
                    }
                }
                let q = [at[0] + dx, at[1] + dy];
                if polys.iter().any(|o| inside(q, &o.pts)) {
                    m[iy * n + ix] = 1.0;
                }
            }
        }
        if !ok {
            continue;
        }
        // the structures differ from the background (bright with dark rims): how far from the median
        let mut srt = g.clone();
        srt.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let med = srt[srt.len() / 2];
        for v in g.iter_mut() {
            *v = (*v - med).abs();
        }
        blur(&mut g, n);
        blur(&mut m, n);
        let (mg, mm) = (g.iter().sum::<f64>() / g.len() as f64, m.iter().sum::<f64>() / m.len() as f64);
        let (mut sgm, mut sgg, mut smm) = (0.0, 0.0, 0.0);
        for i in 0..g.len() {
            let (a, b) = (g[i] - mg, m[i] - mm);
            sgm += a * b;
            sgg += a * a;
            smm += b * b;
        }
        if sgg > 0.0 && smm > 0.0 {
            scores.push(sgm / (sgg * smm).sqrt());
        }
    }
    (!scores.is_empty()).then(|| scores.iter().sum::<f64>() / scores.len() as f64)
}

#[cfg(test)]
mod tests {
    #[test]
    fn crosses_where_the_designs_say() {
        // cross (1,1) of each drawing: outlines within a few um of the design's origin
        for (k, o) in [("opt", [-3372.4, -3364.48]), ("el", [-2528.144, -2436.398])] {
            let near = super::outlines(k, [o[0] - 3.0, o[1] - 3.0], [o[0] + 3.0, o[1] + 3.0]);
            assert!(!near.is_empty(), "{k}");
        }
    }

    /// The map drawn from the drawing itself (a lattice of the right hand): the right hand scores high, the
    /// mirrored one low.
    #[test]
    fn the_hand_from_the_numbers() {
        use crate::geom::{Lattice, P2};
        let d = crate::project::Design::builtins()[0].clone();
        // stage = drawing turned a little and moved; the stage mirrored in y
        let to_stage = |q: P2| [0.999 * q[0] + 0.03 * q[1] + 100.0, 0.03 * q[0] - 0.999 * q[1] + 50.0];
        let marks: Vec<(P2, [i32; 2])> = [[5, 7], [6, 7]].iter().map(|k| (to_stage(d.at(k[0] as f64, k[1] as f64)), *k)).collect();
        // the map: bright where the drawing has structure (grey answers at stage points: back to the drawing)
        let polys = super::outlines("opt", [-3372.4 + 600.0, -3364.48 + 1000.0], [-3372.4 + 1400.0, -3364.48 + 1400.0]);
        let back = |s: P2| -> P2 {
            // inverse of to_stage
            let (x, y) = (s[0] - 100.0, s[1] - 50.0);
            let det = 0.999 * -0.999 - 0.03 * 0.03;
            [(-0.999 * x - 0.03 * y) / det, (-0.03 * x + 0.999 * y) / det]
        };
        let grey = |s: P2| -> Option<f64> {
            let q = back(s);
            Some(if polys.iter().any(|o| o.closed && super::inside(q, &o.pts)) { 200.0 } else { 120.0 })
        };
        let score = |h: f64| {
            let l = Lattice::fit_square_hand(&marks, Some(h), true).unwrap();
            super::likeness("opt", &d, &l, &[[5, 7], [6, 7]], 0.43, &grey).unwrap()
        };
        let (right, wrong) = (score(-1.0), score(1.0));
        assert!(right > 0.8 && wrong < right - 0.2, "right {right} wrong {wrong}");
    }
}
