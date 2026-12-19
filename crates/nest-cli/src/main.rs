//! `nest-cli`: headless front-end for testing, benchmarking and batch runs (PLAN D13).

mod corpus;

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
    }
    Ok(())
}
