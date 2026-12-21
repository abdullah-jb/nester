//! Property tests over the public `nest-geom` API: pose/affine algebra, integer predicates and polygons.
//!
//! These complement the unit tests inside the crate by exercising only what other crates can see.

use nest_geom::int::{IP, IPoly, IRect, Location, orient, segments_intersect};
use nest_geom::pose::norm_mdeg;
use nest_geom::{Affine2, P2, Pose};
use proptest::prelude::*;

const R: i64 = 3_000_000; // ±3 m in µm: covers any real sheet.

fn ip() -> impl Strategy<Value = IP> {
    (-R..R, -R..R).prop_map(|(x, y)| IP { x, y })
}

fn mm() -> impl Strategy<Value = f64> {
    -3000.0f64..3000.0
}

fn pose() -> impl Strategy<Value = Pose> {
    (-R..R, -R..R, -720_000i64..720_000, any::<bool>())
        .prop_map(|(x, y, r, m)| Pose::new(x, y, r, m))
}

fn close(a: P2, b: P2, tol: f64) -> bool {
    (a.x - b.x).abs() <= tol && (a.y - b.y).abs() <= tol
}

/// Axis-aligned rectangle polygon, counter-clockwise.
fn rect_poly(x: i64, y: i64, w: i64, h: i64) -> IPoly {
    IPoly::new(vec![
        IP { x, y },
        IP { x: x + w, y },
        IP { x: x + w, y: y + h },
        IP { x, y: y + h },
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn norm_mdeg_is_in_range_and_idempotent(a in any::<i32>()) {
        let n = norm_mdeg(i64::from(a));
        prop_assert!((0..360_000).contains(&n));
        prop_assert_eq!(norm_mdeg(i64::from(n)), n);
        prop_assert_eq!(norm_mdeg(i64::from(a) + 360_000), n);
    }

    #[test]
    fn pose_angle_is_normalized(p in pose()) {
        prop_assert!((0..360_000).contains(&p.rot));
    }

    #[test]
    fn pose_is_rigid_and_mirror_flips_determinant(p in pose()) {
        let t = p.affine();
        prop_assert!(t.is_similarity(1e-9));
        let (sx, sy) = t.scale_factors();
        prop_assert!((sx - 1.0).abs() < 1e-9 && (sy - 1.0).abs() < 1e-9);
        prop_assert_eq!(t.is_mirror(), p.mirror);
        prop_assert!((t.det().abs() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn pose_preserves_distances(p in pose(), ax in mm(), ay in mm(), bx in mm(), by in mm()) {
        let t = p.affine();
        let (a, b) = (P2 { x: ax, y: ay }, P2 { x: bx, y: by });
        let (ta, tb) = (t.apply(a), t.apply(b));
        let d0 = (a.x - b.x).hypot(a.y - b.y);
        let d1 = (ta.x - tb.x).hypot(ta.y - tb.y);
        prop_assert!((d0 - d1).abs() < 1e-6, "{d0} vs {d1}");
    }

    #[test]
    fn affine_inverse_round_trips(p in pose(), x in mm(), y in mm()) {
        let t = p.affine();
        let inv = t.inverse().expect("rigid transforms are invertible");
        let q = P2 { x, y };
        prop_assert!(close(inv.apply(t.apply(q)), q, 1e-6));
        prop_assert!(close(t.apply(inv.apply(q)), q, 1e-6));
    }

    #[test]
    fn then_after_matches_sequential_apply(p1 in pose(), p2 in pose(), x in mm(), y in mm()) {
        let (a, b) = (p1.affine(), p2.affine());
        let q = P2 { x, y };
        let composed = a.then_after(&b).apply(q);
        let seq = a.apply(b.apply(q));
        prop_assert!(close(composed, seq, 1e-6));
    }

    #[test]
    fn translation_moves_points_exactly(tx in mm(), ty in mm(), x in mm(), y in mm()) {
        let q = Affine2::translate(tx, ty).apply(P2 { x, y });
        let want = P2 { x: x + tx, y: y + ty };
        prop_assert!(close(q, want, 1e-9));
    }

    #[test]
    fn um_mm_round_trip_is_within_half_micrometre(x in mm(), y in mm()) {
        let p = IP::from_mm(x, y);
        let (bx, by) = p.to_mm();
        prop_assert!((bx - x).abs() <= 0.0005 + 1e-9);
        prop_assert!((by - y).abs() <= 0.0005 + 1e-9);
    }

    #[test]
    fn orient_is_antisymmetric(a in ip(), b in ip(), c in ip()) {
        prop_assert_eq!(orient(a, b, c), -orient(a, c, b));
        prop_assert_eq!(orient(a, b, c), orient(b, c, a));
    }

    #[test]
    fn segments_intersect_is_symmetric(a in ip(), b in ip(), c in ip(), d in ip()) {
        let s = segments_intersect(a, b, c, d);
        prop_assert_eq!(s, segments_intersect(c, d, a, b));
        prop_assert_eq!(s, segments_intersect(b, a, d, c));
        // A segment always touches itself.
        prop_assert!(segments_intersect(a, b, a, b));
    }

    #[test]
    fn rect_union_contains_both(a in ip(), b in ip(), c in ip(), d in ip()) {
        let r1 = IRect::of(&[a, b]);
        let r2 = IRect::of(&[c, d]);
        let u = r1.union(r2);
        prop_assert!(u.contains_rect(&r1));
        prop_assert!(u.contains_rect(&r2));
        prop_assert!(u.intersects(&r1) && u.intersects(&r2));
        prop_assert!(u.width() >= r1.width().max(r2.width()));
        prop_assert!(u.height() >= r1.height().max(r2.height()));
    }

    #[test]
    fn rect_grow_contains_original(a in ip(), b in ip(), g in 0i64..100_000) {
        let r = IRect::of(&[a, b]);
        let big = r.grow(g);
        prop_assert!(big.contains_rect(&r));
        prop_assert_eq!(big.width(), r.width() + 2 * g);
    }

    #[test]
    fn poly_translation_and_reverse(
        x in -R..R, y in -R..R, w in 1i64..1_000_000, h in 1i64..1_000_000,
        dx in -R..R, dy in -R..R,
    ) {
        let p = rect_poly(x, y, w, h);
        prop_assert_eq!(p.area2(), 2 * i128::from(w) * i128::from(h));
        prop_assert!(p.is_ccw());
        prop_assert!(!p.is_self_intersecting());

        let t = p.translated(dx, dy);
        prop_assert_eq!(t.area2(), p.area2());
        prop_assert_eq!(t.bbox(), p.bbox().offset(dx, dy));

        let mut r = p.clone();
        r.reverse();
        prop_assert_eq!(r.area2(), -p.area2());
        prop_assert!(!r.is_ccw());
    }

    #[test]
    fn rect_poly_locate_matches_bbox(
        x in -R..R, y in -R..R, w in 2i64..1_000_000, h in 2i64..1_000_000,
        q in ip(),
    ) {
        let p = rect_poly(x, y, w, h);
        let inside = q.x > x && q.x < x + w && q.y > y && q.y < y + h;
        let outside = q.x < x || q.x > x + w || q.y < y || q.y > y + h;
        let loc = p.locate(q);
        if inside {
            prop_assert_eq!(loc, Location::Inside);
        } else if outside {
            prop_assert_eq!(loc, Location::Outside);
        } else {
            prop_assert_eq!(loc, Location::Boundary);
        }
        // The centre is always inside.
        let centre = IP { x: x + w / 2, y: y + h / 2 };
        prop_assert!(p.contains(centre));
    }
}
