//! Align: every stitched map is brought onto the sample's lattice before cutting, so neighbouring selections
//! meet pixel to pixel. Each map is stitched on its own and placed by the stage, which is a few um off;
//! the crosses on it are where the lattice says they are, so: find every lattice cross inside the map,
//! and fit the correction (a shift for one cross; shift, turn and scale for more) that puts them there.

use crate::cross;
use crate::geom::{self, Affine, Lattice, Rect, P2};
use crate::pixels::Rgb;

#[derive(Clone, Debug)]
pub struct Aligned {
    /// stage as the map says -> stage as the lattice says
    #[allow(dead_code)]
    pub fix: Affine,
    pub crosses: usize,
    /// what is left after the correction, um
    pub rms_um: f64,
    /// how far the correction moves the selection's centre, um
    #[allow(dead_code)]
    pub moved_um: f64,
}

/// `to_stage`: the map's own placement (map pixel -> stage), without any earlier correction.
#[allow(dead_code)]
pub fn align(l: &Lattice, rect: &Rect, map: &Rgb, to_stage: &Affine) -> Result<Aligned, String> {
    align_to(l, rect, map, to_stage, None, false)
}

/// Onto another map (the base: the selection the lattice was marked on), cross to cross: every lattice cross in
/// both selections is found on both maps, and this map is moved so its crosses lie on the base map's. Without a
/// base (or no cross in common), onto the lattice's nodes. `rigid`: shift and turn only (the same objective: its
/// scale is right), else also scale.
pub fn align_to(l: &Lattice, rect: &Rect, map: &Rgb, to_stage: &Affine, base: Option<(&Rect, &Rgb, &Affine)>, rigid: bool) -> Result<Aligned, String> {
    let umpp = to_stage.scale();
    let p = l.pitch();
    let radius_um = (0.3 * p[0].min(p[1])).min(25.0);
    let r_px = |a: &Affine| (radius_um / a.scale()).round().max(6.0) as usize;
    let _ = umpp;
    let find = |m: &Rgb, a: &Affine, near: P2| -> Option<P2> {
        let uv = a.inverse().apply(near);
        let (u, v) = cross::refine(m, uv[0], uv[1], r_px(a))?;
        let found = a.apply([u, v]);
        (geom::len(geom::sub(found, near)) < radius_um).then_some(found)
    };
    let nodes = |r: &Rect| -> Vec<P2> {
        let c = r.corners().map(|q| l.coords(q));
        let (i1, j1) = (c.iter().map(|q| q[0]).fold(f64::MIN, f64::max).floor() as i32, c.iter().map(|q| q[1]).fold(f64::MIN, f64::max).floor() as i32);
        let (i0, j0) = (c.iter().map(|q| q[0]).fold(f64::MAX, f64::min).ceil() as i32, c.iter().map(|q| q[1]).fold(f64::MAX, f64::min).ceil() as i32);
        let mut v = vec![];
        for j in j0..=j1 {
            for i in i0..=i1 {
                let n = l.at(i as f64, j as f64);
                if r.contains(n) {
                    v.push(n);
                }
            }
        }
        v
    };
    let mut pairs: Vec<(P2, P2)> = vec![];
    // cross to cross with the base map, where both have the cross
    if let Some((brect, bmap, bplace)) = base {
        for n in nodes(rect).into_iter().filter(|n| brect.contains(*n)) {
            if let (Some(a), Some(b)) = (find(map, to_stage, n), find(bmap, bplace, n)) {
                pairs.push((a, b));
            }
        }
    }
    // else onto the lattice's nodes
    if pairs.is_empty() {
        for n in nodes(rect) {
            if let Some(a) = find(map, to_stage, n) {
                pairs.push((a, n));
            }
        }
    }
    if pairs.is_empty() {
        return Err("no lattice crosses found on this map".into());
    }
    let fit = |ps: &[(P2, P2)]| if rigid { rigid_fit(ps) } else { similarity(ps) };
    // fit, drop what does not agree (a speck taken for a cross), fit again
    let mut fix = fit(&pairs);
    let res = |f: &Affine, ps: &[(P2, P2)]| ps.iter().map(|(a, b)| geom::len(geom::sub(f.apply(*a), *b))).collect::<Vec<f64>>();
    if pairs.len() >= 3 {
        let r = res(&fix, &pairs);
        let mut s = r.clone();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let lim = (3.0 * s[s.len() / 2]).max(0.5);
        let kept: Vec<(P2, P2)> = pairs.iter().zip(&r).filter(|(_, e)| **e <= lim).map(|(p, _)| *p).collect();
        if kept.len() >= 2 && kept.len() < pairs.len() {
            pairs = kept;
            fix = fit(&pairs);
        }
    }
    let r = res(&fix, &pairs);
    let rms = (r.iter().map(|e| e * e).sum::<f64>() / r.len() as f64).sqrt();
    let c = rect.center();
    Ok(Aligned { fix, crosses: pairs.len(), rms_um: rms, moved_um: geom::len(geom::sub(fix.apply(c), c)) })
}

/// The least-squares similarity (shift, turn, scale) taking the first points onto the second.
pub fn similarity_pub(ps: &[(P2, P2)]) -> Affine {
    similarity(ps)
}

/// A x = b for a symmetric positive definite A (n x n, row by row), two right-hand sides (x and y): Cholesky.
pub fn solve_spd(a: &[f64], b: &[[f64; 2]], n: usize) -> Option<Vec<[f64; 2]>> {
    let mut l = vec![0.0f64; n * n];
    for i in 0..n {
        for j in 0..=i {
            let mut s = a[i * n + j];
            for k in 0..j {
                s -= l[i * n + k] * l[j * n + k];
            }
            if i == j {
                if s <= 0.0 {
                    return None;
                }
                l[i * n + i] = s.sqrt();
            } else {
                l[i * n + j] = s / l[j * n + j];
            }
        }
    }
    let mut y = vec![[0.0f64; 2]; n];
    for i in 0..n {
        for c in 0..2 {
            let mut s = b[i][c];
            for k in 0..i {
                s -= l[i * n + k] * y[k][c];
            }
            y[i][c] = s / l[i * n + i];
        }
    }
    let mut x = vec![[0.0f64; 2]; n];
    for i in (0..n).rev() {
        for c in 0..2 {
            let mut s = y[i][c];
            for k in i + 1..n {
                s -= l[k * n + i] * x[k][c];
            }
            x[i][c] = s / l[i * n + i];
        }
    }
    Some(x)
}

/// Shift and turn (no scale) taking the first points onto the second, least squares.
/// Shift and turn (no scale) taking the first points onto the second, least squares.
pub fn rigid(ps: &[(P2, P2)]) -> Affine {
    rigid_fit(ps)
}

fn rigid_fit(ps: &[(P2, P2)]) -> Affine {
    let s = similarity(ps);
    let [p, mq, _, q, _, _] = s.0;
    let _ = mq;
    let k = (p * p + q * q).sqrt();
    let (p, q) = if k > 1e-12 { (p / k, q / k) } else { (1.0, 0.0) };
    let n = ps.len() as f64;
    let ca = ps.iter().fold([0.0, 0.0], |s, (a, _)| [s[0] + a[0] / n, s[1] + a[1] / n]);
    let cb = ps.iter().fold([0.0, 0.0], |s, (_, b)| [s[0] + b[0] / n, s[1] + b[1] / n]);
    Affine([p, -q, cb[0] - (p * ca[0] - q * ca[1]), q, p, cb[1] - (q * ca[0] + p * ca[1])])
}

/// The shift (one pair) or shift, turn and scale (two and more) taking the first points onto the second,
/// least squares.
fn similarity(ps: &[(P2, P2)]) -> Affine {
    let n = ps.len() as f64;
    let ca = ps.iter().fold([0.0, 0.0], |s, (a, _)| [s[0] + a[0] / n, s[1] + a[1] / n]);
    let cb = ps.iter().fold([0.0, 0.0], |s, (_, b)| [s[0] + b[0] / n, s[1] + b[1] / n]);
    let (mut sxx, mut sre, mut sim) = (0.0, 0.0, 0.0);
    for (a, b) in ps {
        let (ax, ay) = (a[0] - ca[0], a[1] - ca[1]);
        let (bx, by) = (b[0] - cb[0], b[1] - cb[1]);
        sxx += ax * ax + ay * ay;
        sre += ax * bx + ay * by;
        sim += ax * by - ay * bx;
    }
    // b - cb = (p + i q)(a - ca): p = s cos t, q = s sin t
    let (p, q) = if ps.len() >= 2 && sxx > 1e-9 { (sre / sxx, sim / sxx) } else { (1.0, 0.0) };
    Affine([p, -q, cb[0] - (p * ca[0] - q * ca[1]), q, p, cb[1] - (q * ca[0] + p * ca[1])])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A map of crosses every 100 um placed 3.2 um and 0.1 degree off: Align finds the correction back.
    #[test]
    fn brings_a_map_onto_the_lattice() {
        let umpp = 0.5;
        let l = Lattice { origin: [0.0, 0.0], a: [100.0, 0.0], b: [0.0, 100.0], rms_um: 0.0 };
        let t = 0.1f64.to_radians();
        // where the map's pixels truly are
        let truth = Affine([umpp * t.cos(), -umpp * t.sin(), 3.0, umpp * t.sin(), umpp * t.cos(), -2.0]);
        let mut map = Rgb::new(700, 600);
        for v in 0..600 {
            for u in 0..700 {
                // as a camera sees it: each pixel the average over its area (4 x 4 samples)
                let mut dark = 0.0f64;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let s = truth.apply([u as f64 + (sx as f64 + 0.5) / 4.0, v as f64 + (sy as f64 + 0.5) / 4.0]);
                        let (fx, fy) = (s[0].rem_euclid(100.0), s[1].rem_euclid(100.0));
                        let near = |f: f64| f < 1.5 || f > 98.5;
                        let arm = |f: f64| f < 10.0 || f > 90.0;
                        if (near(fx) && arm(fy)) || (near(fy) && arm(fx)) {
                            dark += 1.0 / 16.0;
                        }
                    }
                }
                let k = (v * 700 + u) * 3;
                map.px[k..k + 3].copy_from_slice(&[(200.0 - 140.0 * dark).round() as u8; 3]);
            }
        }
        // the map as the stage placed it: 3.2 um and the turn off
        let placed = Affine([umpp, 0.0, 6.2, 0.0, umpp, -2.0]);
        let rect = Rect { x0: 20.0, y0: 20.0, x1: 330.0, y1: 280.0 };
        let a = align(&l, &rect, &map, &placed).unwrap();
        assert!(a.crosses >= 6, "{a:?}");
        let fixed = |u: f64, v: f64| a.fix.apply(placed.apply([u, v]));
        for (u, v) in [(50.0, 50.0), (650.0, 80.0), (300.0, 550.0)] {
            let e = geom::len(geom::sub(fixed(u, v), truth.apply([u, v])));
            assert!(e < 0.2, "{e} at {u},{v}: {a:?}");
        }
    }

    /// A crosses map: pixel (u, v) shows the stage point truth(u, v); crosses every 100 um.
    fn crosses_map(truth: &Affine, w: usize, h: usize) -> Rgb {
        let mut map = Rgb::new(w, h);
        for v in 0..h {
            for u in 0..w {
                let mut dark = 0.0f64;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let s = truth.apply([u as f64 + (sx as f64 + 0.5) / 4.0, v as f64 + (sy as f64 + 0.5) / 4.0]);
                        let (fx, fy) = (s[0].rem_euclid(100.0), s[1].rem_euclid(100.0));
                        let near = |f: f64| f < 1.5 || f > 98.5;
                        let arm = |f: f64| f < 10.0 || f > 90.0;
                        if (near(fx) && arm(fy)) || (near(fy) && arm(fx)) {
                            dark += 1.0 / 16.0;
                        }
                    }
                }
                let k = (v * w + u) * 3;
                map.px[k..k + 3].copy_from_slice(&[(200.0 - 140.0 * dark).round() as u8; 3]);
            }
        }
        map
    }

    /// Two maps of the same crosses: the base placed 2 um off, the other 5 um and 0.2 degree off. Aligned onto
    /// the base (not onto the lattice), its crosses land on the base map's, to well under a pixel; the lattice
    /// marked by hand is off itself (1.5 um), which must not matter.
    #[test]
    fn brings_a_map_onto_the_base_map() {
        let umpp = 0.5;
        let lattice = Lattice { origin: [1.5, -1.0], a: [100.0, 0.0], b: [0.0, 100.0], rms_um: 0.0 };
        let base_truth = Affine([umpp, 0.0, 0.0, 0.0, umpp, 0.0]);
        let base_map = crosses_map(&base_truth, 800, 700);
        let base_place = Affine([umpp, 0.0, 2.0, 0.0, umpp, 0.0]);
        let t = 0.2f64.to_radians();
        let truth = Affine([umpp * t.cos(), -umpp * t.sin(), 60.0, umpp * t.sin(), umpp * t.cos(), 40.0]);
        let map = crosses_map(&truth, 500, 450);
        let placed = Affine([umpp, 0.0, 65.0, 0.0, umpp, 40.0]);
        let base_rect = Rect { x0: 0.0, y0: 0.0, x1: 400.0, y1: 350.0 };
        let rect = Rect { x0: 60.0, y0: 40.0, x1: 300.0, y1: 260.0 };
        let a = align_to(&lattice, &rect, &map, &placed, Some((&base_rect, &base_map, &base_place)), true).unwrap();
        assert!(a.crosses >= 4, "{a:?}");
        // where the base map shows the point this map's pixel sees
        let on_base = |u: f64, v: f64| base_place.apply(base_truth.inverse().apply(truth.apply([u, v])));
        for (u, v) in [(30.0, 30.0), (470.0, 40.0), (250.0, 420.0)] {
            let e = geom::len(geom::sub(a.fix.apply(placed.apply([u, v])), on_base(u, v)));
            assert!(e < 0.15, "{e} um at {u},{v}: {a:?}");
        }
    }
}

/// Two maps over the same place: the shift (stage um) that, added to map `b`'s placement, makes it lie on map
/// `a` there pixel to pixel, found by normalised cross-correlation over their overlap `ov`, coarse to fine down
/// to the finer map's pixel (and a parabola under it). Only a shift: nothing is stretched, every distance kept.
/// None when the overlap shows nothing to match (a correlation under 0.5) or is too small.
pub fn overlap_shift(a: &crate::picture::Pyramid, pa: &Affine, b: &crate::picture::Pyramid, pb: &Affine, ov: &Rect, search_um: f64) -> Option<(P2, f64)> {
    // down to the coarser map's pixel (the finer one shows nothing the other could be matched to)
    let fine = pa.scale().max(pb.scale());
    let sz = ov.size();
    if sz[0] < 20.0 * fine || sz[1] < 20.0 * fine {
        return None;
    }
    // the pyramid level whose pixel is no bigger than `step`
    let level = |p: &crate::picture::Pyramid, place: &Affine, step: f64| -> usize {
        let mut k = 0;
        while k + 1 < p.levels.len() && place.scale() * (1u64 << (k + 1)) as f64 <= step {
            k += 1;
        }
        k
    };
    let grey = |p: &crate::picture::Pyramid, place: &Affine, k: usize, q: P2| -> Option<f32> {
        let uv = place.inverse().apply(q);
        let d = (1u64 << k) as f64;
        p.levels[k].sample(uv[0] / d, uv[1] / d).map(|c| (c[0] as f32 + c[1] as f32 + c[2] as f32) / 3.0)
    };
    // the slow part of a picture (uneven light, a frame's shade) out: what is matched is what lies on the
    // sample, not how it was lit. A box mean over the valid samples, subtracted.
    let highpass = |v: &mut Vec<Option<f32>>, w: i64, h: i64| {
        let r = (w.min(h) / 8).clamp(3, 24);
        let (mut s, mut c) = (vec![0f64; ((w + 1) * (h + 1)) as usize], vec![0f64; ((w + 1) * (h + 1)) as usize]);
        for y in 0..h {
            let (mut rs, mut rc) = (0f64, 0f64);
            for x in 0..w {
                if let Some(q) = v[(y * w + x) as usize] {
                    rs += q as f64;
                    rc += 1.0;
                }
                s[((y + 1) * (w + 1) + x + 1) as usize] = s[(y * (w + 1) + x + 1) as usize] + rs;
                c[((y + 1) * (w + 1) + x + 1) as usize] = c[(y * (w + 1) + x + 1) as usize] + rc;
            }
        }
        let boxed = |a: &Vec<f64>, x0: i64, y0: i64, x1: i64, y1: i64| a[(y1 * (w + 1) + x1) as usize] - a[(y0 * (w + 1) + x1) as usize] - a[(y1 * (w + 1) + x0) as usize] + a[(y0 * (w + 1) + x0) as usize];
        for y in 0..h {
            for x in 0..w {
                if let Some(q) = v[(y * w + x) as usize].as_mut() {
                    let (x0, y0, x1, y1) = ((x - r).max(0), (y - r).max(0), (x + r + 1).min(w), (y + r + 1).min(h));
                    let n = boxed(&c, x0, y0, x1, y1).max(1.0);
                    *q -= (boxed(&s, x0, y0, x1, y1) / n) as f32;
                }
            }
        }
    };
    const N: usize = 200;
    let mut t: P2 = [0.0, 0.0];
    let mut step = (search_um / 24.0).max(sz[0].max(sz[1]) / N as f64).max(fine);
    let mut m: i64 = (search_um / step).ceil() as i64;
    let mut best_ncc;
    let mut first = true;
    loop {
        // the window: the overlap, or its middle when the step is fine
        let c = ov.center();
        let (wx, wy) = ((sz[0] / step).floor().min(N as f64) as i64, (sz[1] / step).floor().min(N as f64) as i64);
        if wx < 8 || wy < 8 {
            return None;
        }
        let x0 = c[0] - wx as f64 * step / 2.0;
        let y0 = c[1] - wy as f64 * step / 2.0;
        let (ka, kb) = (level(a, pa, step), level(b, pb, step));
        let mut av: Vec<Option<f32>> = (0..wy).flat_map(|j| (0..wx).map(move |i| (i, j))).map(|(i, j)| grey(a, pa, ka, [x0 + i as f64 * step, y0 + j as f64 * step])).collect();
        let (bw, bh) = (wx + 2 * m, wy + 2 * m);
        // b around, shifted by the shift so far: b(q - t - k step) = bv[i - kx, j - ky]
        let mut bv: Vec<Option<f32>> = (0..bh).flat_map(|j| (0..bw).map(move |i| (i, j))).map(|(i, j)| grey(b, pb, kb, [x0 - t[0] + (i - m) as f64 * step, y0 - t[1] + (j - m) as f64 * step])).collect();
        highpass(&mut av, wx, wy);
        highpass(&mut bv, bw, bh);
        let ncc = |kx: i64, ky: i64| -> f64 {
            let (mut n, mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0f64, 0.0, 0.0, 0.0, 0.0, 0.0);
            for j in 0..wy {
                for i in 0..wx {
                    let (Some(x), Some(y)) = (av[(j * wx + i) as usize], bv[((j - ky + m) * bw + (i - kx + m)) as usize]) else { continue };
                    let (x, y) = (x as f64, y as f64);
                    n += 1.0;
                    sa += x;
                    sb += y;
                    saa += x * x;
                    sbb += y * y;
                    sab += x * y;
                }
            }
            if n < 0.3 * (wx * wy) as f64 {
                return -1.0;
            }
            let (va, vb) = (saa - sa * sa / n, sbb - sb * sb / n);
            if va <= 1e-6 * n || vb <= 1e-6 * n {
                return -1.0;
            }
            (sab - sa * sb / n) / (va * vb).sqrt()
        };
        let mut grid = vec![-1.0; ((2 * m + 1) * (2 * m + 1)) as usize];
        let (mut bx, mut by, mut bv_) = (0i64, 0i64, -2.0);
        for ky in -m..=m {
            for kx in -m..=m {
                let v = ncc(kx, ky);
                grid[((ky + m) * (2 * m + 1) + kx + m) as usize] = v;
                if v > bv_ {
                    (bx, by, bv_) = (kx, ky, v);
                }
            }
        }
        // a real match stands out of the other shifts (the first, wide look) and is not weak
        if first {
            let ok: Vec<f64> = grid.iter().copied().filter(|v| *v > -1.0).collect();
            let mean = ok.iter().sum::<f64>() / ok.len().max(1) as f64;
            let sd = (ok.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / ok.len().max(1) as f64).sqrt();
            if bv_ < 0.25 || (ok.len() > 20 && bv_ < mean + 4.0 * sd) {
                return None;
            }
            first = false;
        } else if bv_ < 0.2 {
            return None;
        }
        let g = |kx: i64, ky: i64| grid[((ky + m) * (2 * m + 1) + kx + m) as usize];
        // under the step: a parabola through the peak and its neighbours
        let sub = |l: f64, c: f64, r: f64| {
            let d = l - 2.0 * c + r;
            if d < 0.0 { (0.5 * (l - r) / d).clamp(-0.5, 0.5) } else { 0.0 }
        };
        let fx = if bx.abs() < m { sub(g(bx - 1, by), bv_, g(bx + 1, by)) } else { 0.0 };
        let fy = if by.abs() < m { sub(g(bx, by - 1), bv_, g(bx, by + 1)) } else { 0.0 };
        t = [t[0] + (bx as f64 + fx) * step, t[1] + (by as f64 + fy) * step];
        best_ncc = bv_;
        if step <= fine * 1.01 {
            break;
        }
        step = (step / 4.0).max(fine);
        m = 6;
    }
    // under a pixel: the whole overlap once more (not only its middle), map b laid at quarter-pixel shifts round
    // the place found, and a parabola through those (through whole-pixel shifts a sharp peak is not a parabola,
    // and the estimate leaned by up to a quarter of a pixel)
    {
        let sp = fine.max(sz[0].max(sz[1]) / 260.0);
        let (wx, wy) = ((sz[0] / sp).floor() as i64, (sz[1] / sp).floor() as i64);
        if wx >= 8 && wy >= 8 {
            let (x0, y0) = (ov.x0 + (sz[0] - wx as f64 * sp) / 2.0, ov.y0 + (sz[1] - wy as f64 * sp) / 2.0);
            let mut av: Vec<Option<f32>> = (0..wy).flat_map(|j| (0..wx).map(move |i| (i, j))).map(|(i, j)| grey(a, pa, 0, [x0 + i as f64 * sp, y0 + j as f64 * sp])).collect();
            highpass(&mut av, wx, wy);
            let q = fine / 4.0;
            let r = 3i64;
            let mut grid = vec![-1.0f64; ((2 * r + 1) * (2 * r + 1)) as usize];
            let (mut bx, mut by, mut bv_) = (0i64, 0i64, -2.0);
            for ky in -r..=r {
                for kx in -r..=r {
                    let d = [t[0] + kx as f64 * q, t[1] + ky as f64 * q];
                    let mut bv: Vec<Option<f32>> = (0..wy).flat_map(|j| (0..wx).map(move |i| (i, j))).map(|(i, j)| grey(b, pb, 0, [x0 + i as f64 * sp - d[0], y0 + j as f64 * sp - d[1]])).collect();
                    highpass(&mut bv, wx, wy);
                    let (mut n, mut sab, mut saa, mut sbb) = (0.0f64, 0.0, 0.0, 0.0);
                    for (x, y) in av.iter().zip(&bv) {
                        if let (Some(x), Some(y)) = (x, y) {
                            let (x, y) = (*x as f64, *y as f64);
                            n += 1.0;
                            sab += x * y;
                            saa += x * x;
                            sbb += y * y;
                        }
                    }
                    let v = if n > 0.3 * (wx * wy) as f64 && saa > 0.0 && sbb > 0.0 { sab / (saa * sbb).sqrt() } else { -1.0 };
                    grid[((ky + r) * (2 * r + 1) + kx + r) as usize] = v;
                    if v > bv_ {
                        (bx, by, bv_) = (kx, ky, v);
                    }
                }
            }
            if bv_ > -1.0 {
                let g = |kx: i64, ky: i64| grid[((ky + r) * (2 * r + 1) + kx + r) as usize];
                let sub = |l: f64, c: f64, rr: f64| {
                    let d = l - 2.0 * c + rr;
                    if d < 0.0 && l > -1.0 && rr > -1.0 { (0.5 * (l - rr) / d).clamp(-0.5, 0.5) } else { 0.0 }
                };
                let fx = if bx.abs() < r { sub(g(bx - 1, by), bv_, g(bx + 1, by)) } else { 0.0 };
                let fy = if by.abs() < r { sub(g(bx, by - 1), bv_, g(bx, by + 1)) } else { 0.0 };
                t = [t[0] + (bx as f64 + fx) * q, t[1] + (by as f64 + fy) * q];
                best_ncc = bv_;
            }
        }
    }
    (geom::len(t) <= search_um * 1.5).then_some((t, best_ncc))
}

#[cfg(test)]
mod overlap_tests {
    use super::*;
    use crate::picture::Pyramid;

    /// A substrate with a few crystals (bright bars), unevenly lit, noisy; `shade` and `seed` differ per map.
    fn map(w: usize, h: usize, umpp: f64, origin: P2, shade: f64, seed: u32, crystals: bool) -> Pyramid {
        let mut sd = seed;
        let mut rnd = move || {
            sd = sd.wrapping_mul(1664525).wrapping_add(1013904223);
            (sd >> 8) as f64 / (1u32 << 24) as f64 - 0.5
        };
        let bars: [(f64, f64, f64, f64); 7] = [(60.0, 50.0, 14.0, 3.0), (140.0, 90.0, 4.0, 18.0), (200.0, 40.0, 10.0, 10.0), (90.0, 150.0, 22.0, 4.0), (240.0, 170.0, 5.0, 12.0), (310.0, 120.0, 9.0, 3.0), (180.0, 220.0, 3.0, 9.0)];
        let mut r = crate::pixels::Rgb::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = (origin[0] + (x as f64 + 0.5) * umpp, origin[1] + (y as f64 + 0.5) * umpp);
                let mut v = 150.0 + shade * (x as f64 / w as f64 - 0.5) * 30.0 + 4.0 * rnd();
                if crystals {
                    for (bx, by, bw, bh) in bars {
                        if (sx - bx).abs() < bw && (sy - by).abs() < bh {
                            v += 45.0;
                        }
                    }
                }
                let g = v.round().clamp(1.0, 255.0) as u8;
                let k = (y * w + x) * 3;
                r.px[k..k + 3].copy_from_slice(&[g; 3]);
            }
        }
        Pyramid::new(r)
    }

    #[test]
    fn finds_shift() {
        // map a: 0.5 um/px from (0, 0); map b: the same place, 0.4 um/px, lit the other way, with its own noise,
        // and placed wrongly by (7.3, -4.6) um
        let a = map(800, 600, 0.5, [0.0, 0.0], 1.0, 1, true);
        let b = map(900, 700, 0.4, [20.0, 10.0], -1.0, 2, true);
        let pa = Affine([0.5, 0.0, 0.0, 0.0, 0.5, 0.0]);
        let pb = Affine([0.4, 0.0, 20.0 - 7.3, 0.0, 0.4, 10.0 + 4.6]);
        let ov = Rect { x0: 20.0, y0: 15.0, x1: 370.0, y1: 280.0 };
        let (t, ncc) = overlap_shift(&a, &pa, &b, &pb, &ov, 30.0).expect("found");
        println!("{t:?} {ncc}");
        assert!((t[0] - 7.3).abs() < 0.2 && (t[1] + 4.6).abs() < 0.2, "{t:?}");
        // once placed right, it stays: no shift worth speaking of
        let pb2 = Affine([0.4, 0.0, 20.0, 0.0, 0.4, 10.0]);
        let (t2, _) = overlap_shift(&a, &pa, &b, &pb2, &ov, 30.0).expect("found");
        assert!(geom::len(t2) < 0.2, "{t2:?}");
    }

    #[test]
    fn bare_substrate_matches_nothing() {
        let a = map(800, 600, 0.5, [0.0, 0.0], 1.0, 3, false);
        let b = map(900, 700, 0.4, [20.0, 10.0], -1.0, 4, false);
        let pa = Affine([0.5, 0.0, 0.0, 0.0, 0.5, 0.0]);
        let pb = Affine([0.4, 0.0, 20.0, 0.0, 0.4, 10.0]);
        let ov = Rect { x0: 20.0, y0: 15.0, x1: 370.0, y1: 280.0 };
        assert!(overlap_shift(&a, &pa, &b, &pb, &ov, 30.0).is_none());
    }
}
