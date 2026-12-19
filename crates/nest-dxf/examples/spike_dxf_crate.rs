//! T0.3 spike: how well does the `dxf` crate (0.6) read our corpus?
//!
//! Run: `cargo run --release -p nest-dxf --example spike_dxf_crate`
//! Prints a coverage table used by ADR-001. Kept as an example (not part of the library).

use dxf::Drawing;
use dxf::entities::EntityType;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/dxf/synthetic");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .map(|r| {
            r.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "dxf"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    println!("| file | result | entities (type:count) | notes |");
    println!("|---|---|---|---|");
    for f in &files {
        let name = f
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let bytes = std::fs::read(f).unwrap_or_default();
        let res = std::panic::catch_unwind(|| Drawing::load(&mut bytes.as_slice()));
        match res {
            Err(_) => println!("| {name} | PANIC | | |"),
            Ok(Err(e)) => println!(
                "| {name} | error | | {} |",
                e.to_string()
                    .replace('|', "/")
                    .chars()
                    .take(90)
                    .collect::<String>()
            ),
            Ok(Ok(d)) => {
                let mut counts: BTreeMap<String, usize> = BTreeMap::new();
                let mut notes = Vec::new();
                for e in d.entities() {
                    let k = format!("{:?}", e.specific)
                        .split(['(', ' ', '{'])
                        .next()
                        .unwrap_or("?")
                        .to_string();
                    *counts.entry(k).or_default() += 1;
                    match &e.specific {
                        EntityType::Arc(a) if a.normal.z < 0.0 => {
                            notes.push(format!("arc normal z={}", a.normal.z))
                        }
                        EntityType::Circle(c) if c.normal.z != 1.0 => notes.push(format!(
                            "circle normal=({},{},{})",
                            c.normal.x, c.normal.y, c.normal.z
                        )),
                        EntityType::LwPolyline(p) if p.vertices.iter().any(|v| v.bulge != 0.0) => {
                            notes.push("bulges ok".into())
                        }
                        EntityType::Polyline(p) if p.vertices().any(|v| v.bulge != 0.0) => {
                            notes.push("R12 vertex bulges ok".into())
                        }
                        EntityType::Text(t) if !t.value.is_ascii() => {
                            notes.push(format!("text={:?}", t.value))
                        }
                        EntityType::MText(t) => notes.push(format!("mtext raw={:?}", t.text)),
                        EntityType::Insert(i) if i.column_count > 1 || i.row_count > 1 => {
                            notes.push(format!("minsert {}x{}", i.column_count, i.row_count))
                        }
                        EntityType::Insert(i) if i.x_scale_factor < 0.0 => {
                            notes.push("mirrored insert ok".into())
                        }
                        EntityType::Spline(s) => notes.push(format!(
                            "spline deg {} ctrl {} knots {}",
                            s.degree_of_curve,
                            s.control_points.len(),
                            s.knot_values.len()
                        )),
                        EntityType::Ellipse(_) => notes.push("ellipse ok".into()),
                        _ => {}
                    }
                }
                notes.sort();
                notes.dedup();
                let ents: Vec<String> = counts.iter().map(|(k, v)| format!("{k}:{v}")).collect();
                let blocks = d.blocks().count();
                if blocks > 0 {
                    notes.push(format!("{blocks} blocks"));
                }
                notes.push(format!("INSUNITS={:?}", d.header.default_drawing_units));
                println!(
                    "| {name} | ok | {} | {} |",
                    ents.join(" "),
                    notes.join("; ")
                );
            }
        }
    }

    // Robustness: every prefix truncation of every file must not panic.
    let mut panics = 0usize;
    let mut runs = 0usize;
    for f in &files {
        let bytes = std::fs::read(f).unwrap_or_default();
        let step = (bytes.len() / 50).max(1);
        for cut in (0..bytes.len()).step_by(step) {
            runs += 1;
            let part = bytes[..cut].to_vec();
            if std::panic::catch_unwind(move || {
                let _ = Drawing::load(&mut part.as_slice());
            })
            .is_err()
            {
                panics += 1;
            }
        }
    }
    println!("\ntruncation robustness: {panics} panics in {runs} loads");

    // Speed: a large synthetic file (arranged sheet repeated).
    let big = std::fs::read_to_string(dir.join("arranged_with_border.dxf")).unwrap_or_default();
    let start = big.find("ENTITIES").unwrap_or(0);
    let body_start = big[start..].find("  0\n").map(|i| start + i).unwrap_or(0);
    let body_end = big.rfind("  0\nENDSEC").unwrap_or(big.len());
    let body = &big[body_start..body_end];
    let mut huge = String::from(&big[..body_start]);
    for _ in 0..400 {
        huge.push_str(body);
    }
    huge.push_str(&big[body_end..]);
    let t = Instant::now();
    let d = Drawing::load(&mut huge.as_bytes());
    let n = d.as_ref().map(|d| d.entities().count()).unwrap_or(0);
    println!(
        "speed: {:.1} MB, {n} entities in {:?}",
        huge.len() as f64 / 1e6,
        t.elapsed()
    );
}
