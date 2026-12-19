//! T2.5: several sheets, sheet kinds and quantities, material groups, locked placements, identical sheets.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use nest_engine::angles::{Alignment, AngleRequest, AngleSet, RotationMode};
use nest_engine::collide::Margins;
use nest_engine::model::{ItemSpec, NestConfig, SheetSpec};
use nest_engine::problem::{FixedSheet, GroupRequest, Problem, UnplacedReason, construct_all};
use nest_engine::shapes::{PartShapes, ShapeCache};
use nest_engine::validate::{ValidationParams, ValidationPlacement, ValidationSheet, validate};
use nest_geom::{Contour, Island, P2, PartGeometry, Pose};
use std::sync::Arc;

pub fn rect_geom(w: f64, h: f64, hole: Option<f64>) -> PartGeometry {
    let outer = Contour::polygon(&[
        P2::new(-w / 2.0, -h / 2.0),
        P2::new(w / 2.0, -h / 2.0),
        P2::new(w / 2.0, h / 2.0),
        P2::new(-w / 2.0, h / 2.0),
    ]);
    let mut isl = Island {
        outer,
        holes: hole
            .map(|r| vec![Contour::circle(P2::new(0.0, 0.0), r)])
            .unwrap_or_default(),
    };
    isl.normalize();
    PartGeometry {
        islands: vec![isl],
        ..PartGeometry::default()
    }
}

pub fn item(id: u64, g: PartGeometry, qty: u32, mode: RotationMode) -> ItemSpec {
    let shapes = Arc::new(PartShapes::new(id, g));
    let req = AngleRequest {
        mode,
        smart: false,
        ..AngleRequest::default()
    };
    ItemSpec {
        id,
        angles: AngleSet::resolve(&req, Alignment::of(&shapes)),
        shapes,
        qty_min: qty,
        qty_max: qty,
        priority: 0,
    }
}

fn cfg(spacing: i64, margin: i64) -> NestConfig {
    NestConfig {
        margins: Margins {
            spacing,
            edge_margin: margin,
            zone_margin: margin,
        },
        ..NestConfig::default()
    }
}

fn cache() -> Arc<ShapeCache> {
    Arc::new(ShapeCache::new(128 << 20))
}

#[test]
fn identical_sheets_merge_with_repeat_counts() {
    let req = GroupRequest {
        group: 1,
        sheets: vec![SheetSpec::rectangle(10, 1_000_000, 1_000_000)],
        items: vec![item(
            1,
            rect_geom(400.0, 300.0, None),
            40,
            RotationMode::None,
        )],
        fixed: Vec::new(),
        cfg: cfg(0, 0),
    };
    let p = Problem::new(req, cache()).unwrap();
    let layout = p.construct(&p.default_order());
    assert!(layout.unplaced.is_empty());
    let sol = p.solution(&layout);
    // 6 per sheet without rotation: six full sheets (one layout ×6) and one with 4
    assert_eq!(
        sol.sheets.len(),
        2,
        "{:?}",
        sol.sheets.iter().map(|s| s.repeat).collect::<Vec<_>>()
    );
    assert_eq!(sol.sheets[0].repeat, 6);
    assert_eq!(sol.sheets[0].placements.len(), 6);
    assert_eq!(sol.sheets[1].repeat, 1);
    assert_eq!(sol.sheets[1].placements.len(), 4);
    assert_eq!(sol.stats.sheet_count, 7);
    assert_eq!(sol.stats.placed, 40);
    assert!((sol.stats.last_sheet_used_length - sol.sheets[1].used_length).abs() < 1e-9);
    // exactly 42 instances: all seven sheets identical, the last one merged into the first entry
    let req = GroupRequest {
        group: 1,
        sheets: vec![SheetSpec::rectangle(10, 1_000_000, 1_000_000)],
        items: vec![item(
            1,
            rect_geom(400.0, 300.0, None),
            42,
            RotationMode::None,
        )],
        fixed: Vec::new(),
        cfg: cfg(0, 0),
    };
    let p = Problem::new(req, cache()).unwrap();
    let sol = p.solution(&p.construct(&p.default_order()));
    assert_eq!(sol.sheets.len(), 1);
    assert_eq!(sol.sheets[0].repeat, 7);
    assert!(
        (sol.stats.last_sheet_used_length - 800.0).abs() < 0.1,
        "{}",
        sol.stats.last_sheet_used_length
    );
}

#[test]
fn sheet_kinds_open_by_priority_and_respect_quantities() {
    let mut remnant = SheetSpec::rectangle(20, 700_000, 700_000);
    remnant.priority = 1;
    remnant.qty = Some(1);
    let mut standard = SheetSpec::rectangle(21, 1_000_000, 1_000_000);
    standard.qty = Some(2);
    let req = GroupRequest {
        group: 1,
        sheets: vec![standard, remnant],
        items: vec![item(
            1,
            rect_geom(300.0, 300.0, None),
            30,
            RotationMode::Step90,
        )],
        fixed: Vec::new(),
        cfg: cfg(0, 0),
    };
    let p = Problem::new(req, cache()).unwrap();
    let layout = p.construct(&p.default_order());
    let sol = p.solution(&layout);
    // the remnant (4 parts) first, then two standard sheets (9 each): 22 placed, 8 left for lack of sheets
    assert_eq!(sol.sheets[0].spec, 20);
    assert_eq!(sol.stats.sheet_count, 3);
    assert_eq!(sol.stats.placed, 22);
    assert_eq!(sol.unplaced.len(), 1);
    assert_eq!(sol.unplaced[0].count, 8);
    assert_eq!(sol.unplaced[0].reason, UnplacedReason::NoSheetsLeft);
}

#[test]
fn material_groups_are_nested_separately() {
    let g1 = GroupRequest {
        group: 1,
        sheets: vec![SheetSpec::rectangle(100, 1_000_000, 500_000)],
        items: vec![item(
            1,
            rect_geom(200.0, 100.0, None),
            10,
            RotationMode::Step90,
        )],
        fixed: Vec::new(),
        cfg: cfg(2_000, 5_000),
    };
    let g2 = GroupRequest {
        group: 2,
        sheets: vec![SheetSpec::rectangle(200, 2_000_000, 1_000_000)],
        items: vec![
            item(
                7,
                rect_geom(500.0, 400.0, Some(50.0)),
                3,
                RotationMode::Step90,
            ),
            item(8, rect_geom(80.0, 80.0, None), 5, RotationMode::Step90),
        ],
        fixed: Vec::new(),
        cfg: cfg(3_000, 10_000),
    };
    let sol = construct_all(vec![g1, g2], cache()).unwrap();
    assert_eq!(sol.groups.len(), 2);
    assert_eq!(sol.groups[0].group, 1);
    assert_eq!(sol.groups[1].group, 2);
    assert!(sol.groups[0].sheets.iter().all(|s| s.spec == 100));
    assert!(sol.groups[1].sheets.iter().all(|s| s.spec == 200));
    let items0: Vec<u64> = sol.groups[0]
        .sheets
        .iter()
        .flat_map(|s| s.placements.iter().map(|p| p.item))
        .collect();
    assert!(items0.iter().all(|&i| i == 1) && items0.len() == 10);
    assert_eq!(sol.groups[1].stats.placed, 8);
}

#[test]
fn locked_placements_are_kept_and_avoided() {
    let geom = rect_geom(300.0, 200.0, None);
    let locked_pose = Pose::new(500_000, 400_000, 30_000, false);
    let req = GroupRequest {
        group: 1,
        sheets: vec![SheetSpec::rectangle(1, 1_000_000, 800_000)],
        items: vec![item(5, geom.clone(), 8, RotationMode::Step90)],
        fixed: vec![FixedSheet {
            spec: 1,
            placements: vec![(5, locked_pose)],
        }],
        cfg: cfg(2_000, 5_000),
    };
    let p = Problem::new(req, cache()).unwrap();
    assert_eq!(p.required(), vec![7]);
    let layout = p.construct(&p.default_order());
    let sol = p.solution(&layout);
    let first = &sol.sheets[0];
    let locked: Vec<_> = first.placements.iter().filter(|p| p.locked).collect();
    assert_eq!(locked.len(), 1);
    assert_eq!(locked[0].pose, locked_pose);
    assert_eq!(sol.stats.placed, 8);
    // every sheet validates, including the locked part
    for sh in &sol.sheets {
        let mut vs = ValidationSheet::rectangle(1000.0, 800.0);
        vs.placements = sh
            .placements
            .iter()
            .map(|pl| ValidationPlacement {
                item: 0,
                transform: pl.pose.affine(),
                host: None,
            })
            .collect();
        let params = ValidationParams {
            spacing: 2.0,
            edge_margin: 5.0,
            zone_margin: 5.0,
            tol: 0.0,
        };
        let rep = validate(std::slice::from_ref(&geom), &[vs], &[], &params);
        assert!(rep.is_valid(), "{:?}", rep.errors.first());
    }
}

#[test]
fn bad_requests_are_errors_not_panics() {
    let req = GroupRequest {
        group: 1,
        sheets: Vec::new(),
        items: vec![item(1, rect_geom(10.0, 10.0, None), 1, RotationMode::None)],
        fixed: Vec::new(),
        cfg: cfg(0, 0),
    };
    assert!(Problem::new(req.clone(), cache()).is_err());
    let mut req2 = req.clone();
    req2.sheets = vec![SheetSpec::rectangle(1, 100_000, 100_000)];
    req2.fixed = vec![FixedSheet {
        spec: 99,
        placements: Vec::new(),
    }];
    assert!(Problem::new(req2.clone(), cache()).is_err());
    req2.fixed = vec![FixedSheet {
        spec: 1,
        placements: vec![(42, Pose::default())],
    }];
    assert!(Problem::new(req2, cache()).is_err());
}
