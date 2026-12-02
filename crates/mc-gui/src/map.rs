//! The map: everything in stage micrometres, drawn in one transform. Pan with the mouse (drag), zoom with the
//! wheel, move the stage with the arrow keys or a double click; the tools add selections and crosses.

use crate::geom::{self, Rect, P2};
use crate::picture::View;
use crate::keys::Act;
use crate::{cross, export, scan, thumb_picture, App, Tool};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Sense, Shape, Stroke};
use serde_json::json;
use std::sync::Arc;

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let rect = resp.rect;
    // the map takes clicks, not the keyboard: keys stay shortcuts (arrows would otherwise move focus around)
    if resp.has_focus() {
        resp.surrender_focus();
    }
    if !ui.ctx().text_edit_focused() && app.capturing.is_none() && app.keys.pressed(ui, Act::Fit) {
        app.fit = true;
    }
    let turn = app.view_turn();
    if app.fit {
        app.fit = false;
        if let Some(e) = app.proj.sample().extent() {
            // the sample's box as it stands on the (maybe turned) screen, at 1 px per um
            let unit = View { center: e.center(), scale: 1.0, rect, flip_x: app.flip_x, flip_y: app.flip_y, swap: app.swap, turn };
            let c = e.corners().map(|q| unit.dir_to_screen(geom::sub(q, e.center())));
            let zw = c.iter().map(|q| q[0]).fold(f64::MIN, f64::max) - c.iter().map(|q| q[0]).fold(f64::MAX, f64::min);
            let zh = c.iter().map(|q| q[1]).fold(f64::MIN, f64::max) - c.iter().map(|q| q[1]).fold(f64::MAX, f64::min);
            app.scale = ((rect.width() as f64 / zw.max(1.0)).min(rect.height() as f64 / zh.max(1.0)) * 0.8).clamp(0.002, 50.0);
            app.center = e.center();
            app.follow = false;
        }
    }
    if let Some(e) = app.zoom_to.take() {
        let unit = View { center: e.center(), scale: 1.0, rect, flip_x: app.flip_x, flip_y: app.flip_y, swap: app.swap, turn };
        let c = e.corners().map(|q| unit.dir_to_screen(geom::sub(q, e.center())));
        let zw = c.iter().map(|q| q[0]).fold(f64::MIN, f64::max) - c.iter().map(|q| q[0]).fold(f64::MAX, f64::min);
        let zh = c.iter().map(|q| q[1]).fold(f64::MIN, f64::max) - c.iter().map(|q| q[1]).fold(f64::MAX, f64::min);
        app.scale = ((rect.width() as f64 / zw.max(1.0)).min(rect.height() as f64 / zh.max(1.0)) * 0.85).clamp(0.002, 50.0);
        app.center = e.center();
    }
    let mut view = View { center: app.center, scale: app.scale, rect, flip_x: app.flip_x, flip_y: app.flip_y, swap: app.swap, turn };
    let ctx = ui.ctx().clone();
    let stage = app.link.stage_pos();

    // ---- input: pan, zoom, keys
    // the Draft editor: the left button picks a frame and drags it (Shift: all the frames); elsewhere it pans
    let edited = editor_input(app, &resp, ui, &view);
    // Move map: the left button drags that selection's map (the others still pan the view)
    if edited {
    } else if let (Some(id), true) = (app.nudging, resp.dragged_by(egui::PointerButton::Primary)) {
        let d = resp.drag_delta();
        if d != egui::Vec2::ZERO {
            let a = view.to_stage(rect.center());
            let b = view.to_stage(rect.center() + d);
            app.nudge(id, geom::sub(b, a));
        }
    } else if resp.dragged_by(egui::PointerButton::Primary) || resp.dragged_by(egui::PointerButton::Middle) || resp.dragged_by(egui::PointerButton::Secondary) {
        let d = resp.drag_delta();
        let a = view.to_stage(rect.center());
        let b = view.to_stage(rect.center() - d);
        app.center = geom::add(app.center, geom::sub(b, a));
        app.follow = false;
    }
    if let Some(hover) = resp.hover_pos() {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let k = zoom as f64 * (scroll as f64 / 300.0).exp();
        if (k - 1.0).abs() > 1e-4 {
            let before = view.to_stage(hover);
            app.scale = (app.scale * k).clamp(0.002, 50.0);
            view.scale = app.scale;
            let after = view.to_stage(hover);
            app.center = geom::add(app.center, geom::sub(before, after));
            app.follow = false;
        }
    }
    view.center = app.center;
    if !ui.ctx().text_edit_focused() && app.capturing.is_none() {
        keys(app, ui, stage, &view);
    }

    // ---- drawing, back to front
    painter.rect_filled(rect, 0.0, Color32::from_gray(24));
    grid(&painter, &view);
    let mut budget = 12usize;
    let mut missing = false;
    for t in app.thumbs.iter_mut() {
        missing |= t.draw(&ctx, &painter, &view, app.frame_no, &mut budget);
    }
    // stitched maps: bottom of the list first, so the top of the list lies on top
    let sample = app.proj.sample().clone();
    let vb = view.stage_box();
    // every map, whatever objective took it
    for s in sample.selections.iter().rev() {
        // in the editor: its frames, each where it is put, instead of the map
        if app.editor.as_ref().is_some_and(|e| e.sel == s.id) {
            let mut ed = app.editor.take().unwrap();
            missing |= ed.draw(&ctx, &painter, &view, s.fix, app.frame_no, &mut budget);
            app.editor = Some(ed);
            continue;
        }
        if let Some(m) = s.best_scan().and_then(|sc| sc.map.clone()) {
            let (Some(raw), Some(&(w, h))) = (app.map_raw.get(&m).copied(), app.map_size.get(&m)) else { continue };
            if s.opacity <= 0.004 || !s.visible {
                continue;
            }
            // where the map stands: as stitched, then Align's correction
            let place = s.fix.map(|f| raw.then(&f)).unwrap_or(raw);
            // on the screen at all?
            let c = [[0.0, 0.0], [w as f64, 0.0], [w as f64, h as f64], [0.0, h as f64]].map(|q| place.apply(q));
            if c.iter().all(|q| q[0] < vb.0[0]) || c.iter().all(|q| q[0] > vb.1[0]) || c.iter().all(|q| q[1] < vb.0[1]) || c.iter().all(|q| q[1] > vb.1[1]) {
                continue;
            }
            let tint = Color32::from_white_alpha((s.opacity.clamp(0.0, 1.0) * 255.0).round() as u8);
            // from afar its small copy does; closer (a pixel of the copy larger than a screen pixel) the whole
            // map is asked for, and drawn once it is in memory
            let k = app.overviews.get(&m).map(|o| o.1).unwrap_or(1.0);
            // (a pixel of the copy shown larger than a screen pixel would look soft: the whole map before that)
            let close = k * place.scale() * view.scale > 0.9;
            if close || app.nudging == Some(s.id) {
                app.want_full.insert(m.clone());
            }
            match (close, app.maps.get_mut(&m)) {
                (true, Some(p)) => {
                    let d = app.map_div.get(&m).copied().unwrap_or(1) as f64;
                    let a = place.0;
                    p.to_stage = geom::Affine([a[0] * d, a[1] * d, a[2], a[3] * d, a[4] * d, a[5]]);
                    p.tint = tint;
                    missing |= p.draw(&ctx, &painter, &view, app.frame_no, &mut budget);
                }
                _ => {
                    if let Some((p, k)) = app.overviews.get_mut(&m) {
                        let a = place.0;
                        p.to_stage = geom::Affine([a[0] * *k, a[1] * *k, a[2], a[3] * *k, a[4] * *k, a[5]]);
                        p.tint = tint;
                        missing |= p.draw(&ctx, &painter, &view, app.frame_no, &mut budget);
                    }
                    missing |= close;
                }
            }
        }
    }
    // the lithography drawing over the maps, fixed (the editor moves frames onto it)
    crate::overlay::draw(&sample, &painter, &view);
    for s in sample.selections.iter().rev() {
        selection(&painter, &view, s, app.focus == Some(s.id), &app.proj.tags);
    }
    live(app, &ctx, &painter, &view, &mut budget);
    focus_marks(app, &painter, &view, resp.hover_pos().map(|h| view.to_stage(h)));
    // a corner of the substrate found: its two edges, red and blue, for the operator to say which runs left-right
    if let Some((_, c)) = &app.corner {
        let o = app.proj.optics();
        let at = view.to_screen(c.stage(o));
        let f = o.field_um();
        let len = 0.35 * f[0].min(f[1]);
        for (e, col) in c.edges().iter().zip([Color32::from_rgb(240, 90, 70), Color32::from_rgb(90, 160, 255)]) {
            let to = view.to_screen(geom::add(c.stage(o), geom::mul(*e, len)));
            painter.arrow(at, to - at, Stroke::new(4.0, col));
        }
        painter.circle_stroke(at, 6.0, Stroke::new(2.0, Color32::from_rgb(250, 200, 80)));
    }
    // the lattice and the crosses over everything, the live picture included
    if let Some(l) = &sample.lattice {
        lattice(&painter, &view, l, &sample);
    }
    // every cross the lattice was fitted to, where it lies now: green within 0.3 um of its node, amber beyond
    for (p, e, signed) in &app.cross_marks {
        let q = view.to_screen(*p);
        if rect.contains(q) {
            let col = if *e < 0.3 { Color32::from_rgb(90, 220, 120) } else { Color32::from_rgb(250, 180, 60) };
            painter.circle_stroke(q, if *signed { 7.0 } else { 5.0 }, Stroke::new(1.5, col));
            if *e >= 0.3 && view.scale > 0.5 {
                painter.text(q + egui::vec2(8.0, -14.0), egui::Align2::LEFT_BOTTOM, format!("{e:.2} um"), egui::FontId::monospace(11.0), col);
            }
        }
    }
    for c in sample.crosses.iter().filter(|c| sample.cross_active(c)) {
        let p = view.to_screen(c.at);
        painter.circle_stroke(p, 7.0, Stroke::new(2.0, Color32::from_rgb(255, 60, 60)));
        let (t, col) = match c.label {
            Some(l) => (format!("{},{}", l[0], l[1]), Color32::from_rgb(255, 90, 90)),
            None => ("?".to_string(), Color32::from_gray(200)),
        };
        painter.text(p + egui::vec2(9.0, -9.0), Align2::LEFT_BOTTOM, t, FontId::monospace(12.0), col);
    }
    if let Some(p) = stage {
        let s = view.to_screen([p[0], p[1]]);
        let c = Color32::from_rgba_unmultiplied(255, 255, 255, 140);
        painter.line_segment([s - egui::vec2(10.0, 0.0), s + egui::vec2(10.0, 0.0)], Stroke::new(1.0, c));
        painter.line_segment([s - egui::vec2(0.0, 10.0), s + egui::vec2(0.0, 10.0)], Stroke::new(1.0, c));
    }

    // ---- tools
    let hover = resp.hover_pos().map(|h| view.to_stage(h));
    match app.tool {
        Tool::Select => {
            // frames this rectangle takes with the objective on the microscope: over the quick limit it is refused
            let count = |r: &Rect| {
                let o = app.proj.optics();
                (scan::frames(r, o, app.proj.scan.overlap_quality, app.proj.step_um), scan::frames(r, o, app.proj.scan.overlap_quality, app.proj.step_um))
            };
            if let (Some(a), Some(h)) = (app.anchor, hover) {
                let r = Rect::from_corners(a, h, app.proj.step_um);
                let (nq, nh) = count(&r);
                let col = if nq > scan::QUICK_MAX { Color32::from_rgb(255, 80, 60) } else { Color32::YELLOW };
                outline(&painter, &view, &r, Stroke::new(1.5, col));
                let sz = r.size();
                let quality = if nh > scan::QUALITY_MAX { format!("quality: too big (>{})", scan::QUALITY_MAX) } else { format!("quality {nh}") };
                let text = format!("{:.0} x {:.0} um, {}\nframes: quick {nq} of {}, {quality}", sz[0], sz[1], app.proj.optics().objective, scan::QUICK_MAX);
                painter.text(resp.hover_pos().unwrap() + egui::vec2(14.0, 14.0), Align2::LEFT_TOP, text, FontId::monospace(12.0), col);
            }
            if resp.clicked() {
                if let Some(h) = hover {
                    match app.anchor.take() {
                        None => app.anchor = Some(h),
                        Some(a) => {
                            let r = Rect::from_corners(a, h, app.proj.step_um);
                            let (nq, _) = count(&r);
                            if nq > scan::QUICK_MAX {
                                app.message = format!("too big: {nq} frames with {}, at most {}; draw a smaller one or put a weaker objective on", app.proj.optics().objective, scan::QUICK_MAX);
                                app.anchor = Some(a);
                            } else if r.size()[0] > 0.0 && r.size()[1] > 0.0 {
                                let id = app.proj.add_selection(r);
                                let nm = app.proj.sample().selections.iter().find(|s| s.id == id).map(|s| s.name.clone()).unwrap_or_default();
                                app.act("selection", serde_json::json!({"selection": nm, "selection_id": id, "x0": r.x0, "y0": r.y0, "x1": r.x1, "y1": r.y1}));
                                app.focus = Some(id);
                                app.changed();
                            }
                        }
                    }
                }
            }
            if app.keys.pressed(ui, Act::Cancel) {
                app.anchor = None;
            }
        }
        Tool::Lattice => {
            if resp.clicked() {
                if let Some(h) = hover {
                    add_cross(app, h);
                }
            }
        }
        Tool::White => {
            if resp.clicked() {
                if let Some(h) = hover {
                    pick_white(app, h);
                }
            }
        }
        Tool::Focus => {
            // a click on a focus point removes it
            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let ob = app.proj.optics().objective.clone();
                    let marks = app.proj.sample().focus_marks.get(&ob).cloned().unwrap_or_default();
                    if let Some(k) = marks.iter().position(|m| (view.to_screen([m[0], m[1]]) - pos).length() < 12.0) {
                        let m = marks[k];
                        if let Some(list) = app.proj.sample_mut().focus_marks.get_mut(&ob) {
                            list.remove(k);
                        }
                        app.act("focus point removed", serde_json::json!({"objective": ob, "x": m[0], "y": m[1], "z": m[2]}));
                        app.message = format!("focus point at ({:.0}, {:.0}) removed", m[0], m[1]);
                        app.changed();
                    }
                }
            }
            if app.keys.pressed(ui, Act::Done) && !ui.ctx().text_edit_focused() {
                app.mark_focus();
            }
        }
        Tool::Explore => {}
    }
    if resp.double_clicked() && matches!(app.tool, Tool::Explore | Tool::Focus) {
        if let Some(h) = hover {
            app.link.send(json!({"cmd": "goto", "x": h[0], "y": h[1]}));
        }
    }
    // where the right button went down (under the menu the map is no longer hovered: the button had vanished)
    if resp.secondary_clicked() {
        app.menu_at = hover;
    }
    resp.context_menu(|ui| {
        if let Some(h) = app.menu_at {
            if ui.button(format!("Move the stage here ({:.0}, {:.0})", h[0], h[1])).clicked() {
                app.link.send(json!({"cmd": "goto", "x": h[0], "y": h[1]}));
                app.message = format!("stage to ({:.1}, {:.1}) um", h[0], h[1]);
                ui.close();
            }
            if ui.button("Centre the view here").clicked() {
                app.center = h;
                app.follow = false;
                ui.close();
            }
        }
    });
    if let Some(h) = hover {
        painter.text(rect.left_bottom() + egui::vec2(8.0, -8.0), Align2::LEFT_BOTTOM, format!("{:9.1} {:9.1} um", h[0], h[1]), FontId::monospace(12.0), Color32::from_gray(200));
    }
    scale_bar(&painter, &view);

    // Follow (F): the view goes with the stage, but only when the stage nears the edge of what is seen (the view
    // does not jump back to the stage after every look around)
    if app.follow {
        if let Some(p) = stage {
            let s = view.to_screen([p[0], p[1]]);
            let inner = rect.shrink2(egui::vec2(rect.width() * 0.15, rect.height() * 0.15));
            if !inner.contains(s) {
                app.center = [p[0], p[1]];
            }
        }
    }
    for t in app.thumbs.iter_mut() {
        t.evict(app.frame_no, 300);
    }
    for p in app.maps.values_mut() {
        p.evict(app.frame_no, 300);
    }
    for (p, _) in app.overviews.values_mut() {
        p.evict(app.frame_no, 300);
    }
    if missing {
        ctx.request_repaint();
    }
}

fn keys(app: &mut App, ui: &egui::Ui, stage: Option<[f64; 3]>, view: &View) {
    let f = app.proj.optics().field_um();
    let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
    // the Draft editor with a frame picked: the arrows move it a frame pixel (Shift: ten) the way they point on
    // the screen, along the frame's own pixel axes; Esc lets it go
    if let Some(mut ed) = app.editor.take() {
        let mut used = false;
        if let Some(i) = ed.picked.filter(|&i| i < ed.frames.len()) {
            if app.keys.pressed(ui, Act::Cancel) {
                ed.picked = None;
                used = true;
            }
            let fix = app.proj.sample().selections.iter().find(|s| s.id == ed.sel).and_then(|s| s.fix);
            for (k, dx, dy) in [(Act::Left, -1.0, 0.0), (Act::Right, 1.0, 0.0), (Act::Up, 0.0, -1.0), (Act::Down, 0.0, 1.0)] {
                if app.keys.pressed(ui, k) {
                    let px = ed.stage_to_px(fix, view.dir_to_stage([dx, dy]));
                    // the frame axis nearest to the arrow's direction, one pixel (ten with Shift)
                    let n = if shift { 10.0 } else { 1.0 };
                    let step = if px[0].abs() >= px[1].abs() { [px[0].signum() * n, 0.0] } else { [0.0, px[1].signum() * n] };
                    ed.frames[i].off = geom::add(ed.frames[i].off, step);
                    ed.dirty = true;
                    used = true;
                }
            }
        }
        app.editor = Some(ed);
        if used {
            return;
        }
    }
    let frac = if shift { 0.1 } else if ctrl { 1.0 } else { app.arrow_frac };
    // an arrow moves the picture that way on the screen, however the view is turned or mirrored
    // Move map: the arrows move that selection's map, one map pixel (Shift: ten), not the stage
    if let Some(id) = app.nudging {
        if app.keys.pressed(ui, Act::Done) || app.keys.pressed(ui, Act::Cancel) {
            app.nudging = None;
            app.message = "map moved: it stays where you put it (the pencil on its card: Align again / As stitched)".into();
            return;
        }
        // one pixel as seen: a map pixel, or a screen pixel when zoomed out (a map pixel is then too small to see)
        let px = app.proj.sample().selections.iter().find(|s| s.id == id).and_then(|s| s.best_scan()).and_then(|b| b.map.as_ref()).and_then(|m| app.map_raw.get(m)).map(|a| a.scale()).unwrap_or(0.0);
        let px = px.max(1.0 / view.scale.max(1e-9));
        let step = px * if shift { 10.0 } else { 1.0 };
        for (k, dx, dy) in [(Act::Left, -1.0, 0.0), (Act::Right, 1.0, 0.0), (Act::Up, 0.0, -1.0), (Act::Down, 0.0, 1.0)] {
            if app.keys.pressed(ui, k) {
                let s = view.dir_to_stage([dx, dy]);
                let n = geom::len(s);
                app.nudge(id, geom::mul(s, step / n));
            }
        }
        return;
    }
    let mut d = [0.0, 0.0];
    for (k, dx, dy) in [(Act::Left, -1.0, 0.0), (Act::Right, 1.0, 0.0), (Act::Up, 0.0, -1.0), (Act::Down, 0.0, 1.0)] {
        // the arrows as set in Controls (the picture stays as it is). First the keys exchanged: with "left with
        // right" the right key does what the left one did, with "up with down" likewise; then swap: up moves
        // as right did, down as left, right as up, left as down (screen y grows down)
        let dx = if app.arrow_rev_x { -dx } else { dx };
        let dy = if app.arrow_rev_y { -dy } else { dy };
        let (dx, dy) = if app.arrow_swap { (-dy, -dx) } else { (dx, dy) };
        if let Some([r, u]) = app.arrow_dirs {
            // taught arrows: right / up as the operator sees the stage, whatever the screen shows
            if app.keys.pressed(ui, k) {
                let s = [dx * r[0] - dy * u[0], dx * r[1] - dy * u[1]];
                let step = f[0].min(f[1]) * frac;
                d = geom::add(d, geom::mul(s, step / geom::len(s).max(1e-9)));
            }
            continue;
        }
        if app.keys.pressed(ui, k) {
            let s = view.dir_to_stage([dx, dy]);
            let n = geom::len(s);
            let step = if dx != 0.0 { f[0] } else { f[1] } * frac;
            d = geom::add(d, geom::mul(s, step / n));
        }
    }
    // the queue on PC 1 runs them in order; while it is busy, pressing more only piles up moves
    let queued = app.link.state.lock().unwrap().telemetry["queue"].as_u64().unwrap_or(0);
    if (d[0] != 0.0 || d[1] != 0.0) && queued < 2 && stage.is_some() {
        app.link.send(json!({"cmd": "move", "dx": d[0], "dy": d[1]}));
    }
    // focus by hand: the . / , keys (with > / < on them) or PageUp / PageDown move z by the step in Settings;
    // with Shift held (> and < themselves) five steps
    for (k, sign) in [(Act::ZUp2, 1.0), (Act::ZDown2, -1.0), (Act::ZUp, 1.0), (Act::ZDown, -1.0)] {
        if app.keys.pressed(ui, k) && stage.is_some() {
            let step = app.proj.scan.z_step_um * if shift { 5.0 } else { 1.0 };
            app.link.send(json!({"cmd": "move", "dz": sign * step}));
        }
    }
    if app.keys.pressed(ui, Act::Stop) {
        app.stop_all();
    }
    if app.keys.pressed(ui, Act::Light) {
        app.toggle_light();
    }
    if app.keys.pressed(ui, Act::Follow) {
        app.follow = true;
    }
    if app.keys.pressed(ui, Act::Focus) {
        app.focus_here();
    }
    if app.keys.pressed(ui, Act::GoTo) {
        app.open_goto();
    }
    if app.keys.pressed(ui, Act::Snap) {
        app.link.send(json!({"cmd": "snap"}));
    }
}

/// Grid lines every 10^k um, chosen for the zoom.
fn grid(painter: &egui::Painter, view: &View) {
    let target = 80.0 / view.scale; // about 80 px apart
    let step = 10f64.powf(target.log10().ceil());
    let (a, b) = view.stage_box();
    let c = Color32::from_gray(45);
    let mut x = (a[0] / step).floor() * step;
    while x <= b[0] {
        painter.line_segment([view.to_screen([x, a[1]]), view.to_screen([x, b[1]])], Stroke::new(1.0, c));
        x += step;
    }
    let mut y = (a[1] / step).floor() * step;
    while y <= b[1] {
        painter.line_segment([view.to_screen([a[0], y]), view.to_screen([b[0], y])], Stroke::new(1.0, c));
        y += step;
    }
}

fn scale_bar(painter: &egui::Painter, view: &View) {
    let target = 120.0 / view.scale;
    let step = [1.0, 2.0, 5.0].iter().map(|k| k * 10f64.powf(target.log10().floor())).filter(|s| *s <= target).last().unwrap_or(1.0);
    let len = (step * view.scale) as f32;
    let p = view.rect.right_bottom() + egui::vec2(-20.0 - len, -16.0);
    painter.line_segment([p, p + egui::vec2(len, 0.0)], Stroke::new(3.0, Color32::WHITE));
    let label = if step >= 1000.0 { format!("{} mm", step / 1000.0) } else { format!("{step} um") };
    painter.text(p + egui::vec2(len / 2.0, -4.0), Align2::CENTER_BOTTOM, label, FontId::monospace(12.0), Color32::WHITE);
}

/// The focus points of the objective on: drawn in the Focus points tool (dimmer in the others), with the z they
/// give under the cursor.
fn focus_marks(app: &App, painter: &egui::Painter, view: &View, hover: Option<[f64; 2]>) {
    let ob = &app.proj.optics().objective;
    let Some(marks) = app.proj.sample().focus_marks.get(ob).filter(|m| !m.is_empty()) else {
        if app.tool == Tool::Focus {
            if let Some(h) = hover {
                painter.text(view.to_screen(h) + egui::vec2(14.0, 14.0), Align2::LEFT_TOP, format!("no points for {ob} yet: focus here, Enter marks it"), FontId::proportional(12.0), Color32::from_rgb(120, 220, 255));
            }
        }
        return;
    };
    let on = app.tool == Tool::Focus;
    let col = if on { Color32::from_rgb(120, 220, 255) } else { Color32::from_rgba_unmultiplied(120, 220, 255, 110) };
    for (k, m) in marks.iter().enumerate() {
        let c = view.to_screen([m[0], m[1]]);
        let d = 6.0;
        painter.add(Shape::closed_line(vec![c + egui::vec2(0.0, -d), c + egui::vec2(d, 0.0), c + egui::vec2(0.0, d), c + egui::vec2(-d, 0.0)], Stroke::new(2.0, col)));
        if on {
            painter.text(c + egui::vec2(9.0, -9.0), Align2::LEFT_BOTTOM, format!("F{} z {:.1}", k + 1, m[2]), FontId::proportional(12.0), col);
        }
    }
    if on {
        if let Some(h) = hover {
            if let Some(z) = crate::focus::z_from_marks(marks, h[0], h[1]) {
                painter.text(view.to_screen(h) + egui::vec2(14.0, 14.0), Align2::LEFT_TOP, format!("z here {z:.1} um (4 nearest of {}, by 1/distance)", marks.len()), FontId::proportional(12.0), col);
            }
        }
    }
}

pub fn outline(painter: &egui::Painter, view: &View, r: &Rect, stroke: Stroke) {
    let pts: Vec<Pos2> = r.corners().iter().map(|p| view.to_screen(*p)).collect();
    painter.add(Shape::closed_line(pts, stroke));
}

fn selection(painter: &egui::Painter, view: &View, s: &crate::project::Selection, focused: bool, tags: &[crate::project::Tag]) {
    let [r, g, b] = s.color;
    let col = Color32::from_rgb(r, g, b);
    let w = if focused { 3.0 } else { 1.5 };
    // the frame goes with its map: where Align or a Move by hand put it
    let c0 = s.rect.center();
    let d = s.fix.map(|f| geom::sub(f.apply(c0), c0)).unwrap_or([0.0, 0.0]);
    let moved = Rect { x0: s.rect.x0 + d[0], y0: s.rect.y0 + d[1], x1: s.rect.x1 + d[0], y1: s.rect.y1 + d[1] };
    let s_rect = &moved;
    outline(painter, view, s_rect, Stroke::new(w, col));
    let pts: Vec<Pos2> = s_rect.corners().iter().map(|p| view.to_screen(*p)).collect();
    if s.best_scan().is_none() {
        painter.add(Shape::convex_polygon(pts.clone(), Color32::from_rgba_unmultiplied(r, g, b, 25), Stroke::NONE));
    }
    // the name at the corner that is top left on the screen
    let tl = pts.iter().min_by(|a, b| (a.x + a.y).partial_cmp(&(b.x + b.y)).unwrap()).copied().unwrap();
    let r = painter.text(tl + egui::vec2(4.0, 2.0), Align2::LEFT_TOP, &s.name, FontId::proportional(13.0), col);
    // its tags after the name, each in its colour
    let mut x = r.right() + 6.0;
    for name in &s.tags {
        let c = tags.iter().find(|t| &t.name == name).map(|t| Color32::from_rgb(t.color[0], t.color[1], t.color[2])).unwrap_or(Color32::GRAY);
        let g = painter.layout_no_wrap(name.clone(), FontId::proportional(11.0), Color32::BLACK);
        let rr = egui::Rect::from_min_size(Pos2::new(x, r.top() + 1.0), g.size() + egui::vec2(8.0, 2.0));
        painter.rect_filled(rr, 6.0, c);
        painter.galley(rr.min + egui::vec2(4.0, 1.0), g, Color32::BLACK);
        x = rr.right() + 4.0;
    }
    // centre of mass
    let c = view.to_screen(s_rect.center());
    painter.circle_stroke(c, 4.0, Stroke::new(1.5, col));
}

/// The red lattice: lines through the crosses over the sample's selections, numbers in the squares.
fn lattice(painter: &egui::Painter, view: &View, l: &geom::Lattice, sample: &crate::project::Sample) {
    let Some(ext) = sample.extent() else { return };
    // only the squares the drawing has (between its crosses 1..n), none past its last cross
    let n = sample.design.as_ref().map(|d| d.n);
    let cells = export::cells_in_design(l, &ext, n);
    if cells.is_empty() || cells.len() > 20_000 {
        return;
    }
    let (i0, i1) = (cells.iter().map(|c| c[0]).min().unwrap(), cells.iter().map(|c| c[0]).max().unwrap() + 1);
    let (j0, j1) = (cells.iter().map(|c| c[1]).min().unwrap(), cells.iter().map(|c| c[1]).max().unwrap() + 1);
    let red = Stroke::new(1.2, Color32::from_rgb(230, 40, 40));
    // each line only along the existing squares (the extent may hold squares on one side only)
    for i in i0..=i1 {
        let js: Vec<i32> = cells.iter().filter(|c| c[0] == i || c[0] == i - 1).map(|c| c[1]).collect();
        let (Some(a), Some(b)) = (js.iter().min(), js.iter().max()) else { continue };
        painter.line_segment([view.to_screen(l.at(i as f64, *a as f64)), view.to_screen(l.at(i as f64, (*b + 1) as f64))], red);
    }
    for j in j0..=j1 {
        let is: Vec<i32> = cells.iter().filter(|c| c[1] == j || c[1] == j - 1).map(|c| c[0]).collect();
        let (Some(a), Some(b)) = (is.iter().min(), is.iter().max()) else { continue };
        painter.line_segment([view.to_screen(l.at(*a as f64, j as f64)), view.to_screen(l.at((*b + 1) as f64, j as f64))], red);
    }
    // numbers in the top left corner of each square (as the screen shows it), once 2 crosses are marked
    let cell_px = geom::len(l.a) * view.scale;
    if cell_px > 40.0 && sample.crosses.iter().filter(|c| c.label.is_some()).count() >= 2 {
        let size = (cell_px / 9.0).clamp(10.0, 20.0) as f32;
        let orient = export::Orient::of(l, view.flip_x, view.flip_y, view.swap, view.turn);
        for c in &cells {
            let (i, j) = (c[0] as f64, c[1] as f64);
            let corners = [l.at(i, j), l.at(i + 1.0, j), l.at(i + 1.0, j + 1.0), l.at(i, j + 1.0)].map(|p| view.to_screen(p));
            let tl = corners.iter().min_by(|a, b| (a.x + a.y).partial_cmp(&(b.x + b.y)).unwrap()).copied().unwrap();
            if view.rect.contains(tl) {
                // the number of the cross at this corner
                let n = orient.top_left(*c);
                painter.text(tl + egui::vec2(4.0, 3.0), Align2::LEFT_TOP, format!("{},{}", n[0], n[1]), FontId::monospace(size), Color32::from_rgba_unmultiplied(255, 70, 70, 220));
            }
        }
    }
}

/// The live picture where the camera is now, with a frame around it and a crosshair in its centre.
fn live(app: &mut App, ctx: &egui::Context, painter: &egui::Painter, view: &View, budget: &mut usize) {
    let live = {
        let s = app.link.state.lock().unwrap();
        s.live.as_ref().map(|l| (l.seq, l.rgb.clone(), l.div, l.xyz, l.moving))
    };
    let Some((seq, rgb, div, xyz, moving)) = live else { return };
    let stage = [xyz[0], xyz[1]];
    // where the picture really is on the MStitchX map under it (while the stage stands where it was placed):
    // the rectangle and the picture are drawn there, so the camera and the map always agree
    let placed: Option<(P2, f64)> = app.xlive_fix.as_ref().and_then(|(_, fix, v)| {
        if !v["ok"].as_bool().unwrap_or(false) {
            return None;
        }
        let q = [v["picture_um"][0].as_f64()?, v["picture_um"][1].as_f64()?];
        Some((fix.map(|f| f.apply(q)).unwrap_or(q), v["spread_um"].as_f64().unwrap_or(0.0)))
    });
    let p = placed.map(|x| x.0).unwrap_or(stage);
    if app.live_pic.as_ref().map(|x| x.0) != Some(seq) {
        app.live_pic = Some((seq, thumb_picture(&app.proj.optics(), p, rgb.clone(), div, 1.0, 0)));
        // the preview map keeps a small copy wherever the camera stood still
        let f = app.proj.optics().field_um();
        if !moving && geom::len(geom::sub(p, app.last_thumb.0)) > f[0].min(f[1]) / 3.0 && app.last_thumb.1.elapsed().as_millis() > 300 {
            let small = Arc::new(rgb.half());
            let n = app.thumbs.len() + 1;
            app.thumbs.push(thumb_picture(&app.proj.optics(), p, small, div * 2.0, 1.0, n));
            if app.thumbs.len() > 5000 {
                app.thumbs.remove(0);
            }
            app.last_thumb = (p, std::time::Instant::now());
        }
    }
    if let Some((_, pic)) = app.live_pic.as_mut() {
        *budget += 1; // the live picture always gets its upload
        pic.draw(ctx, painter, view, app.frame_no, budget);
        pic.evict(app.frame_no, 2);
    }
    let corners: Vec<Pos2> = app.proj.optics().frame_corners(p).iter().map(|c| view.to_screen(*c)).collect();
    let col = if moving {
        Color32::from_rgb(255, 170, 0)
    } else if let Some((_, spread)) = placed {
        // placed by the pictures: green; their matches disagreeing (> 0.3 um): orange
        if spread <= 0.3 { Color32::from_rgb(60, 220, 90) } else { Color32::from_rgb(255, 140, 40) }
    } else {
        Color32::from_rgb(80, 200, 255)
    };
    if placed.is_some() {
        // where the stage says, faint: the difference is the stage's error here
        let sc: Vec<Pos2> = app.proj.optics().frame_corners(stage).iter().map(|c| view.to_screen(*c)).collect();
        painter.add(Shape::closed_line(sc, Stroke::new(1.0, Color32::from_rgba_unmultiplied(160, 160, 160, 120))));
        let d = geom::len(geom::sub(p, stage));
        let tl = corners.iter().fold(Pos2::new(f32::MAX, f32::MAX), |a, c| Pos2::new(a.x.min(c.x), a.y.min(c.y)));
        painter.text(tl + egui::vec2(4.0, -16.0), Align2::LEFT_TOP, format!("camera on the map, {d:.2} um from the stage"), FontId::monospace(11.0), col);
    }
    painter.add(Shape::closed_line(corners, Stroke::new(1.5, col)));
    let c = view.to_screen(p);
    let ch = Color32::from_rgba_unmultiplied(255, 255, 255, 110);
    painter.line_segment([c - egui::vec2(14.0, 0.0), c + egui::vec2(14.0, 0.0)], Stroke::new(1.0, ch));
    painter.line_segment([c - egui::vec2(0.0, 14.0), c + egui::vec2(0.0, 14.0)], Stroke::new(1.0, ch));
}

/// A cross where the operator clicked: its centre found on the stitched map under the click (the topmost one
/// there); it belongs to that map and goes with it.
fn add_cross(app: &mut App, at: P2) {
    let sample = app.proj.sample().clone();
    let design = sample.design.is_some();
    let mut p = at;
    let mut refined = false;
    let mut on: Option<(u32, Option<geom::Affine>, String)> = None;
    for s in sample.selections.iter().filter(|s| s.opacity > 0.02) {
        // the map where it is drawn now (its correction included); one seen only from afar is read first
        let Some(mname) = s.best_scan().and_then(|b| b.map.clone()) else { continue };
        let Some((pic, place)) = app.map_of(s) else {
            if let (Some(raw), Some(&(w, h))) = (app.map_raw.get(&mname), app.map_size.get(&mname)) {
                let uv = s.fix.map(|f| raw.then(&f)).unwrap_or(*raw).inverse().apply(at);
                if uv[0] >= 0.0 && uv[1] >= 0.0 && uv[0] < w as f64 && uv[1] < h as f64 {
                    app.want_full.insert(mname);
                    app.message = "zoom in on the cross first (the map is shown coarsely from this far): then click it".into();
                    return;
                }
            }
            continue;
        };
        let uv = place.inverse().apply(at);
        let (w, h) = pic.size();
        if uv[0] < 0.0 || uv[1] < 0.0 || uv[0] >= w as f64 || uv[1] >= h as f64 || pic.pyr.base().sample(uv[0], uv[1]).is_none() {
            continue;
        }
        // around the click: a little more than the arms of the drawing's crosses; else about 15 um
        let radius = ((if design { 10.0 } else { 15.0 }) / place.scale()).clamp(12.0, 400.0) as usize;
        let arm = design.then(|| (5.0 / place.scale()).round() as usize);
        if let Some((u, v)) = cross::refine_arm(pic.pyr.base(), uv[0], uv[1], radius, arm) {
            p = place.apply([u, v]);
            refined = true;
        }
        on = Some((s.id, s.fix, mname));
        break;
    }
    let s = app.proj.sample_mut();
    // the first map crosses are marked on is the base: the lattice belongs to it
    if s.lattice_sel.is_none_or(|id| !s.selections.iter().any(|x| x.id == id)) {
        s.lattice_sel = on.as_ref().map(|o| o.0);
    }
    let raw = on.as_ref().map(|(_, fix, _)| fix.map(|f| f.inverse().apply(p)).unwrap_or(p));
    s.crosses.push(crate::project::Cross { at: p, label: None, sel: on.as_ref().map(|o| o.0), raw, map: on.map(|o| o.2) });
    let _ = s.refit();
    // its numbers typed right away: X, Y and Enter
    app.cross_focus = Some(s.crosses.len() - 1);
    app.message = if refined { "cross found on the map: type its X, Y and press Enter".into() } else { "no clear cross there, marked where clicked: type its X, Y and press Enter (or delete it and click closer)".into() };
    app.changed();
}

/// White balance from a spot that should be grey (a bare substrate, a white pad): the pictures under the click,
/// live first, then the maps from the top of the list. Pictures are shown balanced already, so the new gains
/// are the old ones times what still is off.
fn pick_white(app: &mut App, at: P2) {
    let mut seen: Option<[f64; 3]> = None;
    let probe = |pic: &crate::picture::Picture| -> Option<[f64; 3]> {
        let b = pic.pyr.base();
        let uv = pic.to_stage.inverse().apply(at);
        let r = (3.0 / pic.to_stage.scale()).max(2.0); // about 6 um across
        if uv[0] < r || uv[1] < r || uv[0] + r >= b.w as f64 || uv[1] + r >= b.h as f64 {
            return None;
        }
        b.mean((uv[0] - r) as usize, (uv[1] - r) as usize, (uv[0] + r) as usize, (uv[1] + r) as usize)
    };
    if let Some((_, p)) = &app.live_pic {
        seen = probe(p);
    }
    if seen.is_none() {
        for s in app.proj.sample().selections.iter() {
            if let Some(p) = s.best_scan().and_then(|sc| sc.map.as_ref()).and_then(|m| app.maps.get(m)) {
                if let Some(c) = probe(p) {
                    seen = Some(c);
                    break;
                }
            }
        }
    }
    match seen {
        Some(c) if c.iter().all(|v| *v > 8.0) => {
            let grey = (c[0] + c[1] + c[2]) / 3.0;
            let wb = app.proj.wb;
            let mut g = [wb[0] * grey / c[0], wb[1] * grey / c[1], wb[2] * grey / c[2]];
            let k = g[1];
            g = g.map(|v| v / k); // green stays 1
            app.set_white(g);
            app.message = format!("white balance R {:.3}  G 1  B {:.3}", g[0], g[2]);
            app.tool = Tool::Explore;
        }
        _ => app.message = "no picture (or too dark) under the click to balance on".into(),
    }
}

/// The Draft editor's mouse: a press on a frame picks it and its drag moves it (frame pixels); Shift + drag moves
/// the whole map (all its frames together). True when the press was the editor's (the view does not pan).
fn editor_input(app: &mut App, resp: &egui::Response, ui: &egui::Ui, view: &View) -> bool {
    let Some(mut ed) = app.editor.take() else { return false };
    let fix = app.proj.sample().selections.iter().find(|s| s.id == ed.sel).and_then(|s| s.fix);
    let unfix = |p: P2| fix.map_or(p, |f| f.inverse().apply(p));
    let shift = ui.input(|i| i.modifiers.shift);
    let mut used = false;
    if resp.drag_started_by(egui::PointerButton::Primary) {
        let at = ui.input(|i| i.pointer.press_origin()).map(|p| unfix(view.to_stage(p)));
        ed.dragging = if shift { Some(usize::MAX) } else { at.and_then(|q| ed.hit(q)) };
        if let Some(i) = ed.dragging.filter(|&i| i != usize::MAX) {
            ed.picked = Some(i);
        }
    }
    if resp.clicked_by(egui::PointerButton::Primary) {
        if let Some(p) = resp.interact_pointer_pos() {
            ed.picked = ed.hit(unfix(view.to_stage(p)));
            used = true;
        }
    }
    if let (Some(i), true) = (ed.dragging, resp.dragged_by(egui::PointerButton::Primary)) {
        let d = resp.drag_delta();
        if d != egui::Vec2::ZERO {
            let a = view.to_stage(view.rect.center());
            let b = view.to_stage(view.rect.center() + d);
            let ds = geom::sub(b, a);
            if i == usize::MAX {
                let id = ed.sel;
                app.editor = Some(ed);
                app.nudge(id, ds);
                return true;
            }
            let px = ed.stage_to_px(fix, ds);
            ed.frames[i].off = geom::add(ed.frames[i].off, px);
            ed.dirty = true;
        }
        used = true;
    }
    if resp.drag_stopped() {
        used |= ed.dragging.is_some();
        ed.dragging = None;
    }
    app.editor = Some(ed);
    used
}