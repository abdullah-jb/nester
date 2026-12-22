//! T2.9: coarse-to-fine angles — step 1° costs a bounded multiple of step 90° and finds odd angles.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
use common::{item, rect_geom};
use nest_engine::angles::RotationMode;
use nest_engine::collide::Margins;
use nest_engine::model::{ItemSpec, NestConfig, SheetSpec};
use nest_engine::problem::{GroupRequest, Problem};
use nest_engine::shapes::ShapeCache;
use nest_geom::{Contour, Island, P2, PartGeometry};
use std::sync::Arc;
use std::time::Instant;

fn triangle(w: f64, h: f64) -> PartGeometry {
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

fn job(mode: RotationMode) -> Vec<ItemSpec> {
    vec![
        item(1, rect_geom(400.0, 120.0, Some(25.0)), 6, mode),
        item(2, triangle(300.0, 200.0), 10, mode),
        item(3, rect_geom(150.0, 150.0, None), 6, mode),
        item(4, triangle(160.0, 90.0), 12, mode),
    ]
}

fn problem(items: Vec<ItemSpec>, w: i64, h: i64) -> Problem {
    let req = GroupRequest {
        group: 1,
        sheets: vec![SheetSpec::rectangle(1, w, h)],
        items,
        fixed: Vec::new(),
        cfg: NestConfig {
            margins: Margins {
                spacing: 2_000,
                edge_margin: 5_000,
                zone_margin: 5_000,
            },
            ..NestConfig::default()
        },
        fillers: Vec::new(),
    };
    Problem::new(req, Arc::new(ShapeCache::new(256 << 20))).unwrap()
}

#[test]
fn step1_runtime_and_utilization_against_step90() {
    let mut rows = Vec::new();
    for mode in [
        RotationMode::Step90,
        RotationMode::Step5,
        RotationMode::Step1,
    ] {
        let p = problem(job(mode), 2_000_000, 1_000_000);
        let t0 = Instant::now();
        let l = p.construct(&p.default_order());
        let dt = t0.elapsed().as_secs_f64();
        let sol = p.solution(&l);
        assert!(sol.unplaced.is_empty());
        rows.push((
            mode,
            dt,
            sol.stats.sheet_count,
            sol.stats.last_sheet_used_length,
        ));
    }
    for r in &rows {
        eprintln!(
            "T2.9 {:?}: {:.3} s, {} sheet(s), last {:.1} mm",
            r.0, r.1, r.2, r.3
        );
    }
    let ratio = rows[2].1 / rows[0].1;
    eprintln!("T2.9 step1 / step90 runtime: {ratio:.2}×");
    // target ≤ 3× (recorded in docs/BENCHMARKS.md); the test only guards against a blow-up
    assert!(ratio < 20.0, "{ratio}");
}

#[test]
fn finds_angles_off_the_coarse_grid() {
    // a 1150 × 100 bar fits a 1000 × 1000 sheet only between about 33° and 57°
    let it = item(1, rect_geom(1150.0, 100.0, None), 1, RotationMode::Step1);
    assert_eq!(it.angles.normal.len(), 360);
    let p = problem(vec![it], 1_000_000, 1_000_000);
    let l = p.construct(&p.default_order());
    assert!(l.unplaced.is_empty());
    let a = l.sheets[0].state.placed[0].angle;
    assert!(
        (33_000..=57_000).contains(&a) || (123_000..=147_000).contains(&a),
        "{a}"
    );
}
