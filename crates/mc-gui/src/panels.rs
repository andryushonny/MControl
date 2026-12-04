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
            // the microscope: objective, light, focus, a frame, calibration, a place
            ui.label("Objective");
            let names: Vec<String> = app.proj.objectives.iter().map(|o| o.objective.clone()).collect();
            let mut cur = app.proj.optics().objective.clone();
            egui::ComboBox::from_id_salt("objective").width(70.0).selected_text(cur.clone()).show_ui(ui, |ui| {
                for n in &names {
                    ui.selectable_value(&mut cur, n.clone(), n);
                }
            }).response.on_hover_text("the objective on the microscope now");
            if cur != app.proj.optics().objective {
                app.objective_changed(&cur);
            }
            let (light, _, _) = app.link.lamps();
            let lt = if light > 0 { RichText::new(format!("Light {light}")).color(Color32::from_rgb(250, 220, 120)) } else { RichText::new("Light") };
            if ui.add(egui::Button::new(lt).selected(light > 0)).on_hover_text("F2: on / off (level in Settings)").clicked() {
                app.toggle_light();
            }
            // one button: Autofocus (green when on); its menu switches it or takes a focus curve here
            let af = app.proj.scan.autofocus;
            let busy_f = app.focusing.is_some();
            let t = if busy_f { RichText::new("Focusing...") } else if af { RichText::new("Autofocus").color(Color32::from_rgb(140, 230, 140)) } else { RichText::new("Autofocus") };
            ui.menu_button(t, |ui| {
                if ui.button(if af { "Switch off" } else { "Switch on" }).on_hover_text(format!("autofocus during scans, now {} (metric {}, its cut in Settings)", if af { "on" } else { "off" }, app.proj.scan.focus_metric.name())).clicked() {
                    app.proj.scan.autofocus = !af;
                    app.changed();
                    ui.close();
                }
                if ui.add_enabled(!busy_f, egui::Button::new("Focus curve")).on_hover_text("here: +-50 um in motor steps, the stage goes to the peak and the curve is drawn; by hand: . and , keys (Shift: x5)").clicked() {
                    app.focus_here();
                    ui.close();
                }
            });
            if ui.button("Snap").on_hover_text("one frame, kept in the preview").clicked() {
                app.link.send(json!({"cmd": "snap"}));
            }
            if ui.add(egui::Button::new("Calibration").selected(app.mcal_open)).on_hover_text("MStitch's calibrations of the objective on the microscope (All: every missing one in order); kept on this PC for every project").clicked() {
                app.mcal_open = !app.mcal_open;
                app.mcal_status = None;
            }
            if ui.add(egui::Button::new(with_key("Go to", app.keys.text(crate::keys::Act::GoTo))).selected(app.goto_open)).on_hover_text("type x, y (z) and move the stage there").clicked() {
                app.open_goto();
            }
            ui.separator();
            if ui.add(egui::Button::new("Export").selected(app.export_open)).on_hover_text("the ticked selections cut along the lattice into a drawing (DXF) with its pictures").clicked() {
                app.export_open = !app.export_open;
            }
            // the rest: seldom needed
            ui.menu_button("More", |ui| {
                if ui.button("Open project folder").on_hover_text(app.proj.folder.display().to_string()).clicked() {
                    crate::export::reveal(&app.proj.folder);
                    ui.close();
                }
                if ui.button("Summary").on_hover_text("how well each stitch went: its numbers, targets and their history").clicked() {
                    app.summary_open = !app.summary_open;
                    ui.close();
                }
                if ui.button("Keys").on_hover_text("every action and its key, to change").clicked() {
                    app.keys_open = !app.keys_open;
                    ui.close();
                }
                if ui.button("Controls").on_hover_text("how the picture stands on the screen and which way the arrows move the stage").clicked() {
                    app.controls_open = !app.controls_open;
                    ui.close();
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
                ui.separator();
                if ui.button(with_key("Follow the stage", app.keys.text(crate::keys::Act::Follow))).on_hover_text("the view goes with the stage when it nears the edge of the window").clicked() {
                    app.follow = true;
                    ui.close();
                }
                if ui.button("Clear").on_hover_text("forget the small pictures of where the camera has been (stitched maps stay)").clicked() {
                    app.thumbs.clear();
                    ui.close();
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Settings").clicked() {
                    app.settings_open = !app.settings_open;
                }
                if crate::icons::button(ui, crate::icons::Icon::Note, "Notes", Color32::from_rgb(220, 210, 150)).on_hover_text("notes on the project and the sample (Markdown); they go into the lab journal").clicked() {
                    app.notes = if app.notes.is_some() { None } else { Some(crate::NoteTarget::Sample) };
                }
                ui.separator();
                if ui.button("Open project").on_hover_text("a project folder (project.json in it)").clicked() {
                    if let Some(f) = rfd::FileDialog::new().pick_folder() {
                        app.load_project(&f);
                    }
                }
                if ui.button("New project").on_hover_text("choose where and type its name: a folder of that name is made there").clicked() {
                    if let Some(f) = rfd::FileDialog::new().set_title("New project: where, and its name").set_file_name("project").save_file() {
                        if f.join("project.json").exists() {
                            app.message = format!("{} is a project already: opened", f.display());
                        }
                        match std::fs::create_dir_all(&f) {
                            Ok(()) => app.load_project(&f),
                            Err(e) => app.message = format!("cannot make {}: {e}", f.display()),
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
                    ui.label(RichText::new(format!("Exported: {}", p.display())).color(Color32::from_rgb(90, 210, 120)));
                    if ui.button("Open folder").on_hover_text(format!("{}: the drawing with its pictures beside it (or the .zip)", p.parent().map(|d| d.display().to_string()).unwrap_or_default())).clicked() {
                        crate::export::reveal(&p);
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
                for l in j.lock().unwrap().log.iter().rev().take(12).rev() {
                    ui.label(RichText::new(l).monospace().size(11.5).weak());
                }
            }
            drop(s);
            // what each running job is doing right now
            for r in job_rows(app) {
                ui.label(RichText::new(format!("> {}: {}  {}", r.label, r.numbers, r.detail)).monospace().size(11.5).color(Color32::from_rgb(150, 200, 255)));
            }
        });
    });
}

/// One running job as the bars show it: what (label), how far (frac, numbers) and the details (the log's line).
pub struct JobRow {
    pub label: String,
    pub frac: f32,
    pub numbers: String,
    pub detail: String,
    pub paused: bool,
}

/// Every running job (scans, stitches), oldest first.
pub fn job_rows(app: &App) -> Vec<JobRow> {
    let sels = &app.proj.sample().selections;
    let name = |id: u32| sels.iter().find(|s| s.id == id).map(|s| s.name.clone()).unwrap_or_else(|| "?".into());
    let mut out = vec![];
    for j in &app.jobs {
        let j = j.lock().unwrap();
        let t = j.stitch_at.map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0);
        match &j.phase {
            crate::scan::Phase::Scanning => {
                let left = (j.total - j.done) as f64 * app.sec_per_frame;
                // MStitch's latest word (passes, reshoots, quality) beside the progress
                let live = j.log.last().map(|l| format!("; {}", l.chars().take(90).collect::<String>())).unwrap_or_default();
                out.push(JobRow {
                    label: format!("{} scan {}", j.mode.label(), name(j.selection)),
                    frac: j.done as f32 / j.total.max(1) as f32,
                    numbers: format!("{}/{}  {}  + stitch ~{}", j.done, j.total, mmss(left), mmss(j.total as f64 * app.stitch_per_frame)),
                    detail: format!("{:.2} s/frame{live}", app.sec_per_frame),
                    paused: j.pause,
                });
            }
            crate::scan::Phase::Stitching if j.summary_at.is_some() => {
                out.push(JobRow { label: format!("stitch {}", name(j.selection)), frac: 1.0, numbers: "done".into(), detail: "waiting for you: confirm or decline in MStitch's Summary window (it may be behind this one)".into(), paused: false });
            }
            crate::scan::Phase::Stitching => {
                let label = format!("stitch {}", name(j.selection));
                let expect = (j.done.max(1) as f64 * app.stitch_per_frame).max(1.0);
                let last = j.log.last().cloned().unwrap_or_default();
                // the time left, from the stitches before (per frame); a first stitch has only a guess
                let left = if t < expect { format!("~{} left", mmss(expect - t)) } else { "longer than usual".into() };
                let sure = if app.stitch_learned { "" } else { " (first stitch: rough guess)" };
                out.push(JobRow { label, frac: (t / expect).min(0.95) as f32, numbers: format!("{}  {left}", mmss(t)), detail: format!("expected ~{}{sure}; MStitch: {}", mmss(expect), last.chars().take(80).collect::<String>()), paused: false });
            }
            _ => {}
        }
    }
    // maps being read from disk (after a stitch, or opening a project): how far, and the time left
    for (dir, done, total, since) in crate::scan::LOADING.lock().unwrap().iter() {
        let t = since.elapsed().as_secs_f64();
        let left = if *done > 0 { format!("~{} left", mmss(t / *done as f64 * (*total - *done) as f64)) } else { "...".into() };
        let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        out.push(JobRow { label: format!("loading map {name}"), frac: *done as f32 / (*total).max(1) as f32, numbers: format!("{done}/{total} tiles  {left}"), detail: format!("reading the stitched map from disk, {}", mmss(t)), paused: false });
    }
    out
}

/// A tag as a small coloured chip: filled when the selection carries it.
#[allow(dead_code)]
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
        ui.heading("Selections");
        if app.proj.sample().selections.is_empty() {
            ui.label(RichText::new("Select tool (S): click two corners on the map.").weak());
        }
        let mut action: Option<(usize, &str)> = None;
        let mut card_drop: Option<(usize, usize)> = None;
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            let n = app.proj.sample().selections.len();
            for k in 0..n {
                let sid = app.proj.sample().selections[k].id;
                // a card out of sight is not built, only its room kept (a hundred cards cost as much as a dozen)
                if let Some(h) = app.card_h.get(&sid).copied() {
                    let r = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), h));
                    if !ui.is_rect_visible(r) {
                        ui.allocate_space(egui::vec2(ui.available_width(), h));
                        ui.add_space(6.0);
                        continue;
                    }
                }
                let busy = app.jobs.iter().any(|j| j.lock().unwrap().selection == sid) || app.queue.iter().any(|t| t.selection == sid);
                let sel_now = app.proj.sample().selections[k].clone();
                let nq = app.frames_for(&sel_now, Mode::Quick);
                let nh = app.frames_for(&sel_now, Mode::Quality);
                let objectives: Vec<String> = app.proj.objectives.iter().map(|o| o.objective.clone()).collect();
                let nudging = app.nudging;
                let tags = app.proj.tags.clone();
                let focused = app.focus == Some(app.proj.sample().selections[k].id);
                let mut changed = false;
                let accept = app.proj.scan.accept_um;
                let frame = egui::Frame::group(ui.style()).fill(if focused { Color32::from_gray(48) } else { Color32::TRANSPARENT });
                let shown = frame.show(ui, |ui| {
                    // every card as wide as the panel
                    ui.set_min_width(ui.available_width());
                    let s = &mut app.proj.sample_mut().selections[k];
                    // name on the left; on the right, in the corner: what it is, and whether it is exported
                    ui.horizontal(|ui| {
                        // the grip: drag the card up or down (higher: drawn over the others)
                        ui.dnd_drag_source(ui.make_persistent_id(("selrow", sid)), k, |ui| {
                            let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 22.0), egui::Sense::hover());
                            crate::icons::paint(ui, crate::icons::Icon::Grip, r, Color32::GRAY);
                        })
                        .response
                        .on_hover_cursor(egui::CursorIcon::Grab)
                        .on_hover_text("drag up or down: higher in the list is drawn over the others");
                        let mut c = s.color;
                        if ui.color_edit_button_srgb(&mut c).changed() {
                            s.color = c;
                            changed = true;
                        }
                        changed |= ui.add(egui::TextEdit::singleline(&mut s.name).desired_width(96.0)).changed();
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.checkbox(&mut s.visible, "").on_hover_text("shown, and placed together with the other shown maps; off: hidden and left out of placing (export: its own list in Export)").changed() {
                                changed = true;
                            }
                            let now = s.tags.first().cloned();
                            let known = now.as_ref().and_then(|n| tags.iter().find(|t| &t.name == n)).cloned();
                            let label = match (&known, &now) {
                                (Some(t), _) => RichText::new(&t.name).size(11.0).color(Color32::BLACK),
                                (None, Some(n)) => RichText::new(n).size(11.0),
                                _ => RichText::new("Mark entity").size(11.0),
                            };
                            let mut btn = egui::Button::new(label).corner_radius(8.0).min_size(egui::vec2(0.0, 18.0));
                            if let Some(t) = &known {
                                btn = btn.fill(Color32::from_rgb(t.color[0], t.color[1], t.color[2]));
                            }
                            egui::containers::menu::MenuButton::from_button(btn).ui(ui, |ui| {
                                // one column, centred, all the same width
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
                                        if ui.add(egui::Button::new("x  not marked").min_size(egui::vec2(w, 22.0))).clicked() {
                                            s.tags.clear();
                                            changed = true;
                                            ui.close();
                                        }
                                    }
                                });
                            }).0.on_hover_text("what lies in this selection (Crystal, Cross, Dirt...): pick, or take the mark off");
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Opacity").size(11.0));
                        changed |= ui.add(egui::Slider::new(&mut s.opacity, 0.0..=1.0).show_value(true)).on_hover_text("on the map only (0: hidden); exported whole").changed();
                    });
                    let c = s.rect.center();
                    let z = s.rect.size();
                    ui.label(RichText::new(format!("centre {:.1}, {:.1} um   {:.0} x {:.0} um", c[0], c[1], z[0], z[1])).monospace().size(11.0));
                    if let Some(first) = s.comment.lines().map(|l| l.trim().trim_start_matches('#').trim()).find(|l| !l.is_empty()) {
                        ui.label(RichText::new(first).size(11.5).italics().color(Color32::from_rgb(210, 205, 160)));
                    }
                    // the last scans; one without a map says why (the whole reason on hover)
                    for sc in s.scans.iter().rev().take(1) {
                        let head = format!("{} {} ({} frames)", sc.mode.label(), sc.when, sc.n_frames);
                        if sc.map.is_some() {
                            ui.label(RichText::new(head).size(11.0).weak());
                        } else {
                            let why = if sc.note.is_empty() { "not stitched".to_string() } else { sc.note.clone() };
                            ui.add(egui::Label::new(RichText::new(format!("{head}, no map")).size(11.0).weak()).truncate())
                                .on_hover_text(format!("{why}\n\nscan again, or Stitch again under the pencil. A selection of one frame can not be stitched: make it a little bigger"));
                        }
                    }
                    {
                        let c = s.rect.center();
                        let d = s.fix.map(|f| f.apply(c)).unwrap_or(c);
                        let how = if s.manual { "placed by hand" } else if s.aligned { "aligned" } else { "" };
                        if !how.is_empty() && s.best_scan().is_some() {
                            ui.label(RichText::new(format!("{how}: {:+.2}, {:+.2} um", d[0] - c[0], d[1] - c[1])).size(11.0).color(if s.manual { Color32::from_rgb(230, 190, 90) } else { Color32::from_rgb(120, 200, 140) }));
                        }
                    }
                    // placed on the drawing by MStitch: how true (held-out crosses), against what the work needs
                    if let Some((_, q)) = s.best_scan().and_then(|sc| sc.map.as_ref()).and_then(|m| app.map_drawing.get(m)) {
                        let med = q["bundle_loo_median_um"].as_f64();
                        let worst = q["bundle_loo_max_um"].as_f64();
                        let n = q["bundle_crosses"].as_u64().unwrap_or(0);
                        let prov = q["bundle_numbering"].as_str() == Some("provisional");
                        let lim = accept;
                        let (txt, col) = match (med, worst) {
                            (Some(m), Some(w)) => (format!("drawing: {n} crosses, held out {m:.3} um, worst {w:.3}{}", if prov { " (numbers provisional)" } else { "" }),
                                                   if w <= lim { Color32::from_rgb(120, 200, 140) } else { Color32::from_rgb(235, 90, 80) }),
                            _ => (format!("drawing: {n} crosses, too few to check{}", if prov { " (numbers provisional)" } else { "" }), Color32::from_rgb(240, 170, 60)),
                        };
                        ui.label(RichText::new(txt).size(11.0).color(col)).on_hover_text(format!(
                            "MStitch found and named the drawing's crosses on the frames and solved every frame in the drawing's coordinates.\n\
                             Held out: each cross left out in turn, the rest solved again, and the left-out cross predicted from its frames: how far a point of this map can be from where the drawing has it.\n\
                             Red: worse than {lim} um (Settings: accept).{}",
                            if prov { "\nNumbers provisional: the sample's lattice was not known when it was stitched (the distances are the drawing's, which cross is which is not); with a lattice, Stitch again." } else { "" }));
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
                        let _ = nq;
                        ui.label(RichText::new(format!("{nh} frames")).size(11.0).color(col(nh, crate::scan::QUALITY_MAX)))
                            .on_hover_text(format!("frames of a quality scan (at most {})", crate::scan::QUALITY_MAX));
                    });
                    ui.add_space(2.0);
                    // two plain rows (a row that wraps changes the card's height as the panel is dragged or
                    // scrolled, and the list jumps), in the order they are used: scan; look, adjust, note
                    let _ = busy;
                    let why = |n: usize, max: usize| format!("{n} frames, at most {max}: make the selection smaller or use a weaker objective");
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if ui.add_enabled(nh <= crate::scan::QUALITY_MAX, egui::Button::new(RichText::new("Scan").strong()).min_size(egui::vec2(ui.available_width(), 30.0))).on_hover_text("MStitch checks every calibration of the objective first (refused if any is missing or stale), then scans in passes until the stitch is stable and meets its limits, or says it failed").on_disabled_hover_text(why(nh, crate::scan::QUALITY_MAX)).clicked() {
                            action = Some((k, "scan"));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if ui.button("View").on_hover_text("the stage goes to its centre: the camera views it").clicked() {
                            action = Some((k, "go"));
                        }
                        if ui.button("Show").on_hover_text("the map view goes to it, fitted to the window (the stage stays)").clicked() {
                            action = Some((k, "show"));
                        }
                        let moving = nudging == Some(s.id);
                        if ui.add(egui::Button::new("Move").selected(moving)).on_hover_text("fine adjustment by hand: drag the map with the left button, or the arrows (1 px, Shift 10 px); Enter: done. It then stays where you put it").clicked() {
                            action = Some((k, "nudge"));
                        }
                        if crate::icons::button(ui, crate::icons::Icon::Note, "", Color32::from_rgb(220, 210, 150)).on_hover_text("notes on this area (into the lab journal)").clicked() {
                            action = Some((k, "notes"));
                        }
                        if crate::icons::button(ui, crate::icons::Icon::Pencil, "", Color32::LIGHT_GRAY).on_hover_text("its maps (pick the one shown), placement (Align again, As stitched), Stitch again, order").clicked() {
                            action = Some((k, "scans"));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::icons::button(ui, crate::icons::Icon::Bin, "", Color32::from_rgb(220, 110, 100)).on_hover_text("delete this selection (its scans stay in the project folder)").clicked() {
                                action = Some((k, "delete"));
                            }
                        });
                    });
                });
                app.card_h.insert(sid, shown.response.rect.height());
                let r = shown.response.interact(egui::Sense::hover());
                if let Some(from) = r.dnd_hover_payload::<usize>() {
                    // where it would go: a line above or below this card
                    let below = ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| p.y > r.rect.center().y);
                    if *from != k {
                        let y = if below { r.rect.bottom() + 3.0 } else { r.rect.top() - 3.0 };
                        ui.painter().hline(r.rect.x_range(), y, egui::Stroke::new(2.0, Color32::from_rgb(90, 160, 255)));
                    }
                }
                if let Some(from) = r.dnd_release_payload::<usize>() {
                    let below = ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| p.y > r.rect.center().y);
                    card_drop = Some((*from, if below { k + 1 } else { k }));
                }
                ui.add_space(6.0);
                if changed {
                    app.changed();
                }
            }
        });
        if let Some((from, to)) = card_drop {
            let v = &mut app.proj.sample_mut().selections;
            if from < v.len() && from != to && from + 1 != to {
                let s = v.remove(from);
                let to = if to > from { to - 1 } else { to };
                v.insert(to.min(v.len()), s);
                app.changed();
            }
        }
        if let Some((k, what)) = action {
            let id = app.proj.sample().selections[k].id;
            let rect = app.proj.sample().selections[k].rect;
            match what {
                "scan" => app.request_scan(id),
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
                        app.tool = Tool::Explore;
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
                    // to it, and as large as the window takes it
                    app.center = rect.center();
                    app.zoom_to = Some(rect);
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
        ui.label(RichText::new("Click a cross on a map, type its numbers X Y (as written by it on the sample), Enter. Two on one map give the lattice. One or two on another map put that map in its place.").weak().size(11.5));
        // the sample's lithography crosses: chosen once, at the start
        {
            let designs = crate::project::Design::builtins();
            let now = app.proj.sample().design.clone();
            let signed = app.proj.sample().crosses.iter().any(|c| c.label.is_some());
            ui.horizontal(|ui| {
                ui.label("Crosses:");
                // the short name (without the drawing file's name in brackets)
                let short = |n: &str| n.split(" (").next().unwrap_or(n).to_string();
                let text = now.as_ref().map(|d| short(&d.name)).unwrap_or_else(|| "not chosen".into());
                let mut pick: Option<Option<crate::project::Design>> = None;
                egui::ComboBox::from_id_salt("design").width(190.0).selected_text(RichText::new(text).color(if now.is_none() { Color32::from_rgb(250, 200, 80) } else { Color32::LIGHT_GRAY })).show_ui(ui, |ui| {
                    for d in &designs {
                        if ui.selectable_label(now.as_ref() == Some(d), short(&d.name)).clicked() {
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
        let focus_cross = app.cross_focus;
        let mut focused_one = false;
        let mut focus_tries = 0u8;
        let sel_names: Vec<(u32, String)> = app.proj.sample().selections.iter().map(|x| (x.id, x.name.clone())).collect();
        let edits = &mut app.label_edits;
        let s = app.proj.samples.get_mut(app.proj.active).unwrap();
        let design_n = s.design.as_ref().map(|d| (d.n[0], d.n[1]));
        let active: Vec<bool> = s.crosses.iter().map(|c| s.cross_active(c)).collect();
        for (k, c) in s.crosses.iter_mut().enumerate() {
            // crosses of a stitch not shown now wait with that stitch
            if !active[k] {
                continue;
            }
            ui.horizontal(|ui| {
                // fixed widths: the rows line up whatever the numbers' digits
                ui.add_sized([28.0, 20.0], egui::Label::new(RichText::new(format!("{}.", k + 1)).monospace()));
                // numbers from 1, up to the drawing's last cross
                let (nx, ny) = design_n.unwrap_or((9999, 9999));
                match c.label.as_mut() {
                    Some(l) => {
                        ui.label("X");
                        changed |= ui.add_sized([44.0, 20.0], egui::DragValue::new(&mut l[0]).speed(0.1).range(1..=nx)).changed();
                        ui.label("Y");
                        changed |= ui.add_sized([44.0, 20.0], egui::DragValue::new(&mut l[1]).speed(0.1).range(1..=ny)).changed();
                    }
                    None => {
                        // not signed yet: both numbers in one field ("34 22", "34,22"), Enter signs; the field of
                        // a cross just clicked has the keyboard already
                        let buf = edits.entry(k).or_insert_with(|| (String::new(), String::new()));
                        let r = ui.add(egui::TextEdit::singleline(&mut buf.0).desired_width(80.0).hint_text("X Y, Enter"));
                        if focus_cross == Some(k) {
                            // asked for until it has it (a field new this frame does not always keep the first ask)
                            if r.has_focus() {
                                focused_one = true;
                            } else {
                                r.request_focus();
                                focus_tries += 1;
                            }
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            let nums: Vec<i32> = buf.0.split(|c: char| !c.is_ascii_digit()).filter(|t| !t.is_empty()).filter_map(|t| t.parse().ok()).collect();
                            match nums[..] {
                                [x, y] if x >= 1 && y >= 1 && x <= nx && y <= ny => {
                                    c.label = Some([x, y]);
                                    edits.remove(&k);
                                    changed = true;
                                }
                                _ => bad = true,
                            }
                        }
                    }
                }
                if let Some(id) = c.sel {
                    if let Some(n) = sel_names.iter().find(|x| x.0 == id) {
                        ui.add_sized([64.0, 20.0], egui::Label::new(RichText::new(&n.1).weak().size(10.5)).truncate()).on_hover_text("the map it was marked on: it goes with that map");
                    }
                }
                if crate::icons::button(ui, crate::icons::Icon::Close, "", Color32::GRAY).on_hover_text(format!("delete this cross (at {:.2}, {:.2} um)", c.at[0], c.at[1])).clicked() {
                    remove = Some(k);
                }
            });
        }
        app.cross_focus_n = app.cross_focus_n.saturating_add(focus_tries);
        if focused_one || app.cross_focus_n > 20 || focus_cross.is_some_and(|k| k >= s.crosses.len()) {
            app.cross_focus = None;
            app.cross_focus_n = 0;
        }
        if let Some(k) = remove {
            s.crosses.remove(k);
            edits.clear();
            changed = true;
        }
        let fit = if changed { Some(s.refit()) } else { None };
        let lattice_now = if changed { s.lattice.as_ref().map(|l| (s.crosses.iter().filter(|c| c.label.is_some()).count(), l.rms_um)) } else { None };
        if bad {
            app.message = "two whole numbers, X then Y, from 1 to the drawing's last cross: e.g. 34 22, then Enter".into();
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
        if let Some(t) = &app.align_stats {
            ui.label(RichText::new(format!("maps together: {t}")).size(11.0).weak());
        }
        if let (true, Some((t, ok))) = (app.proj.sample().lattice.is_some(), app.lattice_check.clone()) {
            ui.label(RichText::new(t).size(11.0).color(if ok { Color32::from_rgb(120, 200, 140) } else { Color32::from_rgb(240, 170, 60) }));
        }
        if app.proj.sample().lattice.is_some() {
            ui.separator();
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
            ui.label(RichText::new("Each map is placed once, by itself: by its own crosses, else onto the map it overlaps most. A map moved by hand stays. The pencil on a card: Align again, As stitched.").weak().size(11.5));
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
            changed |= ui.add(egui::Slider::new(&mut app.proj.scan.overlap_quality, 0.15..=0.6)).on_hover_text("of neighbouring frames in a scan").changed();
            ui.end_row();
            ui.label("Smooth seams");
            changed |= ui.checkbox(&mut app.proj.scan.blend_seams, "").on_hover_text("soft seams and one brightness factor per frame: brightness only, no pixel moves -- the map's geometry (and the lithography) is the same").changed();
            ui.end_row();
            ui.label("Crop to a rectangle");
            changed |= ui.checkbox(&mut app.proj.scan.crop_rect, "").on_hover_text("the map cut to the largest rectangle covered by frames: no stepped edges").changed();
            ui.end_row();
            ui.label("Frames averaged");
            changed |= ui.add(egui::Slider::new(&mut app.proj.scan.average_frames, 1..=16)).on_hover_text("at every place, the noise down by the square root: the faint texture of bare substrate starts to match. Each one more exposure").changed();
            ui.end_row();
            ui.label("Accept, um");
            changed |= ui.add(egui::DragValue::new(&mut app.proj.scan.accept_um).speed(0.01).range(0.01..=5.0)).on_hover_text("a map on the drawing is red on its card when a held-out cross is further than this from the drawing").changed();
            ui.end_row();
            ui.label("Quality rounds");
            changed |= ui.add(egui::Slider::new(&mut app.proj.scan.quality_rounds, 1..=9)).on_hover_text("each scanned and stitched anew, differently (shifted grid, overlap, order); the best is kept. Draft: 1").changed();
            ui.end_row();
            ui.label("Autofocus");
            ui.horizontal(|ui| {
                let ob = app.proj.optics().objective.clone();
                let pts = app.proj.sample().focus_marks.get(&ob).map(|m| m.len()).unwrap_or(0);
                if pts > 0 {
                    ui.label(RichText::new(format!("off for {ob}: {pts} focus point(s) set, z comes from them")).color(Color32::from_rgb(120, 220, 255)).size(11.5)).on_hover_text("the Points tool: remove the points of this objective to have the autofocus back");
                }
                let word = if app.proj.scan.autofocus { "on" } else { "off" };
                changed |= ui.checkbox(&mut app.proj.scan.autofocus, word).on_hover_text("off: every frame at the z the scan began at (or the z of the Points)").changed();
                ui.add_enabled_ui(app.proj.scan.autofocus, |ui| {
                    for m in crate::focus::Mode::ALL {
                        changed |= ui.selectable_value(&mut app.proj.scan.focus_mode, m, m.name()).on_hover_text(m.help()).changed();
                    }
                });
            });
            ui.end_row();
            ui.label(RichText::new("Stitch limits").strong()).on_hover_text("MStitch's checks of a stitch: beyond any of them the stitch is declined (or passed again); kept in the project");
            ui.horizontal(|ui| {
                if !app.proj.scan.stitch_limits.is_empty() && ui.small_button("all to defaults").clicked() {
                    app.proj.scan.stitch_limits.clear();
                    changed = true;
                }
            });
            ui.end_row();
            for (k, label, def, lo, hi, step, dec, help) in crate::project::STITCH_LIMITS {
                let set = app.proj.scan.stitch_limits.contains_key(k);
                ui.label(if set { RichText::new(label).color(Color32::from_rgb(250, 210, 120)) } else { RichText::new(label) }).on_hover_text(help);
                ui.horizontal(|ui| {
                    let mut v = app.proj.scan.stitch_limits.get(k).copied().unwrap_or(def);
                    if ui.add(egui::DragValue::new(&mut v).speed(step).range(lo..=hi).fixed_decimals(dec)).on_hover_text(format!("{help}; default {def}")).changed() {
                        if (v - def).abs() < step * 0.5 {
                            app.proj.scan.stitch_limits.remove(k);
                        } else {
                            app.proj.scan.stitch_limits.insert(k.to_string(), v);
                        }
                        changed = true;
                    }
                    if set && ui.small_button(format!("{def}")).on_hover_text("back to the default").clicked() {
                        app.proj.scan.stitch_limits.remove(k);
                        changed = true;
                    }
                });
                ui.end_row();
            }
            ui.label("Focus metric");
            ui.horizontal(|ui| {
                for m in crate::focus::Metric::ALL {
                    changed |= ui.selectable_value(&mut app.proj.scan.focus_metric, m, m.name()).on_hover_text(m.help()).changed();
                }
            });
            ui.end_row();
            let ob = app.proj.optics().objective.clone();
            ui.label(format!("hifrac cut ({ob}), cycles/px"));
            ui.horizontal(|ui| {
                let mut k = app.proj.scan.k_cut(&ob);
                if ui.add(egui::DragValue::new(&mut k).speed(0.002).range(0.02..=0.45).fixed_decimals(3)).on_hover_text("spectrum above this (cycles per pixel of the 2x2-binned frame) counts as sharp; kept for each objective. Lower for objectives whose detail is coarse in pixels").changed() {
                    app.proj.scan.hifrac_k.insert(ob.clone(), k);
                    changed = true;
                }
                if ui.small_button("0.15").on_hover_text("back to the default").clicked() {
                    app.proj.scan.hifrac_k.remove(&ob);
                    changed = true;
                }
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
            ui.label("Export opacity, %");
            let mut op = 100 - app.proj.scan.export_transparency.min(90);
            if ui.add(egui::Slider::new(&mut op, 10..=100)).on_hover_text("how opaque each selection's layer is in AutoCAD (100: solid; its layer transparency is 100 minus this, changeable there)").changed() {
                app.proj.scan.export_transparency = 100 - op;
                changed = true;
            }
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
            ui.label("Focus: look again when");
            ui.horizontal(|ui| {
                changed |= ui.add(egui::Slider::new(&mut app.proj.scan.focus_drop, 0.3..=0.98)).on_hover_text("a frame less sharp than this part of the last sharp ones is swept for focus").changed();
                ui.label("of the last sharp");
            });
            ui.end_row();
            ui.label("Focus: range, +- um");
            changed |= ui.add(egui::Slider::new(&mut app.proj.scan.focus_max_um, 2.0..=300.0).logarithmic(true)).on_hover_text("how far up and down from the expected z a sweep may go; wider if focus is lost, narrower if it runs away to dust").changed();
            ui.end_row();
            ui.label("Focus: coarse step, um");
            ui.horizontal(|ui| {
                let dof = crate::focus::dof_um(&app.proj.optics().objective);
                changed |= ui.add(egui::Slider::new(&mut app.proj.scan.focus_coarse_um, 0.0..=50.0).logarithmic(true).smallest_positive(0.05)).on_hover_text("the wide sweep's step; 0: twice the depth of field. Too big: steps over the focus; too small: slow").changed();
                ui.label(RichText::new(if app.proj.scan.focus_coarse_um > 0.0 { String::new() } else { format!("auto: {:.2}", 2.0 * dof) }).weak().size(11.0));
            });
            ui.end_row();
            ui.label("Focus: fine step, um");
            ui.horizontal(|ui| {
                let dof = crate::focus::dof_um(&app.proj.optics().objective);
                changed |= ui.add(egui::Slider::new(&mut app.proj.scan.focus_fine_um, 0.0..=20.0).logarithmic(true).smallest_positive(0.02)).on_hover_text("the fine sweep's step round the best; 0: half the depth of field. Not below the z motor's own step").changed();
                ui.label(RichText::new(if app.proj.scan.focus_fine_um > 0.0 { String::new() } else { format!("auto: {:.2}", dof / 2.0) }).weak().size(11.0));
            });
            ui.end_row();
            ui.label("Focus: follow every");
            ui.horizontal(|ui| {
                changed |= ui.add(egui::Slider::new(&mut app.proj.scan.focus_every, 1..=20)).on_hover_text("Precise: a small sweep every this many frames (1: every frame, slowest and surest)").changed();
                ui.label("frames");
            });
            ui.end_row();
            ui.label("Sharpness gate");
            ui.horizontal(|ui| {
                changed |= ui.add(egui::Slider::new(&mut app.proj.scan.focus_gate, 0.0..=1.0)).on_hover_text("the frame kept must be this part of the sharpest frame seen at its place, else it is taken again; 0: no gate").changed();
                ui.label("tries");
                changed |= ui.add(egui::Slider::new(&mut app.proj.scan.focus_retries, 0..=5)).changed();
            });
            ui.end_row();
            ui.label("Focus out of range");
            changed |= ui.checkbox(&mut app.proj.scan.focus_ask, "pause the scan and ask").on_hover_text("the sharpest frame was at the very edge of the range: the surface may lie beyond. The scan waits for you to focus by hand and press Play").changed();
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
            if let Some((k, n)) = app.align_progress {
                ui.separator();
                ui.spinner();
                ui.label(RichText::new(format!("placing maps: overlap {k} of {n}")).color(Color32::from_rgb(240, 200, 90)));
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
            // the last two jobs only, as bars with numbers (what and how it goes: on the bar's hover; all of them
            // in the queue window, the details in the log)
            let rows = job_rows(app);
            let more = rows.len().saturating_sub(2);
            if more > 0 && ui.small_button(format!("+{more}")).on_hover_text("all running jobs: the queue window").clicked() {
                app.queue_open = true;
            }
            for r in rows.iter().skip(more) {
                let resp = ui.scope(|ui| blocks(ui, r.frac, 90.0, &r.numbers)).response;
                resp.on_hover_text(format!("{}\n{}", r.label, r.detail));
            }
            if !rows.is_empty() {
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
                // compact: Q with the number waiting (and running), the rest on hover and in the window
                let left = app.time_left();
                let hover = if left > 0.0 { format!("{label}\nall done in ~{}", mmss(left)) } else { label };
                if ui.button(format!("Q {}", app.queue.len())).on_hover_text(hover).clicked() {
                    app.queue_open = !app.queue_open;
                }
                if left > 0.0 {
                    ui.label(RichText::new(mmss(left)).monospace());
                }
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
        ui.label(RichText::new("Drag a row by its handle to change the order. Scans with the objective on the microscope go first; for the next objective the queue stops and asks for it. Kept with the project: nothing is lost if the program is closed.").weak().size(11.5));
        ui.separator();
        // running now: the scan and every stitch, each with its bar
        let rows = job_rows(app);
        if !rows.is_empty() {
            ui.label(RichText::new("Running").strong());
            egui::Grid::new("running").num_columns(3).spacing([10.0, 4.0]).show(ui, |ui| {
                for r in &rows {
                    ui.horizontal(|ui| {
                        let (rc, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                        crate::icons::paint(ui, if r.paused { crate::icons::Icon::Pause } else { crate::icons::Icon::Play }, rc, Color32::from_rgb(90, 210, 120));
                        ui.label(RichText::new(&r.label).strong());
                    });
                    blocks(ui, r.frac, 160.0, &r.numbers);
                    ui.label(RichText::new(&r.detail).weak().size(11.5));
                    ui.end_row();
                }
            });
            ui.separator();
            ui.label(RichText::new("Waiting").strong());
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
                    Some((_, r, of)) => format!("{} {name}, round {r}/{of}", t.mode.label()),
                    None => format!("{} {name}", t.mode.label()),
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
            ui.label(RichText::new("Nothing waiting. Draft scan / Quality scan on a selection puts it here.").weak());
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
            // only the operator's own touch is an edit: the slider re-rounding the camera's value (49.987 ->
            // 49.99) changed it by itself on every frame, and each such change was sent: the exposure spam
            let touched = |r: &egui::Response| r.dragged() || r.drag_stopped() || r.has_focus() || r.lost_focus() || r.clicked();
            if (re.changed() && touched(&re)) || (rg.changed() && touched(&rg)) {
                app.cam_edit = Some((e, g));
            }
            let done = |r: &egui::Response| r.drag_stopped() || r.lost_focus() || r.clicked();
            if let Some((e, g)) = app.cam_edit {
                if done(&re) || done(&rg) {
                    let sent = app.cam_sent.unwrap_or([f64::NAN, f64::NAN]);
                    if done(&re) && !((e / sent[0] - 1.0).abs() < 0.002) {
                        app.link.send(json!({"cmd": "exposure", "ms": e}));
                    } else if done(&rg) && g.round() != sent[1] {
                        app.link.send(json!({"cmd": "gain", "value": g.round() as i64}));
                    }
                    // remembered for this objective: put on again later, it comes back by itself
                    app.proj.optics_mut().camera = Some([e, g.round()]);
                    app.cam_sent = Some([e, g.round()]);
                    app.auto_exposure = false;
                    app.cam_edit = None;
                    app.changed();
                }
            }
            if ui.checkbox(&mut app.auto_exposure, "auto").on_hover_text("the camera sets the exposure itself (not while scanning)").changed() {
                app.link.send(json!({"cmd": "auto_exposure", "on": app.auto_exposure}));
            }
            let running = app.ae_once.is_some();
            if ui.add(egui::Button::new(if running { "Auto once..." } else { "Auto once" }).selected(running)).on_hover_text("MControl's own: the exposure set once, so the brightest 0.5 % of the view sits at 80 % of the range (nothing saturated); then it stays put. Use it before a scan, on a typical place").clicked() {
                app.ae_once = if running { None } else { Some(crate::AeOnce::default()) };
                app.auto_exposure = false;
                app.link.send(json!({"cmd": "auto_exposure", "on": false}));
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
                    all.push((m.clone(), s.id, format!("{t}  {} / {} - {}{round}", smp.name, s.name, sc.mode.label())));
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
    egui::Window::new("Go to").open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let field = |ui: &mut egui::Ui, v: &mut f64, dec: usize| ui.add_sized([110.0, 22.0], egui::DragValue::new(v).speed(if dec > 1 { 0.1 } else { 1.0 }).fixed_decimals(dec).suffix(" um"));
        egui::Grid::new("goto_grid").num_columns(2).spacing([12.0, 8.0]).min_col_width(40.0).show(ui, |ui| {
            ui.label("x");
            let r = field(ui, &mut app.goto_xyz[0], 1);
            go |= r.lost_focus() && enter;
            ui.end_row();
            ui.label("y");
            let r = field(ui, &mut app.goto_xyz[1], 1);
            go |= r.lost_focus() && enter;
            ui.end_row();
            ui.checkbox(&mut app.goto_z, "z").on_hover_text("ticked: z is set too; else z stays");
            ui.add_enabled_ui(app.goto_z, |ui| {
                let r = field(ui, &mut app.goto_xyz[2], 2);
                go |= r.lost_focus() && enter;
            });
            ui.end_row();
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let can = app.link.stage_pos().is_some();
            if ui.add_enabled(can, egui::Button::new(RichText::new("Go").strong()).min_size(egui::vec2(70.0, 26.0))).on_hover_text("Enter in a field does the same").clicked() {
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

/// One selection's seldom-needed things (the pencil on its card), in the middle of the screen: which of its
/// maps is shown and exported; its placement (again by Align, or as stitched); its frames stitched again.
pub fn scan_picker(app: &mut App, ctx: &egui::Context) {
    let Some(id) = app.scan_pick else { return };
    let Some(sel) = app.proj.sample().selections.iter().find(|s| s.id == id).cloned() else {
        app.scan_pick = None;
        return;
    };
    let mut open = true;
    let mut pick: Option<Option<String>> = None;
    let mut act: Option<&str> = None;
    let now = sel.best_scan().and_then(|b| b.map.clone());
    egui::Window::new(&sel.name).id(egui::Id::unique("scan_picker")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.set_min_width(360.0);
        ui.label(RichText::new("Map shown and exported").strong());
        if ui.selectable_label(sel.shown.is_none(), "The newest (by itself)").clicked() {
            pick = Some(None);
        }
        let with_map: Vec<_> = sel.scans.iter().rev().filter(|sc| sc.map.is_some()).collect();
        if with_map.is_empty() {
            ui.label(RichText::new("no stitched map yet").weak());
        }
        egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
            for sc in with_map {
                let m = sc.map.clone().unwrap();
                let round = sc.variant.as_ref().map(|v| format!(", round {} of {}", v.round, v.of)).unwrap_or_default();
                let text = format!("{} {}  ({} frames{round})", sc.mode.label(), sc.when, sc.n_frames);
                if ui.selectable_label(now.as_deref() == Some(m.as_str()) && sel.shown.is_some(), text).clicked() {
                    pick = Some(Some(m));
                }
            }
        });
        let failed = sel.scans.iter().filter(|sc| sc.map.is_none()).count();
        if failed > 0 {
            ui.label(RichText::new(format!("{failed} scan(s) without a map")).weak().size(11.0));
        }
        ui.separator();
        ui.label(RichText::new("Placement").strong());
        ui.label(RichText::new(if sel.manual { "placed by hand (Move): Align leaves it" } else if sel.aligned { "aligned" } else { "not placed yet" }).weak().size(11.0));
        ui.horizontal(|ui| {
            if ui.button("Align again").on_hover_text("placed anew: by its crosses, else onto the map it overlaps most").clicked() {
                act = Some("align");
            }
            if ui.button("As stitched").on_hover_text("every correction off: where the stage had it").clicked() {
                act = Some("reset");
            }
            if sel.scans.iter().any(|sc| !sc.frames.is_empty()) && ui.button("Stitch again").on_hover_text("its last scan's frames stitched once more (a newer MStitch); nothing is scanned").clicked() {
                act = Some("restitch");
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Drawn").strong());
            if ui.button("Above").on_hover_text("one up in the list: drawn over the next").clicked() {
                act = Some("up");
            }
            if ui.button("Below").clicked() {
                act = Some("down");
            }
        });
    });
    if let Some(p) = pick {
        if let Some(s) = app.proj.selection_mut(id) {
            if s.shown != p {
                s.shown = p;
                // another map: its own placement, placed anew
                s.fix = None;
                s.aligned = false;
                s.manual = false;
                app.auto_align = true;
            }
        }
        app.scan_pick = None;
        app.changed();
    }
    match act {
        Some("align") => {
            if let Some(s) = app.proj.selection_mut(id) {
                s.aligned = false;
                s.manual = false;
            }
            app.auto_align = true;
            app.scan_pick = None;
            app.changed();
        }
        Some("reset") => {
            if let Some(s) = app.proj.selection_mut(id) {
                s.fix = None;
                s.aligned = true;
                s.manual = true;
            }
            app.message = format!("{}: as stitched, and left so (Align again to place it)", sel.name);
            app.scan_pick = None;
            app.changed();
        }
        Some("restitch") => {
            app.restitch(id);
            app.scan_pick = None;
        }
        Some(w @ ("up" | "down")) => {
            let v = &mut app.proj.sample_mut().selections;
            if let Some(k) = v.iter().position(|x| x.id == id) {
                if w == "up" && k > 0 {
                    v.swap(k, k - 1);
                } else if w == "down" && k + 1 < v.len() {
                    v.swap(k, k + 1);
                }
            }
            app.changed();
        }
        _ => {}
    }
    if !open {
        app.scan_pick = None;
    }
}

/// Export: what goes out and how.
pub fn export_window(app: &mut App, ctx: &egui::Context) {
    if !app.export_open {
        return;
    }
    let mut open = true;
    let mut go = false;
    let mut changed = false;
    egui::Window::new("Export").open(&mut open).collapsible(false).resizable(false).default_width(380.0).default_pos([520.0, 70.0]).show(ctx, |ui| {
        ui.label(RichText::new("Selections").strong());
        let n = app.proj.sample().selections.len();
        if n == 0 {
            ui.label(RichText::new("no selections yet").weak());
        }
        egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
            for k in 0..n {
                let has = app.proj.sample().selections[k].best_scan().is_some();
                let s = &mut app.proj.sample_mut().selections[k];
                let shown = s.visible;
                ui.horizontal(|ui| {
                    let mut on = s.export && shown;
                    if ui.add_enabled(has && shown, egui::Checkbox::new(&mut on, &s.name)).on_disabled_hover_text(if has { "hidden on the map (its box in the card): not exported" } else { "no stitched map yet" }).changed() {
                        s.export = on;
                        changed = true;
                    }
                    if !has {
                        ui.label(RichText::new("no map").weak().size(11.0));
                    } else if !shown {
                        ui.label(RichText::new("hidden").weak().size(11.0));
                    } else if let Some(sc) = s.best_scan() {
                        // the map that goes out: the one on the map now (picked under the pencil, else the newest)
                        let round = sc.variant.as_ref().map(|v| format!(", round {}/{}", v.round, v.of)).unwrap_or_default();
                        ui.label(RichText::new(format!("{} {}{round}", sc.mode.label(), sc.when)).weak().size(11.0));
                    }
                });
            }
        });
        ui.horizontal(|ui| {
            if ui.small_button("All").clicked() {
                for s in app.proj.sample_mut().selections.iter_mut() {
                    s.export = s.best_scan().is_some() && s.visible;
                }
                changed = true;
            }
            if ui.small_button("None").clicked() {
                for s in app.proj.sample_mut().selections.iter_mut() {
                    s.export = false;
                }
                changed = true;
            }
        });
        ui.separator();
        egui::Grid::new("export_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            let sc = &mut app.proj.scan;
            ui.label("Picture quality");
            ui.horizontal(|ui| {
                for (k, name, tip) in [(1usize, "Full", "every pixel of the map"), (2, "Half", "half the resolution: a quarter of the size"), (4, "Quarter", "a quarter of the resolution: quick to open")] {
                    changed |= ui.selectable_value(&mut sc.export_scale, k, name).on_hover_text(tip).changed();
                }
            });
            ui.end_row();
            ui.label("Layer opacity, %");
            let mut op = 100 - sc.export_transparency.min(90);
            if ui.add(egui::Slider::new(&mut op, 10..=100)).on_hover_text("how opaque each selection's layer is in AutoCAD (100: solid; its layer transparency is 100 minus this, changeable there); the pictures themselves are whole").changed() {
                sc.export_transparency = 100 - op;
                changed = true;
            }
            ui.end_row();
            ui.label("Squares overlap, um");
            changed |= ui.add(egui::Slider::new(&mut sc.export_pad_um, 0.0..=200.0)).on_hover_text("each square's picture reaches this far past its crosses; 0: edge to edge").changed();
            ui.end_row();
            ui.label("Drawing");
            ui.horizontal(|ui| {
                changed |= ui.selectable_value(&mut sc.export_dwg, false, "DXF").changed();
                let oda = crate::export::oda_converter();
                let r = ui.add_enabled(oda.is_some() || sc.export_dwg, egui::Button::selectable(sc.export_dwg, "DWG"));
                let r = if oda.is_some() { r.on_hover_text("AutoCAD's own format, made from the DXF by the ODA File Converter (AutoCAD 2018 DWG)") } else { r.on_disabled_hover_text("needs the free ODA File Converter (opendesign.com, ODA File Converter for Windows): install it, and DWG becomes available") };
                if r.clicked() {
                    sc.export_dwg = true;
                    changed = true;
                }
            });
            ui.end_row();
            ui.label("Save as");
            ui.horizontal(|ui| {
                changed |= ui.selectable_value(&mut sc.export_zip, false, "Folder").changed();
                changed |= ui.selectable_value(&mut sc.export_zip, true, "Zip archive").on_hover_text("one .zip instead of the folder (to send)").changed();
            });
            ui.end_row();
            ui.label("Name");
            ui.horizontal(|ui| {
                changed |= ui.add(egui::TextEdit::singleline(&mut sc.export_name).desired_width(200.0).hint_text("sample_date-time (new each time)")).on_hover_text("the folder (or .zip) under export/; the same name again overwrites it, so old exports do not pile up").changed();
                if !sc.export_name.trim().is_empty() && ui.small_button("✕").on_hover_text("back to a new name each time").clicked() {
                    sc.export_name.clear();
                    changed = true;
                }
            });
            ui.end_row();
            ui.label("Lab journal");
            changed |= ui.checkbox(&mut sc.journal, "with it").on_hover_text("journal.pdf and journal.md beside the drawing").changed();
            ui.end_row();
        });
        ui.separator();
        let busy = app.export.as_ref().is_some_and(|e| e.lock().unwrap().result.is_none());
        let ticked = app.proj.sample().selections.iter().filter(|s| s.export && s.visible && s.best_scan().is_some()).count();
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy && ticked > 0 && app.proj.sample().lattice.is_some(), egui::Button::new(RichText::new("Export").strong()).min_size(egui::vec2(110.0, 30.0))).clicked() {
                go = true;
            }
            if app.proj.sample().lattice.is_none() {
                ui.label(RichText::new("needs the lattice: 2 signed crosses").color(Color32::from_rgb(240, 170, 60)).size(11.0));
            } else {
                ui.label(RichText::new(format!("{ticked} selection(s); maps are aligned first, by themselves")).weak().size(11.0));
            }
        });
    });
    if changed {
        app.changed();
    }
    if go {
        app.start_export();
        open = false;
    }
    app.export_open = open;
}


/// The last focus curve: every metric, scaled 0..1, the chosen one bold, its peak a vertical line.
pub fn focus_curve_window(app: &mut App, ctx: &egui::Context) {
    if !app.focus_curve_open {
        return;
    }
    let Some(c) = app.focus_curve.as_ref() else { return };
    let mut open = true;
    egui::Window::new("Focus curve").open(&mut open).default_size([560.0, 340.0]).show(ctx, |ui| {
        let j = crate::focus::Metric::ALL.iter().position(|m| *m == c.metric).unwrap_or(0);
        ui.label(match c.peak {
            Some(p) => format!("{}: peak z {:.2} um ({:+.2} from where Focus was pressed), {} frames, step {:.3} um", c.metric.name(), p, p - c.z0, c.z.len(), if c.z.len() > 1 { (c.z[1] - c.z[0]).abs() } else { 0.0 }),
            None => format!("{}: no peak inside +-50 um (the sharpest at the edge): focus by hand nearer and press Focus again", c.metric.name()),
        });
        let (resp, painter) = ui.allocate_painter(egui::vec2(ui.available_width().max(300.0), 260.0), egui::Sense::hover());
        let r = resp.rect.shrink2(egui::vec2(36.0, 18.0));
        painter.rect_stroke(r, 0.0, egui::Stroke::new(1.0, Color32::from_gray(80)), egui::StrokeKind::Inside);
        let (z0, z1) = (c.z.iter().cloned().fold(f64::MAX, f64::min), c.z.iter().cloned().fold(f64::MIN, f64::max));
        let sx = |z: f64| r.left() + ((z - z0) / (z1 - z0).max(1e-9)) as f32 * r.width();
        let colours = [Color32::from_rgb(120, 220, 120), Color32::from_rgb(120, 170, 255), Color32::from_rgb(240, 170, 90)];
        for (k, v) in c.v.iter().enumerate() {
            let (lo, hi) = (v.iter().cloned().fold(f64::MAX, f64::min), v.iter().cloned().fold(f64::MIN, f64::max));
            let pts: Vec<egui::Pos2> = c.z.iter().zip(v).map(|(z, y)| egui::pos2(sx(*z), r.bottom() - ((y - lo) / (hi - lo).max(1e-12)) as f32 * r.height())).collect();
            let w = if k == j { 2.5 } else { 1.0 };
            painter.add(egui::Shape::line(pts.clone(), egui::Stroke::new(w, colours[k % 3])));
            if k == j {
                for p in &pts {
                    painter.circle_filled(*p, 2.0, colours[k % 3]);
                }
            }
            painter.text(egui::pos2(r.right() - 4.0, r.top() + 4.0 + 14.0 * k as f32), egui::Align2::RIGHT_TOP, crate::focus::Metric::ALL[k].name(), egui::FontId::proportional(12.0), colours[k % 3]);
        }
        if let Some(p) = c.peak {
            painter.line_segment([egui::pos2(sx(p), r.top()), egui::pos2(sx(p), r.bottom())], egui::Stroke::new(1.5, Color32::from_rgb(255, 90, 90)));
        }
        painter.line_segment([egui::pos2(sx(c.z0), r.top()), egui::pos2(sx(c.z0), r.bottom())], egui::Stroke::new(1.0, Color32::from_gray(150)));
        for (z, a) in [(z0, egui::Align2::LEFT_TOP), (z1, egui::Align2::RIGHT_TOP)] {
            painter.text(egui::pos2(sx(z), r.bottom() + 2.0), a, format!("{:+.0} um", z - c.z0), egui::FontId::proportional(11.0), Color32::from_gray(170));
        }
        ui.label(RichText::new("grey line: where Focus was pressed; red: the peak (parabola through 5 smoothed points). Each curve scaled to its own 0..1").weak().size(11.0));
    });
    if !open {
        app.focus_curve_open = false;
    }
}
