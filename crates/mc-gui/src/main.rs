#![windows_subsystem = "windows"]
//! mc-operator: the operator's program on PC 2. A map of the stage with the live picture, a preview of where
//! the camera has been, selections, scans stitched by MStitch, the lattice of crosses, cutting and the DXF drawing.

mod align;
mod calib;
mod corner;
mod cross;
mod drawing;
mod export;
mod focus;
mod flat;
mod geom;
mod activity;
mod journal;
mod icons;
mod keys;
mod mstitch_setup;
mod litho;
mod link;
mod map;
mod overlay;
mod panels;
mod picture;
mod pixels;
mod project;
mod scan;
mod summary;
mod watch;

use eframe::egui;
use geom::P2;
use link::Link;
use picture::{Picture, Pyramid};
use project::Project;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Instant;

fn main() -> eframe::Result {
    // a crash leaves a note (what and where) in MControl/crash.log in the home folder, to send on
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_else(|_| ".".into());
        let dir = PathBuf::from(home).join("MControl");
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log")) {
            use std::io::Write;
            let _ = writeln!(f, "{} MControl {} thread {:?}: {info}\n{}", now_text(), env!("CARGO_PKG_VERSION"), std::thread::current().name(), std::backtrace::Backtrace::force_capture());
        }
        before(info);
    }));
    let opts = eframe::NativeOptions {
        viewport: {
            let v = egui::ViewportBuilder::default().with_inner_size([1500.0, 950.0]).with_title("MControl operator");
            match icon() {
                Some(i) => v.with_icon(std::sync::Arc::new(i)),
                None => v,
            }
        },
        // wgpu by default (DirectX 12 / Vulkan / Metal); MC_RENDERER=glow for old OpenGL-only machines
        renderer: if std::env::var("MC_RENDERER").as_deref() == Ok("glow") { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        ..Default::default()
    };
    eframe::run_native("MControl operator", opts, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// look around, move the stage (arrows, double click), pan and zoom the map
    Explore,
    /// two clicks: the corners of a new selection
    Select,
    /// clicks on crosses of a stitched map: the lattice
    Lattice,
    /// a click on something that should be grey: the white balance
    White,
    /// focus points by hand: Enter marks the stage's x, y, z for the objective on; a click on one removes it
    Focus,
}

/// A scan waiting in the queue.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Task {
    pub selection: u32,
    pub mode: project::Mode,
    pub objective: String,
    pub frames: usize,
    /// a round of a quality scan in several: (group, round, of)
    pub round: Option<(String, usize, usize)>,
}

/// What the notes editor is open on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoteTarget {
    Project,
    Sample,
    Selection(u32),
}

/// The objective a selection is scanned with.
fn state_obj(smp: &project::Sample, id: u32) -> String {
    smp.selections.iter().find(|s| s.id == id).map(|s| s.objective.clone()).unwrap_or_default()
}

/// A map read from disk: its place and size, its small copy (with its factor), and the whole of it if asked.
pub struct Loaded {
    raw: geom::Affine,
    size: (usize, usize),
    over: (Arc<Pyramid>, f64),
    full: Option<Arc<Pyramid>>,
    /// the whole map read at 1/div of its resolution (too large)
    div: usize,
    /// where its pixels are in the drawing (MStitch solved every frame on it) and how true it is
    drawing: Option<(geom::Affine, serde_json::Value)>,
}

/// MC_PROFILE=1: the time each part of a frame takes, printed every 300 frames (mean and worst, ms).
#[derive(Default)]
pub struct Prof {
    parts: Vec<(&'static str, f64, f64)>,
    frames: u32,
}

impl Prof {
    fn add(&mut self, name: &'static str, ms: f64) {
        match self.parts.iter_mut().find(|p| p.0 == name) {
            Some(p) => {
                p.1 += ms;
                p.2 = p.2.max(ms);
            }
            None => self.parts.push((name, ms, ms)),
        }
    }
    fn frame(&mut self) {
        self.frames += 1;
        if self.frames >= 300 {
            let t: Vec<String> = self.parts.iter().map(|p| format!("{} {:.2}/{:.1}", p.0, p.1 / self.frames as f64, p.2)).collect();
            eprintln!("PROF ms mean/worst: {}", t.join("  "));
            self.parts.clear();
            self.frames = 0;
        }
    }
}

pub struct ExportState {
    pub done: usize,
    pub total: usize,
    pub stage: String,
    pub result: Option<Result<PathBuf, String>>,
}

pub struct App {
    /// the room light in this session ("dark", "white", "yellow"), asked at every opening of a project (not
    /// saved): MStitch keeps dark, flat and exposure per room light and uses this session's ones
    pub ambient: Option<String>,
    /// Scan pressed: the lattice chooser (a selection waiting for it), the gate's answer, calibrations running
    pub lattice_ask: Option<u32>,
    pub gate_view: Option<(u32, Vec<scan::GateItem>)>,
    pub cal_runs: Vec<Arc<Mutex<scan::CalRun>>>,
    /// the MStitch calibration window (objective on the microscope now): its last status list
    pub mcal_open: bool,
    pub mcal_status: Option<(String, Result<Vec<scan::GateItem>, String>)>,
    pub link: Arc<Link>,
    pub proj: Project,
    pub dirty: bool,
    pub center: P2,
    pub scale: f64,
    pub flip_x: bool,
    pub flip_y: bool,
    pub swap: bool,
    /// the arrow keys: up/down and left/right exchanged, then reversed (both: turned 180 degrees)
    pub arrow_swap: bool,
    pub arrow_rev_x: bool,
    pub arrow_rev_y: bool,
    /// taught arrows: the stage direction (unit, um) of the right arrow and of the up arrow (left, down: the
    /// opposite), as the operator sees the stage; None: the arrows follow the screen
    pub arrow_dirs: Option<[[f64; 2]; 2]>,
    /// the picture turned on the screen by this many quarter turns (the operator's taste)
    pub view_rot: i32,
    pub controls_open: bool,
    /// the arrow teaching: which axis was just moved (and back), waiting for where it went
    pub teach: Option<usize>,
    /// what has been taught so far: the screen-like direction (as seen) of +x and of +y
    pub taught: [Option<[f64; 2]>; 2],
    pub tool: Tool,
    pub anchor: Option<P2>,
    pub focus: Option<u32>,
    /// stitched maps by folder
    pub maps: HashMap<String, Picture>,
    /// each map's placement as stitched (map pixel -> stage), before Align's correction
    pub map_raw: HashMap<String, geom::Affine>,
    /// maps MStitch placed on the drawing: map px -> drawing um, and its quality block
    pub map_drawing: HashMap<String, (geom::Affine, serde_json::Value)>,
    /// each map's size in pixels (from its manifest)
    pub map_size: HashMap<String, (usize, usize)>,
    /// each map's small copy and how many map pixels one of its pixels is: always in memory, drawn from afar
    pub overviews: HashMap<String, (Picture, f64)>,
    /// whole maps the screen needs now (set while drawing) and those Align needs
    pub want_full: std::collections::HashSet<String>,
    need: std::collections::HashSet<String>,
    map_used: HashMap<String, u64>,
    map_budget: f64,
    /// a map larger than this many pixels is shown at half, a quarter... of its resolution
    map_max_px: usize,
    pub map_div: HashMap<String, usize>,
    /// maps whose crosses were carried over from the selection's older map; selections Align could not place
    carried: std::collections::HashSet<String>,
    align_failed: std::collections::HashSet<u32>,
    /// the lattice checked against the base map: what was found, and whether it is good
    pub lattice_check: Option<(String, bool)>,
    /// the height each selection's card had when last drawn
    pub card_h: HashMap<u32, f32>,
    /// overlaps measured: (map@place | map@place) -> (shift, match, side um); one being measured
    edge_cache: HashMap<String, Option<(P2, f64, f64)>>,
    edge_job: Option<(String, Receiver<Option<(P2, f64, f64)>>)>,
    /// overlaps measured / to measure, while it runs; the last result's numbers
    pub align_progress: Option<(usize, usize)>,
    pub align_stats: Option<String>,
    /// the lattice's crosses found on maps: map|i,j -> where on it (stage, as stitched), None: looked, not found
    cross_cache: HashMap<String, (P2, Option<P2>)>,
    /// lattice numbers of the crosses the fit trusts (signed, or found and agreeing): found crosses are looked for
    /// near them first, the region growing pass by pass (a lattice off a little is off a lot ten crosses away)
    cross_trusted: std::collections::HashSet<[i32; 2]>,
    cross_job: Option<(String, Receiver<Vec<([i32; 2], P2, Option<P2>)>>)>,
    cross_pass: u32,
    /// every cross used, where it is now, how far from its lattice node, signed or found
    pub cross_marks: Vec<(P2, f64, bool)>,
    was_running: bool,
    /// a new map laid on the live picture: the shift found, and the maps tried
    live_anchor: HashMap<String, P2>,
    live_tried: std::collections::HashSet<String>,
    lattice_check_key: String,
    /// the project is written at most once a second
    saved_at: Instant,
    /// MC_PROFILE: where a frame's time goes
    prof: Option<Prof>,
    map_failed: std::collections::HashSet<String>,
    loading: HashMap<String, ()>,
    load_tx: Sender<(String, Result<Loaded, String>)>,
    load_rx: Receiver<(String, Result<Loaded, String>)>,
    /// the preview map: small pictures of where the camera has been
    pub thumbs: Vec<Picture>,
    /// the preview ("fog of war") of the other objectives, kept while another is on
    pub thumbs_kept: std::collections::HashMap<String, Vec<Picture>>,
    pub last_thumb: (P2, Instant),
    pub live_pic: Option<(u64, Picture)>,
    /// MStitchX beside the live camera: the MStitchX map under the camera loaded, each still picture placed on
    /// it (the camera's rectangle and picture are drawn there: camera and map always agree)
    pub jobs: Vec<Arc<Mutex<scan::Job>>>,
    pub export: Option<Arc<Mutex<ExportState>>>,
    pub calib: Option<Arc<Mutex<calib::Calib>>>,
    pub calib_orientation: bool,
    /// scans waiting, grouped by objective (the current one first)
    pub queue: Vec<Task>,
    pub paused: bool,
    /// the queue waits for the operator to put this objective on
    pub wait_objective: Option<String>,
    /// seconds per frame, learned from the scans done (for the time left)
    pub sec_per_frame: f64,
    /// stitching seconds per frame, learned (for its progress bar)
    pub stitch_per_frame: f64,
    /// stitch_per_frame comes from a real stitch (kept between sessions), not the first guess
    pub stitch_learned: bool,
    pub queue_open: bool,
    /// camera settings being edited (exposure ms, gain); None: show what the camera has
    pub cam_edit: Option<(f64, f64)>,
    pub auto_exposure: bool,
    /// MControl's own auto exposure, once (Auto once)
    pub ae_once: Option<AeOnce>,
    /// the objective's remembered exposure was given to the camera on this connection
    pub cam_applied: bool,
    /// the exposure and gain last sent to the camera
    pub cam_sent: Option<[f64; 2]>,
    /// watches the live picture for an objective turned on the microscope but not here
    pub watch: watch::Watch,
    /// the notice about it: (text, the objective to switch to, when)
    pub objective_hint: Option<(String, Option<String>, Instant)>,
    /// X, Y being typed for crosses not signed yet (by cross index)
    pub label_edits: HashMap<usize, (String, String)>,
    /// a focus search by hand, running (None) or done
    pub focusing: Option<Arc<Mutex<Option<Result<(f64, f64, usize), String>>>>>,
    /// MStitch's flat (objective, room light, file time) for the live picture, when the project has none
    pub mstitch_flat: Option<((String, String, Option<std::time::SystemTime>), Option<Arc<flat::Flat>>)>,
    pub focus_curve_slot: Option<Arc<Mutex<Option<focus::Curve>>>>,
    /// the last focus curve, shown in its window
    pub focus_curve: Option<focus::Curve>,
    pub focus_curve_open: bool,
    /// the selection whose map the arrows move by hand (Move map)
    pub nudging: Option<u32>,
    /// Settings: all of them (detailed) or the everyday ones (short)
    pub settings_full: bool,
    /// the selection whose scans are listed to pick the one shown
    pub scan_pick: Option<u32>,
    /// the crosses as marked when last looked at, and since when they stand so: marked or moved, every map
    /// near them is stitched again pinned to them (a short wait first: the operator may be marking more)
    cross_sigs: HashMap<u32, String>,
    auto_sample: Option<usize>,
    /// a text field has the keyboard (crosses being signed): Align waits
    pub ctx_typing: bool,
    /// where on the map the right button opened the menu
    pub menu_at: Option<P2>,
    /// the map view fitted to this stage rectangle on the next frame (Show)
    pub zoom_to: Option<geom::Rect>,
    pub export_open: bool,
    /// the cross just marked: its numbers' field takes the keyboard
    pub cross_focus: Option<usize>,
    pub cross_focus_n: u8,
    auto_since: Option<std::time::Instant>,
    /// maps came (or moved): Align them onto the lattice once nothing is stitching
    pub auto_align: bool,
    /// when the work was last told to the server (for its web page), and when the last scan ended
    pub told: Instant,
    pub finished: Option<String>,
    /// every action's key (the Keys window), and the action waiting for its new key
    pub keys: keys::Keys,
    pub keys_open: bool,
    /// what the hand check last looked at, and what it found (shown in the Lattice panel)
    pub hand_key: String,
    /// MStitch being checked / installed / updated in the background
    pub mstitch_note: String,
    /// who works here (user@PC), as the server sees it
    pub link_name: String,
    /// time in each tool, for the statistics
    pub clock: activity::Clock,
    /// the queue as last saved (saved again when it changes)
    pub queue_sig: String,
    /// the notes editor open on this (project, sample, a selection)
    pub notes: Option<NoteTarget>,
    pub notes_preview: bool,
    /// notes changed since the editor opened (logged when it closes)
    pub note_edited: bool,
    /// signed crosses last logged
    pub lattice_logged: usize,
    pub mstitch_setup: Option<std::sync::Arc<std::sync::Mutex<mstitch_setup::State>>>,
    pub hand_note: Option<(String, bool)>,
    pub capturing: Option<keys::Act>,
    /// learning from a corner of the substrate: its name ([+1 left / -1 right, +1 bottom / -1 top]) and the
    /// frames being taken; then the corner found, waiting for which edge runs left-right
    pub corner_job: Option<([f64; 2], Arc<Mutex<corner::Job>>)>,
    pub corner: Option<([f64; 2], corner::Corner)>,
    /// the stage went along the corner's red edge and back: waiting for which way the operator saw it go
    pub corner_shown: bool,
    /// the arrows move the stage itself the way they point (else the picture: the view goes that way)
    pub arrows_move_stage: bool,
    /// the scale being measured at three focus heights
    pub zcal: Option<Arc<Mutex<calib::ZCal>>>,
    /// a flat field being taken
    pub flat_job: Option<Arc<Mutex<flat::Job>>>,
    pub summary_open: bool,
    /// Go to: the stage to x, y (and z if ticked) typed in
    pub goto_open: bool,
    pub goto_xyz: [f64; 3],
    pub goto_z: bool,
    /// a change of the sample's crosses waiting for a second choice
    pub design_confirm: Option<String>,
    /// the stitch shown in Summary (its map folder, relative)
    pub summary_pick: Option<String>,
    pub settings_open: bool,
    pub frame_no: u64,
    /// arrow keys move by this part of the field
    pub arrow_frac: f64,
    pub address: String,
    pub message: String,
    pub follow: bool,
    /// zoom to the whole sample on the next frame
    pub fit: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext) -> App {
        // room to breathe: more space between rows and inside buttons than egui's defaults
        cc.egui_ctx.all_styles_mut(|s| {
            s.spacing.item_spacing = egui::vec2(8.0, 7.0);
            s.spacing.button_padding = egui::vec2(8.0, 4.0);
            s.spacing.interact_size.y = 24.0;
            s.spacing.window_margin = egui::Margin::same(12);
            s.spacing.menu_margin = egui::Margin::same(8);
        });
        let stored = |k: &str| cc.storage.and_then(|s| s.get_string(k));
        let address = std::env::var("MCONTROL_HOST").ok().or_else(|| stored("address")).unwrap_or_else(|| "auto".into());
        let folder = std::env::var("MC_PROJECT").ok().or_else(|| stored("project")).map(PathBuf::from).unwrap_or_else(default_project);
        let (proj, message) = match Project::open(&folder) {
            Ok(p) => (p, String::new()),
            Err(e) => (Project::new(&folder), e),
        };
        // who is at the microscope, as the server's log says it: user@PC
        let host = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "operator".into());
        let name = match std::env::var("USERNAME").or_else(|_| std::env::var("USER")) {
            Ok(u) if !u.is_empty() => format!("{u}@{host}"),
            _ => host,
        };
        let link = Link::start(cc.egui_ctx.clone(), address.clone(), name.clone());
        let (load_tx, load_rx) = channel();
        let mut app = App {
            link,
            proj,
            dirty: false,
            center: [0.0, 0.0],
            scale: 0.25,
            flip_x: stored("flip_x").as_deref() == Some("true"),
            flip_y: stored("flip_y").as_deref() == Some("true"),
            swap: stored("swap").as_deref() == Some("true"),
            arrow_swap: stored("arrow_swap").as_deref() == Some("true"),
            arrow_rev_x: stored("arrow_rev_x").as_deref() == Some("true"),
            arrow_rev_y: stored("arrow_rev_y").as_deref() == Some("true"),
            arrow_dirs: stored("arrow_dirs").and_then(|s| serde_json::from_str(&s).ok()),
            view_rot: stored("view_rot").and_then(|s| s.parse().ok()).unwrap_or(0),
            controls_open: false,
            teach: None,
            taught: [None, None],
            tool: Tool::Explore,
            anchor: None,
            focus: None,
            maps: HashMap::new(),
            map_raw: HashMap::new(),
            map_drawing: HashMap::new(),
            map_size: HashMap::new(),
            overviews: HashMap::new(),
            want_full: Default::default(),
            need: Default::default(),
            map_used: HashMap::new(),
            map_max_px: std::env::var("MC_MAP_MPX").ok().and_then(|v| v.parse::<f64>().ok()).map(|v| (v * 1e6) as usize).unwrap_or(1_000_000_000),
            map_div: HashMap::new(),
            map_budget: std::env::var("MC_MAP_MB").ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(2500.0) * 1e6,
            carried: Default::default(),
            align_failed: Default::default(),
            lattice_check: None,
            card_h: HashMap::new(),
            edge_cache: HashMap::new(),
            edge_job: None,
            align_progress: None,
            align_stats: None,
            cross_cache: HashMap::new(),
            cross_trusted: Default::default(),
            cross_job: None,
            cross_pass: 0,
            cross_marks: vec![],
            was_running: false,
            live_anchor: HashMap::new(),
            live_tried: Default::default(),
            lattice_check_key: String::new(),
            saved_at: Instant::now(),
            prof: std::env::var("MC_PROFILE").is_ok().then(Prof::default),
            map_failed: Default::default(),
            loading: HashMap::new(),
            load_tx,
            load_rx,
            thumbs: vec![],
            thumbs_kept: Default::default(),
            last_thumb: ([f64::MAX, f64::MAX], Instant::now()),
            live_pic: None,
            jobs: vec![],
            export: None,
            calib: None,
            calib_orientation: false,
            queue: vec![],
            paused: true,
            wait_objective: None,
            sec_per_frame: timing_load().0,
            stitch_per_frame: timing_load().1,
            stitch_learned: timing_load().2,
            queue_open: false,
            cam_edit: None,
            auto_exposure: false,
            ae_once: None,
            cam_applied: false,
            cam_sent: None,
            watch: watch::Watch::new(),
            objective_hint: None,
            label_edits: HashMap::new(),
            focusing: None,
            mstitch_flat: None,
            focus_curve_slot: None,
            focus_curve: None,
            focus_curve_open: false,
            nudging: None,
            settings_full: false,
            scan_pick: None,
            cross_sigs: HashMap::new(),
            auto_sample: None,
            ctx_typing: false,
            menu_at: None,
            zoom_to: None,
            export_open: false,
            cross_focus: None,
            cross_focus_n: 0,
            auto_since: None,
            auto_align: false,
            told: Instant::now(),
            finished: None,
            keys: keys::Keys::load(stored("keys")),
            keys_open: false,
            hand_key: String::new(),
            ambient: None,
            lattice_ask: None,
            gate_view: None,
            cal_runs: vec![],
            mcal_open: false,
            mcal_status: None,
            mstitch_setup: None,
            mstitch_note: String::new(),
            link_name: name.clone(),
            clock: activity::Clock::new("Explore"),
            queue_sig: String::new(),
            notes: None,
            notes_preview: true,
            note_edited: false,
            lattice_logged: 0,
            hand_note: None,
            capturing: None,
            flat_job: None,
            zcal: None,
            corner_job: None,
            corner: None,
            corner_shown: false,
            arrows_move_stage: stored("arrows_move_stage").as_deref() == Some("true"),
            summary_open: false,
            goto_open: false,
            goto_xyz: [0.0; 3],
            goto_z: false,
            design_confirm: None,
            summary_pick: None,
            settings_open: false,
            frame_no: 0,
            arrow_frac: stored("arrow_frac").and_then(|s| s.parse().ok()).unwrap_or(0.5),
            address,
            message,
            follow: true,
            fit: false,
        };
        app.fit = app.proj.sample().extent().is_some();
        let o = app.look_optics();
        app.link.state.lock().unwrap().look = Some((o, app.proj.wb));
        // the queue as it was (closed or crashed): scans cut short go first again, and the queue waits for Resume
        app.queue = app.proj.queue.clone();
        app.paused = app.proj.queue_paused;
        let cut: Vec<Task> = std::mem::take(&mut app.proj.running);
        if !cut.is_empty() {
            for t in cut.into_iter().rev() {
                if !app.queue.contains(&t) {
                    app.queue.insert(0, t);
                }
            }
            app.paused = true;
            app.queue_open = true;
            app.message = "scans cut short last time are back in the queue: Queue → Resume to go on".into();
        }
        // this project's own view and arrows, if it has them
        if let Some(v) = app.proj.view.clone() {
            app.apply_view(&v);
        }
        app.queue_sig = app.queue_signature();
        app.act("session start", json!({"version": mc_proto::VERSION}));
        app
    }

    pub fn changed(&mut self) {
        self.dirty = true;
        let o = self.look_optics();
        self.link.state.lock().unwrap().look = Some((o, self.proj.wb));
    }

    /// The optics the live picture and the preview are drawn with: the project's, and when it has no flat of
    /// its own, MStitch's flat for this objective and room light (the one its scans use). Read once per file
    /// change.
    pub fn look_optics(&mut self) -> geom::Optics {
        let mut o = self.proj.optics().clone();
        if o.flat.is_some() {
            return o;
        }
        let Some(amb) = self.ambient.clone() else { return o };
        let ob = o.objective.to_lowercase();
        let file = flat::mstitch_calib_dir().join(&ob).join(format!("flat@{amb}.npz"));
        let stamp = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        let key = (ob.clone(), amb.clone(), stamp);
        if self.mstitch_flat.as_ref().map(|c| &c.0) != Some(&key) {
            let f = stamp.and_then(|_| flat::Flat::from_mstitch(&ob, &amb).ok()).map(Arc::new);
            self.mstitch_flat = Some((key, f));
        }
        o.flat = self.mstitch_flat.as_ref().and_then(|c| c.1.clone());
        o
    }

    /// New white balance: the maps are loaded again with it (they are balanced when loaded).
    pub fn set_white(&mut self, g: [f64; 3]) {
        self.proj.wb = g;
        self.forget_maps();
        self.changed();
    }

    /// The map of a selection (its best scan) and where it stands now (as stitched, then Align's correction).
    pub fn map_of(&self, s: &project::Selection) -> Option<(&Picture, geom::Affine)> {
        let m = s.best_scan()?.map.as_ref()?;
        let raw = self.map_raw.get(m)?;
        Some((self.maps.get(m)?, self.px_place(m, s.fix.map(|f| raw.then(&f)).unwrap_or(*raw))))
    }

    /// A placement of the whole map's pixels made one of the map as it is in memory (read at 1/div of its
    /// resolution when it is very large).
    pub fn px_place(&self, m: &str, place: geom::Affine) -> geom::Affine {
        let d = self.map_div.get(m).copied().unwrap_or(1) as f64;
        let a = place.0;
        geom::Affine([a[0] * d, a[1] * d, a[2], a[3] * d, a[4] * d, a[5]])
    }

    /// Give the camera the exposure and gain last used with the objective on the microscope.
    /// One step of Auto once per new live frame taken at the exposure last asked for: the brightest 0.5 % of
    /// the view (its brightest channel) brought to 80 % of the range; saturated: halved. Done when the change is
    /// under 3 % (or after 10 steps): kept for this objective like a hand setting.
    pub fn ae_step(&mut self) {
        let Some(mut a) = self.ae_once.take() else { return };
        let fr = self.link.state.lock().unwrap().live.as_ref().map(|l| (l.seq, l.exposure_ms, l.gain, l.rgb.clone(), l.moving));
        let Some((seq, e, g, rgb, moving)) = fr else {
            self.ae_once = Some(a);
            return;
        };
        let fresh = seq > a.seq && !moving && a.asked.map_or(true, |x| (e / x - 1.0).abs() < 0.02);
        if !fresh || a.at.elapsed().as_millis() < 150 {
            self.ae_once = Some(a);
            return;
        }
        let mut hist = [0u32; 256];
        for p in rgb.px.chunks(3) {
            hist[p[0].max(p[1]).max(p[2]) as usize] += 1;
        }
        let n: u32 = hist.iter().sum();
        let mut acc = 0;
        let mut p995 = 255.0;
        for v in (0..256).rev() {
            acc += hist[v];
            if acc as f64 >= 0.005 * n as f64 {
                p995 = v as f64;
                break;
            }
        }
        let next = if p995 >= 250.0 { e * 0.5 } else { e * 204.0 / p995.max(2.0) };
        let next = next.clamp(0.05, 2000.0);
        a.steps += 1;
        if (next / e - 1.0).abs() < 0.03 || a.steps >= 10 {
            self.proj.optics_mut().camera = Some([e, g.round()]);
            self.cam_sent = Some([e, g.round()]);
            self.changed();
            self.message = format!("Auto once: exposure {e:.2} ms (brightest 0.5 % at {:.0} % of the range, {} steps)", p995 / 2.55, a.steps);
            return;
        }
        self.link.send(serde_json::json!({"cmd": "exposure", "ms": next}));
        a.asked = Some(next);
        a.seq = seq;
        a.at = std::time::Instant::now();
        self.ae_once = Some(a);
    }

    /// Only when it differs from what was last sent: the server keeps the camera's settings over a dropped
    /// connection (and puts them back itself), so a reconnect sends nothing again.
    pub fn apply_camera(&mut self) {
        if let Some([e, g]) = self.proj.optics().camera {
            if self.cam_sent == Some([e, g]) {
                return;
            }
            self.cam_sent = Some([e, g]);
            self.link.send(serde_json::json!({"cmd": "exposure", "ms": e}));
            self.link.send(serde_json::json!({"cmd": "gain", "value": g.round() as i64}));
            self.auto_exposure = false;
        }
    }

    /// The whole turn of the view, radians: the operator's quarter turns and the sample's own (Level grid).
    pub fn view_turn(&self) -> f64 {
        (self.view_rot as f64 * 90.0 + self.proj.sample().turn_deg).to_radians()
    }

    /// Teaching the arrows: move the stage a little along x (axis 0) or y (1) and back, then ask where it went.
    pub fn teach_move(&mut self, axis: usize) {
        let f = self.proj.optics().field_um();
        let d = 0.4 * f[0].min(f[1]);
        let (dx, dy) = if axis == 0 { (d, 0.0) } else { (0.0, d) };
        self.link.send(serde_json::json!({"cmd": "move", "dx": dx, "dy": dy}));
        self.link.send(serde_json::json!({"cmd": "sleep", "ms": 700}));
        self.link.send(serde_json::json!({"cmd": "move", "dx": -dx, "dy": -dy}));
        self.teach = Some(axis);
    }

    /// The operator says where the stage went (as seen: [1,0] right, [0,-1] up ...). With both axes known,
    /// the arrows are set: each moves the stage the way it points, for this operator.
    pub fn teach_answer(&mut self, seen: [f64; 2]) {
        let Some(axis) = self.teach.take() else { return };
        self.taught[axis] = Some(seen);
        if let [Some(ex), Some(ey)] = self.taught {
            if (ex[0] * ey[0] + ex[1] * ey[1]).abs() > 0.5 {
                self.message = "x and y were seen going the same way: teach again".into();
                self.taught = [None, None];
                return;
            }
            // seen = ex * sx + ey * sy  ->  stage (sx, sy) for "right" (1,0) and for "up" (0,-1)
            let stage_for = |want: [f64; 2]| [want[0] * ex[0] + want[1] * ex[1], want[0] * ey[0] + want[1] * ey[1]];
            self.arrow_dirs = Some([stage_for([1.0, 0.0]), stage_for([0.0, -1.0])]);
            self.taught = [None, None];
            self.message = "arrows taught: each moves the stage the way it points, as you see it".into();
        }
    }

    /// The view's turn that stands the lattice level: the smallest turn that makes its first axis horizontal.
    pub fn level_grid(&mut self) {
        let Some(l) = self.proj.sample().lattice.clone() else {
            self.message = "mark at least 2 crosses first (Lattice tool)".into();
            return;
        };
        let v = picture::View { center: [0.0, 0.0], scale: 1.0, rect: egui::Rect::ZERO, flip_x: self.flip_x, flip_y: self.flip_y, swap: self.swap, turn: (self.view_rot as f64 * 90.0).to_radians() };
        let d = v.dir_to_screen(l.a);
        let mut t = -d[1].atan2(d[0]).to_degrees();
        while t > 45.0 {
            t -= 90.0;
        }
        while t < -45.0 {
            t += 90.0;
        }
        self.proj.sample_mut().turn_deg = t;
        self.fit = true;
        self.message = format!("view turned by {t:.3} deg: the lattice stands level (all selections together)");
        self.changed();
    }

    /// Align every map of the sample onto its lattice (see align.rs).
    /// Every cross of the lattice on the base map looked for (where the lattice puts it, numbered by it), and
    /// the lattice fitted through all found with the signed ones: two signed crosses fix it only between them,
    /// far from them a small error in either grows; all of them, least squares, hold it everywhere. What is left
    /// shows how true the map itself is.
    pub fn fit_all_crosses(&mut self) {
        let Some(l) = self.proj.sample().lattice.clone() else { return };
        let smp = self.proj.sample().clone();
        let Some(base) = smp.lattice_sel.and_then(|id| smp.selections.iter().find(|s| s.id == id)).or_else(|| smp.selections.iter().find(|s| s.best_scan().and_then(|b| b.map.as_ref()).is_some())) else {
            self.message = "no stitched map to look for crosses on".into();
            return;
        };
        let Some((pic, place)) = self.map_of(base) else {
            self.message = "the base map is not loaded yet".into();
            return;
        };
        let p = l.pitch();
        let radius_um = smp.cross_radius_um(&l);
        let r_px = (radius_um / place.scale()).round().max(6.0) as usize;
        let inv = place.inverse();
        let c = base.rect.corners().map(|q| l.coords(q));
        let (i0, i1) = (c.iter().map(|q| q[0]).fold(f64::MAX, f64::min).ceil() as i32, c.iter().map(|q| q[0]).fold(f64::MIN, f64::max).floor() as i32);
        let (j0, j1) = (c.iter().map(|q| q[1]).fold(f64::MAX, f64::min).ceil() as i32, c.iter().map(|q| q[1]).fold(f64::MIN, f64::max).floor() as i32);
        let signed: Vec<(P2, [i32; 2])> = smp.crosses.iter().filter_map(|c| c.label.map(|k| (c.at, k))).collect();
        let _ = p;
        // first the crosses near the signed ones (where the 2-cross lattice is good), the lattice fitted through
        // them, then all: far away the first lattice may miss by more than the small search radius
        let near_signed = |i: i32, j: i32, reach: i32| signed.iter().any(|s| (s.1[0] - i).abs() <= reach && (s.1[1] - j).abs() <= reach);
        let mut l = l;
        let mut found = vec![];
        for reach in [4, 12, i32::MAX] {
        found.clear();
        for j in j0..=j1 {
            for i in i0..=i1 {
                if signed.iter().any(|s| s.1 == [i, j]) || !near_signed(i, j, reach) {
                    continue;
                }
                let node = l.at(i as f64, j as f64);
                if !base.rect.contains(node) {
                    continue;
                }
                let uv = inv.apply(node);
                if let Some((u, v)) = cross::refine(pic.pyr.base(), uv[0], uv[1], r_px) {
                    let f = place.apply([u, v]);
                    if geom::len(geom::sub(f, node)) < radius_um {
                        found.push((f, [i, j]));
                    }
                }
            }
        }
        let m: Vec<(P2, [i32; 2])> = signed.iter().cloned().chain(found.iter().cloned()).collect();
        if let Ok(nl) = smp.fit_marks(&m) {
            l = nl;
        }
        }
        if found.is_empty() {
            self.message = "no other crosses found on the base map".into();
            return;
        }
        let l0 = self.proj.sample().lattice.clone().unwrap();
        // a speck taken for a cross: off the fit by far more than the others
        let fit = |m: &[(P2, [i32; 2])]| smp.fit_marks(m);
        let mut all: Vec<(P2, [i32; 2])> = signed.iter().cloned().chain(found.iter().cloned()).collect();
        for _ in 0..2 {
            let Ok(fl) = fit(&all) else { break };
            let r: Vec<f64> = all.iter().map(|(p, k)| geom::len(geom::sub(*p, fl.at(k[0] as f64, k[1] as f64)))).collect();
            let mut s = r.clone();
            s.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let lim = (4.0 * s[s.len() / 2]).max(0.5);
            let keep: Vec<(P2, [i32; 2])> = all.iter().zip(&r).filter(|(m, e)| **e <= lim || signed.iter().any(|s| s.1 == m.1)).map(|(m, _)| *m).collect();
            if keep.len() == all.len() {
                break;
            }
            all = keep;
        }
        let auto: Vec<(P2, [i32; 2])> = all.iter().filter(|m| !signed.iter().any(|s| s.1 == m.1)).cloned().collect();
        let before = {
            // where the 2-cross lattice put them against where they are
            let r: Vec<f64> = auto.iter().map(|(p, k)| geom::len(geom::sub(*p, l0.at(k[0] as f64, k[1] as f64)))).collect();
            (r.iter().map(|e| e * e).sum::<f64>() / r.len().max(1) as f64).sqrt()
        };
        let smp = self.proj.sample_mut();
        smp.auto_marks = auto.clone();
        smp.auto_for = signed;
        let _ = smp.refit();
        let after = smp.lattice.as_ref().map(|l| {
            let r: Vec<f64> = all.iter().map(|(p, k)| geom::len(geom::sub(*p, l.at(k[0] as f64, k[1] as f64)))).collect();
            ((r.iter().map(|e| e * e).sum::<f64>() / r.len() as f64).sqrt(), r.iter().cloned().fold(0.0, f64::max))
        });
        if let Some((rms, max)) = after {
            self.message = format!(
                "lattice through {} crosses ({} found on the map): they were {:.2} um off it (rms), now {:.2} um rms, {:.2} um the worst{}",
                all.len(),
                auto.len(),
                before,
                rms,
                max,
                if rms > 0.5 { ": the map itself is not true (scale, drift): Stitch again (crosses pinned), Summary, Correct um/px" } else { "" }
            );
            self.act("fit all crosses", json!({"crosses": all.len(), "rms_um": rms, "max_um": max}));
        }
        self.changed();
    }

    /// The stage box of a selection's map as it stands now (from its manifest: the map need not be in memory).
    fn map_box(&self, id: u32) -> Option<geom::Rect> {
        let s = self.proj.sample().selections.iter().find(|s| s.id == id)?;
        let m = s.best_scan()?.map.as_ref()?;
        let (raw, (w, h)) = (self.map_raw.get(m)?, *self.map_size.get(m)?);
        let a = s.fix.map(|f| raw.then(&f)).unwrap_or(*raw);
        let c = [[0.0, 0.0], [w as f64, 0.0], [w as f64, h as f64], [0.0, h as f64]].map(|q| a.apply(q));
        Some(geom::Rect { x0: c.iter().map(|q| q[0]).fold(f64::MAX, f64::min), y0: c.iter().map(|q| q[1]).fold(f64::MAX, f64::min), x1: c.iter().map(|q| q[0]).fold(f64::MIN, f64::max), y1: c.iter().map(|q| q[1]).fold(f64::MIN, f64::max) })
    }

    /// A lattice node is looked for once a trusted cross is within two steps of it (the signed ones to begin with).
    fn cross_allowed(&self, ij: [i32; 2]) -> bool {
        let smp = self.proj.sample();
        let near = |t: &[i32; 2]| (t[0] - ij[0]).abs() <= 2 && (t[1] - ij[1]).abs() <= 2;
        self.cross_trusted.iter().any(near) || smp.crosses.iter().filter(|c| smp.cross_active(c)).filter_map(|c| c.label).any(|t| near(&t))
    }

    /// Lattice nodes on a shown map (as it stands now) not looked for yet.
    fn untried_nodes(&self) -> bool {
        let smp = self.proj.sample();
        let Some(l) = smp.lattice.as_ref() else { return false };
        smp.selections.iter().filter(|s| s.visible).any(|s| {
            let Some(m) = s.best_scan().and_then(|b| b.map.clone()) else { return false };
            let (Some(raw), Some(&(w, h))) = (self.map_raw.get(&m), self.map_size.get(&m)) else { return false };
            let place = s.fix.map(|f| raw.then(&f)).unwrap_or(*raw);
            let inv = place.inverse();
            let c = [[0.0, 0.0], [w as f64, 0.0], [w as f64, h as f64], [0.0, h as f64]].map(|q| l.coords(place.apply(q)));
            let (i0, i1) = (c.iter().map(|q| q[0]).fold(f64::MAX, f64::min).floor() as i32, c.iter().map(|q| q[0]).fold(f64::MIN, f64::max).ceil() as i32);
            let (j0, j1) = (c.iter().map(|q| q[1]).fold(f64::MAX, f64::min).floor() as i32, c.iter().map(|q| q[1]).fold(f64::MIN, f64::max).ceil() as i32);
            let edge = 16.0 / place.scale();
            (j0..=j1).any(|j| (i0..=i1).any(|i| {
                let uv = inv.apply(l.at(i as f64, j as f64));
                let at = l.at(i as f64, j as f64);
                uv[0] > edge && uv[1] > edge && uv[0] < w as f64 - edge && uv[1] < h as f64 - edge && self.cross_allowed([i, j])
                    && !self.cross_cache.get(&format!("{m}|{i},{j}")).is_some_and(|c| geom::len(geom::sub(c.0, at)) < 1.0)
            }))
        })
    }

    /// The crosses marked on a selection's map (the one shown) follow the map: where they are on the stage now.
    fn sync_crosses(&mut self, id: u32) {
        let smp = self.proj.sample();
        let fix = smp.selections.iter().find(|s| s.id == id).and_then(|s| s.fix);
        let active: Vec<bool> = smp.crosses.iter().map(|c| smp.cross_active(c)).collect();
        for (c, on) in self.proj.sample_mut().crosses.iter_mut().zip(active) {
            if c.sel == Some(id) && on {
                if let Some(r) = c.raw {
                    c.at = fix.map(|f| f.apply(r)).unwrap_or(r);
                }
            }
        }
    }

    /// The signed crosses of each selection (those of the map shown), as text: a change is seen by comparing.
    fn cross_signatures(&self) -> HashMap<u32, String> {
        let smp = self.proj.sample();
        let mut m: HashMap<u32, String> = HashMap::new();
        // which maps are shown counts too: one shown or hidden, the shown ones are placed together anew
        m.insert(u32::MAX, smp.selections.iter().filter(|s| s.visible).map(|s| s.id.to_string()).collect::<Vec<_>>().join(","));
        for c in smp.crosses.iter().filter(|c| c.label.is_some() && smp.cross_active(c)) {
            let p = c.raw.unwrap_or(c.at);
            *m.entry(c.sel.unwrap_or(0)).or_default() += &format!("{:?}{:.3},{:.3};", c.label, p[0], p[1]);
        }
        m
    }

    /// The live picture against a map at the same place: the shift that lays the map (placed by `pb`) on what
    /// the camera sees now. Only with the stage still, the same objective, and the camera well inside the map.
    fn live_shift(&self, st: &project::Selection, pb: &geom::Affine) -> Option<(P2, f64)> {
        if self.proj.optics_of(st).objective != self.proj.optics().objective {
            return None;
        }
        if self.link.state.lock().unwrap().live.as_ref().is_none_or(|l| l.moving) {
            return None;
        }
        let (_, live) = self.live_pic.as_ref()?;
        let mname = st.best_scan()?.map.clone()?;
        let pic = self.maps.get(&mname)?;
        let pb = &self.px_place(&mname, *pb);
        let boxed = |c: [P2; 4]| geom::Rect { x0: c.iter().map(|q| q[0]).fold(f64::MAX, f64::min), y0: c.iter().map(|q| q[1]).fold(f64::MAX, f64::min), x1: c.iter().map(|q| q[0]).fold(f64::MIN, f64::max), y1: c.iter().map(|q| q[1]).fold(f64::MIN, f64::max) };
        let lb = boxed(live.corners());
        let (w, h) = pic.size();
        let mb = boxed([[0.0, 0.0], [w as f64, 0.0], [w as f64, h as f64], [0.0, h as f64]].map(|q| pb.apply(q)));
        let ov = geom::Rect { x0: lb.x0.max(mb.x0), y0: lb.y0.max(mb.y0), x1: lb.x1.min(mb.x1), y1: lb.y1.min(mb.y1) };
        if ov.x1 <= ov.x0 || ov.y1 <= ov.y0 || (ov.x1 - ov.x0) * (ov.y1 - ov.y0) < 0.5 * (lb.x1 - lb.x0) * (lb.y1 - lb.y0) {
            return None;
        }
        let f = self.proj.optics().field_um();
        align::overlap_shift(&live.pyr, &live.to_stage, &pic.pyr, pb, &ov, (0.1 * f[0].min(f[1])).clamp(3.0, 15.0))
    }

    pub fn align_all(&mut self) {
        self.auto_align = true;
    }

    /// One step of putting all the maps of the sample where they belong, together; true while there is more to
    /// do. 1. crosses signed on an older stitch of a selection found again on its new one (each stitch has its
    /// own); 2. each map's reference place (its own crosses, a Move by hand, else as stitched); 3. every overlap
    /// measured on the pictures, once, in the background; 4. every map's shift at once by least squares over the
    /// overlaps, the crosses and the live picture (see there); 5. applied. Nothing is stretched, the order of the
    /// maps does not matter, and an error is spread over all of them instead of being passed down a chain.
    fn align_step(&mut self) -> bool {
        let sample = self.proj.sample().clone();
        let lattice = sample.lattice.clone();
        let base = sample.base_sel().or(sample.lattice_sel);
        let design = sample.design.is_some();
        let cur = |s: &project::Selection| s.best_scan().and_then(|b| b.map.clone());
        // every map's size and place known first (its overview read)
        if sample.selections.iter().any(|s| cur(s).is_some_and(|m| !self.map_raw.contains_key(&m) && !self.map_failed.contains(&m))) {
            return true;
        }
        let with_map: Vec<&project::Selection> = {
            // only the shown maps are placed, onto each other; hidden ones are left as they are
            let mut v: Vec<&project::Selection> = sample.selections.iter().filter(|s| s.visible && cur(s).is_some_and(|m| self.map_raw.contains_key(&m))).collect();
            v.sort_by_key(|s| s.id);
            v
        };
        let mut report: Vec<String> = vec![];
        let mut touched = false;
        // 1. crosses carried over to a new map
        for s in with_map.iter().filter(|s| !s.manual && !s.aligned) {
            let m = cur(s).unwrap();
            let mine: Vec<&project::Cross> = sample.crosses.iter().filter(|c| c.sel == Some(s.id) && c.label.is_some() && c.raw.is_some()).collect();
            if mine.is_empty() || self.carried.contains(&m) || mine.iter().any(|c| c.map.is_none() || c.map.as_deref() == Some(m.as_str())) {
                continue;
            }
            if !self.maps.contains_key(&m) {
                self.need = [m].into_iter().collect();
                return true;
            }
            self.carried.insert(m.clone());
            // the newest cross of each number
            let mut latest: Vec<&project::Cross> = vec![];
            for c in mine.iter().rev() {
                if !latest.iter().any(|x| x.label == c.label) {
                    latest.push(c);
                }
            }
            let (pic, rp) = (self.maps.get(&m).unwrap().pyr.clone(), self.map_raw[&m]);
            let rp = self.px_place(&m, rp);
            let r_um = match (design, &lattice) {
                (true, _) => 6.5,
                (false, Some(l)) => (0.15 * l.pitch()[0].min(l.pitch()[1])).min(10.0),
                _ => 8.0,
            };
            let r_px = (r_um / rp.scale()).round().max(6.0) as usize;
            let arm = design.then(|| (5.0 / rp.scale()).round() as usize);
            let mut n = 0;
            for c in &latest {
                let q = c.raw.unwrap();
                let uv = rp.inverse().apply(q);
                if let Some((u, v)) = cross::refine_arm(pic.base(), uv[0], uv[1], r_px, arm) {
                    let f = rp.apply([u, v]);
                    if geom::len(geom::sub(f, q)) < r_um {
                        // on the base its place on the stage is kept (the lattice stays); else set when placed
                        self.proj.sample_mut().crosses.push(project::Cross { at: c.at, label: c.label, sel: c.sel, raw: Some(f), map: Some(m.clone()) });
                        n += 1;
                    }
                }
            }
            report.push(format!("{}: {n} of {} crosses found again on its new map", s.name, latest.len()));
            touched = true;
        }
        if touched {
            let _ = self.proj.sample_mut().refit();
        }
        // the lattice as the operator's signed crosses give it (square at the drawing's pitch): the start of every
        // round, so a lattice moved by found crosses cannot carry itself further off
        if touched || smp_signed_lattice_differs(self.proj.sample()) {
            let _ = self.proj.sample_mut().refit();
        }
        // 2. every map's starting place (its reference): a map with signed crosses of its own as they say (one
        //    cross: a shift; two or more: a shift and a turn), a map moved by hand where it was put, the others
        //    as stitched. From there on only shifts are looked for.
        let smp = self.proj.sample().clone();
        let lattice = smp.lattice.clone();
        struct Node {
            id: u32,
            map: String,
            refp: geom::Affine,
            /// stage -> stage: the reference against "as stitched"
            pre: geom::Affine,
            fixed: bool,
            /// (where a cross is with the reference placement, where it belongs)
            /// crosses on it: where with the reference placement, their numbers, signed by the operator (else found)
            anchors: Vec<(P2, [i32; 2], bool)>,
            name: String,
        }
        let mut nodes: Vec<Node> = vec![];
        for s in &with_map {
            let m = cur(s).unwrap();
            let raw = self.map_raw[&m];
            let is_base = Some(s.id) == base;
            let signed: Vec<&project::Cross> = smp.crosses.iter().filter(|c| c.sel == Some(s.id) && c.label.is_some() && c.raw.is_some() && smp.cross_active(c)).collect();
            let own: Vec<(P2, P2)> = match lattice.as_ref() {
                Some(l) => signed.iter().map(|c| {
                    let lb = c.label.unwrap();
                    // the base's crosses carry the lattice: they stay where they were marked
                    (c.raw.unwrap(), if is_base { c.at } else { l.at(lb[0] as f64, lb[1] as f64) })
                }).collect(),
                None => vec![],
            };
            // placed on the drawing by MStitch (crosses named through this lattice): there exactly, held
            let drawn = lattice.as_ref().and_then(|l| self.drawn_fix(&m, raw, l));
            let pre = if s.manual {
                s.fix.unwrap_or(geom::Affine::ID)
            } else if let Some(f) = drawn {
                f
            } else {
                match own.len() {
                    0 => geom::Affine::ID,
                    1 => geom::Affine([1.0, 0.0, own[0].1[0] - own[0].0[0], 0.0, 1.0, own[0].1[1] - own[0].0[1]]),
                    _ => align::rigid(&own),
                }
            };
            let mut anchors: Vec<(P2, [i32; 2], bool)> = if lattice.is_some() { signed.iter().map(|c| (pre.apply(c.raw.unwrap()), c.label.unwrap(), true)).collect() } else { vec![] };
            // the lattice's crosses found on it by themselves (not those signed on it)
            if lattice.is_some() {
                let pfx = format!("{m}|");
                for (k, v) in self.cross_cache.iter().filter(|(k, _)| k.starts_with(&pfx)) {
                    let Some(q) = v.1 else { continue };
                    let ij: Vec<i32> = k[pfx.len()..].split(',').filter_map(|t| t.parse().ok()).collect();
                    // looked for where the lattice puts this node now (an old search for a lattice since moved: not)
                    let here = ij.len() == 2 && lattice.as_ref().is_some_and(|l| geom::len(geom::sub(v.0, l.at(ij[0] as f64, ij[1] as f64))) < 1.0);
                    if here && !anchors.iter().any(|a| a.1 == [ij[0], ij[1]]) {
                        anchors.push((pre.apply(q), [ij[0], ij[1]], false));
                    }
                }
            }
            nodes.push(Node { id: s.id, map: m, refp: raw.then(&pre), pre, fixed: s.manual || drawn.is_some(), anchors, name: s.name.clone() });
        }
        // 3. the overlaps: every pair of maps over the same place, the shift between them measured on the pictures,
        //    once (kept while neither map nor its reference changes). In the background, one pair at a time
        if let Some((key, rx)) = &self.edge_job {
            match rx.try_recv() {
                Ok(r) => {
                    self.edge_cache.insert(key.clone(), r);
                    self.edge_job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return true,
                Err(_) => self.edge_job = None,
            }
        }
        let boxed = |n: &Node| -> Option<geom::Rect> {
            let (w, h) = *self.map_size.get(&n.map)?;
            let c = [[0.0, 0.0], [w as f64, 0.0], [w as f64, h as f64], [0.0, h as f64]].map(|q| n.refp.apply(q));
            Some(geom::Rect { x0: c.iter().map(|q| q[0]).fold(f64::MAX, f64::min), y0: c.iter().map(|q| q[1]).fold(f64::MAX, f64::min), x1: c.iter().map(|q| q[0]).fold(f64::MIN, f64::max), y1: c.iter().map(|q| q[1]).fold(f64::MIN, f64::max) })
        };
        let key_of = |n: &Node| format!("{}@{:.4},{:.4},{:.6},{:.6}", n.map, n.refp.0[2], n.refp.0[5], n.refp.0[0], n.refp.0[1]);
        let mut pairs: Vec<(usize, usize, geom::Rect, String)> = vec![];
        for a in 0..nodes.len() {
            for b in a + 1..nodes.len() {
                if nodes[a].fixed && nodes[b].fixed {
                    continue;
                }
                let (Some(ba), Some(bb)) = (boxed(&nodes[a]), boxed(&nodes[b])) else { continue };
                let o = geom::Rect { x0: ba.x0.max(bb.x0), y0: ba.y0.max(bb.y0), x1: ba.x1.min(bb.x1), y1: ba.y1.min(bb.y1) };
                if o.x1 <= o.x0 || o.y1 <= o.y0 {
                    continue;
                }
                pairs.push((a, b, o, format!("{}|{}", key_of(&nodes[a]), key_of(&nodes[b]))));
            }
        }
        let missing: Vec<&(usize, usize, geom::Rect, String)> = pairs.iter().filter(|p| !self.edge_cache.contains_key(&p.3)).collect();
        if !missing.is_empty() {
            // a pair whose maps are in memory first (the fewest reads)
            let loaded = |p: &&(usize, usize, geom::Rect, String)| self.maps.contains_key(&nodes[p.0].map) as u8 + self.maps.contains_key(&nodes[p.1].map) as u8;
            let p = *missing.iter().max_by_key(|p| loaded(p)).unwrap();
            let (na, nb) = (&nodes[p.0], &nodes[p.1]);
            if [&na.map, &nb.map].iter().any(|m| self.map_failed.contains(*m)) {
                self.edge_cache.insert(p.3.clone(), None);
                return true;
            }
            self.need = [na.map.clone(), nb.map.clone()].into_iter().collect();
            if let (Some(pa), Some(pb)) = (self.maps.get(&na.map), self.maps.get(&nb.map)) {
                let (ya, yb, ra, rb, ov) = (pa.pyr.clone(), pb.pyr.clone(), self.px_place(&na.map, na.refp), self.px_place(&nb.map, nb.refp), p.2);
                // the same objective: off by the stage's few um; another: by tens
                let same = state_obj(&smp, na.id) == state_obj(&smp, nb.id);
                let mm = ov.size()[0].min(ov.size()[1]);
                let search = if same { (0.2 * mm).clamp(8.0, 40.0) } else { (0.3 * mm).clamp(30.0, 150.0) };
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    let r = align::overlap_shift(&ya, &ra, &yb, &rb, &ov, search).map(|(t, c)| (t, c, (ov.size()[0] * ov.size()[1]).sqrt()));
                    let _ = tx.send(r);
                });
                self.edge_job = Some((p.3.clone(), rx));
            }
            self.align_progress = Some((pairs.len() - missing.len(), pairs.len()));
            return true;
        }
        // 3b. the lattice's crosses on every shown map, found by themselves where the lattice puts them (each map
        //     once per node; in the background): the lattice and the maps are then fitted to all of them together
        if let Some(l) = lattice.as_ref() {
            if let Some((map, rx)) = &self.cross_job {
                match rx.try_recv() {
                    Ok(found) => {
                        for (ij, at, q) in found {
                            self.cross_cache.insert(format!("{map}|{},{}", ij[0], ij[1]), (at, q));
                        }
                        self.cross_job = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => return true,
                    Err(_) => self.cross_job = None,
                }
            }
            let design = smp.design.is_some();
            let p = l.pitch();
            let r_um = (0.2 * p[0].min(p[1])).clamp(3.0, if design { 8.0 } else { 10.0 });
            let mut todo: Option<(usize, Vec<([i32; 2], P2)>)> = None;
            for (k, nd) in nodes.iter().enumerate() {
                // where the map stands now (placed before: its correction; else its reference)
                let st = smp.selections.iter().find(|s| s.id == nd.id).unwrap();
                let place = if st.aligned { st.fix.map(|f| self.map_raw[&nd.map].then(&f)).unwrap_or(self.map_raw[&nd.map]) } else { nd.refp };
                let Some(&(w, h)) = self.map_size.get(&nd.map) else { continue };
                let inv = place.inverse();
                let c = [[0.0, 0.0], [w as f64, 0.0], [w as f64, h as f64], [0.0, h as f64]].map(|q| l.coords(place.apply(q)));
                let (i0, i1) = (c.iter().map(|q| q[0]).fold(f64::MAX, f64::min).floor() as i32, c.iter().map(|q| q[0]).fold(f64::MIN, f64::max).ceil() as i32);
                let (j0, j1) = (c.iter().map(|q| q[1]).fold(f64::MAX, f64::min).floor() as i32, c.iter().map(|q| q[1]).fold(f64::MIN, f64::max).ceil() as i32);
                let mut want = vec![];
                for j in j0..=j1 {
                    for i in i0..=i1 {
                        let at = l.at(i as f64, j as f64);
                        if !self.cross_allowed([i, j]) {
                            continue;
                        }
                        // looked for already, from about here: done
                        if self.cross_cache.get(&format!("{}|{i},{j}", nd.map)).is_some_and(|c| geom::len(geom::sub(c.0, at)) < 1.0) {
                            continue;
                        }
                        let uv = inv.apply(at);
                        let edge = (r_um + 6.0) / place.scale();
                        if uv[0] > edge && uv[1] > edge && uv[0] < w as f64 - edge && uv[1] < h as f64 - edge {
                            want.push(([i, j], at));
                        }
                    }
                }
                if !want.is_empty() && (todo.is_none() || self.maps.contains_key(&nd.map)) {
                    let loaded = self.maps.contains_key(&nd.map);
                    todo = Some((k, want));
                    if loaded {
                        break;
                    }
                }
            }
            if let Some((k, want)) = todo {
                let nd = &nodes[k];
                if self.map_failed.contains(&nd.map) {
                    for (ij, _) in want {
                        self.cross_cache.insert(format!("{}|{},{}", nd.map, ij[0], ij[1]), (geom::Lattice::at(l, ij[0] as f64, ij[1] as f64), None));
                    }
                    return true;
                }
                self.need = [nd.map.clone()].into_iter().collect();
                if let Some(pic) = self.maps.get(&nd.map) {
                    let st = smp.selections.iter().find(|s| s.id == nd.id).unwrap();
                    let raw = self.map_raw[&nd.map];
                    let place = if st.aligned { st.fix.map(|f| raw.then(&f)).unwrap_or(raw) } else { nd.refp };
                    let (pyr, place_px, raw_px) = (pic.pyr.clone(), self.px_place(&nd.map, place), self.px_place(&nd.map, raw));
                    let arm = design.then(|| (5.0 / place_px.scale()).round() as usize);
                    let r_px = (r_um / place_px.scale()).round().max(6.0) as usize;
                    let (tx, rx) = channel();
                    std::thread::spawn(move || {
                        let inv = place_px.inverse();
                        let found: Vec<([i32; 2], P2, Option<P2>)> = want.into_iter().map(|(ij, at)| {
                            let uv = inv.apply(at);
                            let q = cross::refine_arm(pyr.base(), uv[0], uv[1], r_px, arm).and_then(|(u, v)| {
                                (geom::len(geom::sub(place_px.apply([u, v]), at)) < r_um).then(|| raw_px.apply([u, v]))
                            });
                            (ij, at, q)
                        }).collect();
                        let _ = tx.send(found);
                    });
                    self.cross_job = Some((nd.map.clone(), rx));
                }
                self.align_progress = Some((0, 0));
                return true;
            }
        }
        self.align_progress = None;
        // the camera's live picture, once for a new map the camera stands on: where the map belongs right now
        for n in nodes.iter().filter(|n| !n.fixed) {
            let s = smp.selections.iter().find(|s| s.id == n.id).unwrap();
            if !s.aligned && !self.live_tried.contains(&n.map) && self.maps.contains_key(&n.map) {
                self.live_tried.insert(n.map.clone());
                if let Some((t, c)) = self.live_shift(s, &n.refp) {
                    if c > 0.5 {
                        self.live_anchor.insert(n.map.clone(), t);
                    }
                }
            }
        }
        // 4. every map's shift x and the lattice (origin O, steps A and B) at once, least squares; x and y apart
        //    (they do not mix):
        //      sum over overlaps  w (x_b - x_a - d_ab)^2              d: the shift measured on the pictures
        //    + sum over crosses   W (r + x - O - i A - j B)^2          r: a cross on its map, (i, j) its numbers;
        //                                                              signed by the operator W = 1/0.1^2, found 1/0.2^2
        //    + the live picture   L (x - t)^2
        //    + weak pulls         P x^2, and O, A, B to the lattice as signed (few crosses: it stays as it was)
        //    Maps placed by hand do not move (x = 0), but their crosses count for the lattice. The lattice comes out
        //    of every cross on every shown map: the grids of different selections are one grid. Overlaps and found
        //    crosses that disagree with the rest are dropped and it is solved again.
        let free: Vec<usize> = (0..nodes.len()).filter(|&k| !nodes[k].fixed).collect();
        let idx: HashMap<usize, usize> = free.iter().enumerate().map(|(i, &k)| (k, i)).collect();
        let mut edges: Vec<(usize, usize, P2, f64)> = pairs.iter().filter_map(|p| {
            let (t, c, side) = self.edge_cache.get(&p.3).copied().flatten()?;
            // sigma about 0.05 um for a sharp match over a wide overlap: w = c^2 side / 100 / 0.05^2
            Some((p.0, p.1, t, c * c * (side / 100.0).min(4.0) / 0.0025))
        }).collect();
        let (w_signed, w_found, w_live, w_prior) = (1.0 / 0.1f64.powi(2), 1.0 / 0.2f64.powi(2), 1.0 / 0.3f64.powi(2), 1.0 / 5.0f64.powi(2));
        // the lattice's steps held as the operator's signed crosses give them (rectangular; square at the drawing's
        // pitch): the found crosses only move it, they cannot shear, stretch or turn it into a rhomb
        let (w_o, w_ab) = (1.0 / 2.0f64.powi(2), 1.0 / 1e-4f64.powi(2));
        // the crosses: (map, r, i, j, signed); found ones may be left out
        let mut crosses: Vec<(usize, P2, [i32; 2], bool)> = nodes.iter().enumerate().flat_map(|(k, nd)| nd.anchors.iter().map(move |a| (k, a.0, a.1, a.2))).collect();
        let fit_lattice = lattice.is_some() && !crosses.is_empty();
        let l0 = lattice.clone().unwrap_or(geom::Lattice { origin: [0.0, 0.0], a: [1.0, 0.0], b: [0.0, 1.0], rms_um: 0.0 });
        let n = free.len();
        let m = n + if fit_lattice { 3 } else { 0 };
        let (io, ia, ib) = (n, n + 1, n + 2);
        let mut x = vec![[0.0f64; 2]; nodes.len()];
        let mut lat = (l0.origin, l0.a, l0.b);
        let mut dropped = 0usize;
        let mut dropped_crosses = 0usize;
        for _round in 0..5 {
            let mut a = vec![0.0f64; m * m];
            let mut b = vec![[0.0f64; 2]; m];
            for k in 0..n {
                a[k * m + k] += w_prior;
            }
            if fit_lattice {
                a[io * m + io] += w_o;
                a[ia * m + ia] += w_ab;
                a[ib * m + ib] += w_ab;
                for c in 0..2 {
                    b[io][c] += w_o * l0.origin[c];
                    b[ia][c] += w_ab * l0.a[c];
                    b[ib][c] += w_ab * l0.b[c];
                }
            }
            for &(p, q, d, w) in &edges {
                // x_q - x_p = d (the shift to add to q to lay it on p)
                match (idx.get(&p), idx.get(&q)) {
                    (Some(&i), Some(&j)) => {
                        a[i * m + i] += w;
                        a[j * m + j] += w;
                        a[i * m + j] -= w;
                        a[j * m + i] -= w;
                        for c in 0..2 {
                            b[j][c] += w * d[c];
                            b[i][c] -= w * d[c];
                        }
                    }
                    (None, Some(&j)) => {
                        a[j * m + j] += w;
                        for c in 0..2 {
                            b[j][c] += w * d[c];
                        }
                    }
                    (Some(&i), None) => {
                        a[i * m + i] += w;
                        for c in 0..2 {
                            b[i][c] -= w * d[c];
                        }
                    }
                    _ => {}
                }
            }
            if fit_lattice {
                // residual  x_k - (O + i A + j B) + r : the unknowns' coefficients (x_k: 1 if free; O: -1, A: -i, B: -j)
                for &(k, r, ij, signed) in &crosses {
                    let w = if signed { w_signed } else { w_found };
                    let mut terms: Vec<(usize, f64)> = vec![(io, -1.0), (ia, -(ij[0] as f64)), (ib, -(ij[1] as f64))];
                    if let Some(&i) = idx.get(&k) {
                        terms.push((i, 1.0));
                    }
                    for &(u, cu) in &terms {
                        for &(v, cv) in &terms {
                            a[u * m + v] += w * cu * cv;
                        }
                        for c in 0..2 {
                            b[u][c] -= w * cu * r[c];
                        }
                    }
                }
            }
            for (k, nd) in nodes.iter().enumerate() {
                let Some(&i) = idx.get(&k) else { continue };
                if let Some(t) = self.live_anchor.get(&nd.map) {
                    a[i * m + i] += w_live;
                    for c in 0..2 {
                        b[i][c] += w_live * t[c];
                    }
                }
            }
            let Some(sol) = align::solve_spd(&a, &b, m) else { break };
            for (i, &k) in free.iter().enumerate() {
                x[k] = sol[i];
            }
            if fit_lattice {
                lat = (sol[io], sol[ia], sol[ib]);
            }
            // what disagrees: far beyond the others' scatter
            let node_of = |ij: [i32; 2], lat: &(P2, P2, P2)| geom::add(lat.0, geom::add(geom::mul(lat.1, ij[0] as f64), geom::mul(lat.2, ij[1] as f64)));
            let res: Vec<f64> = edges.iter().map(|&(p, q, d, _)| geom::len(geom::sub(geom::sub(x[q], x[p]), d))).collect();
            let mut sorted = res.clone();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let med = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
            let lim = (5.0 * 1.4826 * med).max(0.4);
            let keep: Vec<bool> = res.iter().map(|r| *r <= lim).collect();
            let cres: Vec<f64> = crosses.iter().map(|&(k, r, ij, _)| geom::len(geom::sub(geom::add(r, x[k]), node_of(ij, &lat)))).collect();
            let mut cs = cres.clone();
            cs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let cmed = cs.get(cs.len() / 2).copied().unwrap_or(0.0);
            let clim = (5.0 * 1.4826 * cmed).max(0.6);
            let ckeep: Vec<bool> = crosses.iter().zip(&cres).map(|(c, r)| c.3 || *r <= clim).collect();
            if keep.iter().all(|k| *k) && ckeep.iter().all(|k| *k) {
                break;
            }
            dropped += keep.iter().filter(|k| !**k).count();
            dropped_crosses += ckeep.iter().filter(|k| !**k).count();
            edges = edges.into_iter().zip(keep).filter(|(_, k)| *k).map(|(e, _)| e).collect();
            crosses = crosses.into_iter().zip(ckeep).filter(|(_, k)| *k).map(|(e, _)| e).collect();
        }
        let node_at = |ij: [i32; 2]| geom::add(lat.0, geom::add(geom::mul(lat.1, ij[0] as f64), geom::mul(lat.2, ij[1] as f64)));
        // 5. placed: reference, then the shift; the crosses go with their maps
        let mut moved_most = (0.0f64, String::new());
        let mut lonely = vec![];
        for (k, nd) in nodes.iter().enumerate() {
            if nd.fixed {
                continue;
            }
            let fix = nd.pre.then(&geom::Affine([1.0, 0.0, x[k][0], 0.0, 1.0, x[k][1]]));
            let before = smp.selections.iter().find(|s| s.id == nd.id).and_then(|s| s.fix).unwrap_or(geom::Affine::ID);
            let c = self.map_box(nd.id).map(|r| r.center()).unwrap_or([0.0, 0.0]);
            let d = geom::len(geom::sub(fix.apply(c), before.apply(c)));
            let was = smp.selections.iter().find(|s| s.id == nd.id).is_some_and(|s| s.aligned);
            if was && d > moved_most.0 {
                moved_most = (d, nd.name.clone());
            }
            let held = crosses.iter().any(|c| c.0 == k) || edges.iter().any(|e| e.0 == k || e.1 == k) || self.live_anchor.contains_key(&nd.map);
            if !held {
                lonely.push(nd.name.clone());
            }
            if let Some(s) = self.proj.selection_mut(nd.id) {
                s.fix = Some(fix);
                s.aligned = true;
            }
            self.sync_crosses(nd.id);
            touched = true;
        }
        let rms = |v: Vec<f64>| if v.is_empty() { 0.0 } else { (v.iter().map(|e| e * e).sum::<f64>() / v.len() as f64).sqrt() };
        let eres: Vec<f64> = edges.iter().map(|&(p, q, d, _)| geom::len(geom::sub(geom::sub(x[q], x[p]), d))).collect();
        let emax = eres.iter().cloned().fold(0.0, f64::max);
        // every cross against the lattice: what the operator sees on the map
        let cres: Vec<f64> = crosses.iter().map(|&(k, r, ij, _)| geom::len(geom::sub(geom::add(r, x[k]), node_at(ij)))).collect();
        let cworst = crosses.iter().zip(&cres).max_by(|a, b| a.1.partial_cmp(b.1).unwrap()).map(|(c, r)| (*r, c.2, nodes[c.0].name.clone()));
        self.cross_marks = crosses.iter().zip(&cres).map(|(&(k, r, _, signed), e)| (geom::add(r, x[k]), *e, signed)).collect();
        let mut line = format!("{} maps together: {} overlaps agree to {:.3} um rms ({:.3} worst)", nodes.len(), edges.len(), rms(eres), emax);
        if fit_lattice {
            let maps_with = crosses.iter().map(|c| c.0).collect::<std::collections::HashSet<_>>().len();
            let (wr, wij, wname) = cworst.clone().unwrap_or((0.0, [0, 0], String::new()));
            let t = format!("{} crosses on {} maps on one lattice: {:.3} um rms, worst {:.3} um ({},{} on {})", crosses.len(), maps_with, rms(cres.clone()), wr, wij[0], wij[1], wname);
            line += &format!("; {t}");
            if dropped_crosses > 0 {
                line += &format!(" ({dropped_crosses} found cross(es) that did not agree left out)");
            }
            self.lattice_check = Some((t, wr < 0.5));
            self.cross_trusted = crosses.iter().zip(&cres).filter(|(c, e)| c.3 || **e < 0.5).map(|(c, _)| c.2).collect();
            let mut nl = geom::Lattice { origin: lat.0, a: lat.1, b: lat.2, rms_um: rms(cres) };
            // a lattice that has drifted from the signed one (steps changed by more than 1 %, or turned or sheared by
            // more than 1 deg) is a wrong numbering feeding on itself: the signed one is kept
            let ang = |v: P2| v[1].atan2(v[0]);
            let dang = |x: f64| ((x + std::f64::consts::PI).rem_euclid(2.0 * std::f64::consts::PI) - std::f64::consts::PI).abs().to_degrees();
            let ok = nl.a[0].is_finite()
                && (geom::len(nl.a) / geom::len(l0.a) - 1.0).abs() < 0.01
                && (geom::len(nl.b) / geom::len(l0.b) - 1.0).abs() < 0.01
                && dang(ang(nl.a) - ang(l0.a)) < 1.0
                && dang(ang(nl.b) - ang(l0.b)) < 1.0;
            if !ok {
                nl = l0.clone();
                self.cross_trusted.clear();
                line += "; the found crosses pulled the lattice off the signed one: kept as signed";
            }
            self.proj.sample_mut().lattice = Some(nl);
        }
        if dropped > 0 {
            line += &format!(", {dropped} overlap(s) that did not agree left out");
        }
        if moved_most.0 > 0.05 {
            line += &format!("; placed maps moved {:.2} um at most ({})", moved_most.0, moved_most.1);
        }
        if !lonely.is_empty() {
            line += &format!("; nothing holds {} (no overlap that matches, no crosses): as stitched", lonely.join(", "));
        }
        report.push(line);
        // the overlaps measured kept with the project: opened again, nothing is measured twice
        let kept: HashMap<&String, &Option<(P2, f64, f64)>> = self.edge_cache.iter().filter(|(k, _)| pairs.iter().any(|p| &p.3 == *k)).collect();
        if let Ok(t) = serde_json::to_vec(&kept) {
            let _ = std::fs::write(self.proj.path("align_overlaps.json"), t);
        }
        if let Ok(t) = serde_json::to_vec(&self.cross_cache) {
            let _ = std::fs::write(self.proj.path("align_crosses.json"), t);
        }
        self.align_stats = Some(format!("overlaps {:.3} um rms, worst {:.3}", rms(edges.iter().map(|&(p, q, d, _)| geom::len(geom::sub(geom::sub(x[q], x[p]), d))).collect()), emax));
        // the lattice moved: nodes it now puts on a map may not have been looked for yet; once or twice more
        self.cross_pass += 1;
        let more = fit_lattice && self.cross_pass < 60 && self.untried_nodes();
        if !more {
            self.cross_pass = 0;
        }
        let now = self.proj.sample().clone();
        if !more {
            self.need.clear();
            // the lattice against the base map, once: are its crosses where the lattice puts them?
            if let (Some(l), Some(b)) = (lattice.as_ref(), base.and_then(|id| now.selections.iter().find(|s| s.id == id))) {
                if let Some(m) = cur(b) {
                    let key = format!("{l:?}|{m}|{:?}", b.fix);
                    if key != self.lattice_check_key && !fit_lattice {
                        if !self.maps.contains_key(&m) && !self.map_failed.contains(&m) {
                            self.need = [m].into_iter().collect();
                            return true;
                        }
                        self.lattice_check_key = key;
                        self.lattice_check = self.map_of(b).and_then(|(pic, place)| {
                            let bx = self.map_box(b.id)?;
                            Some(match align::align_to(l, &bx, pic.pyr.base(), &place, None, true) {
                                Ok(a) => (format!("check: {} crosses found on the base map where the lattice puts them; off by {:.2} um, scatter {:.2} um", a.crosses, a.moved_um, a.rms_um), a.moved_um < 1.0 && a.rms_um < 1.0),
                                Err(_) => ("check: no crosses found on the base map where the lattice puts them (wrong numbers, or too faint)".to_string(), false),
                            })
                        });
                    }
                }
            }
        }
        self.cross_sigs = self.cross_signatures();
        if !report.is_empty() {
            self.message = format!("Aligned: {}", report.join("; "));
            self.act("aligned", json!({"maps": report.join("; ")}));
        }
        if touched {
            self.changed();
        }
        more
    }

    /// `orientation_only`: the camera's turn / mirror and scale (3 frames); else also the distortion (9 frames).
    pub fn start_calibration(&mut self, orientation_only: bool) {
        self.calib_orientation = orientation_only;
        self.calib = Some(calib::start(self.link.clone(), self.proj.optics().clone(), self.proj.scan.settle_ms.max(50.0), self.proj.scan.back_um, orientation_only));
    }

    /// White balance from the live picture: its average made grey.
    pub fn auto_white(&mut self) {
        let mean = self.live_pic.as_ref().and_then(|(_, p)| {
            let b = p.pyr.base();
            b.mean(0, 0, b.w, b.h)
        });
        match mean {
            Some(c) if c.iter().all(|v| *v > 8.0) => {
                let wb = self.proj.wb;
                let grey = (c[0] + c[1] + c[2]) / 3.0;
                let g = [wb[0] * grey / c[0], wb[1] * grey / c[1], wb[2] * grey / c[2]];
                let g = g.map(|v| v / g[1]);
                self.set_white(g);
                self.message = format!("white balance R {:.3}  G 1  B {:.3} (from the live picture)", g[0], g[2]);
            }
            _ => self.message = "white balance: no live picture (or too dark)".into(),
        }
    }

    /// Flat field for the objective on now: nine frames around here, half a field apart.
    pub fn start_flat(&mut self) {
        self.flat_job = Some(flat::start(self.link.clone(), self.proj.optics().clone(), self.proj.scan.settle_ms.max(50.0), self.proj.scan.back_um));
        self.message = "flat field: 9 frames around here...".into();
    }

    /// A corner of the substrate is on the crosshair; `name`: which, as the operator sees the substrate.
    pub fn start_corner(&mut self, name: [f64; 2]) {
        self.corner = None;
        self.corner_job = Some((name, corner::start(self.link.clone(), self.proj.optics().clone(), self.proj.scan.settle_ms.max(50.0), self.proj.scan.back_um)));
        self.message = "corner: 3 frames...".into();
    }

    fn poll_corner(&mut self) {
        let Some((name, j)) = &self.corner_job else { return };
        let r = j.lock().unwrap().result.take();
        let Some(r) = r else { return };
        let name = *name;
        self.corner_job = None;
        match r {
            Ok(c) => {
                if self.proj.optics().m != c.m {
                    self.proj.optics_mut().m = c.m;
                    self.proj.optics_mut().profile_path = None;
                    self.thumbs.clear();
                    self.changed();
                }
                self.corner = Some((name, c));
                self.corner_shown = false;
                self.follow = true;
                self.message = "corner found: now Controls, Show me (the stage goes 1 mm along the red edge and back)".into();
                self.controls_open = true;
            }
            Err(e) => self.message = format!("corner: {e}"),
        }
    }

    /// The stage goes 1 mm along the corner's red edge and back, slowly enough to be seen: does the substrate
    /// go left-right or towards / away from the operator?
    pub fn corner_show(&mut self) {
        let Some((_, c)) = &self.corner else { return };
        let e = c.edges()[0];
        let d = 1000.0;
        self.link.send(serde_json::json!({"cmd": "move", "dx": e[0] * d, "dy": e[1] * d}));
        self.link.send(serde_json::json!({"cmd": "move", "dx": -e[0] * d, "dy": -e[1] * d}));
        self.corner_shown = true;
    }

    /// The operator says which edge of the corner runs left-right for them (0 red, 1 blue): the screen is turned
    /// and mirrored to show the substrate as they see it, the arrows set the same way.
    pub fn corner_answer(&mut self, horizontal: usize) {
        let Some((name, c)) = self.corner.take() else { return };
        self.corner_shown = false;
        let [r, u] = corner::right_up(&c, name, horizontal);
        // the screen: right on the screen = right for the operator, up = up (screen y grows downwards)
        let mut best = (f64::MIN, (false, false, false, 0));
        for swap in [false, true] {
            for fx in [false, true] {
                for fy in [false, true] {
                    for rot in 0..4 {
                        let v = picture::View { center: [0.0, 0.0], scale: 1.0, rect: egui::Rect::ZERO, flip_x: fx, flip_y: fy, swap, turn: (rot as f64 * 90.0 + self.proj.sample().turn_deg).to_radians() };
                        let (a, b) = (v.dir_to_screen(r), v.dir_to_screen(u));
                        let score = a[0] / geom::len(a) - b[1] / geom::len(b);
                        if score > best.0 + 1e-9 {
                            best = (score, (swap, fx, fy, rot));
                        }
                    }
                }
            }
        }
        let (swap, fx, fy, rot) = best.1;
        (self.swap, self.flip_x, self.flip_y, self.view_rot) = (swap, fx, fy, rot);
        // the arrows: right / up for the operator; the stage itself moves the other way to the view
        let sign = if self.arrows_move_stage { -1.0 } else { 1.0 };
        self.arrow_dirs = Some([geom::mul(r, sign), geom::mul(u, sign)]);
        (self.arrow_swap, self.arrow_rev_x, self.arrow_rev_y) = (false, false, false);
        self.taught = [None, None];
        self.fit = true;
        self.message = format!(
            "set from the corner: the screen shows the substrate as you see it; the arrows move {}",
            if self.arrows_move_stage { "the stage the way they point" } else { "the view the way they point" }
        );
    }

    /// The scale at z - dz, z, z + dz: how much the picture grows with focus.
    pub fn start_zscale(&mut self) {
        let dz = self.proj.scan.zscale_dz_um;
        self.zcal = Some(calib::start_zscale(self.link.clone(), self.proj.optics().clone(), self.proj.scan.settle_ms.max(50.0), self.proj.scan.back_um, dz));
        self.message = format!("scale vs focus: 9 frames at z -{dz}, 0, +{dz} um...");
    }

    fn poll_zcal(&mut self) {
        let Some(j) = &self.zcal else { return };
        let r = j.lock().unwrap().result.take();
        let Some(r) = r else { return };
        self.zcal = None;
        match r {
            Ok((a, k)) => {
                self.proj.optics_mut().scale_per_um = a;
                self.act("calibrated", json!({"kind": "scale vs focus", "objective": self.proj.optics().objective, "ppm_per_um": a * 1e6}));
                self.message = format!(
                    "scale vs focus for {}: {:+.1} ppm per um (px/um {:.5}, {:.5}, {:.5} at -dz, 0, +dz); each frame of a scan is corrected to the scan's start",
                    self.proj.optics().objective, a * 1e6, k[0], k[1], k[2]
                );
                self.changed();
            }
            Err(e) => self.message = format!("scale vs focus: {e}"),
        }
    }

    /// The objective's flat field off (its file stays).
    pub fn flat_off(&mut self) {
        let o = self.proj.optics_mut();
        o.flat = None;
        o.flat_file = None;
        self.message = format!("flat field for {} off", self.proj.optics().objective);
        self.changed();
    }

    fn poll_flat(&mut self) {
        let Some(j) = &self.flat_job else { return };
        let r = j.lock().unwrap().result.take();
        let Some(r) = r else { return };
        self.flat_job = None;
        match r {
            Ok(f) => {
                let name = format!("flat/{}.flat", export::layer_name(&self.proj.optics().objective));
                match f.save(&self.proj.path(&name)) {
                    Ok(()) => {
                        self.message = format!("flat field for {}: the edges get up to {:.0} % brighter; used for live pictures and scans from now on", self.proj.optics().objective, (1.0 / f.min as f64 - 1.0) * 100.0);
                        self.act("calibrated", json!({"kind": "flat field", "objective": self.proj.optics().objective}));
                        let o = self.proj.optics_mut();
                        o.flat = Some(Arc::new(f));
                        o.flat_file = Some(name);
                        self.changed();
                    }
                    Err(e) => self.message = format!("flat field: {e}"),
                }
            }
            Err(e) => self.message = format!("flat field: {e}"),
        }
    }

    fn poll_calibration(&mut self) {
        let Some(c) = &self.calib else { return };
        let r = c.lock().unwrap().result.clone();
        if let Some(r) = r {
            self.calib = None;
            match r {
                Ok(f) if self.calib_orientation => {
                    // only the straight way it is turned or mirrored, and the scale: no small tilt
                    let f = calib::Fit { m: geom::Optics::straight(f.m), ..f };
                    self.proj.optics_mut().m = f.m;
                    self.proj.optics_mut().profile_path = None;
                    let [a, b, c, d] = f.m;
                    let mirror = a * d - b * c < 0.0;
                    let ang = c.atan2(a).to_degrees();
                    self.message = format!("orientation: camera turned {ang:.1} deg{} against the stage, {:.4} um/px ({} features)",
                        if mirror { ", mirrored" } else { "" }, self.proj.optics().um_per_px(), f.matches);
                    self.thumbs.clear();
                    self.changed();
                }
                Ok(f) => {
                    self.proj.optics_mut().m = f.m;
                    self.proj.optics_mut().k = f.k;
                    self.proj.optics_mut().k3 = f.k3;
                    self.proj.optics_mut().p = f.p;
                    self.proj.optics_mut().calib_rms_px = Some(f.rms_px);
                    self.act("calibrated", json!({"kind": "optics", "objective": self.proj.optics().objective, "k": f.k, "rms_px": f.rms_px}));
                    self.proj.optics_mut().profile_path = None;
                    self.message = format!(
                        "optics calibrated on {} features: {:.4} um/px, distortion k1 {:+.4} k2 {:+.4} k3 {:+.4} p1 {:+.5} p2 {:+.5}; residual {:.2} px (without distortion {:.2} px)",
                        f.matches, self.proj.optics().um_per_px(), f.k[0], f.k[1], f.k3, f.p[0], f.p[1], f.rms_px, f.rms_plain_px
                    );
                    self.thumbs.clear();
                    self.changed();
                }
                Err(e) => self.message = format!("calibration: {e}"),
            }
        }
    }

    /// Every map of the sample has a small copy (overview) in memory; the whole map only while it is looked at
    /// closely or Align works on it. Whole maps are read two at a time and leave again (the least recently used
    /// first) when together they pass the budget (MC_MAP_MB, 2500 MB): a hundred selections stay light.
    fn load_maps(&mut self) {
        let sel_maps: std::collections::HashSet<String> = self.proj.sample().selections.iter().filter_map(|s| s.best_scan().and_then(|sc| sc.map.clone())).collect();
        if self.maps.keys().any(|k| !sel_maps.contains(k)) || self.overviews.keys().any(|k| !sel_maps.contains(k)) {
            self.maps.retain(|k, _| sel_maps.contains(k));
            self.overviews.retain(|k, _| sel_maps.contains(k));
            self.map_raw.retain(|k, _| sel_maps.contains(k));
            self.map_size.retain(|k, _| sel_maps.contains(k));
        }
        let full: std::collections::HashSet<String> = self.want_full.iter().chain(self.need.iter()).filter(|m| sel_maps.contains(*m)).cloned().collect();
        for m in &full {
            self.map_used.insert(m.clone(), self.frame_no);
        }
        // whole maps asked for first, then overviews
        let mut reqs: Vec<(String, bool)> = full.iter().filter(|m| !self.maps.contains_key(*m)).map(|m| (m.clone(), true)).collect();
        reqs.extend(sel_maps.iter().filter(|m| !self.overviews.contains_key(*m)).map(|m| (m.clone(), false)));
        for (m, whole) in reqs {
            if self.loading.len() >= 2 {
                break;
            }
            if self.loading.contains_key(&m) || self.map_failed.contains(&m) {
                continue;
            }
            self.loading.insert(m.clone(), ());
            let dir = self.proj.path(&m);
            let tx = self.load_tx.clone();
            let wb = self.proj.wb;
            let max_px = self.map_max_px;
            std::thread::spawn(move || {
                let r = (|| -> Result<Loaded, String> {
                    let (w, h, raw, _, man) = scan::load_manifest(&dir)?;
                    let drawing = scan::drawing_of(&man);
                    let small = scan::read_overview(&dir);
                    if !whole {
                        if let Some((mut o, k)) = small {
                            o.balance(wb);
                            return Ok(Loaded { raw, size: (w, h), over: (Arc::new(Pyramid::new(o)), k), full: None, div: 1, drawing });
                        }
                    }
                    let (mut img, _, _, div) = scan::load_map_max(&dir, max_px)?;
                    let (mut o, k) = match small {
                        Some(x) => x,
                        None => {
                            // made once, kept beside the map (its factor counted in the map's full pixels)
                            let (o, k) = scan::make_overview(&img);
                            let k = k * div as f64;
                            let _ = scan::write_overview(&dir, &o, k);
                            (o, k)
                        }
                    };
                    o.balance(wb);
                    img.balance(wb);
                    Ok(Loaded { raw, size: (w, h), over: (Arc::new(Pyramid::new(o)), k), full: whole.then(|| Arc::new(Pyramid::new(img))), div, drawing })
                })();
                let _ = tx.send((m, r));
            });
        }
        while let Ok((m, r)) = self.load_rx.try_recv() {
            self.loading.remove(&m);
            match r {
                Ok(l) => {
                    self.map_raw.insert(m.clone(), l.raw);
                    match &l.drawing {
                        Some(d) => {
                            self.map_drawing.insert(m.clone(), d.clone());
                        }
                        None => {
                            self.map_drawing.remove(&m);
                        }
                    }
                    self.map_size.insert(m.clone(), l.size);
                    let k = l.over.1;
                    let a = l.raw.0;
                    let over_place = geom::Affine([a[0] * k, a[1] * k, a[2], a[3] * k, a[4] * k, a[5]]);
                    self.overviews.insert(m.clone(), (Picture::new(&format!("o:{m}"), l.over.0, over_place), k));
                    if let Some(p) = l.full {
                        self.map_used.insert(m.clone(), self.frame_no);
                        self.map_div.insert(m.clone(), l.div);
                        if l.div > 1 {
                            self.message = format!("map {m}: {} x {} px, shown at 1/{} of its resolution (memory; MC_MAP_MPX)", l.size.0, l.size.1, l.div);
                        }
                        let place = self.px_place(&m, l.raw);
                        self.maps.insert(m.clone(), Picture::new(&m, p, place));
                    }
                }
                Err(e) => {
                    self.message = format!("map {m}: {e}");
                    self.map_failed.insert(m);
                }
            }
        }
        // over the budget: the whole maps not needed now leave, the longest unused first
        let bytes = |p: &Picture| p.size().0 as f64 * p.size().1 as f64 * 4.0;
        let mut total: f64 = self.maps.values().map(bytes).sum();
        if total > self.map_budget {
            let mut idle: Vec<(u64, String)> = self.maps.keys().filter(|m| !full.contains(*m)).map(|m| (self.map_used.get(m).copied().unwrap_or(0), m.clone())).collect();
            idle.sort();
            for (_, m) in idle {
                if total <= self.map_budget {
                    break;
                }
                if let Some(p) = self.maps.remove(&m) {
                    total -= bytes(&p);
                }
            }
        }
        self.want_full.clear();
    }

    /// Every map out of memory (another project, a new white balance): read again as needed.
    pub fn forget_maps(&mut self) {
        self.maps.clear();
        self.overviews.clear();
        self.map_raw.clear();
        self.map_size.clear();
        self.map_failed.clear();
    }

    /// Finished scans: record them in the project, load their maps; their frames go into the preview.
    fn poll_jobs(&mut self) {
        self.cal_runs.retain(|c| c.lock().unwrap().done.as_ref().is_none_or(|r| r.is_err()) || self.gate_view.is_some());
        let mut finished = vec![];
        let mut asked: Option<String> = None;
        let reshoot: Vec<(u32, geom::Rect, String)> = vec![];
        for (k, j) in self.jobs.iter().enumerate() {
            let mut jb = j.lock().unwrap();
            if jb.phase != scan::Phase::Scanning && jb.scan_s.is_none() && jb.done > 0 {
                let t = jb.started.elapsed().as_secs_f64();
                jb.scan_s = Some(t);
                self.sec_per_frame = 0.7 * self.sec_per_frame + 0.3 * t / jb.done as f64;
                timing_save(self.sec_per_frame, self.stitch_per_frame);
            }
            if let Some(q) = jb.ask.take() {
                asked = Some(q);
            }
            for (p, rgb, div) in jb.thumbs.drain(..) {
                self.thumbs.push(thumb_picture(&self.proj.optics(), p, rgb, div, self.proj.optics().zoom(), self.thumbs.len()));
            }
            if matches!(jb.phase, scan::Phase::Done | scan::Phase::Failed(_) | scan::Phase::Stopped) {
                if let (scan::Phase::Done, Some(t)) = (&jb.phase, jb.stitch_at) {
                    if jb.done > 0 {
                        // up to the summary window: the operator's time there is not the stitch's
                        let end = jb.summary_at.map(|s| s.duration_since(t).as_secs_f64()).unwrap_or_else(|| t.elapsed().as_secs_f64());
                        let x = end / jb.done as f64;
                        // the first real stitch replaces the guess outright; later ones are averaged in
                        self.stitch_per_frame = if self.stitch_learned { 0.6 * self.stitch_per_frame + 0.4 * x } else { x };
                        self.stitch_learned = true;
                        timing_save(self.sec_per_frame, self.stitch_per_frame);
                    }
                }
                finished.push(k);
            }
        }
        if let Some(q) = asked {
            self.set_pause(true);
            self.message = q;
        }
        // regions MStitchX wants again: one selection each (its own map, kept beside the first), in the queue
        // (Play starts it); near ones of the same selection merged
        let mut merged: Vec<(u32, geom::Rect, String)> = vec![];
        for (id, r, why) in reshoot {
            if let Some(m) = merged.iter_mut().find(|m| m.0 == id && m.1.x0 <= r.x1 + 5.0 && r.x0 <= m.1.x1 + 5.0 && m.1.y0 <= r.y1 + 5.0 && r.y0 <= m.1.y1 + 5.0) {
                m.1 = geom::Rect { x0: m.1.x0.min(r.x0), y0: m.1.y0.min(r.y0), x1: m.1.x1.max(r.x1), y1: m.1.y1.max(r.y1) };
            } else {
                merged.push((id, r, why));
            }
        }
        // selections are made only by the operator: frames that did not come right are taken again by the scan
        // itself (the pass back along the snake), nothing is queued
        let _ = merged;
        for k in finished.into_iter().rev() {
            let j = self.jobs.remove(k);
            let jb = j.lock().unwrap();
            let rel = |p: &std::path::Path| p.strip_prefix(&self.proj.folder).unwrap_or(p).to_string_lossy().into_owned();
            let entry = project::Scan {
                mode: jb.mode,
                frames: rel(&jb.frames_dir),
                map: (jb.phase == scan::Phase::Done).then(|| rel(&jb.map_dir)),
                n_frames: jb.done,
                when: now_text(),
                variant: jb.variant.clone(),
                note: match &jb.phase {
                    scan::Phase::Failed(e) => e.clone(),
                    scan::Phase::Stopped => "stopped".into(),
                    _ => jb.warning.clone().unwrap_or_default(),
                },
            };
            self.message = match &jb.phase {
                scan::Phase::Done => match &jb.warning {
                    None => format!("{} scan done: {} frames", jb.mode.label(), jb.done),
                    Some(w) => format!("{} scan done, {w}", jb.mode.name()),
                },
                scan::Phase::Failed(e) => format!("scan failed: {e}"),
                _ => "scan stopped".into(),
            };
            let id = jb.selection;
            if jb.phase == scan::Phase::Done {
                let sel_name = self.proj.sample().selections.iter().find(|s| s.id == id).map(|s| (s.name.clone(), s.objective.clone()));
                let (name, objective) = sel_name.unwrap_or_default();
                let o = self.proj.objectives.iter().find(|o| o.objective == objective).cloned().unwrap_or_else(|| self.proj.optics().clone());
                let mut v = summary::scan_part(jb.frames_dir.parent().unwrap_or(&jb.frames_dir));
                v["selection"] = json!(name);
                v["selection_id"] = json!(id);
                v["sample"] = json!(self.proj.sample().name);
                v["mode"] = json!(jb.mode.name());
                v["objective"] = json!(objective);
                v["when"] = json!(now_text());
                v["frames"] = json!(jb.done);
                v["scan_s"] = json!(jb.scan_s);
                v["stitch_s"] = json!(jb.stitch_at.map(|t| t.elapsed().as_secs_f64()));
                v["optics"] = json!({"um_per_px": o.um_per_px(), "k": o.k, "calib_rms_px": o.calib_rms_px, "flat": o.flat.is_some()});
                if let Ok(d) = std::fs::read(jb.map_dir.join("metrics.json")) {
                    if let Ok(m) = serde_json::from_slice::<serde_json::Value>(&d) {
                        v["mstitch"] = m;
                    }
                }
                if let Some(var) = &jb.variant {
                    v["round"] = json!(var);
                }
                summary::write(&jb.map_dir, &v);
            }
            let group = jb.variant.as_ref().map(|v| v.group.clone());
            let round = jb.variant.as_ref().map(|v| v.round);
            let what = match &jb.phase {
                scan::Phase::Done => "scan done",
                scan::Phase::Failed(_) => "scan failed",
                _ => "scan stopped",
            };
            let sel_name = self.proj.sample().selections.iter().find(|s| s.id == id).map(|s| s.name.clone()).unwrap_or_default();
            self.act(what, json!({"selection": sel_name, "selection_id": id, "mode": jb.mode.name(), "frames": jb.done, "scan_s": jb.scan_s,
                "stitch_s": jb.stitch_at.map(|t| t.elapsed().as_secs_f64()), "map": entry.map, "note": entry.note}));
            let mode = jb.mode;
            drop(jb);
            if let Some(k) = self.proj.running.iter().position(|t| t.selection == id && t.mode == mode && t.round.as_ref().map(|r| r.1) == round) {
                self.proj.running.remove(k);
            }
            self.finished = Some(chrono::Local::now().format("%H:%M").to_string());
            if let Some(s) = self.proj.selection_mut(id) {
                // a new map: Align's correction was for the old one
                if entry.map.is_some() {
                    // placed anew, by itself
                    s.fix = None;
                    s.aligned = false;
                    s.manual = false;
                    self.align_failed.remove(&id);
                }
                let fresh = entry.map.is_some();
                s.scans.push(entry);
                if fresh {
                    // the new map is the one shown
                    s.shown = None;
                }
                // a new map: onto the lattice by itself
                self.auto_align |= fresh;
                // the list's order is the user's: a new map keeps its selection where it is
            }
            self.changed();
            // the last round of a group: vote
            if let Some(g) = group {
                self.vote(id, &g);
            }
        }
    }

    pub fn scan_settings(&self, sel: &project::Selection, mode: project::Mode) -> scan::Settings {
        scan::Settings {
            variant: None,
            optics: self.proj.optics_of(&sel).clone(),
            // a draft: its own (small) overlap, an overview; quality: the precise one
            overlap: if mode == project::Mode::Quick { self.proj.scan.overlap_quick } else { self.proj.scan.overlap_quality },
            settle_ms: self.proj.scan.settle_ms,
            back_um: self.proj.scan.back_um,
            step_um: self.proj.step_um,
            mstitch: self.proj.scan.mstitch.clone(),
            wb: self.proj.wb,
            focus: {
                let marks = self.proj.sample().focus_marks.get(&self.proj.optics_of(sel).objective).cloned().unwrap_or_default();
                let sc = &self.proj.scan;
                // focus points set for this objective: z comes from them, the autofocus is off (the two would
                // pull against each other)
                focus::Settings { on: sc.autofocus && marks.is_empty(), drop: sc.focus_drop, max_um: sc.focus_max_um, settle_ms: 0.0, window_um: sc.focus_window_um, mode: sc.focus_mode, dof_um: focus::dof_um(&self.proj.optics_of(sel).objective), marks, coarse_um: sc.focus_coarse_um, fine_um: sc.focus_fine_um, every: sc.focus_every, gate: sc.focus_gate, retries: sc.focus_retries, ask: sc.focus_ask, metric: sc.focus_metric, k_cut: sc.k_cut(&self.proj.optics_of(sel).objective), z_motor_um: self.proj.step_um }
            },
            surface: Some(self.proj.path("surface.csv")),
            // the lattice's crosses steer the frames gently (MStitch 0.6.10+): where overlaps are sure (objects in
            // them) the overlaps decide; over bare substrate, where a frame is held by nothing but the stage (some
            // 0.5 - 1 um at 100x), its crosses put it where the lithography says, so distances across the map are
            // the drawing's. Given where this map's frames are (its fix undone); MStitch takes out the common
            // offset, so the map is still placed as a whole afterwards
            anchors: {
                let back = sel.fix.map(|f| f.inverse());
                self.anchors_for(sel).into_iter().map(|p| back.map_or(p, |b| b.apply(p))).collect()
            },
            anchor_radius_um: self.proj.sample().lattice.as_ref().map(|l| self.proj.sample().cross_radius_um(l)).unwrap_or(10.0),
            reference: self.reference_for(sel),
            design: self.design_for(sel),
            average: self.proj.scan.average_frames.max(1),
            lattice: self.proj.sample().substrate_lattice.clone(),
            limits: self.proj.scan.limit_args(),
            ambient: self.ambient.clone(),
            blend: self.proj.scan.blend_seams,
            crop: self.proj.scan.crop_rect,
            drawing: self.drawing_for(sel),
        }
    }

    /// A map MStitch placed on the drawing, with the crosses named through the sample's lattice: its fix
    /// (stage of its scan -> where it belongs), from its pixels' place in the drawing back through the lattice.
    pub fn drawn_fix(&self, map: &str, raw: geom::Affine, l: &geom::Lattice) -> Option<geom::Affine> {
        let (dpx, q) = self.map_drawing.get(map)?;
        if q["bundle_numbering"].as_str() != Some("lattice") {
            return None;
        }
        let d = self.proj.sample().design.as_ref()?;
        // map px -> drawing -> lattice (i, j) -> stage, at three points: an affine
        let f = |p: P2| {
            let x = dpx.apply(p);
            l.at(1.0 + (x[0] - d.origin[0] - 0.1) / d.pitch[0], 1.0 + (x[1] - d.origin[1] - 0.1) / d.pitch[1])
        };
        let (o, ex, ey) = (f([0.0, 0.0]), f([1.0, 0.0]), f([0.0, 1.0]));
        let to_place = geom::Affine([ex[0] - o[0], ey[0] - o[0], o[0], ex[1] - o[1], ey[1] - o[1], o[1]]);
        // fix: the scan's stage -> place = to_place after raw undone
        Some(raw.inverse().then(&to_place))
    }

    /// The drawing for MStitch to find and name the crosses itself and place every frame in the drawing's
    /// coordinates: the sample's built-in drawing; where the sample lies on the stage from its lattice, if it
    /// has one (stage of this scan -> this selection's fix -> lattice (i, j) -> the drawing's cross (i, j)).
    pub fn drawing_for(&self, sel: &project::Selection) -> Option<scan::DrawingRef> {
        let smp = self.proj.sample();
        let d = smp.design.as_ref()?;
        let key = crate::litho::key(&d.name)?;
        let n = d.n;
        let mut lo = [d.origin[0] - 30.0, d.origin[1] - 30.0];
        let mut hi = [d.origin[0] + (n[0] as f64 - 1.0) * d.pitch[0] + 30.0, d.origin[1] + (n[1] as f64 - 1.0) * d.pitch[1] + 30.0];
        let prior = smp.true_lattice().map(|l| {
            let fix = sel.fix.unwrap_or(geom::Affine::ID);
            let f = |p: P2| {
                let c = l.coords(fix.apply(p));
                [d.origin[0] + (c[0] - 1.0) * d.pitch[0] + 0.1, d.origin[1] + (c[1] - 1.0) * d.pitch[1] + 0.1]
            };
            let (o, ex, ey) = (f([0.0, 0.0]), f([1.0, 0.0]), f([0.0, 1.0]));
            geom::Affine([ex[0] - o[0], ey[0] - o[0], o[0], ex[1] - o[1], ey[1] - o[1], o[1]])
        });
        if let Some(a) = prior {
            // only the part over this selection (and a field round it): the file stays small
            let r = &sel.rect;
            let fw = self.proj.optics_of(sel).field_um();
            let c = [[r.x0 - fw[0], r.y0 - fw[1]], [r.x1 + fw[0], r.y0 - fw[1]], [r.x0 - fw[0], r.y1 + fw[1]], [r.x1 + fw[0], r.y1 + fw[1]]].map(|p| a.apply(p));
            lo = [c.iter().map(|p| p[0]).fold(f64::MAX, f64::min) - 20.0, c.iter().map(|p| p[1]).fold(f64::MAX, f64::min) - 20.0];
            hi = [c.iter().map(|p| p[0]).fold(f64::MIN, f64::max) + 20.0, c.iter().map(|p| p[1]).fold(f64::MIN, f64::max) + 20.0];
        }
        Some(scan::DrawingRef { key, name: d.name.clone(), origin: d.origin, pitch: d.pitch, n: [n[0] as usize, n[1] as usize], lo, hi, stage_to_drawing: prior })
    }

    /// The sample's drawing over this selection (built-in drawings only), to pin the frames that show its marks:
    /// drawing um -> stage by the lattice (cross (i, j) of the drawing at lattice node (i, j)), then this
    /// selection's fix undone; rendered at twice the camera's pixel.
    pub fn design_for(&self, sel: &project::Selection) -> Option<scan::DesignRef> {
        let smp = self.proj.sample();
        let d = smp.design.as_ref()?;
        let key = crate::litho::key(&d.name)?;
        let l = smp.true_lattice()?;
        // drawing (x, y) -> lattice (1 + (x - ox) / px, 1 + (y - oy) / py) -> stage
        let (sa, sb) = ([l.a[0] / d.pitch[0], l.a[1] / d.pitch[0]], [l.b[0] / d.pitch[1], l.b[1] / d.pitch[1]]);
        let o = l.at(1.0 - d.origin[0] / d.pitch[0], 1.0 - d.origin[1] / d.pitch[1]);
        let to_stage = geom::Affine([sa[0], sb[0], o[0], sa[1], sb[1], o[1]]);
        let undo = sel.fix.map(|fx| fx.inverse()).unwrap_or(geom::Affine::ID);
        let opt = self.proj.optics_of(sel);
        let f = opt.field_um();
        let r = &sel.rect;
        Some(scan::DesignRef {
            key,
            to_scan: to_stage.then(&undo),
            area: geom::Rect { x0: r.x0 - f[0], y0: r.y0 - f[1], x1: r.x1 + f[0], y1: r.y1 + f[1] },
            um_per_px: 2.0 * opt.um_per_px(),
        })
    }

    /// The map to pin this selection's frames to: another shown selection's map of the same place, by an
    /// objective at least twice as coarse (so each of its frames held crosses and it sits true on the lattice),
    /// placed (aligned or moved by hand), covering the most of this selection. Its stage coordinates go to this
    /// scan's by its fix, then this selection's fix undone.
    pub fn reference_for(&self, sel: &project::Selection) -> Option<scan::RefMap> {
        let own = self.proj.optics_of(sel).um_per_px();
        let r = &sel.rect;
        let f = self.proj.optics_of(sel).field_um();
        // the selection's rectangle is where it was scanned (this scan's stage coordinates); compared with the
        // others where it stands now (moved by its fix)
        let want = geom::Rect { x0: r.x0 - f[0], y0: r.y0 - f[1], x1: r.x1 + f[0], y1: r.y1 + f[1] };
        let c0 = r.center();
        let ds = sel.fix.map(|fx| geom::sub(fx.apply(c0), c0)).unwrap_or([0.0, 0.0]);
        let now = geom::Rect { x0: want.x0 + ds[0], y0: want.y0 + ds[1], x1: want.x1 + ds[0], y1: want.y1 + ds[1] };
        let cover = |o: &geom::Rect| ((now.x1.min(o.x1) - now.x0.max(o.x0)).max(0.0)) * ((now.y1.min(o.y1) - now.y0.max(o.y0)).max(0.0));
        let best = self.proj.sample().selections.iter()
            .filter(|o| o.id != sel.id && o.visible && (o.aligned || o.manual) && !self.align_failed.contains(&o.id))
            .filter(|o| self.proj.optics_of(o).um_per_px() >= 2.0 * own)
            .filter_map(|o| {
                let m = o.best_scan()?.map.clone()?;
                // where its map stands now (its fix moves its rectangle with it)
                let c0 = o.rect.center();
                let d = o.fix.map(|fx| geom::sub(fx.apply(c0), c0)).unwrap_or([0.0, 0.0]);
                let at = geom::Rect { x0: o.rect.x0 + d[0], y0: o.rect.y0 + d[1], x1: o.rect.x1 + d[0], y1: o.rect.y1 + d[1] };
                let c = cover(&at);
                (c > 0.25 * (r.x1 - r.x0) * (r.y1 - r.y0)).then_some((c, o, m))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))?;
        let (_, o, m) = best;
        let undo = sel.fix.map(|fx| fx.inverse()).unwrap_or(geom::Affine::ID);
        let to_scan = o.fix.unwrap_or(geom::Affine::ID).then(&undo);
        Some(scan::RefMap { dir: self.proj.path(&m), to_scan, area: want })
    }

    /// The lattice's crosses around a selection (half a field more on each side), at their true places.
    pub fn anchors_for(&self, sel: &project::Selection) -> Vec<P2> {
        let Some(l) = self.proj.sample().true_lattice() else { return vec![] };
        let f = self.proj.optics_of(sel).field_um();
        let r = &sel.rect;
        let big = geom::Rect { x0: r.x0 - f[0] / 2.0, y0: r.y0 - f[1] / 2.0, x1: r.x1 + f[0] / 2.0, y1: r.y1 + f[1] / 2.0 };
        let c = big.corners().map(|q| l.coords(q));
        let (i0, i1) = (c.iter().map(|q| q[0]).fold(f64::MAX, f64::min).floor() as i32, c.iter().map(|q| q[0]).fold(f64::MIN, f64::max).ceil() as i32);
        let (j0, j1) = (c.iter().map(|q| q[1]).fold(f64::MAX, f64::min).floor() as i32, c.iter().map(|q| q[1]).fold(f64::MIN, f64::max).ceil() as i32);
        let mut v = vec![];
        for j in j0..=j1 {
            for i in i0..=i1 {
                let p = l.at(i as f64, j as f64);
                if big.contains(p) {
                    v.push(p);
                }
            }
        }
        v
    }

    /// Pause (the scan running waits between two frames, the queue waits) or go on.
    pub fn set_pause(&mut self, p: bool) {
        self.paused = p;
        for j in &self.jobs {
            j.lock().unwrap().pause = p;
        }
        self.act(if p { "paused" } else { "resumed" }, json!({}));
    }

    /// One line in the project's activity.jsonl (the lab journal's history and the statistics).
    pub fn act(&self, what: &str, extra: serde_json::Value) {
        let mut v = extra;
        if !v.is_object() {
            v = json!({});
        }
        v["sample"] = json!(self.proj.sample().name);
        v["user"] = json!(self.link_name.clone());
        activity::log(&self.proj.folder, what, v);
    }

    pub fn queue_signature(&self) -> String {
        format!("{:?}{}", self.queue, self.paused)
    }

    /// The view and arrows of this project, as saved in it.
    fn view_json(&self) -> serde_json::Value {
        json!({"flip_x": self.flip_x, "flip_y": self.flip_y, "swap": self.swap, "arrow_swap": self.arrow_swap,
               "arrow_rev_x": self.arrow_rev_x, "arrow_rev_y": self.arrow_rev_y, "arrow_dirs": self.arrow_dirs,
               "view_rot": self.view_rot, "arrows_move_stage": self.arrows_move_stage, "arrow_frac": self.arrow_frac})
    }

    pub fn apply_view(&mut self, v: &serde_json::Value) {
        let b = |k: &str, d: bool| v[k].as_bool().unwrap_or(d);
        self.flip_x = b("flip_x", self.flip_x);
        self.flip_y = b("flip_y", self.flip_y);
        self.swap = b("swap", self.swap);
        self.arrow_swap = b("arrow_swap", self.arrow_swap);
        self.arrow_rev_x = b("arrow_rev_x", self.arrow_rev_x);
        self.arrow_rev_y = b("arrow_rev_y", self.arrow_rev_y);
        self.arrows_move_stage = b("arrows_move_stage", self.arrows_move_stage);
        if let Ok(d) = serde_json::from_value(v["arrow_dirs"].clone()) {
            self.arrow_dirs = d;
        }
        if let Some(r) = v["view_rot"].as_i64() {
            self.view_rot = r as _;
        }
        if let Some(f) = v["arrow_frac"].as_f64() {
            self.arrow_frac = f as _;
        }
    }

    /// MStitch checked at start (installed or updated when needed) and on Settings' button.
    pub fn setup_mstitch(&mut self, force: bool) {
        if self.mstitch_setup.is_none() {
            self.mstitch_setup = Some(mstitch_setup::start(self.proj.scan.mstitch.clone(), force));
        }
    }

    fn poll_mstitch(&mut self) {
        if self.frame_no == 2 && self.mstitch_setup.is_none() {
            self.setup_mstitch(false);
        }
        let Some(st) = self.mstitch_setup.clone() else { return };
        let done = st.lock().unwrap().done.take();
        if let Some(r) = done {
            self.mstitch_setup = None;
            match r {
                Ok((cmd, what)) => {
                    if cmd != self.proj.scan.mstitch {
                        self.proj.scan.mstitch = cmd.clone();
                        self.changed();
                    }
                    let fresh = what.contains("updated") || what.contains("installed");
                    self.mstitch_note = what;
                    if fresh {
                        self.restitch_failed();
                    }
                }
                Err(e) => {
                    self.mstitch_note = format!("MStitch could not be set up: {e}");
                    self.message = self.mstitch_note.clone();
                }
            }
        }
    }

    /// Which way the drawing's Y turns from its X on the stage: the map round the signed crosses compared with
    /// the drawing there, the lattice one way and mirrored (the numbers by each cross are not symmetric). Two
    /// crosses in a row cannot tell, and a stage mirrored against the sample turned the drawing upside down in
    /// the export; now the lattice takes the hand the map shows. Crosses signed so that they contradict it
    /// (three or more, off a line): a warning, nothing changed.
    fn check_hand(&mut self) {
        let smp = self.proj.sample();
        let (Some(d), Some(l)) = (smp.design.clone(), smp.lattice.clone()) else { return };
        let Some(key) = litho::key(&d.name) else { return };
        let marks: Vec<(P2, [i32; 2])> = smp.crosses.iter().filter_map(|c| c.label.map(|k| (c.at, k))).collect();
        if marks.len() < 2 {
            return;
        }
        // the map the crosses are on
        let hand_now = smp.hand;
        let found = smp.selections.iter().filter(|s| marks.iter().any(|m| s.rect.contains(m.0))).find_map(|s| self.map_of(s).map(|(p, a)| (p.pyr.clone(), a, s.best_scan().and_then(|b| b.map.clone()).unwrap_or_default())));
        let Some((pyr, a, mname)) = found else { return };
        let k = format!("{marks:?}|{}|{mname}|{:?}|{}", d.name, a, hand_now.unwrap_or(0.0));
        if k == self.hand_key {
            return;
        }
        self.hand_key = k;
        let base = pyr.base();
        let inv = a.inverse();
        let grey = |p: P2| -> Option<f64> {
            let uv = inv.apply(p);
            base.sample(uv[0], uv[1]).map(|c| (c[0] as f64 + c[1] as f64 + c[2] as f64) / 3.0)
        };
        let crosses: Vec<[i32; 2]> = marks.iter().map(|m| m.1).take(8).collect();
        let score = |h: f64| -> Option<(f64, geom::Lattice)> {
            let lh = geom::Lattice::fit_square_hand(&marks, Some(h), true).ok()?;
            Some((litho::likeness(key, &d, &lh, &crosses, a.scale(), &grey)?, lh))
        };
        let (Some((sp, lp)), Some((sm, lm))) = (score(1.0), score(-1.0)) else {
            self.hand_note = None;
            return;
        };
        let (best, sb, so, lb) = if sp >= sm { (1.0, sp, sm, lp) } else { (-1.0, sm, sp, lm) };
        if sb < 0.25 || sb - so < 0.08 {
            self.hand_note = Some((format!("drawing vs map: {sp:.2} / mirrored {sm:.2}, cannot tell"), false));
            return;
        }
        let pitch = d.pitch[0].min(d.pitch[1]);
        if lb.rms_um > 0.25 * pitch {
            // the signed crosses themselves say the other hand: their numbers do not fit the drawing
            self.hand_note = Some((format!("the crosses' numbers are mirrored against the drawing (map {sb:.2} vs {so:.2}): check the Y (or X) numbers"), true));
            return;
        }
        self.hand_note = Some((format!("drawing vs map {sb:.2} (mirrored {so:.2}): lattice the drawing's way round"), false));
        if l.hand() != best || hand_now != Some(best) {
            let flip = l.hand() != best;
            let s = self.proj.sample_mut();
            s.hand = Some(best);
            if flip {
                s.auto_marks.clear();
                s.auto_for.clear();
            }
            let _ = s.refit();
            if flip {
                self.message = "the lattice was mirrored against the drawing (its numbers by the crosses say so): turned the right way round; export again".into();
            }
            self.changed();
        }
    }

    /// The objective's um/px corrected by the camera's scale against the drawing that a pinned stitch measured.
    pub fn correct_scale(&mut self, objective: &str, ppm: f64) {
        let Some(o) = self.proj.objectives.iter_mut().find(|o| o.objective == objective) else { return };
        let k = 1.0 + ppm * 1e-6;
        o.m = o.m.map(|v| v * k);
        o.profile_path = None;
        self.message = format!("{objective}: scale corrected by {ppm:+.0} ppm, now {:.5} um/px (scan again or Stitch again)", o.um_per_px());
        self.thumbs.clear();
        self.changed();
    }

    /// The last scan's frames of this selection stitched again into a new map (nothing scanned).
    /// What the operator might forget, done by itself, each for one stated reason and once:
    ///  * signed crosses of a selection changed -> that selection's map is placed anew by them;
    ///  * a map is new (scanned, stitched again, another one picked) -> it is placed, the others stay;
    ///  * nothing is stitched again by itself (only scans whose stitching failed, when MStitch is updated).
    /// Align moves each map at most once and wakes nothing up again: no loop.
    fn auto_work(&mut self) {
        let sigs = self.cross_signatures();
        if self.auto_sample != Some(self.proj.active) {
            // another sample (or the start): nothing changed, only what is looked at
            self.auto_sample = Some(self.proj.active);
            if let Ok(t) = std::fs::read(self.proj.path("align_crosses.json")) {
                if let Ok(m) = serde_json::from_slice::<HashMap<String, (P2, Option<P2>)>>(&t) {
                    for (k, v) in m {
                        self.cross_cache.entry(k).or_insert(v);
                    }
                }
            }
            self.cross_marks.clear();
            self.cross_trusted.clear();
            if let Ok(t) = std::fs::read(self.proj.path("align_overlaps.json")) {
                if let Ok(m) = serde_json::from_slice::<HashMap<String, Option<(P2, f64, f64)>>>(&t) {
                    for (k, v) in m {
                        self.edge_cache.entry(k).or_insert(v);
                    }
                }
            }
            if self.proj.sample().lattice.is_none() {
                let _ = self.proj.sample_mut().refit();
            }
            self.align_failed.clear();
            self.lattice_check = None;
            self.lattice_check_key.clear();
            self.cross_sigs = self.cross_signatures();
            let _ = sigs;
            self.auto_since = None;
            // maps never placed (an old project, a scan finished while away) are placed once
            self.auto_align = self.proj.sample().selections.iter().any(|s| s.visible && !s.aligned && !s.manual && s.best_scan().is_some());
            return;
        }
        if sigs != self.cross_sigs {
            let ids: Vec<u32> = sigs.keys().chain(self.cross_sigs.keys()).filter(|id| sigs.get(id) != self.cross_sigs.get(id)).copied().collect();
            for s in self.proj.sample_mut().selections.iter_mut().filter(|s| ids.contains(&s.id)) {
                s.manual = false;
            }
            for id in &ids {
                self.align_failed.remove(id);
            }
            self.cross_sigs = sigs;
            self.auto_since = Some(std::time::Instant::now());
        }
        // a moment after the last change: the operator may be signing more
        if self.auto_since.is_some_and(|t| t.elapsed().as_secs_f64() > 1.5) && !self.ctx_typing {
            self.auto_since = None;
            self.auto_align = true;
        }
        let working = self.jobs.iter().any(|j| !matches!(j.lock().unwrap().phase, scan::Phase::Done | scan::Phase::Failed(_) | scan::Phase::Stopped));
        if self.auto_align && !working && self.nudging.is_none() && self.auto_since.is_none() {
            // a step a frame (one map placed, or waiting for a map being read)
            self.auto_align = self.align_step();
        }
    }

    /// The scans whose stitching failed, stitched again (a newer MStitch came).
    pub fn restitch_failed(&mut self) {
        // failed, or with frames far from the rest (MStitch before 0.6.8 let a pair over bare substrate match
        // anywhere: the map repeated strips of the sample)
        let ids: Vec<u32> = self.proj.sample().selections.iter().filter(|s| s.scans.last().is_some_and(|sc| !sc.frames.is_empty() && (sc.map.is_none() || sc.note.contains("apart from the rest")))).map(|s| s.id).collect();
        for id in &ids {
            self.restitch(*id);
        }
        if !ids.is_empty() {
            self.message = format!("{}: {} map(s) stitched again (failed, or frames apart from the rest)", self.mstitch_note, ids.len());
        }
    }

    pub fn restitch(&mut self, id: u32) {
        // MStitch 2 deletes the frames once the map is made (they would fill the disk): a stitch is redone by
        // scanning again, with the parameters changed in its summary window
        if let Some(sel) = self.proj.sample().selections.iter().find(|s| s.id == id) {
            self.message = format!("{}: the frames are not kept after a stitch; scan it again (Scan)", sel.name);
        }
    }

    /// One round of a quality scan in several, each really different from the others: round 1 as usual; round 2
    /// column by column, a little more overlap, the grid shifted so the objects found so far sit well inside
    /// frames; round 3 from the far corner back, more overlap again, shifted elsewhere; further rounds go round
    /// these. A shift is never near one used before.
    pub fn start_round(&mut self, id: u32, group: String, k: usize, of: usize) {
        let Some(sel) = self.proj.sample().selections.iter().find(|s| s.id == id).cloned() else { return };
        let mut s = self.scan_settings(&sel, project::Mode::Quality);
        let base = self.proj.scan.overlap_quality;
        let f = s.optics.inner_field_um();
        let extra = [0.0, 0.05, 0.10][(k - 1) % 3];
        let mut v = scan::Variant { group: group.clone(), round: k, of, overlap: (base + extra).min(0.6), offset_um: [0.0, 0.0], column_major: k % 2 == 0, reverse: k % 3 == 0 };
        // the shifts used so far in this group, and the objects the earlier rounds found
        let earlier: Vec<scan::Variant> = sel.scans.iter().filter_map(|sc| sc.variant.clone()).filter(|w| w.group == group).collect();
        let mut objects: Vec<(P2, P2, bool)> = vec![];
        for sc in sel.scans.iter().filter(|sc| sc.variant.as_ref().is_some_and(|w| w.group == group)) {
            if let Some(m) = &sc.map {
                if let Ok(t) = std::fs::read_to_string(self.proj.path(m).join("objects.csv")) {
                    for l in t.lines().skip(1) {
                        let x: Vec<f64> = l.split(',').filter_map(|q| q.parse().ok()).collect();
                        if x.len() >= 5 {
                            objects.push(([x[0], x[1]], [x[2], x[3]], x[4] > 0.5));
                        }
                    }
                }
            }
        }
        if k > 1 {
            let pitch = [f[0] * (1.0 - v.overlap), f[1] * (1.0 - v.overlap)];
            let mut best = (f64::MAX, [0.0, 0.0]);
            for gy in 0..8 {
                for gx in 0..8 {
                    let off = [pitch[0] * (gx as f64 + 0.5) / 8.0, pitch[1] * (gy as f64 + 0.5) / 8.0];
                    // far from every shift used before (a fifth of a pitch on one axis at least)
                    let near = earlier.iter().any(|w| (w.offset_um[0] - off[0]).abs() < 0.2 * pitch[0] && (w.offset_um[1] - off[1]).abs() < 0.2 * pitch[1]);
                    if near {
                        continue;
                    }
                    // objects: each wants a frame holding it whole, as near its centre as can be
                    let trial = scan::Variant { offset_um: off, ..v.clone() };
                    let centres: Vec<P2> = scan::plan_variant(&sel.rect, &s.optics, &trial, self.proj.step_um).into_iter().flatten().collect();
                    let mut cost = 0.0;
                    for (c, size, _) in &objects {
                        let mut best_o = 4.0;
                        for fc in &centres {
                            let (dx, dy) = ((c[0] - fc[0]).abs(), (c[1] - fc[1]).abs());
                            let inside = dx + size[0] / 2.0 <= f[0] / 2.0 && dy + size[1] / 2.0 <= f[1] / 2.0;
                            let o = if inside { (dx / (f[0] / 2.0)).max(dy / (f[1] / 2.0)) } else { 4.0 };
                            if o < best_o {
                                best_o = o;
                            }
                        }
                        cost += best_o;
                    }
                    // with no objects known: as far from the earlier shifts as can be
                    let spread = earlier.iter().map(|w| ((w.offset_um[0] - off[0]) / pitch[0]).abs() + ((w.offset_um[1] - off[1]) / pitch[1]).abs()).fold(f64::MAX, f64::min);
                    let cost = cost - 0.01 * spread.min(10.0);
                    if cost < best.0 {
                        best = (cost, off);
                    }
                }
            }
            v.offset_um = best.1;
        }
        // within the frame limit: less overlap if it would take too many
        while v.overlap > base && scan::plan_variant(&sel.rect, &s.optics, &v, self.proj.step_um).iter().map(|r| r.len()).sum::<usize>() > scan::limit(project::Mode::Quality) {
            v.overlap = (v.overlap - 0.025).max(base);
        }
        s.overlap = v.overlap;
        s.variant = Some(v);
        let stamp = now_text().replace([':', ' '], "-");
        let base_dir = format!("scans/{}_{}_r{k}of{of}_{}", export::layer_name(&sel.name), project::Mode::Quality.name(), stamp);
        let job = scan::start(self.link.clone(), id, project::Mode::Quality, sel.rect, s, self.proj.path(&format!("{base_dir}/frames")), self.proj.path(&format!("{base_dir}/map")));
        self.jobs.push(job);
        self.message = format!("{}: quality round {k} of {of}", sel.name);
        let objective = self.proj.optics_of(&sel).objective.clone();
        self.proj.running.push(Task { selection: id, mode: project::Mode::Quality, objective: objective.clone(), frames: self.frames_for(&sel, project::Mode::Quality), round: Some((group.clone(), k, of)) });
        self.act("scan start", json!({"selection": sel.name, "selection_id": id, "mode": "Quality", "objective": objective, "round": k, "of": of}));
        self.changed();
    }

    /// All rounds of a group done: each metric ranks the rounds (best 1), the ranks are averaged (the crosses' and
    /// the pairs' numbers count double), the lowest wins and becomes the selection's map. Every round's numbers,
    /// how it was scanned and the vote go to rounds.csv in the project, for finding the best settings later.
    fn vote(&mut self, id: u32, group: &str) {
        let Some(sel) = self.proj.sample().selections.iter().find(|s| s.id == id).cloned() else { return };
        let rounds: Vec<(String, scan::Variant)> = sel.scans.iter().filter_map(|sc| Some((sc.map.clone()?, sc.variant.clone()?))).filter(|(_, v)| v.group == group).collect();
        let Some(of) = rounds.first().map(|r| r.1.of) else { return };
        let all_ended = sel.scans.iter().filter(|sc| sc.variant.as_ref().is_some_and(|v| v.group == group)).count() >= of;
        if !all_ended || self.queue.iter().any(|t| t.round.as_ref().is_some_and(|r| r.0 == group)) {
            return;
        }
        let sums: Vec<serde_json::Value> = rounds.iter().map(|(m, _)| summary::read(&self.proj.path(m))).collect();
        let n = rounds.len();
        let mut score = vec![0.0f64; n];
        let mut weight = 0.0;
        for m in summary::METRICS.iter().filter(|m| m.target.is_some()) {
            let vals: Vec<Option<f64>> = sums.iter().map(|v| summary::get(v, m.key)).collect();
            if n < 2 || vals.iter().any(|x| x.is_none()) {
                continue;
            }
            // smaller is better, after turning the value so
            let key: Vec<f64> = vals.iter().map(|x| {
                let x = x.unwrap();
                let x = if m.abs { x.abs() } else { x };
                if m.smaller { x } else { -x }
            }).collect();
            let w = if m.key.starts_with("crosses.") || m.key == "mstitch.anchor_rms_px" || m.key == "mstitch.pair_rms_px" { 2.0 } else { 1.0 };
            for i in 0..n {
                // rank: 1 + how many are better, ties shared
                let better = key.iter().filter(|&&k| k < key[i] - 1e-12).count() as f64;
                let same = key.iter().filter(|&&k| (k - key[i]).abs() <= 1e-12).count() as f64;
                score[i] += w * (1.0 + better + (same - 1.0) / 2.0);
            }
            weight += w;
        }
        let win = (0..n).min_by(|&a, &b| score[a].partial_cmp(&score[b]).unwrap()).unwrap_or(0);
        // the vote into each round's summary, and every round into rounds.csv
        let csv = self.proj.path("rounds.csv");
        let new_file = !csv.exists();
        let mut text = String::new();
        if new_file {
            text += "when,group,selection,objective,round,of,overlap,offset_x_um,offset_y_um,column_major,reverse,frames,score,chosen";
            for m in summary::METRICS {
                text += &format!(",{}", m.key);
            }
            text.push('\n');
        }
        for (i, ((m, v), s)) in rounds.iter().zip(&sums).enumerate() {
            let sc = if weight > 0.0 { score[i] / weight } else { 0.0 };
            let mut s2 = s.clone();
            s2["vote"] = json!({"score": sc, "chosen": i == win, "rounds": n});
            s2["round"] = json!(v);
            summary::write(&self.proj.path(m), &s2);
            text += &format!(
                "{},{},{},{},{},{},{:.3},{:.2},{:.2},{},{},{},{:.3},{}",
                now_text(), v.group, sel.name.replace(',', ";"), sel.objective, v.round, v.of, v.overlap, v.offset_um[0], v.offset_um[1], v.column_major, v.reverse,
                s["frames"].as_u64().unwrap_or(0), sc, i == win
            );
            for mt in summary::METRICS {
                text += &format!(",{}", summary::get(s, mt.key).map(|x| format!("{x}")).unwrap_or_default());
            }
            text.push('\n');
        }
        use std::io::Write;
        if let Ok(mut fh) = std::fs::OpenOptions::new().create(true).append(true).open(&csv) {
            let _ = fh.write_all(text.as_bytes());
        }
        let chosen = rounds[win].0.clone();
        if let Some(x) = self.proj.selection_mut(id) {
            x.chosen = Some(chosen);
            x.fix = None;
        }
        self.message = format!(
            "{}: {} rounds voted, round {} chosen (average rank {}); all in rounds.csv",
            sel.name,
            n,
            rounds[win].1.round,
            if weight > 0.0 { format!("{:.2}", score[win] / weight) } else { "-".into() }
        );
        self.changed();
    }

    /// Scan pressed: the lattice first (chosen from a list), then MStitch's gate (every calibration of the
    /// objective present and fresh, the focus plane over the region); only then into the queue.
    pub fn request_scan(&mut self, id: u32) {
        let Some(sel) = self.proj.sample().selections.iter().find(|s| s.id == id).cloned() else { return };
        let Some(ambient) = self.ambient.clone() else {
            self.message = "say what the room light is first (the window over the map)".into();
            return;
        };
        let Some(lattice) = self.proj.sample().substrate_lattice.clone() else {
            self.lattice_ask = Some(id);
            return;
        };
        let (exp, light) = {
            let s = self.link.state.lock().unwrap();
            (s.telemetry["camera"]["info"]["exposure_ms"].as_f64(), s.telemetry["stage"]["light"].as_i64())
        };
        let objective = self.proj.optics_of(&sel).objective.clone();
        match scan::gate(&self.proj.scan.mstitch, &objective, &ambient, Some(&lattice), Some(&sel.rect), exp, light) {
            Ok((true, items)) => {
                let warn: Vec<String> = items.iter().filter(|i| i.warn).map(|i| format!("{}: {}", i.item, i.msg)).collect();
                if !warn.is_empty() {
                    self.message = format!("{}: scan allowed, but: {}", sel.name, warn.join("; "));
                }
                self.enqueue(id, project::Mode::Quality);
            }
            Ok((false, items)) => {
                self.message = format!("{}: scan refused by MStitch: calibrations missing or stale", sel.name);
                self.gate_view = Some((id, items));
            }
            Err(e) => self.message = format!("MStitch gate: {e}"),
        }
    }

    /// The lattice chooser and the gate's list (with a button per missing calibration).
    pub fn gate_windows(&mut self, ctx: &egui::Context) {
        if self.ambient.is_none() {
            let mut chosen: Option<&str> = None;
            egui::Window::new("Room light now").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.label("What is the light in the room for this session? The dark frames, the flat and the exposure of this light are used for the scans (and made for it, when missing).");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    for (label, a) in [("Dark", "dark"), ("White light", "white"), ("Yellow light", "yellow")] {
                        if ui.add(egui::Button::new(label).min_size(egui::vec2(110.0, 28.0))).clicked() {
                            chosen = Some(a);
                        }
                    }
                });
            });
            if let Some(a) = chosen {
                self.ambient = Some(a.to_string());
                self.act("room light", json!({"ambient": a}));
                // the live picture gets MStitch's flat of this light
                self.changed();
            }
        }
        if let Some(id) = self.lattice_ask {
            let mut open = true;
            let mut chosen: Option<&str> = None;
            egui::Window::new("Substrate lattice").collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
                ui.label("Which lattice of crosses is on this substrate? MStitch anchors the map to it and refuses to scan without it.");
                ui.add_space(6.0);
                if ui.button("E-beam lattice: el56, 56 x 56, pitch 90 um").clicked() {
                    chosen = Some("el56");
                }
                if ui.button("Optical lattice: opt30, 30 x 30, pitch 200 um").clicked() {
                    chosen = Some("opt30");
                }
            });
            if let Some(l) = chosen {
                self.proj.sample_mut().substrate_lattice = Some(l.to_string());
                self.changed();
                self.lattice_ask = None;
                self.request_scan(id);
            } else if !open {
                self.lattice_ask = None;
            }
        }
        if let Some((id, items)) = self.gate_view.clone() {
            let mut open = true;
            let mut run: Option<String> = None;
            let sel = self.proj.sample().selections.iter().find(|s| s.id == id).cloned();
            egui::Window::new("MStitch: calibrations before the scan").collapsible(false).open(&mut open).show(ctx, |ui| {
                ui.label("A scan is allowed only when every item is green: without them the error grows with every frame.");
                egui::Grid::new("gate").striped(true).show(ui, |ui| {
                    for it in &items {
                        let col = if !it.ok { egui::Color32::from_rgb(230, 90, 80) } else if it.warn { egui::Color32::from_rgb(230, 180, 60) } else { egui::Color32::from_rgb(110, 200, 110) };
                        ui.label(egui::RichText::new(if it.ok { "OK" } else { "MISSING" }).color(col));
                        ui.label(&it.item);
                        ui.label(&it.msg);
                        if !it.ok && it.item != "lattice" && ui.button("Calibrate").clicked() {
                            run = Some(it.item.clone());
                        }
                        ui.end_row();
                    }
                });
                if ui.button("Open the calibration window (All)").clicked() {
                    self.mcal_open = true;
                    self.mcal_status = None;
                }
                for c in &self.cal_runs {
                    let mut c = c.lock().unwrap();
                    let state = match &c.done {
                        None => format!("running {}", c.step),
                        Some(Ok(())) => "done".to_string(),
                        Some(Err(e)) => format!("FAILED: {e}"),
                    };
                    ui.label(format!("{}: {state}  {}", c.item, c.lines.last().cloned().unwrap_or_default()));
                    if let Some(q) = c.ask.clone() {
                        ui.label(egui::RichText::new(q).color(egui::Color32::from_rgb(240, 200, 90)));
                        ui.horizontal(|ui| {
                            if ui.button("Done, continue").clicked() {
                                c.answer(true);
                            }
                            if ui.button("Stop").clicked() {
                                c.answer(false);
                            }
                        });
                    }
                }
                if ui.button("Check again").clicked() {
                    run = Some("__check".into());
                }
            });
            if let (Some(item), Some(sel)) = (run, sel) {
                if item == "__check" {
                    self.gate_view = None;
                    self.request_scan(id);
                } else {
                    let objective = self.proj.optics_of(&sel).objective.clone();
                    let lat = self.proj.sample().substrate_lattice.clone();
                    let amb = self.ambient.clone().unwrap_or_default();
                    self.cal_runs.push(scan::calibrate(&self.proj.scan.mstitch, &objective, &item, &amb, lat.as_deref(), Some(&sel.rect), (self.proj.scan.focus_metric, self.proj.scan.k_cut(&objective))));
                }
            }
            if !open {
                self.gate_view = None;
            }
        }
    }

    /// MStitch's calibrations of the objective on the microscope: every item with its state, a Calibrate button
    /// each, and All (every missing one in order; the operator only does what each step asks: the stage on the
    /// substrate, on the crosses, a rough focus). Kept on this PC for every project.
    pub fn mstitch_calibration_window(&mut self, ctx: &egui::Context) {
        if !self.mcal_open {
            return;
        }
        let objective = self.proj.optics().objective.clone();
        let ambient = self.ambient.clone();
        let lattice = self.proj.sample().substrate_lattice.clone();
        let refresh = self.mcal_status.as_ref().is_none_or(|(o, _)| o != &objective);
        let running = self.cal_runs.iter().any(|c| c.lock().unwrap().done.is_none());
        if refresh && !running {
            if let Some(a) = &ambient {
                let (exp, light) = {
                    let s = self.link.state.lock().unwrap();
                    (s.telemetry["camera"]["info"]["exposure_ms"].as_f64(), s.telemetry["stage"]["light"].as_i64())
                };
                let r = scan::gate(&self.proj.scan.mstitch, &objective, a, lattice.as_deref(), None, exp, light).map(|(_, items)| items);
                self.mcal_status = Some((objective.clone(), r));
            }
        }
        let mut open = true;
        let mut run: Option<String> = None;
        let mut answer: Option<(usize, bool)> = None;
        let mut set_lattice: Option<&str> = None;
        let mut recheck = false;
        egui::Window::new(format!("MStitch calibration: {objective}")).open(&mut open).default_width(620.0).show(ctx, |ui| {
            let Some(a) = &ambient else {
                ui.label("Say what the room light is first.");
                return;
            };
            ui.label(format!("Room light: {a}. Kept on this computer for every project; dark, flat and exposure per room light."));
            ui.horizontal(|ui| {
                ui.label("Substrate lattice:");
                if ui.selectable_label(lattice.as_deref() == Some("el56"), "e-beam el56 (90 um)").clicked() {
                    set_lattice = Some("el56");
                }
                if ui.selectable_label(lattice.as_deref() == Some("opt30"), "optical opt30 (200 um)").clicked() {
                    set_lattice = Some("opt30");
                }
            });
            ui.separator();
            match self.mcal_status.as_ref().map(|x| &x.1) {
                Some(Ok(items)) => {
                    egui::Grid::new("mcal").striped(true).show(ui, |ui| {
                        for it in items.iter().filter(|i| i.item != "lattice" && i.item != "ambient") {
                            let col = if !it.ok { egui::Color32::from_rgb(230, 90, 80) } else if it.warn { egui::Color32::from_rgb(230, 180, 60) } else { egui::Color32::from_rgb(110, 200, 110) };
                            ui.label(egui::RichText::new(if !it.ok { "MISSING" } else if it.warn { "WEAK" } else { "OK" }).color(col));
                            ui.label(&it.item);
                            ui.label(egui::RichText::new(&it.msg).small());
                            let can = !matches!(it.item.as_str(), "focus" | "focus_plane");
                            if can && ui.add_enabled(!running, egui::Button::new("Calibrate")).clicked() {
                                run = Some(it.item.clone());
                            }
                            ui.end_row();
                        }
                    });
                }
                Some(Err(e)) => {
                    ui.label(format!("MStitch: {e}"));
                }
                None => {
                    ui.label("asking MStitch...");
                }
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(!running, egui::Button::new("All")).on_hover_text("every missing calibration of this objective in order; you only do what each step asks").clicked() {
                    run = Some("all".into());
                }
                if ui.add_enabled(!running, egui::Button::new("Check again")).clicked() {
                    recheck = true;
                }
            });
            for (k, c) in self.cal_runs.iter().enumerate() {
                let c = c.lock().unwrap();
                ui.separator();
                let state = match &c.done {
                    None => format!("running {}", c.step),
                    Some(Ok(())) => "done".to_string(),
                    Some(Err(e)) => format!("FAILED: {e}"),
                };
                ui.label(egui::RichText::new(format!("{}: {state}", c.item)).strong());
                for l in c.lines.iter().rev().take(4).rev() {
                    ui.label(egui::RichText::new(l).small());
                }
                if let Some(q) = &c.ask {
                    ui.label(egui::RichText::new(q).color(egui::Color32::from_rgb(240, 200, 90)));
                    ui.horizontal(|ui| {
                        if ui.button("Done, continue").clicked() {
                            answer = Some((k, true));
                        }
                        if ui.button("Stop").clicked() {
                            answer = Some((k, false));
                        }
                    });
                }
            }
        });
        if let Some(l) = set_lattice {
            self.proj.sample_mut().substrate_lattice = Some(l.to_string());
            self.changed();
            recheck = true;
        }
        if let Some((k, yes)) = answer {
            if let Some(c) = self.cal_runs.get(k) {
                c.lock().unwrap().answer(yes);
            }
        }
        if let (Some(item), Some(a)) = (run, ambient.as_ref()) {
            self.cal_runs.retain(|c| c.lock().unwrap().done.is_none());
            self.cal_runs.push(scan::calibrate(&self.proj.scan.mstitch, &objective, &item, a, lattice.as_deref(), None, (self.proj.scan.focus_metric, self.proj.scan.k_cut(&objective))));
        }
        // a run just finished: the list again
        if self.cal_runs.iter().any(|c| c.lock().unwrap().done.is_some()) && !running {
            recheck |= self.mcal_status.as_ref().is_some_and(|_| true) && self.frame_no % 60 == 0;
        }
        if recheck {
            self.mcal_status = None;
        }
        if !open {
            self.mcal_open = false;
        }
    }

    pub fn start_scan(&mut self, id: u32, mode: project::Mode) {
        let Some(sel) = self.proj.sample().selections.iter().find(|s| s.id == id).cloned() else { return };
        let stamp = now_text().replace([':', ' '], "-");
        let base = format!("scans/{}_{}_{}", export::layer_name(&sel.name), mode.name(), stamp);
        let s = self.scan_settings(&sel, mode);
        let job = scan::start(self.link.clone(), id, mode, sel.rect, s, self.proj.path(&format!("{base}/frames")), self.proj.path(&format!("{base}/map")));
        self.jobs.push(job);
        let objective = self.proj.optics_of(&sel).objective.clone();
        self.proj.running.push(Task { selection: id, mode, objective: objective.clone(), frames: self.frames_for(&sel, mode), round: None });
        self.act("scan start", json!({"selection": sel.name, "selection_id": id, "mode": mode.name(), "objective": objective}));
        self.changed();
    }

    /// Frames a scan of this selection takes, with its objective.
    pub fn frames_for(&self, s: &project::Selection, mode: project::Mode) -> usize {
        let overlap = if mode == project::Mode::Quick { self.proj.scan.overlap_quick } else { self.proj.scan.overlap_quality };
        scan::frames(&s.rect, self.proj.optics_of(s), overlap, self.proj.step_um)
    }

    /// Put a scan in the queue, if the selection is within the limits.
    pub fn enqueue(&mut self, id: u32, mode: project::Mode) {
        let Some(sel) = self.proj.sample().selections.iter().find(|s| s.id == id).cloned() else { return };
        let n = self.frames_for(&sel, mode);
        if n > scan::limit(mode) {
            self.message = format!("{}: {n} frames for a {} scan with {}, at most {}: make it smaller", sel.name, mode.label(), sel.objective, scan::limit(mode));
            return;
        }
        if self.queue.iter().any(|t| t.selection == id && t.mode == mode) {
            return;
        }
        // into the queue only: it runs when Play is pressed (nothing running now: the queue waits, paused)
        let running = self.jobs.iter().any(|j| j.lock().unwrap().phase == scan::Phase::Scanning);
        if !running && !self.paused {
            self.set_pause(true);
        }
        let objective = self.proj.optics_of(&sel).objective.clone();
        // MStitch 2 makes its own passes (shifted snakes, reshoots) until the stitch is stable: one task
        let rounds = 1;
        if rounds == 1 {
            self.queue.push(Task { selection: id, mode, objective, frames: n, round: None });
        } else {
            let group = format!("{}_{}", export::layer_name(&sel.name), now_text().replace([':', ' '], "-"));
            for k in 1..=rounds {
                self.queue.push(Task { selection: id, mode, objective: objective.clone(), frames: n, round: Some((group.clone(), k, rounds)) });
            }
        }
        self.group_queue();
        self.act("queued", json!({"selection": sel.name, "selection_id": id, "mode": mode.name(), "frames": n, "rounds": rounds}));
        self.message = format!("{}: {} scan in the queue ({} waiting); Play to start", sel.name, mode.name(), self.queue.len());
    }

    /// Objectives in blocks: the one on the microscope first, the others in the order they came in.
    pub fn group_queue(&mut self) {
        let cur = self.proj.optics().objective.clone();
        let order: Vec<String> = self.queue.iter().map(|t| t.objective.clone()).fold(vec![], |mut v, o| {
            if !v.contains(&o) {
                v.push(o);
            }
            v
        });
        let rank = |o: &String| if *o == cur { 0 } else { 1 + order.iter().position(|x| x == o).unwrap_or(0) };
        self.queue.sort_by_key(|t| rank(&t.objective));
    }

    /// One scan on the microscope at a time; stitching runs beside it. A different objective: wait for the
    /// operator to change it.
    fn run_queue(&mut self) {
        let cur = self.proj.optics().objective.clone();
        // scans for the objective already on came in after the queue began to wait: they go first, no change yet
        if self.wait_objective.is_some() && self.queue.iter().any(|t| t.objective == cur) {
            self.wait_objective = None;
        }
        let scanning = self.jobs.iter().any(|j| j.lock().unwrap().phase == scan::Phase::Scanning);
        // all done: back to waiting for Play
        if !self.paused && !scanning && self.queue.is_empty() && self.wait_objective.is_none() && self.was_running {
            self.paused = true;
        }
        self.was_running = scanning || !self.queue.is_empty();
        if self.paused || scanning || self.calib.is_some() || self.queue.is_empty() || self.wait_objective.is_some() {
            return;
        }
        if !self.link.state.lock().unwrap().connected {
            return;
        }
        match self.queue.iter().position(|t| t.objective == cur) {
            Some(k) => {
                let t = self.queue.remove(k);
                match &t.round {
                    Some((g, k, of)) => self.start_round(t.selection, g.clone(), *k, *of),
                    None => self.start_scan(t.selection, t.mode),
                }
            }
            None => self.wait_objective = Some(self.queue[0].objective.clone()),
        }
    }

    /// The operator has put the objective on: carry on.
    pub fn objective_changed(&mut self, name: &str) {
        if let Some(k) = self.proj.objectives.iter().position(|o| o.objective == name) {
            if k != self.proj.current {
                // each objective keeps its own preview: put this one's aside, bring the other's back
                let old = self.proj.optics().objective.clone();
                let mine = std::mem::take(&mut self.thumbs);
                self.thumbs_kept.insert(old, mine);
                self.thumbs = self.thumbs_kept.remove(name).unwrap_or_default();
            }
            self.proj.current = k;
            self.apply_camera();
            self.changed();
        }
        if self.wait_objective.as_deref() == Some(name) {
            self.wait_objective = None;
        }
        self.group_queue();
    }

    /// Light on (at the project's level) or off.
    pub fn toggle_light(&mut self) {
        let (light, _, _) = self.link.lamps();
        let level = if light > 0 { 0 } else { self.proj.light_level.clamp(1, 5) };
        self.link.send(serde_json::json!({"cmd": "light", "level": level}));
    }

    /// Open (or close) the Go to window, its fields at where the stage is.
    pub fn open_goto(&mut self) {
        self.goto_open = !self.goto_open;
        if self.goto_open {
            if let Some(p) = self.link.stage_pos() {
                self.goto_xyz = [p[0], p[1], p[2]];
            }
        }
    }

    /// A focus point here: the stage's x, y, z for the objective on.
    pub fn mark_focus(&mut self) {
        let Some(p) = self.link.stage_pos() else {
            self.message = "points: not connected".into();
            return;
        };
        let ob = self.proj.optics().objective.clone();
        let list = self.proj.sample_mut().focus_marks.entry(ob.clone()).or_default();
        // one point per place: a new one near an old one replaces it
        list.retain(|m| (m[0] - p[0]).hypot(m[1] - p[1]) > 5.0);
        list.push([p[0], p[1], p[2]]);
        let n = list.len();
        self.act("focus point", json!({"objective": ob, "x": p[0], "y": p[1], "z": p[2]}));
        self.message = format!("focus point {n} for {ob}: z {:.1} um at ({:.0}, {:.0})", p[2], p[0], p[1]);
        self.changed();
    }

    /// The laser off (Stop switches it off too, should something have switched it on).
    pub fn laser_off(&mut self) {
        self.link.send(serde_json::json!({"cmd": "laser", "mw": 0}));
    }

    fn watch_objective(&mut self) {
        let live = self.link.state.lock().unwrap().live.as_ref().map(|l| (l.seq, l.rgb.clone(), l.xyz, l.moving));
        let Some((seq, rgb, xyz, moving)) = live else { return };
        let busy = !self.jobs.iter().all(|j| j.lock().unwrap().phase != scan::Phase::Scanning) || self.calib.is_some();
        let now = self.proj.optics().clone();
        if let Some(h) = self.watch.frame(seq, &rgb, xyz, moving, busy, &now, &self.proj.objectives) {
            self.objective_hint = Some(match h {
                watch::Hint::Objective(o) => (format!("The picture looks like {o} now, the program has {}.", now.objective), Some(o)),
                watch::Hint::Changed => (format!("The picture changed while the stage stood still. Objective changed? The program has {}.", now.objective), None),
            }).map(|(t, o)| (t, o, Instant::now()));
        }
    }

    /// Open (or make, in an empty folder) a project and start a new session in it.
    pub fn load_project(&mut self, f: &std::path::Path) {
        match project::Project::open(f) {
            Ok(p) => {
                self.proj = p;
                // a new session: the room light is asked again
                self.ambient = None;
                self.forget_maps();
                self.thumbs.clear();
                self.queue = self.proj.queue.clone();
                self.paused = self.proj.queue_paused || !self.proj.running.is_empty();
                if let Some(v) = self.proj.view.clone() {
                    self.apply_view(&v);
                }
                self.queue_sig = self.queue_signature();
                self.act("project opened", serde_json::json!({}));
            }
            Err(e) => self.message = e,
        }
    }

    /// Focus here: a curve from z - 50 um to z + 50 um in whole motor steps (approached from below), every
    /// metric on every frame; the stage goes to the peak of the chosen metric and the curve is shown.
    pub fn focus_here(&mut self) {
        let Some(p) = self.link.stage_pos() else { return };
        if self.focusing.as_ref().is_some_and(|f| f.lock().unwrap().is_none()) {
            return;
        }
        let link = self.link.clone();
        let sc = &self.proj.scan;
        let ob = self.proj.optics().objective.clone();
        let (metric, k, settle) = (sc.focus_metric, sc.k_cut(&ob), sc.settle_ms);
        // at least 4 frames at every height: one frame's noise hid the peak
        let n_avg = sc.average_frames.max(4);
        let step = if self.proj.step_um > 0.0 { self.proj.step_um } else { 1.0 / 0.18 };
        let out = Arc::new(Mutex::new(None));
        let o2 = out.clone();
        let curve = Arc::new(Mutex::new(None));
        let c2 = curve.clone();
        std::thread::spawn(move || {
            let r = focus::sweep_curve(&link, p[0], p[1], p[2], 50.0, step, metric, k, settle, n_avg, &|| false);
            let r = r.and_then(|c| {
                let z = c.peak.unwrap_or(p[2]);
                // onto the peak from below, as the curve was taken
                link.call(serde_json::json!({"cmd": "goto", "x": p[0], "y": p[1], "z": z - 2.0 * step}))?;
                link.call(serde_json::json!({"cmd": "goto", "x": p[0], "y": p[1], "z": z}))?;
                let j = focus::Metric::ALL.iter().position(|m| *m == metric).unwrap_or(0);
                let n = c.z.len();
                let best = c.v[j].iter().cloned().fold(f64::MIN, f64::max);
                let found = c.peak.is_some();
                *c2.lock().unwrap() = Some(c);
                if found { Ok((z, best, n)) } else { Err(format!("no peak within +-50 um ({n} frames): z left at {:.1}", p[2])) }
            });
            *o2.lock().unwrap() = Some(r);
        });
        self.focusing = Some(out);
        self.focus_curve_slot = Some(curve);
        self.message = "focus curve +-50 um...".into();
    }

    /// Move a selection's map by hand by `d` um on the stage: the last word is the operator's. A map moved by
    /// hand is left where it is by Align (the others come onto it). The lattice does not move.
    /// A map read again from its folder (drawn anew): its pictures dropped, loaded as if new.
    pub fn reload_map(&mut self, m: &str) {
        self.maps.remove(m);
        self.overviews.remove(m);
        self.map_raw.remove(m);
        self.map_size.remove(m);
        self.map_failed.remove(m);
        self.want_full.insert(m.to_string());
    }


    pub fn nudge(&mut self, id: u32, d: P2) {
        let base = self.proj.sample().base_sel().or(self.proj.sample().lattice_sel);
        let mut fix = None;
        if let Some(s) = self.proj.selection_mut(id) {
            let t = geom::Affine([1.0, 0.0, d[0], 0.0, 1.0, d[1]]);
            s.fix = Some(match s.fix {
                Some(f) => f.then(&t),
                None => t,
            });
            s.manual = true;
            s.aligned = true;
            fix = s.fix;
        }
        if base == Some(id) {
            // the base's crosses carry the lattice: they stay on the stage, their place on the map changes
            if let Some(f) = fix {
                let inv = f.inverse();
                let smp = self.proj.sample();
                let active: Vec<bool> = smp.crosses.iter().map(|c| smp.cross_active(c)).collect();
                for (c, on) in self.proj.sample_mut().crosses.iter_mut().zip(active) {
                    if c.sel == Some(id) && on {
                        c.raw = Some(inv.apply(c.at));
                    }
                }
            }
        } else {
            self.sync_crosses(id);
        }
        self.cross_sigs = self.cross_signatures();
        self.changed();
    }

    /// What the program is doing, for the server's web page: project, sample, objective, the task and its
    /// progress, the time left.
    fn tell_work(&mut self) {
        let sels = self.proj.sample().selections.clone();
        let name = |id: u32| sels.iter().find(|s| s.id == id).map(|s| s.name.clone()).unwrap_or_default();
        let (mut state, mut task, mut done, mut total, mut busy, mut waiting) = ("Idle".to_string(), String::new(), 0usize, 0usize, false, false);
        for j in &self.jobs {
            let j = j.lock().unwrap();
            match j.phase {
                scan::Phase::Scanning => {
                    state = format!("Scanning ({})", j.mode.name());
                    task = format!("{}: frame {} of {}", name(j.selection), j.done, j.total);
                    (done, total, busy) = (j.done, j.total, true);
                }
                scan::Phase::Stitching if !busy => {
                    state = "Stitching".into();
                    task = format!("{} ({} frames)", name(j.selection), j.done);
                    busy = true;
                }
                _ => {}
            }
        }
        if let Some(c) = &self.calib {
            let c = c.lock().unwrap();
            state = "Calibrating".into();
            task = format!("{} {}/{}", c.phase, c.done, c.total);
            (done, total, busy) = (c.done, c.total, true);
        }
        if let Some(o) = &self.wait_objective {
            state = format!("Waiting: put the {o} objective on");
            waiting = true;
        } else if self.paused && !self.queue.is_empty() {
            state = "Paused".into();
            waiting = true;
        } else if !busy && self.focusing.is_some() {
            state = "Focusing".into();
            busy = true;
        }
        let eta = self.time_left();
        let w = serde_json::json!({"cmd": "work", "project": self.proj.name, "sample": self.proj.sample().name,
            "objective": self.proj.optics().objective, "queue": self.queue.len(), "state": state, "task": task,
            "done": done, "total": total, "busy": busy, "waiting": waiting, "eta_s": eta, "finished": self.finished});
        self.link.tell(w);
    }

    /// Stop: the stage, the scan running (its frames so far are kept), and the queue pauses.
    pub fn stop_all(&mut self) {
        self.link.send(serde_json::json!({"cmd": "stop"}));
        if self.link.lamps().1 > 0 {
            self.laser_off();
        }
        for j in &self.jobs {
            j.lock().unwrap().stop = true;
        }
        if let Some(c) = &self.calib {
            c.lock().unwrap().stop = true;
        }
        if !self.queue.is_empty() {
            self.paused = true;
        }
    }

    /// Time left: the scan running and the queue, seconds.
    pub fn time_left(&self) -> f64 {
        let running: f64 = self.jobs.iter().map(|j| {
            let j = j.lock().unwrap();
            if j.phase == scan::Phase::Scanning { (j.total - j.done) as f64 * self.sec_per_frame } else { 0.0 }
        }).sum();
        running + self.queue.iter().map(|t| t.frames as f64 * self.sec_per_frame).sum::<f64>()
    }

    pub fn start_export(&mut self) {
        // nothing half done goes out: stitches finished first, then every map aligned (crosses, overlaps)
        let stitching = self.jobs.iter().filter(|j| !matches!(j.lock().unwrap().phase, scan::Phase::Done | scan::Phase::Failed(_) | scan::Phase::Stopped)).count();
        // maps not placed yet are placed first (those placed, by Align or by hand, are not touched)
        let unplaced = self.proj.sample().selections.iter().any(|s| s.export && s.visible && s.best_scan().is_some() && !s.aligned && !s.manual && !self.align_failed.contains(&s.id));
        if stitching > 0 || unplaced || self.auto_since.is_some() {
            if unplaced {
                self.auto_align = true;
            }
            self.message = "export waits: a scan or stitch is running, or maps are still being placed; press Export again in a moment".into();
            return;
        }
        let sample = self.proj.sample().clone();
        let Some(lat) = sample.lattice.clone() else {
            self.message = "mark at least 2 crosses first (Lattice tool)".into();
            return;
        };
        // with the sample's drawing chosen: in the drawing's coordinates (X right, Y up, crosses at their places)
        let orient = match &sample.design {
            Some(d) => export::Orient::drawing(d),
            None => export::Orient::of(&lat, self.flip_x, self.flip_y, self.swap, self.view_turn()),
        };
        let mut orient = orient;
        orient.pad_um = self.proj.scan.export_pad_um;
        orient.transparency = self.proj.scan.export_transparency;
        // what to cut: selections marked "cut" that have a map, top of the list first
        let mut items = vec![];
        let mut skipped = vec![];
        // every ticked selection with a map: one layer each, all on the same lattice
        // only what is on the map now: shown selections, each with the map shown for it (a hidden one is left out
        // of placing, so its picture would lie beside the others and double them)
        for s in sample.selections.iter().filter(|s| s.export && s.visible) {
            match s.best_scan().and_then(|b| b.map.clone()) {
                // each map is read from the disk by the export itself, one at a time (they need not be in memory).
                // Whole, not see-through: the drawing's layer transparency does that in AutoCAD. The rectangle
                // where its map stands now (aligned, moved by hand)
                Some(m) => {
                    let c0 = s.rect.center();
                    let d = s.fix.map(|f| geom::sub(f.apply(c0), c0)).unwrap_or([0.0, 0.0]);
                    let r = geom::Rect { x0: s.rect.x0 + d[0], y0: s.rect.y0 + d[1], x1: s.rect.x1 + d[0], y1: s.rect.y1 + d[1] };
                    items.push((s.name.clone(), s.color, r, self.proj.path(&m), s.fix, 1.0f32))
                }
                None => skipped.push(match s.scans.last() {
                    Some(sc) => format!("{} (no stitched map: {})", s.name, if sc.note.is_empty() { "not stitched" } else { sc.note.as_str() }),
                    None => format!("{} (not scanned)", s.name),
                }),
            }
        }
        if !skipped.is_empty() {
            self.message = format!("not cut: {}", skipped.join("; "));
        }
        if items.is_empty() {
            self.message = "nothing to export: tick the selections to export (the box in each card's corner); each needs a stitched map".into();
            return;
        }
        // under the name set in the export window (the same name: the old export replaced), else sample and time
        let named: String = self.proj.scan.export_name.trim().chars().map(|c| if c.is_alphanumeric() || "-_() ".contains(c) { c } else { '_' }).collect();
        let named = named.trim().to_string();
        let out = if named.is_empty() {
            self.proj.path(&format!("export/{}_{}", export::layer_name(&sample.name), now_text().replace([':', ' '], "-")))
        } else {
            let out = self.proj.path(&format!("export/{named}"));
            // the old one goes first: no stale squares of a selection no longer ticked
            let _ = std::fs::remove_dir_all(&out);
            let _ = std::fs::remove_file(out.with_extension("zip"));
            out
        };
        // the ticked selections together: one drawing, a layer each (they may overlap: the overlap shows how
        // well they agree)
        let extent = items.iter().skip(1).fold(items[0].2, |r, it| r.union(&it.2));
        let st = Arc::new(Mutex::new(ExportState { done: 0, total: items.len(), stage: "cutting".into(), result: None }));
        self.export = Some(st.clone());
        let names: Vec<String> = items.iter().map(|i| i.0.clone()).collect();
        self.act("export", json!({"selections": names.join(", "), "dir": out.strip_prefix(&self.proj.folder).unwrap_or(&out).display().to_string()}));
        // the lab journal, with the Python that runs MStitch (it has matplotlib and reportlab)
        let (scale, zip_only) = (self.proj.scan.export_scale.clamp(1, 8) as f64, self.proj.scan.export_zip);
        let dwg = if self.proj.scan.export_dwg { export::oda_converter() } else { None };
        if self.proj.scan.export_dwg && dwg.is_none() {
            self.message = "DWG needs the free ODA File Converter (opendesign.com): not found, the drawing is written as DXF".into();
        }
        let wb = self.proj.wb;
        let journal = self.proj.scan.journal.then(|| {
            let parts = mstitch_setup::split(&self.proj.scan.mstitch);
            let py: Vec<String> = match parts.iter().position(|p| p == "-m") {
                Some(i) if i > 0 => parts[..i].to_vec(),
                _ => vec!["python".into()],
            };
            (py, self.proj.folder.clone(), self.proj.active)
        });
        std::thread::spawn(move || {
            let r = (|| -> Result<PathBuf, String> {
                let mut layers = vec![];
                for (k, (name, color, rect, dir, fix, opacity)) in items.iter().enumerate() {
                    st.lock().unwrap().stage = format!("reading {name}");
                    let (mut img, raw, _) = scan::load_map(dir)?;
                    img.balance(wb);
                    let a = &fix.map(|f| raw.then(&f)).unwrap_or(raw);
                    st.lock().unwrap().stage = format!("cutting {name}");
                    let src = export::Source { rect: *rect, map: &img, to_stage: *a, opacity: *opacity };
                    let umpp = a.scale() * scale;
                    // every picture next to the drawing (a DWG saved there finds them), named by its selection
                    let sq = export::cut_named(&src, &lat, orient, umpp, &out, &format!("{}_", export::layer_name(name)), &mut |_, _| {})?;
                    layers.push((name.clone(), *color, *rect, sq));
                    st.lock().unwrap().done = k + 1;
                }
                st.lock().unwrap().stage = "drawing".into();
                let mut path = out.join("drawing.dxf");
                export::write_dxf(&path, &lat, orient, &layers, &extent)?;
                if let Some(exe) = &dwg {
                    st.lock().unwrap().stage = "DWG".into();
                    match export::to_dwg(exe, &path) {
                        Ok(p) => path = p,
                        Err(e) => st.lock().unwrap().stage = format!("DWG: {e}; the DXF is kept"),
                    }
                }
                if let Some((py, folder, sample)) = &journal {
                    st.lock().unwrap().stage = "lab journal".into();
                    if let Err(e) = crate::journal::write(py, folder, &out, *sample) {
                        st.lock().unwrap().stage = format!("lab journal: {e}");
                    }
                }
                if zip_only {
                    // one archive instead of the folder (not both: the same data twice)
                    st.lock().unwrap().stage = "zipping".into();
                    let z = export::zip_folder(&out)?;
                    let _ = std::fs::remove_dir_all(&out);
                    return Ok(z);
                }
                Ok(path)
            })();
            st.lock().unwrap().result = Some(r);
        });
    }
}

/// A small picture of a frame at stage position p, for the preview map: one pixel of it is `div` pixels of
/// the frame, and the frame is zoomed in by `zoom` about its centre (scans: see Optics::zoom; live: 1).
pub fn thumb_picture(o: &geom::Optics, p: P2, rgb: Arc<pixels::Rgb>, div: f64, zoom: f64, n: usize) -> Picture {
    let c = [o.frame[0] as f64 / 2.0, o.frame[1] as f64 / 2.0];
    // picture pixel (u, v) -> ideal frame pixel c + zoom (div (u, v) - c) -> stage
    let at = |u: f64, v: f64| o.pixel_to_stage(p, c[0] + zoom * (div * u - c[0]), c[1] + zoom * (div * v - c[1]));
    let (o0, ox, oy) = (at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0));
    let a = geom::Affine([ox[0] - o0[0], oy[0] - o0[0], o0[0], ox[1] - o0[1], oy[1] - o0[1], o0[1]]);
    Picture::new(&format!("thumb{n}"), Arc::new(Pyramid { levels: vec![(*rgb).clone()] }), a)
}

/// The window's icon (the exe's own is put in by build.rs on Windows).
fn icon() -> Option<egui::IconData> {
    let dec = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icon.png")));
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}

fn default_project() -> PathBuf {
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join("MControl").join(format!("project-{}", now_text().split(' ').next().unwrap_or("today")))
}

/// Local date and time, "2026-11-27 15:42:10".
pub fn now_text() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame_no += 1;
        let t0 = Instant::now();
        self.load_maps();
        self.poll_jobs();
        self.poll_calibration();
        self.poll_flat();
        self.poll_zcal();
        self.poll_corner();
        self.check_hand();
        self.poll_mstitch();
        self.ctx_typing = ui.ctx().text_edit_focused();
        self.auto_work();
        if let Some(a) = self.link.state.lock().unwrap().alert.take() {
            self.message = a;
        }
        // a new connection: the camera gets this objective's exposure again
        let connected = self.link.state.lock().unwrap().connected;
        if connected && !self.cam_applied {
            self.cam_applied = true;
            self.apply_camera();
        } else if !connected {
            self.cam_applied = false;
        }
        self.watch_objective();
        if self.told.elapsed().as_secs_f64() >= 2.0 {
            self.told = Instant::now();
            self.tell_work();
            // a new MStitch flat (calibrated just now) reaches the live picture
            if self.proj.optics().flat.is_none() {
                let before = self.mstitch_flat.as_ref().map(|c| c.0.clone());
                let _ = self.look_optics();
                if self.mstitch_flat.as_ref().map(|c| c.0.clone()) != before {
                    self.changed();
                }
            }
        }
        // a focus calibration's curve: drawn as the Focus button's is
        let cal_curve = self.cal_runs.iter().find_map(|c| c.lock().unwrap().curve.take());
        if let Some(c) = cal_curve {
            self.focus_curve = Some(c);
            self.focus_curve_open = true;
        }
        if let Some(c) = self.focus_curve_slot.as_ref().and_then(|c| c.lock().unwrap().take()) {
            self.focus_curve = Some(c);
            self.focus_curve_open = true;
            self.focus_curve_slot = None;
        }
        let done = self.focusing.as_ref().and_then(|f| f.lock().unwrap().take());
        {
            if let Some(r) = done {
                self.message = match r {
                    Ok((z, sh, n)) => format!("focus: z {z:.1} um, sharpness {sh:.2} ({n} frames tried)"),
                    Err(e) => format!("focus: {e}"),
                };
                self.focusing = None;
            }
        }
        self.run_queue();
        let t1 = Instant::now();
        panels::top(self, ui);
        panels::status(self, ui);
        panels::bottom(self, ui);
        let t2 = Instant::now();
        panels::left(self, ui);
        let t3 = Instant::now();
        if self.tool == Tool::Lattice {
            panels::right(self, ui);
        }
        let t4 = Instant::now();
        let map_rect = egui::CentralPanel::default().frame(egui::Frame::NONE.fill(egui::Color32::from_gray(24))).show(ui, |ui| map::show(self, ui)).response.rect;
        let t5 = Instant::now();
        panels::run_corner(self, ui.ctx(), map_rect);
        panels::settings(self, ui.ctx());
        panels::queue(self, ui.ctx());
        self.ae_step();
        panels::controls(self, ui.ctx());
        panels::keys_window(self, ui.ctx());
        panels::summary_window(self, ui.ctx());
        self.gate_windows(ui.ctx());
        self.mstitch_calibration_window(ui.ctx());
        panels::goto_window(self, ui.ctx());
        panels::focus_curve_window(self, ui.ctx());
        panels::notes_window(self, ui.ctx());
        panels::scan_picker(self, ui.ctx());
        panels::export_window(self, ui.ctx());
        panels::objective_hint(self, ui.ctx());
        // the queue kept with the project; time in each tool
        let sig = self.queue_signature();
        if sig != self.queue_sig {
            self.queue_sig = sig;
            self.dirty = true;
        }
        let tool = match self.tool {
            Tool::Explore => "Explore",
            Tool::Select => "Select",
            Tool::Lattice => "Lattice",
            Tool::Focus => "Points",
            _ => "other tool",
        };
        let folder = self.proj.folder.clone();
        self.clock.switch(&folder, tool);
        // written at most once a second (a slider dragged, a map moved by hand: every frame is a change)
        if self.dirty && self.saved_at.elapsed().as_secs_f64() >= 1.0 {
            self.dirty = false;
            self.saved_at = Instant::now();
            self.proj.queue = self.queue.clone();
            self.proj.queue_paused = self.paused;
            self.proj.view = Some(self.view_json());
            if let Err(e) = self.proj.save() {
                self.message = format!("cannot save the project: {e}");
            }
        }
        if !self.jobs.is_empty() || !self.queue.is_empty() || self.calib.is_some() || self.export.as_ref().is_some_and(|e| e.lock().unwrap().result.is_none()) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        if self.dirty || self.auto_align || !self.loading.is_empty() || self.auto_since.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(if self.auto_align { 30 } else { 250 }));
        }
        if let Some(p) = self.prof.as_mut() {
            let ms = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1e3;
            p.add("work", ms(t0, t1));
            p.add("bars", ms(t1, t2));
            p.add("cards", ms(t2, t3));
            p.add("lattice", ms(t3, t4));
            p.add("map", ms(t4, t5));
            p.add("windows+save", ms(t5, Instant::now()));
            p.add("all", ms(t0, Instant::now()));
            p.frame();
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string("address", self.address.clone());
        storage.set_string("project", self.proj.folder.display().to_string());
        storage.set_string("flip_x", self.flip_x.to_string());
        storage.set_string("flip_y", self.flip_y.to_string());
        storage.set_string("swap", self.swap.to_string());
        storage.set_string("arrow_swap", self.arrow_swap.to_string());
        storage.set_string("arrow_rev_x", self.arrow_rev_x.to_string());
        storage.set_string("arrow_rev_y", self.arrow_rev_y.to_string());
        storage.set_string("arrow_dirs", serde_json::to_string(&self.arrow_dirs).unwrap_or_default());
        storage.set_string("view_rot", self.view_rot.to_string());
        storage.set_string("arrows_move_stage", self.arrows_move_stage.to_string());
        storage.set_string("keys", self.keys.save());
        storage.set_string("arrow_frac", self.arrow_frac.to_string());
    }
}

/// The stored lattice is not the one the signed crosses give (moved by an earlier joint fit, or an old project).
fn smp_signed_lattice_differs(smp: &project::Sample) -> bool {
    let Some(l) = smp.lattice.as_ref() else { return false };
    let mut t = smp.clone();
    if t.refit().is_err() {
        return false;
    }
    let Some(f) = t.lattice.as_ref() else { return true };
    geom::len(geom::sub(f.origin, l.origin)) > 1e-6 || geom::len(geom::sub(f.a, l.a)) > 1e-9 || geom::len(geom::sub(f.b, l.b)) > 1e-9
}

/// Auto once in progress: the live frame it last looked at, the exposure it asked for, when.
pub struct AeOnce {
    pub seq: u64,
    pub asked: Option<f64>,
    pub at: std::time::Instant,
    pub steps: u32,
}

impl Default for AeOnce {
    fn default() -> Self {
        AeOnce { seq: 0, asked: None, at: std::time::Instant::now(), steps: 0 }
    }
}


/// How long scans and stitches took per frame, kept between sessions (%LOCALAPPDATA%\MControl\timing.json):
/// the time left of a stitch is estimated from the ones before.
fn timing_file() -> std::path::PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("MControl").join("timing.json")
}

fn timing_load() -> (f64, f64, bool) {
    let v: serde_json::Value = std::fs::read(timing_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let spf = v["sec_per_frame"].as_f64().filter(|x| *x > 0.0).unwrap_or(1.0);
    match v["stitch_per_frame"].as_f64().filter(|x| *x > 0.0) {
        Some(x) => (spf, x, true),
        None => (spf, 0.5, false),
    }
}

fn timing_save(sec_per_frame: f64, stitch_per_frame: f64) {
    let f = timing_file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(f, serde_json::json!({"sec_per_frame": sec_per_frame, "stitch_per_frame": stitch_per_frame}).to_string());
}
