//! Cutting and the drawing. Every selection marked "cut" is cut like paper along the lattice of crosses into
//! squares; each square is resampled straight from its stitched map (the lattice may be slightly turned against
//! the camera) into a picture aligned with the crosses, transparent where the selection or the map ends.
//! The drawing (DXF, um) puts every square at its exact lattice place, one layer per selection in the order of
//! the list (the top of the list is drawn last, on top), plus the lattice itself with its numbers.

use crate::geom::{Affine, Lattice, Rect, P2};
use crate::pixels::{self, Rgb};
use crate::drawing::Dxf;
use std::path::{Path, PathBuf};

/// A selection to cut: its rectangle and its stitched map.
pub struct Source<'a> {
    pub rect: Rect,
    pub map: &'a Rgb,
    /// map pixel -> stage
    pub to_stage: Affine,
    /// 0..1: how opaque its squares are (the alpha of the PNGs)
    pub opacity: f32,
}

pub struct Square {
    pub cell: [i32; 2],
    pub file: PathBuf,
    /// pixels of the cell itself; the PNG has `pad` more on every side
    pub px: [usize; 2],
    pub pad: usize,
}

/// Pixels each cell's picture reaches over its neighbours' on every side (the same map there): a CAD viewer
/// draws each picture's edge on a fraction of a screen pixel, and two edges meeting exactly leave a dark hairline.
pub const BLEED: usize = 2;

/// How the lattice stands on the screen, so the drawing looks like the screen: which lattice axis is the
/// horizontal one (`swap`: the second, b), and whether it runs right (sx = +1) and the other down (sy = +1).
#[derive(Clone, Copy, Debug)]
pub struct Orient {
    pub sx: f64,
    pub sy: f64,
    pub swap: bool,
    /// in the drawing's coordinates: cross (X, Y) at (ox + (X - 1) px, oy + (Y - 1) py), x right, y up
    pub design: Option<[f64; 4]>,
    /// the drawing's crosses: 1..=n[0] by 1..=n[1]; only the squares between them exist
    pub n: Option<[i32; 2]>,
    /// how far each square's picture reaches past its crosses on every side (um): the crosses whole in every
    /// picture, neighbours overlapping (the same map there), so a picture can be checked and moved by hand
    pub pad_um: f64,
    /// % transparency of the selections' layers in the DXF (AutoCAD's layer transparency), to see overlaps
    pub transparency: u8,
    /// the lithography drawing to put under everything (litho::key)
    pub litho: Option<&'static str>,
}

impl Orient {
    /// From the view (mirroring and turn included).
    pub fn of(l: &Lattice, flip_x: bool, flip_y: bool, swap: bool, turn: f64) -> Orient {
        let v = crate::picture::View { center: [0.0, 0.0], scale: 1.0, rect: eframe::egui::Rect::ZERO, flip_x, flip_y, swap, turn };
        let (a, b) = (v.dir_to_screen(l.a), v.dir_to_screen(l.b));
        let swap = b[0].abs() > a[0].abs();
        let (h, vert) = if swap { (b, a) } else { (a, b) };
        Orient { sx: if h[0] >= 0.0 { 1.0 } else { -1.0 }, sy: if vert[1] >= 0.0 { 1.0 } else { -1.0 }, swap, design: None, n: None, pad_um: 0.0, transparency: 0, litho: None }
    }

    /// As the lithography drawing stands: X to the right, Y up, every cross at its drawing coordinates.
    pub fn drawing(d: &crate::project::Design) -> Orient {
        Orient { sx: 1.0, sy: -1.0, swap: false, design: Some([d.origin[0], d.origin[1], d.pitch[0], d.pitch[1]]), n: Some(d.n), pad_um: 0.0, transparency: 0, litho: crate::litho::key(&d.name) }
    }

    /// (horizontal, vertical) pitch, um
    pub fn pitch(&self, l: &Lattice) -> (f64, f64) {
        if let Some(d) = self.design {
            return (d[2], d[3]);
        }
        let p = l.pitch();
        if self.swap { (p[1], p[0]) } else { (p[0], p[1]) }
    }

    /// A point of a cell given as parts of its width (left to right) and height (top to bottom), as lattice
    /// fractions (along a, along b).
    pub fn lat(&self, fx: f64, fy: f64) -> (f64, f64) {
        let u = if self.sx > 0.0 { fx } else { 1.0 - fx };
        let v = if self.sy > 0.0 { fy } else { 1.0 - fy };
        if self.swap { (v, u) } else { (u, v) }
    }

    /// The numbers of a cell: those of the cross at its top left corner (as the screen shows it), so the
    /// number written in the corner is the cross's.
    pub fn top_left(&self, c: [i32; 2]) -> [i32; 2] {
        let (u0, v0) = if self.swap { (c[1], c[0]) } else { (c[0], c[1]) };
        let u = if self.sx > 0.0 { u0 } else { u0 + 1 };
        let v = if self.sy > 0.0 { v0 } else { v0 + 1 };
        if self.swap { [v, u] } else { [u, v] }
    }
}

/// Does the drawing have this cell (all four crosses round it)? With no drawing: every cell.
pub fn exists(c: [i32; 2], n: Option<[i32; 2]>) -> bool {
    // crosses are numbered from 1: no cell before cross 1, none past the drawing's last
    c[0] >= 1 && c[1] >= 1 && n.is_none_or(|n| c[0] < n[0] && c[1] < n[1])
}

/// A selection's layer: its place in the list first (01 = top of the list, drawn on top), so AutoCAD's layer
/// list (sorted by name) shows them in the list's order.
pub fn sel_layer(k: usize, name: &str) -> String {
    format!("{:02}_{}", k + 1, layer_name(name))
}

/// As `cells_in`, only the cells the drawing has.
pub fn cells_in_design(l: &Lattice, r: &Rect, n: Option<[i32; 2]>) -> Vec<[i32; 2]> {
    cells_in(l, r).into_iter().filter(|c| exists(*c, n)).collect()
}

/// Cells of the lattice that touch a rectangle: (i, j) = the cell between crosses (i, j) and (i+1, j+1).
pub fn cells_in(l: &Lattice, r: &Rect) -> Vec<[i32; 2]> {
    let c = r.corners().map(|p| l.coords(p));
    let (i0, i1) = c.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
    let (j0, j1) = c.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    // a rectangle edge on a lattice line (to rounding) touches no cell beyond it
    let e = 1e-6;
    let mut out = vec![];
    for j in (j0 + e).floor() as i32..(j1 - e).ceil() as i32 {
        for i in (i0 + e).floor() as i32..(i1 - e).ceil() as i32 {
            out.push([i, j]);
        }
    }
    out
}

/// Cut the squares of one source into `dir` (one PNG per square). `um_per_px`: picture resolution.
#[allow(dead_code)] // tests, scan.rs tests
pub fn cut(src: &Source, l: &Lattice, o: Orient, um_per_px: f64, dir: &Path, progress: &mut dyn FnMut(usize, usize)) -> Result<Vec<Square>, String> {
    cut_named(src, l, o, um_per_px, dir, "", progress)
}

/// As `cut`, the files named `<prefix><X>_<Y>.png` (all selections side by side in one folder).
pub fn cut_named(src: &Source, l: &Lattice, o: Orient, um_per_px: f64, dir: &Path, prefix: &str, progress: &mut dyn FnMut(usize, usize)) -> Result<Vec<Square>, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let (ph, pv) = o.pitch(l);
    let (nx, ny) = ((ph / um_per_px).round().max(1.0) as usize, (pv / um_per_px).round().max(1.0) as usize);
    let inv = src.to_stage.inverse();
    let cells = cells_in_design(l, &src.rect, o.n);
    let mut out = vec![];
    // at least BLEED; more as asked (crosses whole in every picture)
    let pad = BLEED.max((o.pad_um.max(0.0) / um_per_px).round() as usize);
    let (bx, by) = (nx + 2 * pad, ny + 2 * pad);
    let mut rgba = vec![0u8; bx * by * 4];
    // every cell exactly where the lattice has it: one lattice for the whole sample, each map placed on it as
    // a whole (Align). Nothing is bent to reach a cross: cells bent each by its own four corners tore the
    // picture where neighbours disagreed, and moved what lies between the crosses.
    for (k, cell) in cells.iter().enumerate() {
        progress(k, cells.len());
        let ids = [[cell[0], cell[1]], [cell[0] + 1, cell[1]], [cell[0], cell[1] + 1], [cell[0] + 1, cell[1] + 1]];
        let pin: Vec<P2> = ids.iter().map(|c| l.at(c[0] as f64, c[1] as f64)).collect();
        // lattice fractions (within the cell) -> stage, bilinear between the four corners
        let at = |fi: f64, fj: f64| -> P2 {
            let lerp = |a: P2, b: P2, t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            lerp(lerp(pin[0], pin[1], fi), lerp(pin[2], pin[3], fi), fj)
        };
        let mut filled = 0usize;
        for q in 0..by {
            for pp in 0..bx {
                // the square in screen order: p to the right, q down (the bleed beyond the cell: the same warp)
                let fx = (pp as f64 - pad as f64 + 0.5) / nx as f64;
                let fy = (q as f64 - pad as f64 + 0.5) / ny as f64;
                let (fi, fj) = o.lat(fx, fy);
                let s = at(fi, fj);
                let c = inv.apply(s);
                let px = src.map.sample(c[0], c[1]);
                let o4 = (q * bx + pp) * 4;
                match px {
                    Some(c) => {
                        let inside = (pad..pad + nx).contains(&pp) && (pad..pad + ny).contains(&q);
                        filled += inside as usize;
                        rgba[o4..o4 + 4].copy_from_slice(&[c[0], c[1], c[2], (src.opacity.clamp(0.0, 1.0) * 255.0).round().max(1.0) as u8]);
                    }
                    None => rgba[o4..o4 + 4].copy_from_slice(&[0, 0, 0, 0]),
                }
            }
        }
        if filled == 0 {
            continue;
        }
        let name = o.top_left(*cell);
        let file = dir.join(format!("{prefix}{}_{}.png", name[0], name[1]));
        pixels::write_png_rgba(&file, bx, by, &rgba)?;
        out.push(Square { cell: *cell, file, px: [nx, ny], pad });
    }
    Ok(out)
}

/// Lattice point (fractional i, j) -> drawing coordinates (um), screen-like: x right, y up.
fn cad(l: &Lattice, o: Orient, i: f64, j: f64) -> P2 {
    if let Some(d) = o.design {
        return [d[0] + (i - 1.0) * d[2], d[1] + (j - 1.0) * d[3]];
    }
    let (ph, pv) = o.pitch(l);
    let (u, v) = if o.swap { (j, i) } else { (i, j) };
    [o.sx * u * ph, -o.sy * v * pv]
}

pub fn layer_name(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect()
}

/// Nearest AutoCAD colour index for an RGB colour (the basic ones are enough for layers).
fn aci(c: [u8; 3]) -> u8 {
    let base: [(u8, [u8; 3]); 7] = [(1, [255, 0, 0]), (2, [255, 255, 0]), (3, [0, 255, 0]), (4, [0, 255, 255]), (5, [0, 0, 255]), (6, [255, 0, 255]), (8, [128, 128, 128])];
    let d = |a: [u8; 3]| (0..3).map(|k| (a[k] as i32 - c[k] as i32).pow(2)).sum::<i32>();
    base.iter().min_by_key(|b| d(b.1)).unwrap().0
}

/// The drawing. `layers`: (name, colour, rectangle, squares), top of the list first.
pub fn write_dxf(path: &Path, l: &Lattice, o: Orient, layers: &[(String, [u8; 3], Rect, Vec<Square>)], extent: &Rect) -> Result<(), String> {
    let mut d = Dxf::new();
    let base = path.parent().unwrap_or(Path::new("."));
    d.layer("LATTICE", 1, None);
    d.layer("LATTICE_NUMBERS", 1, None);
    // the original lithography drawing, at the bottom: its own layers, grey
    let cells_all = cells_in_design(l, extent, o.n);
    let mut litho = vec![];
    if let Some(k) = o.litho {
        if !cells_all.is_empty() {
            // the drawing round the exported squares, a pitch more on every side
            let (ph, pv) = o.pitch(l);
            let mut lo = [f64::MAX; 2];
            let mut hi = [f64::MIN; 2];
            for c in &cells_all {
                for (di, dj) in [(0.0, 0.0), (1.0, 1.0)] {
                    let q = cad(l, o, c[0] as f64 + di, c[1] as f64 + dj);
                    lo = [lo[0].min(q[0]), lo[1].min(q[1])];
                    hi = [hi[0].max(q[0]), hi[1].max(q[1])];
                }
            }
            litho = crate::litho::outlines(k, [lo[0] - ph, lo[1] - pv], [hi[0] + ph, hi[1] + pv]);
        }
    }
    let mut litho_layers: Vec<String> = litho.iter().map(|x| format!("LITHO_{}", layer_name(&x.layer))).collect();
    litho_layers.dedup();
    litho_layers.sort();
    litho_layers.dedup();
    for n in &litho_layers {
        d.layer(n, 8, None);
    }
    for x in &litho {
        d.polyline(&format!("LITHO_{}", layer_name(&x.layer)), &x.pts, x.closed);
    }
    for (k, (name, color, _, _)) in layers.iter().enumerate() {
        d.layer_t(&sel_layer(k, name), aci(*color), Some(*color), o.transparency);
        d.layer(&format!("{}_OUTLINE", sel_layer(k, name)), aci(*color), Some(*color));
    }
    let (ph, pv) = o.pitch(l);
    // bottom of the list first: later entities lie on top
    for (k, (name, _, rect, squares)) in layers.iter().enumerate().rev() {
        let lay = sel_layer(k, name);
        for sq in squares {
            // relative to the drawing, as AutoCAD writes it (.\name.png, the pictures next to the drawing): the folder
            // can go anywhere, zipped or not, and a DWG saved from it in the same folder finds them
            let rel = format!(".\\{}", sq.file.strip_prefix(base).unwrap_or(&sq.file).to_string_lossy().replace('/', "\\"));
            // the square's lower left corner in the drawing; one picture pixel is pitch / pixels
            let (i, j) = (sq.cell[0] as f64, sq.cell[1] as f64);
            let c = [cad(l, o, i, j), cad(l, o, i + 1.0, j), cad(l, o, i, j + 1.0), cad(l, o, i + 1.0, j + 1.0)];
            let x0 = c.iter().map(|q| q[0]).fold(f64::MAX, f64::min);
            let y0 = c.iter().map(|q| q[1]).fold(f64::MAX, f64::min);
            let (du, dv) = (ph / sq.px[0] as f64, pv / sq.px[1] as f64);
            let b = sq.pad as f64;
            d.image(&lay, &rel, [sq.px[0] + 2 * sq.pad, sq.px[1] + 2 * sq.pad], [x0 - b * du, y0 - b * dv], du, dv);
        }
        // the selection's outline, in lattice place
        let corners: Vec<P2> = rect.corners().iter().map(|q| {
            let c = l.coords(*q);
            cad(l, o, c[0], c[1])
        }).collect();
        d.polyline(&format!("{lay}_OUTLINE"), &corners, true);
    }
    // the lattice over everything: lines through the crosses, numbers in the squares
    // only what the drawing has: no square past its last cross
    let cells = cells_in_design(l, extent, o.n);
    if let (Some(i0), Some(i1), Some(j0), Some(j1)) = (
        cells.iter().map(|c| c[0]).min(),
        cells.iter().map(|c| c[0]).max(),
        cells.iter().map(|c| c[1]).min(),
        cells.iter().map(|c| c[1]).max(),
    ) {
        for i in i0..=i1 + 1 {
            d.line("LATTICE", cad(l, o, i as f64, j0 as f64), cad(l, o, i as f64, (j1 + 1) as f64));
        }
        for j in j0..=j1 + 1 {
            d.line("LATTICE", cad(l, o, i0 as f64, j as f64), cad(l, o, (i1 + 1) as f64, j as f64));
        }
        let h = ph.min(pv) * 0.06;
        for c in &cells {
            // in the upper left corner of the square, as on the screen
            // in the top left corner of the square, the number of the cross there (as on the screen)
            let (i, j) = (c[0] as f64, c[1] as f64);
            let k = [cad(l, o, i, j), cad(l, o, i + 1.0, j), cad(l, o, i, j + 1.0), cad(l, o, i + 1.0, j + 1.0)];
            let x0 = k.iter().map(|q| q[0]).fold(f64::MAX, f64::min);
            let y1 = k.iter().map(|q| q[1]).fold(f64::MIN, f64::max);
            let n = o.top_left(*c);
            d.text("LATTICE_NUMBERS", [x0 + ph * 0.04, y1 - pv * 0.04 - h], h, &format!("{},{}", n[0], n[1]));
        }
    }
    d.save(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A map turned by 3 degrees, a lattice turned by 2: each cut square must be exactly one lattice cell,
    /// which the map paints by the cell's numbers.
    /// Crosses (15,16) and (15,17) side by side, X growing upwards on the screen: the square whose top left
    /// corner is the cross (15,16) is numbered 15,16; the drawing is not turned.
    #[test]
    fn numbers_are_the_corner_crosses() {
        let cross = |x: f64, y: f64, l: [i32; 2]| ([x, y], l);
        // screen y grows down: X growing upwards means the stage point of (16,16) is above (15,16)
        let l = Lattice::fit(&[cross(0.0, 0.0, [15, 16]), cross(100.0, 0.0, [15, 17])]).unwrap();
        let o = Orient::of(&l, false, false, false, 0.0);
        assert!(o.swap, "{o:?}");
        // the cell between crosses (14..15, 16..17): its top left on the screen is the cross (15,16)
        let c = l.coords([1.0, 1.0]); // a point just right of and below (15,16)
        let cell = [c[0].floor() as i32, c[1].floor() as i32];
        assert_eq!(o.top_left(cell), [15, 16], "cell {cell:?}, {o:?}");
        // the drawing: the horizontal axis runs right, one pixel along it is the pitch along b
        let (ph, pv) = o.pitch(&l);
        assert!((ph - 100.0).abs() < 1e-9 && (pv - 100.0).abs() < 1e-9);
    }

    #[test]
    fn squares_follow_the_lattice_exactly() {
        let (t, u) = (3f64.to_radians(), 2f64.to_radians());
        let umpp = 0.5;
        let to_stage = Affine([umpp * t.cos(), -umpp * t.sin(), 100.0, umpp * t.sin(), umpp * t.cos(), 200.0]);
        let l = Lattice { origin: [113.0, 207.0], a: [50.0 * u.cos(), 50.0 * u.sin()], b: [-50.0 * u.sin(), 50.0 * u.cos()], rms_um: 0.0 };
        let colour = |i: i32, j: i32| [(40 + 30 * i.rem_euclid(5)) as u8, (40 + 30 * j.rem_euclid(5)) as u8, 128];
        let mut map = Rgb::new(500, 500);
        for v in 0..500 {
            for w in 0..500 {
                let s = to_stage.apply([w as f64 + 0.5, v as f64 + 0.5]);
                let c = l.coords(s);
                let k = (v * 500 + w) * 3;
                map.px[k..k + 3].copy_from_slice(&colour(c[0].floor() as i32, c[1].floor() as i32));
            }
        }
        let rect = Rect { x0: 120.0, y0: 215.0, x1: 300.0, y1: 380.0 };
        let dir = std::env::temp_dir().join(format!("mc-cut-{}", std::process::id()));
        let o = Orient::of(&l, false, false, false, 0.0);
        let sq = cut(&Source { rect, map: &map, to_stage, opacity: 1.0 }, &l, o, umpp, &dir, &mut |_, _| {}).unwrap();
        assert!(!sq.is_empty());
        for s in &sq {
            let img = crate::pixels::read_png(&s.file).unwrap();
            assert_eq!([img.w, img.h], [100 + 2 * BLEED, 100 + 2 * BLEED]);
            let want = colour(s.cell[0], s.cell[1]);
            // every pixel with picture, one pixel away from the cell's edges, has the cell's colour
            for y in 1..99 {
                for x in 1..99 {
                    let p = img.get(x + BLEED, y + BLEED);
                    if p != [0, 0, 0] {
                        assert_eq!(p, want, "cell {:?} at {x},{y}", s.cell);
                    }
                }
            }
        }
        let path = dir.join("drawing.dxf");
        write_dxf(&path, &l, o, &[("Flake A".into(), [255, 0, 0], rect, sq)], &rect).unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() > 1000);
        println!("{}", path.display());
    }

    /// In the drawing's coordinates: the map is turned, scaled 0.3 % and shifted against the stage's lattice,
    /// yet each cut square has a cross exactly in each corner (the squares go between the crosses found on the
    /// map), and the drawing puts cross (X, Y) at the drawing's place.
    // (how it was until 0.6.46: every square bent to the crosses found at its corners; now squares follow the
    // lattice exactly, see squares_follow_the_lattice_exactly)
    #[test]
    #[ignore = "squares are no longer bent to the crosses"]
    fn squares_between_the_real_crosses() {
        let umpp = 0.5;
        let t = 0.4f64.to_radians();
        let k = 1.003;
        // map pixel -> where it truly is on the sample (crosses every 100 um at multiples of 100)
        // and skewed by 0.8 % (the stage's axes not quite square): no square lattice goes through all the crosses
        let truth = Affine([umpp * k * t.cos(), -umpp * k * t.sin() + 0.008 * umpp, 7.0, umpp * k * t.sin(), umpp * k * t.cos(), 4.0]);
        let (w, h) = (1400usize, 1250usize);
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
                let o = (v * w + u) * 3;
                map.px[o..o + 3].copy_from_slice(&[(200.0 - 140.0 * dark).round() as u8; 3]);
            }
        }
        // the map as placed (no turn, no scale): the stage's view of it
        let placed = Affine([umpp, 0.0, 7.0, 0.0, umpp, 4.0]);
        // crosses (X, Y) = (2 + i, 3 + j) at (100 i, 100 j), signed by hand where the placed map shows them
        let mark = |i: i32, j: i32| {
            let q = truth.inverse().apply([100.0 * i as f64, 100.0 * j as f64]);
            (placed.apply(q), [2 + i, 3 + j])
        };
        // signed close together (as two neighbouring crosses often are): far from them the lattice misses
        let l = Lattice::fit_square(&[mark(1, 1), mark(2, 1), mark(1, 2)]).unwrap();
        let d = crate::project::Design { name: "t".into(), origin: [-500.0, 300.0], pitch: [100.0, 100.0], n: [30, 30] };
        let o = Orient::drawing(&d);
        let dir = std::env::temp_dir().join("mc_export_pin");
        let _ = std::fs::remove_dir_all(&dir);
        let rect = Rect { x0: 60.0, y0: 60.0, x1: 660.0, y1: 580.0 };
        let sq = cut(&Source { rect, map: &map, to_stage: placed, opacity: 1.0 }, &l, o, umpp, &dir, &mut |_, _| {}).unwrap();
        // a whole square inside: its corner pixels are on the crosses' centres (dark), its middle is not
        let full: Vec<&Square> = sq.iter().filter(|s| {
            let c = l.at(s.cell[0] as f64 + 0.5, s.cell[1] as f64 + 0.5);
            rect.contains(geom_add(c, [-60.0, -60.0])) && rect.contains(geom_add(c, [60.0, 60.0]))
        }).collect();
        assert!(!full.is_empty());
        for s in full {
            let img = pixels::read_png(&s.file).unwrap();
            assert_eq!((img.w, img.h), (s.px[0] + 2 * s.pad, s.px[1] + 2 * s.pad));
            let px = |x: usize, y: usize| img.get(x + s.pad, y + s.pad)[0] as i32;
            let (n0, n1) = (s.px[0] - 1, s.px[1] - 1);
            // each corner on its cross: the corner dark, and both arms run along the square's edges from it
            // (8 px = 4 um in: an arm is 3 um wide, so a corner 1.5 um off its cross already misses one)
            for (x, y, dx, dy) in [(0, 0, 1i64, 1i64), (n0, 0, -1, 1), (0, n1, 1, -1), (n0, n1, -1, -1)] {
                let at = |ax: i64, ay: i64| px((x as i64 + ax) as usize, (y as i64 + ay) as usize);
                assert!(at(0, 0) < 120 && at(8 * dx, 0) < 120 && at(0, 8 * dy) < 120, "corner {x},{y} of {:?}: {} {} {}", s.cell, at(0, 0), at(8 * dx, 0), at(0, 8 * dy));
            }
            assert!(px(n0 / 2, n1 / 2) > 190);
        }
        // the drawing: cross (X, Y) at the drawing's place
        assert_eq!(cad(&l, o, 4.0, 5.0), [-500.0 + 300.0, 300.0 + 400.0]);
    }

    /// Two overlapping selections on the optical drawing: one DXF, a transparent layer each, the lithography
    /// drawing under them, nothing past cross 30.
    #[test]
    fn two_layers_over_the_lithography_drawing() {
        let d = crate::project::Design::builtins()[0].clone();
        // the lattice: cross (X, Y) at stage (200 X, 200 Y)
        let l = Lattice::fit_square(&[([200.0, 200.0], [1, 1]), ([400.0, 200.0], [2, 1]), ([200.0, 400.0], [1, 2])]).unwrap();
        let mut o = Orient::drawing(&d);
        o.pad_um = 20.0;
        o.transparency = 70;
        assert_eq!(o.litho, Some("opt"));
        let umpp = 2.0;
        let map = Rgb { w: 400, h: 400, px: vec![150; 400 * 400 * 3] };
        let dir = std::env::temp_dir().join(format!("mc-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (r1, r2) = (Rect { x0: 5600.0, y0: 5600.0, x1: 6300.0, y1: 6300.0 }, Rect { x0: 5900.0, y0: 5900.0, x1: 6500.0, y1: 6500.0 });
        let mut layers = vec![];
        for (k, r) in [r1, r2].iter().enumerate() {
            let a = Affine([umpp, 0.0, r.x0, 0.0, umpp, r.y0]);
            let sq = cut(&Source { rect: *r, map: &map, to_stage: a, opacity: 1.0 }, &l, o, umpp, &dir.join(format!("s{k}")), &mut |_, _| {}).unwrap();
            assert!(sq.iter().all(|s| exists(s.cell, Some([30, 30]))));
            layers.push((format!("Sel {k}"), [255, 0, 0], *r, sq));
        }
        let path = dir.join("drawing.dxf");
        write_dxf(&path, &l, o, &layers, &r1.union(&r2)).unwrap();
        let t = std::fs::read_to_string(&path).unwrap();
        assert!(t.contains("LITHO_"), "no lithography layer");
        assert!(t.contains("\n01_Sel_0\n") && t.contains("\n02_Sel_1_OUTLINE\n"));
        assert!(t.contains("AcCmTransparency"));
        assert!(!t.contains("31,"), "a square past cross 30");
        // the lithography first (under the pictures)
        let ents = &t[t.find("ENTITIES").unwrap()..];
        assert!(ents.find("LITHO_1\n").unwrap() < ents.find("\nIMAGE\n").unwrap());
        // no crosses of our own: only the drawing's
        assert!(!t.contains("DRAWING_CROSSES"));
        eprintln!("{}", path.display());
    }

    fn geom_add(a: P2, b: P2) -> P2 {
        [a[0] + b[0], a[1] + b[1]]
    }
}

/// The export folder as one zip next to it (drawing + every picture, paths kept): open the DXF from the unpacked
/// folder in AutoCAD and the pictures are there.
pub fn zip_folder(dir: &Path) -> Result<PathBuf, String> {
    use std::io::Write;
    let out = dir.with_extension("zip");
    let f = std::fs::File::create(&out).map_err(|e| e.to_string())?;
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let top = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "export".into());
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let mut list: Vec<_> = std::fs::read_dir(&d).map_err(|e| e.to_string())?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        list.sort();
        for p in list {
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let rel = p.strip_prefix(dir).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            z.start_file(format!("{top}/{rel}"), opt).map_err(|e| e.to_string())?;
            z.write_all(&std::fs::read(&p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        }
    }
    z.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

/// The ODA File Converter (free, opendesign.com), if installed: it writes DWG. Its folder carries its version
/// ("C:\Program Files\ODA\ODAFileConverter 25.12.0\"); MC_ODA overrides.
pub fn oda_converter() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("MC_ODA") {
        let p = PathBuf::from(p);
        return p.is_file().then_some(p);
    }
    let mut found: Vec<PathBuf> = vec![];
    for root in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"].iter().filter_map(|v| std::env::var(v).ok()) {
        let oda = Path::new(&root).join("ODA");
        if let Ok(rd) = std::fs::read_dir(&oda) {
            for e in rd.flatten() {
                let exe = e.path().join("ODAFileConverter.exe");
                if exe.is_file() {
                    found.push(exe);
                }
            }
        }
    }
    #[cfg(not(windows))]
    for p in ["/usr/bin/ODAFileConverter", "/usr/local/bin/ODAFileConverter"] {
        if Path::new(p).is_file() {
            found.push(PathBuf::from(p));
        }
    }
    // the newest version
    found.sort();
    found.pop()
}

/// The DXF `dxf` made a DWG beside it (AutoCAD 2018, checked by the converter's audit); the DXF then goes.
pub fn to_dwg(exe: &Path, dxf: &Path) -> Result<PathBuf, String> {
    let dir = dxf.parent().ok_or("no folder")?;
    // the converter works folder to folder: the DXF alone in a folder of its own, the DWG back beside the pictures
    let tmp_in = dir.join(".dwg_in");
    let tmp_out = dir.join(".dwg_out");
    let _ = std::fs::remove_dir_all(&tmp_in);
    let _ = std::fs::remove_dir_all(&tmp_out);
    std::fs::create_dir_all(&tmp_in).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&tmp_out).map_err(|e| e.to_string())?;
    let name = dxf.file_name().ok_or("no name")?;
    std::fs::copy(dxf, tmp_in.join(name)).map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(&tmp_in).arg(&tmp_out).arg("ACAD2018").arg("DWG").arg("0").arg("1").arg("*.DXF");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no window
    }
    let st = cmd.status().map_err(|e| format!("ODA File Converter: {e}"))?;
    let made = tmp_out.join(Path::new(name).with_extension("dwg"));
    let r = if made.is_file() {
        let dwg = dxf.with_extension("dwg");
        std::fs::rename(&made, &dwg).or_else(|_| std::fs::copy(&made, &dwg).map(|_| ())).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(dxf);
        Ok(dwg)
    } else {
        // the converter's own report, if it wrote one
        let log = std::fs::read_dir(&tmp_out).ok().and_then(|rd| rd.flatten().find(|e| e.path().extension().is_some_and(|x| x == "err" || x == "txt"))).and_then(|e| std::fs::read_to_string(e.path()).ok()).unwrap_or_default();
        Err(format!("no DWG made (exit {:?}) {}", st.code(), log.lines().take(3).collect::<Vec<_>>().join("; ")))
    };
    let _ = std::fs::remove_dir_all(&tmp_in);
    let _ = std::fs::remove_dir_all(&tmp_out);
    r
}

/// Show a file (selected) or a folder in the system's file manager. Explorer takes only an absolute path with
/// back slashes: a relative one, forward slashes or the \\?\ prefix of a canonical path sent it to Documents.
pub fn reveal(p: &Path) {
    let abs = std::fs::canonicalize(p).unwrap_or_else(|_| std::env::current_dir().map(|d| d.join(p)).unwrap_or_else(|_| p.to_path_buf()));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let s = abs.to_string_lossy().replace('/', "\\");
        let s = s.strip_prefix("\\\\?\\UNC\\").map(|r| format!("\\\\{r}")).unwrap_or_else(|| s.strip_prefix("\\\\?\\").unwrap_or(&s).to_string());
        // a file: its folder opened with it selected; a folder: opened
        let arg = if abs.is_file() { format!("/select,\"{s}\"") } else { format!("\"{s}\"") };
        let _ = std::process::Command::new("explorer").raw_arg(arg).spawn();
    }
    #[cfg(not(windows))]
    {
        let dir = if abs.is_file() { abs.parent().map(|d| d.to_path_buf()).unwrap_or(abs.clone()) } else { abs.clone() };
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}
