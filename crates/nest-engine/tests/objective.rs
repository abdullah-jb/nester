//! T2.6: unplaced reasons, statistics against hand calculations, objective order.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
use common::{item, rect_geom};
use nest_engine::angles::RotationMode;
use nest_engine::collide::Margins;
use nest_engine::model::{NestConfig, SheetSpec};
use nest_engine::problem::{GroupRequest, Problem, UnplacedReason};
use nest_engine::shapes::ShapeCache;
use std::cell::Cell;
use std::f64::consts::PI;
use std::sync::Arc;

fn problem(
    items: Vec<nest_engine::model::ItemSpec>,
    sheet: SheetSpec,
    spacing: i64,
    margin: i64,
) -> Problem {
    let req = GroupRequest {
        group: 1,
        sheets: vec![sheet],
        items,
        fixed: Vec::new(),
        cfg: NestConfig {
            margins: Margins {
                spacing,
                edge_margin: margin,
                zone_margin: margin,
            },
            ..NestConfig::default()
        },
        fillers: Vec::new(),
    };
    Problem::new(req, Arc::new(ShapeCache::new(64 << 20))).unwrap()
}

#[test]
fn too_large_for_any_sheet() {
    let p = problem(
        vec![item(
            1,
            rect_geom(2000.0, 2000.0, None),
            2,
            RotationMode::Step1,
        )],
        SheetSpec::rectangle(1, 1_000_000, 1_000_000),
        0,
        0,
    );
    let sol = p.solution(&p.construct(&p.default_order()));
    assert_eq!(sol.unplaced.len(), 1);
    assert_eq!(sol.unplaced[0].count, 2);
    assert_eq!(sol.unplaced[0].reason, UnplacedReason::TooLargeForAnySheet);
    assert_eq!(sol.stats.sheet_count, 0);
}

#[test]
fn needs_forbidden_rotation_names_an_angle_that_fits() {
    // a 1200 × 100 bar does not fit a 1000 × 1000 sheet upright, but does at about 34°
    let p = problem(
        vec![item(
            1,
            rect_geom(1200.0, 100.0, None),
            1,
            RotationMode::Step90,
        )],
        SheetSpec::rectangle(1, 1_000_000, 1_000_000),
        0,
        0,
    );
    let sol = p.solution(&p.construct(&p.default_order()));
    let UnplacedReason::NeedsForbiddenRotation { angle } = sol.unplaced[0].reason else {
        panic!("{:?}", sol.unplaced)
    };
    assert!((30_000..=45_000).contains(&angle), "{angle}");
    // and it does fit at that angle
    let mut it = item(1, rect_geom(1200.0, 100.0, None), 1, RotationMode::None);
    it.angles.normal = vec![angle];
    let p2 = problem(
        vec![it],
        SheetSpec::rectangle(1, 1_000_000, 1_000_000),
        0,
        0,
    );
    let sol2 = p2.solution(&p2.construct(&p2.default_order()));
    assert!(sol2.unplaced.is_empty());
}

#[test]
fn no_sheets_left_and_search_ended() {
    let mut sheet = SheetSpec::rectangle(1, 1_000_000, 1_000_000);
    sheet.qty = Some(1);
    let p = problem(
        vec![item(
            1,
            rect_geom(450.0, 450.0, None),
            6,
            RotationMode::Step90,
        )],
        sheet.clone(),
        0,
        0,
    );
    let sol = p.solution(&p.construct(&p.default_order()));
    assert_eq!(sol.stats.placed, 4);
    assert_eq!(sol.unplaced[0].count, 2);
    assert_eq!(sol.unplaced[0].reason, UnplacedReason::NoSheetsLeft);
    // stopping after two instances
    let n = Cell::new(0);
    let stop = || {
        n.set(n.get() + 1);
        n.get() > 2
    };
    let sol = p.solution(&p.construct_until(&p.default_order(), &stop));
    assert_eq!(sol.stats.placed, 2);
    assert_eq!(sol.unplaced[0].count, 4);
    assert_eq!(sol.unplaced[0].reason, UnplacedReason::SearchEnded);
}

#[test]
fn stats_equal_hand_calculations() {
    let items = vec![
        item(
            1,
            rect_geom(100.0, 50.0, Some(10.0)),
            4,
            RotationMode::Step90,
        ),
        item(2, rect_geom(200.0, 100.0, None), 2, RotationMode::Step90),
    ];
    let p = problem(items, SheetSpec::rectangle(1, 1_000_000, 500_000), 0, 0);
    let sol = p.solution(&p.construct(&p.default_order()));
    let st = sol.stats;
    let hole = PI * 100.0;
    let net = 4.0 * (5000.0 - hole) + 2.0 * 20_000.0;
    let gross = 4.0 * 5000.0 + 2.0 * 20_000.0;
    let cut = 4.0 * (300.0 + 2.0 * PI * 10.0) + 2.0 * 600.0;
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-6 * b.abs().max(1.0);
    assert_eq!(st.sheet_count, 1);
    assert!(close(st.sheet_area, 500_000.0), "{}", st.sheet_area);
    assert!(
        close(st.net_part_area, net),
        "{} vs {net}",
        st.net_part_area
    );
    assert!(close(st.gross_part_area, gross));
    assert!(close(st.utilization_net, net / 500_000.0));
    assert!(close(st.utilization_gross, gross / 500_000.0));
    assert!(close(st.cut_length, cut), "{} vs {cut}", st.cut_length);
    assert_eq!(st.pierces, 10);
    assert_eq!(st.placed, 6);
}

#[test]
fn used_length_and_remnant() {
    let p = problem(
        vec![item(1, rect_geom(100.0, 50.0, None), 1, RotationMode::None)],
        SheetSpec::rectangle(1, 1_000_000, 500_000),
        4_000,
        10_000,
    );
    let sol = p.solution(&p.construct(&p.default_order()));
    let sh = &sol.sheets[0];
    // the part starts at the edge margin (+ SAFETY, the simplification growth ε + 2 µm and 1 µm):
    // used ≈ 10 + 100 mm
    assert!((sh.used_length - 110.0).abs() < 0.05, "{}", sh.used_length);
    let (l, w) = sh.remnant.unwrap();
    assert!((l - (1000.0 - sh.used_length - 4.0)).abs() < 1e-9 && (w - 500.0).abs() < 1e-9);
    assert!((sol.stats.useful_remnant_area - l * w).abs() < 1e-6);
    assert!((sol.stats.last_sheet_used_length - sh.used_length).abs() < 1e-12);
    // a remnant narrower than the minimum is not useful
    let p = problem(
        vec![item(1, rect_geom(850.0, 50.0, None), 1, RotationMode::None)],
        SheetSpec::rectangle(1, 1_000_000, 500_000),
        0,
        0,
    );
    let sol = p.solution(&p.construct(&p.default_order()));
    assert_eq!(sol.sheets[0].remnant, None);
    assert_eq!(sol.stats.useful_remnant_area, 0.0);
}

#[test]
fn objective_is_lexicographic_and_weights_priority() {
    let mut big = item(1, rect_geom(300.0, 300.0, None), 4, RotationMode::Step90);
    big.priority = 3;
    let small = item(2, rect_geom(100.0, 100.0, None), 4, RotationMode::Step90);
    let p = problem(
        vec![big, small],
        SheetSpec::rectangle(1, 1_000_000, 1_000_000),
        0,
        0,
    );
    let full = p.construct(&p.default_order());
    let c_full = p.cost(&full);
    assert_eq!(c_full.shortfall, 0);
    // dropping one high-priority instance costs 1 + 3, a low-priority one costs 1
    let mut order = p.default_order();
    order.retain(|&i| i != 0);
    order.extend([0, 0, 0]);
    let mut short_big = p.construct(&order);
    short_big.unplaced.push((0, UnplacedReason::SearchEnded));
    let mut short_small = p.construct(&p.default_order());
    short_small.unplaced.push((1, UnplacedReason::SearchEnded));
    assert_eq!(p.cost(&short_big).shortfall, 4);
    assert_eq!(p.cost(&short_small).shortfall, 1);
    assert!(c_full < p.cost(&short_small) && p.cost(&short_small) < p.cost(&short_big));
    // one sheet beats two whatever the last-sheet length
    let mut two = p.construct(&p.default_order());
    let extra = p.empty_sheet(0);
    two.sheets.push(nest_engine::problem::LayoutSheet {
        spec: 0,
        state: extra,
    });
    assert!(p.cost(&two).sheet_cost > c_full.sheet_cost);
    assert!(c_full < p.cost(&two));
}
