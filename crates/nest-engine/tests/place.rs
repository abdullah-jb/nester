//! T2.4: constructive placement on one sheet gives valid, deterministic layouts on the corpus parts.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use nest_dxf::ImportOptions;
use nest_engine::angles::{Alignment, AngleRequest, AngleSet, RotationMode};
use nest_engine::collide::{LayoutIndex, Margins};
use nest_engine::model::{Axis, Corner, ItemSpec, SheetSpec};
use nest_engine::place::{Frame, PoseShape, SheetState, default_order, fill_sheet, pose_shapes};
use nest_engine::shapes::{PartShapes, ShapeCache};
use nest_engine::validate::{ValidationParams, ValidationPlacement, ValidationSheet, validate};
use nest_geom::{Affine2, PartGeometry, Pose, Um};
use std::path::PathBuf;
use std::sync::Arc;

const MARGINS: Margins = Margins {
    spacing: 2_000,
    edge_margin: 5_000,
    zone_margin: 5_000,
};

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/dxf/synthetic")
}

/// Every unique part of the synthetic corpus, centred on its outline centroid, with its quantity (capped).
fn corpus_parts(cap: u32) -> Vec<(PartGeometry, u32, u32)> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(corpus_dir())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "dxf"))
        .collect();
    files.sort();
    let opts = ImportOptions::all_auto();
    let mut out = Vec::new();
    for f in files {
        let data = std::fs::read(&f).unwrap();
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        let fi = nest_dxf::import_bytes(&data, &name, &opts);
        for p in fi.parts {
            let c = p.geometry.centroid();
            let g = p
                .geometry
                .transform(&Affine2::translate(-c.x, -c.y))
                .unwrap();
            if g.islands.is_empty() {
                continue;
            }
            out.push((g, p.quantity.clamp(1, cap), p.symmetry));
        }
    }
    out
}

fn items(parts: &[(PartGeometry, u32, u32)], mode: RotationMode) -> Vec<ItemSpec> {
    parts
        .iter()
        .enumerate()
        .map(|(i, (g, q, sym))| {
            let shapes = Arc::new(PartShapes::new(i as u64, g.clone()));
            let req = AngleRequest {
                mode,
                symmetry: *sym,
                ..AngleRequest::default()
            };
            let angles = AngleSet::resolve(&req, Alignment::of(&shapes));
            ItemSpec {
                id: i as u64,
                shapes,
                qty_min: *q,
                qty_max: *q,
                priority: 0,
                angles,
            }
        })
        .collect()
}

fn layout(
    items: &[ItemSpec],
    sheet: &SheetSpec,
    frame: Frame,
    cache: &ShapeCache,
) -> (SheetState, Vec<usize>, Vec<Vec<PoseShape>>) {
    let poses: Vec<Vec<PoseShape>> = items
        .iter()
        .map(|it| pose_shapes(it, cache, MARGINS.spacing).unwrap())
        .collect();
    let index = LayoutIndex::new(&sheet.outline, &sheet.forbidden, MARGINS, Some(100_000)).unwrap();
    let mut st = SheetState::new(index, frame);
    let left = fill_sheet(&mut st, &poses, &default_order(items));
    (st, left, poses)
}

fn check_valid(items: &[ItemSpec], sheet_w: Um, sheet_h: Um, st: &SheetState) {
    let geoms: Vec<PartGeometry> = items.iter().map(|i| i.shapes.geometry.clone()).collect();
    let mut vs = ValidationSheet::rectangle(sheet_w as f64 / 1000.0, sheet_h as f64 / 1000.0);
    vs.placements = st
        .placed
        .iter()
        .map(|p| ValidationPlacement {
            item: p.item,
            transform: Pose::new(p.at.x, p.at.y, i64::from(p.angle), p.mirror).affine(),
            host: None,
        })
        .collect();
    let params = ValidationParams {
        spacing: MARGINS.spacing as f64 / 1000.0,
        edge_margin: MARGINS.edge_margin as f64 / 1000.0,
        zone_margin: MARGINS.zone_margin as f64 / 1000.0,
        tol: 0.0,
    };
    let rep = validate(&geoms, &[vs], &[], &params);
    assert!(rep.is_valid(), "{:?}", rep.errors.first());
}

fn net_area(items: &[ItemSpec], st: &SheetState) -> f64 {
    st.placed
        .iter()
        .map(|p| items[p.item].shapes.net_area)
        .sum()
}

#[test]
fn corpus_on_one_sheet_is_valid_and_deterministic() {
    let parts = corpus_parts(6);
    assert!(parts.len() >= 20, "{} corpus parts", parts.len());
    let items = items(&parts, RotationMode::Step90);
    let (w, h) = (3_000_000, 1_500_000);
    let sheet = SheetSpec::rectangle(1, w, h);
    let cache = ShapeCache::new(256 << 20);
    let t0 = std::time::Instant::now();
    let (st, left, _) = layout(&items, &sheet, Frame::default(), &cache);
    let dt = t0.elapsed();
    let total: usize = default_order(&items).len();
    eprintln!(
        "T2.4 corpus: {} parts, {} of {} instances on one 3000 × 1500 sheet, used length {:.1} mm, net {:.0} mm², {:.2} s",
        items.len(),
        st.placed.len(),
        total,
        st.used as f64 / 1000.0,
        net_area(&items, &st),
        dt.as_secs_f64()
    );
    assert_eq!(st.placed.len() + left.len(), total);
    assert!(st.placed.len() * 10 >= total * 9, "too few placed");
    check_valid(&items, w, h, &st);
    // same input → same layout
    let cache2 = ShapeCache::new(256 << 20);
    let (st2, left2, _) = layout(&items, &sheet, Frame::default(), &cache2);
    assert_eq!(st.placed, st2.placed);
    assert_eq!(left, left2);
}

#[test]
fn every_corner_and_fill_axis_gives_valid_layouts() {
    let parts = corpus_parts(2);
    let items = items(&parts, RotationMode::Step90);
    let (w, h) = (2_000_000, 1_000_000);
    let mut sheet = SheetSpec::rectangle(1, w, h);
    let cache = ShapeCache::new(256 << 20);
    for corner in [Corner::BottomLeft, Corner::TopRight] {
        for fill in [Axis::X, Axis::Y] {
            let frame = Frame { corner, fill };
            let (st, _, _) = layout(&items, &sheet, frame, &cache);
            assert!(!st.placed.is_empty());
            check_valid(&items, w, h, &st);
            // the first part sits in the start corner
            let c = st.index.container().bbox();
            let p0 = st.placed[0];
            let (s, at) = st.index.get(p0.key).unwrap();
            let bb = s.bbox.offset(at.x, at.y);
            assert!(
                frame.fill_span(&bb, &c).0 <= 1 && frame.cross_span(&bb, &c).0 <= 1,
                "{corner:?} {fill:?}"
            );
        }
    }
    // a forbidden zone is respected
    sheet
        .forbidden
        .push(SheetSpec::rectangle(9, 300_000, 300_000).outline.clone());
    let (st, _, _) = layout(&items, &sheet, Frame::default(), &cache);
    let geoms: Vec<PartGeometry> = items.iter().map(|i| i.shapes.geometry.clone()).collect();
    let mut vs = ValidationSheet::rectangle(w as f64 / 1000.0, h as f64 / 1000.0);
    vs.forbidden.push(nest_geom::Island {
        outer: nest_geom::Contour::polygon(&[
            nest_geom::P2::new(0.0, 0.0),
            nest_geom::P2::new(300.0, 0.0),
            nest_geom::P2::new(300.0, 300.0),
            nest_geom::P2::new(0.0, 300.0),
        ]),
        holes: Vec::new(),
    });
    vs.placements = st
        .placed
        .iter()
        .map(|p| ValidationPlacement {
            item: p.item,
            transform: Pose::new(p.at.x, p.at.y, i64::from(p.angle), p.mirror).affine(),
            host: None,
        })
        .collect();
    let params = ValidationParams {
        spacing: 2.0,
        edge_margin: 5.0,
        zone_margin: 5.0,
        tol: 0.0,
    };
    assert!(validate(&geoms, &[vs], &[], &params).is_valid());
}

#[test]
fn rotation_none_keeps_parts_upright_and_big_parts_do_not_fit() {
    let parts = corpus_parts(1);
    let items = items(&parts, RotationMode::None);
    let cache = ShapeCache::new(64 << 20);
    // a tiny sheet: some parts fit, the largest do not
    let sheet = SheetSpec::rectangle(1, 150_000, 150_000);
    let (st, left, _) = layout(&items, &sheet, Frame::default(), &cache);
    assert!(st.placed.iter().all(|p| p.angle == 0 && !p.mirror));
    assert!(!left.is_empty());
    check_valid(&items, 150_000, 150_000, &st);
}
