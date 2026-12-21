//! T1.10: export → re-import with our importer → identical contours within 1 µm (PLAN §10.2), for the whole
//! corpus, in R12 and R2000, as closed polylines and as lines/arcs. The `dxf` crate reads every file too.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use nest_dxf::{
    ContourMode, DxfVersion, FileImport, ImportOptions, PartOut, Placement, SheetOut, WriteOptions,
    import_bytes, write_sheet,
};
use nest_geom::{Contour, Edge, P2};
use std::path::PathBuf;

const TOL: f64 = 0.001; // 1 µm

fn corpus() -> Vec<(String, Vec<u8>)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/dxf/synthetic");
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "dxf"))
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().to_string(),
                std::fs::read(&p).unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}

/// Every cut contour of every instance, in drawing coordinates.
fn contours(fi: &FileImport) -> Vec<Contour> {
    let mut out = Vec::new();
    for p in &fi.parts {
        for t in &p.instances {
            let g = p.geometry.transform(t).unwrap();
            for isl in g.islands {
                out.push(isl.outer);
                out.extend(isl.holes);
            }
        }
    }
    out
}

fn texts(fi: &FileImport) -> Vec<String> {
    let mut v: Vec<String> = fi
        .parts
        .iter()
        .flat_map(|p| {
            // a multi-line text is written as one TEXT per line
            (0..p.instances.len()).flat_map(|_| {
                p.geometry
                    .texts
                    .iter()
                    .flat_map(|t| t.text.lines().map(str::to_string).collect::<Vec<_>>())
            })
        })
        .collect();
    v.sort();
    v
}

fn marks(fi: &FileImport) -> usize {
    fi.parts
        .iter()
        .map(|p| p.geometry.marks.len() * p.instances.len())
        .sum()
}

fn probe_points(c: &Contour) -> Vec<P2> {
    c.edges
        .iter()
        .flat_map(|e: &Edge| {
            [
                e.start(),
                e.point_at(0.25),
                e.point_at(0.5),
                e.point_at(0.75),
            ]
        })
        .collect()
}

fn same(a: &Contour, b: &Contour) -> bool {
    let (ba, bb) = (a.bbox(), b.bbox());
    (ba.min.dist(bb.min) < TOL && ba.max.dist(bb.max) < TOL)
        && (a.area() - b.area()).abs() <= 1e-6 * a.area().max(1.0)
        && probe_points(a).iter().all(|&p| b.distance_to(p) <= TOL)
        && probe_points(b).iter().all(|&p| a.distance_to(p) <= TOL)
}

fn compare(name: &str, a: &FileImport, b: &FileImport) -> Vec<String> {
    let mut fails = Vec::new();
    let ca = contours(a);
    let mut cb = contours(b);
    if ca.len() != cb.len() {
        fails.push(format!("{name}: contours {} != {}", ca.len(), cb.len()));
        return fails;
    }
    for (k, c) in ca.iter().enumerate() {
        match cb.iter().position(|d| same(c, d)) {
            Some(j) => {
                cb.swap_remove(j);
            }
            None => fails.push(format!(
                "{name}: contour {k} not found (bbox {:?})",
                c.bbox()
            )),
        }
    }
    if texts(a) != texts(b) {
        fails.push(format!("{name}: texts {:?} != {:?}", texts(a), texts(b)));
    }
    if marks(a) != marks(b) {
        fails.push(format!("{name}: marks {} != {}", marks(a), marks(b)));
    }
    if a.parts.len() != b.parts.len() {
        fails.push(format!(
            "{name}: parts {} != {}",
            a.parts.len(),
            b.parts.len()
        ));
    }
    fails
}

fn export(fi: &FileImport, opts: &WriteOptions) -> Vec<u8> {
    let parts: Vec<PartOut> = fi
        .parts
        .iter()
        .map(|p| PartOut {
            code: p.name.clone(),
            name: p.name.clone(),
            geometry: p.geometry.clone(),
        })
        .collect();
    let placements = fi
        .parts
        .iter()
        .enumerate()
        .flat_map(|(k, p)| {
            p.instances.iter().map(move |t| Placement {
                part: k,
                transform: *t,
                host: None,
            })
        })
        .collect();
    let sheet = SheetOut {
        width: 3000.0,
        height: 1500.0,
        placements,
    };
    let w = write_sheet(&parts, &sheet, opts);
    w.bytes
}

fn variants() -> Vec<(String, WriteOptions)> {
    let mut v = Vec::new();
    for version in [DxfVersion::R12, DxfVersion::R2000] {
        for contours in [ContourMode::ClosedPolylines, ContourMode::LinesArcs] {
            for blocks in [false, true] {
                v.push((
                    format!("{version:?}/{contours:?}/blocks={blocks}"),
                    WriteOptions {
                        version,
                        contours,
                        parts_as_blocks: blocks,
                        ..Default::default()
                    },
                ));
            }
        }
    }
    v
}

/// Drawings the lines/arcs form can't express unambiguously: contours that touch at a vertex become a
/// junction (IMP007) when written as separate lines.
const LINES_ARCS_EXCEPTIONS: [&str; 1] = ["self_intersecting.dxf"];

#[test]
fn round_trip_whole_corpus() {
    let opts = ImportOptions::all_auto();
    let mut fails = Vec::new();
    let mut checked = 0;
    for (name, data) in corpus() {
        let a = import_bytes(&data, &name, &opts);
        if a.parts.is_empty() {
            continue;
        }
        for (vname, wo) in variants() {
            if wo.contours == ContourMode::LinesArcs
                && LINES_ARCS_EXCEPTIONS.contains(&name.as_str())
            {
                continue;
            }
            let bytes = export(&a, &wo);
            let b = import_bytes(&bytes, &name, &opts);
            let errors: Vec<_> = b
                .issues
                .iter()
                .filter(|i| i.severity == nest_dxf::Severity::Error)
                .map(|i| i.message_en())
                .collect();
            if !errors.is_empty() {
                fails.push(format!("{name} [{vname}]: errors {errors:?}"));
                continue;
            }
            fails.extend(
                compare(&name, &a, &b)
                    .into_iter()
                    .map(|f| format!("[{vname}] {f}")),
            );
            checked += 1;
        }
    }
    assert!(fails.is_empty(), "\n{}", fails.join("\n"));
    assert!(checked > 100, "{checked}");
}

#[test]
fn independent_reader_accepts_every_variant() {
    let opts = ImportOptions::all_auto();
    for (name, data) in corpus() {
        let a = import_bytes(&data, &name, &opts);
        if a.parts.is_empty() {
            continue;
        }
        for (vname, wo) in variants() {
            let bytes = export(&a, &wo);
            let d = dxf::Drawing::load(&mut std::io::Cursor::new(&bytes))
                .unwrap_or_else(|e| panic!("{name} [{vname}]: {e}"));
            let n = d.entities().count();
            assert!(n > 0, "{name} [{vname}]");
        }
    }
}

fn d_part() -> nest_geom::PartGeometry {
    // a "D": line + half circle, with a round hole and a text
    let outer = Contour::new(vec![
        Edge::line(P2::new(0.0, 0.0), P2::new(0.0, 100.0)),
        Edge::from_bulge(P2::new(0.0, 100.0), P2::new(0.0, 0.0), -1.0),
    ]);
    let mut isl = nest_geom::Island {
        outer,
        holes: vec![Contour::circle(P2::new(20.0, 50.0), 10.0)],
    };
    isl.normalize();
    nest_geom::PartGeometry {
        islands: vec![isl],
        marks: vec![],
        texts: vec![nest_geom::TextMark {
            pos: P2::new(5.0, 20.0),
            height: 5.0,
            rot_deg: 0.0,
            text: "D-1".into(),
        }],
    }
}

fn one_part_sheet(t: nest_geom::Affine2) -> (Vec<PartOut>, SheetOut) {
    (
        vec![PartOut {
            code: "D".into(),
            name: "D".into(),
            geometry: d_part(),
        }],
        SheetOut {
            width: 500.0,
            height: 300.0,
            placements: vec![Placement {
                part: 0,
                transform: t,
                host: None,
            }],
        },
    )
}

#[test]
fn mirrored_part_keeps_its_shape_and_readable_text() {
    use nest_geom::Affine2;
    let t = Affine2::translate(300.0, 100.0)
        .then_after(&Affine2::rotate_deg(30.0))
        .then_after(&Affine2::scale(-1.0, 1.0));
    let (parts, sheet) = one_part_sheet(t);
    let expected = d_part().transform(&t).unwrap();
    for version in [DxfVersion::R12, DxfVersion::R2000] {
        for contours in [ContourMode::ClosedPolylines, ContourMode::LinesArcs] {
            let wo = WriteOptions {
                version,
                contours,
                ..Default::default()
            };
            let w = write_sheet(&parts, &sheet, &wo);
            assert!(
                w.warnings
                    .contains(&nest_dxf::WriteWarning::MirroredText { count: 1 })
            );
            let b = import_bytes(&w.bytes, "d.dxf", &ImportOptions::all_auto());
            assert_eq!(b.parts.len(), 1);
            let g = b.parts[0]
                .geometry
                .transform(&b.parts[0].instances[0])
                .unwrap();
            assert!(same(&g.islands[0].outer, &expected.islands[0].outer));
            assert!(same(&g.islands[0].holes[0], &expected.islands[0].holes[0]));
            // text: position mirrored, glyphs not mirrored (a plain TEXT entity)
            let tx = &g.texts[0];
            assert!(tx.pos.dist(expected.texts[0].pos) < TOL);
            assert_eq!(tx.text, "D-1");
        }
    }
}

#[test]
fn origin_corner_rotation_and_sheet_border() {
    use nest_geom::Affine2;
    let (parts, sheet) = one_part_sheet(Affine2::translate(10.0, 20.0));
    let wo = WriteOptions {
        origin: nest_dxf::Corner::TopRight,
        rotate_output: 90,
        sheet_border: true,
        ..Default::default()
    };
    let w = write_sheet(&parts, &sheet, &wo);
    let text = String::from_utf8(w.bytes.clone()).unwrap();
    assert!(text.contains("SHEET"));
    // re-import with SHEET ignored: one entity on SHEET; the part is where we expect it
    let mut io = ImportOptions::all_auto();
    io.layer_rules
        .insert(0, nest_dxf::LayerRule::new("SHEET", nest_dxf::Role::Ignore));
    let b = import_bytes(&w.bytes, "o.dxf", &io);
    let sheet_layer = b.layers.iter().find(|l| l.name == "SHEET").unwrap();
    assert_eq!(sheet_layer.entities, 1);
    assert_eq!(b.parts.len(), 1);
    let g = b.parts[0]
        .geometry
        .transform(&b.parts[0].instances[0])
        .unwrap();
    // rotated 90° (the 500 × 300 sheet becomes 300 × 500), then its top-right corner moved to (0, 0)
    let out = Affine2::translate(-300.0, -500.0)
        .then_after(&Affine2::translate(300.0, 0.0))
        .then_after(&Affine2::rotate_deg(90.0))
        .then_after(&Affine2::translate(10.0, 20.0));
    let expected = d_part().transform(&out).unwrap();
    assert!(same(&g.islands[0].outer, &expected.islands[0].outer));
}

#[test]
fn holes_before_outline_and_guests_before_hosts() {
    use nest_geom::Affine2;
    let (mut parts, _) = one_part_sheet(Affine2::IDENTITY);
    parts.push(PartOut {
        code: "S".into(),
        name: "S".into(),
        geometry: nest_geom::PartGeometry {
            islands: vec![nest_geom::Island {
                outer: Contour::circle(P2::new(0.0, 0.0), 4.0),
                holes: vec![],
            }],
            ..Default::default()
        },
    });
    let sheet = SheetOut {
        width: 500.0,
        height: 300.0,
        placements: vec![
            Placement {
                part: 0,
                transform: Affine2::IDENTITY,
                host: None,
            },
            Placement {
                part: 1,
                transform: Affine2::translate(20.0, 50.0),
                host: Some(0),
            },
        ],
    };
    let wo = WriteOptions {
        contours: ContourMode::LinesArcs,
        text: false,
        ..Default::default()
    };
    let text = String::from_utf8(write_sheet(&parts, &sheet, &wo).bytes).unwrap();
    let ents = &text[text.find("ENTITIES").unwrap()..];
    // guest circle r=4 first, then the host's hole (r=10), then the host's outline (LINE + ARC)
    let r4 = ents.find("\r\n 40\r\n4.0\r\n").unwrap();
    let r10 = ents.find("\r\n 40\r\n10.0\r\n").unwrap();
    let line = ents.find("LINE").unwrap();
    assert!(r4 < r10 && r10 < line, "{r4} {r10} {line}");
}
