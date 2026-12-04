//! What the operator builds, saved as project.json in the project folder after every change:
//! samples (a chip or substrate each), their selections (rectangles on the stage, in drawing order),
//! scans of each selection, the crosses marked and the lattice they give.

use crate::geom::{Affine, Lattice, Optics, Rect, P2};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Quick,
    Quality,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Quick => "quick",
            Mode::Quality => "quality",
        }
    }
    /// As the operator sees it: Draft Stitch (phase correlation, an overview in grey) and Quality Stitch (the
    /// neural matcher, colour). `name` stays the files' word.
    pub fn label(self) -> &'static str {
        match self {
            Mode::Quick => "Draft",
            Mode::Quality => "Quality",
        }
    }
}

/// One scan of a selection: the frames folder and, once stitched, the map folder (MStitch's output).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scan {
    pub mode: Mode,
    pub frames: String,
    pub map: Option<String>,
    pub n_frames: usize,
    pub when: String,
    #[serde(default)]
    pub note: String,
    /// a round of a quality scan in several
    #[serde(default)]
    pub variant: Option<crate::scan::Variant>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Selection {
    /// the map chosen by the rounds' vote (its folder)
    #[serde(default)]
    pub chosen: Option<String>,
    /// the map picked by hand to show and cut (its folder); None: the best one, by itself
    #[serde(default)]
    pub shown: Option<String>,
    pub id: u32,
    pub name: String,
    pub rect: Rect,
    pub color: [u8; 3],
    pub visible: bool,
    /// ticked: goes into the export (off for a new selection)
    #[serde(default)]
    pub export: bool,
    /// its map stands where it should: put there by Align (once), and left there until it changes
    #[serde(default)]
    pub aligned: bool,
    /// put there by hand (Move): Align does not touch it, the other maps come onto it
    #[serde(default)]
    pub manual: bool,
    /// placed by MStitch on the drawing itself (its crosses found and named, every frame solved in the
    /// drawing's coordinates): held there like a map moved by hand, its crosses still count for the lattice
    #[serde(default)]
    pub drawn: bool,
    /// (old projects; every selection with a map is cut now)
    #[serde(default)]
    pub cut: bool,
    pub scans: Vec<Scan>,
    /// Align's correction of the map: stage as the map says -> stage as the sample's lattice says
    #[serde(default)]
    pub fix: Option<Affine>,
    /// the objective it is scanned with (a name from the project's objectives)
    #[serde(default)]
    pub objective: String,
    /// how opaque its map is drawn and exported (0..1)
    #[serde(default = "opaque")]
    pub opacity: f32,
    /// notes on this area (Markdown): what is in it; into the lab journal
    #[serde(default)]
    pub comment: String,
    /// what it is, one of the project's entity classes (Crystal, Cross, Dirt, Other...): for labelling datasets
    /// and finding things again (a list, for old projects; Mark entity keeps one)
    #[serde(default)]
    pub tags: Vec<String>,
}

/// A mark selections can carry: a name and its colour (Settings -> Tags).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tag {
    pub name: String,
    pub color: [u8; 3],
}

pub fn default_tags() -> Vec<Tag> {
    let t = |n: &str, c: [u8; 3]| Tag { name: n.into(), color: c };
    vec![t("Crystal", [90, 200, 120]), t("Cross", [235, 190, 70]), t("Dirt", [150, 150, 150]), t("Other", [185, 120, 210])]
}

fn focus_every() -> usize {
    4
}

fn focus_gate() -> f64 {
    0.8
}

fn focus_retries() -> usize {
    2
}

fn one() -> usize {
    1
}

fn opaque() -> f32 {
    1.0
}

impl Selection {
    /// The map shown and cut: the newest quality scan, else the newest quick one.
    pub fn best_scan(&self) -> Option<&Scan> {
        if let Some(sh) = &self.shown {
            if let Some(sc) = self.scans.iter().find(|s| s.map.as_deref() == Some(sh.as_str())) {
                return Some(sc);
            }
        }
        // the round chosen by vote, while it is the latest group of rounds
        if let Some(c) = &self.chosen {
            if let Some(sc) = self.scans.iter().find(|s| s.map.as_deref() == Some(c.as_str())) {
                let later = self.scans.iter().rev().take_while(|s| s.map.as_deref() != Some(c.as_str())).any(|s| s.map.is_some() && s.variant.as_ref().map(|v| &v.group) != sc.variant.as_ref().map(|v| &v.group));
                if !later {
                    return Some(sc);
                }
            }
        }
        let done = |m: Mode| self.scans.iter().rev().find(|s| s.mode == m && s.map.is_some());
        done(Mode::Quality).or_else(|| done(Mode::Quick))
    }
}

/// A cross marked by hand on a stitched map, with its lattice number (X, Y).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cross {
    pub at: P2,
    /// its lattice numbers (X, Y), as the operator signed it; None until signed
    #[serde(default)]
    pub label: Option<[i32; 2]>,
    /// the selection whose map it was marked on (None: old projects, the base map)
    #[serde(default)]
    pub sel: Option<u32>,
    /// where it is on that map as stitched (stage um before the map's correction): the cross goes with its map
    #[serde(default)]
    pub raw: Option<P2>,
    /// the stitch (map folder) it was marked on: each stitch has its own crosses (None: old projects, any map)
    #[serde(default)]
    pub map: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sample {
    pub name: String,
    pub selections: Vec<Selection>,
    #[serde(default)]
    pub crosses: Vec<Cross>,
    /// focus points set by hand, per objective (x, y, z um): scans start each frame at the z they give there
    #[serde(default)]
    pub focus_marks: std::collections::BTreeMap<String, Vec<[f64; 3]>>,
    #[serde(default)]
    pub lattice: Option<Lattice>,
    /// the lithography drawing laid over the maps (Draft editor): fixed while the frames are fitted to it
    #[serde(default)]
    pub overlay: Overlay,
    /// the selection the lattice was marked on (its map is the base: the lattice moves with it, the other maps
    /// are aligned onto it)
    #[serde(default)]
    pub lattice_sel: Option<u32>,
    /// the lithography crosses on this sample (from its drawing): their numbers give exact drawing coordinates
    #[serde(default)]
    pub design: Option<Design>,
    /// crosses found on the base map by "Fit to all crosses" (numbered by the lattice), used in the fit too as
    /// long as the signed crosses are those it was done with (`auto_for`)
    #[serde(default)]
    pub auto_marks: Vec<(P2, [i32; 2])>,
    #[serde(default)]
    pub auto_for: Vec<(P2, [i32; 2])>,
    /// the view is turned by this much (degrees) so the lattice stands level on the screen
    #[serde(default)]
    pub turn_deg: f64,
    /// notes on the sample (Markdown): substrate, crosses, what was found; into the lab journal
    #[serde(default)]
    pub comment: String,
    /// +1 / -1: how the drawing's Y turns from its X on the stage (the stage may be mirrored against the
    /// sample), found by comparing the map with the drawing (its numbers are not symmetric); None: not known
    #[serde(default)]
    pub hand: Option<f64>,
    /// the substrate's lattice, chosen by the operator from a list before the first scan: "el56" (e-beam,
    /// 90 um) or "opt30" (optical, 200 um); MStitch refuses to scan without it
    #[serde(default)]
    pub substrate_lattice: Option<String>,
}

impl Sample {
    /// The crosses found automatically still belong to these signed crosses.
    pub fn auto_valid(&self) -> bool {
        let signed: Vec<(P2, [i32; 2])> = self.crosses.iter().filter_map(|c| c.label.map(|l| (c.at, l))).collect();
        !self.auto_marks.is_empty()
            && signed.len() == self.auto_for.len()
            && signed.iter().zip(&self.auto_for).all(|(a, b)| a.1 == b.1 && (a.0[0] - b.0[0]).abs() < 1e-6 && (a.0[1] - b.0[1]).abs() < 1e-6)
    }

    /// How far around a cross's expected place to look for it (um): for the drawing's crosses (arms 5 um each
    /// way, numbers about 10 um off) small, so a number is not taken for the cross; else a part of the pitch.
    pub fn cross_radius_um(&self, l: &Lattice) -> f64 {
        match &self.design {
            Some(_) => 6.5,
            None => {
                let p = l.pitch();
                (0.3 * p[0].min(p[1])).min(25.0)
            }
        }
    }

    /// Where the crosses truly are, for pinning: the lattice, at the drawing's pitch when the sample has one.
    pub fn true_lattice(&self) -> Option<Lattice> {
        let l = self.lattice.clone()?;
        Some(match &self.design {
            Some(d) => {
                let mut marks: Vec<(P2, [i32; 2])> = self.crosses.iter().filter_map(|c| c.label.map(|k| (c.at, k))).collect();
                if self.auto_valid() {
                    marks.extend(self.auto_marks.iter().cloned());
                }
                l.with_pitch(&marks, d.pitch)
            }
            None => l,
        })
    }

    pub fn new(name: &str) -> Sample {
        Sample { name: name.into(), selections: vec![], crosses: vec![], lattice: None, overlay: Overlay::default(), lattice_sel: None, design: None, auto_marks: vec![], auto_for: vec![], turn_deg: 0.0, hand: None, comment: String::new(), focus_marks: Default::default(), substrate_lattice: None }
    }

    /// The box around all selections.
    pub fn extent(&self) -> Option<Rect> {
        self.selections.iter().map(|s| s.rect).reduce(|a, b| a.union(&b))
    }

    /// The lattice through these crosses: square with a drawing; the hand as found when the crosses cannot tell.
    pub fn fit_marks(&self, marks: &[(P2, [i32; 2])]) -> Result<Lattice, String> {
        if self.design.is_some() {
            Lattice::fit_square_hand(marks, self.hand, false)
        } else {
            // strictly rectangular: right angles, never a rhomb
            Lattice::fit_rect_hand(marks, Some(self.hand.unwrap_or(1.0)))
        }
    }

    /// The base: the selection whose signed crosses carry the lattice. The one the lattice was first marked on
    /// while it has 2 signed crosses; else the one with most (2 at least); None: all crosses together.
    /// A cross counts while the stitch it was marked on is the one shown for its selection.
    pub fn cross_active(&self, c: &Cross) -> bool {
        match (&c.map, c.sel) {
            (Some(m), Some(id)) => self.selections.iter().find(|s| s.id == id).is_some_and(|s| s.best_scan().and_then(|b| b.map.as_ref()) == Some(m)),
            _ => true,
        }
    }

    pub fn base_sel(&self) -> Option<u32> {
        let count = |id: u32| self.crosses.iter().filter(|c| c.label.is_some() && c.sel == Some(id) && self.cross_active(c)).count();
        if let Some(b) = self.lattice_sel {
            if count(b) >= 2 && self.selections.iter().any(|s| s.id == b) {
                return Some(b);
            }
        }
        let mut ids: Vec<u32> = self.crosses.iter().filter_map(|c| c.sel).filter(|id| self.selections.iter().any(|s| s.id == *id)).collect();
        ids.sort();
        ids.dedup();
        ids.into_iter().map(|id| (count(id), std::cmp::Reverse(id))).filter(|(n, _)| *n >= 2).max().map(|(_, id)| id.0)
    }

    pub fn refit(&mut self) -> Result<(), String> {
        // only crosses the operator has signed: the numbers of all the others follow from them. With crosses
        // marked on several maps, those of the base map carry the lattice (the other maps are brought onto it by
        // their own crosses); crosses of no map (old projects) count with the base
        let base = self.base_sel();
        if base.is_some() {
            self.lattice_sel = base;
        }
        let mut marks: Vec<(P2, [i32; 2])> = self.crosses.iter().filter(|c| self.cross_active(c) && (base.is_none() || c.sel.is_none() || c.sel == base)).filter_map(|c| c.label.map(|l| (c.at, l))).collect();
        if marks.len() < 2 {
            self.lattice = None;
            return Ok(());
        }
        // the crosses found by "Fit to all crosses", while the signed ones are still those: grown outwards from
        // the signed ones, each taken only if it lies within 1.5 um of the lattice through those taken so far (a
        // cross numbered wrong, as in a project whose lattice had drifted, is left out instead of bending it)
        if self.auto_valid() {
            let signed = marks.clone();
            let dist = |k: [i32; 2]| signed.iter().map(|s| (s.1[0] - k[0]).abs().max((s.1[1] - k[1]).abs())).min().unwrap_or(0);
            let mut auto: Vec<(P2, [i32; 2])> = self.auto_marks.iter().filter(|a| !signed.iter().any(|s| s.1 == a.1)).cloned().collect();
            auto.sort_by_key(|a| dist(a.1));
            let mut l = self.fit_marks(&marks)?;
            for (k, a) in auto.iter().enumerate() {
                if crate::geom::len(crate::geom::sub(a.0, l.at(a.1[0] as f64, a.1[1] as f64))) < 1.5 {
                    marks.push(*a);
                    // refit now and then (the lattice good further out as more crosses hold it)
                    if k % 4 == 3 {
                        l = self.fit_marks(&marks)?;
                    }
                }
            }
        }
        // the drawing's crosses are square: the lattice is too (shift, turn, one pitch; maybe mirrored)
        let fit = self.fit_marks(&marks);
        match fit {
            Ok(l) => {
                self.lattice = Some(l);
                Ok(())
            }
            Err(e) => {
                self.lattice = None;
                Err(e)
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScanSettings {
    /// overlap of neighbouring frames, part of the field
    pub overlap_quick: f64,
    pub overlap_quality: f64,
    /// the map's look (brightness only, no pixel moves): soft seams with brightness matching, and the map cut to one
    /// rectangle; MStitch reads them at every stitch
    #[serde(default = "yes")]
    pub blend_seams: bool,
    #[serde(default = "yes")]
    pub crop_rect: bool,
    pub settle_ms: f64,
    /// every frame is approached from the same side, from this far back (no backlash in the data)
    pub back_um: f64,
    /// MStitch command line (until its C API is linked in)
    pub mstitch: String,
    /// look for focus when a frame is blurred (see focus.rs)
    #[serde(default = "yes")]
    pub autofocus: bool,
    /// the autofocus keeps z within +- this of where the scan started (0: no limit)
    #[serde(default = "focus_window")]
    pub focus_window_um: f64,
    /// how far up and down in z the scale is measured (Calibrate, Scale vs focus)
    #[serde(default = "zscale_dz")]
    pub zscale_dz_um: f64,
    /// rounds of a quality scan (each scanned and stitched anew, the best kept by vote); quick: always 1
    #[serde(default = "quality_rounds")]
    pub quality_rounds: usize,
    /// the focus sweep's steps, um (0: from the objective's depth of field), a small sweep every N frames, the gate
    #[serde(default)]
    pub focus_coarse_um: f64,
    #[serde(default)]
    pub focus_fine_um: f64,
    #[serde(default = "focus_every")]
    pub focus_every: usize,
    #[serde(default = "focus_gate")]
    pub focus_gate: f64,
    #[serde(default = "focus_retries")]
    pub focus_retries: usize,
    /// a scan pauses and asks when focus stays at the edge of the whole range
    #[serde(default = "yes")]
    pub focus_ask: bool,
    /// export: pictures at 1 / this of the map's resolution (1, 2, 4); a zip instead of a folder
    #[serde(default = "one")]
    pub export_scale: usize,
    #[serde(default)]
    pub export_zip: bool,
    /// the drawing as DWG (through the ODA File Converter), else DXF
    #[serde(default)]
    pub export_dwg: bool,
    /// export: each square's picture reaches this far past its crosses (um), crosses whole, neighbours overlap
    #[serde(default = "export_pad")]
    pub export_pad_um: f64,
    /// export: the selections' layers this % transparent in the DXF (AutoCAD's layer transparency)
    /// (a new name: the old setting, 70 % by default, made the pictures nearly invisible in TrueView)
    #[serde(default, rename = "export_layer_transparency")]
    pub export_transparency: u8,
    /// export: the folder's name under export/ (the same name again overwrites it); empty: sample and time
    #[serde(default)]
    pub export_name: String,
    /// frames averaged at every place of a scan (noise down by its square root: the faint texture of the
    /// substrate starts to match)
    #[serde(default = "average_frames")]
    pub average_frames: usize,
    /// a map is accepted when its held-out crosses are all within this of the drawing (um)
    #[serde(default = "accept_um")]
    pub accept_um: f64,
    /// settings brought to precise stitching once (0.9: overlap, settling, averaging)
    #[serde(default)]
    pub precise_v: u32,
    /// blurred: less sharp than this part of the last sharp frames
    #[serde(default = "focus_drop")]
    pub focus_drop: f64,
    /// how focus is found: Fast, Precise
    #[serde(default)]
    pub focus_mode: crate::focus::Mode,
    /// what "sharp" means for the autofocus (hifrac by default; the others to compare)
    #[serde(default)]
    pub focus_metric: crate::focus::Metric,
    /// hifrac's cut, cycles per binned pixel, per objective (0.15 when not set)
    #[serde(default)]
    pub hifrac_k: std::collections::BTreeMap<String, f64>,
    /// MStitch's quality limits changed from their defaults (name -> value), passed as --param
    #[serde(default)]
    pub stitch_limits: std::collections::BTreeMap<String, f64>,
    /// a lab journal (PDF + Markdown) with every export
    #[serde(default = "yes")]
    pub journal: bool,
    /// how far up and down it may look, um
    #[serde(default = "focus_max")]
    pub focus_max_um: f64,
    /// PageUp / PageDown move z by this much, um
    #[serde(default = "z_step")]
    pub z_step_um: f64,
}

fn z_step() -> f64 {
    5.0
}

fn yes() -> bool {
    true
}
fn focus_drop() -> f64 {
    0.8
}
fn focus_max() -> f64 {
    100.0
}

/// MStitch's quality limits as Settings shows them: (name, label, default, min, max, step, decimals, help).
pub const STITCH_LIMITS: [(&str, &str, f64, f64, f64, f64, usize, &str); 8] = [
    ("target_um", "held-out crosses, um", 0.10, 0.02, 2.0, 0.005, 3, "rms of the crosses left out of the solve against the drawing: the stitch's accuracy"),
    ("max_chi2", "pair residuals (chi2)", 25.0, 1.0, 400.0, 0.5, 1, "variance factor of the pairs against their ECC sigma; 25 = residuals 5x their sigma"),
    ("max_pair_outliers", "pair outliers, part", 0.05, 0.0, 0.5, 0.005, 3, "share of overlaps thrown out as wrong"),
    ("max_cross_outliers", "cross outliers, part", 0.05, 0.0, 0.5, 0.005, 3, "share of crosses thrown out as wrong"),
    ("stability_um", "passes agree, um", 0.05, 0.005, 1.0, 0.005, 3, "two passes must place the frames the same within this"),
    ("max_stage_scale_dev", "stage scale off, part", 0.03, 0.001, 0.2, 0.001, 3, "how far the stage's scale may be from the crosses' before its predictions are not trusted"),
    ("max_A_change", "scale vs calibration, part", 0.002, 0.0002, 0.05, 0.0005, 4, "scale and rotation against the calibration (relative)"),
    ("max_passes", "passes at most", 4.0, 1.0, 8.0, 1.0, 0, "whole passes over the region before it stops"),
];

impl ScanSettings {
    /// --param arguments for MStitch: the limits changed from their defaults
    pub fn limit_args(&self) -> Vec<String> {
        let mut out = vec![];
        for (k, v) in &self.stitch_limits {
            out.push("--param".to_string());
            out.push(if *k == "max_passes" { format!("{k}={}", v.round() as i64) } else { format!("{k}={v}") });
        }
        out
    }

    /// hifrac's cut for this objective
    pub fn k_cut(&self, objective: &str) -> f64 {
        self.hifrac_k.get(objective).copied().unwrap_or(0.15)
    }
}

impl Default for ScanSettings {
    fn default() -> Self {
        ScanSettings { overlap_quick: 0.25, overlap_quality: 0.5, blend_seams: true, crop_rect: true, settle_ms: 150.0, back_um: 20.0, mstitch: "python -m mstitch".into(), autofocus: true, focus_window_um: focus_window(), zscale_dz_um: zscale_dz(), quality_rounds: quality_rounds(), export_pad_um: export_pad(), export_transparency: 0, focus_drop: 0.8, focus_mode: crate::focus::Mode::Precise, focus_metric: crate::focus::Metric::Hifrac, hifrac_k: Default::default(), stitch_limits: Default::default(), journal: true, focus_max_um: 100.0, z_step_um: 5.0, focus_coarse_um: 0.0, focus_fine_um: 0.0, focus_every: 4, focus_gate: 0.8, focus_retries: 2, focus_ask: true, export_scale: 1, export_zip: false, export_dwg: false, export_name: String::new(), average_frames: average_frames(), accept_um: accept_um(), precise_v: 1 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    /// optics of each objective (scale, camera turn, distortion), calibrated one by one
    #[serde(default)]
    pub objectives: Vec<Optics>,
    /// the objective on the microscope now (live picture, calibration, new selections)
    #[serde(default)]
    pub current: usize,
    /// projects from before objectives: their one set of optics
    #[serde(default, skip_serializing)]
    optics: Option<Optics>,
    /// one motor step, um: selections snap to it
    pub step_um: f64,
    pub samples: Vec<Sample>,
    pub active: usize,
    pub scan: ScanSettings,
    pub next_id: u32,
    /// white balance: gains for red, green, blue (live, maps, exported squares; raw frames stay raw)
    #[serde(default = "no_balance")]
    pub wb: [f64; 3],
    /// light level used when the light is switched on (1..5), laser power when the laser is (mW)
    #[serde(default = "light_on")]
    pub light_level: u32,
    #[serde(default)]
    pub laser_mw: u32,
    /// the marks selections can carry (Settings -> Tags)
    #[serde(default = "default_tags")]
    pub tags: Vec<Tag>,
    /// notes on the project (Markdown), into the lab journal
    #[serde(default)]
    pub comment: String,
    /// the scan queue, kept with the project: nothing is lost if the program is closed or crashes
    #[serde(default)]
    pub queue: Vec<crate::Task>,
    #[serde(default)]
    pub queue_paused: bool,
    /// scans started and not finished (closed or crashed mid-scan): put back into the queue at the next start
    #[serde(default)]
    pub running: Vec<crate::Task>,
    /// how the map stands on the screen and the arrows move, for this project
    #[serde(default)]
    pub view: Option<serde_json::Value>,
    #[serde(skip)]
    pub folder: PathBuf,
}

fn light_on() -> u32 {
    3
}

fn no_balance() -> [f64; 3] {
    [1.0, 1.0, 1.0]
}

/// Nominal optics until calibrated (MindVision 2592 x 1944, pixel 2.2 um behind the microscope's tube).
fn default_objectives() -> Vec<Optics> {
    [("10x", 0.5), ("20x", 0.25), ("50x", 0.1), ("100x", 0.05)].iter().map(|(n, u)| Optics::guess(n, *u, [2592, 1944])).collect()
}

const COLORS: [[u8; 3]; 8] =
    [[230, 80, 60], [60, 150, 230], [70, 190, 90], [230, 170, 40], [170, 90, 220], [40, 190, 190], [230, 100, 170], [140, 140, 140]];

impl Project {
    pub fn new(folder: &Path) -> Project {
        Project {
            name: folder.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "project".into()),
            objectives: default_objectives(),
            current: 0,
            optics: None,
            step_um: 5.556,
            samples: vec![Sample::new("Sample 1")],
            active: 0,
            scan: ScanSettings::default(),
            next_id: 1,
            wb: no_balance(),
            light_level: light_on(),
            laser_mw: 0,
            tags: default_tags(),
            comment: String::new(),
            queue: vec![],
            queue_paused: false,
            running: vec![],
            view: None,
            folder: folder.to_path_buf(),
        }
    }

    pub fn open(folder: &Path) -> Result<Project, String> {
        let f = folder.join("project.json");
        if !f.exists() {
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
            let p = Project::new(folder);
            p.save()?;
            return Ok(p);
        }
        let s = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        let mut p: Project = serde_json::from_str(&s).map_err(|e| format!("{}: {e}", f.display()))?;
        p.folder = folder.to_path_buf();
        if p.objectives.is_empty() {
            p.objectives = p.optics.take().map(|o| vec![o]).unwrap_or_else(default_objectives);
        }
        p.current = p.current.min(p.objectives.len() - 1);
        if p.samples.is_empty() {
            p.samples.push(Sample::new("Sample 1"));
        }
        p.active = p.active.min(p.samples.len() - 1);
        // brought to precise stitching once (speed given for accuracy): half the field overlapping, the stage
        // let settle, frames averaged
        if p.scan.precise_v < 1 {
            p.scan.overlap_quality = p.scan.overlap_quality.max(0.5);
            p.scan.settle_ms = p.scan.settle_ms.max(150.0);
            p.scan.average_frames = p.scan.average_frames.max(4);
            p.scan.precise_v = 1;
        }
        // 0.13.1: the regions MStitchX asked for again were made into "<name> reshoot" selections; the scan now
        // takes such frames again itself. Those never scanned go (with their place in the queue); scanned ones stay
        let mut gone: Vec<u32> = vec![];
        for smp in p.samples.iter_mut() {
            smp.selections.retain(|s| {
                let auto = s.name.ends_with(" reshoot") && s.scans.is_empty();
                if auto {
                    gone.push(s.id);
                }
                !auto
            });
        }
        if !gone.is_empty() {
            p.queue.retain(|t| !gone.contains(&t.selection));
        }
        // the objectives' flat fields (a missing or broken file: none)
        for o in p.objectives.iter_mut() {
            if let Some(f) = &o.flat_file {
                o.flat = crate::flat::Flat::load(&folder.join(f)).ok().map(std::sync::Arc::new);
            }
        }
        Ok(p)
    }

    /// Written to a temporary file first, then renamed: a crash never leaves half a project.
    pub fn save(&self) -> Result<(), String> {
        let tmp = self.folder.join("project.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, self.folder.join("project.json")).map_err(|e| e.to_string())
    }

    /// The objective on the microscope now.
    pub fn optics(&self) -> &Optics {
        &self.objectives[self.current]
    }
    pub fn optics_mut(&mut self) -> &mut Optics {
        &mut self.objectives[self.current]
    }
    /// A selection's objective (by name; the current one if it has none or an unknown one).
    pub fn optics_of(&self, s: &Selection) -> &Optics {
        self.objectives.iter().find(|o| o.objective == s.objective).unwrap_or(self.optics())
    }

    pub fn sample(&self) -> &Sample {
        &self.samples[self.active]
    }
    pub fn sample_mut(&mut self) -> &mut Sample {
        &mut self.samples[self.active]
    }

    pub fn add_selection(&mut self, rect: Rect) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let n = self.sample().selections.len();
        let color = COLORS[(id as usize - 1) % COLORS.len()];
        let objective = self.optics().objective.clone();
        self.sample_mut().selections.insert(0, Selection {
            chosen: None,
            shown: None,
            id,
            name: format!("Selection {}", n + 1),
            rect,
            color,
            visible: true,
            export: false,
            aligned: false,
            manual: false,
            drawn: false,
            cut: true,
            scans: vec![],
            fix: None,
            objective,
            opacity: 1.0,
            comment: String::new(),
            tags: vec![],
        });
        id
    }

    pub fn selection_mut(&mut self, id: u32) -> Option<&mut Selection> {
        self.samples.iter_mut().flat_map(|s| s.selections.iter_mut()).find(|s| s.id == id)
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.folder.join(rel)
    }
}

fn focus_window() -> f64 {
    50.0
}

/// The crosses of a lithography drawing: cross (X, Y), numbered from 1, at origin + ((X - 1) px, (Y - 1) py)
/// in the drawing's coordinates (um; x right, y up).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Design {
    pub name: String,
    pub origin: P2,
    pub pitch: P2,
    pub n: [i32; 2],
}

impl Design {
    pub fn at(&self, x: f64, y: f64) -> P2 {
        [self.origin[0] + (x - 1.0) * self.pitch[0], self.origin[1] + (y - 1.0) * self.pitch[1]]
    }

    /// The layouts in use (from opt_7x7_with_el_lit_1.dxf and el_lit_mark.dxf).
    pub fn builtins() -> Vec<Design> {
        vec![
            Design { name: "Optical 30 x 30, 200 um (opt_7x7)".into(), origin: [-3372.4, -3364.48], pitch: [200.0, 200.0], n: [30, 30] },
            Design { name: "E-beam 56 x 56, 90 um (el_lit_mark)".into(), origin: [-2528.144, -2436.398], pitch: [90.0, 90.0], n: [56, 56] },
        ]
    }
}


fn average_frames() -> usize {
    4
}

fn accept_um() -> f64 {
    0.1
}

fn zscale_dz() -> f64 {
    5.0
}

fn export_pad() -> f64 {
    20.0
}
fn quality_rounds() -> usize {
    3
}

/// The drawing over the maps: which (litho key "opt" / "el", "" = off), where (its cross `at_cross` on the stage
/// point `anchor`), turned by `angle_deg` (0.1 degree steps) and mirrored or not (`hand`: drawing y up -> stage
/// b = a turned a quarter one way or the other). It stays put: the frames are moved onto it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Overlay {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub anchor: P2,
    #[serde(default = "mid_cross")]
    pub at_cross: [i32; 2],
    #[serde(default)]
    pub angle_deg: f64,
    #[serde(default = "plus_one")]
    pub hand: f64,
    #[serde(default = "half")]
    pub opacity: f32,
    #[serde(default)]
    pub placed: bool,
}

fn mid_cross() -> [i32; 2] {
    [15, 15]
}
fn plus_one() -> f64 {
    1.0
}
fn half() -> f32 {
    0.6
}

impl Default for Overlay {
    fn default() -> Self {
        Overlay { key: String::new(), anchor: [0.0, 0.0], at_cross: mid_cross(), angle_deg: 0.0, hand: 1.0, opacity: 0.6, placed: false }
    }
}
