//! `nest-cli`: headless front-end for testing, benchmarking and batch runs (PLAN D13).

mod corpus;
mod import_cmd;
mod render_cmd;

use clap::{Parser, Subcommand};
use std::path::PathBuf;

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
    }
    Ok(())
}
