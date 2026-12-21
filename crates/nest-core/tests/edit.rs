//! Manual editing (Phase 5): every operation keeps the exact validator happy and never moves a locked part.

#![allow(clippy::unwrap_used)]

use nest_core::commands::PlacementRef;
use nest_core::edit::{EditError, Editor, Renest};
use nest_core::project::{Job, JobItem, NestPlan};
use nest_core::settings::AppSettings;
use nest_engine::collide::Dir;
use nest_engine::engine::nest;
use nest_engine::optimize::{CancelToken, Limits};
use nest_engine::solution::Solution;
use nest_geom::{Contour, IP, Island, P2, PartGeometry};
use std::time::Instant;

fn rect(w: f64, h: f64) -> PartGeometry {
    PartGeometry {
        islands: vec![Island {
            outer: Contour::polygon(&[
                P2::new(0.0, 0.0),
                P2::new(w, 0.0),
                P2::new(w, h),
                P2::new(0.0, h),
            ]),
            holes: Vec::new(),
        }],
        ..PartGeometry::default()
    }
}

fn setup(parts: &[(f64, f64, u32)]) -> (NestPlan, Solution) {
    let s = AppSettings::default();
    let mut job = Job::new(&s);
    for (i, &(w, h, q)) in parts.iter().enumerate() {
        let uid = job.next_uid();
        job.items
            .push(JobItem::new(uid, &format!("p{i}"), "f.dxf", &rect(w, h), q, 2, true).unwrap());
    }
    let mut plan = job.plan(&s);
    plan.opts.seed = Some(1);
    plan.opts.threads = 2;
    plan.opts.limits = Limits {
        time: None,
        iterations: Some(20),
    };
    let sol = run(&plan, plan.requests());
    (plan, sol)
}

fn run(plan: &NestPlan, req: Vec<nest_engine::problem::GroupRequest>) -> Solution {
    let (tx, _rx) = std::sync::mpsc::channel();
    nest(req, plan.opts, &CancelToken::new(), &tx).unwrap()
}

/// No geometric errors (shortfall is a warning).
fn assert_valid(plan: &NestPlan, sol: &Solution) {
    for r in plan.validate(sol) {
        assert!(r.errors.is_empty(), "{:?}", r.errors);
    }
}

fn at(sheet: usize, index: usize) -> PlacementRef {
    PlacementRef {
        group: 0,
        sheet,
        index,
    }
}

fn count(sol: &Solution) -> (u32, u32) {
    let g = &sol.groups[0];
    (
        g.sheets
            .iter()
            .map(|s| s.repeat * s.placements.len() as u32)
            .sum(),
        g.unplaced.iter().map(|u| u.count).sum(),
    )
}

#[test]
fn remove_add_push_and_compact_stay_valid() {
    let (plan, sol) = setup(&[(400.0, 300.0, 6), (200.0, 100.0, 8)]);
    let ed = Editor::new(&plan);
    let index = ed.index(&sol, 0, 0).unwrap();
    assert!(index.all_collisions().is_empty());

    let gone = ed.remove(&sol, &[at(0, 0)]).unwrap();
    assert_eq!(count(&gone), (13, 1));
    assert_valid(&plan, &gone);

    let item = gone.groups[0].unplaced[0].item;
    let back = ed
        .add(&gone, 0, 0, item, IP::new(2_800_000, 1_300_000))
        .unwrap();
    assert_eq!(count(&back), (14, 0));
    assert_valid(&plan, &back);

    // the added part sits far from the others: pushing it left ends at spacing distance
    let last = at(0, back.groups[0].sheets[0].placements.len() - 1);
    let pushed = ed.push(&back, &[last], Dir::Left).unwrap();
    assert_valid(&plan, &pushed);
    let p = pushed.groups[0].sheets[0].placements[last.index].pose;
    assert!(p.x < back.groups[0].sheets[0].placements[last.index].pose.x);
    assert_eq!(ed.push(&pushed, &[last], Dir::Left), Err(EditError::NoRoom));

    match ed.compact(&back, 0, 0) {
        Ok(c) => assert_valid(&plan, &c),
        Err(e) => assert_eq!(e, EditError::NoRoom),
    }
}

#[test]
fn drag_snaps_and_magnetic_drop_finds_a_free_place() {
    let (plan, sol) = setup(&[(300.0, 200.0, 4)]);
    let ed = Editor::new(&plan);
    let a = sol.groups[0].sheets[0].placements[0].pose;
    let b = sol.groups[0].sheets[0].placements[1].pose;
    // dropping part 0 exactly on part 1
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let index = ed.index(&sol, 0, 0).unwrap();
    assert_eq!(index.collisions(&[0], dx, dy), vec![0]);
    assert_eq!(
        ed.drop_at(&sol, &[at(0, 0)], (dx, dy), false, 500_000),
        Err(EditError::NoRoom)
    );
    let dropped = ed
        .drop_at(&sol, &[at(0, 0)], (dx, dy), true, 500_000)
        .unwrap();
    assert_valid(&plan, &dropped);

    // alone near the far corner, a drag within the snap distance lands on the margin
    let p = dropped.groups[0].sheets[0].placements[0].pose;
    let index = ed.index(&dropped, 0, 0).unwrap();
    let free = ed
        .translate(&dropped, &[at(0, 0)], 2_600_000 - p.x, 1_000_000 - p.y)
        .unwrap();
    assert!(
        index
            .collisions(&[0], 2_600_000 - p.x, 1_000_000 - p.y)
            .is_empty()
    );
    let near = ed.push(&free, &[at(0, 0)], Dir::Right).unwrap();
    let edge = near.groups[0].sheets[0].placements[0].pose.x;
    let index = ed.index(&free, 0, 0).unwrap();
    let cur = free.groups[0].sheets[0].placements[0].pose.x;
    let (sx, _) = index.snap(&[0], edge - cur - 3_000, 0, 5_000);
    assert_eq!(cur + sx, edge);
}

#[test]
fn rotation_follows_the_rules() {
    let (plan, sol) = setup(&[(300.0, 100.0, 1)]);
    let ed = Editor::new(&plan);
    let before = sol.groups[0].sheets[0].placements[0].pose.rot;
    let r = ed.rotate(&sol, &[at(0, 0)], 90_000, true, false).unwrap();
    let after = r.groups[0].sheets[0].placements[0].pose.rot;
    assert_ne!(before, after);
    // a rectangle turned half way round looks the same, so it is always allowed
    let half = ed.rotate(&sol, &[at(0, 0)], 180_000, true, true).unwrap();
    assert_eq!(
        half.groups[0].sheets[0].placements[0].pose.rot,
        (before + 180_000) % 360_000
    );
    // 37° is not one of the allowed angles
    assert_eq!(
        ed.rotate(&sol, &[at(0, 0)], 37_000, true, true),
        Err(EditError::NotAllowed)
    );
    let free = ed.rotate(&sol, &[at(0, 0)], 37_000, false, true).unwrap();
    assert_eq!(
        free.groups[0].sheets[0].placements[0].pose.rot,
        (before + 37_000) % 360_000
    );
}

#[test]
fn a_repeated_sheet_is_split_before_editing() {
    let (plan, sol) = setup(&[(1400.0, 1400.0, 6)]);
    let s = &sol.groups[0].sheets;
    assert!(s[0].repeat > 1, "{s:?}");
    let repeat = s[0].repeat;
    let ed = Editor::new(&plan);
    let out = ed.remove(&sol, &[at(0, 0)]).unwrap();
    assert_eq!(out.groups[0].sheets[0].repeat, 1);
    assert_eq!(out.groups[0].sheets[1].repeat, repeat - 1);
    assert_eq!(count(&out), (5, 1));
    assert_eq!(
        out.groups[0].stats.sheet_count,
        sol.groups[0].stats.sheet_count
    );
    assert_valid(&plan, &out);
}

#[test]
fn moving_between_sheets_and_swapping() {
    let (plan, sol) = setup(&[(1400.0, 1400.0, 3), (200.0, 100.0, 4)]);
    let ed = Editor::new(&plan);
    let with_new = ed.add_sheet(&sol, 0).unwrap();
    let last = with_new.groups[0].sheets.len() - 1;
    let moved = ed.move_to_sheet(&with_new, &[at(0, 0)], 0, last).unwrap();
    assert_eq!(count(&moved), count(&sol));
    assert_valid(&plan, &moved);

    let sh = &sol.groups[0].sheets[0];
    let big = sh.placements.iter().position(|p| p.item == 0).unwrap();
    let small = sh.placements.iter().position(|p| p.item == 1).unwrap();
    match ed.swap(&sol, at(0, big), at(0, small)) {
        Ok(s) => assert_valid(&plan, &s),
        Err(e) => assert_eq!(e, EditError::NoRoom),
    }
}

#[test]
fn locked_parts_never_move_on_edit_or_renest() {
    let (plan, sol) = setup(&[(400.0, 300.0, 5), (150.0, 150.0, 10)]);
    let ed = Editor::new(&plan);
    let moved = ed.translate(&sol, &[at(0, 2)], 1_000, 0).unwrap();
    let locked = ed.set_locked(&moved, &[at(0, 2)], true).unwrap();
    let kept = locked.groups[0].sheets[0].placements[2].clone();
    assert_eq!(
        ed.translate(&locked, &[at(0, 2)], 5_000, 0),
        Err(EditError::Locked)
    );
    for what in [
        Renest::Unlocked,
        Renest::Selection(vec![at(0, 0), at(0, 2)]),
    ] {
        let req = ed.renest_requests(&locked, &what).unwrap();
        let again = ed.merge_renest(&locked, run(&plan, req));
        assert_eq!(count(&again), (15, 0));
        let all: Vec<_> = again.groups[0]
            .sheets
            .iter()
            .flat_map(|s| &s.placements)
            .collect();
        assert_eq!(all.iter().filter(|p| p.locked).count(), 1);
        assert!(
            all.iter()
                .any(|p| p.locked && p.pose == kept.pose && p.item == kept.item)
        );
    }
}

#[test]
fn measuring_snaps_to_corners_and_reports_the_gap() {
    let (plan, sol) = setup(&[(300.0, 200.0, 2)]);
    let ed = Editor::new(&plan);
    let sheet = &sol.groups[0].sheets[0];
    let p = ed.measure_snap(sheet, P2::new(6.0, 6.0), 10.0);
    assert!(p.dist(P2::new(5.0, 5.0)) < 0.1, "{p:?}");
    let far = P2::new(2_900.0, 1_400.0);
    assert_eq!(ed.measure_snap(sheet, far, 10.0), far);
    let gap = ed.gap(&sol, at(0, 0), at(0, 1)).unwrap();
    assert!((2.0..2.5).contains(&gap), "{gap}");
}

/// T5.3: live feedback stays within a frame with 500 parts on one sheet.
#[test]
fn drag_feedback_is_fast_with_500_parts() {
    let (plan, sol) = setup(&[(100.0, 50.0, 500)]);
    let ed = Editor::new(&plan);
    assert!(sol.groups[0].sheets[0].placements.len() >= 400);
    let index = ed.index(&sol, 0, 0).unwrap();
    let t = Instant::now();
    for k in 0..100 {
        let (dx, dy) = index.snap(&[0], k * 700, k * 300, 5_000);
        index.collisions(&[0], dx, dy);
    }
    let per_frame = t.elapsed().as_secs_f64() * 10.0;
    // debug builds are several times slower than the release app
    let limit = if cfg!(debug_assertions) { 160.0 } else { 16.0 };
    assert!(per_frame < limit, "{per_frame} ms");
}
