//! T2.8: sheet elimination and last-sheet compaction.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
use common::{item, rect_geom};
use nest_engine::angles::RotationMode;
use nest_engine::collide::Margins;
use nest_engine::finish::{eliminate, last_sheet};
use nest_engine::model::{LastSheet, NestConfig, SheetSpec};
use nest_engine::optimize::Rng;
use nest_engine::problem::{GroupRequest, Layout, LayoutSheet, Problem};
use nest_engine::shapes::ShapeCache;
use nest_engine::validate::{ValidationParams, ValidationPlacement, ValidationSheet, validate};
use nest_geom::{IP, PartGeometry, Pose};
use std::sync::Arc;

fn problem(last: LastSheet) -> Problem {
    let req = GroupRequest {
        group: 1,
        sheets: vec![SheetSpec::rectangle(1, 1_000_000, 500_000)],
        items: vec![
            item(1, rect_geom(100.0, 100.0, None), 4, RotationMode::Step90),
            item(
                2,
                rect_geom(300.0, 80.0, Some(20.0)),
                3,
                RotationMode::Step90,
            ),
        ],
        fixed: Vec::new(),
        cfg: NestConfig {
            margins: Margins {
                spacing: 2_000,
                edge_margin: 5_000,
                zone_margin: 5_000,
            },
            last_sheet: last,
            ..NestConfig::default()
        },
        fillers: Vec::new(),
    };
    Problem::new(req, Arc::new(ShapeCache::new(64 << 20))).unwrap()
}

fn assert_valid(p: &Problem, l: &Layout) {
    let geoms: Vec<PartGeometry> = p.items.iter().map(|i| i.shapes.geometry.clone()).collect();
    let params = ValidationParams {
        spacing: 2.0,
        edge_margin: 5.0,
        zone_margin: 5.0,
        tol: 0.0,
    };
    for s in &l.sheets {
        let mut vs = ValidationSheet::rectangle(1000.0, 500.0);
        vs.placements = s
            .state
            .placed
            .iter()
            .map(|q| ValidationPlacement {
                item: q.item,
                transform: Pose::new(q.at.x, q.at.y, i64::from(q.angle), q.mirror).affine(),
                host: None,
            })
            .collect();
        let rep = validate(&geoms, &[vs], &[], &params);
        assert!(rep.is_valid(), "{:?}", rep.errors.first());
    }
}

/// The constructive layout with its last part moved alone onto an extra sheet.
fn with_extra_sheet(p: &Problem) -> Layout {
    let mut l = p.construct(&p.default_order());
    assert_eq!(l.sheets.len(), 1);
    let q = *l.sheets[0].state.placed.last().unwrap();
    l.sheets[0].state.remove(q.key);
    let mut st = p.empty_sheet(0);
    let ch = st.best_pose(&p.poses[q.item]).unwrap();
    st.add(
        q.item,
        Some(ch.pose),
        &p.poses[q.item][ch.pose],
        ch.at,
        false,
    );
    l.sheets.push(LayoutSheet { spec: 0, state: st });
    l
}

#[test]
fn elimination_drops_a_sheet_that_is_not_needed() {
    let p = problem(LastSheet::Compact);
    let l = with_extra_sheet(&p);
    let before = p.cost(&l);
    let out = eliminate(&p, l, &mut Rng::new(1), &|| false);
    assert_eq!(out.sheets.len(), 1);
    assert!(p.cost(&out) < before);
    assert_eq!(out.sheets[0].state.placed.len(), 7);
    assert_valid(&p, &out);
    // nothing to drop: unchanged
    let one = p.construct(&p.default_order());
    let same = eliminate(&p, one.clone(), &mut Rng::new(1), &|| false);
    assert_eq!(same.sheets.len(), 1);
    assert_eq!(same.sheets[0].state.placed, one.sheets[0].state.placed);
}

/// A sheet with the parts spread along x.
fn spread(p: &Problem) -> Layout {
    let mut st = p.empty_sheet(0);
    let order = p.default_order();
    for (k, &it) in order.iter().enumerate() {
        let at = IP::new(
            170_000 + (k as i64 / 3) * 330_000,
            [80_000, 250_000, 420_000][k % 3],
        );
        let pi = 0;
        let ps = &p.poses[it][pi];
        assert!(!st.index.collides(&ps.shape, at, &[]), "setup {k}");
        st.add(it, Some(pi), ps, at, false);
    }
    Layout {
        sheets: vec![LayoutSheet { spec: 0, state: st }],
        unplaced: Vec::new(),
    }
}

#[test]
fn compaction_shortens_the_last_sheet_and_reports_the_remnant() {
    let p = problem(LastSheet::Compact);
    let l = spread(&p);
    let before = p.solution(&l);
    let out = last_sheet(&p, l, &mut Rng::new(3), &|| false);
    let after = p.solution(&out);
    eprintln!(
        "T2.8 compaction: used {:.1} → {:.1} mm, remnant {:?} → {:?}",
        before.sheets[0].used_length,
        after.sheets[0].used_length,
        before.sheets[0].remnant,
        after.sheets[0].remnant
    );
    assert!(after.sheets[0].used_length < before.sheets[0].used_length * 0.7);
    let (r_after, _) = after.sheets[0].remnant.unwrap();
    assert!(before.sheets[0].remnant.is_none_or(|(r, _)| r_after > r));
    assert_eq!(out.sheets[0].state.placed.len(), 7);
    assert_valid(&p, &out);
    // the compacted sheet keeps the full container (later edits can use the whole sheet)
    assert_eq!(
        out.sheets[0].state.index.container().bbox(),
        p.empty_sheet(0).index.container().bbox()
    );
}

#[test]
fn last_sheet_none_keeps_the_layout() {
    let p = problem(LastSheet::None);
    let l = spread(&p);
    let placed = l.sheets[0].state.placed.clone();
    let out = last_sheet(&p, l, &mut Rng::new(3), &|| false);
    assert_eq!(out.sheets[0].state.placed, placed);
}
