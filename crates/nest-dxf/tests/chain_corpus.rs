//! T1.5: clean and chain (stages 5–6) on the synthetic corpus.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use nest_dxf::{Chained, ImportOptions, IssueCode, Mode, Severity, chain, read};
use std::fmt::Write as _;
use std::path::PathBuf;

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/dxf/synthetic")
}

fn run(name: &str, opts: &ImportOptions) -> Chained {
    let data = std::fs::read(corpus_dir().join(format!("{name}.dxf"))).unwrap();
    chain(&read(&data, opts), opts)
}

fn def(name: &str) -> Chained {
    run(name, &ImportOptions::default())
}

fn has(c: &Chained, code: IssueCode) -> bool {
    c.issues.iter().any(|i| i.code == code)
}

fn check_closed(c: &Chained) {
    for k in &c.contours {
        let es = &k.contour.edges;
        for w in es.windows(2) {
            assert!(w[0].end().dist(w[1].start()) < 1e-9);
        }
        assert!(es[0].start().dist(es[es.len() - 1].end()) < 1e-9);
    }
}

#[test]
fn gaps() {
    let c = def("gap_small");
    check_closed(&c);
    assert_eq!(c.contours.len(), 1);
    assert!(c.open.is_empty());
    let i = c
        .issues
        .iter()
        .find(|i| i.code == IssueCode::Imp003)
        .unwrap();
    assert_eq!(i.severity, Severity::Info);
    assert!(i.auto_fixed);
    let b = c.contours[0].contour.bbox();
    assert!((b.max.x - b.min.x - 100.0).abs() < 0.2 && (b.max.y - b.min.y - 60.0).abs() < 0.2);

    // With auto-fix off the small gap is reported, not closed.
    let off = ImportOptions {
        auto_fix: Mode::Off,
        ..ImportOptions::default()
    };
    let c = run("gap_small", &off);
    assert!(c.contours.is_empty());
    assert!(
        c.issues
            .iter()
            .any(|i| i.code == IssueCode::Imp003 && i.severity == Severity::Warning)
    );

    let c = def("gap_large");
    assert!(c.contours.is_empty());
    assert_eq!(c.open.len(), 1);
    let i = c
        .issues
        .iter()
        .find(|i| i.code == IssueCode::Imp003)
        .unwrap();
    assert_eq!(i.severity, Severity::Warning);
    let gap: f64 = i.get("gap").unwrap().parse().unwrap();
    assert!((gap - 2.0).abs() < 1e-6, "{gap}");
}

#[test]
fn duplicates_and_zero_length() {
    let c = def("duplicates");
    check_closed(&c);
    assert_eq!(c.contours.len(), 1);
    assert!(c.open.is_empty() && c.junctions.is_empty());
    assert!(has(&c, IssueCode::Imp004));
    assert!((c.contours[0].contour.area() - 6000.0).abs() < 1e-6);

    let c = def("zero_length");
    assert_eq!(c.contours.len(), 1);
    assert!(c.open.is_empty());
    let i = c
        .issues
        .iter()
        .find(|i| i.code == IssueCode::Imp005)
        .unwrap();
    assert_eq!(i.get("count"), Some("2"));
}

#[test]
fn double_drawn_contours_are_set_aside() {
    let c = def("double_drawn");
    check_closed(&c);
    assert_eq!(c.contours.len(), 6);
    assert_eq!(c.double_drawn.len(), 3);
    assert!(!has(&c, IssueCode::Imp004));
}

#[test]
fn shared_edges_are_junctions() {
    let c = def("shared_edges");
    assert!(has(&c, IssueCode::Imp007));
    assert!(c.junctions.len() >= 2);
}

#[test]
fn lines_and_arcs_chain_into_contours() {
    for name in [
        "simple_rect",
        "plate_with_holes",
        "lines_arcs",
        "bulges",
        "spline_ellipse",
        "ocs_mirrored_arc",
    ] {
        let c = def(name);
        check_closed(&c);
        assert!(c.open.is_empty(), "{name}");
        assert!(c.junctions.is_empty(), "{name}");
        assert!(!c.contours.is_empty(), "{name}");
    }
}

/// Snapshot of the chaining result for every corpus file. Regenerate with `UPDATE_SNAPSHOTS=1`.
#[test]
fn snapshot() {
    let mut names: Vec<String> = std::fs::read_dir(corpus_dir())
        .unwrap()
        .filter_map(|e| {
            let p = e.unwrap().path();
            (p.extension()?.to_str()? == "dxf")
                .then(|| p.file_stem().unwrap().to_str().unwrap().to_string())
        })
        .collect();
    names.sort();
    let mut s = String::new();
    for n in &names {
        let c = def(n);
        let mut codes: Vec<String> = c
            .issues
            .iter()
            .map(|i| {
                format!(
                    "{}{}",
                    i.code,
                    if i.severity == Severity::Warning {
                        "!"
                    } else {
                        ""
                    }
                )
            })
            .collect();
        codes.dedup();
        let area: f64 = c.contours.iter().map(|k| k.contour.area()).sum::<f64>() + 0.0;
        let edges: usize = c.contours.iter().map(|k| k.contour.edges.len()).sum();
        writeln!(
            s,
            "{n}: contours={} edges={edges} area={area:.1} open={} double={} junctions={} marks={} texts={} issues=[{}]",
            c.contours.len(),
            c.open.len(),
            c.double_drawn.len(),
            c.junctions.len(),
            c.marks.len(),
            c.texts.len(),
            codes.join(",")
        )
        .unwrap();
    }
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots/chain.txt");
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &s).unwrap();
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert_eq!(
        s, expected,
        "snapshot differs; run with UPDATE_SNAPSHOTS=1 and review the diff"
    );
}

fn inline(entities: &str) -> Chained {
    let src = format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    );
    let o = ImportOptions::default();
    chain(&read(src.as_bytes(), &o), &o)
}

#[test]
fn coincident_arcs_merge() {
    // A circle plus an arc lying on it (0°–90°) plus the same arc reversed via a second ARC 45°–135°.
    let c = inline(
        "0\nCIRCLE\n8\nC\n10\n0\n20\n0\n40\n10\n0\nARC\n8\nC\n10\n0\n20\n0\n40\n10\n50\n0\n51\n90\n\
         0\nARC\n8\nC\n10\n0\n20\n0\n40\n10\n50\n45\n51\n135\n",
    );
    check_closed(&c);
    assert!(has(&c, IssueCode::Imp004));
    assert_eq!(c.contours.len(), 1);
    assert!(c.junctions.is_empty() && c.open.is_empty());
    assert!((c.contours[0].contour.area() - std::f64::consts::PI * 100.0).abs() < 1e-6);
}

#[test]
fn partial_collinear_overlap_keeps_connectivity() {
    // Square 0..10 drawn with lines; the bottom edge drawn again as two overlapping pieces 0..6 and 4..10.
    let c = inline(
        "0\nLINE\n8\nC\n10\n0\n20\n0\n11\n10\n21\n0\n0\nLINE\n8\nC\n10\n10\n20\n0\n11\n10\n21\n10\n\
         0\nLINE\n8\nC\n10\n10\n20\n10\n11\n0\n21\n10\n0\nLINE\n8\nC\n10\n0\n20\n10\n11\n0\n21\n0\n\
         0\nLINE\n8\nC\n10\n0\n20\n0\n11\n6\n21\n0\n0\nLINE\n8\nC\n10\n4\n20\n0\n11\n10\n21\n0\n",
    );
    check_closed(&c);
    assert!(has(&c, IssueCode::Imp004));
    assert_eq!(c.contours.len(), 1);
    assert!(c.junctions.is_empty() && c.open.is_empty());
    assert!((c.contours[0].contour.area() - 100.0).abs() < 1e-9);
}
