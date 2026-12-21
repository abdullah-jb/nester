//! `nest-cli import <paths> [--json] [--auto]`: import DXF files and print the import report.

use anyhow::{Context, Result};
use nest_dxf::{ImportOptions, ImportReport, Mode, Question};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Expands the arguments: files as given, folders → their `*.dxf` files (not recursive), sorted.
pub fn collect_files(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            let mut found: Vec<PathBuf> = std::fs::read_dir(p)
                .with_context(|| format!("cannot read folder {}", p.display()))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|f| {
                    f.is_file()
                        && f.extension()
                            .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("dxf"))
                })
                .collect();
            found.sort();
            out.extend(found);
        } else {
            out.push(p.clone());
        }
    }
    Ok(out)
}

/// Options for a run without a dialog: with `auto`, every `Ask` becomes `Auto`.
pub fn options(auto: bool) -> ImportOptions {
    if !auto {
        return ImportOptions::default();
    }
    let mut o = ImportOptions::all_auto();
    let fix = |m: &mut Mode| {
        if *m == Mode::Ask {
            *m = Mode::Auto;
        }
    };
    fix(&mut o.auto_fix);
    fix(&mut o.dedupe_in_file);
    fix(&mut o.qty_from_filename);
    o
}

/// Imports one file into a report.
pub fn import_file(path: &Path, opts: &ImportOptions) -> Result<ImportReport> {
    let data = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());
    let fi = nest_dxf::import_bytes(&data, &name, opts);
    Ok(ImportReport::new(&fi))
}

fn question_text(q: &Question) -> String {
    match q {
        Question::SheetBorder { ambiguous: true } => {
            "Is the rectangle a sheet border or a part? (kept as a part for now)".into()
        }
        Question::SheetBorder { ambiguous: false } => {
            "Remove the sheet border? (removed for now)".into()
        }
        Question::ArrangedFile { candidates } => {
            format!("{candidates} parts found: split them or keep one block? (split for now)")
        }
        Question::OpenPaths { count } => {
            format!("{count} open paths inside parts: marking or ignore?")
        }
        Question::TinyContours { part } => {
            format!(
                "Part {}: tiny contours are holes or exploded text?",
                part + 1
            )
        }
        Question::QuantityFromName { quantity } => {
            format!("Use quantity {quantity} from the file name?")
        }
        Question::DedupeInFile => "Group identical parts as quantities? (grouped for now)".into(),
    }
}

fn thousands(x: f64) -> String {
    let s = format!("{x:.1}");
    let (int, frac) = s.split_once('.').unwrap_or((&s, "0"));
    let neg = int.starts_with('-');
    let digits: Vec<char> = int.trim_start_matches('-').chars().collect();
    let mut out = String::new();
    for (k, c) in digits.iter().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(3) {
            out.push(',');
        }
        out.push(*c);
    }
    format!("{}{out}.{frac}", if neg { "-" } else { "" })
}

/// Human-readable report.
pub fn render_text(r: &ImportReport) -> String {
    let mut s = String::new();
    let units = if r.units_assumed {
        format!("{} (assumed)", r.units)
    } else {
        r.units.to_string()
    };
    let _ = writeln!(
        s,
        "{}  [{}{}, {}]",
        r.file,
        if r.dxf_version.is_empty() {
            "?"
        } else {
            &r.dxf_version
        },
        if r.binary { ", binary" } else { "" },
        units
    );
    let st = &r.stats;
    let mut summary = format!(
        "  {} unique part{}, {} piece{}",
        st.unique_parts,
        if st.unique_parts == 1 { "" } else { "s" },
        st.pieces,
        if st.pieces == 1 { "" } else { "s" }
    );
    if let Some([w, h]) = st.border_mm {
        let _ = write!(
            summary,
            "; sheet border {w:.0} × {h:.0} mm {}",
            if st.border_removed { "removed" } else { "kept" }
        );
    }
    if let Some(a) = st.arranged {
        let _ = write!(summary, "; arranged file ({a})");
    }
    let _ = writeln!(s, "{summary}");
    if !r.parts.is_empty() {
        let _ = writeln!(
            s,
            "  {:>3}  {:<28} {:>5}  {:>19}  {:>13}  {:>5}  {:>10}  {:>3}  notes",
            "#", "name", "qty", "size (mm)", "net (mm²)", "holes", "cut (mm)", "sym"
        );
        for (k, p) in r.parts.iter().enumerate() {
            let m = &p.metrics;
            let mut notes = Vec::new();
            if m.mirror_symmetric {
                notes.push("mirror-symmetric".to_string());
            }
            if let Some(j) = p.mirror_of {
                notes.push(format!("mirror of #{}", j + 1));
            }
            if p.islands > 1 {
                notes.push(format!("{} islands", p.islands));
            }
            if p.marks + p.texts > 0 {
                notes.push(format!("{} marks, {} texts", p.marks, p.texts));
            }
            let size = format!("{:.1} × {:.1}", m.width_mm, m.height_mm);
            let line = format!(
                "  {:>3}  {:<28} {:>5}  {:>19}  {:>13}  {:>5}  {:>10}  {:>3}  {}",
                k + 1,
                p.name,
                p.quantity,
                size,
                thousands(m.net_area_mm2),
                p.holes,
                thousands(m.cut_length_mm),
                m.symmetry,
                notes.join(", ")
            );
            let _ = writeln!(s, "{}", line.trim_end());
        }
    }
    if !r.issues.is_empty() {
        let _ = writeln!(s, "  issues:");
        for i in &r.issues {
            let part = i
                .part
                .map(|p| format!(" [part {}]", p + 1))
                .unwrap_or_default();
            let _ = writeln!(
                s,
                "    {:<7}  {}  {}{}{}",
                i.severity,
                i.code,
                i.message,
                part,
                if i.auto_fixed { " (fixed)" } else { "" }
            );
        }
    }
    if !r.questions.is_empty() {
        let _ = writeln!(s, "  questions:");
        for q in &r.questions {
            let _ = writeln!(s, "    ? {}", question_text(q));
        }
    }
    s
}

/// Runs the command; returns the text to print.
pub fn run(paths: &[PathBuf], json: bool, auto: bool) -> Result<String> {
    let files = collect_files(paths)?;
    anyhow::ensure!(!files.is_empty(), "no DXF files found");
    let opts = options(auto);
    let mut reports = Vec::with_capacity(files.len());
    for f in &files {
        reports.push(import_file(f, &opts)?);
    }
    if json {
        return Ok(serde_json::to_string_pretty(&reports)? + "\n");
    }
    let mut out = String::new();
    for r in &reports {
        out.push_str(&render_text(r));
        out.push('\n');
    }
    if reports.len() > 1 {
        let parts: usize = reports.iter().map(|r| r.stats.unique_parts).sum();
        let pieces: u64 = reports.iter().map(|r| r.stats.pieces).sum();
        let errors: usize = reports.iter().map(|r| r.stats.errors).sum();
        let warnings: usize = reports.iter().map(|r| r.stats.warnings).sum();
        let _ = writeln!(
            out,
            "{} files: {parts} unique parts, {pieces} pieces, {errors} errors, {warnings} warnings",
            reports.len()
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_separator() {
        assert_eq!(thousands(0.0), "0.0");
        assert_eq!(thousands(1234.56), "1,234.6");
        assert_eq!(thousands(1_234_567.0), "1,234,567.0");
        assert_eq!(thousands(-999.0), "-999.0");
    }
}
