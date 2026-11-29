//! Finding the exact centre of a lithographic cross near where the operator clicked, on a stitched map.
//! Two thin lines of one shade through a point; see `refine`.

use crate::pixels::Rgb;

/// `(u, v)`: the click on the map, in map pixels; the centre is looked for within `radius` of it. Returns the
/// refined centre, or None if no clear cross is there.
///
/// A cross is two thin lines of the same shade (both darker or both brighter than the ground) through one point.
/// Faint ones, and the bright numbers next to them, are what the search is made for:
///  1. the slow background out (a box mean), the rest clipped to a few noise sigmas: a bright number then weighs
///     no more than the faint cross does, pixel for pixel;
///  2. at every place the mean along a vertical and a horizontal stretch (the arms' length, several tried),
///     each against the same stretch a little to both sides (a line, not an area); both must go the same way,
///     the weaker of the two is the score: a number, a speck, an edge do not make two long lines through a point;
///  3. there, each arm's sub-pixel place from the medians along it (a median: what sits on a part of the arm,
///     the other arm included, does not move it).
pub fn refine(map: &Rgb, u: f64, v: f64, radius: usize) -> Option<(f64, f64)> {
    refine_arm(map, u, v, radius, None)
}

/// As `refine`, the arms' half length known (px): the drawing's crosses.
pub fn refine_arm(map: &Rgb, u: f64, v: f64, radius: usize, arm: Option<usize>) -> Option<(f64, f64)> {
    let radius = radius.max(4);
    let mut arms: Vec<usize> = match arm {
        Some(a) => vec![a.max(4)],
        None => vec![radius * 3 / 4, radius * 2 / 5, radius / 5],
    };
    arms.retain(|a| *a >= 4);
    arms.dedup();
    let lmax = *arms.iter().max()?;
    // the window: the search area and an arm more around it, as far as the map goes
    let (cx, cy) = (u.floor() as i64, v.floor() as i64);
    let room = cx.min(cy).min(map.w as i64 - 1 - cx).min(map.h as i64 - 1 - cy);
    if room < 8 {
        return None;
    }
    let rr = ((radius + lmax + lmax / 4 + 6) as i64).min(room);
    let n = (2 * rr + 1) as usize;
    let (x0, y0) = (cx - rr, cy - rr);
    let mut g = vec![0f32; n * n];
    for y in 0..n {
        for x in 0..n {
            let p = map.get(x0 as usize + x, y0 as usize + y);
            g[y * n + x] = (p[0] as f32 + p[1] as f32 + p[2] as f32) / 3.0;
        }
    }
    // 1. background (box mean, integral image) out; clipped
    let b = (lmax.max(8)) as i64;
    let mut ii = vec![0f64; (n + 1) * (n + 1)];
    for y in 0..n {
        let mut row = 0f64;
        for x in 0..n {
            row += g[y * n + x] as f64;
            ii[(y + 1) * (n + 1) + x + 1] = ii[y * (n + 1) + x + 1] + row;
        }
    }
    let mut hp = vec![0f32; n * n];
    for y in 0..n as i64 {
        for x in 0..n as i64 {
            let (xa, xb, ya, yb) = ((x - b).max(0) as usize, (x + b + 1).min(n as i64) as usize, (y - b).max(0) as usize, (y + b + 1).min(n as i64) as usize);
            let sum = ii[yb * (n + 1) + xb] - ii[ya * (n + 1) + xb] - ii[yb * (n + 1) + xa] + ii[ya * (n + 1) + xa];
            hp[y as usize * n + x as usize] = g[y as usize * n + x as usize] - (sum / ((xb - xa) * (yb - ya)) as f64) as f32;
        }
    }
    let sigma = {
        let mut d: Vec<f32> = hp.iter().step_by(3).map(|v| v.abs()).collect();
        let m = d.len() / 2;
        d.select_nth_unstable_by(m, |a, b| a.partial_cmp(b).unwrap());
        (1.4826 * d[m]).max(0.4)
    };
    let clip = (4.0 * sigma).max(2.0);
    // prefix sums along columns and along rows of the clipped picture
    let mut pc = vec![0f32; (n + 1) * n]; // pc[y * n + x]: sum of rows < y in column x
    let mut pr = vec![0f32; n * (n + 1)]; // pr[y * (n + 1) + x]: sum of columns < x in row y
    for y in 0..n {
        for x in 0..n {
            let c = hp[y * n + x].clamp(-clip, clip);
            pc[(y + 1) * n + x] = pc[y * n + x] + c;
            pr[y * (n + 1) + x + 1] = pr[y * (n + 1) + x] + c;
        }
    }
    // 2. the two lines through one point
    let mut best: Option<(f64, usize, usize, usize)> = None; // z, x, y, arm
    for &l in &arms {
        let l = l as i64;
        let d = (l / 4).max(4);
        let m = l.max(d) + 1;
        if 2 * m + 1 >= n as i64 {
            continue;
        }
        let len = (2 * l + 1) as f32;
        let vert = |x: i64, y: i64| (pc[(y + l + 1) as usize * n + x as usize] - pc[(y - l) as usize * n + x as usize]) / len;
        let horz = |x: i64, y: i64| (pr[y as usize * (n + 1) + (x + l + 1) as usize] - pr[y as usize * (n + 1) + (x - l) as usize]) / len;
        let noise = sigma as f64 * (1.5 / len as f64).sqrt();
        let lo = (rr - radius as i64).max(m);
        let hi = (rr + radius as i64).min(n as i64 - 1 - m);
        for y in lo..=hi {
            for x in lo..=hi {
                let vl = vert(x, y) - 0.5 * (vert(x - d, y) + vert(x + d, y));
                let hl = horz(x, y) - 0.5 * (horz(x, y - d) + horz(x, y + d));
                if vl * hl <= 0.0 {
                    continue;
                }
                let z = vl.abs().min(hl.abs()) as f64 / noise;
                if best.is_none_or(|b| z > b.0) {
                    best = Some((z, x as usize, y as usize, l as usize));
                }
            }
        }
    }
    let (z, bx, by, l) = best?;
    if z < 6.0 {
        return None;
    }
    // 3. sub-pixel: the arm's place across it, from medians along it
    let d = (l / 4).max(4);
    let wf = (2 * d).min(l);
    let line = |along_y: bool, c: usize, o: usize| -> Option<f64> {
        // the profile across the arm at centre c (x for the vertical arm), the arm running through o
        let mut p = vec![];
        if c < wf || c + wf >= n {
            return None;
        }
        for t in c - wf..=c + wf {
            let mut vals: Vec<f32> = vec![];
            for a in o.saturating_sub(l)..=(o + l).min(n - 1) {
                // the other arm crosses here: out
                if (a as i64 - o as i64).abs() <= d as i64 / 2 + 1 {
                    continue;
                }
                vals.push(if along_y { g[a * n + t] } else { g[t * n + a] });
            }
            if vals.len() < 4 {
                return None;
            }
            let m = vals.len() / 2;
            vals.select_nth_unstable_by(m, |a, b| a.partial_cmp(b).unwrap());
            p.push(vals[m] as f64);
        }
        // the ground: the profile's ends (a slope between them allowed)
        let k = (p.len() / 6).max(1);
        let (a, bq) = (p[..k].iter().sum::<f64>() / k as f64, p[p.len() - k..].iter().sum::<f64>() / k as f64);
        let nn = p.len() as f64 - 1.0;
        let dev: Vec<f64> = p.iter().enumerate().map(|(i, v)| v - (a + (bq - a) * i as f64 / nn)).collect();
        // the arm: the strongest deviation near the middle
        let mid = wf;
        let (pk, _) = dev.iter().enumerate().filter(|(i, _)| (*i as i64 - mid as i64).abs() <= d as i64).max_by(|x, y| x.1.abs().partial_cmp(&y.1.abs()).unwrap())?;
        let top = dev[pk];
        if top.abs() < 1e-6 {
            return None;
        }
        let part = |i: usize| (dev[i] / top).max(0.0);
        let (mut i0, mut i1) = (pk, pk);
        while i0 > 0 && part(i0 - 1) > 0.25 {
            i0 -= 1;
        }
        while i1 + 1 < dev.len() && part(i1 + 1) > 0.25 {
            i1 += 1;
        }
        // partly covered edge pixels weigh by how much of them the arm covers: sub-pixel
        let (sw, sx) = (i0.saturating_sub(1)..=(i1 + 1).min(dev.len() - 1)).fold((0.0, 0.0), |(w, x), i| (w + part(i), x + part(i) * i as f64));
        Some(c as f64 - wf as f64 + sx / sw)
    };
    let (mut fx, mut fy) = (bx as f64, by as f64);
    for _ in 0..2 {
        let nx = line(true, fx.round() as usize, fy.round() as usize)?;
        let ny = line(false, fy.round() as usize, nx.round() as usize)?;
        (fx, fy) = (nx, ny);
    }
    if (fx - bx as f64).abs() > d as f64 + 1.0 || (fy - by as f64).abs() > d as f64 + 1.0 {
        return None;
    }
    Some((x0 as f64 + fx + 0.5, y0 as f64 + fy + 0.5))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_cross_to_a_tenth_of_a_pixel() {
        let (w, h) = (200usize, 200usize);
        let (tx, ty) = (97.3f64, 104.6f64);
        let mut m = Rgb::new(w, h);
        for y in 0..h {
            for x in 0..w {
                // dark arms 4 px wide, antialiased: coverage of the pixel by the band
                let cov = |c: f64, t: f64| ((t + 2.0).min(c + 1.0) - (t - 2.0).max(c)).clamp(0.0, 1.0);
                let ax = if (y as f64 - ty).abs() < 40.0 { cov(x as f64, tx) } else { 0.0 };
                let ay = if (x as f64 - tx).abs() < 40.0 { cov(y as f64, ty) } else { 0.0 };
                let v = 200.0 - 140.0 * ax.max(ay);
                let i = (y * w + x) * 3;
                m.px[i..i + 3].copy_from_slice(&[v.round() as u8; 3]);
            }
        }
        let (u, v) = refine(&m, 104.0, 98.0, 30).unwrap();
        assert!((u - tx).abs() < 0.1 && (v - ty).abs() < 0.1, "{u} {v}");
    }

    /// A faint cross (4 grey levels under a noisy ground) with bright numbers beside it, as on a real map.
    #[test]
    fn finds_a_faint_cross_next_to_bright_numbers() {
        let (w, h) = (420usize, 420usize);
        let (tx, ty) = (205.4f64, 214.7f64);
        let mut m = Rgb::new(w, h);
        let mut seed = 12345u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f64 / (1u32 << 24) as f64 - 0.5
        };
        for y in 0..h {
            for x in 0..w {
                let cov = |c: f64, t: f64| ((t + 3.0).min(c + 1.0) - (t - 3.0).max(c)).clamp(0.0, 1.0);
                let ax = if (y as f64 - ty).abs() < 70.0 { cov(x as f64, tx) } else { 0.0 };
                let ay = if (x as f64 - tx).abs() < 70.0 { cov(y as f64, ty) } else { 0.0 };
                // an uneven ground, noise, the cross
                let mut v = 170.0 + 0.03 * x as f64 - 0.02 * y as f64 + 3.0 * rnd() - 4.0 * ax.max(ay);
                // numbers: bright blobs right and below
                for (bx, by) in [(300.0, 200.0), (318.0, 196.0), (300.0, 232.0), (190.0, 300.0), (215.0, 318.0)] {
                    if ((x as f64 - bx).powi(2) + (y as f64 - by).powi(2)).sqrt() < 9.0 {
                        v += 55.0;
                    }
                }
                let i = (y * w + x) * 3;
                m.px[i..i + 3].copy_from_slice(&[v.round().clamp(1.0, 255.0) as u8; 3]);
            }
        }
        let (u, v) = refine(&m, 228.0, 196.0, 100).expect("the faint cross");
        assert!((u - (tx + 0.0)).abs() < 0.6 && (v - (ty + 0.0)).abs() < 0.6, "{u} {v}");
        // nothing there: nothing found
        let mut e = Rgb::new(w, h);
        for p in e.px.iter_mut() {
            *p = (170.0 + 3.0 * rnd()).round() as u8;
        }
        assert!(refine(&e, 210.0, 210.0, 100).is_none());
    }
}
