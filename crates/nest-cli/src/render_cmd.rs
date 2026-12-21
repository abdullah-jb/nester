//! `nest-cli render <paths> --out <dir>`: imports DXF files and writes a PNG of each drawing (parts where
//! they are in the file, labelled with their part number) and a thumbnail per unique part.

use crate::import_cmd::{collect_files, options};
use anyhow::{Context, Result};
use nest_render::{PlacedPart, SheetScene, Style, png, render_sheet, render_thumbnail};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Files written for one DXF.
pub struct Rendered {
    /// Drawing image.
    pub sheet: PathBuf,
    /// Part thumbnails.
    pub thumbs: Vec<PathBuf>,
}

fn stem_of(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    nest_dxf::import::file_stem(&name).to_string()
}

/// Renders one file; images are named after `stem`.
pub fn render_file(
    path: &Path,
    stem: &str,
    out: &Path,
    width: u32,
    thumb: u32,
) -> Result<Rendered> {
    let data = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let fi = nest_dxf::import_bytes(&data, &name, &options(true));
    let parts: Vec<_> = fi.parts.iter().map(|p| p.geometry.clone()).collect();
    let placed: Vec<PlacedPart> = fi
        .parts
        .iter()
        .enumerate()
        .flat_map(|(k, p)| {
            p.instances.iter().map(move |t| PlacedPart {
                part: k,
                transform: *t,
                label: (k + 1).to_string(),
            })
        })
        .collect();
    let scene = SheetScene {
        width: 0.0,
        height: 0.0,
        parts: &parts,
        placed: &placed,
    };
    let style = Style::default();
    let pm = render_sheet(&scene, width, &style)?;
    let sheet = out.join(format!("{stem}.png"));
    std::fs::write(&sheet, png(&pm)?)
        .with_context(|| format!("cannot write {}", sheet.display()))?;
    let mut thumbs = Vec::new();
    if thumb > 0 {
        for (k, g) in parts.iter().enumerate() {
            let t = render_thumbnail(g, thumb, &style)?;
            let p = out.join(format!("{stem}-part{:02}.png", k + 1));
            std::fs::write(&p, png(&t)?)
                .with_context(|| format!("cannot write {}", p.display()))?;
            thumbs.push(p);
        }
    }
    Ok(Rendered { sheet, thumbs })
}

/// Runs the command: prints one line per file as it goes; a file that fails is reported and skipped,
/// and the command fails at the end when any file failed.
pub fn run(paths: &[PathBuf], out: &Path, width: u32, thumb: u32) -> Result<String> {
    let files = collect_files(paths)?;
    anyhow::ensure!(!files.is_empty(), "no DXF files found");
    std::fs::create_dir_all(out).with_context(|| format!("cannot create {}", out.display()))?;
    let mut used: HashSet<String> = HashSet::new();
    let mut images = 0usize;
    let mut failed = 0usize;
    for f in &files {
        // two inputs with the same name (from different folders) get distinct image names
        let base = stem_of(f);
        let mut stem = base.clone();
        let mut k = 2;
        while !used.insert(stem.to_lowercase()) {
            stem = format!("{base}-{k}");
            k += 1;
        }
        match render_file(f, &stem, out, width, thumb) {
            Ok(r) => {
                images += 1 + r.thumbs.len();
                println!(
                    "{} → {} (+{} thumbnails)",
                    f.display(),
                    r.sheet.display(),
                    r.thumbs.len()
                );
            }
            Err(e) => {
                failed += 1;
                eprintln!("{}: {e:#}", f.display());
            }
        }
    }
    println!("{images} images in {}", out.display());
    anyhow::ensure!(failed == 0, "{failed} of {} files failed", files.len());
    Ok(String::new())
}
