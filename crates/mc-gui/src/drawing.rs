//! A small DXF writer (AutoCAD 2010, micrometres). It fills an empty drawing made by ezdxf
//! (`tools/make_dxf_template.py`), so the tables, layouts and dictionaries AutoCAD expects are all there;
//! this adds layers, lines, polylines, texts and raster images with their definitions.

const TEMPLATE: &str = include_str!("drawing_template.dxf");
/// handles inside the template (printed by the template script; checked by a test)
const ROOT: &str = "A";
const MODEL_SPACE: &str = "17";
const LAYER_TABLE: &str = "1";
const PLOT_STYLE: &str = "13";
const MATERIAL: &str = "21";
const FIRST_FREE: u64 = 0x33;

pub struct Dxf {
    next: u64,
    layers: String,
    entities: String,
    objects: String,
    images: Vec<(String, String)>, // (name, IMAGEDEF handle)
    image_dict: String,
    raster_vars: String,
    /// what the entities cover: the drawing opens zoomed to it
    ext: [f64; 4],
}

/// one pair: the group code right-aligned in 3, then the value
fn pair(out: &mut String, code: i32, v: impl std::fmt::Display) {
    use std::fmt::Write;
    let _ = write!(out, "{code:>3}\n{v}\n");
}

/// a number exactly as f64 (the shortest text that reads back to the same number)
fn num(v: f64) -> String {
    let s = format!("{v:?}");
    if s.contains('e') {
        format!("{v:.12}")
    } else {
        s
    }
}

impl Dxf {
    pub fn new() -> Dxf {
        let mut d = Dxf { next: FIRST_FREE, layers: String::new(), entities: String::new(), objects: String::new(), images: vec![], image_dict: String::new(), raster_vars: String::new(), ext: [f64::MAX, f64::MAX, f64::MIN, f64::MIN] };
        d.image_dict = d.handle();
        d.raster_vars = d.handle();
        d
    }

    fn cover(&mut self, p: [f64; 2]) {
        if p[0].is_finite() && p[1].is_finite() {
            self.ext = [self.ext[0].min(p[0]), self.ext[1].min(p[1]), self.ext[2].max(p[0]), self.ext[3].max(p[1])];
        }
    }

    fn handle(&mut self) -> String {
        let h = format!("{:X}", self.next);
        self.next += 1;
        h
    }

    /// colour: AutoCAD index 1..255; rgb: true colour shown instead when given
    pub fn layer(&mut self, name: &str, color: u8, rgb: Option<[u8; 3]>) {
        self.layer_t(name, color, rgb, 0);
    }

    /// As `layer`, `transparency` % transparent (0..90, AutoCAD's layer transparency: changeable there)
    pub fn layer_t(&mut self, name: &str, color: u8, rgb: Option<[u8; 3]>, transparency: u8) {
        let h = self.handle();
        let o = &mut self.layers;
        pair(o, 0, "LAYER");
        pair(o, 5, &h);
        pair(o, 330, LAYER_TABLE);
        pair(o, 100, "AcDbSymbolTableRecord");
        pair(o, 100, "AcDbLayerTableRecord");
        pair(o, 2, name);
        pair(o, 70, 0);
        pair(o, 62, color);
        if let Some([r, g, b]) = rgb {
            pair(o, 420, (r as u32) << 16 | (g as u32) << 8 | b as u32);
        }
        pair(o, 6, "Continuous");
        pair(o, 370, -3);
        pair(o, 390, PLOT_STYLE);
        pair(o, 347, MATERIAL);
        if transparency > 0 {
            let alpha = (255.0 * (100.0 - transparency.min(90) as f64) / 100.0).round() as u32;
            pair(o, 1001, "AcCmTransparency");
            pair(o, 1071, 0x0200_0000u32 | alpha);
        }
    }

    fn entity(&mut self, kind: &str, layer: &str) -> String {
        let h = self.handle();
        let o = &mut self.entities;
        pair(o, 0, kind);
        pair(o, 5, &h);
        pair(o, 330, MODEL_SPACE);
        pair(o, 100, "AcDbEntity");
        pair(o, 8, layer);
        h
    }

    pub fn line(&mut self, layer: &str, a: [f64; 2], b: [f64; 2]) {
        self.cover(a);
        self.cover(b);
        self.entity("LINE", layer);
        let o = &mut self.entities;
        pair(o, 100, "AcDbLine");
        for (c, v) in [(10, a[0]), (20, a[1]), (30, 0.0), (11, b[0]), (21, b[1]), (31, 0.0)] {
            pair(o, c, num(v));
        }
    }

    pub fn polyline(&mut self, layer: &str, pts: &[[f64; 2]], closed: bool) {
        for p in pts {
            self.cover(*p);
        }
        self.entity("LWPOLYLINE", layer);
        let o = &mut self.entities;
        pair(o, 100, "AcDbPolyline");
        pair(o, 90, pts.len());
        pair(o, 70, if closed { 1 } else { 0 });
        for p in pts {
            pair(o, 10, num(p[0]));
            pair(o, 20, num(p[1]));
        }
    }

    /// text whose lower left corner is at `at`
    pub fn text(&mut self, layer: &str, at: [f64; 2], height: f64, s: &str) {
        self.cover(at);
        self.entity("TEXT", layer);
        let o = &mut self.entities;
        pair(o, 100, "AcDbText");
        for (c, v) in [(10, at[0]), (20, at[1]), (30, 0.0), (40, height)] {
            pair(o, c, num(v));
        }
        pair(o, 1, s);
        pair(o, 100, "AcDbText");
    }

    /// A raster picture `file` (path relative to the drawing) of `px` pixels; its lower left corner at `at`,
    /// one pixel `du` x `dv` drawing units. Row 0 of the file is the top of the picture.
    pub fn image(&mut self, layer: &str, file: &str, px: [usize; 2], at: [f64; 2], du: f64, dv: f64) {
        self.cover(at);
        self.cover([at[0] + du * px[0] as f64, at[1] + dv * px[1] as f64]);
        let def = self.handle();
        let reactor = self.handle();
        let e = self.entity("IMAGE", layer);
        let o = &mut self.entities;
        pair(o, 100, "AcDbRasterImage");
        pair(o, 90, 0);
        for (c, v) in [(10, at[0]), (20, at[1]), (30, 0.0), (11, du), (21, 0.0), (31, 0.0), (12, 0.0), (22, dv), (32, 0.0), (13, px[0] as f64), (23, px[1] as f64)] {
            pair(o, c, num(v));
        }
        pair(o, 340, &def);
        pair(o, 70, 1 | 2 | 8); // show, show when turned, transparency
        pair(o, 280, 0);
        pair(o, 281, 50);
        pair(o, 282, 50);
        pair(o, 283, 0);
        pair(o, 360, &reactor);
        pair(o, 71, 1);
        pair(o, 91, 2);
        for (c, v) in [(14, -0.5), (24, -0.5), (14, px[0] as f64 - 0.5), (24, px[1] as f64 - 0.5)] {
            pair(o, c, num(v));
        }
        pair(o, 290, 0);
        // its definition (owned by the image dictionary) and the reactor that ties the two
        let o = &mut self.objects;
        pair(o, 0, "IMAGEDEF");
        pair(o, 5, &def);
        pair(o, 102, "{ACAD_REACTORS");
        pair(o, 330, &self.image_dict);
        pair(o, 330, &reactor);
        pair(o, 102, "}");
        pair(o, 330, &self.image_dict);
        pair(o, 100, "AcDbRasterImageDef");
        pair(o, 90, 0);
        pair(o, 1, file);
        pair(o, 10, num(px[0] as f64));
        pair(o, 20, num(px[1] as f64));
        pair(o, 11, num(1.0));
        pair(o, 21, num(1.0));
        pair(o, 280, 1);
        pair(o, 281, 0);
        pair(o, 0, "IMAGEDEF_REACTOR");
        pair(o, 5, &reactor);
        pair(o, 330, &e);
        pair(o, 100, "AcDbRasterImageDefReactor");
        pair(o, 90, 2);
        pair(o, 330, &e);
        // names in the image dictionary must be unique
        let name = format!("{}_{}", file.replace(['/', '\\', '.'], "_"), self.images.len());
        self.images.push((name, def));
    }

    pub fn text_out(self) -> String {
        let t = TEMPLATE;
        self.text_out_with(t)
    }

    pub fn text_out_with(mut self, template: &str) -> String {
        let mut classes = String::new();
        let mut root = String::new();
        let mut objects = String::new();
        if !self.images.is_empty() {
            for (name, cpp, flags, ent) in [("RASTERVARIABLES", "AcDbRasterVariables", 0, 0), ("IMAGE", "AcDbRasterImage", 2175, 1), ("IMAGEDEF", "AcDbRasterImageDef", 0, 0), ("IMAGEDEF_REACTOR", "AcDbRasterImageDefReactor", 1, 0)] {
                if template.replace('\r', "").contains(&format!("CLASS\n  1\n{name}\n")) {
                    continue;
                }
                pair(&mut classes, 0, "CLASS");
                pair(&mut classes, 1, name);
                pair(&mut classes, 2, cpp);
                pair(&mut classes, 3, "ISM");
                pair(&mut classes, 90, flags);
                pair(&mut classes, 91, 0);
                pair(&mut classes, 280, 0);
                pair(&mut classes, 281, ent);
            }
            pair(&mut root, 3, "ACAD_IMAGE_DICT");
            pair(&mut root, 350, &self.image_dict);
            pair(&mut root, 3, "ACAD_IMAGE_VARS");
            pair(&mut root, 350, &self.raster_vars);
            let o = &mut objects;
            pair(o, 0, "RASTERVARIABLES");
            pair(o, 5, &self.raster_vars);
            pair(o, 102, "{ACAD_REACTORS");
            pair(o, 330, ROOT);
            pair(o, 102, "}");
            pair(o, 330, ROOT);
            pair(o, 100, "AcDbRasterVariables");
            pair(o, 90, 0);
            pair(o, 70, 0); // no frames around the pictures
            pair(o, 71, 1); // high quality
            pair(o, 72, 0); // no units
            pair(o, 0, "DICTIONARY");
            pair(o, 5, &self.image_dict);
            pair(o, 102, "{ACAD_REACTORS");
            pair(o, 330, ROOT);
            pair(o, 102, "}");
            pair(o, 330, ROOT);
            pair(o, 100, "AcDbDictionary");
            pair(o, 281, 1);
            for (name, h) in &self.images {
                pair(o, 3, name);
                pair(o, 350, h);
            }
        }
        objects.push_str(&std::mem::take(&mut self.objects));
        let seed = format!("{:X}", self.next);
        let mut out = String::with_capacity(template.len() + self.entities.len() + objects.len() + 4096);
        // the template may come with Windows line ends (git on Windows checks text out with CR LF): a marker
        // must still be found, and the drawing written with plain LF throughout
        for line in template.split('\n').map(|l| l.trim_end_matches('\r')) {
            let part: &str = match line {
                "@HANDSEED@" => &seed,
                "@CLASSES@" => &classes,
                "@LAYERS@" => &self.layers,
                "@ENTITIES@" => &self.entities,
                "@ROOT@" => &root,
                "@OBJECTS@" => &objects,
                _ => {
                    out.push_str(line);
                    out.push('\n');
                    continue;
                }
            };
            out.push_str(part);
            if line == "@HANDSEED@" {
                out.push('\n');
            }
        }
        // the template ends with "EOF" and a newline already
        while out.ends_with("\n\n") {
            out.pop();
        }
        // opened, it shows everything: the extents in the header, the view on them (the template's view was a
        // 1000-unit square at 0, 0: in microns the pictures lay far outside it and nothing was seen)
        if self.ext[0] <= self.ext[2] {
            let e = self.ext;
            let n = |v: f64| num(v);
            for (key, x, y) in [("$EXTMIN", e[0], e[1]), ("$EXTMAX", e[2], e[3])] {
                let a = format!("{key}\n 10\n1e+20\n 20\n1e+20\n 30\n1e+20\n");
                let a2 = format!("{key}\n 10\n-1e+20\n 20\n-1e+20\n 30\n-1e+20\n");
                let b = format!("{key}\n 10\n{}\n 20\n{}\n 30\n0.0\n", n(x), n(y));
                out = out.replacen(&a, &b, 1).replacen(&a2, &b, 1);
            }
            if let Some(i) = out.find("*Active\n") {
                let (c, w, h) = ([(e[0] + e[2]) / 2.0, (e[1] + e[3]) / 2.0], e[2] - e[0], e[3] - e[1]);
                let tail = out[i..].replacen(" 12\n0.0\n 22\n0.0\n", &format!(" 12\n{}\n 22\n{}\n", n(c[0]), n(c[1])), 1).replacen(" 40\n1000.0\n", &format!(" 40\n{}\n", n((h.max(w / 1.6) * 1.05).max(1.0))), 1).replacen(" 41\n1.34\n", " 41\n1.6\n", 1);
                out.truncate(i);
                out.push_str(&tail);
            }
        }
        out
    }

    pub fn save(self, path: &std::path::Path) -> Result<(), String> {
        let tmp = path.with_extension("dxf.tmp");
        std::fs::write(&tmp, self.text_out()).map_err(|e| format!("{}: {e}", path.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    /// Opened, the drawing shows its content: the extents in the header and the view on them.
    #[test]
    fn opens_on_its_content() {
        let mut d = super::Dxf::new();
        d.layer("A", 1, None);
        d.image("A", ".\\a.png", [100, 50], [3000.0, 2000.0], 0.5, 0.5);
        d.line("A", [2900.0, 1900.0], [3100.0, 2100.0]);
        let t = d.text_out();
        assert!(t.contains("$EXTMIN\n 10\n2900.0\n 20\n1900.0\n"), "{}", &t[..400]);
        assert!(t.contains("$EXTMAX\n 10\n3100.0\n 20\n2100.0\n"));
        let v = &t[t.find("*Active").unwrap()..];
        assert!(v.contains(" 12\n3000.0\n 22\n2000.0\n"));
        assert!(!v[..600].contains(" 40\n1000.0\n"));
    }

    #[test]
    fn template_handles_are_the_ones_used() {
        let t = super::TEMPLATE;
        for m in ["@HANDSEED@", "@CLASSES@", "@LAYERS@", "@ENTITIES@", "@ROOT@", "@OBJECTS@"] {
            assert_eq!(t.split('\n').filter(|l| l.trim_end_matches('\r') == m).count(), 1, "{m}");
        }
        assert!(t.contains("DICTIONARY\n  5\nA\n330\n0\n"));
        assert!(t.contains("BLOCK_RECORD\n  5\n17\n"));
        // the template's own seed, before the marker replaced it: nothing in the template uses FIRST_FREE or above
        let max = t.split("\n  5\n").skip(1).filter_map(|s| u64::from_str_radix(s.split('\n').next()?, 16).ok()).max().unwrap();
        assert!(max < super::FIRST_FREE, "{max:X}");
    }

    /// Built on Windows the template comes with CR LF line ends (git checks text out so): the markers must
    /// still be replaced (else the drawing is the empty template, as exported up to 0.6.19).
    /// Each class once: a class twice (RASTERVARIABLES was) and AutoCAD / TrueView show no pictures.
    #[test]
    fn classes_once() {
        let mut d = super::Dxf::new();
        d.layer("L", 1, None);
        d.image("L", "a.png", [10, 10], [0.0, 0.0], 1.0, 1.0);
        let t = d.text_out_with(super::TEMPLATE);
        for c in ["RASTERVARIABLES", "IMAGE", "IMAGEDEF", "IMAGEDEF_REACTOR"] {
            assert_eq!(t.matches(&format!("CLASS\n  1\n{c}\n")).count(), 1, "{c}");
        }
    }

    #[test]
    fn crlf_template() {
        let crlf = super::TEMPLATE.replace("\r\n", "\n").replace('\n', "\r\n");
        let mut d = super::Dxf::new();
        d.layer("L", 1, None);
        d.line("L", [0.0, 0.0], [10.0, 0.0]);
        let out = d.text_out_with(&crlf);
        for m in ["@HANDSEED@", "@CLASSES@", "@LAYERS@", "@ENTITIES@", "@ROOT@", "@OBJECTS@"] {
            assert!(!out.contains(m), "{m} left in the drawing");
        }
        assert!(out.contains("\nLINE\n") && !out.contains('\r'));
    }
}
