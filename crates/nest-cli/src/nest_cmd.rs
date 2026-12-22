//! `nest-cli nest <paths>`: a folder of DXF files → validated DXF sheets + PNG previews + manifest
//! (PLAN T2.11, milestone M1). The import questions get their automatic answers (`--auto` of `import`).

use crate::import_cmd::{collect_files, options};
use crate::job::{
    JobPart, JobSettings, RunResult, group_request, group_request_of, reason_text, run_job,
    sheet_parts, validate_group,
};
use anyhow::{Context, Result, bail};
use nest_dxf::Severity;
use nest_dxf::write::{
    ContourMode, DxfVersion, ManifestRow, Overwrite, PartOut, Placement, SheetOut, Target,
    WriteOptions, expand_pattern, manifest_csv, manifest_rows, target_path, write_sheet,
};
use nest_engine::engine::{RunOptions, Summary};
use nest_engine::filler::{Distribution, FillMode, FillOptions, FillerSpec, fill};
use nest_engine::model::LastSheet;
use nest_engine::optimize::CancelToken;
use nest_engine::optimize::Limits;
use nest_engine::solution::GroupSolution;
use nest_render::{PlacedPart, SheetScene, Style, png, render_sheet};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Everything `nest` needs besides the input paths.
pub struct NestArgs {
    /// Job settings.
    pub settings: JobSettings,
    /// Output folder; `None` = a new `nest-output` folder next to the input.
    pub out: Option<PathBuf>,
    /// Job name (`{job}`); `None` = the input folder or file name.
    pub job: Option<String>,
    /// `{material}`.
    pub material: String,
    /// `{thk}` (mm).
    pub thickness: f64,
    /// `export.file_pattern`.
    pub pattern: String,
    /// Quantity for every part instead of the one found in the file.
    pub qty: Option<u32>,
    /// Time limit.
    pub time: Option<Duration>,
    /// Iteration limit.
    pub iterations: Option<u64>,
    /// Seed (`None` = from the clock).
    pub seed: Option<u64>,
    /// OS threads (0 = logical cores − 1).
    pub threads: usize,
    /// `export.dxf_version`.
    pub version: DxfVersion,
    /// `export.contours`.
    pub contours: ContourMode,
    /// Write the DXFs even when validation finds errors (`validate.block_export_on_error = false`).
    pub force: bool,
    /// PNG width in pixels (0 = no PNG).
    pub png_width: u32,
    /// Open the output folder when done (Windows Explorer).
    pub open: bool,
    /// DXF files or folders of filler parts (PLAN §9.1); empty = no filling.
    pub filler: Vec<PathBuf>,
    /// Fill all free space instead of the dead zones only.
    pub fill_all: bool,
    /// Give every filler part a share.
    pub fill_balanced: bool,
}

/// Threads for `nest.threads = 0`: logical cores − 1, at least 1.
pub fn auto_threads(n: usize) -> usize {
    if n > 0 {
        return n;
    }
    std::thread::available_parallelism()
        .map_or(1, |n| n.get().saturating_sub(1))
        .max(1)
}

/// Imports every file; prints one line per file. Parts without a closed outline are skipped.
fn import_parts(files: &[PathBuf], qty: Option<u32>) -> Result<Vec<JobPart>> {
    let opts = options(true);
    let mut parts = Vec::new();
    for f in files {
        let data = std::fs::read(f).with_context(|| format!("cannot read {}", f.display()))?;
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| f.display().to_string());
        let fi = nest_dxf::import_bytes(&data, &name, &opts);
        let count = |s: Severity| fi.issues.iter().filter(|i| i.severity == s).count();
        let (errors, warnings) = (count(Severity::Error), count(Severity::Warning));
        let mut used = 0;
        let mut pieces = 0;
        for p in &fi.parts {
            let q = qty.unwrap_or(p.quantity).max(1);
            match JobPart::centred(p.name.clone(), &p.geometry, q, p.symmetry) {
                Some(mut jp) => {
                    jp.mirror_symmetric = p.mirror_symmetric;
                    used += 1;
                    pieces += q;
                    parts.push(jp);
                }
                None => eprintln!("  {name}: part {} has no closed outline, skipped", p.name),
            }
        }
        let mut line = format!("{name}: {used} part(s), {pieces} piece(s)");
        if errors + warnings > 0 {
            line.push_str(&format!(
                ", {errors} error(s), {warnings} warning(s) (see `nest-cli import {name}`)"
            ));
        }
        if !fi.questions.is_empty() {
            line.push_str(&format!(
                ", {} question(s) answered automatically",
                fi.questions.len()
            ));
        }
        println!("{line}");
    }
    Ok(parts)
}

/// `<input>/nest-output`, or `nest-output (2)`, `(3)`… when it already exists: a run never mixes its
/// files with an earlier run's.
fn default_out(first: &Path) -> PathBuf {
    let base = if first.is_dir() {
        first.to_path_buf()
    } else {
        first
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
    };
    let mut out = base.join("nest-output");
    let mut k = 2;
    while out.exists() {
        out = base.join(format!("nest-output ({k})"));
        k += 1;
    }
    out
}

fn default_job(first: &Path) -> String {
    let p = if first.is_dir() {
        std::fs::canonicalize(first).unwrap_or_else(|_| first.to_path_buf())
    } else {
        first.with_extension("")
    };
    p.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "job".into())
}

/// Today's date (UTC) as `YYYY-MM-DD`.
pub fn today() -> String {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400) as i64;
    // civil date from days since 1970-01-01 (H. Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// One progress line (without the time).
fn progress_line(sol: &nest_engine::solution::Solution) -> String {
    let s = Summary::of(sol);
    let mut line = format!(
        "sheets {}  utilization {:.1} %",
        s.sheets,
        s.utilization_net * 100.0
    );
    if let Some(g) = sol.groups.first() {
        line.push_str(&format!(
            "  last sheet {:.0} mm",
            g.stats.last_sheet_used_length
        ));
    }
    if s.unplaced > 0 {
        line.push_str(&format!("  not placed {}", s.unplaced));
    }
    line
}

/// Runs the command.
pub fn run(paths: &[PathBuf], a: &NestArgs) -> Result<()> {
    let files = collect_files(paths)?;
    anyhow::ensure!(!files.is_empty(), "no DXF files found");
    let parts = import_parts(&files, a.qty)?;
    anyhow::ensure!(
        !parts.is_empty(),
        "no parts with a closed outline were found"
    );
    let mut parts = parts;
    let mut settings = a.settings.clone();
    if !a.filler.is_empty() {
        // the last sheet is compacted and then filled like the others (PLAN §8.7)
        settings.last_sheet = LastSheet::Fill;
    }
    let s = &settings;
    let pieces: u32 = parts.iter().map(|p| p.qty).sum();
    let threads = auto_threads(a.threads);
    let opts = RunOptions {
        limits: Limits {
            time: a.time,
            iterations: a.iterations,
        },
        threads,
        seed: a.seed,
        ..RunOptions::default()
    };
    println!(
        "nesting {} part(s), {pieces} piece(s) on {} × {} mm sheets (spacing {} mm, edge {} mm), {} thread(s)…",
        parts.len(),
        s.sheet.0,
        s.sheet.1,
        s.spacing,
        s.edge_margin,
        threads
    );
    // a line when the summary changes, at most twice a second
    let mut last = (f64::NEG_INFINITY, String::new());
    let res = run_job(&parts, s, opts, |sol, t| {
        let line = progress_line(sol);
        if t - last.0 >= 0.5 && line != last.1 {
            eprintln!("  {t:6.1} s  {line}");
            last = (t, line);
        }
    })?;
    let Some(g) = res.solution.groups.first() else {
        bail!("the engine returned no layout");
    };
    let filled;
    let g = if a.filler.is_empty() {
        g
    } else {
        filled = add_filler(&mut parts, a, s, g)?;
        &filled
    };
    let report = validate_group(&parts, s, g);
    print_summary(&parts, s, g, &res);
    let out = match &a.out {
        Some(o) => o.clone(),
        None => default_out(&files[0]),
    };
    std::fs::create_dir_all(&out).with_context(|| format!("cannot create {}", out.display()))?;
    let job = a.job.clone().unwrap_or_else(|| default_job(&paths[0]));
    let valid = report.is_valid();
    if valid {
        println!("validation: OK (exact check, tolerance 1 µm)");
    } else {
        eprintln!(
            "validation: {} error(s), e.g. {:?}",
            report.errors.len(),
            report.errors.first()
        );
    }
    let written = if valid || a.force {
        if !valid {
            eprintln!("WARNING: writing the DXFs although validation failed (--force)");
        }
        write_outputs(&parts, a, g, &job, &out)?
    } else {
        Vec::new()
    };
    let summary = json!({
        "job": job,
        "files": files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>(),
        "sheet_mm": [s.sheet.0, s.sheet.1],
        "spacing_mm": s.spacing,
        "edge_margin_mm": s.edge_margin,
        "rotation": format!("{:?}", s.rotation),
        "seed": res.solution.seed,
        "iterations": res.iterations,
        "seconds": res.seconds,
        "sheets": g.stats.sheet_count,
        "layouts": g.sheets.len(),
        "utilization_net": g.stats.utilization_net,
        "last_sheet_used_length_mm": g.stats.last_sheet_used_length,
        "placed": g.stats.placed,
        "filler": g.stats.filler_placed,
        "unplaced": g.unplaced.iter().map(|u| json!({
            "part": parts.get(u.item as usize).map(|p| p.name.clone()),
            "count": u.count,
            "reason": reason_text(&u.reason),
        })).collect::<Vec<_>>(),
        "validation_errors": report.errors.len(),
        "written": written.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
    });
    let sp = out.join("nest-summary.json");
    std::fs::write(&sp, serde_json::to_string_pretty(&summary)?)
        .with_context(|| format!("cannot write {}", sp.display()))?;
    println!("output: {}", out.display());
    if a.open {
        open_folder(&out);
    }
    if !valid && !a.force {
        bail!("validation failed: no DXF written (use --force to write anyway)");
    }
    Ok(())
}

/// Imports the filler parts, appends them to `parts` and fills the gaps.
fn add_filler(
    parts: &mut Vec<JobPart>,
    a: &NestArgs,
    s: &JobSettings,
    g: &GroupSolution,
) -> Result<GroupSolution> {
    let files = collect_files(&a.filler)?;
    anyhow::ensure!(!files.is_empty(), "no filler DXF files found");
    println!("filler parts:");
    let mut req = group_request(parts, s);
    let first = parts.len();
    let mut fillers = import_parts(&files, None)?;
    for p in &mut fillers {
        p.qty = 0;
    }
    parts.extend(fillers);
    let all: Vec<usize> = (first..parts.len()).collect();
    req.fillers = group_request_of(1, parts, &all, s)
        .items
        .into_iter()
        .map(|i| FillerSpec {
            id: i.id,
            shapes: i.shapes,
            angles: i.angles,
            priority: i.priority,
            max_per_sheet: None,
            max_total: None,
        })
        .collect();
    let opts = FillOptions {
        mode: if a.fill_all {
            FillMode::AllFreeSpace
        } else {
            FillMode::DeadZones
        },
        distribution: if a.fill_balanced {
            Distribution::Balanced
        } else {
            Distribution::ByPriority
        },
        ..FillOptions::default()
    };
    let t = std::time::Instant::now();
    let (out, report) = fill(g, &req, &opts, &CancelToken::new())?;
    println!(
        "filled: {} piece(s) in {:.1} s, utilization {:.1} % -> {:.1} %{}",
        report.total(),
        t.elapsed().as_secs_f64(),
        out.stats.utilization_net * 100.0,
        out.stats.utilization_with_filler() * 100.0,
        if report.stopped_early {
            " (time limit reached)"
        } else {
            ""
        }
    );
    for (id, count) in &report.added {
        println!("  {} × {count}", parts[*id as usize].name);
    }
    Ok(out)
}

/// Shows a folder in Windows Explorer (nothing elsewhere).
fn open_folder(dir: &Path) {
    if cfg!(windows) {
        // Explorer's exit code is not meaningful; a failure only means no window
        let _ = std::process::Command::new("explorer").arg(dir).spawn();
    }
}

fn print_summary(parts: &[JobPart], s: &JobSettings, g: &GroupSolution, res: &RunResult) {
    println!(
        "result: {} sheet(s) of {} × {} mm in {} layout(s), utilization {:.1} %, {} iteration(s) in {:.1} s, seed {}",
        g.stats.sheet_count,
        s.sheet.0,
        s.sheet.1,
        g.sheets.len(),
        g.stats.utilization_net * 100.0,
        res.iterations,
        res.seconds,
        res.solution.seed
    );
    for (n, sh) in g.sheets.iter().enumerate() {
        let count = sheet_parts(sh).len();
        let mut line = format!(
            "  S{} ×{}: {count} part(s), used length {:.1} mm",
            n + 1,
            sh.repeat,
            sh.used_length
        );
        if let Some((l, w)) = sh.remnant {
            line.push_str(&format!(", remnant {l:.0} × {w:.0} mm"));
        }
        println!("{line}");
    }
    for u in &g.unplaced {
        let name = parts.get(u.item as usize).map_or("?", |p| p.name.as_str());
        println!(
            "  NOT PLACED: {name} × {}: {}",
            u.count,
            reason_text(&u.reason)
        );
    }
}

/// Writes one DXF and one PNG per sheet layout, and the manifest. Returns the files written.
fn write_outputs(
    parts: &[JobPart],
    a: &NestArgs,
    g: &GroupSolution,
    job: &str,
    out: &Path,
) -> Result<Vec<PathBuf>> {
    let s = &a.settings;
    let parts_out: Vec<PartOut> = parts
        .iter()
        .map(|p| PartOut {
            code: p.name.clone(),
            name: p.name.clone(),
            geometry: p.geometry.clone(),
        })
        .collect();
    let wopts = WriteOptions {
        version: a.version,
        contours: a.contours,
        ..WriteOptions::default()
    };
    // `--out` given: the user chose the folder, files are replaced; default folders are always new
    let policy = Overwrite::Overwrite;
    let date = today();
    let thk = if a.thickness > 0.0 {
        format!("{}", a.thickness)
    } else {
        String::new()
    };
    let geoms: Vec<_> = parts.iter().map(|p| p.geometry.clone()).collect();
    let style = Style::default();
    let mut written = Vec::new();
    let mut rows: Vec<ManifestRow> = Vec::new();
    for (n, sh) in g.sheets.iter().enumerate() {
        let placed = sheet_parts(sh);
        let sheet = SheetOut {
            width: s.sheet.0,
            height: s.sheet.1,
            placements: placed
                .iter()
                .map(|&(part, transform)| Placement {
                    part,
                    transform,
                    host: None,
                })
                .collect(),
        };
        let stem = expand_pattern(
            &a.pattern,
            &[
                ("job", job.to_string()),
                ("customer", String::new()),
                ("material", a.material.clone()),
                ("thk", thk.clone()),
                ("n", (n + 1).to_string()),
                ("count", g.sheets.len().to_string()),
                ("repeat", sh.repeat.to_string()),
                ("date", date.clone()),
            ],
        );
        let file = format!("{stem}.dxf");
        let Target::Write(path) = target_path(out, &file, policy, Path::exists) else {
            bail!("cannot choose a file name for {file}");
        };
        let w = write_sheet(&parts_out, &sheet, &wopts);
        for warn in &w.warnings {
            eprintln!("  {file}: {warn:?}");
        }
        std::fs::write(&path, &w.bytes)
            .with_context(|| format!("cannot write {}", path.display()))?;
        rows.extend(manifest_rows(
            &file,
            sh.repeat,
            &parts_out,
            &sheet,
            &a.material,
            a.thickness,
        ));
        written.push(path);
        if a.png_width > 0 {
            let labels: Vec<PlacedPart> = placed
                .iter()
                .map(|&(part, transform)| PlacedPart {
                    part,
                    transform,
                    label: (part + 1).to_string(),
                })
                .collect();
            let scene = SheetScene {
                width: s.sheet.0,
                height: s.sheet.1,
                parts: &geoms,
                placed: &labels,
            };
            let pm = render_sheet(&scene, a.png_width, &style)?;
            let pp = out.join(format!("{stem}.png"));
            std::fs::write(&pp, png(&pm)?)
                .with_context(|| format!("cannot write {}", pp.display()))?;
            written.push(pp);
        }
    }
    let mp = out.join(format!("{}_manifest.csv", expand_pattern(job, &[])));
    std::fs::write(&mp, manifest_csv(&rows))
        .with_context(|| format!("cannot write {}", mp.display()))?;
    written.push(mp);
    // part numbers in the PNGs → part names
    let legend: String = parts
        .iter()
        .enumerate()
        .map(|(i, p)| format!("{}\t{}\t{}\r\n", i + 1, p.name, p.qty))
        .collect();
    let lp = out.join("parts.txt");
    std::fs::write(&lp, format!("number\tpart\tquantity\r\n{legend}"))
        .with_context(|| format!("cannot write {}", lp.display()))?;
    written.push(lp);
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corpus(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/dxf/synthetic")
            .join(name)
    }

    fn args(out: &Path) -> NestArgs {
        NestArgs {
            settings: JobSettings {
                sheet: (1000.0, 500.0),
                ..JobSettings::default()
            },
            out: Some(out.to_path_buf()),
            job: Some("t".into()),
            material: "steel".into(),
            thickness: 2.0,
            pattern: "{job}_{material}_{thk}_S{n}_x{repeat}".into(),
            qty: Some(7),
            time: None,
            iterations: Some(30),
            seed: Some(1),
            threads: 2,
            version: DxfVersion::R2000,
            contours: ContourMode::ClosedPolylines,
            force: false,
            png_width: 400,
            open: false,
            filler: Vec::new(),
            fill_all: false,
            fill_balanced: false,
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nest-cli-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// Imports every written sheet DXF and counts its parts by name, times the repeat in the file name.
    fn pieces_in(out: &Path) -> u32 {
        let mut n = 0;
        for f in std::fs::read_dir(out).unwrap() {
            let p = f.unwrap().path();
            if p.extension().is_some_and(|e| e == "dxf") {
                let stem = p.file_stem().unwrap().to_string_lossy().to_string();
                let repeat: u32 = stem.rsplit("_x").next().unwrap().parse().unwrap();
                let fi = nest_dxf::import_bytes(
                    &std::fs::read(&p).unwrap(),
                    "sheet.dxf",
                    &nest_dxf::ImportOptions::all_auto(),
                );
                n += repeat * fi.parts.iter().map(|q| q.quantity).sum::<u32>();
            }
        }
        n
    }

    #[test]
    fn nests_a_folder_into_validated_sheets() {
        let out = temp_dir("nest");
        let files = vec![corpus("simple_rect.dxf"), corpus("plate_with_holes.dxf")];
        run(&files, &args(&out)).unwrap();
        let summary: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("nest-summary.json")).unwrap())
                .unwrap();
        assert_eq!(summary["validation_errors"], 0);
        assert_eq!(summary["placed"], 14);
        // every piece is in the written DXFs, which import cleanly
        assert_eq!(pieces_in(&out), 14);
        assert!(
            out.join("t_steel_2_S1_x1.dxf").exists() || out.join("t_steel_2_S1_x2.dxf").exists()
        );
        let manifest = std::fs::read_to_string(out.join("t_manifest.csv")).unwrap();
        assert!(manifest.contains("simple_rect"));
        assert!(manifest.contains("steel"));
        assert!(
            std::fs::read_dir(&out).unwrap().any(|f| f
                .unwrap()
                .path()
                .extension()
                .is_some_and(|e| e == "png"))
        );
        // the same seed and iteration limit give the same files
        let out2 = temp_dir("nest2");
        run(&files, &args(&out2)).unwrap();
        for f in std::fs::read_dir(&out).unwrap() {
            let p = f.unwrap().path();
            if p.extension().is_some_and(|e| e == "dxf") {
                let q = out2.join(p.file_name().unwrap());
                assert_eq!(std::fs::read(&p).unwrap(), std::fs::read(&q).unwrap());
            }
        }
        let _ = std::fs::remove_dir_all(&out);
        let _ = std::fs::remove_dir_all(&out2);
    }

    #[test]
    fn fills_the_gaps_with_filler_parts() {
        let out = temp_dir("filler");
        let mut a = args(&out);
        a.filler = vec![corpus("simple_rect.dxf")];
        a.fill_all = true;
        run(&[corpus("plate_with_holes.dxf")], &a).unwrap();
        let summary: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("nest-summary.json")).unwrap())
                .unwrap();
        assert_eq!(summary["validation_errors"], 0);
        assert_eq!(summary["placed"], 7);
        assert!(summary["filler"].as_u64().unwrap() > 0);
        assert_eq!(
            u64::from(pieces_in(&out)),
            7 + summary["filler"].as_u64().unwrap()
        );
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn default_output_folders_are_never_reused() {
        let base = temp_dir("default-out");
        std::fs::create_dir_all(base.join("nest-output")).unwrap();
        assert_eq!(default_out(&base), base.join("nest-output (2)"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn today_is_a_date() {
        let d = today();
        assert_eq!(d.len(), 10);
        assert!(d.starts_with("20"));
        assert_eq!(&d[4..5], "-");
    }
}
