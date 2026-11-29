//! Small vector icons drawn with the painter (no icon font needed): play, pause, stop, drag handle, remove,
//! bin, note.

use eframe::egui::{self, Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Play,
    Pause,
    Stop,
    Grip,
    Close,
    Bin,
    Note,
    Pencil,
}

/// Paint `icon` into `r` with colour `c`.
pub fn paint(ui: &Ui, icon: Icon, r: Rect, c: Color32) {
    let p = ui.painter();
    let s = r.width().min(r.height());
    let ctr = r.center();
    let st = Stroke::new((s * 0.11).max(1.4), c);
    match icon {
        Icon::Play => {
            let h = s * 0.36;
            p.add(Shape::convex_polygon(vec![ctr + Vec2::new(-h * 0.75, -h), ctr + Vec2::new(h, 0.0), ctr + Vec2::new(-h * 0.75, h)], c, Stroke::NONE));
        }
        Icon::Pause => {
            let (w, h) = (s * 0.14, s * 0.36);
            p.rect_filled(Rect::from_center_size(ctr - Vec2::new(s * 0.14, 0.0), Vec2::new(w * 1.4, 2.0 * h)), 1.5, c);
            p.rect_filled(Rect::from_center_size(ctr + Vec2::new(s * 0.14, 0.0), Vec2::new(w * 1.4, 2.0 * h)), 1.5, c);
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_center_size(ctr, Vec2::splat(s * 0.56)), 2.0, c);
        }
        Icon::Grip => {
            for k in -1..=1 {
                let y = ctr.y + k as f32 * s * 0.2;
                p.line_segment([Pos2::new(ctr.x - s * 0.3, y), Pos2::new(ctr.x + s * 0.3, y)], st);
            }
        }
        Icon::Close => {
            let h = s * 0.26;
            p.line_segment([ctr + Vec2::new(-h, -h), ctr + Vec2::new(h, h)], st);
            p.line_segment([ctr + Vec2::new(-h, h), ctr + Vec2::new(h, -h)], st);
        }
        Icon::Bin => {
            let (w, h) = (s * 0.46, s * 0.5);
            let body = Rect::from_center_size(ctr + Vec2::new(0.0, s * 0.08), Vec2::new(w, h));
            p.rect_stroke(body, 2.0, st, egui::StrokeKind::Middle);
            p.line_segment([Pos2::new(body.left() - s * 0.08, body.top() - s * 0.06), Pos2::new(body.right() + s * 0.08, body.top() - s * 0.06)], st);
            p.line_segment([Pos2::new(ctr.x - s * 0.08, body.top() - s * 0.14), Pos2::new(ctr.x + s * 0.08, body.top() - s * 0.14)], st);
        }
        Icon::Pencil => {
            // a pencil from bottom left (its tip) to top right
            let (a, b) = (ctr + Vec2::new(-s * 0.28, s * 0.28), ctr + Vec2::new(s * 0.26, -s * 0.26));
            p.line_segment([a + Vec2::new(s * 0.1, -s * 0.1), b], Stroke::new(st.width * 2.2, c));
            p.add(Shape::convex_polygon(vec![a, a + Vec2::new(s * 0.16, -s * 0.04), a + Vec2::new(s * 0.04, -s * 0.16)], c, Stroke::NONE));
            p.line_segment([a + Vec2::new(-s * 0.02, s * 0.1), a + Vec2::new(s * 0.4, s * 0.1)], Stroke::new(st.width * 0.7, c));
        }
        Icon::Note => {
            // a page with lines, a pencil across it
            let page = Rect::from_center_size(ctr - Vec2::new(s * 0.05, 0.0), Vec2::new(s * 0.5, s * 0.64));
            p.rect_stroke(page, 2.0, st, egui::StrokeKind::Middle);
            for k in 0..3 {
                let y = page.top() + page.height() * (0.3 + 0.2 * k as f32);
                p.line_segment([Pos2::new(page.left() + s * 0.08, y), Pos2::new(page.right() - s * 0.12, y)], Stroke::new(st.width * 0.7, c));
            }
            p.line_segment([ctr + Vec2::new(s * 0.05, s * 0.2), ctr + Vec2::new(s * 0.36, -s * 0.18)], Stroke::new(st.width * 1.4, c));
        }
    }
}

/// A button with an icon (and an optional text after it).
pub fn button(ui: &mut Ui, icon: Icon, text: &str, color: Color32) -> Response {
    let h = ui.spacing().interact_size.y.max(26.0);
    let galley = (!text.is_empty()).then(|| ui.painter().layout_no_wrap(text.to_string(), egui::TextStyle::Button.resolve(ui.style()), ui.visuals().text_color()));
    let w = h + galley.as_ref().map(|g| g.size().x + 8.0).unwrap_or(0.0);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let v = ui.style().interact(&resp);
    ui.painter().rect(r, 4.0, v.weak_bg_fill, v.bg_stroke, egui::StrokeKind::Inside);
    let ir = Rect::from_min_size(r.min, Vec2::splat(h)).shrink(h * 0.18);
    paint(ui, icon, ir, if resp.hovered() { color.gamma_multiply(1.25) } else { color });
    if let Some(g) = galley {
        let pos = Pos2::new(r.min.x + h, r.center().y - g.size().y / 2.0);
        ui.painter().galley(pos, g, ui.visuals().text_color());
    }
    resp
}
