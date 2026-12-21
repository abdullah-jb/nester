//! Store tests (T3.3): defaults in an empty library, CRUD, revisions, search speed, jobs, nests,
//! migrations and integrity.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use nest_core::layers::{LayerKind, Overrides, Preset, PromptMemory};
use nest_core::library::SheetSize;
use nest_core::model::{
    Category, ItemRef, JobItemRecord, JobRecord, LibraryPart, NestRecord, NestStatus, NestVersion,
    PartRevision, SheetRef, SheetStatus, StoredSolution, new_id, now_iso,
};
use nest_engine::model::Placement;
use nest_engine::solution::{GroupSolution, SheetLayout, Solution, Stats};
use nest_geom::{Contour, Edge, Island, P2, PartGeometry, Pose};
use nest_store::{SCHEMA_VERSION, Store, StoreError};
use serde_json::json;
use std::time::Instant;

fn rect(w: f64, h: f64) -> PartGeometry {
    let p = |x, y| P2 { x, y };
    let pts = [p(0.0, 0.0), p(w, 0.0), p(w, h), p(0.0, h)];
    let edges = (0..4)
        .map(|i| Edge::Line {
            a: pts[i],
            b: pts[(i + 1) % 4],
        })
        .collect();
    PartGeometry {
        islands: vec![Island {
            outer: Contour::new(edges),
            holes: vec![],
        }],
        ..PartGeometry::default()
    }
}

fn add_part(s: &mut Store, name: &str, tags: &[&str]) -> LibraryPart {
    let mut p = LibraryPart::new(name);
    p.tags = tags.iter().map(|t| t.to_string()).collect();
    let r = PartRevision::new(&p.id, 1, rect(100.0, 50.0), 2, true);
    s.insert_part(&p, &r).unwrap();
    p
}

#[test]
fn defaults_load_into_an_empty_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.sqlite");
    {
        let s = Store::open(&path).unwrap();
        let rep = s.open_report();
        assert_eq!((rep.from_version, rep.to_version), (0, SCHEMA_VERSION));
        assert!(rep.seeded);
        assert!(rep.backup.is_none());
        let mats = s.materials(false).unwrap();
        assert!(mats.len() > 20);
        let steel6 = mats
            .iter()
            .find(|m| m.id == "builtin-material-steel-6")
            .unwrap();
        assert_eq!(steel6.material.spacing(), 6.0, "Q9");
        assert_eq!(s.sheet_sizes().unwrap().len(), 5);
        let presets = s.presets().unwrap();
        assert_eq!(
            presets.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            ["Fast", "Normal", "Max quality", "Overnight"]
        );
        assert!(presets.iter().all(|p| p.builtin));
        let profiles = s.machine_profiles().unwrap();
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "Laser");
        assert!(s.integrity_check().unwrap().is_empty());
    }
    // reopening neither migrates nor seeds again
    let s = Store::open(&path).unwrap();
    assert_eq!(s.open_report().from_version, SCHEMA_VERSION);
    assert!(!s.open_report().seeded);
    assert_eq!(s.sheet_sizes().unwrap().len(), 5);
    assert_eq!(s.schema_version().unwrap(), SCHEMA_VERSION);
}

#[test]
fn newer_schema_is_refused_and_backups_work() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.sqlite");
    let s = Store::open(&path).unwrap();
    let b = s.backup_dir().unwrap().join("copy.sqlite");
    s.backup_to(&b).unwrap();
    assert!(s.backup_to(&b).is_err(), "never overwrites a backup");
    let copy = Store::open(&b).unwrap();
    assert_eq!(copy.presets().unwrap().len(), 4);
    s.connection()
        .execute(
            "UPDATE meta SET value = '99' WHERE key = 'schema_version'",
            [],
        )
        .unwrap();
    drop(s);
    match Store::open(&path) {
        Err(StoreError::Newer { found: 99, .. }) => {}
        other => panic!("expected Newer, got {other:?}"),
    }
}

#[test]
fn settings_tables_round_trip() {
    let mut s = Store::open_in_memory().unwrap();
    // materials: edit, archive
    let mut m = s.materials(false).unwrap()[0].clone();
    m.material.spacing_mm = Some(3.5);
    m.material.edge_mm = 7.0;
    s.save_material(&m).unwrap();
    let back = s
        .materials(false)
        .unwrap()
        .into_iter()
        .find(|x| x.id == m.id)
        .unwrap();
    assert_eq!(back.material.spacing(), 3.5);
    assert_eq!(back.material.edge_mm, 7.0);
    s.set_material_archived(&m.id, true).unwrap();
    assert!(!s.materials(false).unwrap().iter().any(|x| x.id == m.id));
    assert!(s.materials(true).unwrap().iter().any(|x| x.id == m.id));
    // presets: built-in ones are read-only; user presets can be saved and deleted
    let mut fast = s.presets().unwrap()[0].clone();
    fast.name = "Hacked".into();
    assert!(s.save_preset(&fast).is_err());
    assert!(s.delete_preset(&fast.id).is_err());
    let mut o = Overrides::new();
    o.set(LayerKind::Preset, "nest.rotation", json!("step5"))
        .unwrap();
    let mine = Preset {
        id: new_id(),
        name: "Mine".into(),
        builtin: false,
        settings: o,
    };
    s.save_preset(&mine).unwrap();
    assert_eq!(s.presets().unwrap().last().unwrap(), &mine);
    s.delete_preset(&mine.id).unwrap();
    // sheet sizes
    let extra = nest_core::model::SheetSizeRecord {
        id: new_id(),
        size: SheetSize {
            length_mm: 1000.0,
            width_mm: 500.0,
        },
        label: Some("offcut".into()),
    };
    s.save_sheet_size(&extra).unwrap();
    assert_eq!(s.sheet_sizes().unwrap()[0], extra, "smallest first");
    s.delete_sheet_size(&extra.id).unwrap();
    // prompt memory
    let mut pm = PromptMemory::new();
    pm.remember("import.sheet_border", "drop");
    s.save_prompt_memory(&pm).unwrap();
    assert_eq!(s.prompt_memory().unwrap(), pm);
    pm.reset_all();
    s.save_prompt_memory(&pm).unwrap();
    assert_eq!(s.prompt_memory().unwrap().iter().count(), 0);
}

#[test]
fn parts_revisions_and_search() {
    let mut s = Store::open_in_memory().unwrap();
    let cat = Category {
        id: new_id(),
        name: "Brackets".into(),
        parent_id: None,
    };
    s.save_category(&cat).unwrap();
    let mut p = LibraryPart::new("Bracket left");
    p.code = Some("BR-12".into());
    p.category_id = Some(cat.id.clone());
    p.tags = vec!["steel".into(), "قطعة".into()];
    let mut r = PartRevision::new(&p.id, 1, rect(120.0, 40.0), 2, true);
    r.thumbnail = Some(vec![0x89, b'P', b'N', b'G']);
    r.source_name = Some("bracket.dxf".into());
    r.source_blob = Some(b"0\nSECTION\n".repeat(100));
    s.insert_part(&p, &r).unwrap();

    let back = s.revision(&p.id, 1).unwrap();
    assert_eq!(back.geometry, r.geometry);
    assert_eq!(back.source_blob, r.source_blob);
    assert!(back.source_hash.is_some());
    assert_eq!(back.thumbnail, r.thumbnail);
    assert_eq!(s.part(&p.id).unwrap().tags, p.tags);

    // new revision: old one stays
    let r2 = PartRevision::new(&p.id, 0, rect(130.0, 40.0), 2, true);
    assert_eq!(s.add_revision(&p.id, &r2).unwrap(), 2);
    assert_eq!(s.revisions(&p.id).unwrap(), vec![1, 2]);
    assert_eq!(s.part(&p.id).unwrap().current_rev, 2);
    assert_eq!(s.revision(&p.id, 1).unwrap().geometry, r.geometry);
    assert_eq!(
        s.parts_with_signature(&r2.shape_sig).unwrap(),
        vec![p.id.clone()]
    );

    // search by prefix, code, tag (Arabic too)
    for q in ["brack", "BR-12", "br 12", "steel", "قطع", "left bra"] {
        let hits = s.search_parts(q, 10).unwrap();
        assert_eq!(hits.len(), 1, "query {q:?}");
    }
    assert!(s.search_parts("right", 10).unwrap().is_empty());
    assert!(
        s.search_parts("\" OR ' NEAR(", 10).is_ok(),
        "no FTS syntax errors"
    );
    // renaming updates the index
    let mut p2 = s.part(&p.id).unwrap();
    p2.name = "Hinge".into();
    s.update_part(&p2).unwrap();
    assert!(s.search_parts("bracket", 10).unwrap().is_empty());
    assert_eq!(s.search_parts("hinge", 10).unwrap().len(), 1);
    // archive hides
    s.set_part_archived(&p.id, true).unwrap();
    assert!(s.search_parts("hinge", 10).unwrap().is_empty());
    assert!(s.parts(false).unwrap().is_empty());
    assert_eq!(s.parts(true).unwrap().len(), 1);
    assert!(s.integrity_check().unwrap().is_empty());
    assert!(matches!(s.part("nope"), Err(StoreError::NotFound(_))));
}

#[test]
fn search_of_10000_parts_is_fast() {
    let s = Store::open_in_memory().unwrap();
    let words = [
        "bracket", "plate", "flange", "washer", "hinge", "cover", "rib", "gusset",
    ];
    s.connection().execute_batch("BEGIN").unwrap();
    for i in 0..10_000 {
        let mut p = LibraryPart::new(&format!("{} {}", words[i % words.len()], i));
        p.code = Some(format!("C{i:05}"));
        p.tags = vec![format!("customer{}", i % 37)];
        // plain rows inside one transaction (revisions are not needed for search)
        s.connection()
            .execute(
                "INSERT INTO parts(id, code, name, tags, current_rev, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 1, ?5, ?5)",
                rusqlite::params![
                    p.id,
                    p.code,
                    p.name,
                    serde_json::to_string(&p.tags).unwrap(),
                    now_iso()
                ],
            )
            .unwrap();
    }
    s.connection().execute_batch("COMMIT").unwrap();
    // "C0420" is a prefix of C04200..C04209; "customer3" also matches customer30..36
    for (q, expect) in [
        ("flange", 1250),
        ("C0420", 10),
        ("customer3", 0),
        ("gus 77", 0),
    ] {
        let t = Instant::now();
        let hits = s.search_parts(q, 100_000).unwrap();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        assert!(ms < 100.0, "search {q:?} took {ms:.1} ms");
        eprintln!("search {q:?}: {} hits in {ms:.2} ms", hits.len());
        if expect > 0 {
            assert_eq!(hits.len(), expect, "{q}");
        } else {
            assert!(!hits.is_empty(), "{q}");
        }
    }
}

fn solution(items: usize) -> Solution {
    let pl = |item: u64, x: i64| Placement {
        item,
        pose: Pose {
            x,
            y: 0,
            rot: 90_000,
            mirror: false,
        },
        locked: false,
        filler: false,
        children: vec![],
    };
    Solution {
        groups: vec![GroupSolution {
            group: 1,
            sheets: vec![
                SheetLayout {
                    spec: 1,
                    repeat: 3,
                    placements: (0..items as u64).map(|i| pl(i, i as i64 * 1000)).collect(),
                    used_length: 500.0,
                    remnant: None,
                },
                SheetLayout {
                    spec: 1,
                    repeat: 1,
                    placements: vec![pl(0, 0)],
                    used_length: 100.0,
                    remnant: Some((2800.0, 1500.0)),
                },
            ],
            unplaced: vec![],
            stats: Stats::default(),
        }],
        seed: 42,
    }
}

#[test]
fn jobs_and_nest_versions() {
    let mut s = Store::open_in_memory().unwrap();
    let a = add_part(&mut s, "A", &[]);
    let b = add_part(&mut s, "B", &[]);
    let mut job = JobRecord::new("Order 17");
    job.customer = Some("ACME".into());
    job.settings
        .set(LayerKind::Job, "nest.rotation", json!("step10"))
        .unwrap();
    let mat = s.materials(false).unwrap()[3].id.clone();
    let items: Vec<JobItemRecord> = [&a, &b]
        .iter()
        .enumerate()
        .map(|(i, p)| JobItemRecord {
            id: new_id(),
            job_id: job.id.clone(),
            part_id: p.id.clone(),
            part_rev: 1,
            material_id: Some(mat.clone()),
            qty_min: 4,
            qty_max: 4,
            qty_done: 0,
            priority: i as i32,
            settings: Overrides::new(),
            sort_order: i as i64,
        })
        .collect();
    s.save_job(&job, &items).unwrap();
    let (j2, it2) = s.job(&job.id).unwrap();
    assert_eq!(j2.name, "Order 17");
    assert_eq!(j2.settings, job.settings);
    assert_eq!(it2, items);
    // saving again replaces the items
    s.save_job(&job, &items[..1]).unwrap();
    assert_eq!(s.job(&job.id).unwrap().1.len(), 1);
    assert_eq!(s.jobs(false).unwrap().len(), 1);

    let nest = NestRecord {
        id: new_id(),
        job_id: job.id.clone(),
        name: "Order 17 – 3 mm".into(),
        status: NestStatus::Draft,
        current_version: 0,
        created_at: now_iso(),
        updated_at: now_iso(),
        archived: false,
    };
    let stored = StoredSolution {
        solution: solution(2),
        items: vec![
            ItemRef {
                part_id: a.id.clone(),
                rev: 1,
            },
            ItemRef {
                part_id: b.id.clone(),
                rev: 1,
            },
        ],
        sheets: vec![SheetRef {
            group: 1,
            spec: 1,
            size: SheetSize {
                length_mm: 3000.0,
                width_mm: 1500.0,
            },
            material: "Steel 3 mm".into(),
        }],
    };
    let v = NestVersion {
        nest_id: nest.id.clone(),
        version: 0,
        settings_snapshot: json!({"nest.rotation": "step10"}),
        solution: stored.clone(),
        sheet_status: vec![],
        stats: json!({"utilization_net": 0.81}),
        thumbnail: None,
        note: String::new(),
        created_at: now_iso(),
    };
    assert_eq!(s.save_nest_version(&nest, &v).unwrap(), 1);
    assert_eq!(s.save_nest_version(&nest, &v).unwrap(), 2);
    let n = s.nest(&nest.id).unwrap();
    assert_eq!(n.current_version, 2);
    let back = s.nest_version(&nest.id, 1).unwrap();
    assert_eq!(back.solution, stored);
    assert_eq!(back.sheet_status, vec![SheetStatus::Pending; 2]);
    assert_eq!(stored.part_counts()[&a.id], 4, "3 repeats + 1");
    assert_eq!(s.nests_with_part(&b.id).unwrap(), vec![nest.id.clone()]);
    s.set_sheet_status(&nest.id, 0, SheetStatus::Cut).unwrap();
    s.set_nest_status(&nest.id, NestStatus::PartiallyCut)
        .unwrap();
    assert_eq!(
        s.nest_version(&nest.id, 2).unwrap().sheet_status[0],
        SheetStatus::Cut
    );
    assert_eq!(
        s.nest_version(&nest.id, 1).unwrap().sheet_status[0],
        SheetStatus::Pending
    );
    assert_eq!(s.nest(&nest.id).unwrap().status, NestStatus::PartiallyCut);
    assert_eq!(s.nests_of_job(&job.id).unwrap().len(), 1);
    assert!(s.integrity_check().unwrap().is_empty());
}
