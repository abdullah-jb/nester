//! `nest-cli import` end to end on the synthetic corpus.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::Command;

fn corpus() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/dxf/synthetic")
}

fn run(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nest-cli"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

#[test]
fn json_report_for_the_whole_corpus() {
    let dir = corpus();
    let (ok, out, err) = run(&["import", dir.to_str().unwrap(), "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let reports = v.as_array().unwrap();
    let dxfs = std::fs::read_dir(&dir)
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|x| x == "dxf")
        })
        .count();
    assert_eq!(reports.len(), dxfs);
    let bracket = reports
        .iter()
        .find(|r| r["file"] == "bracket_x12.dxf")
        .unwrap();
    assert_eq!(bracket["parts"][0]["quantity"], 12);
    assert_eq!(bracket["stats"]["pieces"], 12);
}

#[test]
fn text_report_is_readable() {
    let f = corpus().join("arranged_with_border.dxf");
    let (ok, out, err) = run(&["import", f.to_str().unwrap()]);
    assert!(ok, "{err}");
    assert!(out.contains("3 unique parts, 12 pieces"), "{out}");
    assert!(out.contains("IMP010"), "{out}");
    assert!(out.lines().all(|l| l == l.trim_end()));
    // --auto answers the questions
    let (ok, out, _) = run(&["import", f.to_str().unwrap(), "--auto"]);
    assert!(ok);
    assert!(!out.contains("questions:"), "{out}");
}

#[test]
fn missing_file_fails_cleanly() {
    let (ok, _, err) = run(&["import", "/nonexistent/file.dxf"]);
    assert!(!ok);
    assert!(err.contains("cannot read"), "{err}");
}
