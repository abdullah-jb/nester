//! T1.12: hand-made violation cases, valid layouts, tolerance (PLAN §10.1).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use nest_engine::validate::{
    ValidationParams, ValidationPlacement, ValidationReport, ValidationSheet, ValidationWarning,
    ViolationKind, validate,
};
use nest_geom::{Affine2, Contour, Edge, Island, P2, PartGeometry};

fn part(outer: Contour, holes: Vec<Contour>) -> PartGeometry {
    let mut isl = Island { outer, holes };
    isl.normalize();
    PartGeometry {
        islands: vec![isl],
        ..Default::default()
    }
}

fn rect(w: f64, h: f64) -> Contour {
    Contour::polygon(&[
        P2::new(0.0, 0.0),
        P2::new(w, 0.0),
        P2::new(w, h),
        P2::new(0.0, h),
    ])
}

fn at(x: f64, y: f64) -> Affine2 {
    Affine2::translate(x, y)
}

fn pl(item: usize, t: Affine2) -> ValidationPlacement {
    ValidationPlacement {
        item,
        transform: t,
        host: None,
    }
}

fn sheet(placements: Vec<ValidationPlacement>) -> ValidationSheet {
    let mut s = ValidationSheet::rectangle(1000.0, 500.0);
    s.placements = placements;
    s
}

fn params(spacing: f64, margin: f64) -> ValidationParams {
    ValidationParams {
        spacing,
        edge_margin: margin,
        zone_margin: 5.0,
        tol: 0.001,
    }
}

fn kinds(r: &ValidationReport) -> Vec<ViolationKind> {
    r.errors.iter().map(|e| e.kind).collect()
}

/// Parts: 0 = 100 × 50 rectangle; 1 = Ø40 disk; 2 = 200 × 200 plate with a Ø120 hole at its centre;
/// 3 = "D" (line + half circle).
fn parts() -> Vec<PartGeometry> {
    vec![
        part(rect(100.0, 50.0), vec![]),
        part(Contour::circle(P2::new(0.0, 0.0), 20.0), vec![]),
        part(
            rect(200.0, 200.0),
            vec![Contour::circle(P2::new(100.0, 100.0), 60.0)],
        ),
        part(
            Contour::new(vec![
                Edge::line(P2::new(0.0, 0.0), P2::new(0.0, 100.0)),
                Edge::from_bulge(P2::new(0.0, 100.0), P2::new(0.0, 0.0), -1.0),
            ]),
            vec![],
        ),
    ]
}

#[test]
fn valid_layout_passes() {
    let s = sheet(vec![
        pl(0, at(10.0, 10.0)),
        pl(0, at(120.0, 10.0)), // gap 10
        pl(1, at(260.0, 40.0)), // disk: gap to rect 2 = 260−20−220 = 20
        pl(2, at(400.0, 10.0)),
        pl(1, at(500.0, 110.0)), // guest in the plate's hole (distance 40)
        pl(3, at(700.0, 10.0)),
    ]);
    let r = validate(&parts(), &[s], &[2, 2, 1, 1], &params(10.0, 10.0));
    assert!(r.is_valid(), "{:?}", r.errors);
    assert!(r.warnings.is_empty());
}

#[test]
fn spacing_and_tolerance() {
    let ps = parts();
    let gap = |g: f64| {
        let s = sheet(vec![pl(0, at(10.0, 10.0)), pl(0, at(110.0 + g, 10.0))]);
        validate(&ps, &[s], &[], &params(10.0, 0.0))
    };
    assert!(gap(10.0).is_valid());
    assert!(gap(9.9995).is_valid(), "within 1 µm tolerance");
    let r = gap(9.998);
    assert_eq!(kinds(&r), vec![ViolationKind::Spacing]);
    let m = r.errors[0].measured.unwrap();
    assert!((m - 9.998).abs() < 1e-9, "{m}");
    assert_eq!(r.errors[0].required, Some(10.0));
    assert_eq!(r.errors[0].placements, vec![0, 1]);
    // arcs: disk next to disk, exact circle-circle distance
    let s = sheet(vec![pl(1, at(100.0, 100.0)), pl(1, at(149.99, 100.0))]);
    let r = validate(&ps, &[s], &[], &params(10.0, 0.0));
    assert_eq!(kinds(&r), vec![ViolationKind::Spacing]);
    assert!((r.errors[0].measured.unwrap() - 9.99).abs() < 1e-9);
}

#[test]
fn overlaps_are_found() {
    let ps = parts();
    // crossing rectangles
    let s = sheet(vec![pl(0, at(10.0, 10.0)), pl(0, at(60.0, 30.0))]);
    assert_eq!(
        kinds(&validate(&ps, &[s], &[], &params(10.0, 0.0))),
        vec![ViolationKind::Overlap]
    );
    // a disk entirely inside a rectangle's material (no boundary contact)
    let s = sheet(vec![pl(0, at(0.0, 0.0)), pl(1, at(50.0, 25.0))]);
    let s = ValidationSheet {
        placements: vec![pl(0, at(100.0, 100.0)), pl(1, at(150.0, 125.0))],
        ..s
    };
    let ps2 = {
        let mut v = parts();
        v[1] = part(Contour::circle(P2::new(0.0, 0.0), 5.0), vec![]);
        v
    };
    assert_eq!(
        kinds(&validate(&ps2, &[s], &[], &params(1.0, 0.0))),
        vec![ViolationKind::Overlap]
    );
}

#[test]
fn zero_spacing_touching_is_fine_crossing_is_not() {
    let ps = parts();
    let s = sheet(vec![pl(0, at(10.0, 10.0)), pl(0, at(110.0, 10.0))]);
    assert!(validate(&ps, &[s], &[], &params(0.0, 0.0)).is_valid());
    let s = sheet(vec![pl(0, at(10.0, 10.0)), pl(0, at(109.9, 10.0))]);
    assert_eq!(
        kinds(&validate(&ps, &[s], &[], &params(0.0, 0.0))),
        vec![ViolationKind::Overlap]
    );
    // overlap below the tolerance is accepted
    let s = sheet(vec![pl(0, at(10.0, 10.0)), pl(0, at(109.9995, 10.0))]);
    assert!(validate(&ps, &[s], &[], &params(0.0, 0.0)).is_valid());
}

#[test]
fn part_in_part() {
    let ps = parts();
    // guest too close to the hole edge: hole r = 60 at (500, 110); disk r = 20 at (500 + 35, 110) → 5 mm
    let mut s = sheet(vec![pl(2, at(400.0, 10.0)), pl(1, at(535.0, 110.0))]);
    s.placements[1].host = Some(0);
    let r = validate(&ps, &[s.clone()], &[], &params(10.0, 0.0));
    assert_eq!(kinds(&r), vec![ViolationKind::Spacing]);
    assert!((r.errors[0].measured.unwrap() - 5.0).abs() < 1e-9);
    // guest that claims a host but sits outside it
    s.placements[1].transform = at(800.0, 300.0);
    let r = validate(&ps, &[s], &[], &params(10.0, 0.0));
    assert_eq!(kinds(&r), vec![ViolationKind::GuestNotInHole]);
}

#[test]
fn sheet_edges_and_margins() {
    let ps = parts();
    let check = |x: f64, y: f64| {
        let s = sheet(vec![pl(0, at(x, y))]);
        kinds(&validate(&ps, &[s], &[], &params(10.0, 10.0)))
    };
    assert!(check(10.0, 10.0).is_empty(), "exactly at the margin");
    assert!(check(9.9995, 10.0).is_empty(), "within tolerance");
    assert_eq!(check(9.0, 10.0), vec![ViolationKind::EdgeMargin]);
    assert_eq!(check(-5.0, 10.0), vec![ViolationKind::OutsideSheet]);
    assert_eq!(check(2000.0, 10.0), vec![ViolationKind::OutsideSheet]);
    assert_eq!(check(950.0, 10.0), vec![ViolationKind::OutsideSheet]);
    // zero margin: touching the edge is fine
    let s = sheet(vec![pl(0, at(0.0, 0.0))]);
    assert!(validate(&ps, &[s], &[], &params(10.0, 0.0)).is_valid());
}

#[test]
fn sheet_with_a_hole_remnant() {
    let ps = parts();
    let mut s = sheet(vec![pl(0, at(300.0, 200.0))]);
    s.outline
        .holes
        .push(rect(50.0, 50.0).transform(&at(320.0, 210.0)).unwrap());
    s.outline.normalize();
    // the sheet's hole lies under the part
    assert_eq!(
        kinds(&validate(&ps, &[s.clone()], &[], &params(0.0, 0.0))),
        vec![ViolationKind::OutsideSheet]
    );
    // part next to the hole, 3 mm away with a 5 mm margin
    s.placements[0].transform = at(300.0, 263.0);
    assert_eq!(
        kinds(&validate(&ps, &[s], &[], &params(0.0, 5.0))),
        vec![ViolationKind::EdgeMargin]
    );
}

#[test]
fn forbidden_zones() {
    let ps = parts();
    let zone = Island {
        outer: rect(100.0, 100.0).transform(&at(500.0, 200.0)).unwrap(),
        holes: vec![],
    };
    let check = |x: f64| {
        let mut s = sheet(vec![pl(1, at(x, 250.0))]);
        s.forbidden.push(zone.clone());
        kinds(&validate(&ps, &[s], &[], &params(0.0, 0.0)))
    };
    assert_eq!(check(550.0), vec![ViolationKind::ForbiddenZone]); // inside
    assert_eq!(check(490.0), vec![ViolationKind::ForbiddenZone]); // crossing
    assert_eq!(check(477.0), vec![ViolationKind::ZoneMargin]); // 3 mm < 5 mm
    assert!(check(475.0).is_empty()); // exactly 5 mm
}

#[test]
fn mirrored_and_rotated_parts() {
    let ps = parts();
    // the D mirrored (bulge to the left) placed 10 mm left of an upright D: flat sides face each other
    let m = at(690.0, 10.0).then_after(&Affine2::scale(-1.0, 1.0));
    let s = sheet(vec![pl(3, m), pl(3, at(700.0, 10.0))]);
    let r = validate(&ps, &[s], &[], &params(10.0, 0.0));
    assert!(r.is_valid(), "{:?}", r.errors);
    let s = sheet(vec![
        pl(3, at(692.0, 10.0).then_after(&Affine2::scale(-1.0, 1.0))),
        pl(3, at(700.0, 10.0)),
    ]);
    assert_eq!(
        kinds(&validate(&ps, &[s], &[], &params(10.0, 0.0))),
        vec![ViolationKind::Spacing]
    );
    // a scaled placement is not accepted
    let s = sheet(vec![pl(0, Affine2::scale(2.0, 2.0))]);
    assert_eq!(
        kinds(&validate(&ps, &[s], &[], &params(10.0, 0.0))),
        vec![ViolationKind::BadPlacement]
    );
}

#[test]
fn quantities_and_repeats() {
    let ps = parts();
    let mut s = sheet(vec![pl(0, at(10.0, 10.0))]);
    s.repeat = 3;
    let r = validate(&ps, &[s], &[4, 0], &params(10.0, 0.0));
    assert!(r.is_valid());
    assert_eq!(
        r.warnings,
        vec![ValidationWarning::QuantityShort {
            item: 0,
            placed: 3,
            required: 4
        }]
    );
}

#[test]
fn twenty_full_sheets_are_fast() {
    // 20 sheets × 200 parts (rectangles with a slot and two round holes), 5 mm apart
    let mut p = part(
        Contour::new(vec![
            Edge::line(P2::new(0.0, 0.0), P2::new(120.0, 0.0)),
            Edge::line(P2::new(120.0, 0.0), P2::new(120.0, 40.0)),
            Edge::from_bulge(
                P2::new(120.0, 40.0),
                P2::new(100.0, 60.0),
                0.414_213_562_373_095,
            ),
            Edge::line(P2::new(100.0, 60.0), P2::new(0.0, 60.0)),
            Edge::line(P2::new(0.0, 60.0), P2::new(0.0, 0.0)),
        ]),
        vec![
            Contour::circle(P2::new(20.0, 30.0), 6.0),
            Contour::circle(P2::new(60.0, 30.0), 6.0),
        ],
    );
    p.islands[0].normalize();
    let ps = vec![p];
    let mut sheets = Vec::new();
    for _ in 0..20 {
        let mut s = ValidationSheet::rectangle(3000.0, 1500.0);
        for i in 0..20 {
            for j in 0..10 {
                s.placements
                    .push(pl(0, at(10.0 + i as f64 * 125.0, 10.0 + j as f64 * 65.0)));
            }
        }
        sheets.push(s);
    }
    let t0 = std::time::Instant::now();
    let r = validate(&ps, &sheets, &[4000], &params(5.0, 10.0));
    let dt = t0.elapsed();
    assert!(r.is_valid(), "{:?}", r.errors.first());
    eprintln!("validated 4000 placements in {dt:?}");
    // < 1 s in release (PLAN §13); debug builds are ~10× slower
    let limit = if cfg!(debug_assertions) { 15.0 } else { 1.0 };
    assert!(dt.as_secs_f64() < limit, "{dt:?}");
}

#[test]
fn twenty_dense_sheets_with_touching_boxes_are_fast() {
    // 96-gons (inscribed r = 30, edge normals every 3.75° so neighbours at 0° and 60° face flat sides) on a hex grid, 65 mm apart: neighbouring boxes overlap, shapes are 5 mm apart
    let n = 96;
    let r = 30.0 / (std::f64::consts::PI / n as f64).cos(); // inscribed radius 30
    let pts: Vec<P2> = (0..n)
        .map(|k| {
            let a = std::f64::consts::TAU * (k as f64 + 0.5) / n as f64;
            P2::new(r * a.cos(), r * a.sin())
        })
        .collect();
    let ps = vec![part(Contour::polygon(&pts), vec![])];
    let mut sheets = Vec::new();
    let mut count = 0;
    for _ in 0..20 {
        let mut s = ValidationSheet::rectangle(3000.0, 1500.0);
        let dy = 65.0 * (3.0f64).sqrt() / 2.0;
        let mut j = 0;
        while 50.0 + j as f64 * dy < 1450.0 {
            let mut i = 0;
            let off = if j % 2 == 1 { 32.5 } else { 0.0 };
            while 50.0 + off + i as f64 * 65.0 < 2950.0 {
                s.placements.push(pl(
                    0,
                    at(50.0 + off + i as f64 * 65.0, 50.0 + j as f64 * dy),
                ));
                i += 1;
                count += 1;
            }
            j += 1;
        }
        sheets.push(s);
    }
    let t0 = std::time::Instant::now();
    let rep = validate(&ps, &sheets, &[], &params(5.0 - 1e-6, 10.0));
    let dt = t0.elapsed();
    assert!(rep.is_valid(), "{:?}", rep.errors.first());
    eprintln!("validated {count} dense placements in {dt:?}");
    let limit = if cfg!(debug_assertions) { 30.0 } else { 1.0 };
    assert!(dt.as_secs_f64() < limit, "{dt:?}");
}

#[test]
fn exported_and_reimported_layout_validates() {
    use nest_dxf::{
        ImportOptions, PartOut, Placement, SheetOut, WriteOptions, import_bytes, write_sheet,
    };
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/dxf/synthetic/arranged_with_border.dxf");
    let data = std::fs::read(path).unwrap();
    let opts = ImportOptions::all_auto();
    let a = import_bytes(&data, "a.dxf", &opts);
    let to_sheet = |fi: &nest_dxf::FileImport| {
        let mut s = ValidationSheet::rectangle(2500.0, 1250.0);
        for (k, p) in fi.parts.iter().enumerate() {
            for t in &p.instances {
                s.placements.push(pl(k, *t));
            }
        }
        s
    };
    let geo = |fi: &nest_dxf::FileImport| {
        fi.parts
            .iter()
            .map(|p| p.geometry.clone())
            .collect::<Vec<_>>()
    };
    let r = validate(&geo(&a), &[to_sheet(&a)], &[], &params(5.0, 5.0));
    assert!(r.is_valid(), "{:?}", r.errors);
    let parts: Vec<PartOut> = a
        .parts
        .iter()
        .map(|p| PartOut {
            code: p.name.clone(),
            name: p.name.clone(),
            geometry: p.geometry.clone(),
        })
        .collect();
    let placements = to_sheet(&a)
        .placements
        .iter()
        .map(|v| Placement {
            part: v.item,
            transform: v.transform,
            host: None,
        })
        .collect();
    let w = write_sheet(
        &parts,
        &SheetOut {
            width: 2500.0,
            height: 1250.0,
            placements,
        },
        &WriteOptions::default(),
    );
    let b = import_bytes(&w.bytes, "b.dxf", &opts);
    let r = validate(&geo(&b), &[to_sheet(&b)], &[], &params(5.0, 5.0));
    assert!(r.is_valid(), "{:?}", r.errors);
    assert_eq!(to_sheet(&b).placements.len(), 12);
}
