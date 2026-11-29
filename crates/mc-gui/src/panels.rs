//! Everything around the map: the toolbar, the selections, the lattice, the log and the settings.

use crate::project::{Mode, Sample};
use crate::{App, Tool};
use eframe::egui::{self, Color32, RichText};
use serde_json::json;

pub fn top(app: &mut App, ui: &mut egui::Ui) {
    egui::Panel::top("top").show(ui, |ui| {
        // wraps to a second row on a narrow screen (nothing falls off the right edge)
        ui.horizontal_wrapped(|ui| {

            use crate::keys::Act;
            for (t, name, act) in [(Tool::Explore, "Explore", Act::Explore), (Tool::Select, "Select", Act::Select), (Tool::Lattice, "Lattice", Act::Lattice), (Tool::Focus, "Points", Act::FocusPoints)] {
                let k = app.keys.text(act);
                let label = if k.is_empty() { name.to_string() } else { format!("{name} ({k})") };
                if ui.selectable_label(app.tool == t, label).clicked() {
                    app.tool = t;
                    app.anchor = None;
                }
            }
            if !ui.ctx().text_edit_focused() && app.capturing.is_none() {
                for (k, t) in [(Act::Explore, Tool::Explore), (Act::Select, Tool::Select), (Act::Lattice, Tool::Lattice), (Act::FocusPoints, Tool::Focus)] {
                    if app.keys.pressed(ui, k) {
                        app.tool = t;
                        app.anchor = None;
                    }
                }
            }
            ui.separator();
            if ui.button("Snap").on_hover_text("one frame, kept in the preview").clicked() {
                app.link.send(json!({"cmd": "snap"}));
            }
            let (light, _, _) = app.link.lamps();
            let lt = if light > 0 { RichText::new(format!("Light {light}")).color(Color32::from_rgb(250, 220, 120)) } else { RichText::new("Light off") };
            if ui.button(lt).on_hover_text("F2: on / off (level in Settings)").clicked() {
                app.toggle_light();
            }
            let busy_f = app.focusing.is_some();
            if ui.add_enabled(!busy_f, egui::Button::new(if busy_f { "Focusing..." } else { "Focus" })).on_hover_text("find focus here (as a scan does); by hand: . and , keys (Shift: x5)").clicked() {
                app.focus_here();
            }
            if ui.add(egui::Button::new(with_key("Go to", app.keys.text(crate::keys::Act::GoTo))).selected(app.goto_open)).on_hover_text("type x, y (z) and move the stage there").clicked() {
                app.open_goto();
            }
            if ui.button("Summary").on_hover_text("how well each stitch went: its numbers, targets and their history").clicked() {
                app.summary_open = !app.summary_open;
            }
            if ui.button("Keys").on_hover_text("every action and its key, to change").clicked() {
                app.keys_open = !app.keys_open;
            }
            if ui.button("Controls").on_hover_text("how the picture stands on the screen and which way the arrows move the stage, to your liking").clicked() {
                app.controls_open = !app.controls_open;
            }
            ui.menu_button("Calibrate", |ui| {
                let can = app.calib.is_none() && app.link.stage_pos().is_some();
                ui.label(RichText::new(format!("for {}, on a spot with texture (no repeating pattern)", app.proj.optics().objective)).weak().size(11.5));
                if ui.add_enabled(can, egui::Button::new("Orientation")).on_hover_text("3 frames: how the camera is turned or mirrored against the stage, and its scale").clicked() {
                    app.start_calibration(true);
                    ui.close();
                }
                if ui.add_enabled(can, egui::Button::new("Distortion")).on_hover_text("9 frames: the lens's distortion k1, k2 (and the orientation and scale again)").clicked() {
                    app.start_calibration(false);
                    ui.close();
                }
                if ui.button("White balance").on_hover_text("the live picture's average made grey; for a spot of your choice: Settings, Pick grey").clicked() {
                    app.auto_white();
                    ui.close();
                }
                ui.separator();
                let flat_can = app.flat_job.is_none() && app.calib.is_none() && app.link.stage_pos().is_some();
                if ui.add_enabled(flat_can, egui::Button::new("Flat field"))
                    .on_hover_text("the frame darker to its edges (vignetting, uneven light): 25 frames around here (about half a field apart) and 2 with the light off for a moment, best on an even, clean part of the substrate (or a little out of focus), not saturated. Then live pictures and scans with this objective are corrected.")
                    .clicked()
                {
                    app.start_flat();
                    ui.close();
                }
                let zcan = app.zcal.is_none() && app.calib.is_none() && app.link.stage_pos().is_some();
                if ui.add_enabled(zcan, egui::Button::new("Scale vs focus"))
                    .on_hover_text("the scale measured at z - dz, z, z + dz (Settings): how much the picture grows with focus; each scanned frame is then brought to the scale at the scan's start")
                    .clicked()
                {
                    app.start_zscale();
                    ui.close();
                }
                if app.proj.optics().flat.is_some() && ui.button("Flat field off").on_hover_text("no correction for this objective").clicked() {
                    app.flat_off();
                    ui.close();
                }
            });
            if ui.button(with_key("Follow", app.keys.text(crate::keys::Act::Follow))).clicked() {
                app.follow = true;
            }
            if ui.button(with_key("Fit", app.keys.text(crate::keys::Act::Fit))).on_hover_text("the whole sample").clicked() {
                app.fit = true;
            }
            if ui.button("Clear preview").on_hover_text("forget the small pictures of where the camera has been (stitched maps stay)").clicked() {
                app.thumbs.clear();
            }
            ui.separator();
            ui.label("On the microscope");
            let names: Vec<String> = app.proj.objectives.iter().map(|o| o.objective.clone()).collect();
            let mut cur = app.proj.optics().objective.clone();
            egui::ComboBox::from_id_salt("objective").width(70.0).selected_text(cur.clone()).show_ui(ui, |ui| {
                for n in &names {
                    ui.selectable_value(&mut cur, n.clone(), n);
                }
            });
            if cur != app.proj.optics().objective {
                app.objective_changed(&cur);
            }
            ui.separator();
            let busy = app.export.as_ref().is_some_and(|e| e.lock().unwrap().result.is_none());
            if ui.add_enabled(!busy, egui::Button::new("Cut and export DXF")).clicked() {
                app.start_export();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Settings").clicked() {
                    app.settings_open = !app.settings_open;
                }
                if crate::icons::button(ui, crate::icons::Icon::Note, "Notes", Color32::from_rgb(220, 210, 150)).on_hover_text("notes on the project and the sample (Markdown); they go into the lab journal").clicked() {
                    app.notes = if app.notes.is_some() { None } else { Some(crate::NoteTarget::Sample) };
                }
                if ui.button("Open project").clicked() {
                    if let Some(f) = rfd::FileDialog::new().pick_folder() {
                        match crate::project::Project::open(&f) {
                            Ok(p) => {
                                app.proj = p;
                                app.maps.clear();
                                app.thumbs.clear();
                                app.queue = app.proj.queue.clone();
                                app.paused = app.proj.queue_paused || !app.proj.running.is_empty();
                                if let Some(v) = app.proj.view.clone() {
                                    app.apply_view(&v);
                                }
                                app.queue_sig = app.queue_signature();
                                app.act("project opened", serde_json::json!({}));
                            }
                            Err(e) => app.message = e,
                        }
                    }
                }
                // only the project folder's name (the whole path on hover): a long path covered the buttons
                let full = app.proj.folder.display().to_string();
                let mut name = app.proj.folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| full.clone());
                if name.chars().count() > 24 {
                    name = name.chars().take(23).collect::<String>() + "...";
                }
                ui.label(RichText::new(name).weak()).on_hover_text(full);
            });
        });
    });
}

pub fn bottom(app: &mut App, ui: &mut egui::Ui) {
    egui::Panel::bottom("bottom").resizable(true).default_size(130.0).show(ui, |ui| {
        if let Some(e) = &app.export {
            let e = e.lock().unwrap();
            ui.horizontal(|ui| match &e.result {
                None => {
                    blocks(ui, e.done as f32 / e.total.max(1) as f32, 180.0, &e.stage);
                }
                Some(Ok(p)) => {
                    ui.label(RichText::new(format!("Drawing written: {} (and the whole folder as .zip next to it)", p.display())).color(Color32::from_rgb(90, 210, 120)));
                    if let Some(dir) = p.parent() {
                        if ui.button("Open folder").on_hover_text("drawing.dxf + squares/: open the DXF in AutoCAD, the pictures come with it; or send the .zip").clicked() {
                            crate::export::reveal(dir);
                        }
                    }
                }
                Some(Err(m)) => {
                    ui.label(RichText::new(format!("Export failed: {m}")).color(Color32::from_rgb(230, 90, 70)));
                }
            });
        }
        if !app.message.is_empty() {
            ui.add(egui::Label::new(RichText::new(&app.message).strong()).truncate()).on_hover_text(&app.message);
        }
        ui.separator();
        egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false; 2]).show(ui, |ui| {
            let s = app.link.state.lock().unwrap();
            for l in s.log.iter() {
                ui.label(RichText::new(l).monospace().size(11.5));
            }
            for j in &app.jobs {
                for l in j.lock().unwrap().log.iter().rev().take(3).rev() {
                    ui.label(RichText::new(l).monospace().size(11.5).weak());
                }
            }
        });
    });
}

/// A tag as a small coloured chip: filled when the selection carries it.
pub fn tag_chip(ui: &mut egui::Ui, t: &crate::project::Tag, on: bool) -> egui::Response {
    let col = Color32::from_rgb(t.color[0], t.color[1], t.color[2]);
    let text = RichText::new(&t.name).size(11.0).color(if on { Color32::BLACK } else { col });
    ui.add(egui::Button::new(text).fill(if on { col } else { Color32::TRANSPARENT }).stroke(egui::Stroke::new(1.0, col)).corner_radius(8.0).min_size(egui::vec2(0.0, 18.0)))
}

pub fn left(app: &mut App, ui: &mut egui::Ui) {
    egui::Panel::left("left").resizable(true).default_size(300.0).show(ui, |ui| {
        // samples
        ui.horizontal(|ui| {
            ui.label("Sample");
            let names: Vec<String> = app.proj.samples.iter().map(|s| s.name.clone()).collect();
            let mut active = app.proj.active;
            egui::ComboBox::from_id_salt("sample").selected_text(names[active].clone()).show_ui(ui, |ui| {
                for (k, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut active, k, n);
                }
            });
            if active != app.proj.active {
                app.proj.active = active;
                app.changed();
            }
            if ui.button("+").on_hover_text("new sample").clicked() {
                let n = app.proj.samples.len() + 1;
                app.proj.samples.push(Sample::new(&format!("Sample {n}")));
                app.proj.active = app.proj.samples.len() - 1;
                app.changed();
            }
        });
        ui.horizontal(|ui| {
            let mut name = app.proj.sample().name.clone();
            if ui.add(egui::TextEdit::singleline(&mut name).desired_width(200.0)).changed() {
                app.proj.sample_mut().name = name;
                app.changed();
            }
            let has = !app.proj.sample().comment.trim().is_empty();
            if crate::icons::button(ui, crate::icons::Icon::Note, if has { "Sample notes" } else { "Add sample notes" }, Color32::from_rgb(220, 210, 150)).on_hover_text("substrate, crosses, what lies on it: into the lab journal").clicked() {
                app.notes = Some(crate::NoteTarget::Sample);
            }
        });
        if let Some(first) = app.proj.sample().comment.lines().map(|l| l.trim().trim_start_matches('#').trim()).find(|l| !l.is_empty()) {
            ui.label(RichText::new(first).weak().size(11.0));
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.heading("Selections");
            ui.label(RichText::new("higher = drawn on top; new ones go first").weak());
        });
        if app.proj.sample().selections.is_empty() {
            ui.label(RichText::new("Select tool (S): click two corners on the map.").weak());
        }
        let mut action: Option<(usize, &str)> = None;
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            let n = app.proj.sample().selections.len();
            for k in 0..n {
                let sid = app.proj.sample().selections[k].id;
                let busy = app.jobs.iter().any(|j| j.lock().unwrap().selection == sid) || app.queue.iter().any(|t| t.selection == sid);
                let sel_now = app.proj.sample().selections[k].clone();
                let nq = app.frames_for(&sel_now, Mode::Quick);
                let nh = app.frames_for(&sel_now, Mode::Quality);
                let objectives: Vec<String> = app.proj.objectives.iter().map(|o| o.objective.clone()).collect();
                let nudging = app.nudging;
                let tags = app.proj.tags.clone();
                let focused = app.focus == Some(app.proj.sample().selections[k].id);
                let mut changed = false;
                let frame = egui::Frame::group(ui.style()).fill(if focused { Color32::from_gray(48) } else { Color32::TRANSPARENT });
                frame.show(ui, |ui| {
                    // every card as wide as the panel
                    ui.set_min_width(ui.available_width());
                    let s = &mut app.proj.sample_mut().selections[k];
                    ui.horizontal(|ui| {
                        let mut c = s.color;
                        if ui.color_edit_button_srgb(&mut c).changed() {
                            s.color = c;
                            changed = true;
                        }
                        changed |= ui.add(egui::TextEdit::singleline(&mut s.name).desired_width(110.0)).changed();
                        changed |= ui.checkbox(&mut s.visible, "").on_hover_text("shown on the map and exported (cut into squares)").changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Opacity").size(11.0));
                        changed |= ui.add(egui::Slider::new(&mut s.opacity, 0.0..=1.0).show_value(true)).on_hover_text("on the map and in the exported squares").changed();
                    });
                    // what it is: one class from the list (Settings -> Entity classes)
                    ui.horizontal(|ui| {
                        let now = s.tags.first().cloned();
                        match now.as_ref().and_then(|n| tags.iter().find(|t| &t.name == n)) {
                            Some(t) => {
                                tag_chip(ui, t, true);
                            }
                            None if now.is_some() => {
                                ui.label(RichText::new(now.clone().unwrap_or_default()).size(11.0));
                            }
                            None => {}
                        }
                        // marked by mistake: the cross takes the mark off
                        if now.is_some() && ui.add(egui::Button::new(RichText::new("x").size(11.0)).small().frame(false)).on_hover_text("take the mark off").clicked() {
                            s.tags.clear();
                            changed = true;
                        }
                        ui.menu_button(if now.is_some() { "Mark entity..." } else { "Mark entity" }, |ui| {
                            // one column, centred, all chips the same width
                            let w = tags.iter().map(|t| t.name.chars().count()).max().unwrap_or(6).max(6) as f32 * 7.5 + 24.0;
                            ui.set_min_width(w + 16.0);
                            ui.vertical_centered(|ui| {
                                for t in &tags {
                                    let col = Color32::from_rgb(t.color[0], t.color[1], t.color[2]);
                                    let on = now.as_deref() == Some(t.name.as_str());
                                    let text = RichText::new(&t.name).size(12.0).color(if on { Color32::BLACK } else { col });
                                    let b = egui::Button::new(text).fill(if on { col } else { Color32::TRANSPARENT }).stroke(egui::Stroke::new(1.0, col)).corner_radius(8.0).min_size(egui::vec2(w, 22.0));
                                    if ui.add(b).clicked() {
                                        s.tags = vec![t.name.clone()];
                                        changed = true;
                                        ui.close();
                                    }
                                }
                                if now.is_some() {
                                    ui.separator();
                                    if ui.add(egui::Button::new("Unmark").min_size(egui::vec2(w, 22.0))).clicked() {
                                        s.tags.clear();
                                        changed = true;
                                        ui.close();
                                    }
                                }
                            });
                        })
                        .response
                        .on_hover_text("what lies in this selection: draw it tight round one object; for a dataset to train MaskTerial or another network");
                    });
                    let c = s.rect.center();
                    let z = s.rect.size();
                    ui.label(RichText::new(format!("centre {:.1}, {:.1} um   {:.0} x {:.0} um", c[0], c[1], z[0], z[1])).monospace().size(11.0));
                    if let Some(first) = s.comment.lines().map(|l| l.trim().trim_start_matches('#').trim()).find(|l| !l.is_empty()) {
                        ui.label(RichText::new(first).size(11.5).italics().color(Color32::from_rgb(210, 205, 160)));
                    }
                    // the last scans; one without a map says why (the whole reason on hover)
                    for sc in s.scans.iter().rev().take(3) {
                        let head = format!("{} {} ({} frames)", sc.mode.name(), sc.when, sc.n_frames);
                        if sc.map.is_some() {
                            ui.label(RichText::new(head).size(11.0).weak());
                        } else {
                            let why = if sc.note.is_empty() { "not stitched".to_string() } else { sc.note.clone() };
                            ui.add(egui::Label::new(RichText::new(format!("{head}, no map")).size(11.0).weak()).truncate())
                                .on_hover_text(format!("{why}\n\nstitched again by itself when MStitch is updated or crosses are marked; or scan again. A selection of one frame can not be stitched: make it a little bigger"));
                        }
                    }
                    if let Some(f) = s.fix {
                        let c = s.rect.center();
                        let d = f.apply(c);
                        ui.label(RichText::new(format!("aligned: moved {:+.2}, {:+.2} um", d[0] - c[0], d[1] - c[1])).size(11.0).color(Color32::from_rgb(120, 200, 140)));
                    }
                    if let Some(w) = s.best_scan().map(|sc| sc.note.clone()).filter(|n| !n.is_empty()) {
                        // one line; the whole note on hover
                        let short: String = if w.chars().count() > 70 { w.chars().take(70).collect::<String>() + "..." } else { w.clone() };
                        ui.add(egui::Label::new(RichText::new(short).size(11.0).color(Color32::from_rgb(240, 170, 60))).truncate()).on_hover_text(w);
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Objective").size(11.0));
                        let mut ob = if objectives.contains(&s.objective) { s.objective.clone() } else { objectives[0].clone() };
                        egui::ComboBox::from_id_salt(("obj", s.id)).width(70.0).selected_text(ob.clone()).show_ui(ui, |ui| {
                            for o in &objectives {
                                ui.selectable_value(&mut ob, o.clone(), o);
                            }
                        });
                        if ob != s.objective {
                            s.objective = ob;
                            changed = true;
                        }
                        let col = |n: usize, max: usize| if n > max { Color32::from_rgb(240, 90, 70) } else { Color32::GRAY };
                        ui.label(RichText::new(format!("{nq}")).size(11.0).color(col(nq, crate::scan::QUICK_MAX)))
                            .on_hover_text(format!("frames of a quick scan (at most {})", crate::scan::QUICK_MAX));
                        ui.label(RichText::new("/").size(11.0).weak());
                        ui.label(RichText::new(format!("{nh} frames")).size(11.0).color(col(nh, crate::scan::QUALITY_MAX)))
                            .on_hover_text(format!("frames of a quality scan (at most {})", crate::scan::QUALITY_MAX));
                    });
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        let why = |n: usize, max: usize| if busy { "in the queue already".to_string() } else { format!("{n} frames, at most {max}: make the selection smaller or use a weaker objective") };
                        if ui.add_enabled(!busy && nq <= crate::scan::QUICK_MAX, egui::Button::new("Quick scan")).on_disabled_hover_text(why(nq, crate::scan::QUICK_MAX)).clicked() {
                            action = Some((k, "quick"));
                        }
                        if ui.add_enabled(!busy && nh <= crate::scan::QUALITY_MAX, egui::Button::new("Quality scan")).on_disabled_hover_text(why(nh, crate::scan::QUALITY_MAX)).clicked() {
                            action = Some((k, "quality"));
                        }
                        if ui.button("Up").on_hover_text("drawn above the next").clicked() {
                            action = Some((k, "up"));
                        }
                        if ui.button("Down").clicked() {
                            action = Some((k, "down"));
                        }
                        if ui.button("Go").on_hover_text("move the stage to the centre").clicked() {
                            action = Some((k, "go"));
                        }
                        if ui.button("Show").clicked() {
                            action = Some((k, "show"));
                        }
                        let moving = nudging == Some(s.id);
                        if ui.add(egui::Button::new("Move").selected(moving)).on_hover_text("move this selection's map over the others: drag it with the left button, or the arrows (1 px, Shift 10 px); Enter: done").clicked() {
                            action = Some((k, "nudge"));
                        }
                        if crate::icons::button(ui, crate::icons::Icon::Note, "Notes", Color32::from_rgb(220, 210, 150)).on_hover_text("what is in this area: flakes, crystals, contacts... (Markdown); into the lab journal").clicked() {
                            action = Some((k, "notes"));
                        }
                        if ui.button("...").on_hover_text("the scans of this selection: pick the one shown on the map and exported").clicked() {
                            action = Some((k, "scans"));
                        }
                        if ui.button("Delete").clicked() {
                            action = Some((k, "delete"));
                        }
                    });
                });
                ui.add_space(6.0);
                if changed {
                    app.changed();
                }
            }
        });
        if let Some((k, what)) = action {
            let id = app.proj.sample().selections[k].id;
            let rect = app.proj.sample().selections[k].rect;
            match what {
                "quick" => app.enqueue(id, Mode::Quick),
                "quality" => app.enqueue(id, Mode::Quality),
                "up" if k > 0 => app.proj.sample_mut().selections.swap(k, k - 1),
                "down" if k + 1 < app.proj.sample().selections.len() => app.proj.sample_mut().selections.swap(k, k + 1),
                "go" => {
                    let c = rect.center();
                    // with focus points for the objective on: their z there too
                    let ob = app.proj.optics().objective.clone();
                    match app.proj.sample().focus_marks.get(&ob).and_then(|m| crate::focus::z_from_marks(m, c[0], c[1])) {
                        Some(z) => app.link.send(json!({"cmd": "goto", "x": c[0], "y": c[1], "z": z})),
                        None => app.link.send(json!({"cmd": "goto", "x": c[0], "y": c[1]})),
                    }
                }
                "nudge" => {
                    app.nudging = if app.nudging == Some(id) { None } else { Some(id) };
                    if app.nudging.is_some() {
                        app.message = format!("moving the map of {}: drag it, or the arrows (Shift: x10); Enter: done", app.proj.sample().selections[k].name);
                    }
                }
                "restitch" => app.restitch(id),
                "notes" => app.notes = Some(crate::NoteTarget::Selection(id)),
                "scans" => app.scan_pick = Some(id),
                "base" => {
                    app.proj.sample_mut().lattice_sel = Some(id);
                    app.message = format!("{} is the base now: the lattice moves with its map, Align brings the others onto it", app.proj.sample().selections[k].name);
                }
                "show" => {
                    app.center = rect.center();
                    app.follow = false;
                    app.focus = Some(id);
                }
                "delete" => {
                    let gone = app.proj.sample_mut().selections.remove(k);
                    app.act("selection deleted", serde_json::json!({"selection": gone.name, "selection_id": id}));
                    app.queue.retain(|t| t.selection != id);
                }
                _ => {}
            }
            app.changed();
        }
    });
}

/// The lattice: crosses with their numbers, the fit, the pitch.
pub fn right(app: &mut App, ui: &mut egui::Ui) {
    egui::Panel::right("right").resizable(true).default_size(260.0).show(ui, |ui| {
        ui.heading("Lattice");
        ui.label(RichText::new("Click crosses on a stitched map, then sign each with its numbers (X, Y) from the sample. Once 2 are signed, the lattice and the numbers of all squares follow; 3 and more: fitted.").weak().size(11.5));
        // the sample's lithography crosses: chosen once, at the start
        {
            let designs = crate::project::Design::builtins();
            let now = app.proj.sample().design.clone();
            let signed = app.proj.sample().crosses.iter().any(|c| c.label.is_some());
            ui.horizontal(|ui| {
                ui.label("Crosses:");
                let text = now.as_ref().map(|d| d.name.clone()).unwrap_or_else(|| "not chosen".into());
                let mut pick: Option<Option<crate::project::Design>> = None;
                egui::ComboBox::from_id_salt("design").width(190.0).selected_text(RichText::new(text).color(if now.is_none() { Color32::from_rgb(250, 200, 80) } else { Color32::LIGHT_GRAY })).show_ui(ui, |ui| {
                    for d in &designs {
                        if ui.selectable_label(now.as_ref() == Some(d), &d.name).clicked() {
                            pick = Some(Some(d.clone()));
                        }
                    }
                });
                if let Some(p) = pick {
                    if p != now {
                        if signed && now.is_some() && app.design_confirm != p.as_ref().map(|d| d.name.clone()) {
                            // changing it later is not wanted: ask once more
                            app.design_confirm = p.as_ref().map(|d| d.name.clone());
                            app.message = "the sample's crosses are chosen already and crosses are signed: choose the other once more to change it".into();
                        } else {
                            app.design_confirm = None;
                            let name = p.as_ref().map(|d| d.name.clone()).unwrap_or_default();
                            let smp = app.proj.sample_mut();
                            smp.design = p;
                            let _ = smp.refit();
                            app.act("design", serde_json::json!({"name": name}));
                            app.changed();
                        }
                    }
                }
            });
            if now.is_none() {
                ui.label(RichText::new("Choose the sample's crosses first (once): their numbers then give drawing coordinates.").color(Color32::from_rgb(250, 200, 80)).size(11.0));
            }
            if let Some(d) = &now {
                let out: Vec<usize> = app.proj.sample().crosses.iter().enumerate().filter(|(_, c)| c.label.is_some_and(|l| l[0] < 1 || l[1] < 1 || l[0] > d.n[0] || l[1] > d.n[1])).map(|(k, _)| k + 1).collect();
                if !out.is_empty() {
                    ui.label(RichText::new(format!("crosses {out:?}: numbers outside 1..{} of this drawing", d.n[0])).color(Color32::from_rgb(240, 90, 70)).size(11.0));
                }
                if let Some((t, bad)) = &app.hand_note {
                    ui.label(RichText::new(t).size(11.0).color(if *bad { Color32::from_rgb(240, 90, 70) } else { Color32::GRAY }));
                }
                if let Some(l) = &app.proj.sample().lattice {
                    let p = l.pitch();
                    ui.label(RichText::new(format!("pitch on the stage {:.3} um (drawing {:.3}): {:+.0} ppm", (p[0] + p[1]) / 2.0, d.pitch[0], ((p[0] + p[1]) / 2.0 / d.pitch[0] - 1.0) * 1e6)).monospace().size(11.0));
                }
            }
        }
        ui.separator();
        let mut remove = None;
        let mut changed = false;
        let mut bad = false;
        let edits = &mut app.label_edits;
        let s = app.proj.samples.get_mut(app.proj.active).unwrap();
        let design_n = s.design.as_ref().map(|d| (d.n[0], d.n[1]));
        for (k, c) in s.crosses.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("{}.", k + 1));
                // numbers from 1, up to the drawing's last cross
                let (nx, ny) = design_n.unwrap_or((9999, 9999));
                match c.label.as_mut() {
                    Some(l) => {
                        ui.label("X");
                        changed |= ui.add(egui::DragValue::new(&mut l[0]).speed(0.1).range(1..=nx)).changed();
                        ui.label("Y");
                        changed |= ui.add(egui::DragValue::new(&mut l[1]).speed(0.1).range(1..=ny)).changed();
                    }
                    None => {
                        // not signed yet: type its numbers
                        let buf = edits.entry(k).or_insert_with(|| (String::new(), String::new()));
                        ui.label("X");
                        ui.add(egui::TextEdit::singleline(&mut buf.0).desired_width(34.0));
                        ui.label("Y");
                        let r = ui.add(egui::TextEdit::singleline(&mut buf.1).desired_width(34.0));
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if ui.small_button("Sign").clicked() || enter {
                            match (buf.0.trim().parse::<i32>(), buf.1.trim().parse::<i32>()) {
                                (Ok(x), Ok(y)) if x >= 1 && y >= 1 && x <= nx && y <= ny => {
                                    c.label = Some([x, y]);
                                    edits.remove(&k);
                                    changed = true;
                                }
                                _ => bad = true,
                            }
                        }
                    }
                }
                if ui.small_button("Delete").clicked() {
                    remove = Some(k);
                }
            });
            ui.label(RichText::new(format!("   at {:.2}, {:.2} um", c.at[0], c.at[1])).monospace().size(11.0));
        }
        if let Some(k) = remove {
            s.crosses.remove(k);
            edits.clear();
            changed = true;
        }
        let fit = if changed { Some(s.refit()) } else { None };
        let lattice_now = if changed { s.lattice.as_ref().map(|l| (s.crosses.iter().filter(|c| c.label.is_some()).count(), l.rms_um)) } else { None };
        if bad {
            app.message = "X and Y: whole numbers from 1 to the drawing's last cross, e.g. 3 and 7".into();
        }
        ui.separator();
        match &s.lattice {
            Some(l) => {
                let p = l.pitch();
                let ang = l.a[1].atan2(l.a[0]).to_degrees();
                ui.label(RichText::new(format!("pitch {:.3} x {:.3} um\nturn {:.4} deg\nfit rms {:.3} um", p[0], p[1], ang, l.rms_um)).monospace());
            }
            None => {
                ui.label("No lattice yet: sign at least 2 crosses with their X, Y.");
            }
        }
        if ui.button("Clear crosses").clicked() {
            s.crosses.clear();
            s.lattice = None;
            changed = true;
        }
        if let Some(Err(e)) = fit {
            app.message = e;
        }
        if let Some((n, rms)) = lattice_now {
            if n >= 2 && n != app.lattice_logged {
                app.lattice_logged = n;
                app.act("lattice", serde_json::json!({"crosses": n, "rms_um": rms}));
            }
        }
        if changed {
            app.changed();
        }
        if app.proj.sample().lattice.is_some() {
            ui.separator();
            if ui.button("Fit to all crosses").on_hover_text("every cross of the lattice looked for on the base map and the lattice fitted through all of them (2 signed crosses fix it only near them; far away a small error grows)").clicked() {
                app.fit_all_crosses();
            }
            if app.proj.sample().auto_valid() {
                let l = app.proj.sample().lattice.clone();
                let n = app.proj.sample().auto_marks.len();
                if let Some(l) = l {
                    ui.label(RichText::new(format!("fitted through {} more crosses, rms {:.2} um", n, l.rms_um)).monospace().size(11.0));
                }
                if ui.small_button("Signed crosses only").clicked() {
                    let smp = app.proj.sample_mut();
                    smp.auto_marks.clear();
                    smp.auto_for.clear();
                    let _ = smp.refit();
                    app.changed();
                }
            }
            ui.separator();
            ui.label(RichText::new("The camera does not turn: selections stay rectangles of the stage, the squares at their edges come out partial.").weak().size(11.5));
            ui.horizontal(|ui| {
                if ui.button("Level grid").on_hover_text("turn the view (all selections together) so the lattice is horizontal and vertical").clicked() {
                    app.level_grid();
                }
                if ui.add_enabled(app.proj.sample().turn_deg != 0.0, egui::Button::new("Stage axes")).on_hover_text("back to the stage's own axes").clicked() {
                    app.proj.sample_mut().turn_deg = 0.0;
                    app.fit = true;
                    app.changed();
                }
            });
            if app.proj.sample().turn_deg != 0.0 {
                ui.label(RichText::new(format!("view turned {:.3} deg", app.proj.sample().turn_deg)).monospace().size(11.0));
            }
            ui.separator();
            ui.label(RichText::new("Maps are aligned by themselves (onto the crosses, then onto each other where they overlap): after a stitch, a Move, new crosses, and once more before every export.").weak().size(11.5));
            let n = app.proj.sample().selections.iter().filter(|s| s.fix.is_some()).count();
            if n > 0 {
                ui.label(RichText::new(format!("{n} of {} maps aligned", app.proj.sample().selections.len())).size(11.0));
            }
        }
    });
}

pub fn settings(app: &mut App, ctx: &egui::Context) {
    let mut open = app.settings_open;
    let mut changed = false;
    let max_h = (ctx.content_rect().height() - 80.0).max(200.0);
    egui::Window::new("Settings").open(&mut open).resizable(false).max_height(max_h).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut app.settings_full, false, "Short").on_hover_text("the everyday settings");
            ui.selectable_value(&mut app.settings_full, true, "Detailed").on_hover_text("all of them: optics, calibration, stage, autofocus, display");
        });
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([true, false]).max_height(max_h - 40.0).show(ui, |ui| {
        egui::Grid::new("set").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label("Light (F2)");
            ui.horizontal(|ui| {
                let (light, _, _) = app.link.lamps();
                let mut on = light > 0;
                if ui.checkbox(&mut on, "on").changed() {
                    app.toggle_light();
                }
                let mut lv = app.proj.light_level;
                if ui.add(egui::Slider::new(&mut lv, 1..=5)).changed() {
                    app.proj.light_level = lv;
                    changed = true;
                    if light > 0 {
                        app.link.send(json!({"cmd": "light", "level": lv}));
                    }
                }
            });
            ui.end_row();
            ui.label("Camera exposure, ms");
            camera(app, ui);
            ui.end_row();
            ui.label("White balance");
            ui.vertical(|ui| {
                let mut g = app.proj.wb;
                let mut wb_changed = false;
                for (v, n) in g.iter_mut().zip(["R", "G", "B"]) {
                    wb_changed |= ui.add(egui::Slider::new(v, 0.2..=5.0).logarithmic(true).fixed_decimals(3).text(n)).changed();
                }
                if wb_changed {
                    app.set_white(g);
                }
                ui.horizontal(|ui| {
                    if ui.button("Pick grey").on_hover_text("then click on the map on something that should be grey or white").clicked() {
                        app.tool = Tool::White;
                        app.message = "click on something that should be grey or white".into();
                    }
                    if ui.button("Auto").on_hover_text("grey world: the live picture's average made grey").clicked() {
                        app.auto_white();
                    }
                    if ui.button("Off").clicked() {
                        app.set_white([1.0, 1.0, 1.0]);
                    }
                });
            });
            ui.end_row();
            ui.label("Overlap");
            changed |= ui.add(egui::Slider::new(&mut app.proj.scan.overlap_quality, 0.05..=0.6)).on_hover_text("of neighbouring frames; quick and quality alike (quick is one round of quality)").changed();
            ui.end_row();
            ui.label("Quality rounds");
            changed |= ui.add(egui::Slider::new(&mut app.proj.scan.quality_rounds, 1..=9)).on_hover_text("each scanned and stitched anew, differently (shifted grid, overlap, order); the best is kept. Quick: 1").changed();
            ui.end_row();
            ui.label("Autofocus");
            ui.horizontal(|ui| {
                let word = if app.proj.scan.autofocus { "on" } else { "off" };
                changed |= ui.checkbox(&mut app.proj.scan.autofocus, word).on_hover_text("off: every frame at the z the scan began at (or the z of the Points)").changed();
                ui.add_enabled_ui(app.proj.scan.autofocus, |ui| {
                    for m in crate::focus::Mode::ALL {
                        changed |= ui.selectable_value(&mut app.proj.scan.focus_mode, m, m.name()).on_hover_text(m.help()).changed();
                    }
                });
            });
            ui.end_row();
            ui.label("Z step, um");
            changed |= ui.add(egui::Slider::new(&mut app.proj.scan.z_step_um, 0.5..=200.0).logarithmic(true)).on_hover_text(". and , (PageUp, PageDown); with Shift five steps").changed();
            ui.end_row();
            ui.label("Arrow step, part of the field");
            ui.add(egui::Slider::new(&mut app.arrow_frac, 0.1..=1.0));
            ui.end_row();
            ui.label("Export overlap, um");
            changed |= ui.add(egui::Slider::new(&mut app.proj.scan.export_pad_um, 0.0..=200.0)).on_hover_text("each exported square's picture reaches this far past its crosses, so neighbours overlap; 0: edge to edge").changed();
            ui.end_row();
            ui.label("Export transparency, %");
            changed |= ui.add(egui::Slider::new(&mut app.proj.scan.export_transparency, 0..=90)).on_hover_text("AutoCAD's layer transparency of each selection's layer (changeable there)").changed();
            ui.end_row();
            ui.label("Entity classes");
            ui.vertical(|ui| {
                let mut gone = None;
                let n = app.proj.tags.len();
                for k in 0..n {
                    ui.horizontal(|ui| {
                        let t = &mut app.proj.tags[k];
                        changed |= ui.color_edit_button_srgb(&mut t.color).changed();
                        let old = t.name.clone();
                        if ui.add(egui::TextEdit::singleline(&mut t.name).desired_width(120.0)).changed() {
                            let new = t.name.clone();
                            // the selections that carry it follow the new name
                            for smp in app.proj.samples.iter_mut() {
                                for s in smp.selections.iter_mut() {
                                    for x in s.tags.iter_mut().filter(|x| **x == old) {
                                        *x = new.clone();
                                    }
                                }
                            }
                            changed = true;
                        }
                        let used: usize = app.proj.samples.iter().flat_map(|s| &s.selections).filter(|s| s.tags.contains(&app.proj.tags[k].name)).count();
                        ui.label(RichText::new(format!("{used} marked")).weak().size(11.0));
                        if ui.small_button("x").on_hover_text("remove this class (the selections marked with it become unmarked)").clicked() {
                            gone = Some(k);
                        }
                    });
                }
                if let Some(k) = gone {
                    let name = app.proj.tags.remove(k).name;
                    for smp in app.proj.samples.iter_mut() {
                        for s in smp.selections.iter_mut() {
                            s.tags.retain(|x| *x != name);
                        }
                    }
                    changed = true;
                }
                ui.horizontal(|ui| {
                    if ui.button("Add class").clicked() {
                        let n = app.proj.tags.len() + 1;
                        let hue = (n as f32 * 0.17) % 1.0;
                        let c = egui::ecolor::Hsva::new(hue, 0.6, 0.9, 1.0).to_srgb();
                        app.proj.tags.push(crate::project::Tag { name: format!("Class {n}"), color: [c[0], c[1], c[2]] });
                        changed = true;
                    }
                    ui.label(RichText::new("what a selection can be marked as (Mark entity on its card): to label a dataset and find things again").weak().size(11.0));
                });
            });
            ui.end_row();
            ui.label("Lab journal");
            ui.horizontal(|ui| {
                changed |= ui.checkbox(&mut app.proj.scan.journal, "with every export").on_hover_text("journal/journal.pdf and journal.md next to the drawing: what was done, in order, with the maps, surfaces, objects, numbers and your notes").changed();
            });
            ui.end_row();
            ui.label("MStitch");
            ui.horizontal(|ui| {
                let busy = app.mstitch_setup.is_some();
                if ui.add_enabled(!busy, egui::Button::new("Install / update")).on_hover_text("the latest MStitch release, into a folder of its own (Python included); also done by itself at start when MStitch is missing").clicked() {
                    app.proj.scan.mstitch = crate::mstitch_setup::managed_command();
                    app.setup_mstitch(true);
                }
                let note = match &app.mstitch_setup {
                    Some(st) => st.lock().unwrap().stage.clone(),
                    None => app.mstitch_note.clone(),
                };
                ui.label(RichText::new(note).weak().size(11.0));
            });
            ui.end_row();
        });
        // set once, or by the calibration: out of the way
        if app.settings_full {
            ui.separator();
            ui.label(RichText::new("Detailed").strong());
            egui::Grid::new("set_adv").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label("Server");
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut app.address);
                if ui.button("Connect").clicked() {
                    app.link.state.lock().unwrap().address = app.address.clone();
                }
            });
            ui.end_row();
            ui.label("Optics profile");
            ui.horizontal(|ui| {
                ui.label(app.proj.optics().profile_path.clone().unwrap_or_else(|| format!("{} (estimate)", app.proj.optics().objective)));
                if ui.button("Load...").on_hover_text("an MStitch calibration profile (json)").clicked() {
                    if let Some(f) = rfd::FileDialog::new().add_filter("profile", &["json"]).pick_file() {
                        match crate::geom::Optics::load(&f) {
                            Ok(o) => {
                                *app.proj.optics_mut() = o;
                                changed = true;
                            }
                            Err(e) => app.message = e,
                        }
                    }
                }
            });
            ui.end_row();
            ui.label("um per pixel");
            ui.label(format!("{:.4}", app.proj.optics().um_per_px()));
            ui.end_row();
            ui.label("Camera orientation");
            ui.horizontal(|ui| {
                // m P with P a signed permutation: the picture turned / mirrored against the stage
                let mut apply = |p: [f64; 4]| {
                    let [a, b, c, d] = app.proj.optics().m;
                    app.proj.optics_mut().m = [a * p[0] + b * p[2], a * p[1] + b * p[3], c * p[0] + d * p[2], c * p[1] + d * p[3]];
                    app.proj.optics_mut().profile_path = None;
                    app.thumbs.clear();
                    true
                };
                if ui.button("Rotate 90").clicked() {
                    changed |= apply([0.0, -1.0, 1.0, 0.0]);
                }
                if ui.button("Rotate 180").clicked() {
                    changed |= apply([-1.0, 0.0, 0.0, -1.0]);
                }
                if ui.button("Mirror x").clicked() {
                    changed |= apply([-1.0, 0.0, 0.0, 1.0]);
                }
                if ui.button("Mirror y").clicked() {
                    changed |= apply([1.0, 0.0, 0.0, -1.0]);
                }
                if ui.button("Straight").on_hover_text("no tilt: the nearest straight orientation, the scale kept").clicked() {
                    let m = crate::geom::Optics::straight(app.proj.optics().m);
                    app.proj.optics_mut().m = m;
                    app.thumbs.clear();
                    changed = true;
                }
                if ui.button("View like the camera").on_hover_text("turn the map so the live picture stands as the camera sees it (frame horizontal)").clicked() {
                    // the stage direction of the picture's +x, made to point right on the screen
                    let [a, b, c, d] = app.proj.optics().m;
                    let det = a * d - b * c;
                    let ux = [d / det, -c / det];
                    let v = crate::picture::View { center: [0.0, 0.0], scale: 1.0, rect: egui::Rect::ZERO, flip_x: app.flip_x, flip_y: app.flip_y, swap: app.swap, turn: (app.view_rot as f64 * 90.0).to_radians() };
                    let sd = v.dir_to_screen(ux);
                    app.proj.sample_mut().turn_deg = -sd[1].atan2(sd[0]).to_degrees();
                    app.fit = true;
                    changed = true;
                }
            });
            ui.end_row();
            ui.label("Lens distortion k1, k2");
            ui.horizontal(|ui| {
                changed |= ui.add(egui::DragValue::new(&mut app.proj.optics_mut().k[0]).speed(0.0005).range(-0.5..=0.5).fixed_decimals(4)).changed();
                changed |= ui.add(egui::DragValue::new(&mut app.proj.optics_mut().k[1]).speed(0.0005).range(-0.5..=0.5).fixed_decimals(4)).changed();
            });
            ui.end_row();
            ui.label("Lens k3, decentering p1, p2");
            ui.horizontal(|ui| {
                changed |= ui.add(egui::DragValue::new(&mut app.proj.optics_mut().k3).speed(0.0005).range(-0.5..=0.5).fixed_decimals(4)).changed();
                changed |= ui.add(egui::DragValue::new(&mut app.proj.optics_mut().p[0]).speed(0.0001).range(-0.05..=0.05).fixed_decimals(5)).changed();
                changed |= ui.add(egui::DragValue::new(&mut app.proj.optics_mut().p[1]).speed(0.0001).range(-0.05..=0.05).fixed_decimals(5)).changed();
            });
            ui.end_row();
            ui.label("Calibrate optics");
            ui.horizontal(|ui| {
                let busy = app.calib.is_some();
                if ui.add_enabled(!busy && app.link.stage_pos().is_some(), egui::Button::new("Measure here"))
                    .on_hover_text("9 frames of this spot, the stage moved by a third of the field between them: scale, turn and lens distortion. Needs texture in the field.")
                    .clicked()
                {
                    app.start_calibration(false);
                }
                if let Some(c) = &app.calib {
                    let c = c.lock().unwrap();
                    ui.label(format!("{} {}/{}", c.phase, c.done, c.total));
                }
            });
            ui.end_row();
            ui.label("Flat field");
            ui.horizontal(|ui| {
                match &app.proj.optics().flat {
                    Some(f) => ui.label(format!("on: edges up to {:.0} % darker, corrected", (1.0 - f.min as f64) * 100.0)),
                    None => ui.label(RichText::new("off").weak()),
                };
                let can = app.flat_job.is_none() && app.calib.is_none() && app.link.stage_pos().is_some();
                if ui.add_enabled(can, egui::Button::new("Measure here")).on_hover_text("25 frames around here (about half a field apart) and 2 with the light off for a moment, on an even part of the substrate, not saturated").clicked() {
                    app.start_flat();
                }
                if app.proj.optics().flat.is_some() && ui.button("Off").clicked() {
                    app.flat_off();
                }
            });
            ui.end_row();
            if app.proj.optics().flat.is_some() {
                ui.label("Flat field strength");
                ui.horizontal(|ui| {
                    let r = ui.add(egui::Slider::new(&mut app.proj.optics_mut().flat_strength, 0.5..=2.0).fixed_decimals(2));
                    if r.changed() {
                        app.changed();
                    }
                    ui.label(RichText::new("1 as measured; more if the edges stay dark, less if they turn bright").weak().size(11.0));
                });
                ui.end_row();
            }
            ui.label("Motor step, um");
            changed |= ui.add(egui::Slider::new(&mut app.proj.step_um, 0.001..=10.0).logarithmic(true).max_decimals(4)).changed();
            ui.end_row();
            ui.label("Settle before a frame, ms");
            changed |= ui.add(egui::Slider::new(&mut app.proj.scan.settle_ms, 0.0..=2000.0)).changed();
            ui.end_row();
            ui.label("Backlash approach, um");
            changed |= ui.add(egui::Slider::new(&mut app.proj.scan.back_um, 0.0..=500.0)).changed();
            ui.end_row();
            ui.label("Autofocus search");
            ui.add_enabled_ui(app.proj.scan.autofocus, |ui| {
                ui.horizontal(|ui| {
                    ui.label("blurred below");
                    changed |= ui.add(egui::Slider::new(&mut app.proj.scan.focus_drop, 0.3..=0.95)).on_hover_text("of the last sharp frame: then focus is looked for").changed();
                    ui.label("up to +-");
                    changed |= ui.add(egui::Slider::new(&mut app.proj.scan.focus_max_um, 5.0..=100.0)).changed();
                    ui.label("um");
                });
            });
            ui.end_row();
            ui.label("Scale vs focus");
            ui.horizontal(|ui| {
                changed |= ui.add(egui::DragValue::new(&mut app.proj.optics_mut().scale_per_um).speed(1e-7).range(-1e-3..=1e-3).custom_formatter(|v, _| format!("{:+.1} ppm/um", v * 1e6)).custom_parser(|t| t.trim().trim_end_matches("ppm/um").trim().parse::<f64>().ok().map(|v| v / 1e6))).changed();
                ui.label("measured +-");
                changed |= ui.add(egui::DragValue::new(&mut app.proj.scan.zscale_dz_um).speed(0.5).range(0.5..=100.0)).changed();
                ui.label("um");
            });
            ui.end_row();
            ui.label("Autofocus window, +- um");
            changed |= ui.add(egui::Slider::new(&mut app.proj.scan.focus_window_um, 0.0..=2000.0)).on_hover_text("z never leaves this around where the scan started (or where Focus was pressed); 0: no limit").changed();
            ui.end_row();
            ui.label("MStitch command");
            changed |= ui.text_edit_singleline(&mut app.proj.scan.mstitch).on_hover_text("set by itself; change only to use MStitch from a Python of your own").changed();
            ui.end_row();
            ui.label("Stage on the screen: mirror");
            ui.horizontal(|ui| {
                ui.checkbox(&mut app.flip_x, "x");
                ui.checkbox(&mut app.flip_y, "y");
                ui.checkbox(&mut app.swap, "swap x and y").on_hover_text("the stage's x drawn up and down, y left and right: as the stage stands in front of you");
            });
            ui.end_row();
            ui.label("Live preview fps");
            let mut fps = app.link.state.lock().unwrap().live_fps;
            if ui.add(egui::Slider::new(&mut fps, 1.0..=30.0)).changed() {
                app.link.state.lock().unwrap().live_fps = fps;
            }
            ui.end_row();
            });
        }
        ui.separator();
        ui.label(RichText::new("Keys: arrows move the picture that way on the screen (Shift: 1/10, Ctrl: a whole field), Space stops, . and , (or PageUp / PageDown) move z by the step, with Shift (> <) five steps, F2 light, F follows the stage, Home shows the whole sample, E/S/L/P tools, G Go to, Esc cancels a selection. Mouse: drag pans, wheel zooms, double click moves the stage there.").weak().size(11.5));
        });
    });
    app.settings_open = open;
    if changed {
        app.changed();
    }
}

fn mmss(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The status bar: the link, the objective, the scan running and its stitching, the queue and the time left.
pub fn status(app: &mut App, ui: &mut egui::Ui) {
    egui::Panel::bottom("status").exact_size(30.0).show(ui, |ui| {
        ui.horizontal_centered(|ui| {
            let (connected, server, err, fps) = {
                let s = app.link.state.lock().unwrap();
                (s.connected, s.server.clone(), s.error.clone(), s.fps_in)
            };
            if connected {
                ui.label(RichText::new(format!("Connected: {server}")).color(Color32::from_rgb(90, 210, 120)));
                ui.label(RichText::new(format!("{fps:.0} fps")).weak());
            } else {
                ui.label(RichText::new("Not connected").color(Color32::from_rgb(230, 90, 70))).on_hover_text(err);
            }
            ui.separator();
            ui.label(format!("Objective {}", app.proj.optics().objective));
            if let Some(st) = &app.mstitch_setup {
                let t = st.lock().unwrap().stage.clone();
                if !t.is_empty() {
                    ui.separator();
                    ui.spinner();
                    ui.label(RichText::new(t).color(Color32::from_rgb(240, 200, 90)));
                }
            }
            if let Some(p) = app.link.stage_pos() {
                ui.separator();
                ui.label(RichText::new(format!("x {:.1}  y {:.1}  z {:.1} um", p[0], p[1], p[2])).monospace());
            }
            let (_, laser_mw, _) = app.link.lamps();
            if laser_mw > 0 {
                ui.separator();
                ui.label(RichText::new(format!("LASER ON {laser_mw} mW")).strong().color(Color32::WHITE).background_color(Color32::from_rgb(200, 30, 30)));
            }
            ui.separator();
            if let Some(o) = app.wait_objective.clone() {
                ui.label(RichText::new(format!("Queue waits: put the {o} objective on")).strong().color(Color32::from_rgb(250, 190, 60)));
                if ui.button(format!("{o} is on: continue")).clicked() {
                    app.objective_changed(&o);
                }
                ui.separator();
            }
            let sels = app.proj.sample().selections.clone();
            let name = |id: u32| sels.iter().find(|s| s.id == id).map(|s| s.name.clone()).unwrap_or_else(|| "?".into());
            for j in &app.jobs {
                let j = j.lock().unwrap();
                match &j.phase {
                    crate::scan::Phase::Scanning => {
                        let f = j.done as f32 / j.total.max(1) as f32;
                        let left = (j.total - j.done) as f64 * app.sec_per_frame;
                        ui.label(format!("{} scan, {}", j.mode.name(), name(j.selection)));
                        blocks(ui, f, 180.0, &format!("{}/{} frames, {} left", j.done, j.total, mmss(left)));
                    }
                    crate::scan::Phase::Stitching => {
                        let t = j.stitch_at.map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0);
                        ui.label(format!("stitching {}", name(j.selection)));
                        // MStitch's command line tells no progress: the time it took per frame before
                        let expect = (j.done.max(1) as f64 * app.stitch_per_frame).max(1.0);
                        blocks(ui, (t / expect).min(0.95) as f32, 120.0, &mmss(t));
                    }
                    _ => {}
                }
                ui.separator();
            }
            if let Some(j) = &app.zcal {
                let j = j.lock().unwrap();
                ui.label("scale vs focus");
                blocks(ui, j.done as f32 / j.total.max(1) as f32, 120.0, &format!("{}/{}", j.done, j.total));
                ui.separator();
            }
            if let Some(j) = &app.flat_job {
                let j = j.lock().unwrap();
                ui.label("flat field");
                blocks(ui, j.done as f32 / j.total.max(1) as f32, 120.0, &format!("{}/{}", j.done, j.total));
                ui.separator();
            }
            if let Some(c) = &app.calib {
                let c = c.lock().unwrap();
                ui.label("calibrating optics");
                blocks(ui, c.done as f32 / c.total.max(1) as f32, 120.0, &format!("{} {}/{}", c.phase, c.done, c.total));
                ui.separator();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if app.queue.is_empty() { "Queue: empty".to_string() } else {
                    let mut by: Vec<(String, usize)> = vec![];
                    for t in &app.queue {
                        match by.iter_mut().find(|b| b.0 == t.objective) {
                            Some(b) => b.1 += 1,
                            None => by.push((t.objective.clone(), 1)),
                        }
                    }
                    format!("Queue: {} ({})", app.queue.len(), by.iter().map(|(o, n)| format!("{o} x{n}")).collect::<Vec<_>>().join(", "))
                };
                if ui.button("Queue...").clicked() {
                    app.queue_open = !app.queue_open;
                }
                let left = app.time_left();
                if left > 0.0 {
                    ui.label(RichText::new(format!("all done in ~{}", mmss(left))).strong());
                }
                ui.label(label);
                if app.paused {
                    ui.label(RichText::new("paused").color(Color32::from_rgb(250, 190, 60)));
                }
            });
        });
    });
}

/// The queue: what will be scanned, in that order (drag ☰ to change it), with the time each takes; pause and
/// resume (a scan running stops between two frames and goes on from there).
pub fn queue(app: &mut App, ctx: &egui::Context) {
    let mut open = app.queue_open;
    egui::Window::new("Queue").open(&mut open).default_width(560.0).show(ctx, |ui| {
        ui.horizontal(|ui| {
            use crate::icons::{button, Icon};
            let (green, amber, red) = (Color32::from_rgb(90, 210, 120), Color32::from_rgb(250, 190, 60), Color32::from_rgb(235, 90, 80));
            if app.paused {
                if button(ui, Icon::Play, "Resume", green).on_hover_text("the scan goes on from its next frame, then the queue").clicked() {
                    app.set_pause(false);
                }
            } else if button(ui, Icon::Pause, "Pause", amber).on_hover_text("the scan stops after the frame it is taking (the stage stays where it is), the queue waits").clicked() {
                app.set_pause(true);
            }
            if button(ui, Icon::Stop, "Stop", red).on_hover_text("stop the scan running (Space); the queue stays, paused").clicked() {
                app.stop_all();
            }
            ui.add_space(8.0);
            ui.label(if app.paused { RichText::new("paused").color(Color32::from_rgb(250, 190, 60)).strong() } else if app.queue.is_empty() { RichText::new("nothing waiting").weak() } else { RichText::new("running").color(Color32::from_rgb(90, 210, 120)) });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::icons::button(ui, crate::icons::Icon::Bin, "Clear", Color32::GRAY).on_hover_text("forget every waiting scan").clicked() {
                    app.queue.clear();
                    app.wait_objective = None;
                }
            });
        });
        if ui.button("Quick scan of every selection without a map").clicked() {
            let ids: Vec<u32> = app.proj.sample().selections.iter().filter(|s| s.best_scan().is_none()).map(|s| s.id).collect();
            for id in ids {
                app.enqueue(id, Mode::Quick);
            }
        }
        ui.label(RichText::new("Drag a row by its handle to change the order. Scans with the objective on the microscope go first; for the next objective the queue stops and asks for it. Kept with the project: nothing is lost if the program is closed.").weak().size(11.5));
        ui.separator();
        // the scan running now
        for j in &app.jobs {
            let jb = j.lock().unwrap();
            if jb.phase == crate::scan::Phase::Scanning {
                let name = app.proj.sample().selections.iter().find(|s| s.id == jb.selection).map(|s| s.name.clone()).unwrap_or_default();
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
                    crate::icons::paint(ui, if jb.pause { crate::icons::Icon::Pause } else { crate::icons::Icon::Play }, r, Color32::from_rgb(90, 210, 120));
                    ui.label(RichText::new(format!("{} {name}", jb.mode.name())).strong());
                    blocks(ui, jb.done as f32 / jb.total.max(1) as f32, 160.0, &format!("{} / {}", jb.done, jb.total));
                });
            }
        }
        let sels = app.proj.sample().selections.clone();
        let mut act: Option<(usize, Option<usize>)> = None; // (from, to) or remove
        let mut dropped: Option<(usize, usize)> = None;
        let n = app.queue.len();
        for (k, t) in app.queue.iter().enumerate() {
            let name = sels.iter().find(|s| s.id == t.selection).map(|s| s.name.clone()).unwrap_or_default();
            let row = ui.horizontal(|ui| {
                let id = ui.make_persistent_id(("qrow", k));
                ui.dnd_drag_source(id, k, |ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                    crate::icons::paint(ui, crate::icons::Icon::Grip, r, Color32::GRAY);
                })
                .response
                .on_hover_cursor(egui::CursorIcon::Grab);
                ui.label(RichText::new(format!("{}.", k + 1)).weak());
                ui.label(RichText::new(&t.objective).monospace());
                ui.label(match &t.round {
                    Some((_, r, of)) => format!("{} {name}, round {r}/{of}", t.mode.name()),
                    None => format!("{} {name}", t.mode.name()),
                });
                ui.label(RichText::new(format!("{} frames, ~{}", t.frames, mmss(t.frames as f64 * app.sec_per_frame))).weak());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::icons::button(ui, crate::icons::Icon::Close, "", Color32::GRAY).on_hover_text("take it out of the queue").clicked() {
                        act = Some((k, None));
                    }
                });
            });
            let r = row.response.interact(egui::Sense::hover());
            if let Some(from) = r.dnd_hover_payload::<usize>() {
                // where it would go: a line above or below this row
                let below = ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| p.y > r.rect.center().y);
                let y = if below { r.rect.bottom() + 2.0 } else { r.rect.top() - 2.0 };
                if *from != k {
                    ui.painter().hline(r.rect.x_range(), y, egui::Stroke::new(2.0, Color32::from_rgb(90, 160, 255)));
                }
            }
            if let Some(from) = r.dnd_release_payload::<usize>() {
                let below = ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| p.y > r.rect.center().y);
                let to = if below { k + 1 } else { k };
                dropped = Some((*from, to));
            }
            if k + 1 < n {
                ui.add_space(2.0);
            }
        }
        if app.queue.is_empty() {
            ui.label(RichText::new("Nothing waiting. Quick scan / Quality scan on a selection puts it here.").weak());
        }
        if let Some((k, None)) = act {
            app.queue.remove(k);
        }
        if let Some((from, to)) = dropped {
            if from < app.queue.len() {
                let t = app.queue.remove(from);
                let to = if to > from { to - 1 } else { to };
                app.queue.insert(to.min(app.queue.len()), t);
            }
        }
    });
    app.queue_open = open;
}

/// Exposure, gain, auto exposure. Shown as the latest live frame was taken; sent when an edit is finished
/// (Enter, the mouse let go). Not while scanning: the frames of one map must look the same.
fn camera(app: &mut App, ui: &mut egui::Ui) {
    let now = app.link.state.lock().unwrap().live.as_ref().map(|l| (l.exposure_ms, l.gain));
    let scanning = app.jobs.iter().any(|j| j.lock().unwrap().phase == crate::scan::Phase::Scanning) || app.calib.is_some();
    let connected = app.link.state.lock().unwrap().connected;
    ui.add_enabled_ui(connected && !scanning, |ui| {
        ui.horizontal(|ui| {
            let (mut e, mut g) = app.cam_edit.or(now).unwrap_or((20.0, 1.0));
            let re = ui.add_enabled(!app.auto_exposure, egui::Slider::new(&mut e, 0.05..=2000.0).logarithmic(true).max_decimals(2));
            ui.label("gain");
            let rg = ui.add(egui::Slider::new(&mut g, 1.0..=16.0).step_by(1.0).fixed_decimals(0));
            if re.changed() || rg.changed() {
                app.cam_edit = Some((e, g));
            }
            let done = |r: &egui::Response| r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged() && !r.has_focus());
            if let Some((e, g)) = app.cam_edit {
                if done(&re) || done(&rg) {
                    if done(&re) {
                        app.link.send(json!({"cmd": "exposure", "ms": e}));
                    } else {
                        app.link.send(json!({"cmd": "gain", "value": g.round() as i64}));
                    }
                    // remembered for this objective: put on again later, it comes back by itself
                    app.proj.optics_mut().camera = Some([e, g.round()]);
                    app.auto_exposure = false;
                    app.cam_edit = None;
                    app.changed();
                }
            }
            if ui.checkbox(&mut app.auto_exposure, "auto").on_hover_text("the camera sets the exposure itself (not while scanning)").changed() {
                app.link.send(json!({"cmd": "auto_exposure", "on": app.auto_exposure}));
            }
        });
    })
    .response
    .on_disabled_hover_text(if scanning { "not while scanning: the frames of one map must have the same exposure" } else { "not connected" });
}

/// A plain green progress bar of blocks (as in old games): `frac` 0..1, the text beside it.
pub fn blocks(ui: &mut egui::Ui, frac: f32, width: f32, text: &str) {
    let h = 16.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, h), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 2.0, Color32::from_rgb(20, 24, 20));
    p.rect_stroke(rect, 2.0, egui::Stroke::new(1.0, Color32::from_rgb(70, 110, 70)), egui::StrokeKind::Inside);
    let (bw, gap) = (7.0, 2.0);
    let inner = rect.shrink(3.0);
    let n = ((inner.width() + gap) / (bw + gap)).floor().max(1.0) as usize;
    let filled = (frac.clamp(0.0, 1.0) * n as f32).round() as usize;
    for k in 0..filled {
        let x = inner.left() + k as f32 * (bw + gap);
        p.rect_filled(egui::Rect::from_min_size(egui::pos2(x, inner.top()), egui::vec2(bw, inner.height())), 0.0, Color32::from_rgb(60, 200, 60));
    }
    ui.label(RichText::new(text).monospace());
}

/// A small notice in the corner of the map: the objective seems changed on the microscope, not here.
pub fn objective_hint(app: &mut App, ctx: &egui::Context) {
    let Some((text, suggest, at)) = app.objective_hint.clone() else { return };
    if at.elapsed().as_secs() > 60 {
        app.objective_hint = None;
        return;
    }
    egui::Area::new(egui::Id::unique("objective_hint")).anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -96.0)).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).fill(Color32::from_rgb(60, 50, 20)).show(ui, |ui| {
            ui.set_max_width(330.0);
            ui.label(RichText::new(text).color(Color32::from_rgb(250, 220, 140)));
            ui.horizontal(|ui| {
                if let Some(o) = &suggest {
                    if ui.button(format!("Switch to {o}")).clicked() {
                        app.objective_changed(o);
                        app.objective_hint = None;
                    }
                }
                ui.label("On the microscope:");
                let cur = app.proj.optics().objective.clone();
                let names: Vec<String> = app.proj.objectives.iter().map(|o| o.objective.clone()).filter(|n| Some(n) != suggest.as_ref() && *n != cur).collect();
                for n in &names {
                    if ui.small_button(n).clicked() {
                        app.objective_changed(n);
                        app.objective_hint = None;
                    }
                }
                if ui.small_button("No").on_hover_text("nothing was changed").clicked() {
                    app.objective_hint = None;
                }
            });
        });
    });
}

/// One place to make the controls comfortable for this operator at this microscope: how the picture stands on
/// the screen, which way each arrow moves the stage (taught by watching the stage), the camera's orientation.
pub fn controls(app: &mut App, ctx: &egui::Context) {
    let mut open = app.controls_open;
    egui::Window::new("Controls").open(&mut open).default_width(470.0).show(ctx, |ui| {
        ui.heading("From a corner of the substrate");
        ui.label(RichText::new("All at once: put a corner of the substrate on the crosshair (the live picture's middle) and say which corner it is, as you see the substrate. The camera's orientation, the picture on the screen and the arrows are then set to match you.").weak().size(11.5));
        let can = app.link.stage_pos().is_some() && app.corner_job.is_none() && app.calib.is_none() && app.flat_job.is_none();
        let corner_btn = |ui: &mut egui::Ui, app: &mut App, label: &str, name: [f64; 2]| {
            if ui.add_enabled(can, egui::Button::new(label).min_size(egui::vec2(110.0, 0.0))).clicked() {
                app.start_corner(name);
            }
        };
        egui::Grid::new("corners").spacing([6.0, 4.0]).show(ui, |ui| {
            corner_btn(ui, app, "Top left", [1.0, -1.0]);
            corner_btn(ui, app, "Top right", [-1.0, -1.0]);
            ui.end_row();
            corner_btn(ui, app, "Bottom left", [1.0, 1.0]);
            corner_btn(ui, app, "Bottom right", [-1.0, 1.0]);
            ui.end_row();
        });
        ui.horizontal(|ui| {
            ui.label("The arrows move");
            ui.radio_value(&mut app.arrows_move_stage, false, "the view").on_hover_text("right: you look further to the right on the substrate (the stage itself goes left)");
            ui.radio_value(&mut app.arrows_move_stage, true, "the stage").on_hover_text("right: the stage itself goes to the right (the picture goes left)");
        });
        if let Some((_, j)) = &app.corner_job {
            let j = j.lock().unwrap();
            ui.label(format!("taking frames {}/{}...", j.done, j.total));
        }
        if app.corner.is_some() {
            ui.label(RichText::new("Corner found. Its two edges are drawn on the map, red and blue. Which one runs left-right for you? To see it: Show me, and watch the substrate on the stage itself, not the screen.").color(Color32::from_rgb(250, 200, 80)));
            ui.horizontal(|ui| {
                if ui.button("Show me").on_hover_text("the stage goes 1 mm along the red edge and comes back").clicked() {
                    app.corner_show();
                }
                if ui.button("Cancel").clicked() {
                    app.corner = None;
                    app.corner_shown = false;
                }
            });
            if app.corner_shown {
                ui.label("The substrate went:");
                ui.horizontal(|ui| {
                    if ui.button("left and right").clicked() {
                        app.corner_answer(0);
                    }
                    if ui.button("away and back towards me").clicked() {
                        app.corner_answer(1);
                    }
                    if ui.button("Again").clicked() {
                        app.corner_show();
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new("or, if you can tell on the map:").weak().size(11.5));
                if ui.small_button(RichText::new("red runs left-right").color(Color32::from_rgb(240, 90, 70))).clicked() {
                    app.corner_answer(0);
                }
                if ui.small_button(RichText::new("blue runs left-right").color(Color32::from_rgb(90, 160, 255))).clicked() {
                    app.corner_answer(1);
                }
            });
        }
        ui.separator();
        ui.heading("1. The picture on the screen");
        ui.label(RichText::new("Only how the map is shown: turn and mirror it until it looks the way you like.").weak().size(11.5));
        ui.horizontal(|ui| {
            if ui.button("Rotate left").clicked() {
                app.view_rot = (app.view_rot + 3) % 4;
                app.fit = true;
            }
            if ui.button("Rotate right").clicked() {
                app.view_rot = (app.view_rot + 1) % 4;
                app.fit = true;
            }
            ui.checkbox(&mut app.flip_x, "mirror left-right");
            ui.checkbox(&mut app.flip_y, "mirror up-down");
        });
        ui.label(RichText::new(format!("turned {} deg", app.view_rot * 90)).monospace().size(11.0));
        ui.separator();

        ui.heading("2. The arrows");
        ui.label(RichText::new("Teach them by watching the stage itself: it moves a little and comes back; click where you saw it go. Then each arrow moves the stage the way it points, for you.").weak().size(11.5));
        let connected = app.link.stage_pos().is_some();
        for (axis, name) in [(0usize, "X"), (1, "Y")] {
            ui.horizontal(|ui| {
                let done = app.taught[axis].is_some();
                if ui.add_enabled(connected && app.teach.is_none(), egui::Button::new(format!("Move along {name}"))).clicked() {
                    app.teach_move(axis);
                }
                if app.teach == Some(axis) {
                    ui.label("it went:");
                    for (label, dir) in [("left", [-1.0, 0.0]), ("up (away)", [0.0, -1.0]), ("right", [1.0, 0.0]), ("down (to me)", [0.0, 1.0])] {
                        if ui.button(label).clicked() {
                            app.teach_answer(dir);
                        }
                    }
                } else if done {
                    ui.label(RichText::new("seen").color(Color32::from_rgb(120, 200, 140)));
                }
            });
        }
        // by hand: each arrow to an axis
        let axes = [("+X", [1.0, 0.0]), ("-X", [-1.0, 0.0]), ("+Y", [0.0, 1.0]), ("-Y", [0.0, -1.0])];
        let name_of = |v: [f64; 2]| axes.iter().find(|a| (a.1[0] - v[0]).abs() < 0.5 && (a.1[1] - v[1]).abs() < 0.5).map(|a| a.0).unwrap_or("?");
        ui.horizontal(|ui| {
            ui.label("By hand:");
            let mut dirs = app.arrow_dirs.unwrap_or([[1.0, 0.0], [0.0, -1.0]]);
            let mut set = false;
            for (k, arrow) in [(0usize, "right arrow"), (1, "up arrow")] {
                egui::ComboBox::from_id_salt(("arrow", k)).selected_text(format!("{arrow}: {}", name_of(dirs[k]))).show_ui(ui, |ui| {
                    for (n, v) in axes {
                        if ui.selectable_label(name_of(dirs[k]) == n, n).clicked() {
                            dirs[k] = v;
                            set = true;
                        }
                    }
                });
            }
            if set {
                app.arrow_dirs = Some(dirs);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Exchange:");
            ui.checkbox(&mut app.arrow_rev_x, "left with right");
            ui.checkbox(&mut app.arrow_rev_y, "up with down");
            ui.checkbox(&mut app.arrow_swap, "swap").on_hover_text("up moves right, down moves left, right moves up, left moves down");
        })
        .response
        .on_hover_text("only which way the arrows move the stage; the picture does not change");
        ui.horizontal(|ui| {
            match app.arrow_dirs {
                Some([r, u]) => ui.label(RichText::new(format!("right arrow: {}, up arrow: {} (left and down: the opposite)", name_of(r), name_of(u))).size(11.5)),
                None => ui.label(RichText::new("the arrows follow the screen").size(11.5)),
            };
            if app.arrow_dirs.is_some() && ui.small_button("Follow the screen again").clicked() {
                app.arrow_dirs = None;
            }
        });
        ui.separator();

        ui.heading("3. The camera");
        ui.label(RichText::new("How the camera's picture is turned or mirrored against the stage. Right when the sample in the live picture stands still on the map while the stage moves.").weak().size(11.5));
        ui.horizontal(|ui| {
            let can = app.calib.is_none() && app.link.stage_pos().is_some();
            if ui.add_enabled(can, egui::Button::new("Find it (3 frames)")).on_hover_text("on a spot with texture, no repeating pattern").clicked() {
                app.start_calibration(true);
            }
            let apply = |app: &mut App, p: [f64; 4]| {
                let [a, b, c, d] = app.proj.optics().m;
                app.proj.optics_mut().m = [a * p[0] + b * p[2], a * p[1] + b * p[3], c * p[0] + d * p[2], c * p[1] + d * p[3]];
                app.proj.optics_mut().profile_path = None;
                app.thumbs.clear();
                app.changed();
            };
            if ui.button("Rotate 90").clicked() {
                apply(app, [0.0, -1.0, 1.0, 0.0]);
            }
            if ui.button("Rotate 180").clicked() {
                apply(app, [-1.0, 0.0, 0.0, -1.0]);
            }
            if ui.button("Mirror x").clicked() {
                apply(app, [-1.0, 0.0, 0.0, 1.0]);
            }
            if ui.button("Mirror y").clicked() {
                apply(app, [1.0, 0.0, 0.0, -1.0]);
            }
            if ui.button("Straight").on_hover_text("no tilt: the nearest straight orientation, the scale kept").clicked() {
                let m = crate::geom::Optics::straight(app.proj.optics().m);
                app.proj.optics_mut().m = m;
                app.thumbs.clear();
                app.changed();
            }
        });
        let [a, b, c, d] = app.proj.optics().m;
        let ang = c.atan2(a).to_degrees();
        let mirror = a * d - b * c < 0.0;
        ui.label(RichText::new(format!("now: turned {ang:.1} deg{}, {:.4} um/px", if mirror { ", mirrored" } else { "" }, app.proj.optics().um_per_px())).monospace().size(11.0));
    });
    app.controls_open = open;
}

/// The keys: every action and the key that does it; Change, then press the key (with Shift / Ctrl if wanted).
pub fn keys_window(app: &mut App, ctx: &egui::Context) {
    use crate::keys::{Bind, ALL};
    let mut open = app.keys_open;
    // a key pressed while waiting for one: it becomes the binding
    if let Some(act) = app.capturing {
        let got = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } => Some(Bind { key: *key, shift: modifiers.shift, ctrl: modifiers.command }),
                _ => None,
            })
        });
        if let Some(b) = got {
            app.keys.set(act, Some(b));
            app.capturing = None;
        }
    }
    egui::Window::new("Keys").open(&mut open).default_width(520.0).show(ctx, |ui| {
        ui.label(RichText::new("Change, then press the key (Shift / Ctrl with it if wanted). Red: the same key does two things. Kept for next time.").weak().size(11.5));
        let clashes = app.keys.clashes();
        egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
            egui::Grid::new("keys").striped(true).num_columns(4).spacing([12.0, 4.0]).show(ui, |ui| {
                for a in ALL {
                    ui.label(a.label());
                    let t = app.keys.text(a);
                    let txt = if app.capturing == Some(a) { RichText::new("press a key...").color(Color32::from_rgb(250, 200, 80)) }
                        else if t.is_empty() { RichText::new("none").weak() }
                        else if clashes.contains(&a) { RichText::new(t).monospace().color(Color32::from_rgb(240, 90, 70)) }
                        else { RichText::new(t).monospace().strong() };
                    ui.label(txt);
                    ui.horizontal(|ui| {
                        if app.capturing == Some(a) {
                            if ui.small_button("Cancel").clicked() {
                                app.capturing = None;
                            }
                        } else if ui.small_button("Change").clicked() {
                            app.capturing = Some(a);
                        }
                        if ui.small_button("None").clicked() {
                            app.keys.set(a, None);
                        }
                        if ui.small_button("Default").clicked() {
                            app.keys.reset(a);
                        }
                    });
                    ui.end_row();
                }
            });
        });
        ui.separator();
        if ui.button("All back to the defaults").clicked() {
            app.keys = crate::keys::Keys::defaults();
            app.capturing = None;
        }
    });
    if !open {
        app.capturing = None;
    }
    app.keys_open = open;
}

/// "Stop (Space)", or "Stop" when the action has no key.
fn with_key(name: &str, key: String) -> String {
    if key.is_empty() { name.to_string() } else { format!("{name} ({key})") }
}

/// Summary: every stitch of the project, and for the one picked its numbers against their targets and their
/// history (mean +- 3 sigma of earlier stitches with the same objective and mode).
pub fn summary_window(app: &mut App, ctx: &egui::Context) {
    use crate::summary::{self, Verdict, METRICS};
    if !app.summary_open {
        return;
    }
    // every stitch with a map, newest first: (map folder, selection id, label); by when it was stitched (the
    // summary's time, else the scan's)
    let mut all: Vec<(String, u32, String)> = vec![];
    let mut when: Vec<String> = vec![];
    for smp in &app.proj.samples {
        for s in &smp.selections {
            for sc in &s.scans {
                if let Some(m) = &sc.map {
                    let t = summary::read(&app.proj.path(m))["when"].as_str().map(|x| x.to_string()).unwrap_or_else(|| sc.when.clone());
                    let round = sc.variant.as_ref().map(|v| format!(" round {}/{}{}", v.round, v.of, if s.chosen.as_deref() == Some(m.as_str()) { " (chosen)" } else { "" })).unwrap_or_default();
                    all.push((m.clone(), s.id, format!("{t}  {} / {} - {}{round}", smp.name, s.name, sc.mode.name())));
                    when.push(t);
                }
            }
        }
    }
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by(|&a, &b| when[b].cmp(&when[a]));
    let all: Vec<(String, u32, String)> = order.into_iter().map(|k| all[k].clone()).collect();
    if app.summary_pick.as_ref().is_none_or(|p| !all.iter().any(|a| &a.0 == p)) {
        app.summary_pick = all.first().map(|a| a.0.clone());
    }
    let mut open = app.summary_open;
    egui::Window::new("Summary").open(&mut open).default_width(820.0).default_height(560.0).show(ctx, |ui| {
        if all.is_empty() {
            ui.label("no stitched maps yet");
            return;
        }
        let pick = app.summary_pick.clone().unwrap();
        ui.horizontal(|ui| {
            ui.label("Stitch:");
            egui::ComboBox::from_id_salt("summary_pick").width(520.0).selected_text(all.iter().find(|a| a.0 == pick).map(|a| a.2.clone()).unwrap_or_default()).show_ui(ui, |ui| {
                for a in &all {
                    if ui.selectable_label(a.0 == pick, &a.2).clicked() {
                        app.summary_pick = Some(a.0.clone());
                    }
                }
            });
            if ui.button("Export CSV").on_hover_text("every stitch's numbers into metrics.csv in the project folder").clicked() {
                let path = app.proj.path("metrics.csv");
                let mut out = String::from("map,selection,mode,objective,when");
                for m in METRICS {
                    out += &format!(",{}", m.key);
                }
                out.push('\n');
                for a in &all {
                    let v = summary::read(&app.proj.path(&a.0));
                    let t = |k: &str| v[k].as_str().unwrap_or("").replace(',', ";");
                    out += &format!("{},{},{},{},{}", a.0, t("selection"), t("mode"), t("objective"), t("when"));
                    for m in METRICS {
                        out += &format!(",{}", summary::get(&v, m.key).map(|x| format!("{x}")).unwrap_or_default());
                    }
                    out.push('\n');
                }
                app.message = match std::fs::write(&path, out) {
                    Ok(()) => format!("metrics of {} stitches: {}", all.len(), path.display()),
                    Err(e) => format!("metrics.csv: {e}"),
                };
            }
        });
        let dir = app.proj.path(&pick);
        let mut v = summary::read(&dir);
        // the crosses: measured on the map where it is drawn now, once (again after Align)
        if v.get("crosses").is_none() {
            if let (Some(l), Some(sel)) = (app.proj.sample().lattice.clone(), all.iter().find(|a| a.0 == pick).and_then(|a| app.proj.samples.iter().flat_map(|s| s.selections.iter()).find(|s| s.id == a.1)).cloned()) {
                if sel.best_scan().and_then(|b| b.map.clone()).as_deref() == Some(pick.as_str()) {
                    if let Some((pic, place)) = app.map_of(&sel) {
                        if let Some(c) = summary::crosses(&l, &sel.rect, pic.pyr.base(), &place, app.proj.sample().design.as_ref().map(|d| d.pitch), app.proj.sample().cross_radius_um(&l)) {
                            v["crosses"] = c;
                            summary::write(&dir, &v);
                        }
                    }
                }
            }
        }
        let (mode, objective) = (v["mode"].as_str().unwrap_or("").to_string(), v["objective"].as_str().unwrap_or("").to_string());
        ui.label(RichText::new(format!(
            "{} {}, {} frames, objective {}, scan {}, stitch {}",
            v["selection"].as_str().unwrap_or(""),
            mode,
            v["frames"].as_u64().unwrap_or(0),
            objective,
            v["scan_s"].as_f64().map(|t| mmss(t)).unwrap_or("-".into()),
            v["stitch_s"].as_f64().map(|t| mmss(t)).unwrap_or("-".into())
        )).size(12.0));
        // the history: earlier stitches with the same objective and mode
        let earlier: Vec<serde_json::Value> = all
            .iter()
            .filter(|a| a.0 != pick)
            .map(|a| summary::read(&app.proj.path(&a.0)))
            .filter(|h| h["mode"].as_str() == Some(mode.as_str()) && h["objective"].as_str() == Some(objective.as_str()))
            .collect();
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("summary").striped(true).num_columns(5).spacing([14.0, 4.0]).show(ui, |ui| {
                for h in ["", "Value", "Target", "Usual (mean +- 3 sigma, n)", ""] {
                    ui.label(RichText::new(h).strong());
                }
                ui.end_row();
                for m in METRICS {
                    let val = summary::get(&v, m.key);
                    let hist_vals: Vec<f64> = earlier.iter().filter_map(|h| summary::get(h, m.key)).collect();
                    let hist = summary::history(&hist_vals);
                    ui.label(m.name).on_hover_text(m.help);
                    let unit = if m.unit.is_empty() { String::new() } else { format!(" {}", m.unit) };
                    let fmt = |x: f64| if x.abs() >= 100.0 { format!("{x:.0}") } else if x.abs() >= 1.0 { format!("{x:.2}") } else { format!("{x:.3}") };
                    match val {
                        Some(x) => {
                            let verdict = summary::verdict(m, x, hist);
                            let col = match verdict {
                                Verdict::Good => Color32::from_rgb(120, 200, 140),
                                Verdict::Unusual => Color32::from_rgb(250, 200, 80),
                                Verdict::Bad => Color32::from_rgb(240, 90, 70),
                                Verdict::Unknown => Color32::GRAY,
                            };
                            ui.label(RichText::new(format!("{}{unit}", fmt(x))).monospace().color(col));
                        }
                        None => {
                            ui.label(RichText::new("-").weak());
                        }
                    }
                    ui.label(match m.target {
                        Some(t) => format!("{} {}{unit}", if m.smaller { if m.abs { "|x| <=" } else { "<=" } } else { ">=" }, fmt(t)),
                        None => "watched".into(),
                    });
                    ui.label(match hist {
                        Some((mean, s)) => format!("{} +- {}{unit} (n {})", fmt(mean), fmt(3.0 * s), hist_vals.len()),
                        None => format!("(n {}, needs 3)", hist_vals.len()),
                    });
                    ui.label(match val.map(|x| summary::verdict(m, x, hist)) {
                        Some(Verdict::Good) => RichText::new("ok").color(Color32::from_rgb(120, 200, 140)),
                        Some(Verdict::Unusual) => RichText::new("unusual").color(Color32::from_rgb(250, 200, 80)),
                        Some(Verdict::Bad) => RichText::new("out of target").color(Color32::from_rgb(240, 90, 70)),
                        _ => RichText::new(""),
                    });
                    ui.end_row();
                }
            });
        });
        if let Some(ppm) = summary::get(&v, "mstitch.frame_scale_ppm") {
            if ppm.abs() > 20.0 && ui.button(format!("Correct um/px of {objective} by {ppm:+.0} ppm")).on_hover_text("the camera's scale measured against the drawing by the pinned crosses: the objective's um/px set from it (then scan or Stitch again)").clicked() {
                app.correct_scale(&objective, ppm);
            }
        }
        ui.label(RichText::new("Green: within the target. Yellow: within it, but out of this setup's usual range (mean +- 3 sigma of earlier stitches with the same objective and mode). Red: out of the target. Crosses: needs the lattice (2 signed crosses) and the map loaded; measured where the map is drawn now.").weak().size(11.0));
    });
    app.summary_open = open;
}



/// The notes editor: Markdown, with a toolbar and a live preview; for the project, the sample or one
/// selection. Everything written goes into the lab journal.
pub fn notes_window(app: &mut App, ctx: &egui::Context) {
    let Some(target) = app.notes else { return };
    use crate::NoteTarget;
    let title = match target {
        NoteTarget::Project => format!("Project {}", app.proj.name),
        NoteTarget::Sample => format!("Sample {}", app.proj.sample().name),
        NoteTarget::Selection(id) => app.proj.sample().selections.iter().find(|s| s.id == id).map(|s| s.name.clone()).unwrap_or_default(),
    };
    let mut open = true;
    let mut changed = false;
    let mut new_target = target;
    // plain text, a small window beside the map; its size (dragged by the edges) and place kept from the last time
    egui::Window::new("Notes").open(&mut open).default_size([360.0, 260.0]).min_size([220.0, 140.0]).resizable(true).collapsible(true).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&title).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.selectable_value(&mut new_target, NoteTarget::Project, "Project");
                ui.selectable_value(&mut new_target, NoteTarget::Sample, "Sample");
            });
        });
        let text: &mut String = match target {
            NoteTarget::Project => &mut app.proj.comment,
            NoteTarget::Sample => &mut app.proj.samples[app.proj.active].comment,
            NoteTarget::Selection(id) => match app.proj.samples[app.proj.active].selections.iter_mut().find(|s| s.id == id) {
                Some(s) => &mut s.comment,
                None => return,
            },
        };
        // a little less than the room there is: text sized to the whole room pushed the window wider every frame
        let avail = ui.available_size();
        let w = (avail.x - 20.0).max(100.0);
        egui::ScrollArea::vertical().id_salt("notes_src").max_height(avail.y - 4.0).show(ui, |ui| {
            let r = ui.add_sized([w, (avail.y - 8.0).max(80.0)], egui::TextEdit::multiline(text).desired_width(w).lock_focus(true).hint_text("notes: into the lab journal"));
            changed |= r.changed();
        });
    });
    if new_target != target {
        app.notes = Some(new_target);
    }
    if changed {
        app.changed();
        app.note_edited = true;
    }
    if !open {
        app.notes = None;
        if app.note_edited {
            app.note_edited = false;
            app.act("notes", serde_json::json!({"on": format!("{target:?}")}));
        }
    }
}

/// A small Markdown renderer: headings, lists, to-dos, **bold**, *italic*, `code`.
#[allow(dead_code)]
pub fn markdown(ui: &mut egui::Ui, text: &str) {
    let body = ui.style().text_styles.get(&egui::TextStyle::Body).map(|f| f.size).unwrap_or(14.0);
    let inline = |ui: &mut egui::Ui, s: &str, size: f32, strong: bool| {
        let mut job = egui::text::LayoutJob::default();
        let color = ui.visuals().text_color();
        let mut rest = s;
        let fmt = |b: bool, i: bool, code: bool| egui::TextFormat {
            font_id: if code { egui::FontId::monospace(size * 0.95) } else { egui::FontId::proportional(size) },
            color: if b || strong { ui.visuals().strong_text_color() } else { color },
            italics: i,
            background: if code { Color32::from_gray(45) } else { Color32::TRANSPARENT },
            ..Default::default()
        };
        while !rest.is_empty() {
            let next = ["**", "*", "`"].iter().filter_map(|m| rest.find(m).map(|p| (p, *m))).min_by_key(|x| x.0);
            match next {
                Some((p, m)) => {
                    if p > 0 {
                        job.append(&rest[..p], 0.0, fmt(false, false, false));
                    }
                    let after = &rest[p + m.len()..];
                    match after.find(m) {
                        Some(q) if q > 0 => {
                            job.append(&after[..q], 0.0, fmt(m == "**", m == "*", m == "`"));
                            rest = &after[q + m.len()..];
                        }
                        _ => {
                            job.append(m, 0.0, fmt(false, false, false));
                            rest = after;
                        }
                    }
                }
                None => {
                    job.append(rest, 0.0, fmt(false, false, false));
                    rest = "";
                }
            }
        }
        job.wrap.max_width = ui.available_width();
        ui.label(job);
    };
    for line in text.lines() {
        let t = line.trim_end();
        let s = t.trim_start();
        if s.is_empty() {
            ui.add_space(4.0);
        } else if let Some(h) = s.strip_prefix("### ") {
            inline(ui, h, body * 1.05, true);
        } else if let Some(h) = s.strip_prefix("## ") {
            ui.add_space(4.0);
            inline(ui, h, body * 1.2, true);
        } else if let Some(h) = s.strip_prefix("# ") {
            ui.add_space(6.0);
            inline(ui, h, body * 1.4, true);
        } else if let Some(r) = s.strip_prefix("- [ ] ").or_else(|| s.strip_prefix("* [ ] ")) {
            ui.horizontal_wrapped(|ui| {
                let (b, _) = ui.allocate_exact_size(egui::vec2(body, body), egui::Sense::hover());
                ui.painter().rect_stroke(b.shrink(2.0), 2.0, egui::Stroke::new(1.4, Color32::GRAY), egui::StrokeKind::Middle);
                inline(ui, r, body, false);
            });
        } else if let Some(r) = s.strip_prefix("- [x] ").or_else(|| s.strip_prefix("- [X] ")) {
            ui.horizontal_wrapped(|ui| {
                let (b, _) = ui.allocate_exact_size(egui::vec2(body, body), egui::Sense::hover());
                let g = Color32::from_rgb(90, 210, 120);
                ui.painter().rect_stroke(b.shrink(2.0), 2.0, egui::Stroke::new(1.4, g), egui::StrokeKind::Middle);
                let c = b.center();
                ui.painter().line_segment([c + egui::vec2(-body * 0.22, 0.0), c + egui::vec2(-body * 0.05, body * 0.18)], egui::Stroke::new(1.8, g));
                ui.painter().line_segment([c + egui::vec2(-body * 0.05, body * 0.18), c + egui::vec2(body * 0.25, -body * 0.2)], egui::Stroke::new(1.8, g));
                inline(ui, r, body, false);
            });
        } else if let Some(r) = s.strip_prefix("- ").or_else(|| s.strip_prefix("* ")) {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(((t.len() - s.len()) as f32) * 4.0);
                ui.label("•");
                inline(ui, r, body, false);
            });
        } else {
            inline(ui, s, body, false);
        }
    }
}

/// Go to: x, y (and z) typed in, the stage moves there. Starts at where the stage is.
pub fn goto_window(app: &mut App, ctx: &egui::Context) {
    if !app.goto_open {
        return;
    }
    let mut open = true;
    let mut go = false;
    egui::Window::new("Go to").open(&mut open).resizable(false).collapsible(false).default_width(260.0).show(ctx, |ui| {
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        egui::Grid::new("goto_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            let mut edited = false;
            ui.label("x, um");
            edited |= ui.add(egui::DragValue::new(&mut app.goto_xyz[0]).speed(1.0).fixed_decimals(1)).lost_focus();
            ui.end_row();
            ui.label("y, um");
            edited |= ui.add(egui::DragValue::new(&mut app.goto_xyz[1]).speed(1.0).fixed_decimals(1)).lost_focus();
            ui.end_row();
            ui.checkbox(&mut app.goto_z, "z, um");
            ui.add_enabled_ui(app.goto_z, |ui| {
                edited |= ui.add(egui::DragValue::new(&mut app.goto_xyz[2]).speed(0.1).fixed_decimals(2)).lost_focus();
            });
            ui.end_row();
            go |= edited && enter;
        });
        ui.horizontal(|ui| {
            let can = app.link.stage_pos().is_some();
            if ui.add_enabled(can, egui::Button::new(RichText::new("Go").strong())).on_hover_text("Enter in a field does the same").clicked() {
                go = true;
            }
            if ui.button("Here").on_hover_text("the fields from where the stage is now").clicked() {
                if let Some(p) = app.link.stage_pos() {
                    app.goto_xyz = [p[0], p[1], p[2]];
                }
            }
            if let Some(p) = app.link.stage_pos() {
                let d = ((app.goto_xyz[0] - p[0]).powi(2) + (app.goto_xyz[1] - p[1]).powi(2)).sqrt();
                ui.label(RichText::new(format!("{d:.0} um away")).weak().size(11.0));
            }
        });
        if !app.goto_z {
            ui.label(RichText::new("z stays (tick z to set it)").weak().size(11.0));
        }
    });
    if go && app.link.stage_pos().is_some() {
        let [x, y, z] = app.goto_xyz;
        if app.goto_z {
            app.link.send(json!({"cmd": "goto", "x": x, "y": y, "z": z}));
        } else {
            app.link.send(json!({"cmd": "goto", "x": x, "y": y}));
        }
        app.act("goto", json!({"x": x, "y": y, "z": if app.goto_z { Some(z) } else { None }}));
        app.message = format!("going to ({x:.1}, {y:.1}{})", if app.goto_z { format!(", z {z:.2}") } else { String::new() });
    }
    if !open {
        app.goto_open = false;
    }
}

/// Play / pause and an emergency stop, big, in the map's bottom right corner: easy to hit.
pub fn run_corner(app: &mut App, ctx: &egui::Context, map: egui::Rect) {
    use crate::icons::{paint, Icon};
    let (green, amber, red) = (Color32::from_rgb(90, 210, 120), Color32::from_rgb(250, 190, 60), Color32::from_rgb(235, 90, 80));
    // both the same size, above the scale bar in the corner
    let big = 48.0;
    let small = big;
    let at = map.right_bottom() - egui::vec2(big + small + 30.0, big + 48.0);
    egui::Area::new(egui::Id::unique("run_corner")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
        ui.horizontal_centered(|ui| {
            // the emergency stop: stage and scan, the queue stays paused
            let (r, resp) = ui.allocate_exact_size(egui::vec2(small, small), egui::Sense::click());
            ui.painter().circle_filled(r.center(), small / 2.0, if resp.hovered() { Color32::from_rgb(120, 30, 30) } else { Color32::from_rgb(70, 22, 22) });
            ui.painter().circle_stroke(r.center(), small / 2.0, egui::Stroke::new(1.5, red));
            paint(ui, Icon::Stop, r.shrink(14.0), red);
            if resp.on_hover_text(format!("emergency stop: the stage and the scan ({}); the queue stays, paused", app.keys.text(crate::keys::Act::Stop))).clicked() {
                app.stop_all();
            }
            ui.add_space(8.0);
            let paused = app.paused;
            let (r, resp) = ui.allocate_exact_size(egui::vec2(big, big), egui::Sense::click());
            let col = if paused { green } else { amber };
            ui.painter().circle_filled(r.center(), big / 2.0, if resp.hovered() { Color32::from_gray(60) } else { Color32::from_gray(38) });
            ui.painter().circle_stroke(r.center(), big / 2.0, egui::Stroke::new(2.0, col));
            paint(ui, if paused { Icon::Play } else { Icon::Pause }, r.shrink(14.0), col);
            let tip = if paused { "go on: the scan from its next frame, then the queue" } else { "pause: the scan stops after the frame it is taking, the queue waits" };
            if resp.on_hover_text(tip).clicked() {
                app.set_pause(!paused);
            }
        });
    });
}

/// The scans of one selection, in the middle of the screen: pick the map shown and exported.
pub fn scan_picker(app: &mut App, ctx: &egui::Context) {
    let Some(id) = app.scan_pick else { return };
    let Some(sel) = app.proj.sample().selections.iter().find(|s| s.id == id).cloned() else {
        app.scan_pick = None;
        return;
    };
    let mut open = true;
    let mut pick: Option<Option<String>> = None;
    let now = sel.best_scan().and_then(|b| b.map.clone());
    egui::Window::new(format!("Scans of {}", sel.name)).id(egui::Id::unique("scan_picker")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.set_min_width(340.0);
        if ui.selectable_label(sel.shown.is_none(), "Best, by itself (the newest)").clicked() {
            pick = Some(None);
        }
        ui.separator();
        let with_map: Vec<_> = sel.scans.iter().rev().filter(|sc| sc.map.is_some()).collect();
        if with_map.is_empty() {
            ui.label(RichText::new("no stitched map yet").weak());
        }
        for sc in with_map {
            let m = sc.map.clone().unwrap();
            let round = sc.variant.as_ref().map(|v| format!(", round {} of {}", v.round, v.of)).unwrap_or_default();
            let text = format!("{} {}  ({} frames{round})", sc.mode.name(), sc.when, sc.n_frames);
            if ui.selectable_label(now.as_deref() == Some(m.as_str()) && sel.shown.is_some(), text).clicked() {
                pick = Some(Some(m));
            }
        }
        let failed = sel.scans.iter().filter(|sc| sc.map.is_none()).count();
        if failed > 0 {
            ui.label(RichText::new(format!("{failed} without a map (not listed)")).weak().size(11.0));
        }
    });
    if let Some(p) = pick {
        if let Some(s) = app.proj.selection_mut(id) {
            if s.shown != p {
                s.shown = p;
                // another map: its own placement, aligned anew
                s.fix = None;
                app.auto_align = true;
            }
        }
        app.scan_pick = None;
        app.changed();
    }
    if !open {
        app.scan_pick = None;
    }
}
