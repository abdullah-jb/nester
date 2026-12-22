//! The library (T6.1, T6.3–T6.6): browsing, categories, tags, renaming, deletion, saving and opening
//! nests, partial cuts, packages and restore.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use nest_core::library_ops::{JobAdd, add_to_job};
use nest_core::model::{ItemRef, LibraryPart, NestStatus, PartRevision, SheetStatus};
use nest_core::project::Job;
use nest_core::settings::{AppSettings, Rotation};
use nest_engine::engine::{EngineEvent, run};
use nest_engine::optimize::{CancelToken, Limits};
use nest_engine::solution::Solution;
use nest_geom::{Contour, Edge, Island, P2, PartGeometry};
use nest_store::library::{BatchEdit, PartQuery, PartSort, PartView};
use nest_store::nests::{NestQuery, NestStats, SaveNest, Snapshot};
use nest_store::{Store, StoreError};
use std::time::Instant;

fn rect(w: f64, h: f64) -> PartGeometry {
    let p = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].map(|(x, y)| P2::new(x, y));
    PartGeometry {
        islands: vec![Island {
            outer: Contour::new(
                (0..4)
                    .map(|i| Edge::Line {
                        a: p[i],
                        b: p[(i + 1) % 4],
                    })
                    .collect(),
            ),
            holes: vec![],
        }],
        ..PartGeometry::default()
    }
}

fn add(s: &mut Store, name: &str, w: f64, h: f64) -> String {
    let p = LibraryPart::new(name);
    let r = PartRevision::new(&p.id, 1, rect(w, h), 2, true);
    s.insert_part(&p, &r).unwrap();
    p.id
}

fn names(s: &Store, q: &PartQuery) -> Vec<String> {
    s.query_parts(q)
        .unwrap()
        .rows
        .into_iter()
        .map(|r| r.part.name)
        .collect()
}

#[test]
fn categories_tags_and_filters() {
    let mut s = Store::open_in_memory().unwrap();
    let doors = s.create_category("أبواب", None).unwrap();
    let hinges = s.create_category("Hinges", Some(&doors)).unwrap();
    assert!(s.create_category("hinges", Some(&doors)).is_err(), "unique");
    assert!(s.create_category("  ", None).is_err());
    assert!(s.move_category(&doors, Some(&hinges)).is_err(), "cycle");
    let a = add(&mut s, "bracket", 100.0, 40.0);
    let b = add(&mut s, "وصلة باب", 300.0, 200.0);
    s.batch_edit(
        std::slice::from_ref(&b),
        &BatchEdit {
            category: Some(Some(hinges.clone())),
            add_tags: vec!["steel".into(), " steel ".into()],
            ..BatchEdit::default()
        },
    )
    .unwrap();
    let q = |f: fn(&mut PartQuery)| {
        let mut q = PartQuery {
            sort: PartSort::Name,
            ..PartQuery::default()
        };
        f(&mut q);
        q
    };
    assert_eq!(names(&s, &q(|_| {})).len(), 2);
    let mut in_doors = q(|_| {});
    in_doors.category = Some(doors.clone());
    assert_eq!(names(&s, &in_doors), ["وصلة باب"], "subcategories count");
    assert_eq!(names(&s, &q(|q| q.text = "وصل".into())), ["وصلة باب"]);
    assert_eq!(
        names(&s, &q(|q| q.tag = Some("steel".into()))),
        ["وصلة باب"]
    );
    assert_eq!(names(&s, &q(|q| q.min_size = Some(200.0))), ["وصلة باب"]);
    assert_eq!(
        names(&s, &q(|q| q.view = PartView::Uncategorized)),
        ["bracket"]
    );
    assert_eq!(names(&s, &q(|q| q.used = Some(false))).len(), 2);
    assert!(names(&s, &q(|q| q.text = "%%".into())).is_empty());

    s.rename_tag("steel", Some("حديد")).unwrap();
    assert_eq!(s.all_tags().unwrap(), [("حديد".to_string(), 1)]);
    s.rename_tag("حديد", None).unwrap();
    assert!(s.all_tags().unwrap().is_empty());

    // deleting a category keeps every part and subcategory
    assert_eq!(s.delete_category(&doors).unwrap(), (0, 1));
    assert_eq!(s.category_tree().unwrap()[0].parent_id, None);
    let other = s.create_category("Other", None).unwrap();
    s.merge_category(&hinges, &other).unwrap();
    assert_eq!(
        s.part(&b).unwrap().category_id.as_deref(),
        Some(other.as_str())
    );

    // a rename creates no revision; empty names are refused
    assert!(s.rename_parts(&[(a.clone(), " ".into())]).is_err());
    s.rename_parts(&[(a.clone(), "angle".into())]).unwrap();
    assert_eq!(s.revisions(&a).unwrap(), [1]);

    // duplicate, archive, delete
    let c = s.duplicate_part(&a, "angle copy").unwrap();
    assert!(matches!(s.delete_part(&c), Err(StoreError::Invalid(_))));
    s.batch_edit(
        std::slice::from_ref(&c),
        &BatchEdit {
            archived: Some(true),
            ..BatchEdit::default()
        },
    )
    .unwrap();
    assert_eq!(
        names(&s, &q(|q| q.view = PartView::Archived)),
        ["angle copy"]
    );
    s.delete_part(&c).unwrap();
    assert!(s.integrity_check().unwrap().is_empty());
}

#[test]
fn same_shape_is_found_in_any_rotation() {
    let mut s = Store::open_in_memory().unwrap();
    let a = add(&mut s, "a", 100.0, 40.0);
    assert_eq!(s.find_same_shape(&rect(40.0, 100.0)).unwrap(), Some(a));
    assert_eq!(s.find_same_shape(&rect(100.0, 41.0)).unwrap(), None);
}

fn solve(job: &Job, s: &AppSettings) -> Solution {
    let plan = job.plan(s);
    let mut opts = plan.opts;
    opts.limits = Limits {
        time: None,
        iterations: Some(10),
    };
    opts.threads = 1;
    for ev in run(plan.requests(), opts, CancelToken::new()) {
        if let EngineEvent::Finished(mut v) = ev {
            return (*v.swap_remove(0)).clone();
        }
    }
    panic!("no result")
}

#[test]
fn nests_save_open_cut_package_and_restore() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("library.sqlite")).unwrap();
    let settings = AppSettings::default();
    let id = add(&mut store, "plate", 400.0, 300.0);
    let rev = store.revision(&id, 1).unwrap();
    let mut job = Job::new(&settings);
    job.name = "order 7".into();
    job.customer = "Abu Ali".into();
    job.seed = Some(3);
    job.sheet.length_mm = 1000.0;
    job.sheet.width_mm = 700.0;
    let a = JobAdd {
        part: ItemRef {
            part_id: id.clone(),
            rev: 1,
        },
        name: "plate",
        geometry: &rev.geometry,
        qty: 3,
        symmetry: 2,
        mirror_symmetric: true,
        defaults: Default::default(),
    };
    let uid = add_to_job(&mut job, &a).unwrap();
    assert_eq!(add_to_job(&mut job, &a), Some(uid), "adding again merges");
    assert_eq!(job.items[0].qty, 6);

    let solution = solve(&job, &settings);
    let layouts: usize = solution.groups.iter().map(|g| g.sheets.len()).sum();
    assert!(layouts >= 1);
    let req = SaveNest {
        target: None,
        name: "nest 7".into(),
        snapshot: Snapshot {
            materials: vec![settings.material(&job.material)],
            job: job.clone(),
            mirror: false,
            grain: false,
        },
        solution: solution.clone(),
        stats: NestStats {
            sheets: 2,
            utilization: 0.5,
            pieces: 6,
            materials: vec![job.material.clone()],
        },
        thumbnail: None,
    };
    let saved = store.save_nest(&req).unwrap();
    assert_eq!((saved.version, saved.parts.len()), (1, 1));
    let again = store
        .save_nest(&SaveNest {
            target: Some((saved.job_id.clone(), saved.nest_id.clone())),
            ..req.clone()
        })
        .unwrap();
    assert_eq!(again.version, 2, "every save is a new version");

    // a renamed part shows its new name in the saved nest
    store
        .rename_parts(&[(id.clone(), "base plate".into())])
        .unwrap();
    let o = store.open_nest(&saved.nest_id, None).unwrap();
    assert_eq!(o.solution, solution);
    assert_eq!(o.snapshot.job.items[0].name, "base plate");
    assert_eq!(o.snapshot.job.items[0].qty, 6);
    let plan = o.snapshot.job.plan(&settings);
    assert!(plan.validate(&o.solution).iter().all(|r| r.is_valid()));

    for word in ["ali", "base", "nest 7", "steel"] {
        let q = NestQuery {
            text: word.into(),
            ..NestQuery::default()
        };
        assert_eq!(store.list_nests(&q).unwrap().len(), 1, "{word}");
    }
    let (jobs, nests) = store.part_usage(&id).unwrap();
    assert_eq!((jobs.len(), nests.len()), (1, 1));

    // partial cut: what is left is re-nested
    let status = store
        .mark_sheet(&saved.nest_id, 0, SheetStatus::Cut)
        .unwrap();
    let left: u32 = store
        .remaining_job(&saved.nest_id)
        .unwrap()
        .job
        .items
        .iter()
        .map(|i| i.qty)
        .sum();
    let on_first = o.solution.groups[0].sheets[0].placements.len() as u32
        * o.solution.groups[0].sheets[0].repeat;
    assert_eq!(left, 6 - on_first);
    assert_eq!(
        status,
        if layouts == 1 {
            NestStatus::Cut
        } else {
            NestStatus::PartiallyCut
        }
    );

    let copy = store.duplicate_nest(&saved.nest_id, "copy").unwrap();
    assert_ne!(copy, saved.nest_id);
    store.set_nest_archived(&copy, true).unwrap();
    assert_eq!(store.list_nests(&NestQuery::default()).unwrap().len(), 1);

    // to another PC
    let pkg = dir.path().join("move.nestpkg");
    store
        .export_package(std::slice::from_ref(&saved.nest_id), &[], &pkg)
        .unwrap();
    let mut other = Store::open(&dir.path().join("other").with_extension("sqlite")).unwrap();
    let got = other.import_package(&pkg).unwrap();
    assert_eq!((got.parts, got.nests), (1, 1));
    assert_eq!(
        other.import_package(&pkg).unwrap().parts,
        0,
        "no duplicates"
    );
    let o2 = other.open_nest(&saved.nest_id, None).unwrap();
    assert_eq!(o2.solution, solution);
    assert_eq!(
        o2.sheet_status,
        store.open_nest(&saved.nest_id, None).unwrap().sheet_status
    );
    assert!(other.integrity_check().unwrap().is_empty());

    // backup and restore
    let backup = nest_store::backup::backup_now(&store).unwrap();
    add(&mut store, "later", 10.0, 10.0);
    store.restore_from(&backup).unwrap();
    assert_eq!(store.parts(true).unwrap().len(), 1);
}

#[test]
fn search_in_ten_thousand_parts_is_quick() {
    let s = Store::open_in_memory().unwrap();
    s.connection().execute_batch("BEGIN").unwrap();
    for i in 0..10_000 {
        let w = 10.0 + f64::from(i % 500);
        s.connection()
            .execute(
                "INSERT INTO parts(id, name, current_rev, created_at, updated_at)
                 VALUES (?1, ?2, 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                rusqlite::params![format!("p{i}"), format!("bracket {i}")],
            )
            .unwrap();
        s.connection()
            .execute(
                "INSERT INTO part_revisions(part_id, rev, geometry, shape_sig, symmetry,
                   mirror_symmetric, area_mm2, net_area_mm2, bbox_w_mm, bbox_h_mm, cut_length_mm,
                   pierces, created_at)
                 VALUES (?1, 1, x'00', '', 1, 0, ?2, ?2, ?3, 10, 1, 1, '')",
                rusqlite::params![format!("p{i}"), w * 10.0, w],
            )
            .unwrap();
    }
    s.connection().execute_batch("COMMIT").unwrap();
    let t = Instant::now();
    let page = s
        .query_parts(&PartQuery {
            text: "brack 99".into(),
            sort: PartSort::Name,
            ..PartQuery::default()
        })
        .unwrap();
    assert!(page.total > 0);
    let ms = t.elapsed().as_millis();
    assert!(ms < 500, "search took {ms} ms"); // target 100 ms in release
}

#[test]
fn filler_fields_are_stored() {
    let mut s = Store::open_in_memory().unwrap();
    let mut p = nest_core::model::LibraryPart::new("washer");
    p.filler_active = false;
    p.filler_max_per_sheet = Some(40);
    p.filler_needed = Some(500);
    p.filler_materials = vec!["Steel 3 mm".into()];
    let r = PartRevision::new(&p.id, 1, rect(12.0, 12.0), 2, true);
    s.insert_part(&p, &r).unwrap();
    assert_eq!(s.part(&p.id).unwrap(), p);
    p.filler_needed = None;
    p.filler_materials.clear();
    s.update_part(&p).unwrap();
    let got = s.part(&p.id).unwrap();
    assert_eq!((got.filler_needed, got.filler_materials.len()), (None, 0));
}

#[test]
fn revisions_defaults_and_versions() {
    let mut s = Store::open_in_memory().unwrap();
    let id = add(&mut s, "bracket", 100.0, 40.0);
    s.edit_part_defaults(std::slice::from_ref(&id), |d| {
        d.rotation = Some(Rotation::None);
        d.priority = 2;
    })
    .unwrap();
    // a new drawing keeps the part's settings; going back is a new revision
    let r = PartRevision::new(&id, 2, rect(120.0, 40.0), 2, true);
    s.add_revision(&id, &r).unwrap();
    assert_eq!(s.part_defaults(&id).unwrap().priority, 2);
    assert_eq!(s.restore_revision(&id, 1).unwrap(), 3);
    let list = s.revision_list(&id).unwrap();
    assert_eq!(list.iter().map(|r| r.rev).collect::<Vec<_>>(), [3, 2, 1]);
    assert_eq!(list[0].width, 100.0);
    s.edit_part_defaults(std::slice::from_ref(&id), |d| d.rotation = None)
        .unwrap();
    assert_eq!(s.part_defaults(&id).unwrap().rotation, None);
    assert_eq!(s.part_defaults(&id).unwrap().priority, 2);
}
