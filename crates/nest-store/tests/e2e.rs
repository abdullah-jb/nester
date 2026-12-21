//! Headless end-to-end test (T3.9): scenario S1 without the UI.
//!
//! DXF files → library parts → stored job → nest (fixed seed, iteration limit) → exact validation →
//! saved nest version → library reopened → job rebuilt from the stored revisions → export → the written
//! DXFs import again with every piece in them. A second run with the same seed must give the same
//! solution (determinism).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use nest_core::model::{
    ItemRef, JobItemRecord, JobRecord, LibraryPart, NestRecord, NestStatus, NestVersion,
    PartRevision, SheetRef, StoredSolution, new_id, now_iso,
};
use nest_core::project::{ExportOptions, Job, JobItem, NestPlan, export, placed_counts};
use nest_core::recovery::AppPaths;
use nest_core::settings::AppSettings;
use nest_core::tasks::{EngineRunner, RunEvent};
use nest_engine::optimize::Limits;
use nest_engine::solution::Solution;
use nest_store::Store;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Corpus files used by the scenario, with the pieces each one must yield.
const FILES: [(&str, u32); 4] = [
    ("bracket_x12.dxf", 12),
    ("lines_arcs.dxf", 1),
    ("plate_with_holes.dxf", 1),
    ("bulges.dxf", 1),
];

/// Extra quantity given to the job lines of single-piece files.
const QTY: u32 = 3;

fn corpus(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/dxf/synthetic")
        .join(name)
}

/// Imports the corpus into the library; returns (part id, quantity) per part, in file order.
fn import_into(store: &mut Store, s: &AppSettings) -> Vec<(String, u32)> {
    let opts = s.import_options();
    let mut out = Vec::new();
    for (file, pieces) in FILES {
        let data = std::fs::read(corpus(file)).unwrap();
        let fi = nest_dxf::import_bytes(&data, file, &opts);
        assert!(!fi.parts.is_empty(), "{file}: no parts");
        let total: u32 = fi.parts.iter().map(|p| p.quantity).sum();
        assert_eq!(total, pieces, "{file}: pieces");
        for p in &fi.parts {
            let part = LibraryPart::new(&p.name);
            let rev = PartRevision::new(
                &part.id,
                1,
                p.geometry.clone(),
                p.symmetry,
                p.mirror_symmetric,
            );
            store.insert_part(&part, &rev).unwrap();
            let qty = if p.quantity > 1 { p.quantity } else { QTY };
            out.push((part.id, qty));
        }
    }
    out
}

/// The in-memory job of a stored job, rebuilt from the stored part revisions.
fn load_job(store: &Store, s: &AppSettings, job_id: &str) -> (Job, Vec<ItemRef>) {
    let (rec, items) = store.job(job_id).unwrap();
    let mut job = Job::new(s);
    job.name = rec.name.clone();
    job.seed = Some(7);
    let mut refs = Vec::new();
    for it in &items {
        let part = store.part(&it.part_id).unwrap();
        let rev = store.revision(&it.part_id, it.part_rev).unwrap();
        let uid = job.next_uid();
        let item = JobItem::new(
            uid,
            &part.name,
            &part.name,
            &rev.geometry,
            it.qty_min,
            rev.symmetry,
            rev.mirror_symmetric,
        )
        .expect("closed outline");
        job.items.push(item);
        refs.push(ItemRef {
            part_id: it.part_id.clone(),
            rev: it.part_rev,
        });
    }
    (job, refs)
}

/// The plan with the test limits (no clock: iteration limit only).
fn plan_of(job: &Job, s: &AppSettings) -> NestPlan {
    let mut plan = job.plan(s);
    plan.opts.limits = Limits {
        time: None,
        iterations: Some(40),
    };
    plan.opts.threads = 2;
    plan
}

/// Runs the plan through the same runner the GUI uses and returns the final solution.
fn run(plan: &NestPlan) -> Arc<Solution> {
    let h = EngineRunner::default().start(plan);
    loop {
        match h.events.recv_timeout(Duration::from_secs(300)).unwrap() {
            RunEvent::Finished(sol) => return sol,
            RunEvent::Failed(e) => panic!("run failed: {e:?}"),
            RunEvent::Progress { .. } | RunEvent::Improved(_) => {}
        }
    }
}

/// Imports every written sheet DXF and counts its pieces, times the repeat in the file name.
fn pieces_in(files: &[PathBuf]) -> u64 {
    let mut n = 0u64;
    for p in files {
        if p.extension().is_none_or(|e| e != "dxf") {
            continue;
        }
        let stem = p.file_stem().unwrap().to_string_lossy().to_string();
        let repeat: u64 = stem.rsplit("_x").next().unwrap().parse().unwrap();
        let fi = nest_dxf::import_bytes(
            &std::fs::read(p).unwrap(),
            "sheet.dxf",
            &nest_dxf::ImportOptions::all_auto(),
        );
        n += repeat * fi.parts.iter().map(|q| u64::from(q.quantity)).sum::<u64>();
    }
    n
}

fn errors(plan: &NestPlan, sol: &Solution) -> usize {
    plan.validate(sol).iter().map(|r| r.errors.len()).sum()
}

#[test]
fn import_nest_save_reload_export() {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::at(dir.path());
    paths.create().unwrap();
    let s = AppSettings::default();

    // 1. import into the library and store a job
    let job_id = {
        let mut store = Store::open(&paths.library()).unwrap();
        let parts = import_into(&mut store, &s);
        let job = JobRecord::new("E2E order");
        let items: Vec<JobItemRecord> = parts
            .iter()
            .enumerate()
            .map(|(i, (part_id, qty))| JobItemRecord {
                id: new_id(),
                job_id: job.id.clone(),
                part_id: part_id.clone(),
                part_rev: 1,
                material_id: None,
                qty_min: *qty,
                qty_max: *qty,
                qty_done: 0,
                priority: 0,
                settings: Default::default(),
                sort_order: i as i64,
            })
            .collect();
        store.save_job(&job, &items).unwrap();
        job.id
    };

    // 2. reopen, rebuild the job, nest, validate, save a version
    let (nest_id, first) = {
        let mut store = Store::open(&paths.library()).unwrap();
        let (job, refs) = load_job(&store, &s, &job_id);
        let expected: Vec<u64> = job.items.iter().map(|i| u64::from(i.qty)).collect();
        assert_eq!(expected.iter().sum::<u64>(), 12 + 3 * u64::from(QTY));
        let plan = plan_of(&job, &s);
        let sol = run(&plan);
        assert_eq!(errors(&plan, &sol), 0, "exact validation");
        assert!(sol.groups.iter().all(|g| g.unplaced.is_empty()));
        assert_eq!(placed_counts(&sol, job.items.len()), expected);

        let sheets = plan
            .groups
            .iter()
            .map(|g| SheetRef {
                group: g.group,
                spec: 1,
                size: job.sheet,
                material: g.material_label.clone(),
            })
            .collect();
        let nest = NestRecord {
            id: new_id(),
            job_id: job_id.clone(),
            name: "E2E nest".into(),
            status: NestStatus::Draft,
            current_version: 0,
            created_at: now_iso(),
            updated_at: now_iso(),
            archived: false,
        };
        let v = NestVersion {
            nest_id: nest.id.clone(),
            version: 0,
            settings_snapshot: json!({"nest.seed": 7}),
            solution: StoredSolution {
                solution: (*sol).clone(),
                items: refs,
                sheets,
            },
            sheet_status: vec![],
            stats: json!({"sheets": sol.groups.iter().map(|g| g.sheets.len()).sum::<usize>()}),
            thumbnail: None,
            note: String::new(),
            created_at: now_iso(),
        };
        assert_eq!(store.save_nest_version(&nest, &v).unwrap(), 1);
        (nest.id, sol)
    };

    // 3. reopen, load the saved version, validate again and export
    let store = Store::open(&paths.library()).unwrap();
    assert!(store.integrity_check().unwrap().is_empty());
    let nests = store.nests_of_job(&job_id).unwrap();
    assert_eq!(nests.len(), 1);
    assert_eq!(nests[0].id, nest_id);
    let v = store.nest_version(&nest_id, 1).unwrap();
    assert_eq!(
        v.solution.solution, *first,
        "solution survives the round trip"
    );
    let (job, refs) = load_job(&store, &s, &job_id);
    assert_eq!(v.solution.items, refs);
    let counts = v.solution.part_counts();
    for (r, it) in refs.iter().zip(&job.items) {
        assert_eq!(counts[&r.part_id], u64::from(it.qty));
    }
    let plan = plan_of(&job, &s);
    let sol = &v.solution.solution;
    let reports = plan.validate(sol);
    assert_eq!(reports.iter().map(|r| r.errors.len()).sum::<usize>(), 0);
    let out = dir.path().join("out");
    let opts = ExportOptions::from_settings(&s, out.clone());
    let files = export(&job, &plan, sol, &reports, true, &opts).unwrap();
    let dxfs = files
        .iter()
        .filter(|f| f.extension().is_some_and(|e| e == "dxf"))
        .count();
    assert_eq!(dxfs, v.solution.layouts());
    assert!(files.iter().all(|f| f.starts_with(&out) && f.exists()));
    assert_eq!(pieces_in(&files), job.pieces());

    // 4. the same seed and iteration limit give the same solution
    let again = run(&plan);
    assert_eq!(*again, *sol, "deterministic");
    assert_files_unchanged(&files, &job, &plan, &again, dir.path());
}

/// Exporting the repeated run gives byte-identical DXFs.
fn assert_files_unchanged(
    files: &[PathBuf],
    job: &Job,
    plan: &NestPlan,
    sol: &Solution,
    dir: &Path,
) {
    let out2 = dir.join("out2");
    let s = AppSettings::default();
    let reports = plan.validate(sol);
    let files2 = export(
        job,
        plan,
        sol,
        &reports,
        true,
        &ExportOptions::from_settings(&s, out2.clone()),
    )
    .unwrap();
    assert_eq!(files.len(), files2.len());
    for (a, b) in files.iter().zip(&files2) {
        if a.extension().is_some_and(|e| e == "dxf") {
            assert_eq!(a.file_name(), b.file_name());
            assert_eq!(std::fs::read(a).unwrap(), std::fs::read(b).unwrap());
        }
    }
}
