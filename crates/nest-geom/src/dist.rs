//! Distances between edges of the original geometry (lines and arcs, f64 mm). Used by the exact validator
//! (PLAN §10.1) and by import checks.
//!
//! Each function evaluates every candidate for a local minimum (endpoints, perpendicular feet, points on
//! the line through circle centres) and returns 0 when the edges intersect.

use crate::orig::{BBox, Contour, Edge, P2};

/// Distance from a point to an edge.
pub fn point_edge(p: P2, e: &Edge) -> f64 {
    e.distance_to(p)
}

/// Distance between two closed segments.
pub fn seg_seg(a: P2, b: P2, c: P2, d: P2) -> f64 {
    if segments_intersect(a, b, c, d) {
        return 0.0;
    }
    let (ab, cd) = (Edge::line(a, b), Edge::line(c, d));
    cd.distance_to(a)
        .min(cd.distance_to(b))
        .min(ab.distance_to(c))
        .min(ab.distance_to(d))
}

fn orient(o: P2, a: P2, b: P2) -> f64 {
    (a - o).cross(b - o)
}

fn segments_intersect(a: P2, b: P2, c: P2, d: P2) -> bool {
    let (d1, d2) = (orient(c, d, a), orient(c, d, b));
    let (d3, d4) = (orient(a, b, c), orient(a, b, d));
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return true;
    }
    let on = |p: P2, q: P2, r: P2, o: f64| {
        o == 0.0
            && r.x >= p.x.min(q.x)
            && r.x <= p.x.max(q.x)
            && r.y >= p.y.min(q.y)
            && r.y <= p.y.max(q.y)
    };
    on(c, d, a, d1) || on(c, d, b, d2) || on(a, b, c, d3) || on(a, b, d, d4)
}

/// Angle of `p` seen from `c`.
fn angle(c: P2, p: P2) -> f64 {
    (p.y - c.y).atan2(p.x - c.x)
}

/// Distance between a segment and an arc edge (`arc` must be an [`Edge::Arc`]).
fn seg_arc(a: P2, b: P2, arc: &Edge) -> f64 {
    let Edge::Arc { c, r, .. } = *arc else {
        return seg_seg(a, b, arc.start(), arc.end());
    };
    let seg = Edge::line(a, b);
    // Endpoint candidates.
    let mut best = arc
        .distance_to(a)
        .min(arc.distance_to(b))
        .min(seg.distance_to(arc.start()))
        .min(seg.distance_to(arc.end()));
    // Intersections of the segment with the circle that lie on the arc → 0.
    let d = b - a;
    let f = a - c;
    let (qa, qb, qc) = (d.dot(d), 2.0 * f.dot(d), f.dot(f) - r * r);
    if qa > 0.0 {
        let disc = qb * qb - 4.0 * qa * qc;
        if disc >= 0.0 {
            let s = disc.sqrt();
            for t in [(-qb - s) / (2.0 * qa), (-qb + s) / (2.0 * qa)] {
                if (0.0..=1.0).contains(&t) {
                    let p = a + d.scale(t);
                    if arc.arc_contains_angle(angle(c, p)) {
                        return 0.0;
                    }
                }
            }
        }
        // Interior–interior candidates: arc points whose radius is perpendicular to the segment.
        let l = qa.sqrt();
        let n = P2::new(-d.y / l, d.x / l);
        for k in [1.0, -1.0] {
            let p = c + n.scale(k * r);
            if arc.arc_contains_angle(angle(c, p)) {
                best = best.min(seg.distance_to(p));
            }
        }
    }
    best
}

/// Distance between two arc edges.
fn arc_arc(e1: &Edge, e2: &Edge) -> f64 {
    let (Edge::Arc { c: c1, r: r1, .. }, Edge::Arc { c: c2, r: r2, .. }) = (*e1, *e2) else {
        return edge_edge(e1, e2);
    };
    let mut best = e2
        .distance_to(e1.start())
        .min(e2.distance_to(e1.end()))
        .min(e1.distance_to(e2.start()))
        .min(e1.distance_to(e2.end()));
    let v = c2 - c1;
    let dc = v.len();
    if dc == 0.0 {
        // Concentric: if the angular spans overlap, the gap is |r1 − r2|.
        for a in [
            angle(c1, e2.start()),
            angle(c1, e2.end()),
            angle(c1, e1.start()),
            angle(c1, e1.end()),
        ] {
            if e1.arc_contains_angle(a) && e2.arc_contains_angle(a) {
                best = best.min((r1 - r2).abs());
            }
        }
        return best;
    }
    // Circle–circle intersections on both arcs → 0.
    if dc <= r1 + r2 && dc >= (r1 - r2).abs() {
        let a = (r1 * r1 - r2 * r2 + dc * dc) / (2.0 * dc);
        let h = (r1 * r1 - a * a).max(0.0).sqrt();
        let u = v.scale(1.0 / dc);
        let m = c1 + u.scale(a);
        let n = P2::new(-u.y, u.x);
        for k in [1.0, -1.0] {
            let p = m + n.scale(k * h);
            if e1.arc_contains_angle(angle(c1, p)) && e2.arc_contains_angle(angle(c2, p)) {
                return 0.0;
            }
        }
    }
    // Interior–interior candidates lie on the line through both centres.
    let u = v.scale(1.0 / dc);
    for k in [1.0, -1.0] {
        let p1 = c1 + u.scale(k * r1);
        if e1.arc_contains_angle(angle(c1, p1)) {
            best = best.min(e2.distance_to(p1));
        }
        let p2 = c2 + u.scale(k * r2);
        if e2.arc_contains_angle(angle(c2, p2)) {
            best = best.min(e1.distance_to(p2));
        }
    }
    best
}

/// Minimum distance between two edges (0 when they touch or cross).
pub fn edge_edge(e1: &Edge, e2: &Edge) -> f64 {
    match (*e1, *e2) {
        (Edge::Line { a, b }, Edge::Line { a: c, b: d }) => seg_seg(a, b, c, d),
        (Edge::Line { a, b }, Edge::Arc { .. }) => seg_arc(a, b, e2),
        (Edge::Arc { .. }, Edge::Line { a, b }) => seg_arc(a, b, e1),
        (Edge::Arc { .. }, Edge::Arc { .. }) => arc_arc(e1, e2),
    }
}

/// Gap between two boxes (0 when they overlap); a lower bound for distances between their contents.
pub fn bbox_gap(a: &BBox, b: &BBox) -> f64 {
    let dx = (b.min.x - a.max.x).max(a.min.x - b.max.x).max(0.0);
    let dy = (b.min.y - a.max.y).max(a.min.y - b.max.y).max(0.0);
    dx.hypot(dy)
}

/// Minimum distance between the boundaries of two edge sets, pruning pairs with a box lower bound.
/// Returns `f64::INFINITY` when either set is empty. Stops early once a value ≤ `stop_below` is found.
pub fn edges_distance(a: &[Edge], b: &[Edge], stop_below: f64) -> f64 {
    let bb: Vec<BBox> = b.iter().map(Edge::bbox).collect();
    let mut best = f64::INFINITY;
    for e in a {
        let be = e.bbox();
        for (f, bf) in b.iter().zip(&bb) {
            if bbox_gap(&be, bf) >= best {
                continue;
            }
            best = best.min(edge_edge(e, f));
            if best <= stop_below {
                return best;
            }
        }
    }
    best
}

/// Minimum distance between the boundaries of two contours.
pub fn contour_distance(a: &Contour, b: &Contour) -> f64 {
    edges_distance(&a.edges, &b.edges, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::f64::consts::PI;

    /// Brute force: dense sampling of `e1`, exact point–edge distance to `e2`, then local refinement around
    /// the best samples; both directions.
    fn brute(e1: &Edge, e2: &Edge) -> f64 {
        fn one_way(e1: &Edge, e2: &Edge) -> f64 {
            let n = 4000;
            let f = |t: f64| e2.distance_to(e1.point_at(t));
            let mut vals: Vec<(f64, f64)> = (0..=n)
                .map(|i| {
                    let t = i as f64 / n as f64;
                    (f(t), t)
                })
                .collect();
            vals.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut best = vals[0].0;
            for &(_, t0) in vals.iter().take(8) {
                let (mut lo, mut hi) = (
                    (t0 - 1.0 / n as f64).max(0.0),
                    (t0 + 1.0 / n as f64).min(1.0),
                );
                for _ in 0..100 {
                    let m1 = lo + (hi - lo) / 3.0;
                    let m2 = hi - (hi - lo) / 3.0;
                    if f(m1) < f(m2) {
                        hi = m2;
                    } else {
                        lo = m1;
                    }
                }
                best = best.min(f((lo + hi) / 2.0));
            }
            best
        }
        one_way(e1, e2).min(one_way(e2, e1))
    }

    fn edge_strategy() -> impl Strategy<Value = Edge> {
        prop_oneof![
            (
                (-50.0f64..50.0, -50.0f64..50.0),
                (-50.0f64..50.0, -50.0f64..50.0)
            )
                .prop_map(|((ax, ay), (bx, by))| Edge::line(P2::new(ax, ay), P2::new(bx, by))),
            (
                (-50.0f64..50.0, -50.0f64..50.0),
                0.5f64..40.0,
                -PI..PI,
                prop_oneof![0.05f64..6.25, -6.25f64..-0.05]
            )
                .prop_map(|((cx, cy), r, start, sweep)| Edge::Arc {
                    c: P2::new(cx, cy),
                    r,
                    start,
                    sweep
                }),
        ]
    }

    #[test]
    fn simple_cases() {
        let l1 = Edge::line(P2::new(0.0, 0.0), P2::new(10.0, 0.0));
        let l2 = Edge::line(P2::new(0.0, 3.0), P2::new(10.0, 3.0));
        assert!((edge_edge(&l1, &l2) - 3.0).abs() < 1e-12);
        let cross = Edge::line(P2::new(5.0, -1.0), P2::new(5.0, 1.0));
        assert_eq!(edge_edge(&l1, &cross), 0.0);
        // arc above a line: top half circle of radius 2 at (5, 5) → bottom point is not on the arc
        let top = Edge::dxf_arc(P2::new(5.0, 5.0), 2.0, 0.0, 180.0);
        assert!((edge_edge(&l1, &top) - 5.0).abs() < 1e-12); // arc endpoints (7,5),(3,5)
        let bottom = Edge::dxf_arc(P2::new(5.0, 5.0), 2.0, 180.0, 360.0);
        assert!((edge_edge(&l1, &bottom) - 3.0).abs() < 1e-12);
        // concentric arcs
        let a1 = Edge::dxf_arc(P2::new(0.0, 0.0), 10.0, 0.0, 90.0);
        let a2 = Edge::dxf_arc(P2::new(0.0, 0.0), 12.0, 45.0, 135.0);
        assert!((edge_edge(&a1, &a2) - 2.0).abs() < 1e-12);
        // circles crossing
        let c1 = Edge::dxf_arc(P2::new(0.0, 0.0), 5.0, 0.0, 360.0);
        let c2 = Edge::dxf_arc(P2::new(8.0, 0.0), 5.0, 0.0, 360.0);
        assert_eq!(edge_edge(&c1, &c2), 0.0);
        // separated circles: gap 2
        let c3 = Edge::dxf_arc(P2::new(12.0, 0.0), 5.0, 0.0, 360.0);
        assert!((edge_edge(&c1, &c3) - 2.0).abs() < 1e-12);
        // circle inside circle: gap r_big − r_small − offset
        let c4 = Edge::dxf_arc(P2::new(1.0, 0.0), 2.0, 0.0, 360.0);
        assert!((edge_edge(&c1, &c4) - 2.0).abs() < 1e-12);
    }

    #[test]
    fn contour_distance_with_pruning() {
        let a = Contour::circle(P2::new(0.0, 0.0), 10.0);
        let b = Contour::polygon(&[
            P2::new(15.0, -5.0),
            P2::new(25.0, -5.0),
            P2::new(25.0, 5.0),
            P2::new(15.0, 5.0),
        ]);
        assert!((contour_distance(&a, &b) - 5.0).abs() < 1e-12);
        assert_eq!(edges_distance(&[], &b.edges, 0.0), f64::INFINITY);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(400))]
        /// T1.3: distances match brute force within 1 µm.
        #[test]
        fn edge_distance_matches_brute_force(e1 in edge_strategy(), e2 in edge_strategy()) {
            let d = edge_edge(&e1, &e2);
            let b = brute(&e1, &e2);
            prop_assert!(d <= b + 1e-9, "reported {d} > brute {b}");
            prop_assert!(b - d <= 0.001, "reported {d}, brute {b}");
        }
    }
}
