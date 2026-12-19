//! T1.6: containment and part extraction (stages 7, 9, 10, 11) on the corpus.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use nest_dxf::parts::{Tree, extract, repair_self_intersections};
use nest_dxf::{ImportOptions, Issue, IssueCode, PartCandidate, chain, read};
use std::path::PathBuf;

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/dxf/synthetic")
}

fn parts(name: &str) -> (Vec<PartCandidate>, Vec<Issue>) {
    let o = ImportOptions::default();
    let data = std::fs::read(corpus_dir().join(format!("{name}.dxf"))).unwrap();
    let ch = chain(&read(&data, &o), &o);
    let (contours, mut issues) = repair_self_intersections(ch.contours.clone(), &o);
    let tree = Tree::build(contours);
    let (p, i) = extract(&tree, &ch, &o);
    issues.extend(i);
    (p, issues)
}

fn holes(p: &[PartCandidate]) -> usize {
    p.iter().map(|x| x.geometry.islands[0].holes.len()).sum()
}

fn has(i: &[Issue], c: IssueCode) -> bool {
    i.iter().any(|x| x.code == c)
}

#[test]
fn holes_and_orientation() {
    let (p, _) = parts("plate_with_holes");
    assert_eq!(p.len(), 1);
    let isl = &p[0].geometry.islands[0];
    assert!(isl.outer.is_ccw());
    assert!(isl.holes.iter().all(|h| !h.is_ccw()));
    assert_eq!(isl.holes.len(), 3);
    let (p, _) = parts("binary_plate");
    assert_eq!((p.len(), holes(&p)), (1, 2));
    let (p, _) = parts("r12_polyline");
    assert_eq!((p.len(), holes(&p)), (1, 1));
}

#[test]
fn part_in_hole_is_separate() {
    let (p, i) = parts("part_in_hole");
    assert_eq!(p.len(), 2);
    assert_eq!(holes(&p), 1);
    assert!(i.is_empty(), "{i:?}");
}

#[test]
fn marks_and_texts_attach() {
    let (p, i) = parts("marking_text");
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].geometry.texts.len(), 2);
    assert_eq!(p[0].geometry.marks.len(), 1);
    assert_eq!(holes(&p), 0);
    assert!(has(&i, IssueCode::Imp011));
    let (p, _) = parts("arabic_cp1256");
    assert_eq!(p[0].geometry.texts[0].text, "قطعة");
    let (p, _) = parts("layer_rules");
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].geometry.marks.len(), 1);
}

#[test]
fn self_intersection_repaired() {
    let (p, i) = parts("self_intersecting");
    assert!(has(&i, IssueCode::Imp006));
    assert!(!p.is_empty());
    let area: f64 = p.iter().map(|x| x.geometry.net_area()).sum();
    assert!((area - 5000.0).abs() < 1.0, "{area}");
}

#[test]
fn tiny_contours() {
    let (p, i) = parts("exploded_text");
    assert_eq!(p.len(), 1);
    assert!(has(&i, IssueCode::Imp016));
    let (p, i) = parts("perforated_plate");
    assert_eq!((p.len(), holes(&p)), (1, 50));
    assert!(!has(&i, IssueCode::Imp016));
    let (p, i) = parts("tiny_debris");
    assert_eq!(p.len(), 2);
    assert!(has(&i, IssueCode::Imp019) && has(&i, IssueCode::Imp012));
}

#[test]
fn expected_part_and_hole_counts() {
    // (file, parts before border removal / arranged handling / dedupe, holes)
    for (name, n, h) in [
        ("simple_rect", 1, 0),
        ("lines_arcs", 1, 0),
        ("bulges", 1, 1),
        ("inch_units", 1, 1),
        ("blocks_nested_mirrored", 3, 3),
        ("minsert", 6, 6),
        ("spline_ellipse", 1, 1),
        ("nonuniform_scale", 1, 0),
        ("bracket_x12", 1, 1),
        ("double_drawn", 2, 4),
        ("gap_large", 0, 0),
        ("empty", 0, 0),
        ("tilted_extrusion", 1, 0),
        ("suspicious_units", 2, 0),
    ] {
        let (p, _) = parts(name);
        assert_eq!((p.len(), holes(&p)), (n, h), "{name}");
    }
}

#[test]
fn no_false_self_intersections() {
    for entry in std::fs::read_dir(corpus_dir()).unwrap() {
        let p = entry.unwrap().path();
        if p.extension().and_then(|e| e.to_str()) != Some("dxf") {
            continue;
        }
        let name = p.file_stem().unwrap().to_str().unwrap().to_string();
        let (_, i) = parts(&name);
        assert_eq!(
            has(&i, IssueCode::Imp006),
            name == "self_intersecting",
            "{name}"
        );
    }
}
