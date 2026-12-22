//! F1.1: the gap filler (PLAN §9.1.5).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
use common::{item, rect_geom};
use nest_engine::angles::RotationMode;
use nest_engine::collide::Margins;
use nest_engine::filler::{
    Distribution, FillMode, FillOptions, FillerSpec, NothingFilled, fill, remove_filler,
};
use nest_engine::model::{LastSheet, NestConfig, SheetSpec};
use nest_engine::optimize::CancelToken;
use nest_engine::problem::{GroupRequest, Problem};
use nest_engine::shapes::ShapeCache;
use nest_engine::solution::GroupSolution;
use nest_engine::validate::{ValidationParams, ValidationPlacement, ValidationSheet, validate};
use nest_geom::PartGeometry;
use std::sync::Arc;

fn filler(id: u64, w: f64, h: f64, priority: i32) -> FillerSpec {
    let it = item(id, rect_geom(w, h, None), 1, RotationMode::Step90);
    FillerSpec {
        id,
        shapes: it.shapes,
        angles: it.angles,
        priority,
        max_per_sheet: None,
        max_total: None,
    }
}

/// `plates` 300 × 200 mm plates on 1000 × 500 mm sheets.
fn request(plates: u32, fillers: Vec<FillerSpec>) -> GroupRequest {
    GroupRequest {
        group: 1,
        sheets: vec![SheetSpec::rectangle(1, 1_000_000, 500_000)],
        items: vec![item(
            1,
            rect_geom(300.0, 200.0, None),
            plates,
            RotationMode::Step90,
        )],
        fixed: Vec::new(),
        cfg: NestConfig {
            margins: Margins {
                spacing: 2_000,
                edge_margin: 5_000,
                zone_margin: 5_000,
            },
            last_sheet: LastSheet::Fill,
            ..NestConfig::default()
        },
        fillers,
    }
}

fn nested(req: &GroupRequest) -> GroupSolution {
    let cache = Arc::new(ShapeCache::new(64 << 20));
    let p = Problem::new(req.clone(), cache).unwrap();
    let layout = p.construct(&p.default_order());
    p.solution(&layout)
}

fn options(mode: FillMode) -> FillOptions {
    FillOptions {
        mode,
        time_limit: None,
        ..FillOptions::default()
    }
}

fn assert_valid(req: &GroupRequest, g: &GroupSolution) {
    let mut geoms: Vec<PartGeometry> = req
        .items
        .iter()
        .map(|i| i.shapes.geometry.clone())
        .collect();
    geoms.extend(req.fillers.iter().map(|f| f.shapes.geometry.clone()));
    let index = |id: u64, filler: bool| {
        if filler {
            req.items.len() + req.fillers.iter().position(|f| f.id == id).unwrap()
        } else {
            req.items.iter().position(|i| i.id == id).unwrap()
        }
    };
    let params = ValidationParams {
        spacing: 2.0,
        edge_margin: 5.0,
        zone_margin: 5.0,
        tol: 0.0,
    };
    for s in &g.sheets {
        let mut vs = ValidationSheet::rectangle(1000.0, 500.0);
        vs.placements = s
            .placements
            .iter()
            .map(|p| ValidationPlacement {
                item: index(p.item, p.filler),
                transform: p.pose.affine(),
                host: None,
            })
            .collect();
        let rep = validate(&geoms, &[vs], &[], &params);
        assert!(rep.is_valid(), "{:?}", rep.errors.first());
    }
}

fn job_parts(g: &GroupSolution) -> Vec<Vec<(u64, nest_geom::Pose)>> {
    g.sheets
        .iter()
        .map(|s| {
            s.placements
                .iter()
                .filter(|p| !p.filler)
                .map(|p| (p.item, p.pose))
                .collect()
        })
        .collect()
}

fn run(req: &GroupRequest, opts: &FillOptions) -> (GroupSolution, GroupSolution, u64) {
    let before = nested(req);
    let (after, report) = fill(&before, req, opts, &CancelToken::new()).unwrap();
    assert!(!report.stopped_early);
    assert_eq!(report.total(), after.stats.filler_placed);
    assert_valid(req, &after);
    assert_eq!(job_parts(&before), job_parts(&after));
    assert_eq!(before.unplaced, after.unplaced);
    assert_eq!(before.stats.sheet_count, after.stats.sheet_count);
    assert_eq!(before.stats.net_part_area, after.stats.net_part_area);
    (before, after, report.total())
}

#[test]
fn dead_zones_keeps_the_remnant_and_all_free_space_uses_it() {
    let req = request(3, vec![filler(9, 30.0, 30.0, 0)]);
    let (before, dead, n_dead) = run(&req, &options(FillMode::DeadZones));
    assert!(n_dead > 0, "the space beside the plates takes washers");
    assert!(before.sheets[0].remnant.is_some());
    assert_eq!(dead.sheets[0].remnant, before.sheets[0].remnant);
    assert!(dead.sheets[0].used_length <= before.sheets[0].used_length + 0.05);

    let (_, all, n_all) = run(&req, &options(FillMode::AllFreeSpace));
    assert!(n_all > n_dead);
    assert!(all.sheets[0].remnant.is_none());
    assert!(all.stats.utilization_with_filler() > 0.6, "{:?}", all.stats);
}

#[test]
fn fills_an_empty_area_densely() {
    // one plate, the rest of a 1000 × 500 sheet for 30 × 30 squares: at least 80 % of the grid maximum
    let req = request(1, vec![filler(9, 30.0, 30.0, 0)]);
    let (_, all, n) = run(&req, &options(FillMode::AllFreeSpace));
    let free = 990.0 * 490.0 - 302.0 * 202.0;
    let cell = 32.0 * 32.0;
    assert!(n as f64 > 0.8 * free / cell, "{n}");
    assert_valid(&req, &all);
}

#[test]
fn limits_priorities_and_balance() {
    let mut a = filler(8, 40.0, 40.0, 5);
    a.max_total = Some(7);
    let b = filler(9, 20.0, 20.0, 0);
    let req = request(3, vec![b.clone(), a.clone()]);
    let (_, after, _) = run(&req, &options(FillMode::AllFreeSpace));
    let count = |g: &GroupSolution, id| {
        g.sheets[0]
            .placements
            .iter()
            .filter(|p| p.filler && p.item == id)
            .count()
    };
    assert_eq!(count(&after, 8), 7);
    assert!(count(&after, 9) > 0);

    a.max_total = None;
    a.max_per_sheet = Some(3);
    let req = request(3, vec![a.clone()]);
    let (_, after, n) = run(&req, &options(FillMode::AllFreeSpace));
    assert_eq!((n, count(&after, 8)), (3, 3));

    // by priority the first filler takes everything; balanced shares
    let req = request(5, vec![filler(8, 50.0, 50.0, 1), filler(9, 50.0, 50.0, 0)]);
    let (_, p, _) = run(&req, &options(FillMode::AllFreeSpace));
    assert_eq!(count(&p, 9), 0);
    let mut o = options(FillMode::AllFreeSpace);
    o.distribution = Distribution::Balanced;
    let (_, s, _) = run(&req, &o);
    assert!(count(&s, 8).abs_diff(count(&s, 9)) <= 1, "{}", count(&s, 9));
}

#[test]
fn repeated_sheets_share_the_group_limit() {
    let mut f = filler(9, 30.0, 30.0, 0);
    f.max_total = Some(7);
    // 4 plates per sheet: two identical sheets
    let req = request(8, vec![f]);
    let (before, after, n) = run(&req, &options(FillMode::DeadZones));
    if before.sheets[0].repeat == 2 {
        assert_eq!(n, 6, "3 on each copy");
        assert_eq!(
            after.sheets[0]
                .placements
                .iter()
                .filter(|p| p.filler)
                .count(),
            3
        );
    } else {
        assert_eq!(n, 7);
    }
}

#[test]
fn compact_keeps_the_last_sheet_free() {
    let mut req = request(3, vec![filler(9, 30.0, 30.0, 0)]);
    req.cfg.last_sheet = LastSheet::Compact;
    let (before, after, n) = run(&req, &options(FillMode::DeadZones));
    assert_eq!(n, 0);
    assert_eq!(before, after);
}

#[test]
fn deterministic_refill_remove_and_reasons() {
    let req = request(3, vec![filler(9, 25.0, 40.0, 0)]);
    let (before, a, _) = run(&req, &options(FillMode::DeadZones));
    let (_, b, _) = run(&req, &options(FillMode::DeadZones));
    assert_eq!(a, b);
    // filling again adds nothing
    let (again, rep) = fill(&a, &req, &options(FillMode::DeadZones), &CancelToken::new()).unwrap();
    assert_eq!(rep.total(), 0);
    assert_eq!(rep.nothing, Some(NothingFilled::NoGap));
    assert_eq!(again, a);
    assert_eq!(remove_filler(&a, &req, true, None), before);

    let none = request(3, Vec::new());
    let (_, rep) = fill(&before, &none, &FillOptions::default(), &CancelToken::new()).unwrap();
    assert_eq!(rep.nothing, Some(NothingFilled::NoFillers));
    let huge = request(3, vec![filler(9, 2000.0, 40.0, 0)]);
    let (_, rep) = fill(&before, &huge, &FillOptions::default(), &CancelToken::new()).unwrap();
    assert_eq!(rep.nothing, Some(NothingFilled::NoGap));
    let mut f = filler(9, 25.0, 40.0, 0);
    f.max_total = Some(0);
    let (_, rep) = fill(
        &before,
        &request(3, vec![f]),
        &FillOptions::default(),
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(rep.nothing, Some(NothingFilled::LimitsReached));
}

#[test]
fn cancel_stops_early() {
    let req = request(1, vec![filler(9, 5.0, 5.0, 0)]);
    let before = nested(&req);
    let cancel = CancelToken::new();
    cancel.cancel();
    let (after, rep) = fill(&before, &req, &options(FillMode::AllFreeSpace), &cancel).unwrap();
    assert!(rep.stopped_early);
    assert_eq!(after, before);
}
