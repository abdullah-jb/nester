//! Arc polygonization (PLAN §8.2 step 1–2).
//!
//! Two flavours:
//! - [`conservative`]: for collision shapes. The polygon never cuts into the material: arcs whose centre is
//!   on the material side (`sweep > 0` with material on the left) get **circumscribed** vertices; arcs whose
//!   centre is on the empty side (`sweep < 0`) get plain points on the arc (their chords lie on the empty
//!   side). The deviation from the arc is at most the tolerance in both cases.
//! - [`flatten`]: plain points on the curve (chord error ≤ tolerance), for display and marks.
//!
//! The conservative variant relies on the orientation convention (G6): material on the **left** of the
//! travel direction, i.e. outer contours CCW and holes CW. [`island_to_ipoly`] normalizes a copy first.

use crate::int::{IP, IPoly, IPolyHoles};
use crate::orig::{Contour, Edge, Island, P2};
use std::f64::consts::FRAC_PI_2;

/// Arc tolerance for collision shapes: 10 µm (PLAN §8.2), in millimetres.
pub const ARC_TOL_MM: f64 = 0.010;

/// Largest sub-arc angle used by either flavour (keeps the circumscribed radius finite and the polygons
/// well shaped for tiny radii).
const MAX_STEP: f64 = FRAC_PI_2;

/// Sweeps below this are treated as straight segments.
const MIN_SWEEP: f64 = 1e-12;

/// Number of sub-arcs for a circumscribed polygonization of an arc with radius `r` and sweep `sweep`.
fn circumscribed_steps(r: f64, sweep: f64, tol: f64) -> usize {
    // δ ≤ 2·acos(r / (r + tol))
    let max = (2.0 * (r / (r + tol)).clamp(-1.0, 1.0).acos()).min(MAX_STEP);
    steps(sweep, max)
}

/// Number of chords for an inscribed polygonization (points on the arc).
fn inscribed_steps(r: f64, sweep: f64, tol: f64) -> usize {
    // δ ≤ 2·acos(1 − tol / r)
    let max = (2.0 * (1.0 - tol / r).clamp(-1.0, 1.0).acos()).min(MAX_STEP);
    steps(sweep, max)
}

fn steps(sweep: f64, max: f64) -> usize {
    if max.is_nan() || max <= 0.0 || !sweep.is_finite() {
        return 1;
    }
    let n = (sweep.abs() / max).ceil();
    // Cap absurd counts (huge radius with a tiny tolerance): 1e6 vertices is far beyond any real part.
    n.clamp(1.0, 1.0e6) as usize
}

/// Pushes the vertices of `e` except its end point (the end is the next edge's start), so that a closed
/// contour becomes a closed vertex ring without duplicates.
fn push_conservative(e: &Edge, tol: f64, out: &mut Vec<P2>) {
    match *e {
        Edge::Line { a, .. } => out.push(a),
        Edge::Arc { c, r, start, sweep } => {
            out.push(e.start());
            if sweep.abs() < MIN_SWEEP || r.is_nan() || r <= 0.0 {
                return;
            }
            if sweep > 0.0 {
                // Material on the centre side: circumscribed vertices (tangent intersections).
                let n = circumscribed_steps(r, sweep, tol);
                let d = sweep / n as f64;
                let rr = r / (d / 2.0).cos();
                for i in 0..n {
                    out.push(P2::polar(c, rr, start + (i as f64 + 0.5) * d));
                }
            } else {
                // Material away from the centre: points on the arc; chords stay on the empty side.
                let n = inscribed_steps(r, sweep, tol);
                let d = sweep / n as f64;
                for i in 1..n {
                    out.push(P2::polar(c, r, start + i as f64 * d));
                }
            }
        }
    }
}

/// Pushes on-curve vertices of `e` except its end point.
fn push_flat(e: &Edge, tol: f64, out: &mut Vec<P2>) {
    match *e {
        Edge::Line { a, .. } => out.push(a),
        Edge::Arc { c, r, start, sweep } => {
            out.push(e.start());
            if sweep.abs() < MIN_SWEEP || r.is_nan() || r <= 0.0 {
                return;
            }
            let n = inscribed_steps(r, sweep, tol);
            let d = sweep / n as f64;
            for i in 1..n {
                out.push(P2::polar(c, r, start + i as f64 * d));
            }
        }
    }
}

/// Conservative polygon of a closed contour (vertex ring, not closed explicitly), assuming material on the
/// left. Every vertex and edge lies within `tol` of the contour, and no material point is outside.
pub fn conservative(contour: &Contour, tol: f64) -> Vec<P2> {
    let mut out = Vec::with_capacity(contour.edges.len() * 4);
    for e in &contour.edges {
        push_conservative(e, tol, &mut out);
    }
    out
}

/// On-curve polyline of a sequence of edges (chord error ≤ `tol`). When `closed` is false the final end
/// point is included.
pub fn flatten(edges: &[Edge], tol: f64, closed: bool) -> Vec<P2> {
    let mut out = Vec::with_capacity(edges.len() * 4);
    for e in edges {
        push_flat(e, tol, &mut out);
    }
    if !closed && let Some(e) = edges.last() {
        out.push(e.end());
    }
    out
}

/// Rounds a ring of mm points to µm and removes repeated vertices (including a closing duplicate).
pub fn to_ipoly(pts: &[P2]) -> IPoly {
    let mut v: Vec<IP> = Vec::with_capacity(pts.len());
    for p in pts {
        let q = IP::from_mm(p.x, p.y);
        if v.last() != Some(&q) {
            v.push(q);
        }
    }
    while v.len() > 1 && v.first() == v.last() {
        v.pop();
    }
    IPoly::new(v)
}

/// Conservative integer polygon of an island (outer CCW, holes CW after normalization), arcs at `tol` mm.
pub fn island_to_ipoly(island: &Island, tol: f64) -> IPolyHoles {
    let mut isl = island.clone();
    isl.normalize();
    IPolyHoles {
        outer: to_ipoly(&conservative(&isl.outer, tol)),
        holes: isl
            .holes
            .iter()
            .map(|h| to_ipoly(&conservative(h, tol)))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::int::Location;
    use proptest::prelude::*;
    use std::f64::consts::{PI, TAU};

    /// Crossing-number point-in-polygon on f64 points (test helper).
    fn pip(poly: &[P2], p: P2) -> bool {
        let n = poly.len();
        let mut inside = false;
        for i in 0..n {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            if (a.y > p.y) != (b.y > p.y) {
                let x = a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
                if x > p.x {
                    inside = !inside;
                }
            }
        }
        inside
    }

    fn seg_dist(a: P2, b: P2, p: P2) -> f64 {
        Edge::line(a, b).distance_to(p)
    }

    fn ring_dist(poly: &[P2], p: P2) -> f64 {
        let n = poly.len();
        (0..n)
            .map(|i| seg_dist(poly[i], poly[(i + 1) % n], p))
            .fold(f64::INFINITY, f64::min)
    }

    /// Regular n-gon whose edges are arcs with the given bulges (positive = outward for a CCW contour).
    fn bulgy(n: usize, radius: f64, bulges: &[f64], rot: f64) -> Contour {
        let pts: Vec<P2> = (0..n)
            .map(|i| P2::polar(P2::new(0.0, 0.0), radius, rot + TAU * i as f64 / n as f64))
            .collect();
        Contour::new(
            (0..n)
                .map(|i| Edge::from_bulge(pts[i], pts[(i + 1) % n], bulges[i % bulges.len()]))
                .collect(),
        )
    }

    /// Material samples of an island: random interior points plus points just inside the boundary.
    fn material_samples(isl: &Island, seed: u64) -> Vec<P2> {
        let bb = isl.outer.bbox();
        let mut s = seed | 1;
        let mut rnd = move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut out = Vec::new();
        for _ in 0..400 {
            let p = P2::new(
                bb.min.x + rnd() * (bb.max.x - bb.min.x),
                bb.min.y + rnd() * (bb.max.y - bb.min.y),
            );
            if isl.contains(p) {
                out.push(p);
            }
        }
        // Points 1 nm inside the material along the boundary normal (material is on the left).
        for c in std::iter::once(&isl.outer).chain(isl.holes.iter()) {
            for e in &c.edges {
                for k in 0..=20 {
                    let t = k as f64 / 20.0;
                    let p = e.point_at(t);
                    let q = e.point_at((t + 1e-6).min(1.0));
                    let q0 = e.point_at((t - 1e-6).max(0.0));
                    let dir = q - q0;
                    let l = dir.len();
                    if l == 0.0 {
                        continue;
                    }
                    let left = P2::new(-dir.y / l, dir.x / l);
                    let m = p + left.scale(1e-6);
                    // Near convex corners the offset point can leave the material; keep real material only.
                    if isl.contains(m) {
                        out.push(m);
                    }
                }
            }
        }
        out
    }

    fn check_island(isl: &Island, tol: f64, seed: u64) -> Result<(), TestCaseError> {
        let outer = conservative(&isl.outer, tol);
        let holes: Vec<Vec<P2>> = isl.holes.iter().map(|h| conservative(h, tol)).collect();
        // 1. No material sample lies outside the polygon.
        for p in material_samples(isl, seed) {
            let inside = pip(&outer, p) && !holes.iter().any(|h| pip(h, p));
            prop_assert!(
                inside,
                "material point {:?} outside the conservative polygon",
                p
            );
        }
        // 2. Deviation ≤ tol, both ways (vertices and edge midpoints to the contour; contour samples to the
        //    polygon).
        for (poly, c) in
            std::iter::once((&outer, &isl.outer)).chain(holes.iter().zip(isl.holes.iter()))
        {
            let n = poly.len();
            for i in 0..n {
                let (a, b) = (poly[i], poly[(i + 1) % n]);
                for t in [0.0, 0.25, 0.5, 0.75] {
                    let p = a + (b - a).scale(t);
                    let d = c.distance_to(p);
                    prop_assert!(
                        d <= tol + 1e-9,
                        "polygon point {:?} is {} mm from the contour",
                        p,
                        d
                    );
                }
            }
            for e in &c.edges {
                for k in 0..=16 {
                    let p = e.point_at(k as f64 / 16.0);
                    let d = ring_dist(poly, p);
                    prop_assert!(
                        d <= tol + 1e-9,
                        "contour point {:?} is {} mm from the polygon",
                        p,
                        d
                    );
                }
            }
        }
        // 3. Integer polygon: every material sample is inside or within 1.5 µm (rounding of both).
        let ip = island_to_ipoly(isl, tol);
        for p in material_samples(isl, seed ^ 0xABCD) {
            let q = IP::from_mm(p.x, p.y);
            if ip.locate(q) == Location::Outside {
                let d_out = ring_dist(&outer, p);
                let d_hole = holes
                    .iter()
                    .map(|h| ring_dist(h, p))
                    .fold(f64::INFINITY, f64::min);
                prop_assert!(
                    d_out.min(d_hole) <= 0.0015,
                    "rounded polygon misses {:?}",
                    p
                );
            }
        }
        Ok(())
    }

    #[test]
    fn full_circle_both_orientations() {
        for &r in &[0.004, 0.5, 3.0, 50.0, 2000.0] {
            let isl = Island {
                outer: Contour::circle(P2::new(10.0, -5.0), r),
                holes: vec![],
            };
            check_island(&isl, ARC_TOL_MM, 7).unwrap();
            let ring = conservative(&isl.outer, ARC_TOL_MM);
            // circumscribed: every vertex at distance ≥ r from the centre
            assert!(
                ring.iter()
                    .all(|p| p.dist(P2::new(10.0, -5.0)) >= r - 1e-12)
            );
            // A hole of the same circle (CW) gets inscribed points.
            let mut hole = Contour::circle(P2::new(0.0, 0.0), r);
            hole.reverse();
            let ring = conservative(&hole, ARC_TOL_MM);
            assert!(ring.iter().all(|p| (p.len() - r).abs() < 1e-9));
        }
    }

    #[test]
    fn vertex_counts_follow_the_tolerance() {
        // r = 50 mm, tol = 10 µm: δ = 2·acos(50/50.01) ≈ 0.04 rad → ≈ 158 steps per turn
        let ring = conservative(&Contour::circle(P2::new(0.0, 0.0), 50.0), ARC_TOL_MM);
        assert!((150..=170).contains(&ring.len()), "{}", ring.len());
        // a line-only contour keeps its vertices
        let sq = Contour::polygon(&[
            P2::new(0.0, 0.0),
            P2::new(1.0, 0.0),
            P2::new(1.0, 1.0),
            P2::new(0.0, 1.0),
        ]);
        assert_eq!(conservative(&sq, ARC_TOL_MM).len(), 4);
    }

    #[test]
    fn plate_with_holes_and_notches() {
        let isl = Island {
            outer: bulgy(6, 100.0, &[0.3, -0.2, 0.0, 0.5, -0.1, 0.0], 0.1),
            holes: vec![
                {
                    let mut h = Contour::circle(P2::new(-20.0, 10.0), 12.0);
                    h.reverse();
                    h
                },
                {
                    // obround slot, CW
                    let b = (PI / 4.0).tan();
                    Contour::new(vec![
                        Edge::line(P2::new(10.0, -30.0), P2::new(10.0, -10.0)),
                        Edge::from_bulge(P2::new(10.0, -10.0), P2::new(30.0, -10.0), -b),
                        Edge::line(P2::new(30.0, -10.0), P2::new(30.0, -30.0)),
                        Edge::from_bulge(P2::new(30.0, -30.0), P2::new(10.0, -30.0), -b),
                    ])
                },
            ],
        };
        assert!(isl.outer.is_ccw() && isl.holes.iter().all(|h| !h.is_ccw()));
        check_island(&isl, ARC_TOL_MM, 99).unwrap();
        let ip = island_to_ipoly(&isl, ARC_TOL_MM);
        assert!(ip.outer.is_ccw() && ip.holes.iter().all(|h| !h.is_ccw()));
        assert!(!ip.outer.is_self_intersecting());
        // integer area close to the original net area (deviation band ≤ tol × perimeter)
        let a = ip.area2() as f64 / 2.0 / 1e6;
        assert!(
            (a - isl.net_area()).abs() < ARC_TOL_MM * 1500.0,
            "{a} vs {}",
            isl.net_area()
        );
    }

    #[test]
    fn island_to_ipoly_normalizes_orientation() {
        let mut outer = bulgy(4, 30.0, &[0.4], 0.0);
        outer.reverse(); // CW input
        let isl = Island {
            outer,
            holes: vec![Contour::circle(P2::new(0.0, 0.0), 5.0)], // CCW hole input
        };
        let ip = island_to_ipoly(&isl, ARC_TOL_MM);
        assert!(ip.outer.is_ccw());
        assert!(!ip.holes[0].is_ccw());
        // outer arcs bulge outward → circumscribed: the polygon reaches beyond the arc's farthest point
        let far = isl.outer.bbox().max.x;
        assert!(ip.outer.bbox().max.x as f64 / 1000.0 >= far - 0.0005);
    }

    #[test]
    fn flatten_is_on_curve() {
        let e = Edge::dxf_arc(P2::new(1.0, 2.0), 7.0, 10.0, 200.0);
        let pts = flatten(&[e], 0.001, false);
        assert!(
            pts.iter()
                .all(|p| (p.dist(P2::new(1.0, 2.0)) - 7.0).abs() < 1e-9)
        );
        assert!(pts.first().unwrap().dist(e.start()) < 1e-12);
        assert!(pts.last().unwrap().dist(e.end()) < 1e-12);
        for w in pts.windows(2) {
            let m = w[0] + (w[1] - w[0]).scale(0.5);
            assert!(7.0 - m.dist(P2::new(1.0, 2.0)) <= 0.001 + 1e-12);
        }
    }

    #[test]
    fn degenerate_arcs_do_not_panic() {
        let edges = [
            Edge::Arc {
                c: P2::new(0.0, 0.0),
                r: 0.0,
                start: 0.0,
                sweep: 1.0,
            },
            Edge::Arc {
                c: P2::new(0.0, 0.0),
                r: 1.0,
                start: 0.0,
                sweep: 0.0,
            },
            Edge::Arc {
                c: P2::new(0.0, 0.0),
                r: f64::NAN,
                start: 0.0,
                sweep: 1.0,
            },
            Edge::Arc {
                c: P2::new(0.0, 0.0),
                r: 1e9,
                start: 0.0,
                sweep: 1e-3,
            },
        ];
        for e in edges {
            let c = Contour::new(vec![e, Edge::line(e.end(), e.start())]);
            let _ = conservative(&c, ARC_TOL_MM);
            let _ = flatten(&c.edges, ARC_TOL_MM, true);
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn conservative_contains_material_and_stays_within_tol(
            n in 3usize..9,
            radius in 0.5f64..800.0,
            bulges in prop::collection::vec(-0.25f64..0.9, 1..9),
            rot in 0.0f64..6.2,
            hole_r in 0.05f64..0.25,
            with_hole: bool,
            tol in prop_oneof![Just(ARC_TOL_MM), 0.001f64..0.05],
            seed in any::<u64>(),
        ) {
            let outer = bulgy(n, radius, &bulges, rot);
            // Skip the rare generated outlines whose neighbouring arcs cross each other.
            prop_assume!(!to_ipoly(&flatten(&outer.edges, radius * 1e-3, true)).is_self_intersecting());
            let mut holes = vec![];
            if with_hole {
                prop_assume!(outer.distance_to(P2::new(0.0, 0.0)) > radius * hole_r * 1.01);
                // circle well inside the polygon's inradius minus the deepest notch
                let mut h = Contour::circle(P2::new(0.0, 0.0), radius * hole_r);
                h.reverse();
                holes.push(h);
            }
            let isl = Island { outer, holes };
            check_island(&isl, tol, seed)?;
        }
    }
}
