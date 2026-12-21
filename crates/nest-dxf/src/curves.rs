//! Curve conversion: ellipses (also arcs under non-uniform scale) and splines → lines and arcs by biarc
//! fitting within a tolerance (PLAN §7.1 stage 4).

use nest_geom::{Edge, P2};
use std::f64::consts::{FRAC_PI_2, TAU};

/// A parametric curve on `s ∈ [0, 1]`.
pub trait Curve {
    /// Point at `s`.
    fn point(&self, s: f64) -> P2;
    /// Derivative at `s` (any positive multiple is fine; only the direction is used).
    fn deriv(&self, s: f64) -> P2;
}

/// Elliptical arc `c + u·cos t + v·sin t`, `t` from `t0` to `t1` (either direction).
#[derive(Clone, Copy, Debug)]
pub struct EllipseArc {
    /// Centre.
    pub c: P2,
    /// Vector at parameter 0.
    pub u: P2,
    /// Vector at parameter π/2.
    pub v: P2,
    /// Start parameter (radians).
    pub t0: f64,
    /// End parameter (radians).
    pub t1: f64,
}

impl Curve for EllipseArc {
    fn point(&self, s: f64) -> P2 {
        let t = self.t0 + (self.t1 - self.t0) * s;
        let (sn, cs) = t.sin_cos();
        self.c + self.u.scale(cs) + self.v.scale(sn)
    }
    fn deriv(&self, s: f64) -> P2 {
        let t = self.t0 + (self.t1 - self.t0) * s;
        let (sn, cs) = t.sin_cos();
        (self.v.scale(cs) - self.u.scale(sn)).scale(self.t1 - self.t0)
    }
}

/// B-spline (optionally rational) restricted to one parameter interval.
#[derive(Clone, Debug)]
pub struct BSpline {
    /// Degree.
    pub degree: usize,
    /// Knots (non-decreasing, `ctrl.len() + degree + 1` values).
    pub knots: Vec<f64>,
    /// Control points.
    pub ctrl: Vec<P2>,
    /// Weights (empty or one per control point).
    pub weights: Vec<f64>,
}

impl BSpline {
    /// Checks the definition; `None` when it cannot be evaluated.
    pub fn validate(self) -> Option<BSpline> {
        let n = self.ctrl.len();
        let p = self.degree;
        if p == 0 || n < p + 1 || self.knots.len() != n + p + 1 {
            return None;
        }
        if self.knots.windows(2).any(|w| w[1] < w[0]) || self.knots.iter().any(|k| !k.is_finite()) {
            return None;
        }
        if !self.weights.is_empty()
            && (self.weights.len() != n || self.weights.iter().any(|w| w.is_nan() || *w <= 0.0))
        {
            return None;
        }
        if self.knots[n] <= self.knots[p] {
            return None;
        }
        Some(self)
    }

    /// Parameter domain `[knots[p], knots[n]]`.
    pub fn domain(&self) -> (f64, f64) {
        (self.knots[self.degree], self.knots[self.ctrl.len()])
    }

    /// Distinct knot values inside the domain, including both ends (span boundaries).
    pub fn spans(&self) -> Vec<f64> {
        let (a, b) = self.domain();
        let mut v: Vec<f64> = vec![a];
        for &k in &self.knots {
            if k > a && k < b && v.last().is_some_and(|&l| k > l) {
                v.push(k);
            }
        }
        v.push(b);
        v
    }

    /// Point at parameter `u` (de Boor). `hint_right` picks the span to the right of an interior knot.
    pub fn eval(&self, u: f64, hint_right: bool) -> P2 {
        let p = self.degree;
        let n = self.ctrl.len();
        let (a, b) = self.domain();
        let u = u.clamp(a, b);
        // span index k with knots[k] <= u < knots[k+1], k in [p, n-1]
        let mut k = p;
        while k + 1 < n && (self.knots[k + 1] < u || (hint_right && self.knots[k + 1] <= u)) {
            k += 1;
        }
        let rational = !self.weights.is_empty();
        let mut d: Vec<(f64, f64, f64)> = (0..=p)
            .map(|j| {
                let i = k + j - p;
                let w = if rational { self.weights[i] } else { 1.0 };
                (self.ctrl[i].x * w, self.ctrl[i].y * w, w)
            })
            .collect();
        for r in 1..=p {
            for j in (r..=p).rev() {
                let i = k + j - p;
                let den = self.knots[i + p + 1 - r] - self.knots[i];
                let alpha = if den == 0.0 {
                    0.0
                } else {
                    (u - self.knots[i]) / den
                };
                d[j] = (
                    (1.0 - alpha) * d[j - 1].0 + alpha * d[j].0,
                    (1.0 - alpha) * d[j - 1].1 + alpha * d[j].1,
                    (1.0 - alpha) * d[j - 1].2 + alpha * d[j].2,
                );
            }
        }
        let (x, y, w) = d[p];
        if w == 0.0 {
            P2::new(x, y)
        } else {
            P2::new(x / w, y / w)
        }
    }
}

/// One span `[a, b]` of a B-spline as a [`Curve`].
pub struct SplineSpan<'a> {
    /// Spline.
    pub s: &'a BSpline,
    /// Span start.
    pub a: f64,
    /// Span end.
    pub b: f64,
}

impl Curve for SplineSpan<'_> {
    fn point(&self, s: f64) -> P2 {
        self.s.eval(self.a + (self.b - self.a) * s, s < 0.5)
    }
    fn deriv(&self, s: f64) -> P2 {
        // One-sided differences that stay inside the span (curves can have kinks at knots).
        let h = 1e-6;
        let (s0, s1) = if s + h <= 1.0 { (s, s + h) } else { (s - h, s) };
        (self.point(s1) - self.point(s0)).scale(1.0 / h)
    }
}

fn unit(v: P2) -> Option<P2> {
    let l = v.len();
    (l > 1e-300 && l.is_finite()).then(|| v.scale(1.0 / l))
}

/// Biarc between `p0` (tangent `t0`) and `p1` (tangent `t1`), equal tangent lengths.
fn biarc(p0: P2, t0: P2, p1: P2, t1: P2, straight: f64) -> Option<[Edge; 2]> {
    let v = p1 - p0;
    let t = t0 + t1;
    let vt = v.dot(t);
    let vv = v.dot(v);
    let a = 2.0 * (t0.dot(t1) - 1.0);
    let d = if a.abs() < 1e-12 {
        if vt <= 1e-12 {
            return None;
        }
        vv / (2.0 * vt)
    } else {
        let disc = vt * vt - a * vv;
        if disc < 0.0 {
            return None;
        }
        (vt - disc.sqrt()) / a
    };
    if !(d.is_finite() && d > 0.0) {
        return None;
    }
    let q0 = p0 + t0.scale(d);
    let q1 = p1 - t1.scale(d);
    let j = (q0 + q1).scale(0.5);
    let c1 = j - p0;
    let c2 = p1 - j;
    let sweep1 = 2.0 * t0.cross(c1).atan2(t0.dot(c1));
    let sweep2 = 2.0 * c2.cross(t1).atan2(c2.dot(t1));
    if sweep1.abs() > FRAC_PI_2 || sweep2.abs() > FRAC_PI_2 {
        return None;
    }
    Some([
        arc_or_line(p0, j, sweep1, straight),
        arc_or_line(j, p1, sweep2, straight),
    ])
}

/// Arc from `a` to `b` with signed sweep; a line when the arc's sagitta is below `straight`, which also
/// avoids huge radii whose endpoints cannot be reproduced exactly. The caller's deviation check covers the
/// difference.
fn arc_or_line(a: P2, b: P2, sweep: f64, straight: f64) -> Edge {
    let bulge = (sweep / 4.0).tan();
    let sagitta = a.dist(b) / 2.0 * bulge.abs();
    if sagitta < straight {
        Edge::line(a, b)
    } else {
        Edge::from_bulge(a, b, bulge)
    }
}

/// Max distance from curve samples in `(s0, s1)` to the edges.
fn deviation(c: &dyn Curve, s0: f64, s1: f64, edges: &[Edge]) -> f64 {
    let m = 24;
    (1..m)
        .map(|k| {
            let p = c.point(s0 + (s1 - s0) * k as f64 / m as f64);
            edges
                .iter()
                .map(|e| e.distance_to(p))
                .fold(f64::INFINITY, f64::min)
        })
        .fold(0.0, f64::max)
}

/// Converts `curve` on `[0, 1]` to lines/arcs within `tol`, appending to `out`. The first edge starts at
/// `curve.point(0)` and the last ends at `curve.point(1)` exactly; consecutive edges share endpoints.
/// `min_pieces` forces an initial subdivision (≥ 4 for closed curves).
pub fn fit(curve: &dyn Curve, tol: f64, min_pieces: usize, out: &mut Vec<Edge>) {
    const MAX_DEPTH: u32 = 18;
    const MAX_EDGES: usize = 200_000;
    let tol = if tol.is_finite() && tol > 0.0 {
        tol
    } else {
        0.01
    };
    let n0 = min_pieces.max(1);
    // Work stack of (s0, s1, depth), processed left to right.
    let mut stack: Vec<(f64, f64, u32)> = (0..n0)
        .rev()
        .map(|k| (k as f64 / n0 as f64, (k + 1) as f64 / n0 as f64, 0))
        .collect();
    let start_len = out.len();
    while let Some((s0, s1, depth)) = stack.pop() {
        let p0 = curve.point(s0);
        let p1 = curve.point(s1);
        let chord = Edge::line(p0, p1);
        // Straight enough → line.
        if deviation(curve, s0, s1, &[chord]) <= tol {
            if p0.dist(p1) > 0.0 {
                out.push(chord);
            }
            continue;
        }
        let tan0 =
            unit(curve.deriv(s0)).unwrap_or_else(|| unit(p1 - p0).unwrap_or(P2::new(1.0, 0.0)));
        let tan1 =
            unit(curve.deriv(s1)).unwrap_or_else(|| unit(p1 - p0).unwrap_or(P2::new(1.0, 0.0)));
        if let Some(arcs) = biarc(p0, tan0, p1, tan1, tol * 0.05)
            && deviation(curve, s0, s1, &arcs) <= tol
        {
            out.extend(arcs);
            continue;
        }
        if depth >= MAX_DEPTH || out.len() - start_len > MAX_EDGES {
            if p0.dist(p1) > 0.0 {
                out.push(chord);
            }
            continue;
        }
        let m = (s0 + s1) / 2.0;
        stack.push((m, s1, depth + 1));
        stack.push((s0, m, depth + 1));
    }
}

/// Converts an elliptical arc to edges.
pub fn ellipse_to_edges(e: &EllipseArc, tol: f64) -> Vec<Edge> {
    let quarters = (((e.t1 - e.t0).abs() / FRAC_PI_2).ceil() as usize).clamp(1, 8);
    let mut out = Vec::new();
    fit(e, tol, quarters, &mut out);
    out
}

/// Converts a B-spline to edges (span by span, so kinks at knots are kept).
pub fn spline_to_edges(s: &BSpline, tol: f64) -> Vec<Edge> {
    let spans = s.spans();
    let mut out = Vec::new();
    for w in spans.windows(2) {
        if w[1] > w[0] {
            fit(
                &SplineSpan {
                    s,
                    a: w[0],
                    b: w[1],
                },
                tol,
                1,
                &mut out,
            );
        }
    }
    out
}

/// Biarcs through fit points (for splines defined only by fit points). Tangents at the ends may be given.
pub fn fit_points_to_edges(pts: &[P2], start_tan: Option<P2>, end_tan: Option<P2>) -> Vec<Edge> {
    let n = pts.len();
    let mut out = Vec::new();
    if n < 2 {
        return out;
    }
    let tangent = |i: usize| -> P2 {
        let v = if i == 0 {
            start_tan.and_then(unit).unwrap_or(pts[1] - pts[0])
        } else if i == n - 1 {
            end_tan.and_then(unit).unwrap_or(pts[n - 1] - pts[n - 2])
        } else {
            pts[i + 1] - pts[i - 1]
        };
        unit(v).unwrap_or(P2::new(1.0, 0.0))
    };
    for i in 0..n - 1 {
        let (a, b) = (pts[i], pts[i + 1]);
        if a.dist(b) == 0.0 {
            continue;
        }
        match biarc(a, tangent(i), b, tangent(i + 1), 1e-7) {
            Some(arcs) => out.extend(arcs),
            None => out.push(Edge::line(a, b)),
        }
    }
    out
}

/// Arc edge mapped through a general (non-similar) linear map: an elliptical arc.
pub fn arc_as_ellipse(
    c: P2,
    r: f64,
    start: f64,
    sweep: f64,
    map: impl Fn(P2) -> P2,
    map_vec: impl Fn(P2) -> P2,
) -> EllipseArc {
    EllipseArc {
        c: map(c),
        u: map_vec(P2::new(r, 0.0)),
        v: map_vec(P2::new(0.0, r)),
        t0: start,
        t1: start + sweep,
    }
}

/// Normalizes an ELLIPSE parameter range: end after start, at most one turn; equal parameters (or a
/// range of a full turn or more) mean the full ellipse.
pub fn ellipse_params(p0: f64, p1: f64) -> (f64, f64) {
    let d = p1 - p0;
    if d.abs() >= TAU - 1e-9 {
        return (p0, p0 + TAU);
    }
    let d = d.rem_euclid(TAU);
    if !(1e-12..=TAU - 1e-9).contains(&d) {
        (p0, p0 + TAU)
    } else {
        (p0, p0 + d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn dev_both_ways(c: &dyn Curve, edges: &[Edge]) -> (f64, f64) {
        let n = 3000;
        let samples: Vec<P2> = (0..=n).map(|k| c.point(k as f64 / n as f64)).collect();
        let to_edges = samples
            .iter()
            .map(|&p| {
                edges
                    .iter()
                    .map(|e| e.distance_to(p))
                    .fold(f64::INFINITY, f64::min)
            })
            .fold(0.0, f64::max);
        let poly: Vec<Edge> = samples.windows(2).map(|w| Edge::line(w[0], w[1])).collect();
        let to_curve = edges
            .iter()
            .flat_map(|e| (0..=20).map(move |k| e.point_at(k as f64 / 20.0)))
            .map(|p| {
                poly.iter()
                    .map(|e| e.distance_to(p))
                    .fold(f64::INFINITY, f64::min)
            })
            .fold(0.0, f64::max);
        (to_edges, to_curve)
    }

    fn continuous(edges: &[Edge]) -> bool {
        edges
            .windows(2)
            .all(|w| w[0].end().dist(w[1].start()) < 1e-9)
    }

    #[test]
    fn full_ellipse_within_tolerance() {
        let e = EllipseArc {
            c: P2::new(75.0, 25.0),
            u: P2::new(20.0, 0.0),
            v: P2::new(0.0, 10.0),
            t0: 0.0,
            t1: TAU,
        };
        let edges = ellipse_to_edges(&e, 0.01);
        assert!(continuous(&edges));
        assert!(
            edges
                .first()
                .unwrap()
                .start()
                .dist(edges.last().unwrap().end())
                < 1e-9
        );
        let (a, b) = dev_both_ways(&e, &edges);
        assert!(a <= 0.01 + 1e-9 && b <= 0.01 + 1e-3, "{a} {b}");
        // arcs, not a dense polyline
        assert!(edges.len() < 60, "{}", edges.len());
    }

    #[test]
    fn cubic_spline_within_tolerance() {
        let s = BSpline {
            degree: 3,
            knots: vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            ctrl: vec![
                P2::new(150.0, 60.0),
                P2::new(110.0, 100.0),
                P2::new(40.0, 20.0),
                P2::new(0.0, 60.0),
            ],
            weights: vec![],
        }
        .validate()
        .unwrap();
        let edges = spline_to_edges(&s, 0.01);
        assert!(continuous(&edges));
        assert!(edges[0].start().dist(P2::new(150.0, 60.0)) < 1e-9);
        assert!(edges.last().unwrap().end().dist(P2::new(0.0, 60.0)) < 1e-9);
        let span = SplineSpan {
            s: &s,
            a: 0.0,
            b: 1.0,
        };
        let (a, b) = dev_both_ways(&span, &edges);
        assert!(a <= 0.01 + 1e-9 && b <= 0.01 + 1e-3, "{a} {b}");
    }

    #[test]
    fn rational_quadratic_is_a_circle() {
        // Quarter circle as a rational quadratic Bézier: weights 1, √2/2, 1.
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let s = BSpline {
            degree: 2,
            knots: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            ctrl: vec![P2::new(10.0, 0.0), P2::new(10.0, 10.0), P2::new(0.0, 10.0)],
            weights: vec![1.0, w, 1.0],
        }
        .validate()
        .unwrap();
        for k in 0..=10 {
            let p = s.eval(k as f64 / 10.0, false);
            assert!((p.len() - 10.0).abs() < 1e-12);
        }
        let edges = spline_to_edges(&s, 0.001);
        // a biarc of a circle is exact: very few edges
        assert!(edges.len() <= 4, "{}", edges.len());
    }

    #[test]
    fn invalid_splines_are_rejected() {
        let bad = BSpline {
            degree: 3,
            knots: vec![0.0, 1.0],
            ctrl: vec![P2::new(0.0, 0.0); 4],
            weights: vec![],
        };
        assert!(bad.validate().is_none());
        let decreasing = BSpline {
            degree: 1,
            knots: vec![0.0, 0.0, 2.0, 1.0],
            ctrl: vec![P2::new(0.0, 0.0), P2::new(1.0, 0.0)],
            weights: vec![],
        };
        assert!(decreasing.validate().is_none());
    }

    #[test]
    fn kinked_spline_keeps_the_corner() {
        // degree 1 spline = polyline with a right angle
        let s = BSpline {
            degree: 1,
            knots: vec![0.0, 0.0, 1.0, 2.0, 2.0],
            ctrl: vec![P2::new(0.0, 0.0), P2::new(10.0, 0.0), P2::new(10.0, 10.0)],
            weights: vec![],
        }
        .validate()
        .unwrap();
        let edges = spline_to_edges(&s, 0.01);
        assert_eq!(edges.len(), 2);
        assert!(matches!(edges[0], Edge::Line { .. }));
    }

    #[test]
    fn ellipse_parameter_ranges() {
        assert_eq!(ellipse_params(0.0, TAU + 2.0e-11), (0.0, TAU));
        assert_eq!(ellipse_params(1.0, 1.0), (1.0, 1.0 + TAU));
        let (a, b) = ellipse_params(3.0, 1.0);
        assert!((a - 3.0).abs() < 1e-12 && (b - (1.0 + TAU)).abs() < 1e-12);
        let (a, b) = ellipse_params(0.5, 2.0);
        assert!((a - 0.5).abs() < 1e-12 && (b - 2.0).abs() < 1e-12);
    }

    #[test]
    fn fit_points_spline() {
        let pts = [P2::new(0.0, 0.0), P2::new(10.0, 5.0), P2::new(20.0, 0.0)];
        let e = fit_points_to_edges(&pts, None, None);
        assert!(continuous(&e));
        assert!(e.first().unwrap().start().dist(pts[0]) < 1e-12);
        assert!(e.last().unwrap().end().dist(pts[2]) < 1e-12);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]
        /// T1.4: spline deviation within tolerance.
        #[test]
        fn random_cubic_splines_within_tolerance(
            pts in prop::collection::vec((-100.0f64..100.0, -100.0f64..100.0), 4..9),
            tol in prop_oneof![Just(0.01), 0.002f64..0.05],
        ) {
            let n = pts.len();
            let p = 3;
            let mut knots = vec![0.0; p + 1];
            let inner = n - p - 1;
            for k in 1..=inner {
                knots.push(k as f64 / (inner + 1) as f64);
            }
            knots.extend(std::iter::repeat_n(1.0, p + 1));
            let s = BSpline {
                degree: p,
                knots,
                ctrl: pts.iter().map(|&(x, y)| P2::new(x, y)).collect(),
                weights: vec![],
            }.validate().unwrap();
            let edges = spline_to_edges(&s, tol);
            prop_assert!(continuous(&edges));
            for w in s.spans().windows(2) {
                let span = SplineSpan { s: &s, a: w[0], b: w[1] };
                let n = 400;
                for k in 0..=n {
                    let q = span.point(k as f64 / n as f64);
                    let d = edges.iter().map(|e| e.distance_to(q)).fold(f64::INFINITY, f64::min);
                    prop_assert!(d <= tol * 1.05 + 1e-9, "deviation {d} > {tol}");
                }
            }
        }
    }
}
