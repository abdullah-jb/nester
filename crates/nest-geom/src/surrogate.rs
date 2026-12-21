//! Collision surrogates (PLAN §8.2 step 5): convex hull and poles (inscribed circles, polylabel-style).

use crate::int::{Circle, IP, IPoly, IPolyHoles, Location, Um, orient};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// Convex hull (Andrew's monotone chain, exact), CCW without collinear points.
pub fn convex_hull(points: impl IntoIterator<Item = IP>) -> IPoly {
    let mut p: Vec<IP> = points.into_iter().collect();
    p.sort_unstable();
    p.dedup();
    if p.len() < 3 {
        return IPoly::new(p);
    }
    let mut h: Vec<IP> = Vec::with_capacity(p.len() + 1);
    // lower hull
    for &q in &p {
        while h.len() >= 2 && orient(h[h.len() - 2], h[h.len() - 1], q) <= 0 {
            h.pop();
        }
        h.push(q);
    }
    // upper hull
    let lower = h.len() + 1;
    for &q in p.iter().rev().skip(1) {
        while h.len() >= lower && orient(h[h.len() - 2], h[h.len() - 1], q) <= 0 {
            h.pop();
        }
        h.push(q);
    }
    h.pop();
    IPoly::new(h)
}

/// Convex hull of the outer boundaries of shapes.
pub fn hull_of(shapes: &[IPolyHoles]) -> IPoly {
    convex_hull(shapes.iter().flat_map(|s| s.outer.pts.iter().copied()))
}

/// Settings for pole generation.
#[derive(Clone, Copy, Debug)]
pub struct PoleOptions {
    /// Maximum number of poles (PLAN: up to 16).
    pub max_poles: usize,
    /// Stop when the next pole would be smaller than this fraction of the first pole's radius.
    pub min_ratio: f64,
    /// Stop when the next pole radius is below this (µm).
    pub min_radius: Um,
}

impl Default for PoleOptions {
    fn default() -> Self {
        PoleOptions {
            max_poles: 16,
            min_ratio: 0.1,
            min_radius: 50,
        }
    }
}

/// f64 point (µm) for the pole search.
#[derive(Clone, Copy)]
struct F {
    x: f64,
    y: f64,
}

#[cfg(test)]
fn seg_dist(p: F, a: IP, b: IP) -> f64 {
    let (ex, ey) = seg_delta(p, a, b);
    ex.hypot(ey)
}

/// The vector from `p` to the closest point of segment `ab` (its length is [`seg_dist`]).
fn seg_delta(p: F, a: IP, b: IP) -> (f64, f64) {
    let (ax, ay) = (a.x as f64, a.y as f64);
    let (dx, dy) = (b.x as f64 - ax, b.y as f64 - ay);
    let (px, py) = (p.x - ax, p.y - ay);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0.0 {
        0.0
    } else {
        ((px * dx + py * dy) / l2).clamp(0.0, 1.0)
    };
    (px - t * dx, py - t * dy)
}

/// Crossing-number containment for an f64 point in a ring.
fn ring_contains(r: &IPoly, p: F) -> bool {
    let mut inside = false;
    for (a, b) in r.edges() {
        let (ay, by) = (a.y as f64, b.y as f64);
        if (ay > p.y) != (by > p.y) {
            let x = a.x as f64 + (p.y - ay) * (b.x - a.x) as f64 / (by - ay);
            if x > p.x {
                inside = !inside;
            }
        }
    }
    inside
}

/// Signed distance to the material boundary of the shapes (positive inside), limited by existing poles.
fn clearance(shapes: &[IPolyHoles], poles: &[(F, f64)], p: F) -> f64 {
    let mut inside = false;
    let mut d = f64::INFINITY;
    for s in shapes {
        let in_s = ring_contains(&s.outer, p) && !s.holes.iter().any(|h| ring_contains(h, p));
        inside |= in_s;
        for r in std::iter::once(&s.outer).chain(s.holes.iter()) {
            for (a, b) in r.edges() {
                let (ex, ey) = seg_delta(p, a, b);
                // hypot(ex, ey) >= max(|ex|, |ey|) (both exact and rounded), so such an edge cannot
                // lower `d`: skip the costly hypot. Same result as always taking the min.
                if ex.abs() >= d || ey.abs() >= d {
                    continue;
                }
                d = d.min(ex.hypot(ey));
            }
        }
    }
    let mut v = if inside { d } else { -d };
    for &(c, r) in poles {
        let (dx, dy) = (p.x - c.x, p.y - c.y);
        // same bound as above (subtraction is monotone): this pole cannot lower `v`
        if dx.abs() - r >= v || dy.abs() - r >= v {
            continue;
        }
        v = v.min(dx.hypot(dy) - r);
    }
    v
}

#[derive(Clone, Copy)]
struct Cell {
    c: F,
    h: f64,
    d: f64,
    max: f64,
}

impl PartialEq for Cell {
    fn eq(&self, o: &Self) -> bool {
        self.max == o.max
    }
}
impl Eq for Cell {}
impl PartialOrd for Cell {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Cell {
    fn cmp(&self, o: &Self) -> Ordering {
        self.max.total_cmp(&o.max)
    }
}

/// Point of maximum clearance (polylabel): returns `(centre, clearance)`.
fn polylabel(shapes: &[IPolyHoles], poles: &[(F, f64)], precision: f64) -> Option<(F, f64)> {
    let bb = shapes
        .iter()
        .map(|s| s.outer.bbox())
        .reduce(|a, b| a.union(b))?;
    if bb.is_empty() {
        return None;
    }
    let (w, h) = (bb.width() as f64, bb.height() as f64);
    let size = w.min(h);
    if size <= 0.0 {
        return None;
    }
    let half = size / 2.0;
    let eval = |c: F, h: f64| {
        let d = clearance(shapes, poles, c);
        Cell {
            c,
            h,
            d,
            max: d + h * std::f64::consts::SQRT_2,
        }
    };
    let mut q = BinaryHeap::new();
    let mut x = bb.min.x as f64;
    while x < bb.max.x as f64 {
        let mut y = bb.min.y as f64;
        while y < bb.max.y as f64 {
            q.push(eval(
                F {
                    x: x + half,
                    y: y + half,
                },
                half,
            ));
            y += size;
        }
        x += size;
    }
    let mut best = eval(
        F {
            x: (bb.min.x + bb.max.x) as f64 / 2.0,
            y: (bb.min.y + bb.max.y) as f64 / 2.0,
        },
        0.0,
    );
    let mut budget = 200_000usize; // hard cap on evaluations; precision is reached far earlier
    while let Some(cell) = q.pop() {
        if cell.d > best.d {
            best = cell;
        }
        if cell.max - best.d <= precision || budget == 0 {
            continue;
        }
        budget = budget.saturating_sub(4);
        let h2 = cell.h / 2.0;
        for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            q.push(eval(
                F {
                    x: cell.c.x + dx * h2,
                    y: cell.c.y + dy * h2,
                },
                h2,
            ));
        }
    }
    Some((best.c, best.d))
}

/// Up to `max_poles` disjoint inscribed circles, largest first. Each returned circle is strictly inside the
/// material (radius rounded down, minus 1 µm for the rounding of the centre), so a pole overlap between two
/// shapes proves a collision.
pub fn poles(shapes: &[IPolyHoles], opt: PoleOptions) -> Vec<Circle> {
    let mut found: Vec<(F, f64)> = Vec::new();
    let mut out = Vec::new();
    let bb = match shapes
        .iter()
        .map(|s| s.outer.bbox())
        .reduce(|a, b| a.union(b))
    {
        Some(b) if !b.is_empty() => b,
        _ => return out,
    };
    let precision = (bb.width().min(bb.height()) as f64 / 500.0).max(2.0);
    let mut first_r = None;
    while out.len() < opt.max_poles {
        let Some((c, r)) = polylabel(shapes, &found, precision) else {
            break;
        };
        let limit = first_r.map_or(0.0, |f: f64| f * opt.min_ratio);
        if r < opt.min_radius as f64 || r < limit || r <= 2.0 {
            break;
        }
        first_r.get_or_insert(r);
        let ic = IP::new(c.x.round() as Um, c.y.round() as Um);
        let ir = r.floor() as Um - 1;
        // Verify against the exact integer shape: the centre must be inside.
        let inside = shapes.iter().any(|s| s.locate(ic) == Location::Inside);
        if !inside || ir <= 0 {
            break;
        }
        found.push((c, r));
        out.push(Circle { c: ic, r: ir });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn rect(x0: Um, y0: Um, x1: Um, y1: Um) -> IPoly {
        IPoly::new(vec![
            IP::new(x0, y0),
            IP::new(x1, y0),
            IP::new(x1, y1),
            IP::new(x0, y1),
        ])
    }

    #[test]
    fn hull_of_l_shape() {
        let l = IPoly::new(vec![
            IP::new(0, 0),
            IP::new(10, 0),
            IP::new(10, 2),
            IP::new(2, 2),
            IP::new(2, 10),
            IP::new(0, 10),
        ]);
        let h = convex_hull(l.pts.iter().copied());
        assert!(h.is_ccw());
        assert_eq!(h.pts.len(), 5); // (2,2) is not on the hull
        assert!(l.pts.iter().all(|&p| h.contains(p)));
        // collinear points are dropped
        let c = convex_hull([
            IP::new(0, 0),
            IP::new(5, 0),
            IP::new(10, 0),
            IP::new(10, 10),
            IP::new(0, 10),
        ]);
        assert_eq!(c.pts.len(), 4);
    }

    #[test]
    fn square_pole_is_the_incircle() {
        let s = IPolyHoles {
            outer: rect(0, 0, 100_000, 100_000),
            holes: vec![],
        };
        let p = poles(std::slice::from_ref(&s), PoleOptions::default());
        assert!(!p.is_empty());
        assert!((p[0].c.x - 50_000).abs() <= 400 && (p[0].c.y - 50_000).abs() <= 400);
        assert!(p[0].r > 49_500 && p[0].r < 50_000);
        // poles are inside and disjoint
        check_poles(&[s], &p);
    }

    #[test]
    fn long_bar_gets_several_poles() {
        let s = IPolyHoles {
            outer: rect(0, 0, 200_000, 10_000),
            holes: vec![],
        };
        let p = poles(std::slice::from_ref(&s), PoleOptions::default());
        assert!(p.len() >= 8, "{}", p.len());
        check_poles(&[s], &p);
    }

    #[test]
    fn ring_pole_avoids_the_hole() {
        let mut hole = rect(20_000, 20_000, 80_000, 80_000);
        hole.reverse();
        let s = IPolyHoles {
            outer: rect(0, 0, 100_000, 100_000),
            holes: vec![hole],
        };
        let p = poles(std::slice::from_ref(&s), PoleOptions::default());
        assert!(!p.is_empty());
        check_poles(&[s], &p);
    }

    #[test]
    fn degenerate_shapes_give_no_poles() {
        assert!(poles(&[], PoleOptions::default()).is_empty());
        let line = IPolyHoles {
            outer: IPoly::new(vec![IP::new(0, 0), IP::new(100, 0), IP::new(50, 0)]),
            holes: vec![],
        };
        assert!(poles(&[line], PoleOptions::default()).is_empty());
    }

    fn check_poles(shapes: &[IPolyHoles], p: &[Circle]) {
        for (i, a) in p.iter().enumerate() {
            // centre inside, and the whole circle inside: distance to every edge ≥ r
            assert!(shapes.iter().any(|s| s.locate(a.c) == Location::Inside));
            for s in shapes {
                for r in std::iter::once(&s.outer).chain(s.holes.iter()) {
                    for (u, v) in r.edges() {
                        let d = seg_dist(
                            F {
                                x: a.c.x as f64,
                                y: a.c.y as f64,
                            },
                            u,
                            v,
                        );
                        assert!(d >= a.r as f64, "pole {i} crosses an edge: {d} < {}", a.r);
                    }
                }
            }
            for b in &p[..i] {
                let d = ((a.c.x - b.c.x) as f64).hypot((a.c.y - b.c.y) as f64);
                assert!(d + 2.0 >= (a.r + b.r) as f64, "poles overlap");
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]
        #[test]
        fn hull_contains_all_points_and_is_convex(pts in prop::collection::vec((-1000i64..1000, -1000i64..1000), 0..60)) {
            let pts: Vec<IP> = pts.into_iter().map(|(x, y)| IP::new(x, y)).collect();
            let h = convex_hull(pts.iter().copied());
            if h.pts.len() >= 3 {
                prop_assert!(h.is_ccw());
                for (i, &a) in h.pts.iter().enumerate() {
                    let b = h.pts[(i + 1) % h.pts.len()];
                    let c = h.pts[(i + 2) % h.pts.len()];
                    prop_assert!(orient(a, b, c) > 0);
                }
                for &p in &pts {
                    prop_assert!(h.contains(p));
                }
            }
        }
    }
}
