//! `nest-cli perf`: times the operations of PLAN §13 on the machine it runs on, through the same calls the
//! app makes (import → job → plan → engine → exact check → export → dragging a part).
//!
//! The inputs are generated: 100 DXF files of typical laser parts (plates with holes, brackets, gussets,
//! flanges, slotted plates), 50 of them used ten times each. Two jobs are run: **typical** (parts of
//! 180–720 mm, about 20 sheets) and **small parts** (a quarter of that size, many parts per sheet).
//! Canvas frame rate and cold start need the window and are not measured here.

use anyhow::{Context, Result};
use nest_core::edit::Editor;
use nest_core::library::Quality;
use nest_core::project::{ExportOptions, Job, JobItem, export};
use nest_core::settings::AppSettings;
use nest_dxf::write::{PartOut, Placement, SheetOut, WriteOptions, write_sheet};
use nest_engine::engine::{EngineEvent, run};
use nest_engine::optimize::CancelToken;
use nest_geom::{Affine2, Contour, Edge, Island, P2, PartGeometry};
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

/// DXF files imported.
const FILES: usize = 100;
/// Distinct parts of a job.
const UNIQUE: usize = 50;
/// Copies of each part.
const QTY: u32 = 10;

fn circle_holes(centres: &[(f64, f64)], r: f64) -> Vec<Contour> {
    centres
        .iter()
        .map(|&(x, y)| Contour::circle(P2::new(x, y), r))
        .collect()
}

fn polygon(pts: &[(f64, f64)]) -> Contour {
    Contour::polygon(&pts.iter().map(|&(x, y)| P2::new(x, y)).collect::<Vec<_>>())
}

/// The `k`-th typical part (`k < FILES`), `s` mm long. `k % 5` picks the family.
fn part(k: usize, s: f64) -> PartGeometry {
    let (outer, holes) = match k % 5 {
        0 => {
            let (w, h) = (s, s * 0.6);
            let m = s * 0.1;
            (
                polygon(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]),
                circle_holes(&[(m, m), (w - m, m), (w - m, h - m), (m, h - m)], s * 0.03),
            )
        }
        1 => {
            let (w, h, t) = (s, s * 0.8, s * 0.3);
            (
                polygon(&[(0.0, 0.0), (w, 0.0), (w, t), (t, t), (t, h), (0.0, h)]),
                circle_holes(&[(w - t / 2.0, t / 2.0), (t / 2.0, h - t / 2.0)], t * 0.2),
            )
        }
        2 => {
            let (w, h, c) = (s * 0.8, s * 0.7, s * 0.08);
            (
                polygon(&[(0.0, 0.0), (w, 0.0), (w, c), (c, h), (0.0, h)]),
                circle_holes(&[(w * 0.25, h * 0.25)], s * 0.06),
            )
        }
        3 => {
            let r = s * 0.32;
            let bolts: Vec<(f64, f64)> = (0..6)
                .map(|i| {
                    let a = f64::from(i) * std::f64::consts::FRAC_PI_3;
                    (r + r * 0.72 * a.cos(), r + r * 0.72 * a.sin())
                })
                .collect();
            let mut holes = circle_holes(&bolts, r * 0.09);
            holes.push(Contour::circle(P2::new(r, r), r * 0.4));
            (Contour::circle(P2::new(r, r), r), holes)
        }
        _ => {
            // obround: two semicircles joined by straight sides
            let (w, h) = (s, s * 0.35);
            let r = h / 2.0;
            let outer = Contour::new(vec![
                Edge::line(P2::new(r, 0.0), P2::new(w - r, 0.0)),
                Edge::from_bulge(P2::new(w - r, 0.0), P2::new(w - r, h), 1.0),
                Edge::line(P2::new(w - r, h), P2::new(r, h)),
                Edge::from_bulge(P2::new(r, h), P2::new(r, 0.0), 1.0),
            ]);
            (
                outer,
                circle_holes(&[(r, r), (w / 2.0, r), (w - r, r)], h * 0.2),
            )
        }
    };
    let mut island = Island { outer, holes };
    island.normalize();
    PartGeometry {
        islands: vec![island],
        ..PartGeometry::default()
    }
}

/// Length of part `k`: 180 to 720 mm, spread evenly over each family.
fn size(k: usize) -> f64 {
    180.0 + 540.0 * ((k / 5) % 20) as f64 / 19.0
}

/// Writes the input files (one part each), `s × scale` mm.
fn write_inputs(dir: &Path, scale: f64) -> Result<Vec<std::path::PathBuf>> {
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let mut out = Vec::with_capacity(FILES);
    for k in 0..FILES {
        let parts = [PartOut {
            code: format!("p{k:03}"),
            name: format!("p{k:03}"),
            geometry: part(k, size(k) * scale),
        }];
        let sheet = SheetOut {
            width: 2000.0,
            height: 2000.0,
            placements: vec![Placement {
                part: 0,
                transform: Affine2::translate(10.0, 10.0),
                host: None,
            }],
        };
        let path = dir.join(format!("p{k:03}.dxf"));
        std::fs::write(
            &path,
            write_sheet(&parts, &sheet, &WriteOptions::default()).bytes,
        )
        .with_context(|| format!("cannot write {}", path.display()))?;
        out.push(path);
    }
    Ok(out)
}

/// Times of one job.
struct JobTimes {
    name: &'static str,
    import_s: f64,
    first_s: f64,
    total_s: f64,
    check_s: f64,
    export_s: f64,
    sheets: u32,
    unplaced: u64,
    utilization: f64,
    last_used_mm: f64,
    errors: usize,
    /// Parts on the fullest sheet.
    busiest: usize,
    index_ms: f64,
    drag_ms: f64,
    drag_group_ms: f64,
}

fn job_times(dir: &Path, name: &'static str, scale: f64, threads: usize) -> Result<JobTimes> {
    let files = write_inputs(&dir.join(name), scale)?;
    let opts = crate::import_cmd::options(true);

    let t = Instant::now();
    let mut imported = Vec::with_capacity(files.len());
    for f in &files {
        let data = std::fs::read(f).with_context(|| format!("cannot read {}", f.display()))?;
        imported.push(nest_dxf::import_bytes(&data, "part.dxf", &opts));
    }
    let import_s = t.elapsed().as_secs_f64();

    let mut settings = AppSettings::default();
    settings.nest.threads = u32::try_from(threads).unwrap_or(0);
    let mut job = Job::new(&settings);
    job.quality = Quality::Fast;
    job.seed = Some(1);
    // every second file: ten parts of each family
    for (k, file) in imported.iter().enumerate().step_by(FILES / UNIQUE) {
        let p = file.parts.first().context("a generated file has no part")?;
        let uid = job.next_uid();
        let item = JobItem::new(
            uid,
            &format!("p{k:03}"),
            "perf",
            &p.geometry,
            QTY,
            p.symmetry,
            p.mirror_symmetric,
        );
        job.items
            .push(item.context("a generated part has no outline")?);
    }

    let t = Instant::now();
    let plan = job.plan(&settings);
    let rx = run(plan.requests(), plan.opts, CancelToken::new());
    let mut first_s = None;
    let mut solution = None;
    for ev in rx {
        match ev {
            EngineEvent::Improved(_) => {
                first_s.get_or_insert_with(|| t.elapsed().as_secs_f64());
            }
            EngineEvent::Finished(sols) => solution = sols.into_iter().next(),
            EngineEvent::Failed(e) => anyhow::bail!("nesting failed: {e}"),
            EngineEvent::Progress { .. } => {}
        }
    }
    let total_s = t.elapsed().as_secs_f64();
    let solution = solution.context("the engine returned no solution")?;

    let t = Instant::now();
    let reports = plan.validate(&solution);
    let check_s = t.elapsed().as_secs_f64();

    let out = dir.join(format!("{name}-out"));
    let t = Instant::now();
    let export_options = ExportOptions::from_settings(&settings, out);
    let export_options = ExportOptions {
        png_width: 0,
        ..export_options
    };
    export(&job, &plan, &solution, &reports, false, &export_options)?;
    let export_s = t.elapsed().as_secs_f64();

    // dragging on the fullest sheet: build the index once (drag start), then test positions
    let (group, sheet, busiest) = solution
        .groups
        .iter()
        .enumerate()
        .flat_map(|(g, gs)| {
            gs.sheets
                .iter()
                .enumerate()
                .map(move |(s, sh)| (g, s, sh.placements.len()))
        })
        .max_by_key(|x| x.2)
        .context("no sheets")?;
    // as the app: the editor is made at the first drag after the run
    let t = Instant::now();
    let editor = Editor::new(&plan);
    let index = editor.index(&solution, group, sheet)?;
    let index_ms = t.elapsed().as_secs_f64() * 1000.0;
    let drag = |moving: &[usize]| {
        let mut worst: f64 = 0.0;
        for k in 0..200i64 {
            let (dx, dy) = ((k % 20 - 10) * 7_300, (k / 20 - 5) * 9_100);
            let t = Instant::now();
            let _ = index.collisions(moving, dx, dy);
            let _ = index.snap(moving, dx, dy, 5_000);
            worst = worst.max(t.elapsed().as_secs_f64() * 1000.0);
        }
        worst
    };
    let drag_ms = drag(&[0]);
    let group_of_parts: Vec<usize> = (0..busiest.min(20)).collect();
    let drag_group_ms = drag(&group_of_parts);

    let g = solution.groups.iter();
    Ok(JobTimes {
        name,
        import_s,
        first_s: first_s.unwrap_or(total_s),
        total_s,
        check_s,
        export_s,
        sheets: g.clone().map(|g| g.stats.sheet_count).sum(),
        unplaced: g
            .clone()
            .flat_map(|g| &g.unplaced)
            .map(|u| u64::from(u.count))
            .sum(),
        utilization: {
            let (net, area) = g.fold((0.0, 0.0), |a, g| {
                (a.0 + g.stats.net_part_area, a.1 + g.stats.sheet_area)
            });
            if area > 0.0 { net / area } else { 0.0 }
        },
        errors: reports.iter().map(|r| r.errors.len()).sum(),
        last_used_mm: solution
            .groups
            .last()
            .and_then(|g| g.sheets.last())
            .map_or(0.0, |s| s.used_length),
        busiest,
        index_ms,
        drag_ms,
        drag_group_ms,
    })
}

/// Peak memory of this process, MB (`None` where it cannot be read).
fn peak_memory_mb() -> Option<f64> {
    if cfg!(target_os = "linux") {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
        let kb: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kb / 1024.0)
    } else if cfg!(windows) {
        let script = format!("(Get-Process -Id {}).PeakWorkingSet64", std::process::id());
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .ok()?;
        let bytes: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
        Some(bytes / (1024.0 * 1024.0))
    } else {
        None
    }
}

/// Runs the measurements and returns the report as Markdown (and writes JSON when asked).
pub fn run_perf(threads: usize, json_file: Option<&Path>) -> Result<String> {
    let dir = std::env::temp_dir().join(format!("nest-perf-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let jobs = [("typical", 1.0), ("small-parts", 0.25)]
        .into_iter()
        .map(|(name, scale)| job_times(&dir, name, scale, threads))
        .collect::<Result<Vec<_>>>();
    let _ = std::fs::remove_dir_all(&dir);
    let jobs = jobs?;
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let memory = peak_memory_mb();

    let mut s = String::new();
    let used = if threads == 0 {
        "as the app (one core left free)".to_string()
    } else {
        threads.to_string()
    };
    let _ = writeln!(s, "Logical cores: {cores}, engine threads: {used}.");
    let _ = writeln!(
        s,
        "Job: {UNIQUE} parts × {QTY} = {} pieces, 90° rotation, Fast quality, default material.\n",
        UNIQUE * QTY as usize
    );
    let _ = writeln!(s, "| Operation (PLAN §13 target) | Typical | Small parts |");
    let _ = writeln!(s, "|---|---:|---:|");
    let mut row = |name: &str, f: &dyn Fn(&JobTimes) -> String| {
        let _ = writeln!(s, "| {name} | {} | {} |", f(&jobs[0]), f(&jobs[1]));
    };
    row("Import 100 DXF files (≤ 3 s)", &|j| {
        format!("{:.2} s", j.import_s)
    });
    row("First complete result (≤ 2 s)", &|j| {
        format!("{:.2} s", j.first_s)
    });
    row("Fast quality finishes (≤ 5 s)", &|j| {
        format!("{:.2} s", j.total_s)
    });
    row("Sheets", &|j| j.sheets.to_string());
    row("Used length of the last sheet", &|j| {
        format!("{:.0} mm", j.last_used_mm)
    });
    row("Pieces not placed", &|j| j.unplaced.to_string());
    row("Utilization", &|j| {
        format!("{:.1} %", j.utilization * 100.0)
    });
    row("Exact check of all sheets (≤ 1 s)", &|j| {
        format!("{:.2} s", j.check_s)
    });
    row("Check errors", &|j| j.errors.to_string());
    row("Export DXF + manifest (≤ 1 s)", &|j| {
        format!("{:.2} s", j.export_s)
    });
    row("Parts on the fullest sheet", &|j| j.busiest.to_string());
    row("Drag start on that sheet", &|j| {
        format!("{:.1} ms", j.index_ms)
    });
    row("Drag one part, worst step (≤ 16 ms)", &|j| {
        format!("{:.1} ms", j.drag_ms)
    });
    row("Drag 20 parts, worst step (≤ 16 ms)", &|j| {
        format!("{:.1} ms", j.drag_group_ms)
    });
    let _ = writeln!(
        s,
        "\nPeak memory (≤ 1 GB): {}",
        memory.map_or("not measured".to_string(), |m| format!("{m:.0} MB"))
    );

    if let Some(path) = json_file {
        let all: Vec<Value> = jobs
            .iter()
            .map(|j| {
                json!({
                    "job": j.name,
                    "import_s": j.import_s,
                    "first_result_s": j.first_s,
                    "fast_total_s": j.total_s,
                    "sheets": j.sheets,
                    "last_used_mm": j.last_used_mm,
                    "unplaced": j.unplaced,
                    "utilization": j.utilization,
                    "check_s": j.check_s,
                    "check_errors": j.errors,
                    "export_s": j.export_s,
                    "busiest_sheet_parts": j.busiest,
                    "drag_start_ms": j.index_ms,
                    "drag_one_ms": j.drag_ms,
                    "drag_group_ms": j.drag_group_ms,
                })
            })
            .collect();
        let v =
            json!({ "cores": cores, "threads": threads, "peak_memory_mb": memory, "jobs": all });
        std::fs::write(path, format!("{v:#}\n"))
            .with_context(|| format!("cannot write {}", path.display()))?;
    }
    anyhow::ensure!(
        jobs.iter().all(|j| j.errors == 0),
        "the exact check found errors:\n{s}"
    );
    Ok(s)
}
