//! T1.4: the reader on the synthetic corpus (stages 1–4).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use nest_dxf::{Geom, ImportOptions, IssueCode, Location, Role, read};
use nest_geom::orig::BBox;
use std::path::PathBuf;

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/dxf/synthetic")
}

fn load(name: &str) -> Vec<u8> {
    std::fs::read(corpus_dir().join(format!("{name}.dxf"))).unwrap()
}

fn flat(name: &str) -> nest_dxf::Flat {
    read(&load(name), &ImportOptions::default())
}

fn cut_bbox(f: &nest_dxf::Flat) -> BBox {
    let mut b = BBox::EMPTY;
    for it in &f.items {
        if let (Role::Cut, Geom::Path { edges, .. }) = (it.role, &it.geom) {
            for e in edges {
                b = b.union(e.bbox());
            }
        }
    }
    b
}

fn codes(f: &nest_dxf::Flat) -> Vec<IssueCode> {
    f.issues.iter().map(|i| i.code).collect()
}

fn texts(f: &nest_dxf::Flat) -> Vec<String> {
    f.items
        .iter()
        .filter_map(|i| match &i.geom {
            Geom::Text(t) => Some(t.text.clone()),
            _ => None,
        })
        .collect()
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn whole_corpus_parses() {
    let mut n = 0;
    for entry in std::fs::read_dir(corpus_dir()).unwrap() {
        let p = entry.unwrap().path();
        if p.extension().and_then(|e| e.to_str()) != Some("dxf") {
            continue;
        }
        n += 1;
        let name = p.file_stem().unwrap().to_str().unwrap().to_string();
        let f = read(&std::fs::read(&p).unwrap(), &ImportOptions::default());
        if name == "garbage" {
            assert!(f.failed, "{name}");
        } else {
            assert!(!f.failed, "{name}: {:?}", f.issues);
            assert!(!codes(&f).contains(&IssueCode::Imp018), "{name}");
        }
        // every path is continuous
        for it in &f.items {
            if let Geom::Path { edges, closed } = &it.geom {
                for w in edges.windows(2) {
                    assert!(
                        w[0].end().dist(w[1].start()) < 1e-6,
                        "{name}: discontinuous path"
                    );
                }
                if *closed && edges.len() > 1 {
                    let (a, b) = (edges[0].start(), edges[edges.len() - 1].end());
                    assert!(a.dist(b) < 1e-6, "{name}: open closed path");
                }
            }
        }
    }
    assert_eq!(n, 36);
}

#[test]
fn garbage_reports_line_number() {
    let f = flat("garbage");
    assert_eq!(f.issues.len(), 1);
    assert_eq!(f.issues[0].code, IssueCode::Imp018);
    assert_eq!(
        f.issues[0].location,
        Some(Location::Source {
            at: 8,
            byte_offset: false
        })
    );
}

#[test]
fn ocs_mirrored_arc_bulges_to_plus_x() {
    let f = flat("ocs_mirrored_arc");
    let b = cut_bbox(&f);
    assert!(
        close(b.min.x, 0.0, 1e-9) && close(b.max.x, 125.0, 1e-9),
        "{b:?}"
    );
    assert!(
        close(b.min.y, 0.0, 1e-9) && close(b.max.y, 50.0, 1e-9),
        "{b:?}"
    );
}

#[test]
fn nested_mirrored_scaled_blocks() {
    let f = flat("blocks_nested_mirrored");
    // 3 inserts × (outline + hole) = 6 cut paths, all on the INSERT layer (layer-0 rule)
    assert_eq!(f.items.len(), 6);
    assert!(f.items.iter().all(|i| i.layer == "PARTS"));
    let bbs: Vec<BBox> = f
        .items
        .iter()
        .map(|i| match &i.geom {
            Geom::Path { edges, .. } => edges.iter().fold(BBox::EMPTY, |b, e| b.union(e.bbox())),
            _ => BBox::EMPTY,
        })
        .collect();
    // normal TAB outline 0..60 × 0..40
    assert!(
        bbs.iter()
            .any(|b| close(b.min.x, 0.0, 1e-9) && close(b.max.x, 60.0, 1e-9))
    );
    // mirrored copy at x = 200 with sx = -1: 140..200
    assert!(
        bbs.iter()
            .any(|b| close(b.min.x, 140.0, 1e-9) && close(b.max.x, 200.0, 1e-9))
    );
    // mirrored hole centre at 200 - 10 = 190 (radius 5)
    assert!(
        bbs.iter()
            .any(|b| close(b.min.x, 185.0, 1e-9) && close(b.max.x, 195.0, 1e-9))
    );
    // scaled ×2 hole: radius 10
    assert!(bbs.iter().any(|b| close(b.max.x - b.min.x, 20.0, 1e-9)));
    // no IMP014 for uniform scale or mirror
    assert!(!codes(&f).contains(&IssueCode::Imp014));
}

#[test]
fn minsert_expands_grid() {
    let f = flat("minsert");
    assert_eq!(f.items.len(), 12);
    let b = cut_bbox(&f);
    // 3 columns at 60 mm, 2 rows at 50 mm of a 40 x 30 part
    assert!(
        close(b.max.x, 160.0, 1e-9) && close(b.max.y, 80.0, 1e-9),
        "{b:?}"
    );
}

#[test]
fn spline_and_ellipse_within_tolerance() {
    let f = flat("spline_ellipse");
    let tol = ImportOptions::default().curve_tolerance_mm;
    let mut found_ellipse = false;
    for it in &f.items {
        let Geom::Path { edges, closed } = &it.geom else {
            continue;
        };
        if it.src.kind == "ELLIPSE" {
            found_ellipse = true;
            assert!(closed);
            let b = edges.iter().fold(BBox::EMPTY, |b, e| b.union(e.bbox()));
            assert!(
                close(b.max.x - b.min.x, 40.0, tol) && close(b.max.y - b.min.y, 20.0, tol),
                "{b:?}"
            );
            // every edge point lies within tol of the true ellipse ((x-75)/20)² + ((y-25)/10)² = 1
            for e in edges {
                for k in 0..=10 {
                    let p = e.point_at(k as f64 / 10.0);
                    let (dx, dy) = (p.x - 75.0, p.y - 25.0);
                    let r = ((dx / 20.0).powi(2) + (dy / 10.0).powi(2)).sqrt();
                    // radial distance bound: |r − 1| · minor ≤ tol (conservative)
                    assert!(
                        (r - 1.0).abs() * 10.0 <= tol * 1.1,
                        "ellipse deviation at {p:?}"
                    );
                }
            }
        }
        if it.src.kind == "SPLINE" {
            assert!(edges[0].start().dist(nest_geom::P2::new(150.0, 60.0)) < 1e-9);
            assert!(
                edges
                    .last()
                    .unwrap()
                    .end()
                    .dist(nest_geom::P2::new(0.0, 60.0))
                    < 1e-9
            );
        }
    }
    assert!(found_ellipse);
}

#[test]
fn nonuniform_scale_reports_imp014() {
    let f = flat("nonuniform_scale");
    assert!(codes(&f).contains(&IssueCode::Imp014));
    let b = cut_bbox(&f);
    let tol = ImportOptions::default().curve_tolerance_mm;
    assert!(
        close(b.max.x - b.min.x, 80.0, tol) && close(b.max.y - b.min.y, 40.0, tol),
        "{b:?}"
    );
}

#[test]
fn units() {
    let f = flat("inch_units");
    let b = cut_bbox(&f);
    assert!(close(b.max.x - b.min.x, 101.6, 1e-9) && close(b.max.y - b.min.y, 50.8, 1e-9));
    assert_eq!(f.units.name, "inch");
    let f = flat("no_units");
    assert!(f.units.assumed);
    assert!(codes(&f).contains(&IssueCode::Imp001));
}

#[test]
fn texts_and_code_pages() {
    let f = flat("arabic_cp1256");
    assert_eq!(texts(&f), vec!["قطعة".to_string()]);
    assert!(!codes(&f).contains(&IssueCode::Imp015));
    let f = flat("text_fallback_codepage");
    assert_eq!(texts(&f), vec!["Größe".to_string()]);
    assert!(codes(&f).contains(&IssueCode::Imp015));
    let f = flat("marking_text");
    let t = texts(&f);
    assert!(t.contains(&"P-101".to_string()));
    assert!(t.contains(&"Bend\nup 90".to_string()));
    assert!(t.contains(&"outside".to_string()));
    assert!(
        f.items
            .iter()
            .any(|i| i.role == Role::Mark && matches!(i.geom, Geom::Path { .. }))
    );
}

#[test]
fn unsupported_nonplanar_recursion() {
    let f = flat("unsupported_entities");
    let i = f
        .issues
        .iter()
        .find(|i| i.code == IssueCode::Imp008)
        .unwrap();
    let types = i.get("types").unwrap();
    // DIMENSION is on layer DIM, which the default rules ignore, so it is not reported.
    assert!(
        types.contains("HATCH") && types.contains("POINT") && !types.contains("DIMENSION"),
        "{types}"
    );
    // TITLE frame ignored by the layer rules
    assert!(f.items.iter().all(|i| i.layer != "TITLE"));
    let f = flat("tilted_extrusion");
    assert!(codes(&f).contains(&IssueCode::Imp013));
    assert_eq!(f.items.len(), 1);
    let f = flat("block_recursion");
    assert!(codes(&f).contains(&IssueCode::Imp009));
}

#[test]
fn layer_rules_and_hidden_layers() {
    let f = flat("layer_rules");
    assert!(
        f.items
            .iter()
            .all(|i| i.layer == "OUTER" || i.layer == "ENGRAVE-TXT")
    );
    assert!(
        f.items
            .iter()
            .any(|i| i.layer == "ENGRAVE-TXT" && i.role == Role::Mark)
    );
    let hidden = f.layers.iter().find(|l| l.name == "HIDDEN").unwrap();
    assert!(hidden.hidden && hidden.entities == 1);
    // including hidden layers brings the HIDDEN rectangle back
    let opts = ImportOptions {
        include_hidden_layers: true,
        ..ImportOptions::default()
    };
    let f = read(&load("layer_rules"), &opts);
    assert!(f.items.iter().any(|i| i.layer == "HIDDEN"));
}

#[test]
fn binary_and_r12() {
    let f = flat("binary_plate");
    assert!(f.binary);
    let b = cut_bbox(&f);
    assert!(
        close(b.max.x - b.min.x, 100.0, 1e-9) && close(b.max.y - b.min.y, 60.0, 1e-9),
        "{b:?}"
    );
    let f = flat("r12_polyline");
    let b = cut_bbox(&f);
    assert!(
        close(b.max.x - b.min.x, 120.0, 1e-9) && close(b.max.y - b.min.y, 40.0, 1e-9),
        "{b:?}"
    );
}

/// Never panics: every prefix (at 97 cut points) of every corpus file, plus byte flips.
#[test]
fn truncated_and_corrupted_files_never_panic() {
    for entry in std::fs::read_dir(corpus_dir()).unwrap() {
        let p = entry.unwrap().path();
        if p.extension().and_then(|e| e.to_str()) != Some("dxf") {
            continue;
        }
        let data = std::fs::read(&p).unwrap();
        let opts = ImportOptions::default();
        for k in 0..97 {
            let cut = data.len() * k / 97;
            let _ = read(&data[..cut], &opts);
        }
        let mut d = data.clone();
        for k in 0..64 {
            let i = (k * 7919) % d.len().max(1);
            if let Some(b) = d.get_mut(i) {
                *b ^= 0x5A;
            }
            let _ = read(&d, &opts);
        }
    }
}

/// The `dxf` crate (oracle) reads the same files; entity counts of simple files agree.
#[test]
fn oracle_agrees_on_simple_files() {
    for name in ["simple_rect", "plate_with_holes", "lines_arcs", "bulges"] {
        let data = load(name);
        let d = dxf::Drawing::load(&mut std::io::Cursor::new(&data)).unwrap();
        let theirs = d.entities().count();
        let ours = flat(name).items.len();
        assert_eq!(ours, theirs, "{name}");
    }
}
