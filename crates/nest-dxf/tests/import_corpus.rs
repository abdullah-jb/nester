//! T1.7+ : the full import pipeline against the corpus expectations (`*.expect.toml`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use nest_dxf::{ImportOptions, IssueCode, Question, import_bytes};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Deserialize, Debug)]
struct Expect {
    #[allow(dead_code)]
    description: String,
    units: String,
    parts: Option<usize>,
    unique_parts: Option<usize>,
    holes: Option<usize>,
    texts: Option<usize>,
    border: Option<bool>,
    part_bbox_mm: Option<[f64; 2]>,
    #[serde(default)]
    issues: Vec<String>,
}

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/dxf/synthetic")
}

fn cases() -> Vec<(String, Expect)> {
    let mut v = Vec::new();
    for entry in std::fs::read_dir(corpus_dir()).unwrap() {
        let p = entry.unwrap().path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(stem) = name.strip_suffix(".expect.toml") else {
            continue;
        };
        let e: Expect = toml::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        v.push((stem.to_string(), e));
    }
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

fn import(name: &str, opts: &ImportOptions) -> nest_dxf::FileImport {
    let data = std::fs::read(corpus_dir().join(format!("{name}.dxf"))).unwrap();
    import_bytes(&data, &format!("{name}.dxf"), opts)
}

/// Checks every expectation; `check_unique` once duplicate grouping exists (T1.8).
fn check_all(check_unique: bool) -> Vec<String> {
    let opts = ImportOptions::all_auto();
    let mut failures = Vec::new();
    for (name, e) in cases() {
        let fi = import(&name, &opts);
        let mut fail = |what: String| failures.push(format!("{name}: {what}"));
        let units = if fi.units.assumed {
            "none"
        } else {
            fi.units.name
        };
        if units != e.units {
            fail(format!("units {units} != {}", e.units));
        }
        let instances: usize = fi.parts.iter().map(|p| p.instances.len()).sum();
        if let Some(n) = e.parts
            && instances != n
        {
            fail(format!("parts {instances} != {n}"));
        }
        if check_unique
            && let Some(n) = e.unique_parts
            && fi.parts.len() != n
        {
            fail(format!("unique parts {} != {n}", fi.parts.len()));
        }
        if let Some(n) = e.holes {
            let h: usize = fi
                .parts
                .iter()
                .map(|p| {
                    p.instances.len()
                        * p.geometry
                            .islands
                            .iter()
                            .map(|i| i.holes.len())
                            .sum::<usize>()
                })
                .sum();
            if h != n {
                fail(format!("holes {h} != {n}"));
            }
        }
        if let Some(n) = e.texts {
            let t: usize = fi
                .parts
                .iter()
                .map(|p| p.instances.len() * p.geometry.texts.len())
                .sum();
            if t != n {
                fail(format!("texts {t} != {n}"));
            }
        }
        if let Some(b) = e.border
            && fi.border_removed != b
        {
            fail(format!("border removed {} != {b}", fi.border_removed));
        }
        if let Some([w, h]) = e.part_bbox_mm {
            match fi.parts.first() {
                Some(p) => {
                    let b = p.geometry.bbox();
                    // tolerance: curve fitting and gap closing
                    if (b.width() - w).abs() > 0.06 || (b.height() - h).abs() > 0.06 {
                        fail(format!(
                            "bbox {:.3} × {:.3} != {w} × {h}",
                            b.width(),
                            b.height()
                        ));
                    }
                }
                None => fail("no part for bbox".into()),
            }
        }
        for code in &e.issues {
            if !fi.issues.iter().any(|i| i.code.as_str() == code) {
                fail(format!(
                    "missing issue {code}; got {:?}",
                    fi.issues
                        .iter()
                        .map(|i| i.code.as_str())
                        .collect::<Vec<_>>()
                ));
            }
        }
    }
    failures
}

#[test]
fn corpus_expectations_without_grouping() {
    let f = check_all(false);
    assert!(f.is_empty(), "\n{}", f.join("\n"));
}

#[test]
fn arranged_file_with_border() {
    let fi = import("arranged_with_border", &ImportOptions::all_auto());
    let b = fi.border.as_ref().unwrap();
    assert!(!b.ambiguous && b.standard_size);
    assert!(fi.border_removed);
    assert_eq!(fi.candidates, 12);
    // Ask (the default): provisional removal plus questions
    let fi = import("arranged_with_border", &ImportOptions::default());
    assert!(fi.border_removed);
    assert!(
        fi.questions
            .contains(&Question::SheetBorder { ambiguous: false })
    );
    assert!(
        fi.questions
            .iter()
            .any(|q| matches!(q, Question::ArrangedFile { candidates: 12 }))
    );
    // Off: the border stays as a part (one part with 12 holes... its children become holes)
    let opts = ImportOptions {
        sheet_border: nest_dxf::Mode::Off,
        ..ImportOptions::all_auto()
    };
    let fi = import("arranged_with_border", &opts);
    assert!(!fi.border_removed);
    // Block mode: one compound part
    let opts = ImportOptions {
        arranged_file: nest_dxf::Mode::Off,
        ..ImportOptions::all_auto()
    };
    let fi = import("arranged_with_border", &opts);
    assert_eq!(fi.parts.len(), 1);
    assert_eq!(fi.parts[0].geometry.islands.len(), 12);
}

#[test]
fn perforated_plate_always_asks() {
    for mode in [
        nest_dxf::Mode::Auto,
        nest_dxf::Mode::Ask,
        nest_dxf::Mode::Off,
    ] {
        let opts = ImportOptions {
            sheet_border: mode,
            ..ImportOptions::all_auto()
        };
        let fi = import("perforated_plate", &opts);
        assert!(fi.border.as_ref().unwrap().ambiguous);
        assert!(!fi.border_removed);
        assert!(
            fi.questions
                .contains(&Question::SheetBorder { ambiguous: true })
        );
        assert_eq!(fi.parts.len(), 1);
    }
}

#[test]
fn quantity_from_file_name() {
    let fi = import("bracket_x12", &ImportOptions::all_auto());
    assert_eq!(fi.parts.len(), 1);
    assert_eq!(fi.parts[0].quantity, 12);
    assert_eq!(fi.parts[0].name, "bracket_x12");
    let opts = ImportOptions {
        qty_from_filename: nest_dxf::Mode::Ask,
        ..ImportOptions::all_auto()
    };
    let fi = import("bracket_x12", &opts);
    assert_eq!(fi.parts[0].quantity, 1);
    assert!(
        fi.questions
            .contains(&Question::QuantityFromName { quantity: 12 })
    );
}

#[test]
fn units_sanity_and_empty() {
    let fi = import("suspicious_units", &ImportOptions::all_auto());
    let i = fi
        .issues
        .iter()
        .find(|i| i.code == IssueCode::Imp002)
        .unwrap();
    assert_eq!(i.get("scale"), Some("×25.4"));
    let fi = import("empty", &ImportOptions::all_auto());
    assert!(fi.parts.is_empty());
    assert!(fi.issues.iter().any(|i| i.code == IssueCode::Imp017));
    let fi = import("arranged_with_border", &ImportOptions::all_auto());
    assert_eq!(fi.parts[0].name, "arranged_with_border-01");
}

#[test]
fn plates_with_holes_are_not_borders() {
    for name in ["plate_with_holes", "exploded_text"] {
        let fi = import(name, &ImportOptions::all_auto());
        assert!(fi.border.is_none(), "{name}");
        assert_eq!(fi.parts.len(), 1, "{name}");
    }
}

#[test]
fn repaired_bow_tie_is_one_part_with_two_islands() {
    let fi = import("self_intersecting", &ImportOptions::all_auto());
    assert_eq!(fi.parts.len(), 1);
    assert_eq!(fi.parts[0].geometry.islands.len(), 2);
    let a = fi.parts[0].geometry.net_area();
    assert!(a > 0.0, "{a}");
}
