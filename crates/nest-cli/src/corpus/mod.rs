//! `nest-cli gen-corpus`: synthetic DXF corpus with expectations (PLAN §14.2, T0.2).

pub mod cases;
pub mod emit;

use anyhow::{Context, Result};
use std::fmt::Write as _;
use std::path::Path;

/// Writes every corpus case into `dir` as `<name>.dxf` + `<name>.expect.toml`. Returns the case count.
pub fn generate(dir: &Path) -> Result<usize> {
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let cases = cases::all();
    for c in &cases {
        let dxf = dir.join(format!("{}.dxf", c.name));
        match &c.data {
            cases::Bytes::Text(t) => std::fs::write(&dxf, t),
            cases::Bytes::Raw(b) => std::fs::write(&dxf, b),
        }
        .with_context(|| format!("writing {}", dxf.display()))?;
        let toml = dir.join(format!("{}.expect.toml", c.name));
        std::fs::write(&toml, expect_toml(&c.expect))
            .with_context(|| format!("writing {}", toml.display()))?;
    }
    Ok(cases.len())
}

fn q(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Serializes an expectation (stable, hand-formatted TOML so diffs stay readable).
pub fn expect_toml(e: &cases::Expect) -> String {
    let mut o = String::new();
    let _ = writeln!(o, "description = {}", q(e.description));
    let _ = writeln!(o, "units = {}", q(e.units));
    if let Some(n) = e.parts {
        let _ = writeln!(o, "parts = {n}");
    }
    if let Some(n) = e.unique_parts {
        let _ = writeln!(o, "unique_parts = {n}");
    }
    if let Some(n) = e.holes {
        let _ = writeln!(o, "holes = {n}");
    }
    if let Some(n) = e.texts {
        let _ = writeln!(o, "texts = {n}");
    }
    let _ = writeln!(o, "border = {}", e.border);
    if let Some((w, h)) = e.part_bbox_mm {
        let _ = writeln!(o, "part_bbox_mm = [{w:?}, {h:?}]");
    }
    let issues: Vec<String> = e.issues.iter().map(|s| q(s)).collect();
    let _ = writeln!(o, "issues = [{}]", issues.join(", "));
    if !e.notes.is_empty() {
        let _ = writeln!(o, "notes = {}", q(e.notes));
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique() {
        let mut names: Vec<_> = cases::all().iter().map(|c| c.name).collect();
        let n = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(n, names.len());
    }

    #[test]
    fn generation_is_deterministic() {
        let a: Vec<String> = cases::all()
            .iter()
            .map(|c| expect_toml(&c.expect))
            .collect();
        let b: Vec<String> = cases::all()
            .iter()
            .map(|c| expect_toml(&c.expect))
            .collect();
        assert_eq!(a, b);
    }

    #[test]
    fn committed_corpus_is_up_to_date() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/dxf/synthetic");
        for c in cases::all() {
            let bytes = match &c.data {
                cases::Bytes::Text(t) => t.as_bytes().to_vec(),
                cases::Bytes::Raw(b) => b.clone(),
            };
            let on_disk = std::fs::read(dir.join(format!("{}.dxf", c.name))).unwrap_or_default();
            assert!(
                on_disk == bytes,
                "{} is stale: run `cargo run -p nest-cli -- gen-corpus`",
                c.name
            );
        }
    }

    #[test]
    fn binary_dxf_has_sentinel() {
        let c = cases::all()
            .into_iter()
            .find(|c| c.name == "binary_plate")
            .expect("case");
        match c.data {
            cases::Bytes::Raw(b) => assert!(b.starts_with(b"AutoCAD Binary DXF\r\n\x1a\0")),
            cases::Bytes::Text(_) => panic!("binary case must be raw"),
        }
    }
}
