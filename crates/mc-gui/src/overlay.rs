//! The lithography drawing laid over the maps: Optical 30 x 30 (200 um) or E-beam 56 x 56 (90 um), as in its
//! DXF. It stays where it is put (a cross on a stage point, turned in 0.1 degree steps, mirrored or not); in the
//! Draft editor the frames are moved onto it. From afar only its crosses are drawn, closer every outline.

use crate::geom::{self, Affine, P2};
use crate::picture::View;
use crate::project::{Design, Overlay, Sample};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Shape, Stroke};
use std::cell::RefCell;

/// The built-in design of a drawing key ("opt" / "el").
pub fn design(key: &str) -> Option<Design> {
    Design::builtins().into_iter().find(|d| crate::litho::key(&d.name) == Some(key))
}

/// Drawing um -> stage um.
pub fn to_stage(o: &Overlay, d: &Design) -> Affine {
    let dref = d.at(o.at_cross[0] as f64, o.at_cross[1] as f64);
    let (c, s) = (o.angle_deg.to_radians().cos(), o.angle_deg.to_radians().sin());
    let h = if o.hand < 0.0 { -1.0 } else { 1.0 };
    // a = R (1, 0), b = R (0, hand)
    let l = [c, -s * h, s, c * h];
    Affine([l[0], l[1], o.anchor[0] - (l[0] * dref[0] + l[1] * dref[1]), l[2], l[3], o.anchor[1] - (l[2] * dref[0] + l[3] * dref[1])])
}

/// The overlay as the sample's lattice (2 signed crosses or more) puts it: its turn, its hand, the cross on its
/// place. None without a lattice.
pub fn from_lattice(smp: &Sample, o: &Overlay) -> Option<Overlay> {
    let l = smp.lattice.as_ref()?;
    let mut n = o.clone();
    n.angle_deg = (l.a[1].atan2(l.a[0]).to_degrees() * 10.0).round() / 10.0;
    n.hand = l.hand();
    n.anchor = l.at(o.at_cross[0] as f64, o.at_cross[1] as f64);
    n.placed = true;
    Some(n)
}

thread_local! {
    /// the outlines last cut out (key, box in whole pitches) -> polylines in drawing um
    static CACHE: RefCell<Option<(String, [i64; 4], Vec<(bool, Vec<P2>)>)>> = const { RefCell::new(None) };
}

fn outlines(key: &str, lo: P2, hi: P2, pitch: f64) -> Vec<(bool, Vec<P2>)> {
    let q = [(lo[0] / pitch).floor() as i64 - 1, (lo[1] / pitch).floor() as i64 - 1, (hi[0] / pitch).ceil() as i64 + 1, (hi[1] / pitch).ceil() as i64 + 1];
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((k, b, v)) = c.as_ref() {
            if k == key && *b == q {
                return v.clone();
            }
        }
        let lo = [q[0] as f64 * pitch, q[1] as f64 * pitch];
        let hi = [q[2] as f64 * pitch, q[3] as f64 * pitch];
        let v: Vec<(bool, Vec<P2>)> = crate::litho::outlines(key, lo, hi).into_iter().map(|o| (o.closed, o.pts)).collect();
        *c = Some((key.to_string(), q, v.clone()));
        v
    })
}

pub fn draw(smp: &Sample, painter: &egui::Painter, view: &View) {
    let o = &smp.overlay;
    if o.key.is_empty() || !o.placed {
        return;
    }
    let Some(d) = design(&o.key) else { return };
    let a = to_stage(o, &d);
    let inv = a.inverse();
    let (vlo, vhi) = view.stage_box();
    let corners = [[vlo[0], vlo[1]], [vhi[0], vlo[1]], [vhi[0], vhi[1]], [vlo[0], vhi[1]]].map(|p| inv.apply(p));
    let lo = [corners.iter().map(|p| p[0]).fold(f64::MAX, f64::min), corners.iter().map(|p| p[1]).fold(f64::MAX, f64::min)];
    let hi = [corners.iter().map(|p| p[0]).fold(f64::MIN, f64::max), corners.iter().map(|p| p[1]).fold(f64::MIN, f64::max)];
    let pitch = d.pitch[0];
    let on_screen = pitch * view.scale;
    let alpha = (o.opacity.clamp(0.05, 1.0) * 255.0) as u8;
    let col = Color32::from_rgba_unmultiplied(255, 60, 200, alpha);
    let to = |p: P2| view.to_screen(a.apply(p));
    // the crosses this view holds (numbered from 1, as on the sample)
    let xr = (((lo[0] - d.origin[0]) / pitch).floor() as i32 + 1).max(1)..=(((hi[0] - d.origin[0]) / pitch).ceil() as i32 + 1).min(d.n[0]);
    let yr = (((lo[1] - d.origin[1]) / pitch).floor() as i32 + 1).max(1)..=(((hi[1] - d.origin[1]) / pitch).ceil() as i32 + 1).min(d.n[1]);
    let count = (xr.end() - xr.start() + 1).max(0) as i64 * (yr.end() - yr.start() + 1).max(0) as i64;
    if on_screen < 40.0 {
        // from afar: a small cross at each, every second or fourth when they crowd
        if count > 20_000 {
            return;
        }
        let every = if on_screen < 6.0 { 4 } else if on_screen < 12.0 { 2 } else { 1 };
        for x in xr.clone().step_by(every) {
            for y in yr.clone().step_by(every) {
                let p = to(d.at(x as f64, y as f64));
                painter.line_segment([p - egui::vec2(3.0, 0.0), p + egui::vec2(3.0, 0.0)], Stroke::new(1.0, col));
                painter.line_segment([p - egui::vec2(0.0, 3.0), p + egui::vec2(0.0, 3.0)], Stroke::new(1.0, col));
            }
        }
        return;
    }
    // closer: every outline of the drawing in view
    for (closed, pts) in outlines(&o.key, lo, hi, pitch) {
        if pts.len() < 2 {
            continue;
        }
        let mut s: Vec<Pos2> = pts.iter().map(|&p| to(p)).collect();
        if closed {
            s.push(s[0]);
        }
        painter.add(Shape::line(s, Stroke::new(1.0, col)));
    }
    // the crosses' numbers where they read
    if on_screen > 80.0 && count < 400 {
        for x in xr.clone() {
            for y in yr.clone() {
                let p = to(d.at(x as f64, y as f64));
                painter.text(p + egui::vec2(8.0, -8.0), Align2::LEFT_BOTTOM, format!("{x},{y}"), FontId::monospace(11.0), col);
            }
        }
    }
}

/// The drawing's controls: which, where, the turn (0.1 degree), mirror, from the crosses, how strong.
pub fn controls(app: &mut crate::App, ui: &mut egui::Ui) -> bool {
    let mut changed = false;
    let mut o = app.proj.sample().overlay.clone();
    ui.horizontal(|ui| {
        ui.label("Drawing");
        for (k, name, tip) in [("", "Off", "no drawing over the maps"), ("opt", "Optical 30", "Optical 30 x 30, pitch 200 um"), ("el", "E-beam 56", "E-beam 56 x 56, pitch 90 um")] {
            if ui.selectable_label(o.key == k, name).on_hover_text(tip).clicked() && o.key != k {
                o.key = k.to_string();
                if let Some(d) = design(k) {
                    o.at_cross = [(d.n[0] + 1) / 2, (d.n[1] + 1) / 2];
                }
                o.placed = false;
                changed = true;
            }
        }
    });
    if o.key.is_empty() {
        if changed {
            app.proj.sample_mut().overlay = o;
            app.changed();
        }
        return changed;
    }
    ui.horizontal(|ui| {
        if ui.button("Place here").on_hover_text("its cross (the one below) on the middle of the view; then move the frames onto it").clicked() {
            o.anchor = app.center;
            o.placed = true;
            changed = true;
        }
        let lat = from_lattice(app.proj.sample(), &o);
        if ui.add_enabled(lat.is_some(), egui::Button::new("From crosses")).on_hover_text("turn, mirror and place from the crosses signed on the maps (2 or more)").on_disabled_hover_text("sign 2 crosses first").clicked() {
            if let Some(n) = lat {
                o = n;
                changed = true;
            }
        }
        ui.label("cross");
        changed |= ui.add(egui::DragValue::new(&mut o.at_cross[0]).range(1..=99)).changed();
        changed |= ui.add(egui::DragValue::new(&mut o.at_cross[1]).range(1..=99)).changed();
    });
    ui.horizontal(|ui| {
        ui.label("turn");
        if ui.small_button("-0.1").clicked() {
            o.angle_deg -= 0.1;
            changed = true;
        }
        changed |= ui.add(egui::DragValue::new(&mut o.angle_deg).speed(0.1).fixed_decimals(1).suffix(" deg").range(-180.0..=180.0)).changed();
        if ui.small_button("+0.1").clicked() {
            o.angle_deg += 0.1;
            changed = true;
        }
        let mut m = o.hand < 0.0;
        if ui.checkbox(&mut m, "mirror").on_hover_text("the drawing seen from the other side (the stage's y against the drawing's)").changed() {
            o.hand = if m { -1.0 } else { 1.0 };
            changed = true;
        }
        changed |= ui.add(egui::Slider::new(&mut o.opacity, 0.1..=1.0).show_value(false)).on_hover_text("how strong the drawing is drawn").changed();
    });
    o.angle_deg = (o.angle_deg * 10.0).round() / 10.0;
    if changed {
        app.proj.sample_mut().overlay = o;
        app.changed();
    }
    changed
}

/// Stage point -> which cross of the drawing it is nearest, and how far (um, stage): "this crystal lies by
/// cross (X, Y)".
pub fn nearest_cross(smp: &Sample, p: P2) -> Option<([i32; 2], f64)> {
    let o = &smp.overlay;
    if o.key.is_empty() || !o.placed {
        return None;
    }
    let d = design(&o.key)?;
    let q = to_stage(o, &d).inverse().apply(p);
    let x = (((q[0] - d.origin[0]) / d.pitch[0]).round() as i32 + 1).clamp(1, d.n[0]);
    let y = (((q[1] - d.origin[1]) / d.pitch[1]).round() as i32 + 1).clamp(1, d.n[1]);
    let at = to_stage(o, &d).apply(d.at(x as f64, y as f64));
    Some(([x, y], geom::len(geom::sub(at, p))))
}
