//! Stage 8 (PLAN §7.4): sheet border detection.

use crate::parts::Tree;
use nest_geom::{Contour, Edge, P2};

/// Standard sheet sizes (mm, long × short) used to raise confidence.
pub const STANDARD_SHEETS: [(f64, f64); 8] = [
    (2000.0, 1000.0),
    (2500.0, 1250.0),
    (3000.0, 1500.0),
    (4000.0, 2000.0),
    (6000.0, 2000.0),
    (3000.0, 1250.0),
    (6000.0, 1500.0),
    (1500.0, 1000.0),
];

/// Share of the rectangle covered by hole-free children of different shapes above which they are taken
/// as parts on an old sheet rather than holes of a plate.
pub const BORDER_FILL: f64 = 0.5;
/// Number of equal simple holes from which a non-standard rectangle is an ambiguous perforated plate.
pub const PERFORATED_MIN_HOLES: usize = 8;

/// A detected border candidate.
#[derive(Clone, Debug, PartialEq)]
pub struct BorderCandidate {
    /// Contour index in the tree.
    pub contour: usize,
    /// Width × height (mm).
    pub size: (f64, f64),
    /// The size matches a standard sheet (±1 %).
    pub standard_size: bool,
    /// Ambiguous (a rectangular part with many equal simple holes, e.g. a perforated plate): always ask.
    pub ambiguous: bool,
    /// Number of contours directly inside it.
    pub children: usize,
}

/// Direction of a line edge (unit), `None` for arcs or zero length.
fn line_dir(e: &Edge) -> Option<P2> {
    match *e {
        Edge::Line { a, b } => {
            let d = b - a;
            let l = d.len();
            (l > 0.0).then(|| d.scale(1.0 / l))
        }
        Edge::Arc { .. } => None,
    }
}

/// True when the contour is a rectangle: only lines, 4 sides after merging collinear neighbours, right
/// angles within 0.01°.
pub fn is_rectangle(c: &Contour) -> bool {
    let mut dirs: Vec<P2> = Vec::new();
    for e in &c.edges {
        let Some(d) = line_dir(e) else { return false };
        match dirs.last() {
            Some(l) if l.cross(d).abs() < 1e-9 && l.dot(d) > 0.0 => {}
            _ => dirs.push(d),
        }
    }
    // the last and the first may be the same side
    if dirs.len() > 1
        && dirs[0].cross(dirs[dirs.len() - 1]).abs() < 1e-9
        && dirs[0].dot(dirs[dirs.len() - 1]) > 0.0
    {
        dirs.pop();
    }
    if dirs.len() != 4 {
        return false;
    }
    let tol = 0.01f64.to_radians().sin();
    (0..4).all(|k| dirs[k].dot(dirs[(k + 1) % 4]).abs() <= tol)
}

fn standard(w: f64, h: f64) -> bool {
    let (l, s) = if w >= h { (w, h) } else { (h, w) };
    STANDARD_SHEETS
        .iter()
        .any(|&(sl, ss)| (l - sl).abs() <= sl * 0.01 && (s - ss).abs() <= ss * 0.01)
}

/// Finds the border candidate among the top-level contours (at most one: the largest qualifying).
pub fn detect(tree: &Tree) -> Option<BorderCandidate> {
    let mut best: Option<BorderCandidate> = None;
    for r in tree.roots() {
        let c = &tree.contours[r].contour;
        if !is_rectangle(c) {
            continue;
        }
        let kids = tree.children(r);
        if kids.len() < 2 {
            continue;
        }
        // Do the children look like parts? (PLAN §7.4, refined in ADR-007.)
        // - Some child has holes of its own → clearly parts.
        // - Children of different shapes without holes → parts only when the rectangle has a standard
        //   sheet size or the children fill a large share of it; otherwise it is a plate with holes.
        // - Many children of one simple shape (perforated plate) → ambiguous: always ask.
        let with_holes = kids.iter().any(|&k| !tree.children(k).is_empty());
        let mut shapes: Vec<(i64, i64)> = kids
            .iter()
            .map(|&k| {
                let kc = &tree.contours[k].contour;
                (
                    (kc.area() * 10.0).round() as i64,
                    (kc.length() * 10.0).round() as i64,
                )
            })
            .collect();
        shapes.sort_unstable();
        shapes.dedup();
        let varied = shapes.len() > 1;
        let b = tree.bbox(r);
        let std_size = standard(b.width(), b.height());
        let fill = kids.iter().map(|&k| tree.area(k)).sum::<f64>() / tree.area(r).max(1e-9);
        let clear = with_holes || (varied && (std_size || fill >= BORDER_FILL));
        let ambiguous = !clear && (std_size || (!varied && kids.len() >= PERFORATED_MIN_HOLES));
        if !clear && !ambiguous {
            continue;
        }
        let b = tree.bbox(r);
        let cand = BorderCandidate {
            contour: r,
            size: (b.width(), b.height()),
            standard_size: std_size,
            ambiguous,
            children: kids.len(),
        };
        if best
            .as_ref()
            .is_none_or(|x| tree.area(r) > tree.area(x.contour))
        {
            best = Some(cand);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles() {
        let r = Contour::polygon(&[
            P2::new(0.0, 0.0),
            P2::new(5.0, 0.0),
            P2::new(10.0, 0.0),
            P2::new(10.0, 5.0),
            P2::new(0.0, 5.0),
        ]);
        assert!(is_rectangle(&r));
        let skew = Contour::polygon(&[
            P2::new(0.0, 0.0),
            P2::new(10.0, 0.0),
            P2::new(11.0, 5.0),
            P2::new(0.0, 5.0),
        ]);
        assert!(!is_rectangle(&skew));
        assert!(!is_rectangle(&Contour::circle(P2::new(0.0, 0.0), 1.0)));
        assert!(standard(2500.0, 1250.0) && standard(1251.0, 2499.0) && !standard(1000.0, 500.0));
    }
}
