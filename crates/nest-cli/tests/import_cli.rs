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

#[test]
fn render_whole_corpus() {
    let out = std::env::temp_dir().join(format!("nest-render-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let dir = corpus();
    let (ok, stdout, err) = run(&[
        "render",
        dir.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--width",
        "800",
        "--thumb",
        "96",
    ]);
    assert!(ok, "{err}");
    assert!(stdout.contains("images in"), "{stdout}");
    let mut sheets = 0;
    let mut thumbs = 0;
    for e in std::fs::read_dir(&out).unwrap() {
        let p = e.unwrap().path();
        let pm = tiny_skia::Pixmap::load_png(&p).unwrap();
        if p.to_string_lossy().contains("-part") {
            assert_eq!((pm.width(), pm.height()), (96, 96));
            thumbs += 1;
        } else {
            assert_eq!(pm.width(), 800);
            sheets += 1;
        }
    }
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
    assert_eq!(sheets, dxfs);
    assert!(thumbs > 30, "{thumbs}");
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn render_keeps_going_and_names_are_unique() {
    let out = std::env::temp_dir().join(format!("nest-render-dup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let f = corpus().join("simple_rect.dxf");
    let f = f.to_str().unwrap();
    let (ok, stdout, err) = run(&[
        "render",
        f,
        "/nonexistent/x.dxf",
        f,
        "--out",
        out.to_str().unwrap(),
        "--width",
        "200",
        "--thumb",
        "0",
    ]);
    assert!(!ok);
    assert!(err.contains("cannot read"), "{err}");
    assert!(out.join("simple_rect.png").exists() && out.join("simple_rect-2.png").exists());
    assert!(stdout.contains("2 images"), "{stdout}");
    let _ = std::fs::remove_dir_all(&out);
}
