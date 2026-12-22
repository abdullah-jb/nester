//! Jobs and nests as the app uses them (PLAN §11.10.5, T6.3, T6.4): save the open job with its
//! layout as a new nest version, open it again exactly, list, rename, duplicate and archive nests, and
//! re-nest what is left after a partial cut.

use crate::{Result, Store, StoreError};
use nest_core::job::{JobPart, sheet_parts};
use nest_core::library::Material;
use nest_core::model::{
    Id, ItemRef, JobItemRecord, JobRecord, LibraryPart, NestRecord, NestStatus, NestVersion,
    PartRevision, SheetRef, SheetStatus, StoredSolution, new_id, now_iso,
};
use nest_core::project::{ItemMetrics, Job};
use nest_engine::solution::Solution;
use nest_geom::PartGeometry;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// One saved version of a nest.
#[derive(Clone, Debug, PartialEq)]
pub struct VersionInfo {
    /// Version number.
    pub version: u32,
    /// When it was saved.
    pub created_at: String,
    /// Sheets and use.
    pub stats: NestStats,
}

/// What a nest version remembers besides the layout (R8): the job (geometry left out, it lives in the
/// part revisions) and the materials and options it was nested with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// The job.
    pub job: Job,
    /// Materials used by the job.
    pub materials: Vec<Material>,
    /// `features.mirror` at nest time.
    pub mirror: bool,
    /// `features.grain` at nest time.
    pub grain: bool,
}

/// Everything to save.
#[derive(Clone, Debug)]
pub struct SaveNest {
    /// Existing (job, nest) to add a version to; `None` creates both.
    pub target: Option<(Id, Id)>,
    /// Nest name.
    pub name: String,
    /// Job, materials and options.
    pub snapshot: Snapshot,
    /// The layout; item ids are indices into the job's items.
    pub solution: Solution,
    /// Summary shown in the nest list.
    pub stats: NestStats,
    /// PNG of the first sheet.
    pub thumbnail: Option<Vec<u8>>,
}

/// Summary of one version.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NestStats {
    /// Sheets to cut (repeats counted).
    pub sheets: u64,
    /// Net utilization, 0..1.
    pub utilization: f64,
    /// Pieces placed.
    pub pieces: u64,
    /// Material labels.
    pub materials: Vec<String>,
}

/// The result of a save.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    /// Job.
    pub job_id: Id,
    /// Nest.
    pub nest_id: Id,
    /// New version.
    pub version: u32,
    /// Library part of every job line, in job order (parts not yet in the library were added).
    pub parts: Vec<ItemRef>,
}

/// A nest opened from the library.
#[derive(Clone, Debug)]
pub struct OpenedNest {
    /// The record.
    pub nest: NestRecord,
    /// Version opened.
    pub version: u32,
    /// Job (current part names, the stored revisions' geometry), materials and options.
    pub snapshot: Snapshot,
    /// The layout.
    pub solution: Solution,
    /// Per sheet layout.
    pub sheet_status: Vec<SheetStatus>,
    /// Job lines whose part has a newer revision now: (uid, newer revision) (S6).
    pub newer: Vec<(u64, u32)>,
}

/// One line of the nests library.
#[derive(Clone, Debug, PartialEq)]
pub struct NestRow {
    /// The record.
    pub nest: NestRecord,
    /// Customer.
    pub customer: String,
    /// Summary of the current version.
    pub stats: NestStats,
    /// PNG thumbnail.
    pub thumbnail: Option<Vec<u8>>,
}

/// Nest list filters; all combine.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NestQuery {
    /// Words in the nest name, customer, material, date or part names.
    pub text: String,
    /// Only this status.
    pub status: Option<NestStatus>,
    /// Show archived nests instead.
    pub archived: bool,
}

fn empty_geometry() -> Arc<PartGeometry> {
    Arc::new(PartGeometry::default())
}

impl Store {
    /// Adds the part of a job line to the library (or finds the same shape there).
    fn part_of_line(&mut self, it: &nest_core::project::JobItem) -> Result<ItemRef> {
        if let Some(r) = &it.part
            && self.revision(&r.part_id, r.rev).is_ok()
        {
            return Ok(r.clone());
        }
        if let Some(id) = self.find_same_shape(&it.geometry)? {
            let rev = self.part(&id)?.current_rev;
            return Ok(ItemRef { part_id: id, rev });
        }
        let part = LibraryPart::new(&it.name);
        let mut rev = PartRevision::new(
            &part.id,
            1,
            (*it.geometry).clone(),
            it.symmetry,
            it.mirror_symmetric,
        );
        rev.source_name = Some(it.source.clone());
        self.insert_part(&part, &rev)?;
        Ok(ItemRef {
            part_id: part.id,
            rev: 1,
        })
    }

    /// Saves the job and a new version of its nest (Ctrl+S). The old versions stay.
    pub fn save_nest(&mut self, req: &SaveNest) -> Result<Saved> {
        let job = &req.snapshot.job;
        let parts: Vec<ItemRef> = job
            .items
            .iter()
            .map(|it| self.part_of_line(it))
            .collect::<Result<_>>()?;
        let (job_id, nest_id) = req.target.clone().unwrap_or_else(|| (new_id(), new_id()));
        let existing = self.nest(&nest_id).ok();
        let mut record = JobRecord::new(&job.name);
        record.id.clone_from(&job_id);
        record.customer = (!job.customer.is_empty()).then(|| job.customer.clone());
        if let Ok((old, _)) = self.job(&job_id) {
            record.created_at = old.created_at;
            record.notes = old.notes;
            record.due_date = old.due_date;
            record.settings = old.settings;
        }
        let lines: Vec<JobItemRecord> = job
            .items
            .iter()
            .zip(&parts)
            .enumerate()
            .map(|(i, (it, r))| JobItemRecord {
                id: new_id(),
                job_id: job_id.clone(),
                part_id: r.part_id.clone(),
                part_rev: r.rev,
                material_id: None,
                qty_min: it.qty,
                qty_max: it.qty,
                qty_done: 0,
                priority: it.priority,
                settings: Default::default(),
                sort_order: i as i64,
            })
            .collect();
        self.save_job(&record, &lines)?;

        let mut snapshot = req.snapshot.clone();
        for (it, r) in snapshot.job.items.iter_mut().zip(&parts) {
            it.geometry = empty_geometry();
            it.part = Some(r.clone());
        }
        let sheets: Vec<SheetRef> = req
            .solution
            .groups
            .iter()
            .enumerate()
            .map(|(i, g)| SheetRef {
                group: g.group,
                spec: 1,
                size: job.sheet,
                material: req.stats.materials.get(i).cloned().unwrap_or_default(),
            })
            .collect();
        let now = now_iso();
        let nest = NestRecord {
            id: nest_id.clone(),
            job_id: job_id.clone(),
            name: req.name.trim().to_string(),
            // a new version has nothing cut yet
            status: NestStatus::Draft,
            current_version: 0,
            created_at: existing.map_or_else(|| now.clone(), |n| n.created_at),
            updated_at: now.clone(),
            archived: false,
        };
        let version = self.save_nest_version(
            &nest,
            &NestVersion {
                nest_id: nest_id.clone(),
                version: 0,
                settings_snapshot: serde_json::to_value(&snapshot)
                    .map_err(|e| StoreError::Json(e.to_string()))?,
                solution: StoredSolution {
                    solution: req.solution.clone(),
                    items: parts.clone(),
                    sheets,
                },
                sheet_status: Vec::new(),
                stats: serde_json::to_value(&req.stats)
                    .map_err(|e| StoreError::Json(e.to_string()))?,
                thumbnail: req.thumbnail.clone(),
                note: String::new(),
                created_at: now,
            },
        )?;
        Ok(Saved {
            job_id,
            nest_id,
            version,
            parts,
        })
    }

    /// Opens a nest (`version` = `None` for the current one). Opening changes nothing.
    pub fn open_nest(&self, id: &str, version: Option<u32>) -> Result<OpenedNest> {
        self.open_with(id, version, false)
    }

    /// Like [`Store::open_nest`], but with every part's newest drawing in place of the saved one
    /// (S6 "update and re-validate"). The saved version itself does not change.
    pub fn open_nest_latest(&self, id: &str) -> Result<OpenedNest> {
        self.open_with(id, None, true)
    }

    fn open_with(&self, id: &str, version: Option<u32>, latest: bool) -> Result<OpenedNest> {
        let nest = self.nest(id)?;
        let n = version.unwrap_or(nest.current_version);
        let v = self.nest_version(id, n)?;
        let mut snapshot: Snapshot = serde_json::from_value(v.settings_snapshot)
            .map_err(|e| StoreError::Json(e.to_string()))?;
        let mut newer = Vec::new();
        for (it, r) in snapshot.job.items.iter_mut().zip(&v.solution.items) {
            let part = self.part(&r.part_id)?;
            let used = if latest { part.current_rev } else { r.rev };
            let rev = self.revision(&r.part_id, used)?;
            let centred = JobPart::centred(part.name.clone(), &rev.geometry, it.qty, it.symmetry)
                .ok_or_else(|| {
                StoreError::Blob(format!("part {} has no outline", part.name))
            })?;
            it.metrics = ItemMetrics::of(&centred.geometry);
            it.geometry = Arc::new(centred.geometry);
            it.name = part.name;
            it.part = Some(ItemRef {
                part_id: r.part_id.clone(),
                rev: used,
            });
            if part.current_rev > used {
                newer.push((it.uid, part.current_rev));
            }
        }
        snapshot.job.repair_uid_counter();
        Ok(OpenedNest {
            nest,
            version: n,
            snapshot,
            solution: v.solution.solution,
            sheet_status: v.sheet_status,
            newer,
        })
    }

    /// The saved versions of a nest, newest first.
    pub fn nest_versions(&self, id: &str) -> Result<Vec<VersionInfo>> {
        let mut st = self.conn.prepare(
            "SELECT version, created_at, stats FROM nest_versions
             WHERE nest_id = ?1 ORDER BY version DESC",
        )?;
        let rows = st.query_map(params![id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (version, created_at, stats) = row?;
            out.push(VersionInfo {
                version,
                created_at,
                stats: serde_json::from_str(&stats).unwrap_or_default(),
            });
        }
        Ok(out)
    }

    /// The nests library, newest first.
    pub fn list_nests(&self, q: &NestQuery) -> Result<Vec<NestRow>> {
        let mut st = self.conn.prepare(
            "SELECT n.id, n.job_id, n.name, n.status, n.current_version, n.created_at, n.updated_at,
                    n.archived, COALESCE(j.customer, ''), v.stats, v.thumbnail,
                    (SELECT group_concat(p.name, ' ') FROM nest_parts x JOIN parts p ON p.id = x.part_id
                     WHERE x.nest_id = n.id AND x.version = n.current_version)
             FROM nests n JOIN jobs j ON j.id = n.job_id
             JOIN nest_versions v ON v.nest_id = n.id AND v.version = n.current_version
             WHERE n.archived = ?1 ORDER BY n.updated_at DESC, n.id DESC",
        )?;
        let rows = st.query_map(params![q.archived], |r| {
            Ok((
                crate::nest_row(r)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, Option<Vec<u8>>>(10)?,
                r.get::<_, Option<String>>(11)?,
            ))
        })?;
        let words: Vec<String> = q.text.split_whitespace().map(str::to_lowercase).collect();
        let mut out = Vec::new();
        for row in rows {
            let (nest, customer, stats, thumbnail, parts) = row?;
            if q.status.is_some_and(|s| s != nest.status) {
                continue;
            }
            let stats: NestStats = serde_json::from_str(&stats).unwrap_or_default();
            let hay = format!(
                "{} {} {} {} {}",
                nest.name,
                customer,
                stats.materials.join(" "),
                nest.updated_at,
                parts.unwrap_or_default()
            )
            .to_lowercase();
            if words.iter().all(|w| hay.contains(w)) {
                out.push(NestRow {
                    nest,
                    customer,
                    stats,
                    thumbnail,
                });
            }
        }
        Ok(out)
    }

    /// Renames a nest.
    pub fn rename_nest(&mut self, id: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(StoreError::Invalid("a nest name cannot be empty".into()));
        }
        let n = self.conn.execute(
            "UPDATE nests SET name = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, name, now_iso()],
        )?;
        crate::found(n, id)
    }

    /// Archives or restores a nest.
    pub fn set_nest_archived(&mut self, id: &str, archived: bool) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE nests SET archived = ?2 WHERE id = ?1",
            params![id, archived],
        )?;
        crate::found(n, id)
    }

    /// An independent copy of the current version, as a new draft nest with its own job.
    pub fn duplicate_nest(&mut self, id: &str, name: &str) -> Result<Id> {
        let o = self.open_nest(id, None)?;
        let v = self.nest_version(id, o.version)?;
        let stats: NestStats = serde_json::from_value(v.stats).unwrap_or_default();
        let saved = self.save_nest(&SaveNest {
            target: None,
            name: name.into(),
            snapshot: o.snapshot,
            solution: o.solution,
            stats,
            thumbnail: v.thumbnail,
        })?;
        Ok(saved.nest_id)
    }

    /// Marks one sheet layout cut or pending and updates the nest status and the job's done counts
    /// (S8). Returns the new status.
    pub fn mark_sheet(
        &mut self,
        nest_id: &str,
        sheet: usize,
        status: SheetStatus,
    ) -> Result<NestStatus> {
        self.set_sheet_status(nest_id, sheet, status)?;
        let nest = self.nest(nest_id)?;
        let v = self.nest_version(nest_id, nest.current_version)?;
        let cut = v
            .sheet_status
            .iter()
            .filter(|s| **s == SheetStatus::Cut)
            .count();
        let new = if cut == 0 && nest.status == NestStatus::Sent {
            NestStatus::Sent
        } else if cut == 0 {
            NestStatus::Draft
        } else if cut == v.sheet_status.len() {
            NestStatus::Cut
        } else {
            NestStatus::PartiallyCut
        };
        self.set_nest_status(nest_id, new)?;
        let done = cut_counts(
            &v.solution.solution,
            &v.sheet_status,
            v.solution.items.len(),
        );
        let tx = self.conn.transaction()?;
        for (i, n) in done.iter().enumerate() {
            tx.execute(
                "UPDATE job_items SET qty_done = ?3 WHERE job_id = ?1 AND sort_order = ?2",
                params![nest.job_id, i as i64, *n as i64],
            )?;
        }
        tx.commit()?;
        Ok(new)
    }

    /// The part of the job that is not cut yet: quantities reduced by the cut sheets, finished lines
    /// removed (S8).
    pub fn remaining_job(&self, nest_id: &str) -> Result<Snapshot> {
        let o = self.open_nest(nest_id, None)?;
        let done = cut_counts(&o.solution, &o.sheet_status, o.snapshot.job.items.len());
        let mut snapshot = o.snapshot;
        let mut i = 0;
        snapshot.job.items.retain_mut(|it| {
            let d = done.get(i).copied().unwrap_or(0);
            i += 1;
            it.qty = it.qty.saturating_sub(u32::try_from(d).unwrap_or(u32::MAX));
            it.qty > 0
        });
        Ok(snapshot)
    }
}

/// Pieces on the cut sheet layouts, per job line.
fn cut_counts(sol: &Solution, status: &[SheetStatus], n: usize) -> Vec<u64> {
    let mut out = vec![0u64; n];
    let layouts = sol.groups.iter().flat_map(|g| g.sheets.iter());
    for (sheet, st) in layouts.zip(status) {
        if *st != SheetStatus::Cut {
            continue;
        }
        for (item, _) in sheet_parts(sheet) {
            if let Some(c) = out.get_mut(item) {
                *c += u64::from(sheet.repeat);
            }
        }
    }
    out
}
