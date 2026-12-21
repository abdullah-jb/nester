//! T2.10: pair clustering — high-quantity items nest equal or better as pairs; the feature can be off.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
use common::item;
use nest_engine::angles::RotationMode;
use nest_engine::collide::Margins;
use nest_engine::model::{ItemSpec, NestConfig, SheetSpec};
use nest_engine::problem::{GroupRequest, Problem};
use nest_engine::shapes::ShapeCache;
use nest_engine::solution::GroupSolution;
use nest_engine::validate::{ValidationParams, ValidationPlacement, ValidationSheet, validate};
use nest_geom::{Contour, Island, P2, PartGeometry};
use std::sync::Arc;

fn right_triangle(w: f64, h: f64) -> PartGeometry {
    let mut isl = Island {
        outer: Contour::polygon(&[
            P2::new(-w / 3.0, -h / 3.0),
            P2::new(2.0 * w / 3.0, -h / 3.0),
            P2::new(-w / 3.0, 2.0 * h / 3.0),
        ]),
        holes: Vec::new(),
    };
    isl.normalize();
    PartGeometry {
        islands: vec![isl],
        ..PartGeometry::default()
    }
}

/// An L: 200 × 200 with 100 mm arms, centred on its centroid.
fn ell() -> PartGeometry {
    let (cx, cy) = (250.0 / 3.0, 250.0 / 3.0);
    let pts = [
        (0.0, 0.0),
        (200.0, 0.0),
        (200.0, 100.0),
        (100.0, 100.0),
        (100.0, 200.0),
        (0.0, 200.0),
    ];
    let mut isl = Island {
        outer: Contour::polygon(&pts.map(|(x, y)| P2::new(x - cx, y - cy))),
        holes: Vec::new(),
    };
    isl.normalize();
    PartGeometry {
        islands: vec![isl],
        ..PartGeometry::default()
    }
}

fn problem(items: Vec<ItemSpec>, pairs: Option<u32>) -> Problem {
    problem_on(items, pairs, 1_500_000, 1_000_000)
}

fn problem_on(items: Vec<ItemSpec>, pairs: Option<u32>, w: i64, h: i64) -> Problem {
    let req = GroupRequest {
        group: 1,
        sheets: vec![SheetSpec::rectangle(1, w, h)],
        items,
        fixed: Vec::new(),
        cfg: NestConfig {
            margins: Margins {
                spacing: 3_000,
                edge_margin: 5_000,
                zone_margin: 5_000,
            },
            pair_min_qty: pairs,
            ..NestConfig::default()
        },
        fillers: Vec::new(),
    };
    Problem::new(req, Arc::new(ShapeCache::new(128 << 20))).unwrap()
}

fn check_valid(geom: &PartGeometry, sol: &GroupSolution) {
    let params = ValidationParams {
        spacing: 3.0,
        edge_margin: 5.0,
        zone_margin: 5.0,
        tol: 0.0,
    };
    for sh in &sol.sheets {
        let mut vs = ValidationSheet::rectangle(1500.0, 1000.0);
        vs.placements = sh
            .placements
            .iter()
            .map(|p| ValidationPlacement {
                item: 0,
                transform: p.pose.affine(),
                host: None,
            })
            .collect();
        let rep = validate(std::slice::from_ref(geom), &[vs], &[], &params);
        assert!(rep.is_valid(), "{:?}", rep.errors.first());
    }
}

#[test]
fn pairs_of_ells_nest_equal_or_better() {
    let g = ell();
    let qty = 31;
    let on = problem(
        vec![item(1, g.clone(), qty, RotationMode::Step90)],
        Some(10),
    );
    let off = problem(vec![item(1, g.clone(), qty, RotationMode::Step90)], None);
    // one composite with ⌊31/2⌋ pairs, one single left
    assert_eq!(on.items.len(), 2);
    assert_eq!(on.items[0].qty_min, 1);
    assert_eq!(on.items[1].qty_min, 15);
    assert!(on.members[1].is_some());
    assert_eq!(off.items.len(), 1);
    assert!(off.members.iter().all(Option::is_none));
    let s_on = on.solution(&on.construct(&on.default_order()));
    let s_off = off.solution(&off.construct(&off.default_order()));
    eprintln!(
        "T2.10: pairs on: {} sheets, last {:.1} mm; off: {} sheets, last {:.1} mm",
        s_on.stats.sheet_count,
        s_on.stats.last_sheet_used_length,
        s_off.stats.sheet_count,
        s_off.stats.last_sheet_used_length
    );
    assert_eq!(s_on.stats.placed, u64::from(qty));
    assert!(s_on.unplaced.is_empty());
    let key = |s: &GroupSolution| {
        (
            s.stats.sheet_count,
            (s.stats.last_sheet_used_length * 1000.0) as i64,
        )
    };
    assert!(key(&s_on) <= key(&s_off));
    check_valid(&g, &s_on);
}

#[test]
fn low_quantities_and_shapes_without_gain_stay_single() {
    // below the minimum quantity
    let p = problem(
        vec![item(
            1,
            right_triangle(300.0, 200.0),
            6,
            RotationMode::Step90,
        )],
        Some(10),
    );
    assert_eq!(p.items.len(), 1);
    // convex shapes gain nothing from pairing (a pair hull is at least two hulls)
    let p = problem(
        vec![item(
            1,
            right_triangle(300.0, 200.0),
            40,
            RotationMode::Step90,
        )],
        Some(10),
    );
    assert_eq!(p.items.len(), 1);
    let rect = common::rect_geom(200.0, 100.0, None);
    let p = problem(vec![item(1, rect, 40, RotationMode::Step90)], Some(10));
    assert_eq!(p.items.len(), 1);
    // no rotation allowed: the half-turn partner is not allowed either
    let p = problem(vec![item(1, ell(), 40, RotationMode::None)], Some(10));
    assert_eq!(p.items.len(), 1);
}

#[test]
fn pairs_that_fit_no_sheet_stay_single() {
    // a 250 mm square takes one L (200 mm) but no interlocked pair (about 300 × 200 mm)
    let p = problem_on(
        vec![item(1, ell(), 12, RotationMode::Step90)],
        Some(10),
        250_000,
        250_000,
    );
    assert_eq!(p.items.len(), 1);
    assert!(p.members.iter().all(Option::is_none));
    let sol = p.solution(&p.construct(&p.default_order()));
    assert!(sol.unplaced.is_empty(), "{:?}", sol.unplaced);
    assert_eq!(sol.stats.placed, 12);
}
