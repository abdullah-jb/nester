//! `nest-cli`: headless front-end for testing, benchmarking and batch runs (PLAN D13).

mod bench_cmd;
mod corpus;
mod import_cmd;
mod job {
    pub use nest_core::job::*;
}
mod nest_cmd;
mod perf_cmd;
mod render_cmd;

use clap::{Parser, Subcommand, ValueEnum};
use nest_dxf::write::{ContourMode, DxfVersion};
use nest_engine::angles::RotationMode;
use nest_engine::model::{LastSheet, Objective};
use std::path::PathBuf;
use std::time::Duration;

/// `nest.quality`: time limit of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum Quality {
    /// 5 s.
    Fast,
    /// 30 s.
    Normal,
    /// 180 s.
    Deep,
}

/// `nest.objective`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum ObjectiveArg {
    FewestSheets,
    BestRemnant,
    ShortestLength,
}

/// `nest.last_sheet` (`fill` needs filler parts, v2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum LastSheetArg {
    Compact,
    None,
}

/// `export.dxf_version`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum VersionArg {
    R12,
    R2000,
}

/// `export.contours`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum ContoursArg {
    /// One closed polyline with bulges per contour.
    Polylines,
    /// LINE and ARC entities (CIRCLE for full circles).
    LinesArcs,
}

#[derive(Parser)]
#[command(
    name = "nest-cli",
    version,
    about = "Nest: DXF nesting for laser cutting (headless tool)"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print version information of all engine crates.
    Version,
    /// Generate the synthetic DXF corpus (one file per edge case + expectations).
    GenCorpus {
        /// Output folder.
        #[arg(long, default_value = "testdata/dxf/synthetic")]
        out: PathBuf,
    },
    /// Import DXF files (or folders of DXF files) and print the import report.
    Import {
        /// DXF files or folders.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Print the reports as JSON.
        #[arg(long)]
        json: bool,
        /// Answer every question automatically (every `Ask` setting becomes `Auto`).
        #[arg(long)]
        auto: bool,
    },
    /// Render DXF files (or folders) to PNG: the drawing with part numbers, and part thumbnails.
    Render {
        /// DXF files or folders.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Output folder.
        #[arg(long, default_value = "render")]
        out: PathBuf,
        /// Image width (px).
        #[arg(long, default_value_t = 2000)]
        width: u32,
        /// Thumbnail size (px); 0 = no thumbnails.
        #[arg(long, default_value_t = 160)]
        thumb: u32,
    },
    /// Nest DXF files (or folders of DXF files) on sheets: validated DXF per sheet layout, PNG previews and
    /// a manifest. Quantities come from the files (instances found, or `_x5` style file names).
    Nest {
        /// DXF files or folders.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Output folder (default: a new `nest-output` folder next to the input).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Sheet size WIDTHxHEIGHT in mm; sheets fill up along the width.
        #[arg(long, default_value = "3000x1500", value_parser = job::parse_size)]
        sheet: (f64, f64),
        /// Number of sheets available (default: unlimited).
        #[arg(long)]
        sheets: Option<u32>,
        /// Minimum distance between parts (mm).
        #[arg(long, default_value_t = 2.0)]
        spacing: f64,
        /// Minimum distance from parts to the sheet edge (mm).
        #[arg(long, default_value_t = 5.0)]
        edge_margin: f64,
        /// Rotation: none, step90, step10, step5, step1 or custom:<degrees>.
        #[arg(long, default_value = "step90", value_parser = job::parse_rotation)]
        rotation: RotationMode,
        /// Do not add alignment angles (smart angles).
        #[arg(long)]
        no_smart_angles: bool,
        /// Allow mirrored parts.
        #[arg(long)]
        mirror: bool,
        /// Do not pair parts with large quantities.
        #[arg(long)]
        no_pairs: bool,
        /// Minimum quantity to try pairing.
        #[arg(long, default_value_t = 10)]
        pair_min_qty: u32,
        /// Objective.
        #[arg(long, value_enum, default_value = "fewest-sheets")]
        objective: ObjectiveArg,
        /// Last sheet: compact (clean remnant) or none.
        #[arg(long, value_enum, default_value = "compact")]
        last_sheet: LastSheetArg,
        /// Quality (time limit): fast 5 s, normal 30 s, deep 180 s.
        #[arg(long, value_enum, default_value = "normal")]
        quality: Quality,
        /// Time limit in seconds (overrides --quality).
        #[arg(long)]
        time: Option<f64>,
        /// Iteration limit; with a seed, the result is reproducible (then no time limit unless --time).
        #[arg(long)]
        iterations: Option<u64>,
        /// Seed (default: from the clock; printed so a run can be repeated).
        #[arg(long)]
        seed: Option<u64>,
        /// Threads (0 = logical cores - 1).
        #[arg(long, default_value_t = 0)]
        threads: usize,
        /// Filler parts (DXF files or folders) placed in the gaps after nesting.
        #[arg(long, num_args = 1..)]
        filler: Vec<PathBuf>,
        /// Fill all free space, not only the dead zones beside the useful remnant.
        #[arg(long)]
        fill_all: bool,
        /// Give every filler part a share instead of filling by priority.
        #[arg(long)]
        fill_balanced: bool,
        /// Quantity for every part instead of the one found in the files.
        #[arg(long)]
        qty: Option<u32>,
        /// Job name used in file names (default: the folder name).
        #[arg(long)]
        job: Option<String>,
        /// Material (file names and manifest).
        #[arg(long, default_value = "")]
        material: String,
        /// Thickness in mm (file names and manifest).
        #[arg(long, default_value_t = 0.0)]
        thickness: f64,
        /// File name pattern: {job} {material} {thk} {n} {count} {repeat} {date}.
        #[arg(long, default_value = "{job}_S{n}_x{repeat}")]
        pattern: String,
        /// DXF version.
        #[arg(long, value_enum, default_value = "r2000")]
        dxf_version: VersionArg,
        /// How contours are written.
        #[arg(long, value_enum, default_value = "polylines")]
        contours: ContoursArg,
        /// PNG preview width in pixels (0 = no PNG).
        #[arg(long, default_value_t = 2000)]
        png_width: u32,
        /// Write the DXFs even when the exact validation finds errors.
        #[arg(long)]
        force: bool,
        /// Open the output folder when done (Windows).
        #[arg(long)]
        open: bool,
    },
    /// Run the benchmark suite (iteration-limited, fixed seed: reproducible).
    Bench {
        /// Suite.
        #[arg(long, value_enum, default_value = "quick")]
        suite: bench_cmd::Suite,
        /// Iterations per instance (default: quick 200, full 2000).
        #[arg(long)]
        iterations: Option<u64>,
        /// Threads (0 = logical cores - 1); results do not depend on it.
        #[arg(long, default_value_t = 0)]
        threads: usize,
        /// The `testdata` folder.
        #[arg(long)]
        data: Option<PathBuf>,
        /// Write the results as JSON.
        #[arg(long)]
        json: Option<PathBuf>,
        /// Compare with a JSON baseline (regressions are warnings).
        #[arg(long)]
        baseline: Option<PathBuf>,
        /// Append the results table to a Markdown file (e.g. docs/BENCHMARKS.md).
        #[arg(long)]
        append: Option<PathBuf>,
        /// Only instances whose name contains this text.
        #[arg(long)]
        only: Option<String>,
    },
    /// Time the operations of PLAN §13 on this machine with generated parts.
    Perf {
        /// Engine threads (0 = as the app: logical cores - 1).
        #[arg(long, default_value_t = 0)]
        threads: usize,
        /// Write the results as JSON.
        #[arg(long)]
        json: Option<PathBuf>,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Version => {
            println!("nest-cli    {}", env!("CARGO_PKG_VERSION"));
            println!("nest-geom   {}", nest_geom::VERSION);
            println!("nest-dxf    {}", nest_dxf::VERSION);
            println!("nest-engine {}", nest_engine::VERSION);
            println!("nest-render {}", nest_render::VERSION);
        }
        Command::GenCorpus { out } => {
            let n = corpus::generate(&out)?;
            println!("wrote {n} corpus files to {}", out.display());
        }
        Command::Import { paths, json, auto } => {
            print!("{}", import_cmd::run(&paths, json, auto)?);
        }
        Command::Render {
            paths,
            out,
            width,
            thumb,
        } => {
            print!("{}", render_cmd::run(&paths, &out, width, thumb)?);
        }
        Command::Nest {
            paths,
            out,
            sheet,
            sheets,
            spacing,
            edge_margin,
            rotation,
            no_smart_angles,
            mirror,
            no_pairs,
            pair_min_qty,
            objective,
            last_sheet,
            quality,
            time,
            iterations,
            seed,
            threads,
            qty,
            filler,
            fill_all,
            fill_balanced,
            job,
            material,
            thickness,
            pattern,
            dxf_version,
            contours,
            png_width,
            force,
            open,
        } => {
            anyhow::ensure!(
                spacing.is_finite() && (0.0..=1000.0).contains(&spacing),
                "spacing out of range"
            );
            anyhow::ensure!(
                edge_margin.is_finite() && (0.0..=1000.0).contains(&edge_margin),
                "edge margin out of range"
            );
            let time = match (time, iterations) {
                (Some(t), _) => {
                    anyhow::ensure!(t.is_finite() && t >= 0.0, "bad time limit");
                    Some(Duration::from_secs_f64(t))
                }
                (None, Some(_)) => None,
                (None, None) => Some(Duration::from_secs(match quality {
                    Quality::Fast => 5,
                    Quality::Normal => 30,
                    Quality::Deep => 180,
                })),
            };
            let args = nest_cmd::NestArgs {
                settings: job::JobSettings {
                    sheet,
                    sheet_qty: sheets,
                    spacing,
                    edge_margin,
                    rotation,
                    smart_angles: !no_smart_angles,
                    mirror,
                    objective: match objective {
                        ObjectiveArg::FewestSheets => Objective::FewestSheets,
                        ObjectiveArg::BestRemnant => Objective::BestRemnant,
                        ObjectiveArg::ShortestLength => Objective::ShortestLength,
                    },
                    last_sheet: match last_sheet {
                        LastSheetArg::Compact => LastSheet::Compact,
                        LastSheetArg::None => LastSheet::None,
                    },
                    pairs: (!no_pairs).then_some(pair_min_qty),
                    ..job::JobSettings::default()
                },
                out,
                job,
                material,
                thickness,
                pattern,
                qty,
                time,
                iterations,
                seed,
                threads,
                version: match dxf_version {
                    VersionArg::R12 => DxfVersion::R12,
                    VersionArg::R2000 => DxfVersion::R2000,
                },
                contours: match contours {
                    ContoursArg::Polylines => ContourMode::ClosedPolylines,
                    ContoursArg::LinesArcs => ContourMode::LinesArcs,
                },
                force,
                png_width,
                open,
                filler,
                fill_all,
                fill_balanced,
            };
            nest_cmd::run(&paths, &args)?;
        }
        Command::Perf { threads, json } => {
            print!("{}", perf_cmd::run_perf(threads, json.as_deref())?);
        }
        Command::Bench {
            suite,
            iterations,
            threads,
            data,
            json,
            baseline,
            append,
            only,
        } => {
            bench_cmd::run(&bench_cmd::BenchArgs {
                suite,
                data: data.unwrap_or_else(bench_cmd::default_data),
                iterations,
                threads,
                json,
                baseline,
                append,
                only,
            })?;
        }
    }
    Ok(())
}
