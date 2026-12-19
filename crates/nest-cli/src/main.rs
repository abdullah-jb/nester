//! `nest-cli`: headless front-end for testing, benchmarking and batch runs (PLAN D13).

use clap::{Parser, Subcommand};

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
    }
    Ok(())
}
