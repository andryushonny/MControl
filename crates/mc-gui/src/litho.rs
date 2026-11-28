//! The lithography drawings the crosses come from, kept in the program: every outline of the original DXF as a
//! flat polyline (blocks exploded, arcs to points, hatches to their boundaries; made by litho/flatten.py), in the
//! drawing's own coordinates, the same as the export's. Goes under the pictures in the exported DXF.

use crate::geom::P2;

static OPT: &[u8] = include_bytes!("litho/opt.zst");
static EL: &[u8] = include_bytes!("litho/el.zst");

pub struct Outline {
    pub layer: String,
    pub closed: bool,
    pub pts: Vec<P2>,
}

/// The drawing of a built-in design, by its name ("Optical ..." / "E-beam ..."); None for any other.
pub fn key(design_name: &str) -> Option<&'static str> {
    let n = design_name.to_ascii_lowercase();
    if n.contains("opt_7x7") || n.starts_with("optical") {
        Some("opt")
    } else if n.contains("el_lit") || n.starts_with("e-beam") {
        Some("el")
    } else {
        None
    }
}

/// The outlines of drawing `key` whose box meets [lo, hi].
pub fn outlines(key: &str, lo: P2, hi: P2) -> Vec<Outline> {
    let data = match key {
        "opt" => OPT,
        "el" => EL,
        _ => return vec![],
    };
    let Ok(text) = zstd::stream::decode_all(data) else { return vec![] };
    let text = String::from_utf8_lossy(&text);
    let mut out = vec![];
    let mut layer = String::new();
    for l in text.lines() {
        if let Some(n) = l.strip_prefix("L ") {
            layer = n.trim().to_string();
            continue;
        }
        let v: Vec<&str> = l.split_ascii_whitespace().collect();
        if v.len() < 2 {
            continue;
        }
        let xs: Vec<f64> = v[2..].iter().filter_map(|q| q.parse().ok()).collect();
        let pts: Vec<P2> = xs.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
        if pts.len() < 2 {
            continue;
        }
        let (mut a, mut b) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in &pts {
            a = [a[0].min(p[0]), a[1].min(p[1])];
            b = [b[0].max(p[0]), b[1].max(p[1])];
        }
        if b[0] < lo[0] || b[1] < lo[1] || a[0] > hi[0] || a[1] > hi[1] {
            continue;
        }
        out.push(Outline { layer: layer.clone(), closed: v[0] == "1", pts });
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn crosses_where_the_designs_say() {
        // cross (1,1) of each drawing: outlines within a few um of the design's origin
        for (k, o) in [("opt", [-3372.4, -3364.48]), ("el", [-2528.144, -2436.398])] {
            let near = super::outlines(k, [o[0] - 3.0, o[1] - 3.0], [o[0] + 3.0, o[1] + 3.0]);
            assert!(!near.is_empty(), "{k}");
        }
    }
}
