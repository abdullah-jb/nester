//! Original geometry: `f64` millimetres, lines and arcs (PLAN G1, §6.4).

use crate::pose::Affine2;
use std::f64::consts::{PI, TAU};
use std::ops::{Add, Sub};

/// Point in millimetres.
#[derive(Clone, Copy, Debug, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct P2 {
    /// x (mm).
    pub x: f64,
    /// y (mm).
    pub y: f64,
}

impl P2 {
    /// New point.
    pub const fn new(x: f64, y: f64) -> Self {
        P2 { x, y }
    }
    /// Scaled vector.
    pub fn scale(self, k: f64) -> P2 {
        P2::new(self.x * k, self.y * k)
    }
    /// Dot product.
    pub fn dot(self, o: P2) -> f64 {
        self.x * o.x + self.y * o.y
    }
    /// 2D cross product (z component).
    pub fn cross(self, o: P2) -> f64 {
        self.x * o.y - self.y * o.x
    }
    /// Euclidean length.
    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
    /// Distance to another point.
    pub fn dist(self, o: P2) -> f64 {
        self.sub(o).len()
    }
    /// Point on the circle of centre `c` and radius `r` at angle `a` (radians).
    pub fn polar(c: P2, r: f64, a: f64) -> P2 {
        let (s, co) = a.sin_cos();
        P2::new(c.x + r * co, c.y + r * s)
    }
}

impl Sub for P2 {
    type Output = P2;
    fn sub(self, o: P2) -> P2 {
        P2::new(self.x - o.x, self.y - o.y)
    }
}

impl Add for P2 {
    type Output = P2;
    fn add(self, o: P2) -> P2 {
        P2::new(self.x + o.x, self.y + o.y)
    }
}

/// Axis-aligned bounding box in mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BBox {
    /// Lower-left corner.
    pub min: P2,
    /// Upper-right corner.
    pub max: P2,
}

impl BBox {
    /// Empty box (neutral element of [`BBox::union`]).
    pub const EMPTY: BBox = BBox {
        min: P2::new(f64::INFINITY, f64::INFINITY),
        max: P2::new(f64::NEG_INFINITY, f64::NEG_INFINITY),
    };
    /// Grows to include a point.
    pub fn include(self, p: P2) -> BBox {
        BBox {
            min: P2::new(self.min.x.min(p.x), self.min.y.min(p.y)),
            max: P2::new(self.max.x.max(p.x), self.max.y.max(p.y)),
        }
    }
    /// Smallest box containing both.
    pub fn union(self, o: BBox) -> BBox {
        if o.is_empty() {
            return self;
        }
        self.include(o.min).include(o.max)
    }
    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x
    }
    /// Width.
    pub fn width(&self) -> f64 {
        (self.max.x - self.min.x).max(0.0)
    }
    /// Height.
    pub fn height(&self) -> f64 {
        (self.max.y - self.min.y).max(0.0)
    }
    /// Closed boxes overlap.
    pub fn intersects(&self, o: &BBox) -> bool {
        self.min.x <= o.max.x
            && o.min.x <= self.max.x
            && self.min.y <= o.max.y
            && o.min.y <= self.max.y
    }
    /// Grown by `d` on each side.
    pub fn grow(&self, d: f64) -> BBox {
        BBox {
            min: P2::new(self.min.x - d, self.min.y - d),
            max: P2::new(self.max.x + d, self.max.y + d),
        }
    }
    /// Point inside (closed).
    pub fn contains(&self, p: P2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }
}

/// Normalizes an angle to `[0, 2π)`.
pub fn norm_angle(a: f64) -> f64 {
    let r = a.rem_euclid(TAU);
    if r >= TAU { 0.0 } else { r }
}

/// One edge of a contour.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Edge {
    /// Straight segment from `a` to `b`.
    Line {
        /// Start.
        a: P2,
        /// End.
        b: P2,
    },
    /// Circular arc: centre `c`, radius `r`, start angle `start` (radians), signed sweep (`> 0` = CCW).
    Arc {
        /// Centre.
        c: P2,
        /// Radius.
        r: f64,
        /// Start angle (radians).
        start: f64,
        /// Signed sweep (radians); positive is counter-clockwise.
        sweep: f64,
    },
}

impl Edge {
    /// Line edge.
    pub fn line(a: P2, b: P2) -> Edge {
        Edge::Line { a, b }
    }

    /// Arc from start point `a` to end point `b` with a DXF bulge (`tan(θ/4)`, positive = CCW).
    /// A zero (or tiny) bulge gives a line.
    pub fn from_bulge(a: P2, b: P2, bulge: f64) -> Edge {
        let chord = b.sub(a);
        let l = chord.len();
        if bulge.abs() < 1e-12 || l == 0.0 || !bulge.is_finite() {
            return Edge::line(a, b);
        }
        let theta = 4.0 * bulge.atan();
        let h = l / (2.0 * (theta / 2.0).tan()); // signed distance from chord midpoint to centre, along left normal
        let mid = a.add(b).scale(0.5);
        let n = P2::new(-chord.y / l, chord.x / l);
        let c = mid.add(n.scale(h));
        let r = c.dist(a);
        let start = (a.y - c.y).atan2(a.x - c.x);
        Edge::Arc {
            c,
            r,
            start,
            sweep: theta,
        }
    }

    /// Arc given by DXF ARC parameters: centre, radius, start/end angles in degrees, always CCW.
    pub fn dxf_arc(c: P2, r: f64, start_deg: f64, end_deg: f64) -> Edge {
        let s = start_deg.to_radians();
        let mut sw = norm_angle(end_deg.to_radians() - s);
        if sw == 0.0 {
            sw = TAU;
        }
        Edge::Arc {
            c,
            r,
            start: s,
            sweep: sw,
        }
    }

    /// Start point.
    pub fn start(&self) -> P2 {
        match *self {
            Edge::Line { a, .. } => a,
            Edge::Arc { c, r, start, .. } => P2::polar(c, r, start),
        }
    }

    /// End point.
    pub fn end(&self) -> P2 {
        match *self {
            Edge::Line { b, .. } => b,
            Edge::Arc { c, r, start, sweep } => P2::polar(c, r, start + sweep),
        }
    }

    /// Point at parameter `t ∈ [0, 1]`.
    pub fn point_at(&self, t: f64) -> P2 {
        match *self {
            Edge::Line { a, b } => a.add(b.sub(a).scale(t)),
            Edge::Arc { c, r, start, sweep } => P2::polar(c, r, start + sweep * t),
        }
    }

    /// Length.
    pub fn length(&self) -> f64 {
        match *self {
            Edge::Line { a, b } => a.dist(b),
            Edge::Arc { r, sweep, .. } => r * sweep.abs(),
        }
    }

    /// Same edge travelled in the opposite direction.
    pub fn reversed(&self) -> Edge {
        match *self {
            Edge::Line { a, b } => Edge::Line { a: b, b: a },
            Edge::Arc { c, r, start, sweep } => Edge::Arc {
                c,
                r,
                start: start + sweep,
                sweep: -sweep,
            },
        }
    }

    /// DXF bulge of this edge (0 for lines).
    pub fn bulge(&self) -> f64 {
        match *self {
            Edge::Line { .. } => 0.0,
            Edge::Arc { sweep, .. } => (sweep / 4.0).tan(),
        }
    }

    /// True when angle `a` lies on the arc's angular span (arcs only; lines return false).
    pub fn arc_contains_angle(&self, a: f64) -> bool {
        match *self {
            Edge::Line { .. } => false,
            Edge::Arc { start, sweep, .. } => {
                if sweep.abs() >= TAU - 1e-12 {
                    return true;
                }
                if sweep >= 0.0 {
                    norm_angle(a - start) <= sweep + 1e-12
                } else {
                    norm_angle(start - a) <= -sweep + 1e-12
                }
            }
        }
    }

    /// Bounding box (exact for arcs: includes axis extremes inside the sweep).
    pub fn bbox(&self) -> BBox {
        let mut b = BBox::EMPTY.include(self.start()).include(self.end());
        if let Edge::Arc { c, r, .. } = *self {
            for k in 0..4 {
                let a = k as f64 * PI / 2.0;
                if self.arc_contains_angle(a) {
                    b = b.include(P2::polar(c, r, a));
                }
            }
        }
        b
    }

    /// Copy moved by `-o` (the sweep and radius are unchanged).
    fn relative_to(&self, o: P2) -> Edge {
        match *self {
            Edge::Line { a, b } => Edge::Line { a: a - o, b: b - o },
            Edge::Arc { c, r, start, sweep } => Edge::Arc {
                c: c - o,
                r,
                start,
                sweep,
            },
        }
    }

    /// Contribution to the signed area `½∮(x dy − y dx)`.
    pub fn area_term(&self) -> f64 {
        match *self {
            Edge::Line { a, b } => 0.5 * (a.x * b.y - b.x * a.y),
            Edge::Arc { c, r, start, sweep } => {
                let e = start + sweep;
                0.5 * (r * r * sweep + c.x * r * (e.sin() - start.sin())
                    - c.y * r * (e.cos() - start.cos()))
            }
        }
    }

    /// Contributions to the first moments `(∬x dA, ∬y dA)` via Green's theorem.
    pub fn moment_terms(&self) -> (f64, f64) {
        match *self {
            Edge::Line { a, b } => (
                (b.y - a.y) * (a.x * a.x + a.x * b.x + b.x * b.x) / 6.0,
                -(b.x - a.x) * (a.y * a.y + a.y * b.y + b.y * b.y) / 6.0,
            ),
            Edge::Arc { c, r, start, sweep } => {
                let (s0, e0) = (start, start + sweep);
                let fx = |t: f64| {
                    c.x * c.x * r * t.sin()
                        + 2.0 * c.x * r * r * (t / 2.0 + (2.0 * t).sin() / 4.0)
                        + r.powi(3) * (t.sin() - t.sin().powi(3) / 3.0)
                };
                let fy = |t: f64| {
                    -c.y * c.y * r * t.cos()
                        + 2.0 * c.y * r * r * (t / 2.0 - (2.0 * t).sin() / 4.0)
                        + r.powi(3) * (-t.cos() + t.cos().powi(3) / 3.0)
                };
                (0.5 * (fx(e0) - fx(s0)), 0.5 * (fy(e0) - fy(s0)))
            }
        }
    }

    /// Transforms the edge by a similarity (uniform scale, rotation, mirror, translation).
    /// Returns `None` for a non-similar transform when the edge is an arc (arcs would become ellipses).
    pub fn transform(&self, t: &Affine2) -> Option<Edge> {
        match *self {
            Edge::Line { a, b } => Some(Edge::Line {
                a: t.apply(a),
                b: t.apply(b),
            }),
            Edge::Arc { c, r, start, sweep } => {
                if !t.is_similarity(1e-9) {
                    return None;
                }
                let s = t.det().abs().sqrt();
                let v = t.apply_vec(P2::new(start.cos(), start.sin()));
                let sign = if t.is_mirror() { -1.0 } else { 1.0 };
                Some(Edge::Arc {
                    c: t.apply(c),
                    r: r * s,
                    start: v.y.atan2(v.x),
                    sweep: sweep * sign,
                })
            }
        }
    }

    /// Distance from `p` to this edge.
    pub fn distance_to(&self, p: P2) -> f64 {
        match *self {
            Edge::Line { a, b } => {
                let d = b.sub(a);
                let l2 = d.dot(d);
                let t = if l2 == 0.0 {
                    0.0
                } else {
                    (p.sub(a).dot(d) / l2).clamp(0.0, 1.0)
                };
                p.dist(a.add(d.scale(t)))
            }
            Edge::Arc { c, r, .. } => {
                let v = p.sub(c);
                let ang = v.y.atan2(v.x);
                if v.len() > 0.0 && self.arc_contains_angle(ang) {
                    (v.len() - r).abs()
                } else {
                    p.dist(self.start()).min(p.dist(self.end()))
                }
            }
        }
    }

    /// Winding-angle contribution of this edge seen from `p` (radians); used for point-in-contour.
    fn winding_angle(&self, p: P2) -> f64 {
        let (a, b) = (self.start().sub(p), self.end().sub(p));
        let chord = a.cross(b).atan2(a.dot(b));
        match *self {
            Edge::Line { .. } => chord,
            Edge::Arc { c, r, sweep, .. } => {
                if sweep.abs() >= TAU - 1e-12 {
                    return if p.dist(c) < r {
                        TAU * sweep.signum()
                    } else {
                        0.0
                    };
                }
                // Outside the circle (or for a degenerate sweep) the arc subtends the same angle as its chord.
                if p.dist(c) >= r || sweep.abs() < 1e-9 {
                    return chord;
                }
                // Inside the circle the direction from `p` turns monotonically along the arc, by less than
                // a full turn and in the sweep's direction. This also resolves `p` lying exactly on the
                // chord (chord angle ±π, sign of zero arbitrary).
                if sweep > 0.0 {
                    if chord < 0.0 { chord + TAU } else { chord }
                } else if chord > 0.0 {
                    chord - TAU
                } else {
                    chord
                }
            }
        }
    }
}

/// Closed, continuous chain of edges.
#[derive(Clone, Debug, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Contour {
    /// Edges in travel order; each edge ends where the next one starts.
    pub edges: Vec<Edge>,
}

impl Contour {
    /// Contour from edges.
    pub fn new(edges: Vec<Edge>) -> Self {
        Contour { edges }
    }
    /// Full circle as two half arcs (CCW).
    pub fn circle(c: P2, r: f64) -> Self {
        Contour::new(vec![
            Edge::Arc {
                c,
                r,
                start: 0.0,
                sweep: PI,
            },
            Edge::Arc {
                c,
                r,
                start: PI,
                sweep: PI,
            },
        ])
    }
    /// Polygon from points (closed implicitly).
    pub fn polygon(pts: &[P2]) -> Self {
        let n = pts.len();
        Contour::new(
            (0..n)
                .map(|i| Edge::line(pts[i], pts[(i + 1) % n]))
                .collect(),
        )
    }
    /// Reference point for area and moment integrals. Integrating about a point on the contour instead of
    /// (0, 0) avoids cancellation between large terms when the drawing is far from the origin.
    fn local_origin(&self) -> P2 {
        self.edges.first().map(Edge::start).unwrap_or_default()
    }
    /// Signed area (positive = CCW).
    pub fn signed_area(&self) -> f64 {
        let o = self.local_origin();
        self.edges
            .iter()
            .map(|e| e.relative_to(o).area_term())
            .sum()
    }
    /// Absolute area.
    pub fn area(&self) -> f64 {
        self.signed_area().abs()
    }
    /// True when counter-clockwise.
    pub fn is_ccw(&self) -> bool {
        self.signed_area() > 0.0
    }
    /// Reverses the travel direction.
    pub fn reverse(&mut self) {
        self.edges.reverse();
        for e in &mut self.edges {
            *e = e.reversed();
        }
    }
    /// Makes the contour CCW (`true`) or CW (`false`).
    pub fn orient(&mut self, ccw: bool) {
        if self.is_ccw() != ccw {
            self.reverse();
        }
    }
    /// Perimeter.
    pub fn length(&self) -> f64 {
        self.edges.iter().map(Edge::length).sum()
    }
    /// Bounding box.
    pub fn bbox(&self) -> BBox {
        self.edges
            .iter()
            .fold(BBox::EMPTY, |b, e| b.union(e.bbox()))
    }
    /// Area centroid (of the region enclosed by the contour).
    pub fn centroid(&self) -> P2 {
        let a = self.signed_area();
        let o = self.local_origin();
        let (mx, my) = self
            .edges
            .iter()
            .map(|e| e.relative_to(o).moment_terms())
            .fold((0.0, 0.0), |s, m| (s.0 + m.0, s.1 + m.1));
        if a.abs() < 1e-300 {
            let b = self.bbox();
            return P2::new((b.min.x + b.max.x) / 2.0, (b.min.y + b.max.y) / 2.0);
        }
        P2::new(mx / a, my / a) + o
    }
    /// Winding number of the contour around `p` (0 outside; ±1 inside for simple contours).
    pub fn winding(&self, p: P2) -> i32 {
        let w: f64 = self.edges.iter().map(|e| e.winding_angle(p)).sum();
        (w / TAU).round() as i32
    }
    /// True when `p` is inside (points on the boundary may go either way; use distances for tolerance).
    pub fn contains(&self, p: P2) -> bool {
        self.winding(p) != 0
    }
    /// Distance from `p` to the contour boundary.
    pub fn distance_to(&self, p: P2) -> f64 {
        self.edges
            .iter()
            .map(|e| e.distance_to(p))
            .fold(f64::INFINITY, f64::min)
    }
    /// Largest gap between consecutive edges (0 for a perfectly closed contour).
    pub fn max_gap(&self) -> f64 {
        let n = self.edges.len();
        (0..n)
            .map(|i| self.edges[i].end().dist(self.edges[(i + 1) % n].start()))
            .fold(0.0, f64::max)
    }
    /// Transformed copy (similarity transforms only; `None` otherwise).
    pub fn transform(&self, t: &Affine2) -> Option<Contour> {
        let mut edges = self
            .edges
            .iter()
            .map(|e| e.transform(t))
            .collect::<Option<Vec<_>>>()?;
        if t.is_mirror() {
            // Mirroring flips the orientation; restore the original travel direction convention.
            edges.reverse();
            for e in &mut edges {
                *e = e.reversed();
            }
        }
        Some(Contour { edges })
    }
}

/// One connected piece of material: an outer contour (CCW) and its holes (CW).
#[derive(Clone, Debug, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Island {
    /// Outer boundary, CCW.
    pub outer: Contour,
    /// Holes, CW.
    pub holes: Vec<Contour>,
}

impl Island {
    /// Normalizes orientation: outer CCW, holes CW (G6).
    pub fn normalize(&mut self) {
        self.outer.orient(true);
        for h in &mut self.holes {
            h.orient(false);
        }
    }
    /// Net area (outer minus holes).
    pub fn net_area(&self) -> f64 {
        self.outer.area() - self.holes.iter().map(Contour::area).sum::<f64>()
    }
    /// True when `p` is in the material (inside the outer, not inside a hole).
    pub fn contains(&self, p: P2) -> bool {
        self.outer.contains(p) && !self.holes.iter().any(|h| h.contains(p))
    }
    /// Transformed copy (similarity only).
    pub fn transform(&self, t: &Affine2) -> Option<Island> {
        Some(Island {
            outer: self.outer.transform(t)?,
            holes: self
                .holes
                .iter()
                .map(|h| h.transform(t))
                .collect::<Option<Vec<_>>>()?,
        })
    }
}

/// Open or closed marking path (MARK layer).
#[derive(Clone, Debug, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct MarkPath {
    /// Edges in order.
    pub edges: Vec<Edge>,
    /// Closed path.
    pub closed: bool,
}

/// Text mark (MARK layer).
#[derive(Clone, Debug, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct TextMark {
    /// Insertion point.
    pub pos: P2,
    /// Text height (mm).
    pub height: f64,
    /// Rotation (degrees).
    pub rot_deg: f64,
    /// Text content (UTF-8).
    pub text: String,
}

/// Complete original geometry of a part.
#[derive(Clone, Debug, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct PartGeometry {
    /// Islands: one for a normal part, several for a block (compound) part.
    pub islands: Vec<Island>,
    /// Marking paths.
    pub marks: Vec<MarkPath>,
    /// Text marks.
    pub texts: Vec<TextMark>,
}

impl PartGeometry {
    /// Gross area (outer contours only).
    pub fn gross_area(&self) -> f64 {
        self.islands.iter().map(|i| i.outer.area()).sum()
    }
    /// Net area (outer minus holes).
    pub fn net_area(&self) -> f64 {
        self.islands.iter().map(Island::net_area).sum()
    }
    /// Bounding box of all cut contours.
    pub fn bbox(&self) -> BBox {
        self.islands
            .iter()
            .fold(BBox::EMPTY, |b, i| b.union(i.outer.bbox()))
    }
    /// Area centroid of the outline(s) — the part's local origin (G5).
    pub fn centroid(&self) -> P2 {
        let (mut a, mut mx, mut my) = (0.0, 0.0, 0.0);
        for i in &self.islands {
            let ar = i.outer.signed_area();
            let c = i.outer.centroid();
            a += ar;
            mx += c.x * ar;
            my += c.y * ar;
        }
        if a.abs() < 1e-300 {
            let b = self.bbox();
            return P2::new((b.min.x + b.max.x) / 2.0, (b.min.y + b.max.y) / 2.0);
        }
        P2::new(mx / a, my / a)
    }
    /// Cut length (outer + holes).
    pub fn cut_length(&self) -> f64 {
        self.islands
            .iter()
            .map(|i| i.outer.length() + i.holes.iter().map(Contour::length).sum::<f64>())
            .sum()
    }
    /// Number of closed cut contours (pierces).
    pub fn pierces(&self) -> usize {
        self.islands.iter().map(|i| 1 + i.holes.len()).sum()
    }
    /// Transformed copy (similarity only). Text is moved and rotated; on mirrored transforms its rotation follows
    /// the mirrored baseline direction (the writer keeps it readable).
    pub fn transform(&self, t: &Affine2) -> Option<PartGeometry> {
        let islands = self
            .islands
            .iter()
            .map(|i| i.transform(t))
            .collect::<Option<Vec<_>>>()?;
        let marks = self
            .marks
            .iter()
            .map(|m| {
                Some(MarkPath {
                    edges: m
                        .edges
                        .iter()
                        .map(|e| e.transform(t))
                        .collect::<Option<Vec<_>>>()?,
                    closed: m.closed,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let s = t.det().abs().sqrt();
        let texts = self
            .texts
            .iter()
            .map(|x| {
                let d = t.apply_vec(P2::new(
                    x.rot_deg.to_radians().cos(),
                    x.rot_deg.to_radians().sin(),
                ));
                TextMark {
                    pos: t.apply(x.pos),
                    height: x.height * s,
                    rot_deg: d.y.atan2(d.x).to_degrees(),
                    text: x.text.clone(),
                }
            })
            .collect();
        Some(PartGeometry {
            islands,
            marks,
            texts,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pose::Pose;
    use proptest::prelude::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    /// Obround 120 × 40 built from bulges (two semicircles R20 + rectangle 80 × 40).
    fn obround() -> Contour {
        let b = (PI / 4.0).tan();
        Contour::new(vec![
            Edge::line(P2::new(20.0, 0.0), P2::new(100.0, 0.0)),
            Edge::from_bulge(P2::new(100.0, 0.0), P2::new(100.0, 40.0), b),
            Edge::line(P2::new(100.0, 40.0), P2::new(20.0, 40.0)),
            Edge::from_bulge(P2::new(20.0, 40.0), P2::new(20.0, 0.0), b),
        ])
    }

    #[test]
    fn bulge_arc_area_and_bbox() {
        let o = obround();
        assert!(
            close(o.signed_area(), 80.0 * 40.0 + PI * 400.0, 1e-9),
            "{}",
            o.signed_area()
        );
        let b = o.bbox();
        assert!(
            close(b.min.x, 0.0, 1e-9)
                && close(b.max.x, 120.0, 1e-9)
                && close(b.width(), 120.0, 1e-9)
                && close(b.height(), 40.0, 1e-9)
        );
        let c = o.centroid();
        assert!(close(c.x, 60.0, 1e-9) && close(c.y, 20.0, 1e-9), "{c:?}");
        assert!(o.max_gap() < 1e-12);
        assert!(close(o.length(), 160.0 + 2.0 * PI * 20.0, 1e-9));
    }

    #[test]
    fn circle_area_centroid_and_containment() {
        let c = Contour::circle(P2::new(5.0, -3.0), 10.0);
        assert!(close(c.area(), PI * 100.0, 1e-9));
        let g = c.centroid();
        assert!(close(g.x, 5.0, 1e-9) && close(g.y, -3.0, 1e-9));
        assert!(c.contains(P2::new(5.0, -3.0)));
        assert!(c.contains(P2::new(14.9, -3.0)));
        assert!(!c.contains(P2::new(15.1, -3.0)));
        assert!(close(c.distance_to(P2::new(25.0, -3.0)), 10.0, 1e-12));
    }

    #[test]
    fn half_disk_centroid() {
        // Upper half disk: arc 0..π then the diameter back. Centroid y = 4r/(3π).
        let r = 30.0;
        let c = Contour::new(vec![
            Edge::Arc {
                c: P2::new(0.0, 0.0),
                r,
                start: 0.0,
                sweep: PI,
            },
            Edge::line(P2::new(-r, 0.0), P2::new(r, 0.0)),
        ]);
        let g = c.centroid();
        assert!(
            close(g.x, 0.0, 1e-9) && close(g.y, 4.0 * r / (3.0 * PI), 1e-9),
            "{g:?}"
        );
    }

    #[test]
    fn dxf_arc_is_ccw() {
        let e = Edge::dxf_arc(P2::new(0.0, 0.0), 1.0, 350.0, 10.0);
        if let Edge::Arc { sweep, .. } = e {
            assert!(close(sweep, 20f64.to_radians(), 1e-12));
        }
        assert!(e.arc_contains_angle(0.0));
        assert!(!e.arc_contains_angle(PI));
    }

    #[test]
    fn orientation_normalization() {
        let mut isl = Island {
            outer: obround(),
            holes: vec![Contour::circle(P2::new(60.0, 20.0), 5.0)],
        };
        isl.outer.reverse();
        assert!(!isl.outer.is_ccw());
        isl.normalize();
        assert!(isl.outer.is_ccw() && !isl.holes[0].is_ccw());
        assert!(close(
            isl.net_area(),
            80.0 * 40.0 + PI * 400.0 - PI * 25.0,
            1e-9
        ));
        assert!(isl.contains(P2::new(10.0, 20.0)));
        assert!(!isl.contains(P2::new(60.0, 20.0)));
    }

    #[test]
    fn mirror_flips_raw_orientation_but_transform_keeps_convention() {
        let o = obround();
        let m = Pose::new(0, 0, 0, true).affine();
        // Raw edge-wise transform flips orientation…
        let raw: f64 = o
            .edges
            .iter()
            .map(|e| e.transform(&m).map(|x| x.area_term()).unwrap_or(0.0))
            .sum();
        assert!(raw < 0.0);
        // …Contour::transform restores CCW.
        let t = o.transform(&m).expect("similar");
        assert!(t.is_ccw());
        assert!(close(t.area(), o.area(), 1e-9));
        assert!(t.max_gap() < 1e-9);
        let b = t.bbox();
        assert!(close(b.min.x, -120.0, 1e-9) && close(b.max.x, 0.0, 1e-9));
    }

    #[test]
    fn non_similar_transform_rejects_arcs() {
        assert!(obround().transform(&Affine2::scale(2.0, 1.0)).is_none());
        let sq = Contour::polygon(&[
            P2::new(0.0, 0.0),
            P2::new(1.0, 0.0),
            P2::new(1.0, 1.0),
            P2::new(0.0, 1.0),
        ]);
        assert!(close(
            sq.transform(&Affine2::scale(2.0, 1.0))
                .map(|c| c.area())
                .unwrap_or(0.0),
            2.0,
            1e-12
        ));
    }

    /// A thin circular segment (arc + chord) and its exact area and centroid (closed form).
    fn segment(c: P2, r: f64, sweep: f64) -> (Contour, f64, P2) {
        let arc = Edge::Arc {
            c,
            r,
            start: 0.0,
            sweep,
        };
        let cont = Contour::new(vec![arc, Edge::line(arc.end(), arc.start())]);
        let k = sweep - sweep.sin();
        let d = 4.0 * r * (sweep / 2.0).sin().powi(3) / (3.0 * k);
        (cont, r * r / 2.0 * k, P2::polar(c, d, sweep / 2.0))
    }

    /// Area and centroid must not lose precision with the distance from the origin: drawings are often far
    /// from (0, 0), and the centroid is the part's local origin (G5). The first case once failed
    /// `arc_area_and_centroid_match_polygonization`.
    #[test]
    fn small_contour_far_from_origin_keeps_area_and_centroid() {
        let sweep = 0.272_975_625_485_734_56;
        for c in [
            P2::new(324.870_846_677_571_54, 51.361_959_991_649_81),
            P2::new(100_000.0, -100_000.0),
            P2::new(1_000_000.0, 1_000_000.0),
        ] {
            let (arc, area, g) = segment(c, 0.1, sweep);
            let pts: Vec<P2> = (0..=20_000)
                .map(|i| arc.edges[0].point_at(f64::from(i) / 20_000.0))
                .collect();
            for cont in [&arc, &Contour::polygon(&pts)] {
                let (a, h) = (cont.signed_area(), cont.centroid());
                assert!(close(a, area, 1e-9), "area {a} vs {area} at {c:?}");
                assert!(g.dist(h) < 1e-6, "centroid {h:?} vs {g:?} at {c:?}");
            }
        }
    }

    fn arb_arc() -> impl Strategy<Value = (f64, f64, f64, f64, f64)> {
        (
            -500.0f64..500.0,
            -500.0f64..500.0,
            0.1f64..300.0,
            -10.0f64..10.0,
            prop_oneof![0.01f64..6.25, -6.25f64..-0.01],
        )
    }

    proptest! {
        /// Area and moments of an arc + chord region match a dense polygon approximation.
        #[test]
        fn arc_area_and_centroid_match_polygonization((cx, cy, r, start, sweep) in arb_arc()) {
            let arc = Edge::Arc { c: P2::new(cx, cy), r, start, sweep };
            let cont = Contour::new(vec![arc, Edge::line(arc.end(), arc.start())]);
            let n = 20_000;
            let pts: Vec<P2> = (0..=n).map(|i| arc.point_at(i as f64 / n as f64)).collect();
            let poly = Contour::polygon(&pts);
            let rel = |a: f64, b: f64| (a - b).abs() <= 1e-5 * (r * r) + 1e-9;
            prop_assert!(rel(cont.signed_area(), poly.signed_area()), "{} vs {}", cont.signed_area(), poly.signed_area());
            if cont.area() > 1e-3 * r * r {
                let (g, h) = (cont.centroid(), poly.centroid());
                prop_assert!((g.x - h.x).abs() < 1e-3 * r + 1e-6 && (g.y - h.y).abs() < 1e-3 * r + 1e-6, "{g:?} vs {h:?}");
            }
        }

        /// Bounding box of an arc contains dense samples and touches them within tolerance.
        #[test]
        fn arc_bbox_is_tight((cx, cy, r, start, sweep) in arb_arc()) {
            let arc = Edge::Arc { c: P2::new(cx, cy), r, start, sweep };
            let b = arc.bbox();
            let mut s = BBox::EMPTY;
            for i in 0..=4000 {
                let p = arc.point_at(i as f64 / 4000.0);
                prop_assert!(b.grow(1e-9).contains(p));
                s = s.include(p);
            }
            prop_assert!((b.width() - s.width()).abs() < 1e-3 * r + 1e-9 && (b.height() - s.height()).abs() < 1e-3 * r + 1e-9);
        }

        /// A pose transform preserves area and keeps the outline CCW; transforming back restores the geometry.
        #[test]
        fn transform_round_trip(x in -1e7 as i64..1e7 as i64, y in -1e7 as i64..1e7 as i64, rot in 0i64..360_000, m: bool) {
            let o = obround();
            let t = Pose::new(x, y, rot, m).affine();
            let a = o.transform(&t).expect("similar");
            prop_assert!(a.is_ccw());
            prop_assert!((a.area() - o.area()).abs() < 1e-6);
            let back = a.transform(&t.inverse().expect("inv")).expect("similar");
            for (e, f) in back.edges.iter().zip(o.edges.iter()) {
                prop_assert!(e.start().dist(f.start()) < 1e-6 && e.end().dist(f.end()) < 1e-6);
            }
        }

        /// Winding-based containment matches the polygonized contour for points away from the boundary.
        #[test]
        fn containment_matches_polygonization(px in -10.0f64..130.0, py in -10.0f64..50.0) {
            let o = obround();
            let pts: Vec<P2> = o.edges.iter().flat_map(|e| (0..400).map(move |i| e.point_at(i as f64 / 400.0))).collect();
            let poly = Contour::polygon(&pts);
            let p = P2::new(px, py);
            if o.distance_to(p) > 0.01 {
                prop_assert_eq!(o.contains(p), poly.contains(p));
            }
        }
    }
}
