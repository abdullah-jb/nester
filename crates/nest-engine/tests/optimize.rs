//! T2.7: improvement loop — reproducible with a seed and an iteration limit, quick to cancel, and better
//! than the constructive layout.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
use common::{item, rect_geom};
use nest_engine::angles::RotationMode;
use nest_engine::collide::Margins;
use nest_engine::model::{ItemSpec, NestConfig, SheetSpec};
use nest_engine::optimize::{CancelToken, Limits, OptConfig, improve};
use nest_engine::problem::{GroupRequest, Problem};
use nest_engine::shapes::ShapeCache;
use nest_geom::{Contour, Island, P2, PartGeometry};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn star(n: usize, r1: f64, r2: f64) -> PartGeometry {
    let pts: Vec<P2> = (0..2 * n)
        .map(|i| {
            let a = std::f64::consts::PI * i as f64 / n as f64;
            let r = if i % 2 == 0 { r1 } else { r2 };
            P2::new(r * a.cos(), r * a.sin())
        })
        .collect();
    let mut isl = Island {
        outer: Contour::polygon(&pts),
        holes: Vec::new(),
    };
    isl.normalize();
    PartGeometry {
        islands: vec![isl],
        ..PartGeometry::default()
    }
}

fn job(scale: u32) -> Vec<ItemSpec> {
    vec![
        item(
            1,
            rect_geom(310.0, 170.0, Some(30.0)),
            4 * scale,
            RotationMode::Step90,
        ),
        item(
            2,
            rect_geom(120.0, 95.0, None),
            6 * scale,
            RotationMode::Step90,
        ),
        item(3, star(5, 90.0, 40.0), 4 * scale, RotationMode::Step10),
        item(
            4,
            rect_geom(450.0, 60.0, None),
            3 * scale,
            RotationMode::Step90,
        ),
        item(5, star(8, 60.0, 45.0), 5 * scale, RotationMode::Step90),
    ]
}

fn problem(scale: u32) -> Problem {
    let req = GroupRequest {
        group: 1,
        sheets: vec![SheetSpec::rectangle(1, 1_000_000, 600_000)],
        items: job(scale),
        fixed: Vec::new(),
        cfg: NestConfig {
            margins: Margins {
                spacing: 3_000,
                edge_margin: 5_000,
                zone_margin: 5_000,
            },
            ..NestConfig::default()
        },
        fillers: Vec::new(),
    };
    Problem::new(req, Arc::new(ShapeCache::new(128 << 20))).unwrap()
}

#[test]
fn iteration_limited_runs_are_identical_whatever_the_thread_count() {
    let p = problem(1);
    let start = p.construct(&p.default_order());
    let run = |threads: usize| {
        let cfg = OptConfig {
            limits: Limits {
                time: None,
                iterations: Some(48),
            },
            workers: 4,
            threads,
            seed: 42,
        };
        let (best, iters) = improve(&p, start.clone(), &cfg, &CancelToken::new(), |_, _| {});
        (p.solution(&best), iters)
    };
    let (a, ia) = run(1);
    let (b, ib) = run(3);
    assert_eq!(ia, 48);
    assert_eq!(ia, ib);
    assert_eq!(a, b);
    // another seed explores differently (same or different result, but it runs)
    let cfg = OptConfig {
        limits: Limits {
            time: None,
            iterations: Some(8),
        },
        workers: 4,
        threads: 2,
        seed: 7,
    };
    let (_, n) = improve(&p, start.clone(), &cfg, &CancelToken::new(), |_, _| {});
    assert_eq!(n, 8);
    // a limit that is not a multiple of the worker count is not overshot
    let cfg = OptConfig {
        limits: Limits {
            time: None,
            iterations: Some(10),
        },
        ..cfg
    };
    let (_, n) = improve(&p, start, &cfg, &CancelToken::new(), |_, _| {});
    assert_eq!(n, 10);
}

#[test]
fn improves_on_the_constructive_layout() {
    let p = problem(2);
    let start = p.construct(&p.default_order());
    let c0 = p.cost(&start);
    let cfg = OptConfig {
        limits: Limits {
            time: None,
            iterations: Some(400),
        },
        workers: 4,
        threads: 4,
        seed: 1,
    };
    let mut epochs = 0;
    let t0 = Instant::now();
    let (best, _) = improve(&p, start, &cfg, &CancelToken::new(), |_, _| epochs += 1);
    let c1 = p.cost(&best);
    let s0 = p.solution(&p.construct(&p.default_order())).stats;
    let s1 = p.solution(&best).stats;
    eprintln!(
        "T2.7: constructive {c0:?} ({} sheets, last {:.1} mm) → improved {c1:?} ({} sheets, last {:.1} mm) in {:.2} s, {epochs} epochs",
        s0.sheet_count,
        s0.last_sheet_used_length,
        s1.sheet_count,
        s1.last_sheet_used_length,
        t0.elapsed().as_secs_f64()
    );
    assert!(c1 < c0);
    assert_eq!(s1.placed, s0.placed);
}

#[test]
fn cancel_returns_the_best_quickly() {
    let p = problem(3);
    let start = p.construct(&p.default_order());
    let c0 = p.cost(&start);
    let cancel = CancelToken::new();
    let cfg = OptConfig {
        limits: Limits {
            time: Some(Duration::from_secs(60)),
            iterations: None,
        },
        workers: 4,
        threads: 4,
        seed: 3,
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let c2 = cancel.clone();
    std::thread::scope(|sc| {
        let (p, cfg, c2) = (&p, &cfg, &c2);
        let h = sc.spawn(move || {
            let r = improve(p, start, cfg, c2, |_, _| {});
            tx.send(Instant::now()).unwrap();
            r
        });
        std::thread::sleep(Duration::from_millis(400));
        let t_cancel = Instant::now();
        cancel.cancel();
        let t_done = rx.recv().unwrap();
        let (best, _) = h.join().unwrap();
        let waited = t_done.duration_since(t_cancel);
        eprintln!(
            "T2.7: cancel answered in {:.1} ms",
            waited.as_secs_f64() * 1000.0
        );
        let bound = if cfg!(debug_assertions) { 1_000 } else { 100 };
        assert!(waited < Duration::from_millis(bound), "{waited:?}");
        assert!(p.cost(&best) <= c0);
    });
}

#[test]
fn run_reports_events_and_finishes() {
    use nest_engine::engine::{EngineEvent, RunOptions, run};
    let req = |group| GroupRequest {
        group,
        sheets: vec![SheetSpec::rectangle(1, 1_000_000, 600_000)],
        items: job(1),
        fixed: Vec::new(),
        cfg: NestConfig::default(),
        fillers: Vec::new(),
    };
    let opts = RunOptions {
        limits: Limits {
            time: None,
            iterations: Some(32),
        },
        workers: 2,
        threads: 2,
        seed: Some(5),
        ..RunOptions::default()
    };
    let events: Vec<EngineEvent> = run(vec![req(1), req(2)], opts, CancelToken::new())
        .iter()
        .collect();
    assert!(matches!(events.first(), Some(EngineEvent::Improved(_))));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, EngineEvent::Progress { .. }))
    );
    let Some(EngineEvent::Finished(sols)) = events.last() else {
        panic!("no Finished event")
    };
    assert_eq!(sols[0].groups.len(), 2);
    assert_eq!(sols[0].seed, 5);
    assert!(sols[0].groups.iter().all(|g| g.unplaced.is_empty()));
    // same seed and limit → same result
    let again: Vec<EngineEvent> = run(vec![req(1), req(2)], opts, CancelToken::new())
        .iter()
        .collect();
    let Some(EngineEvent::Finished(sols2)) = again.last() else {
        panic!("no Finished event")
    };
    assert_eq!(sols[0], sols2[0]);
    // a bad request fails without panicking
    let mut bad = req(3);
    bad.sheets.clear();
    let ev: Vec<EngineEvent> = run(vec![bad], opts, CancelToken::new()).iter().collect();
    assert!(matches!(ev.last(), Some(EngineEvent::Failed(_))));
}
