//! Polygon operations on engine geometry (PLAN §8.2 steps 3–4; ADR-002: `i_overlay`, integer mode).
//!
//! `i_overlay` works on `i32` coordinates; with µm that is ±1073 m, far beyond any sheet. Inputs outside
//! that range are reported as [`GeomError::OutOfRange`] instead of being processed.

use crate::int::{IP, IPoly, IPolyHoles, Um};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay::Overlay;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::i_float::int::angle::Angle;
use i_overlay::i_float::int::point::IntPoint;
use i_overlay::mesh::int::arc::ArcOptions;
use i_overlay::mesh::int::outline::offset::IntOutlineOffset;
use i_overlay::mesh::int::style::{IntLineJoin, IntOutlineStyle};

/// Errors of the polygon operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GeomError {
    /// A coordinate (or the result of an offset) is outside the supported range (±2³⁰ µm).
    #[error("coordinate outside the supported range (±1 km)")]
    OutOfRange,
}

/// Largest absolute coordinate accepted (µm); `i_overlay`'s safe range for `i32`.
pub const MAX_COORD: Um = (1 << 30) - 1;

/// Chord error of round joins (µm), PLAN §8.2 step 3.
pub const ROUND_JOIN_ERROR_UM: f64 = 1.0;

type Shape32 = Vec<Vec<IntPoint<i32>>>;

fn to_i32(p: IP) -> Result<IntPoint<i32>, GeomError> {
    if p.x.unsigned_abs() > MAX_COORD.unsigned_abs()
        || p.y.unsigned_abs() > MAX_COORD.unsigned_abs()
    {
        return Err(GeomError::OutOfRange);
    }
    Ok(IntPoint::new(p.x as i32, p.y as i32))
}

fn ring_to_i32(r: &IPoly) -> Result<Vec<IntPoint<i32>>, GeomError> {
    r.pts.iter().map(|&p| to_i32(p)).collect()
}

fn shape_to_i32(s: &IPolyHoles) -> Result<Shape32, GeomError> {
    let mut v = Vec::with_capacity(1 + s.holes.len());
    v.push(ring_to_i32(&s.outer)?);
    for h in &s.holes {
        v.push(ring_to_i32(h)?);
    }
    Ok(v)
}

fn shapes_to_i32(s: &[IPolyHoles]) -> Result<Vec<Shape32>, GeomError> {
    s.iter().map(shape_to_i32).collect()
}

fn from_i32(shapes: Vec<Shape32>) -> Vec<IPolyHoles> {
    shapes
        .into_iter()
        .filter(|s| !s.is_empty())
        .map(|s| {
            let mut rings = s.into_iter().map(|c| {
                IPoly::new(
                    c.into_iter()
                        .map(|p| IP::new(p.x as Um, p.y as Um))
                        .collect(),
                )
            });
            let outer = rings.next().unwrap_or_default();
            IPolyHoles {
                outer,
                holes: rings.collect(),
            }
        })
        .collect()
}

/// Round-join angular step for an offset of `d` µm so that the chord error stays ≤ 1 µm.
fn join_step(d: Um) -> Angle {
    let r = d.unsigned_abs() as f64;
    let step = if r <= ROUND_JOIN_ERROR_UM {
        std::f64::consts::FRAC_PI_4
    } else {
        2.0 * (1.0 - ROUND_JOIN_ERROR_UM / r).acos()
    };
    Angle::from_radians(step).unwrap_or(ArcOptions::MIN_STEP)
}

/// Offsets shapes by `d` µm with round joins (chord error ≤ 1 µm): `d > 0` grows the material (outer
/// boundaries move out, holes shrink), `d < 0` shrinks it. The result is the union of the offset shapes
/// (outer CCW, holes CW). Inputs must follow the same orientation convention.
pub fn offset(shapes: &[IPolyHoles], d: Um) -> Result<Vec<IPolyHoles>, GeomError> {
    let reach = d.unsigned_abs() as Um + 1;
    for s in shapes {
        let b = s.outer.bbox();
        if b.min.x - reach < -MAX_COORD
            || b.min.y - reach < -MAX_COORD
            || b.max.x + reach > MAX_COORD
            || b.max.y + reach > MAX_COORD
        {
            return Err(GeomError::OutOfRange);
        }
    }
    let input = shapes_to_i32(shapes)?;
    let d32 = i32::try_from(d).map_err(|_| GeomError::OutOfRange)?;
    let style = IntOutlineStyle::new(d32).line_join(IntLineJoin::Round(ArcOptions {
        max_step: join_step(d),
        rotation_precision: 32,
    }));
    let out = input.outline(&style).map_err(|_| GeomError::OutOfRange)?;
    Ok(from_i32(out))
}

fn boolean(
    a: &[IPolyHoles],
    b: &[IPolyHoles],
    rule: OverlayRule,
) -> Result<Vec<IPolyHoles>, GeomError> {
    let (sa, sb) = (shapes_to_i32(a)?, shapes_to_i32(b)?);
    let r = Overlay::from_subj_and_clip(&sa, &sb).overlay(rule, FillRule::NonZero);
    Ok(from_i32(r))
}

/// Union of two shape sets.
pub fn union(a: &[IPolyHoles], b: &[IPolyHoles]) -> Result<Vec<IPolyHoles>, GeomError> {
    boolean(a, b, OverlayRule::Union)
}

/// `a` minus `b`.
pub fn difference(a: &[IPolyHoles], b: &[IPolyHoles]) -> Result<Vec<IPolyHoles>, GeomError> {
    boolean(a, b, OverlayRule::Difference)
}

/// Intersection of two shape sets.
pub fn intersection(a: &[IPolyHoles], b: &[IPolyHoles]) -> Result<Vec<IPolyHoles>, GeomError> {
    boolean(a, b, OverlayRule::Intersect)
}

/// Union of one shape set with itself (resolves overlaps and self-intersections, non-zero rule).
pub fn normalize(a: &[IPolyHoles]) -> Result<Vec<IPolyHoles>, GeomError> {
    let sa = shapes_to_i32(a)?;
    let r = Overlay::from_subj(&sa).overlay(OverlayRule::Subject, FillRule::NonZero);
    Ok(from_i32(r))
}

// ------------------------------------------------------------------------------------------------
// Conservative simplification (PLAN §8.2 step 4)
// ------------------------------------------------------------------------------------------------

/// Extra growth after Douglas–Peucker, on top of ε, covering the chord error of the round joins and
/// rounding to µm (so the grown shape keeps a clearance from the input).
pub const SIMPLIFY_MARGIN_UM: Um = 2;

/// Squared distance from `p` to the closed segment `[a, b]` (f64; exact enough for µm work).
fn seg_dist2(p: IP, a: IP, b: IP) -> f64 {
    let (dx, dy) = ((b.x - a.x) as f64, (b.y - a.y) as f64);
    let (px, py) = ((p.x - a.x) as f64, (p.y - a.y) as f64);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0.0 {
        0.0
    } else {
        ((px * dx + py * dy) / l2).clamp(0.0, 1.0)
    };
    let (ex, ey) = (px - t * dx, py - t * dy);
    ex * ex + ey * ey
}

/// Douglas–Peucker on the open chain `pts[i..=j]`; marks kept points.
fn dp(pts: &[IP], i: usize, j: usize, eps2: f64, keep: &mut [bool]) {
    // Iterative to avoid deep recursion on long rings.
    let mut stack = vec![(i, j)];
    while let Some((i, j)) = stack.pop() {
        if j <= i + 1 {
            continue;
        }
        let (mut best, mut best_d) = (i, -1.0);
        for (k, &p) in pts.iter().enumerate().take(j).skip(i + 1) {
            let d = seg_dist2(p, pts[i], pts[j]);
            if d > best_d {
                best_d = d;
                best = k;
            }
        }
        if best_d > eps2 {
            keep[best] = true;
            stack.push((i, best));
            stack.push((best, j));
        }
    }
}

/// Douglas–Peucker simplification of a closed ring: every removed vertex lies within `eps` µm of the
/// simplified ring. Rings with fewer than 4 vertices are returned unchanged.
pub fn douglas_peucker_ring(ring: &IPoly, eps: Um) -> IPoly {
    let n = ring.pts.len();
    if n < 4 || eps <= 0 {
        return ring.clone();
    }
    let pts = &ring.pts;
    // Anchor at vertex 0 and the vertex farthest from it.
    let far = (1..n)
        .max_by_key(|&k| {
            let (dx, dy) = ((pts[k].x - pts[0].x) as i128, (pts[k].y - pts[0].y) as i128);
            dx * dx + dy * dy
        })
        .unwrap_or(n / 2);
    let mut closed: Vec<IP> = pts.clone();
    closed.push(pts[0]);
    let mut keep = vec![false; n + 1];
    keep[0] = true;
    keep[far] = true;
    keep[n] = true;
    let eps2 = (eps as f64) * (eps as f64);
    dp(&closed, 0, far, eps2, &mut keep);
    dp(&closed, far, n, eps2, &mut keep);
    IPoly::new((0..n).filter(|&k| keep[k]).map(|k| pts[k]).collect())
}

/// Conservative simplification: Douglas–Peucker with `eps` µm on every ring, grown by
/// `eps + SIMPLIFY_MARGIN_UM`, then united with the input. The result always contains the input.
pub fn simplify_conservative(shapes: &[IPolyHoles], eps: Um) -> Result<Vec<IPolyHoles>, GeomError> {
    if eps <= 0 {
        return Ok(shapes.to_vec());
    }
    let simplified: Vec<IPolyHoles> = shapes
        .iter()
        .map(|s| IPolyHoles {
            outer: douglas_peucker_ring(&s.outer, eps),
            holes: s
                .holes
                .iter()
                .map(|h| douglas_peucker_ring(h, eps))
                .collect(),
        })
        .collect();
    let grown = offset(&simplified, eps + SIMPLIFY_MARGIN_UM)?;
    // The grown shape normally contains the input with clearance, so the union changes nothing; it only
    // guards against rare Douglas–Peucker self-intersections that would lose coverage.
    union(&grown, shapes)
}

/// Total vertex count of shapes (for statistics and tests).
pub fn vertex_count(shapes: &[IPolyHoles]) -> usize {
    shapes
        .iter()
        .map(|s| s.outer.pts.len() + s.holes.iter().map(|h| h.pts.len()).sum::<usize>())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::int::Location;
    use crate::orig::{Contour, Edge, Island, P2};
    use crate::polygonize::{ARC_TOL_MM, island_to_ipoly};
    use proptest::prelude::*;
    use std::f64::consts::TAU;

    fn locate_any(shapes: &[IPolyHoles], p: IP) -> Location {
        let mut best = Location::Outside;
        for s in shapes {
            match s.locate(p) {
                Location::Inside => return Location::Inside,
                Location::Boundary => best = Location::Boundary,
                Location::Outside => {}
            }
        }
        best
    }

    fn ring_dist(r: &IPoly, p: IP) -> f64 {
        r.edges()
            .map(|(a, b)| seg_dist2(p, a, b))
            .fold(f64::INFINITY, f64::min)
            .sqrt()
    }

    /// Distance from `p` to the material of `s` (0 inside).
    fn dist_to_material(s: &IPolyHoles, p: IP) -> f64 {
        if s.locate(p) != Location::Outside {
            return 0.0;
        }
        std::iter::once(&s.outer)
            .chain(s.holes.iter())
            .map(|r| ring_dist(r, p))
            .fold(f64::INFINITY, f64::min)
    }

    /// Random star-shaped simple polygon (µm), CCW.
    fn star(n: usize, rmin: f64, rmax: f64, seed: u64) -> IPoly {
        let mut s = seed | 1;
        let mut rnd = move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut angles: Vec<f64> = (0..n).map(|_| rnd() * TAU).collect();
        angles.sort_by(f64::total_cmp);
        angles.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        let pts: Vec<IP> = angles
            .iter()
            .map(|&a| {
                let r = rmin + rnd() * (rmax - rmin);
                IP::new((r * a.cos()).round() as Um, (r * a.sin()).round() as Um)
            })
            .collect();
        let mut p = IPoly::new(pts);
        p.pts.dedup();
        p
    }

    fn sample_points(b: crate::int::IRect, n: usize, seed: u64) -> Vec<IP> {
        let mut s = seed | 1;
        let mut rnd = move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 11) as f64 / (1u64 << 53) as f64
        };
        (0..n)
            .map(|_| {
                IP::new(
                    b.min.x + (rnd() * b.width() as f64) as Um,
                    b.min.y + (rnd() * b.height() as f64) as Um,
                )
            })
            .collect()
    }

    fn plate() -> IPolyHoles {
        let mut hole = Contour::circle(P2::new(30.0, 20.0), 8.0);
        hole.reverse();
        let b = 0.4142135623730951; // tan(22.5°): quarter circle
        let isl = Island {
            outer: Contour::new(vec![
                Edge::line(P2::new(0.0, 0.0), P2::new(80.0, 0.0)),
                Edge::from_bulge(P2::new(80.0, 0.0), P2::new(100.0, 20.0), b),
                Edge::line(P2::new(100.0, 20.0), P2::new(100.0, 50.0)),
                Edge::line(P2::new(100.0, 50.0), P2::new(60.0, 50.0)),
                Edge::from_bulge(P2::new(60.0, 50.0), P2::new(40.0, 50.0), -1.0), // half-circle notch
                Edge::line(P2::new(40.0, 50.0), P2::new(0.0, 50.0)),
                Edge::line(P2::new(0.0, 50.0), P2::new(0.0, 0.0)),
            ]),
            holes: vec![hole],
        };
        island_to_ipoly(&isl, ARC_TOL_MM)
    }

    #[test]
    fn offset_square_area_matches_round_corners() {
        let sq = IPolyHoles {
            outer: IPoly::new(vec![
                IP::new(0, 0),
                IP::new(10_000, 0),
                IP::new(10_000, 10_000),
                IP::new(0, 10_000),
            ]),
            holes: vec![],
        };
        let r = offset(std::slice::from_ref(&sq), 1_000).unwrap();
        assert_eq!(r.len(), 1);
        let a = r[0].area2() as f64 / 2.0;
        let exact = 100e6 + 4.0 * 10_000.0 * 1_000.0 + std::f64::consts::PI * 1e6;
        // inscribed round joins: slightly less than exact, by at most chord error × perimeter
        assert!(a <= exact && exact - a < 1.0 * 50_000.0, "{a} vs {exact}");
        // shrinking a 10 mm square by 6 mm empties it
        assert!(
            offset(std::slice::from_ref(&sq), -6_000)
                .unwrap()
                .is_empty()
        );
        let s = offset(&[sq], -1_000).unwrap();
        assert_eq!(s[0].area2(), 2 * 8_000 * 8_000);
    }

    #[test]
    fn offset_grows_outer_and_shrinks_holes() {
        let p = plate();
        let g = offset(std::slice::from_ref(&p), 500).unwrap();
        assert_eq!(g.len(), 1);
        assert!(g[0].outer.is_ccw());
        assert_eq!(g[0].holes.len(), 1);
        assert!(!g[0].holes[0].is_ccw());
        assert!(g[0].holes[0].area2().abs() < p.holes[0].area2().abs());
        assert!(g[0].outer.area2() > p.outer.area2());
    }

    #[test]
    fn out_of_range_is_an_error_not_a_panic() {
        let big = IPolyHoles {
            outer: IPoly::new(vec![
                IP::new(0, 0),
                IP::new(MAX_COORD, 0),
                IP::new(MAX_COORD, 10),
            ]),
            holes: vec![],
        };
        assert_eq!(
            offset(std::slice::from_ref(&big), 10),
            Err(GeomError::OutOfRange)
        );
        let huge = IPolyHoles {
            outer: IPoly::new(vec![IP::new(0, 0), IP::new(i64::MAX, 0), IP::new(0, 5)]),
            holes: vec![],
        };
        assert_eq!(union(&[huge], &[]), Err(GeomError::OutOfRange));
    }

    #[test]
    fn booleans() {
        let sq = |x: Um, y: Um, s: Um| IPolyHoles {
            outer: IPoly::new(vec![
                IP::new(x, y),
                IP::new(x + s, y),
                IP::new(x + s, y + s),
                IP::new(x, y + s),
            ]),
            holes: vec![],
        };
        let (a, b) = (sq(0, 0, 10), sq(5, 5, 10));
        let u = union(std::slice::from_ref(&a), std::slice::from_ref(&b)).unwrap();
        assert_eq!(u.iter().map(IPolyHoles::area2).sum::<i128>(), 2 * 175);
        let i = intersection(std::slice::from_ref(&a), std::slice::from_ref(&b)).unwrap();
        assert_eq!(i.iter().map(IPolyHoles::area2).sum::<i128>(), 2 * 25);
        let d = difference(&[a], &[b]).unwrap();
        assert_eq!(d.iter().map(IPolyHoles::area2).sum::<i128>(), 2 * 75);
    }

    #[test]
    fn simplify_reduces_vertices_and_contains_input() {
        let p = plate();
        let inflated = offset(std::slice::from_ref(&p), 1_005).unwrap();
        let s = simplify_conservative(&inflated, 20).unwrap();
        assert!(
            vertex_count(&s) < vertex_count(&inflated),
            "{} → {}",
            vertex_count(&inflated),
            vertex_count(&s)
        );
        for sh in &inflated {
            for r in std::iter::once(&sh.outer).chain(sh.holes.iter()) {
                for &v in &r.pts {
                    assert_ne!(locate_any(&s, v), Location::Outside);
                }
            }
        }
    }

    #[test]
    fn dp_ring_bounds_deviation() {
        let ring = star(200, 20_000.0, 60_000.0, 42);
        let s = douglas_peucker_ring(&ring, 300);
        assert!(s.pts.len() < ring.pts.len());
        for &v in &ring.pts {
            assert!(ring_dist(&s, v) <= 300.0 + 1e-9);
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        /// T1.3: the inflated shape contains every point within spacing/2 of the original.
        #[test]
        fn inflated_contains_points_within_half_spacing(
            n in 3usize..40,
            rmin in 1_000.0f64..20_000.0,
            extra in 1_000.0f64..60_000.0,
            half_spacing in 0i64..5_000,
            seed in any::<u64>(),
        ) {
            let p = IPolyHoles { outer: star(n, rmin, rmin + extra, seed), holes: vec![] };
            prop_assume!(p.outer.pts.len() >= 3 && !p.outer.is_self_intersecting() && p.outer.is_ccw());
            let d = half_spacing + crate::SAFETY_UM;
            let g = offset(std::slice::from_ref(&p), d).unwrap();
            let bb = p.outer.bbox().grow(half_spacing + 10);
            for q in sample_points(bb, 600, seed ^ 0x55) {
                if dist_to_material(&p, q) <= half_spacing as f64 {
                    prop_assert_ne!(locate_any(&g, q), Location::Outside, "point {:?} within spacing/2 not covered", q);
                }
            }
            // also points exactly at distance spacing/2 straight out from each vertex's edges
            for (a, b) in p.outer.edges() {
                let (dx, dy) = ((b.x - a.x) as f64, (b.y - a.y) as f64);
                let l = dx.hypot(dy);
                if l == 0.0 { continue; }
                let (nx, ny) = (dy / l, -dx / l); // right normal = outside for CCW
                let m = ((a.x + b.x) as f64 / 2.0, (a.y + b.y) as f64 / 2.0);
                let q = IP::new((m.0 + nx * half_spacing as f64).round() as Um, (m.1 + ny * half_spacing as f64).round() as Um);
                if dist_to_material(&p, q) <= half_spacing as f64 {
                    prop_assert_ne!(locate_any(&g, q), Location::Outside);
                }
            }
        }

        /// T1.3: the simplified shape contains the original.
        #[test]
        fn simplified_contains_original(
            n in 3usize..120,
            rmin in 1_000.0f64..20_000.0,
            extra in 100.0f64..60_000.0,
            eps in 1i64..60,
            seed in any::<u64>(),
        ) {
            let p = IPolyHoles { outer: star(n, rmin, rmin + extra, seed), holes: vec![] };
            prop_assume!(p.outer.pts.len() >= 3 && !p.outer.is_self_intersecting() && p.outer.is_ccw());
            let s = simplify_conservative(std::slice::from_ref(&p), eps).unwrap();
            for &v in &p.outer.pts {
                prop_assert_ne!(locate_any(&s, v), Location::Outside);
            }
            for q in sample_points(p.outer.bbox(), 400, seed) {
                if p.locate(q) != Location::Outside {
                    prop_assert_ne!(locate_any(&s, q), Location::Outside);
                }
            }
        }
    }
}
