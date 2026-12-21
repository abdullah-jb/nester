//! `nest-cli bench --suite quick|full`: benchmark instances (ESICUP strip packing + jobs built from the
//! synthetic corpus), iteration-limited with a fixed seed so results are reproducible (PLAN §14.3).

use crate::import_cmd::{collect_files, options};
use crate::job::{JobPart, JobSettings, run_job, validate_group};
use crate::nest_cmd::{auto_threads, today};
use anyhow::{Context, Result, bail};
use nest_engine::angles::RotationMode;
use nest_engine::engine::RunOptions;
use nest_engine::model::Objective;
use nest_engine::optimize::Limits;
use nest_geom::{Contour, Island, P2, PartGeometry};
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Benchmark suite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Suite {
    /// A few instances, 200 iterations each (CI).
    Quick,
    /// Every instance, 2000 iterations each (manual or nightly).
    Full,
}

/// ESICUP instances of the quick suite.
const QUICK_ESICUP: [&str; 4] = ["shapes0", "jakobs1", "fu", "dagli"];
/// Seed of every benchmark run.
pub const BENCH_SEED: u64 = 1;
/// Relative length change below which a result counts as unchanged.
const LENGTH_TOL: f64 = 0.005;

/// One benchmark instance.
struct Instance {
    name: String,
    /// Strip packing: strip height in the instance's units and the factor to mm.
    strip: Option<(f64, f64)>,
    parts: Vec<JobPart>,
    settings: JobSettings,
}

/// Result of one instance.
#[derive(Clone, Debug, PartialEq)]
pub struct BenchResult {
    /// Instance name.
    pub name: String,
    /// `strip` or `sheets`.
    pub kind: String,
    /// Pieces to place.
    pub pieces: u64,
    /// Sheets used (1 for a strip).
    pub sheets: u32,
    /// Strip length (instance units), or used length of the last sheet (mm).
    pub length: f64,
    /// The same after the constructive phase only.
    pub first_length: f64,
    /// Sheets after the constructive phase only.
    pub first_sheets: u32,
    /// Strip density (part area / strip area up to the length), or net sheet utilization.
    pub utilization: f64,
    /// Pieces not placed.
    pub unplaced: u64,
    /// Wall time, seconds.
    pub seconds: f64,
    /// Improvement iterations.
    pub iterations: u64,
    /// The exact validator accepted the layout.
    pub valid: bool,
}

impl BenchResult {
    fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "kind": self.kind,
            "pieces": self.pieces,
            "sheets": self.sheets,
            "length": self.length,
            "first_length": self.first_length,
            "first_sheets": self.first_sheets,
            "utilization": self.utilization,
            "unplaced": self.unplaced,
            "seconds": self.seconds,
            "iterations": self.iterations,
            "valid": self.valid,
        })
    }

    fn from_json(v: &Value) -> Option<BenchResult> {
        Some(BenchResult {
            name: v.get("name")?.as_str()?.to_string(),
            kind: v.get("kind")?.as_str()?.to_string(),
            pieces: v.get("pieces")?.as_u64()?,
            sheets: u32::try_from(v.get("sheets")?.as_u64()?).ok()?,
            length: v.get("length")?.as_f64()?,
            first_length: v.get("first_length")?.as_f64()?,
            first_sheets: u32::try_from(v.get("first_sheets")?.as_u64()?).ok()?,
            utilization: v.get("utilization")?.as_f64()?,
            unplaced: v.get("unplaced")?.as_u64()?,
            seconds: v.get("seconds")?.as_f64()?,
            iterations: v.get("iterations")?.as_u64()?,
            valid: v.get("valid")?.as_bool()?,
        })
    }
}

/// Rotation mode of an ESICUP angle list (degrees): `[0]`, or evenly spaced angles from 0.
fn rotation_of(angles: &[f64]) -> Result<RotationMode> {
    if angles.len() <= 1 {
        return Ok(RotationMode::None);
    }
    let step = 360.0 / angles.len() as f64;
    let even = angles
        .iter()
        .enumerate()
        .all(|(k, a)| (a - step * k as f64).abs() < 1e-9);
    if !even {
        bail!("unsupported angle list {angles:?}");
    }
    Ok(if (step - 90.0).abs() < 1e-9 {
        RotationMode::Step90
    } else {
        RotationMode::Custom((step * 1000.0).round() as i32)
    })
}

/// Loads an ESICUP instance (jagua-rs JSON) as a strip-packing job: one long sheet, no spacing, no
/// margins, shortest length. Instances with a strip under 500 units are scaled ×10 so parts have realistic
/// sizes in mm (the result is reported in the instance's units).
fn esicup(path: &Path) -> Result<Instance> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let v: Value =
        serde_json::from_str(&text).with_context(|| format!("bad JSON {}", path.display()))?;
    let name = v
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("?")
        .to_string();
    let height = v
        .get("strip_height")
        .and_then(Value::as_f64)
        .filter(|h| *h > 0.0)
        .context("missing strip_height")?;
    let scale = if height < 500.0 { 10.0 } else { 1.0 };
    let items = v
        .get("items")
        .and_then(Value::as_array)
        .context("missing items")?;
    let mut parts = Vec::new();
    let mut rotation = None;
    let mut length = 0.0;
    for (k, it) in items.iter().enumerate() {
        let demand = it
            .get("demand")
            .and_then(Value::as_u64)
            .context("missing demand")?;
        let angles: Vec<f64> = it
            .pointer("/orientation/rotation/angles")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_else(|| vec![0.0]);
        let r = rotation_of(&angles)?;
        if rotation.is_some_and(|x| x != r) {
            bail!("{name}: items with different rotations are not supported");
        }
        rotation = Some(r);
        let pts: Vec<P2> = it
            .pointer("/shape/data")
            .and_then(Value::as_array)
            .context("missing shape data")?
            .iter()
            .filter_map(|p| {
                let p = p.as_array()?;
                Some(P2::new(
                    p.first()?.as_f64()? * scale,
                    p.get(1)?.as_f64()? * scale,
                ))
            })
            .collect();
        let mut isl = Island {
            outer: Contour::polygon(&pts),
            holes: Vec::new(),
        };
        isl.normalize();
        let g = PartGeometry {
            islands: vec![isl],
            ..PartGeometry::default()
        };
        let b = g.bbox();
        length += b.width().max(b.height()) * demand as f64;
        let qty = u32::try_from(demand).context("demand too large")?;
        let id = it.get("id").and_then(Value::as_u64).unwrap_or(k as u64);
        parts.push(
            JobPart::centred(format!("{name}-{id}"), &g, qty, 1)
                .with_context(|| format!("{name}: item {id} has no outline"))?,
        );
    }
    let h = height * scale;
    let settings = JobSettings {
        sheet: (length + h, h),
        sheet_qty: Some(1),
        spacing: 0.0,
        edge_margin: 0.0,
        rotation: rotation.unwrap_or(RotationMode::None),
        smart_angles: false,
        objective: Objective::ShortestLength,
        ..JobSettings::default()
    };
    Ok(Instance {
        name,
        strip: Some((height, scale)),
        parts,
        settings,
    })
}

/// An ESICUP instance as a multi-sheet job: square sheets with the strip height as side, fewest sheets.
fn esicup_bins(path: &Path) -> Result<Instance> {
    let mut i = esicup(path)?;
    let (h, scale) = i.strip.unwrap_or((1.0, 1.0));
    i.name.push_str("-bins");
    i.strip = None;
    i.settings.sheet = (h * scale, h * scale);
    i.settings.sheet_qty = None;
    i.settings.objective = Objective::FewestSheets;
    Ok(i)
}

/// The synthetic corpus as jobs: every part (quantity from the file, capped at 3) × `mult` on `sheet`.
fn corpus(dir: &Path, name: &str, mult: u32, sheet: (f64, f64)) -> Result<Instance> {
    let files = collect_files(&[dir.to_path_buf()])?;
    anyhow::ensure!(!files.is_empty(), "no corpus files in {}", dir.display());
    let opts = options(true);
    let mut parts = Vec::new();
    for f in files {
        let data = std::fs::read(&f).with_context(|| format!("cannot read {}", f.display()))?;
        let fname = f
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let fi = nest_dxf::import_bytes(&data, &fname, &opts);
        for p in fi.parts {
            let qty = p.quantity.clamp(1, 3) * mult;
            if let Some(mut jp) = JobPart::centred(p.name.clone(), &p.geometry, qty, p.symmetry) {
                jp.mirror_symmetric = p.mirror_symmetric;
                parts.push(jp);
            }
        }
    }
    Ok(Instance {
        name: name.into(),
        strip: None,
        parts,
        settings: JobSettings {
            sheet,
            ..JobSettings::default()
        },
    })
}

fn instances(suite: Suite, data: &Path) -> Result<Vec<Instance>> {
    let esicup_dir = data.join("bench/esicup");
    let names: Vec<String> = match suite {
        Suite::Quick => QUICK_ESICUP.iter().map(|s| (*s).to_string()).collect(),
        Suite::Full => {
            let mut v: Vec<String> = std::fs::read_dir(&esicup_dir)
                .with_context(|| format!("cannot read {}", esicup_dir.display()))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
                .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
                .collect();
            v.sort();
            v
        }
    };
    let mut out = Vec::new();
    for n in names {
        out.push(esicup(&esicup_dir.join(format!("{n}.json")))?);
    }
    let bins: &[&str] = match suite {
        Suite::Quick => &["trousers"],
        Suite::Full => &["albano", "shirts", "swim", "trousers"],
    };
    for n in bins {
        out.push(esicup_bins(&esicup_dir.join(format!("{n}.json")))?);
    }
    let synth = data.join("dxf/synthetic");
    out.push(corpus(&synth, "corpus-1x", 1, (3000.0, 1500.0))?);
    out.push(corpus(&synth, "corpus-4x", 4, (2500.0, 1250.0))?);
    Ok(out)
}

fn run_instance(inst: &Instance, iterations: u64, threads: usize) -> Result<BenchResult> {
    let opts = RunOptions {
        limits: Limits {
            time: None,
            iterations: Some(iterations),
        },
        threads,
        seed: Some(BENCH_SEED),
        ..RunOptions::default()
    };
    let area: f64 = inst
        .parts
        .iter()
        .map(|p| p.geometry.net_area() * f64::from(p.qty))
        .sum();
    let measure = |g: &nest_engine::solution::GroupSolution| -> (u32, f64, f64) {
        match inst.strip {
            Some((_, scale)) => {
                let l = g.stats.last_sheet_used_length;
                let d = if l > 0.0 {
                    area / (l * inst.settings.sheet.1)
                } else {
                    0.0
                };
                (1, l / scale, d)
            }
            None => (
                g.stats.sheet_count,
                g.stats.last_sheet_used_length,
                g.stats.utilization_net,
            ),
        }
    };
    let mut first: Option<(u32, f64)> = None;
    let res = run_job(&inst.parts, &inst.settings, opts, |sol, _| {
        if first.is_none()
            && let Some(g) = sol.groups.first()
        {
            let (s, l, _) = measure(g);
            first = Some((s, l));
        }
    })?;
    let g = res
        .solution
        .groups
        .first()
        .context("the engine returned no layout")?;
    let report = validate_group(&inst.parts, &inst.settings, g);
    let (sheets, length, utilization) = measure(g);
    let (first_sheets, first_length) = first.unwrap_or((sheets, length));
    Ok(BenchResult {
        name: inst.name.clone(),
        kind: if inst.strip.is_some() {
            "strip"
        } else {
            "sheets"
        }
        .into(),
        pieces: inst.parts.iter().map(|p| u64::from(p.qty)).sum(),
        sheets,
        length,
        first_length,
        first_sheets,
        utilization,
        unplaced: g.unplaced.iter().map(|u| u64::from(u.count)).sum(),
        seconds: res.seconds,
        iterations: res.iterations,
        valid: report.is_valid(),
    })
}

/// Markdown table of results.
pub fn table(results: &[BenchResult]) -> String {
    let mut s = String::from(
        "| Instance | Kind | Pieces | Sheets | Length (constructive → final) | Utilization | Time (s) | Iterations | Valid |\n\
         |---|---|---:|---:|---|---:|---:|---:|---|\n",
    );
    for r in results {
        let sheets = if r.first_sheets == r.sheets {
            r.sheets.to_string()
        } else {
            format!("{} → {}", r.first_sheets, r.sheets)
        };
        let _ = writeln!(
            s,
            "| {} | {} | {} | {sheets} | {:.1} → {:.1} | {:.1} % | {:.2} | {} | {} |",
            r.name,
            r.kind,
            r.pieces,
            r.first_length,
            r.length,
            r.utilization * 100.0,
            r.seconds,
            r.iterations,
            if r.valid { "yes" } else { "**NO**" }
        );
    }
    s
}

/// Regressions and improvements against a baseline: quality = (unplaced, sheets, length) with a 0.5 %
/// tolerance on length; time is flagged when 50 % slower (CI machines are noisy).
pub fn compare(results: &[BenchResult], base: &[BenchResult]) -> (Vec<String>, Vec<String>) {
    let mut worse = Vec::new();
    let mut better = Vec::new();
    for r in results {
        let Some(b) = base.iter().find(|b| b.name == r.name) else {
            continue;
        };
        let key = |x: &BenchResult| (x.unplaced, x.sheets);
        let len_worse = r.length > b.length * (1.0 + LENGTH_TOL);
        let len_better = r.length < b.length * (1.0 - LENGTH_TOL);
        if key(r) > key(b) || (key(r) == key(b) && len_worse) {
            worse.push(format!(
                "{}: {} sheet(s), length {:.1} (baseline {} sheet(s), {:.1})",
                r.name, r.sheets, r.length, b.sheets, b.length
            ));
        } else if key(r) < key(b) || len_better {
            better.push(format!(
                "{}: {} sheet(s), length {:.1} (baseline {} sheet(s), {:.1})",
                r.name, r.sheets, r.length, b.sheets, b.length
            ));
        }
        if r.seconds > b.seconds * 1.5 + 0.5 {
            worse.push(format!(
                "{}: {:.2} s (baseline {:.2} s)",
                r.name, r.seconds, b.seconds
            ));
        }
    }
    (worse, better)
}

fn load_baseline(path: &Path) -> Result<Vec<BenchResult>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let v: Value =
        serde_json::from_str(&text).with_context(|| format!("bad JSON {}", path.display()))?;
    Ok(v.get("results")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(BenchResult::from_json).collect())
        .unwrap_or_default())
}

fn git_commit() -> String {
    std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

/// Options of the `bench` command.
pub struct BenchArgs {
    /// Suite.
    pub suite: Suite,
    /// `testdata` folder.
    pub data: PathBuf,
    /// Iterations per instance (`None` = the suite's default).
    pub iterations: Option<u64>,
    /// OS threads (0 = auto; results do not depend on it).
    pub threads: usize,
    /// Write the results as JSON here.
    pub json: Option<PathBuf>,
    /// Compare with this JSON baseline.
    pub baseline: Option<PathBuf>,
    /// Append the table to this Markdown file (e.g. `docs/BENCHMARKS.md`).
    pub append: Option<PathBuf>,
    /// Only instances whose name contains this text.
    pub only: Option<String>,
}

/// Default `testdata` folder: `./testdata`, else the one in the source tree this binary was built from.
pub fn default_data() -> PathBuf {
    let local = PathBuf::from("testdata");
    if local.is_dir() {
        return local;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata")
}

/// Runs the command.
pub fn run(a: &BenchArgs) -> Result<()> {
    let iterations = a.iterations.unwrap_or(match a.suite {
        Suite::Quick => 200,
        Suite::Full => 2000,
    });
    let threads = auto_threads(a.threads);
    let mut list = instances(a.suite, &a.data)?;
    if let Some(f) = &a.only {
        list.retain(|i| i.name.contains(f.as_str()));
    }
    anyhow::ensure!(!list.is_empty(), "no instance selected");
    let mut results = Vec::new();
    for inst in &list {
        let r = run_instance(inst, iterations, threads)?;
        eprintln!(
            "{:<12} {} pieces: {} sheet(s), length {:.1} → {:.1}, {:.1} %, {:.2} s{}",
            r.name,
            r.pieces,
            r.sheets,
            r.first_length,
            r.length,
            r.utilization * 100.0,
            r.seconds,
            if r.valid { "" } else { "  INVALID" }
        );
        results.push(r);
    }
    let suite = format!("{:?}", a.suite).to_lowercase();
    let tbl = table(&results);
    println!("{tbl}");
    let ci = std::env::var("GITHUB_ACTIONS").is_ok_and(|v| v == "true");
    if let Some(b) = &a.baseline {
        let base = load_baseline(b)?;
        let (worse, better) = compare(&results, &base);
        for w in &worse {
            if ci {
                println!("::warning title=Benchmark regression::{w}");
            } else {
                println!("REGRESSION: {w}");
            }
        }
        for b in &better {
            println!("better: {b}");
        }
        if worse.is_empty() {
            println!("no regression against {}", b.display());
        }
    }
    if let Some(p) = &a.json {
        let v = json!({
            "suite": suite,
            "iterations": iterations,
            "seed": BENCH_SEED,
            "date": today(),
            "commit": git_commit(),
            "results": results.iter().map(BenchResult::to_json).collect::<Vec<_>>(),
        });
        std::fs::write(p, serde_json::to_string_pretty(&v)? + "\n")
            .with_context(|| format!("cannot write {}", p.display()))?;
    }
    if let Some(p) = &a.append {
        let mut md = std::fs::read_to_string(p).unwrap_or_default();
        if !md.ends_with('\n') {
            md.push('\n');
        }
        let _ = write!(
            md,
            "\n### `bench --suite {suite}` · {} · commit {} · {iterations} iterations, seed {BENCH_SEED}, {threads} thread(s)\n\n{tbl}",
            today(),
            git_commit()
        );
        std::fs::write(p, md).with_context(|| format!("cannot write {}", p.display()))?;
    }
    let bad: Vec<&str> = results
        .iter()
        .filter(|r| !r.valid || r.unplaced > 0)
        .map(|r| r.name.as_str())
        .collect();
    if !bad.is_empty() {
        bail!("invalid or incomplete layouts: {}", bad.join(", "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(name: &str, sheets: u32, length: f64, seconds: f64) -> BenchResult {
        BenchResult {
            name: name.into(),
            kind: "strip".into(),
            pieces: 10,
            sheets,
            length,
            first_length: length,
            first_sheets: sheets,
            utilization: 0.8,
            unplaced: 0,
            seconds,
            iterations: 200,
            valid: true,
        }
    }

    #[test]
    fn rotation_lists() {
        assert_eq!(rotation_of(&[0.0]).ok(), Some(RotationMode::None));
        assert_eq!(
            rotation_of(&[0.0, 180.0]).ok(),
            Some(RotationMode::Custom(180_000))
        );
        assert_eq!(
            rotation_of(&[0.0, 90.0, 180.0, 270.0]).ok(),
            Some(RotationMode::Step90)
        );
        assert!(rotation_of(&[0.0, 45.0]).is_err());
    }

    #[test]
    fn regressions_and_improvements() {
        let base = vec![
            r("a", 1, 100.0, 1.0),
            r("b", 2, 100.0, 1.0),
            r("c", 1, 100.0, 1.0),
        ];
        let now = vec![
            r("a", 1, 100.3, 1.0), // within tolerance
            r("b", 3, 50.0, 1.0),  // one more sheet: worse
            r("c", 1, 90.0, 3.0),  // shorter but much slower
            r("new", 1, 1.0, 1.0), // not in the baseline
        ];
        let (worse, better) = compare(&now, &base);
        assert_eq!(worse.len(), 2, "{worse:?}");
        assert!(worse[0].starts_with("b:"));
        assert!(worse[1].starts_with("c:"));
        assert_eq!(better.len(), 1);
        assert!(better[0].starts_with("c:"));
    }

    #[test]
    fn json_round_trip() {
        let x = r("a", 2, 123.5, 0.25);
        assert_eq!(BenchResult::from_json(&x.to_json()), Some(x));
    }

    #[test]
    fn esicup_instances_load() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/bench/esicup");
        let i = esicup(&dir.join("shapes0.json")).unwrap();
        assert_eq!(i.parts.iter().map(|p| p.qty).sum::<u32>(), 43);
        assert_eq!(i.settings.rotation, RotationMode::None);
        assert_eq!(i.strip, Some((40.004, 10.0)));
        let i = esicup(&dir.join("albano.json")).unwrap();
        assert_eq!(i.settings.rotation, RotationMode::Custom(180_000));
        assert_eq!(i.strip, Some((4900.0, 1.0)));
    }
}
