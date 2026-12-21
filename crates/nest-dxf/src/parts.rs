//! Stages 7, 9, 10, 11 (PLAN §7.1): self-intersection repair, containment tree, part extraction with
//! marks and texts, tiny-contour checks.

use crate::chain::{Chained, CutContour};
use crate::issue::{Issue, IssueCode, Location, Severity};
use crate::options::{ImportOptions, Mode};
use crate::read::Source;
use nest_geom::dist::edge_edge;
use nest_geom::orig::BBox;
use nest_geom::polygonize::{flatten, to_ipoly};
use nest_geom::{Contour, Edge, IPolyHoles, Island, MarkPath, P2, PartGeometry, TextMark, ops};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

/// Hole size below which a contour is too small to cut (IMP019), mm.
pub const MIN_CUT_HOLE_MM: f64 = 0.5;
/// Part size below which a part is probably debris (IMP012), mm.
pub const TINY_PART_MM: f64 = 3.0;
/// Size limit of a "tiny" hole for the exploded-text check (IMP016), mm.
pub const TINY_HOLE_MM: f64 = 15.0;
/// Number of tiny non-circular holes in one part that triggers IMP016.
pub const TINY_HOLES_ASK: usize = 8;

/// A part candidate (before arranged-file handling and duplicate grouping).
#[derive(Clone, Debug, PartialEq)]
pub struct PartCandidate {
    /// Geometry: one island (outline CCW + holes CW), marks and texts.
    pub geometry: PartGeometry,
    /// Layer of the outline.
    pub layer: String,
    /// Source of the outline.
    pub src: Source,
    /// Open cut paths inside the part waiting for the user's answer (`import.open_paths = Ask`).
    pub pending_marks: Vec<MarkPath>,
    /// Tiny holes that may be exploded text (IMP016), as (island index, hole index).
    pub tiny_holes: Vec<(usize, usize)>,
    /// Index of the outline contour in the tree.
    pub contour: usize,
}

impl PartCandidate {
    /// Bounding box of the outline(s).
    pub fn bbox(&self) -> BBox {
        self.geometry.bbox()
    }
}

/// Containment tree of closed contours.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    /// Contours (orientation normalized by depth after [`Tree::build`]).
    pub contours: Vec<CutContour>,
    /// Parent (smallest containing contour).
    pub parent: Vec<Option<usize>>,
    /// Depth (0 = top level).
    pub depth: Vec<usize>,
    /// Removed contours (e.g. a sheet border).
    pub removed: Vec<bool>,
    bbox: Vec<BBox>,
    area: Vec<f64>,
}

fn bbox_inside(a: &BBox, b: &BBox, tol: f64) -> bool {
    a.min.x >= b.min.x - tol
        && a.min.y >= b.min.y - tol
        && a.max.x <= b.max.x + tol
        && a.max.y <= b.max.y + tol
}

/// Sample points of a contour for containment tests.
fn samples(c: &Contour) -> [P2; 3] {
    let n = c.edges.len().max(1);
    let at = |k: usize| {
        c.edges
            .get(k % n)
            .map_or(P2::default(), |e| e.point_at(0.5))
    };
    [at(0), at(n / 3), at(2 * n / 3)]
}

impl Tree {
    /// Builds the tree: parent = smallest contour containing a majority of three sample points.
    pub fn build(contours: Vec<CutContour>) -> Tree {
        let n = contours.len();
        let bbox: Vec<BBox> = contours.iter().map(|c| c.contour.bbox()).collect();
        let area: Vec<f64> = contours.iter().map(|c| c.contour.area()).collect();
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| area[b].total_cmp(&area[a]).then(a.cmp(&b)));
        let mut parent = vec![None; n];
        for (pos, &i) in order.iter().enumerate() {
            let pts = samples(&contours[i].contour);
            // Candidates: larger contours (earlier in the order) whose box holds this one; the smallest
            // containing one is the parent.
            let mut best: Option<usize> = None;
            for &j in order[..pos].iter().rev() {
                if !bbox_inside(&bbox[i], &bbox[j], 1e-9) || area[j] <= area[i] {
                    continue;
                }
                let inside = pts
                    .iter()
                    .filter(|&&p| contours[j].contour.contains(p))
                    .count();
                if inside >= 2 {
                    best = Some(j);
                    break; // reverse order = increasing area: the first hit is the smallest container
                }
            }
            parent[i] = best;
        }
        let mut t = Tree {
            contours,
            parent,
            depth: vec![0; n],
            removed: vec![false; n],
            bbox,
            area,
        };
        t.update_depths();
        t
    }

    fn update_depths(&mut self) {
        let n = self.contours.len();
        for i in 0..n {
            let mut d = 0;
            let mut p = self.parent[i];
            let mut guard = 0;
            while let Some(j) = p {
                if !self.removed[j] {
                    d += 1;
                }
                p = self.parent[j];
                guard += 1;
                if guard > n {
                    break;
                }
            }
            self.depth[i] = d;
        }
        // Orientation by depth: even = outline CCW, odd = hole CW (G6).
        for i in 0..n {
            let ccw = self.depth[i].is_multiple_of(2);
            self.contours[i].contour.orient(ccw);
        }
    }

    /// Removes a contour (e.g. a sheet border); its descendants move up one level.
    pub fn remove(&mut self, i: usize) {
        if let Some(r) = self.removed.get_mut(i) {
            *r = true;
        }
        self.update_depths();
    }

    /// Effective parent (skipping removed contours).
    pub fn live_parent(&self, i: usize) -> Option<usize> {
        let mut p = self.parent[i];
        while let Some(j) = p {
            if !self.removed[j] {
                return Some(j);
            }
            p = self.parent[j];
        }
        None
    }

    /// Children (live) of a contour.
    pub fn children(&self, i: usize) -> Vec<usize> {
        (0..self.contours.len())
            .filter(|&k| !self.removed[k] && self.live_parent(k) == Some(i))
            .collect()
    }

    /// Live top-level contours.
    pub fn roots(&self) -> Vec<usize> {
        (0..self.contours.len())
            .filter(|&k| !self.removed[k] && self.live_parent(k).is_none())
            .collect()
    }

    /// Bounding box of a contour.
    pub fn bbox(&self, i: usize) -> BBox {
        self.bbox[i]
    }

    /// Area of a contour.
    pub fn area(&self, i: usize) -> f64 {
        self.area[i]
    }

    /// Deepest live contour containing `p`, if any.
    pub fn locate(&self, p: P2) -> Option<usize> {
        let mut best: Option<usize> = None;
        for i in 0..self.contours.len() {
            if self.removed[i] {
                continue;
            }
            let b = &self.bbox[i];
            if p.x < b.min.x || p.x > b.max.x || p.y < b.min.y || p.y > b.max.y {
                continue;
            }
            if self.contours[i].contour.contains(p)
                && best.is_none_or(|j| self.depth[i] > self.depth[j])
            {
                best = Some(i);
            }
        }
        best
    }
}

/// Part of edge `e` between parameters `t0` and `t1`.
fn sub_edge(e: &Edge, t0: f64, t1: f64) -> Edge {
    match *e {
        Edge::Line { .. } => Edge::line(e.point_at(t0), e.point_at(t1)),
        Edge::Arc { c, r, start, sweep } => Edge::Arc {
            c,
            r,
            start: start + sweep * t0,
            sweep: sweep * (t1 - t0),
        },
    }
}

/// First self-intersection of a contour (touching counts), if any.
pub fn self_intersection(c: &Contour) -> Option<P2> {
    let n = c.edges.len();
    if n < 2 {
        return None;
    }
    let eps = 1e-6;
    let bb: Vec<BBox> = c.edges.iter().map(Edge::bbox).collect();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| bb[a].min.x.total_cmp(&bb[b].min.x));
    let mut active: Vec<usize> = Vec::new();
    for &i in &order {
        active.retain(|&j| bb[j].max.x >= bb[i].min.x - 1e-9);
        for &j in &active {
            let (a, b) = (i.min(j), i.max(j));
            let bi = &bb[i];
            let bj = &bb[j];
            if bi.min.y > bj.max.y + 1e-9 || bj.min.y > bi.max.y + 1e-9 {
                continue;
            }
            let adjacent_fwd = b == a + 1; // a.end == b.start
            let adjacent_wrap = a == 0 && b == n - 1; // b.end == a.start
            let (ea, eb) = (&c.edges[a], &c.edges[b]);
            let d = if n == 2 {
                edge_edge(&sub_edge(ea, eps, 1.0 - eps), &sub_edge(eb, eps, 1.0 - eps))
            } else if adjacent_fwd {
                edge_edge(&sub_edge(ea, 0.0, 1.0 - eps), &sub_edge(eb, eps, 1.0))
            } else if adjacent_wrap {
                edge_edge(&sub_edge(ea, eps, 1.0), &sub_edge(eb, 0.0, 1.0 - eps))
            } else {
                edge_edge(ea, eb)
            };
            if d <= 1e-9 {
                return Some(ea.point_at(0.5));
            }
        }
        active.push(i);
    }
    None
}

/// Union outline of a self-intersecting contour (non-zero rule), as simple line contours (outer CCW,
/// holes CW).
fn repair(c: &Contour) -> Vec<Contour> {
    let pts = flatten(&c.edges, 0.001, true);
    let poly = to_ipoly(&pts);
    if poly.pts.len() < 3 {
        return Vec::new();
    }
    let shape = IPolyHoles {
        outer: poly,
        holes: Vec::new(),
    };
    let Ok(res) = ops::normalize(&[shape]) else {
        return Vec::new();
    };
    let ring = |r: &nest_geom::IPoly| {
        Contour::polygon(
            &r.pts
                .iter()
                .map(|p| P2::new(p.x as f64 / 1000.0, p.y as f64 / 1000.0))
                .collect::<Vec<_>>(),
        )
    };
    let mut out = Vec::new();
    for s in &res {
        out.push(ring(&s.outer));
        for h in &s.holes {
            out.push(ring(h));
        }
    }
    out
}

/// Stage 10 (run before the tree): finds self-intersecting contours; repairs them in Auto mode,
/// otherwise drops them. One IMP006 per contour.
pub fn repair_self_intersections(
    contours: Vec<CutContour>,
    opts: &ImportOptions,
) -> (Vec<CutContour>, Vec<Issue>) {
    let mut out = Vec::with_capacity(contours.len());
    let mut issues = Vec::new();
    for (gid, c) in contours.into_iter().enumerate() {
        let Some(at) = self_intersection(&c.contour) else {
            out.push(c);
            continue;
        };
        let issue = Issue::new(IssueCode::Imp006).at(Location::Point(at));
        if opts.auto_fix == Mode::Auto {
            let fixed = repair(&c.contour);
            if fixed.is_empty() {
                issues.push(issue);
                continue;
            }
            issues.push(issue.fixed());
            let group = (fixed.len() > 1).then_some(gid);
            for f in fixed {
                out.push(CutContour {
                    contour: f,
                    layer: c.layer.clone(),
                    src: c.src.clone(),
                    group,
                });
            }
        } else {
            issues.push(issue);
        }
    }
    (out, issues)
}

fn is_circle(c: &Contour) -> bool {
    match c.edges.as_slice() {
        [
            Edge::Arc { c: c1, r: r1, .. },
            Edge::Arc { c: c2, r: r2, .. },
        ] => c1.dist(*c2) < 1e-6 && (r1 - r2).abs() < 1e-6,
        _ => false,
    }
}

/// Stage 9 + 11: parts from the tree (every live even-depth contour with its direct children as holes),
/// marks/texts/open paths attached by location.
pub fn extract(
    tree: &Tree,
    ch: &Chained,
    opts: &ImportOptions,
) -> (Vec<PartCandidate>, Vec<Issue>) {
    let mut issues = Vec::new();
    let mut parts: Vec<PartCandidate> = Vec::new();
    let mut part_of_contour = vec![None; tree.contours.len()];
    let mut merged: HashMap<(usize, Option<usize>), usize> = HashMap::new();
    for (i, slot) in part_of_contour.iter_mut().enumerate() {
        if tree.removed[i] || !tree.depth[i].is_multiple_of(2) {
            continue;
        }
        let holes: Vec<usize> = tree.children(i);
        let outer = tree.contours[i].contour.clone();
        let hole_contours: Vec<Contour> = holes
            .iter()
            .map(|&h| tree.contours[h].contour.clone())
            .collect();
        // IMP019: holes too small to cut.
        for (k, h) in hole_contours.iter().enumerate() {
            let b = h.bbox();
            if b.width().max(b.height()) < MIN_CUT_HOLE_MM {
                issues.push(
                    Issue::new(IssueCode::Imp019)
                        .arg("size", format!("{:.2} mm", b.width().max(b.height())))
                        .at(Location::Point(
                            tree.contours[holes[k]].contour.edges[0].start(),
                        )),
                );
            }
        }
        // Tiny non-circular holes (exploded text?).
        let tiny: Vec<usize> = hole_contours
            .iter()
            .enumerate()
            .filter(|(_, h)| {
                let b = h.bbox();
                b.width().max(b.height()) <= TINY_HOLE_MM && !is_circle(h)
            })
            .map(|(k, _)| k)
            .collect();
        let tiny_in = |island: usize| tiny.iter().map(move |&h| (island, h));
        // Pieces of one repaired self-intersecting contour (same group, same parent) form one part.
        if let Some(g) = tree.contours[i].group {
            match merged.entry((g, tree.parent[i])) {
                Entry::Occupied(e) => {
                    let k = *e.get();
                    let island = parts[k].geometry.islands.len();
                    parts[k].tiny_holes.extend(tiny_in(island));
                    parts[k].geometry.islands.push(Island {
                        outer,
                        holes: hole_contours,
                    });
                    *slot = Some(k);
                    continue;
                }
                Entry::Vacant(e) => {
                    e.insert(parts.len());
                }
            }
        }
        *slot = Some(parts.len());
        parts.push(PartCandidate {
            geometry: PartGeometry {
                islands: vec![Island {
                    outer,
                    holes: hole_contours,
                }],
                marks: Vec::new(),
                texts: Vec::new(),
            },
            layer: tree.contours[i].layer.clone(),
            src: tree.contours[i].src.clone(),
            pending_marks: Vec::new(),
            tiny_holes: tiny_in(0).collect(),
            contour: i,
        });
    }

    // Which part (if any) holds a point in its material.
    let part_at = |p: P2| -> Option<usize> {
        let c = tree.locate(p)?;
        if tree.depth[c].is_multiple_of(2) {
            part_of_contour[c]
        } else {
            None // inside a hole
        }
    };

    let mut outside = 0usize;
    let mut outside_at = None;
    for m in &ch.marks {
        let Some(e) = m.path.edges.first() else {
            continue;
        };
        match part_at(e.point_at(0.5)) {
            Some(k) => parts[k].geometry.marks.push(m.path.clone()),
            None => {
                outside += 1;
                outside_at.get_or_insert(e.start());
            }
        }
    }
    for (t, _) in &ch.texts {
        match part_at(t.pos) {
            Some(k) => parts[k].geometry.texts.push(t.clone()),
            None => {
                outside += 1;
                outside_at.get_or_insert(t.pos);
            }
        }
    }
    for o in &ch.open {
        let Some(e) = o.edges.first() else { continue };
        let Some(k) = part_at(e.point_at(0.5)) else {
            continue;
        };
        let path = MarkPath {
            edges: o.edges.clone(),
            closed: false,
        };
        match opts.open_paths {
            Mode::Auto if opts.marking => parts[k].geometry.marks.push(path),
            Mode::Ask if opts.marking => parts[k].pending_marks.push(path),
            _ => {}
        }
    }
    if outside > 0 {
        let mut i = Issue::new(IssueCode::Imp011).arg("count", outside);
        if let Some(p) = outside_at {
            i = i.at(Location::Point(p));
        }
        issues.push(i);
    }

    // Stage 11: many tiny closed contours (exploded text?) → ask.
    for (k, p) in parts.iter().enumerate() {
        if p.tiny_holes.len() < TINY_HOLES_ASK {
            continue;
        }
        let mut shapes: Vec<(i64, i64)> = p
            .tiny_holes
            .iter()
            .map(|&(isl, h)| {
                let c = &p.geometry.islands[isl].holes[h];
                (
                    (c.area() * 10.0).round() as i64,
                    (c.length() * 10.0).round() as i64,
                )
            })
            .collect();
        shapes.sort_unstable();
        shapes.dedup();
        if shapes.len() >= 2 {
            let b = p.bbox();
            let mut i = Issue::new(IssueCode::Imp016)
                .arg("count", p.tiny_holes.len())
                .at(Location::Box(b.min, b.max));
            i.part = Some(k);
            issues.push(i);
        }
    }

    // IMP012: tiny parts (probably debris).
    for (k, p) in parts.iter().enumerate() {
        let b = p.bbox();
        let size = b.width().max(b.height());
        if size < TINY_PART_MM {
            let mut i = Issue::new(IssueCode::Imp012)
                .arg("size", format!("{:.2} × {:.2} mm", b.width(), b.height()))
                .at(Location::Box(b.min, b.max))
                .severity(Severity::Warning);
            i.part = Some(k);
            issues.push(i);
        }
    }
    (parts, issues)
}

/// Text marks of a part (convenience for tests).
pub fn texts(p: &PartCandidate) -> &[TextMark] {
    &p.geometry.texts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bow_tie_is_detected_and_repaired() {
        let c = Contour::polygon(&[
            P2::new(0.0, 0.0),
            P2::new(100.0, 100.0),
            P2::new(100.0, 0.0),
            P2::new(0.0, 100.0),
        ]);
        assert!(self_intersection(&c).is_some());
        let r = repair(&c);
        assert!(!r.is_empty());
        let area: f64 = r.iter().map(Contour::signed_area).sum();
        assert!((area - 5000.0).abs() < 1.0, "{area}");
        for k in &r {
            assert!(self_intersection(k).is_none());
        }
    }

    #[test]
    fn simple_shapes_do_not_self_intersect() {
        let sq = Contour::polygon(&[
            P2::new(0.0, 0.0),
            P2::new(10.0, 0.0),
            P2::new(10.0, 10.0),
            P2::new(0.0, 10.0),
        ]);
        assert!(self_intersection(&sq).is_none());
        assert!(self_intersection(&Contour::circle(P2::new(0.0, 0.0), 5.0)).is_none());
        // obround: line, tangent arc, line, tangent arc
        let b = (std::f64::consts::PI / 4.0).tan();
        let ob = Contour::new(vec![
            Edge::line(P2::new(20.0, 0.0), P2::new(100.0, 0.0)),
            Edge::from_bulge(P2::new(100.0, 0.0), P2::new(100.0, 40.0), b),
            Edge::line(P2::new(100.0, 40.0), P2::new(20.0, 40.0)),
            Edge::from_bulge(P2::new(20.0, 40.0), P2::new(20.0, 0.0), b),
        ]);
        assert!(self_intersection(&ob).is_none());
        // fold-back: a spike going out and back on itself
        let spike = Contour::polygon(&[
            P2::new(0.0, 0.0),
            P2::new(10.0, 0.0),
            P2::new(20.0, 0.0),
            P2::new(10.0, 0.0),
            P2::new(10.0, 10.0),
        ]);
        assert!(self_intersection(&spike).is_some());
    }
}
