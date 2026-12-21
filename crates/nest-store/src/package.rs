//! `.nestpkg` (PLAN §12, T6.5): a nest or a set of parts packed to move to another PC. A zip with one
//! JSON manifest: categories, parts with every revision, and jobs with all nest versions.
//!
//! Importing never overwrites: what already exists (same id) is left alone.

use crate::{Result, Store, StoreError, upsert_part};
use nest_core::model::{
    Category, Id, JobItemRecord, JobRecord, LibraryPart, NestRecord, NestVersion, PartRevision,
};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::Path;

const MANIFEST: &str = "manifest.json";
const FORMAT: u32 = 1;
/// Largest manifest that is read (a damaged or hostile file must not exhaust memory).
const MAX_BYTES: u64 = 1 << 30;

#[derive(Serialize, Deserialize)]
struct Manifest {
    format: u32,
    categories: Vec<Category>,
    parts: Vec<PackedPart>,
    nests: Vec<PackedNest>,
}

#[derive(Serialize, Deserialize)]
struct PackedPart {
    part: LibraryPart,
    revisions: Vec<PartRevision>,
}

#[derive(Serialize, Deserialize)]
struct PackedNest {
    job: JobRecord,
    items: Vec<JobItemRecord>,
    nest: NestRecord,
    versions: Vec<NestVersion>,
}

/// What an import added.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    /// New parts.
    pub parts: usize,
    /// New nests.
    pub nests: usize,
}

fn io(e: impl std::fmt::Display) -> StoreError {
    StoreError::Io(e.to_string())
}

impl Store {
    /// Writes the given nests (with the parts they use) and parts to `target`.
    pub fn export_package(&self, nests: &[Id], parts: &[Id], target: &Path) -> Result<()> {
        let mut part_ids: BTreeSet<Id> = parts.iter().cloned().collect();
        let mut packed_nests = Vec::new();
        for id in nests {
            let nest = self.nest(id)?;
            let (job, items) = self.job(&nest.job_id)?;
            part_ids.extend(items.iter().map(|i| i.part_id.clone()));
            let mut versions = Vec::new();
            for v in 1..=nest.current_version {
                let v = self.nest_version(id, v)?;
                part_ids.extend(v.solution.items.iter().map(|i| i.part_id.clone()));
                versions.push(v);
            }
            packed_nests.push(PackedNest {
                job,
                items,
                nest,
                versions,
            });
        }
        let all = self.category_tree()?;
        let mut wanted: BTreeSet<Id> = BTreeSet::new();
        let mut packed_parts = Vec::new();
        for id in &part_ids {
            let part = self.part(id)?;
            let mut up = part.category_id.clone();
            while let Some(c) = up {
                up = all
                    .iter()
                    .find(|x| x.id == c)
                    .and_then(|x| x.parent_id.clone());
                if !wanted.insert(c) {
                    break;
                }
            }
            let revisions = self
                .revisions(id)?
                .into_iter()
                .map(|r| self.revision(id, r))
                .collect::<Result<_>>()?;
            packed_parts.push(PackedPart { part, revisions });
        }
        let manifest = Manifest {
            format: FORMAT,
            categories: all.into_iter().filter(|c| wanted.contains(&c.id)).collect(),
            parts: packed_parts,
            nests: packed_nests,
        };
        let json = serde_json::to_vec(&manifest).map_err(|e| StoreError::Json(e.to_string()))?;
        let tmp = target.with_extension("nestpkg.tmp");
        let file = std::fs::File::create(&tmp).map_err(io)?;
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file(MANIFEST, zip::write::SimpleFileOptions::default())
            .map_err(io)?;
        zip.write_all(&json).map_err(io)?;
        zip.finish().map_err(io)?;
        std::fs::rename(&tmp, target).map_err(io)
    }

    /// Reads a package into the library.
    pub fn import_package(&mut self, source: &Path) -> Result<Imported> {
        let file = std::fs::File::open(source).map_err(io)?;
        let mut zip = zip::ZipArchive::new(file).map_err(io)?;
        let mut json = Vec::new();
        zip.by_name(MANIFEST)
            .map_err(io)?
            .take(MAX_BYTES)
            .read_to_end(&mut json)
            .map_err(io)?;
        let m: Manifest =
            serde_json::from_slice(&json).map_err(|e| StoreError::Json(e.to_string()))?;
        if m.format > FORMAT {
            return Err(StoreError::Io(
                "the package was made by a newer version".into(),
            ));
        }
        let mut out = Imported::default();
        // parents first; a category whose name is taken at that place is merged into the existing one
        let mut ids: std::collections::BTreeMap<Id, Id> = Default::default();
        let mut pending = m.categories;
        while !pending.is_empty() {
            let before = pending.len();
            let mut rest = Vec::new();
            for c in pending {
                let ready = c.parent_id.as_ref().is_none_or(|p| ids.contains_key(p));
                if !ready {
                    rest.push(c);
                    continue;
                }
                let parent = c.parent_id.as_ref().and_then(|p| ids.get(p)).cloned();
                let existing = self.category_tree()?.into_iter().find(|x| {
                    x.id == c.id
                        || (x.parent_id == parent && x.name.to_lowercase() == c.name.to_lowercase())
                });
                let id = match existing {
                    Some(x) => x.id,
                    None => {
                        self.save_category(&Category {
                            id: c.id.clone(),
                            name: c.name.clone(),
                            parent_id: parent,
                        })?;
                        c.id.clone()
                    }
                };
                ids.insert(c.id, id);
            }
            if rest.len() == before {
                break;
            }
            pending = rest;
        }
        for p in m.parts {
            if self.part(&p.part.id).is_ok() {
                continue;
            }
            let mut part = p.part;
            part.category_id = part.category_id.and_then(|c| ids.get(&c).cloned());
            let Some(first) = p.revisions.first() else {
                continue;
            };
            let tx = self.conn.transaction()?;
            upsert_part(&tx, &part)?;
            let mut r = first.clone();
            r.part_id.clone_from(&part.id);
            for rev in &p.revisions {
                r.clone_from(rev);
                r.part_id.clone_from(&part.id);
                crate::insert_revision(&tx, &r)?;
            }
            tx.commit()?;
            out.parts += 1;
        }
        for n in m.nests {
            if self.nest(&n.nest.id).is_ok() {
                continue;
            }
            if self.job(&n.job.id).is_err() {
                self.save_job(&n.job, &n.items)?;
            }
            let mut nest = n.nest.clone();
            for v in &n.versions {
                self.save_nest_version(&nest, v)?;
                nest.updated_at.clone_from(&v.created_at);
            }
            if let Some(v) = n.versions.last() {
                self.conn.execute(
                    "UPDATE nest_versions SET sheet_status = ?3 WHERE nest_id = ?1 AND version = ?2",
                    params![
                        n.nest.id,
                        n.nest.current_version,
                        crate::json(&v.sheet_status)?
                    ],
                )?;
            }
            out.nests += 1;
        }
        Ok(out)
    }

    /// Replaces the library with a backup; the current library is kept as a backup too. Returns
    /// that copy.
    pub fn restore_from(&mut self, backup: &Path) -> Result<std::path::PathBuf> {
        let path = self
            .path
            .clone()
            .ok_or_else(|| StoreError::Io("in-memory library".into()))?;
        // close the file before it is replaced
        self.conn = rusqlite::Connection::open_in_memory()?;
        let kept = crate::backup::restore(&path, backup);
        let reopened = Store::open(&path)?;
        *self = reopened;
        kept
    }
}
