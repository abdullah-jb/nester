//! SQLite store (PLAN §6.6, §12): schema and migrations, repositories for every record of
//! `nest_core::model`, full-text part search, compressed blobs, backups and the integrity check.
//!
//! One [`Store`] owns one `rusqlite::Connection` (WAL, `foreign_keys=ON`). The store actor of T3.5 wraps
//! it on its own thread; everything here is synchronous and every write runs in a transaction.

#![warn(missing_docs)]

pub mod actor;
pub mod backup;
pub mod blob;
pub mod library;
pub mod nests;
pub mod package;

use nest_core::layers::{Overrides, Preset, PromptMemory};
use nest_core::library::{Material, SheetSize};
use nest_core::model::{
    Category, DefaultData, Id, JobItemRecord, JobRecord, LibraryPart, MachineKind, MachineProfile,
    MaterialRecord, NestRecord, NestStatus, NestVersion, PartRevision, SheetSizeRecord,
    SheetStatus, StoredSolution, now_iso,
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use std::path::{Path, PathBuf};

/// Crate version, for diagnostics.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Migrations, in order. Index + 1 = schema version after applying it.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_initial.sql"),
    include_str!("../migrations/0002_library.sql"),
];

/// Schema version this build writes.
pub const SCHEMA_VERSION: u32 = MIGRATIONS.len() as u32;

/// A store operation failed.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// SQLite error.
    #[error("database: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// A blob could not be encoded or decoded.
    #[error("stored data: {0}")]
    Blob(String),
    /// A JSON column is broken.
    #[error("stored settings: {0}")]
    Json(String),
    /// The request breaks a library rule (empty name, deleting a used part…).
    #[error("{0}")]
    Invalid(String),
    /// The record does not exist.
    #[error("not found: {0}")]
    NotFound(String),
    /// The database was written by a newer version of the app.
    #[error(
        "the library was created by a newer version (schema {found}, this version knows {known})"
    )]
    Newer {
        /// Version in the file.
        found: u32,
        /// Version this build knows.
        known: u32,
    },
    /// File system error.
    #[error("{0}")]
    Io(String),
}

/// Result alias.
pub type Result<T> = std::result::Result<T, StoreError>;

/// A library search hit.
#[derive(Clone, Debug, PartialEq)]
pub struct PartHit {
    /// The part.
    pub part: LibraryPart,
    /// Relevance (lower is better, FTS5 bm25).
    pub rank: f64,
}

/// What happened when the store was opened.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenReport {
    /// Schema version found (0 = new file).
    pub from_version: u32,
    /// Schema version now.
    pub to_version: u32,
    /// Backup written before migrating an existing library.
    pub backup: Option<PathBuf>,
    /// Default data was inserted (new library).
    pub seeded: bool,
}

/// The library database.
pub struct Store {
    conn: Connection,
    path: Option<PathBuf>,
    report: OpenReport,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store").field("path", &self.path).finish()
    }
}

impl Store {
    /// Opens (or creates) a library file. An existing library with an older schema is copied to
    /// `<dir>/backups/` before it is migrated.
    pub fn open(path: &Path) -> Result<Store> {
        let existed = path.exists();
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        let mut s = Store {
            conn,
            path: Some(path.to_path_buf()),
            report: OpenReport::default(),
        };
        s.init(existed)?;
        Ok(s)
    }

    /// Opens an existing library read-only, without migrating or seeding (to check a backup).
    pub fn open_existing_readonly(path: &Path) -> Result<Store> {
        if !path.is_file() {
            return Err(StoreError::NotFound(path.display().to_string()));
        }
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let s = Store {
            conn,
            path: Some(path.to_path_buf()),
            report: OpenReport::default(),
        };
        let v = s.schema_version()?;
        if v == 0 {
            return Err(StoreError::Io(format!(
                "{} is not a Nest library",
                path.display()
            )));
        }
        if v > SCHEMA_VERSION {
            return Err(StoreError::Newer {
                found: v,
                known: SCHEMA_VERSION,
            });
        }
        Ok(s)
    }

    /// An in-memory library (tests, headless runs).
    pub fn open_in_memory() -> Result<Store> {
        let mut s = Store {
            conn: Connection::open_in_memory()?,
            path: None,
            report: OpenReport::default(),
        };
        s.init(false)?;
        Ok(s)
    }

    /// What happened at open.
    pub fn open_report(&self) -> &OpenReport {
        &self.report
    }

    /// The file, if any.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    fn init(&mut self, existed: bool) -> Result<()> {
        self.conn.pragma_update(None, "foreign_keys", "ON")?;
        self.conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let from = self.schema_version()?;
        if from > SCHEMA_VERSION {
            return Err(StoreError::Newer {
                found: from,
                known: SCHEMA_VERSION,
            });
        }
        self.report.from_version = from;
        if from < SCHEMA_VERSION && existed && from > 0 {
            self.report.backup = Some(self.backup_before_migration(from)?);
        }
        let tx = self.conn.transaction()?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(from as usize) {
            tx.execute_batch(sql)?;
            let v = (i + 1) as u32;
            tx.execute(
                "INSERT INTO meta(key, value) VALUES ('schema_version', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![v.to_string()],
            )?;
        }
        if from == 0 {
            tx.execute(
                "INSERT OR IGNORE INTO meta(key, value) VALUES ('created_at', ?1)",
                params![now_iso()],
            )?;
            seed(&tx, &DefaultData::builtin())?;
            self.report.seeded = true;
        }
        tx.commit()?;
        self.report.to_version = SCHEMA_VERSION;
        Ok(())
    }

    /// Schema version in the file (0 = empty file).
    pub fn schema_version(&self) -> Result<u32> {
        let has_meta: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='meta')",
            [],
            |r| r.get(0),
        )?;
        if !has_meta {
            return Ok(0);
        }
        let v: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key='schema_version'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(v.and_then(|s| s.parse().ok()).unwrap_or(0))
    }

    fn backup_before_migration(&self, from: u32) -> Result<PathBuf> {
        let dir = self.backup_dir()?;
        let stamp = now_iso().replace([':', '-'], "");
        let p = dir.join(format!("library-pre-migration-v{from}-{stamp}.sqlite"));
        self.backup_to(&p)?;
        Ok(p)
    }

    /// `<library dir>/backups`, created if needed.
    pub fn backup_dir(&self) -> Result<PathBuf> {
        let base = self
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
            .ok_or_else(|| StoreError::Io("in-memory library has no folder".into()))?;
        let dir = base.join("backups");
        std::fs::create_dir_all(&dir).map_err(|e| StoreError::Io(e.to_string()))?;
        Ok(dir)
    }

    /// Writes a consistent copy of the library (`VACUUM INTO`). The target must not exist.
    pub fn backup_to(&self, target: &Path) -> Result<()> {
        if target.exists() {
            return Err(StoreError::Io(format!(
                "{} already exists",
                target.display()
            )));
        }
        let t = target.to_string_lossy().to_string();
        self.conn.execute("VACUUM INTO ?1", params![t])?;
        Ok(())
    }

    /// `PRAGMA integrity_check` (plus the FTS index): empty = healthy, otherwise the problems.
    pub fn integrity_check(&self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare("PRAGMA integrity_check")?;
        let rows: Vec<String> = st
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<_, _>>()?;
        let mut out: Vec<String> = rows.into_iter().filter(|r| r != "ok").collect();
        // the FTS5 check is written as an INSERT, so it only runs on a writable library
        let readonly = self.conn.is_readonly(rusqlite::MAIN_DB).unwrap_or(true);
        if !readonly
            && let Err(e) = self.conn.execute(
                "INSERT INTO parts_fts(parts_fts, rank) VALUES ('integrity-check', 1)",
                [],
            )
        {
            out.push(format!("parts_fts: {e}"));
        }
        let fk: Vec<String> = self
            .conn
            .prepare("PRAGMA foreign_key_check")?
            .query_map([], |r| {
                Ok(format!(
                    "foreign key: {} row {}",
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?
                ))
            })?
            .collect::<std::result::Result<_, _>>()?;
        out.extend(fk);
        Ok(out)
    }

    /// Direct access for the store actor and tests.
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    // -----------------------------------------------------------------------------------------------
    // Materials, sheet sizes, presets, machine profiles
    // -----------------------------------------------------------------------------------------------

    /// Inserts or updates a material.
    pub fn save_material(&mut self, m: &MaterialRecord) -> Result<()> {
        save_material(&self.conn, m)
    }

    /// Materials (archived ones only when asked), by name and thickness.
    pub fn materials(&self, include_archived: bool) -> Result<Vec<MaterialRecord>> {
        let mut st = self.conn.prepare(
            "SELECT id, name, thickness_mm, density_kg_m3, price_per_kg, spacing, archived
             FROM materials WHERE archived = 0 OR ?1 ORDER BY name, thickness_mm",
        )?;
        let rows = st.query_map(params![include_archived], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, Option<f64>>(3)?,
                r.get::<_, Option<f64>>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, bool>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, name, thk, density, price, spacing, archived) = row?;
            let mut rec = MaterialRecord {
                id,
                material: Material {
                    name,
                    thickness_mm: thk,
                    density_kg_m3: density.unwrap_or(0.0),
                    ..Material::default()
                },
                price_per_kg: price,
                kerf_mm: None,
                archived,
            };
            rec.apply_spacing_layer(&overrides(&spacing)?);
            out.push(rec);
        }
        Ok(out)
    }

    /// Archives (or restores) a material. Materials are never deleted (R8).
    pub fn set_material_archived(&mut self, id: &str, archived: bool) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE materials SET archived = ?2 WHERE id = ?1",
            params![id, archived],
        )?;
        found(n, id)
    }

    /// Inserts or updates a sheet size.
    pub fn save_sheet_size(&mut self, s: &SheetSizeRecord) -> Result<()> {
        save_sheet_size(&self.conn, s)
    }

    /// Sheet sizes, by area.
    pub fn sheet_sizes(&self) -> Result<Vec<SheetSizeRecord>> {
        let mut st = self.conn.prepare(
            "SELECT id, length_mm, width_mm, label FROM sheet_sizes ORDER BY length_mm * width_mm, length_mm",
        )?;
        let rows = st.query_map([], |r| {
            Ok(SheetSizeRecord {
                id: r.get(0)?,
                size: SheetSize {
                    length_mm: r.get(1)?,
                    width_mm: r.get(2)?,
                },
                label: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Deletes a sheet size (sizes are plain lookup data; nests store their own sizes).
    pub fn delete_sheet_size(&mut self, id: &str) -> Result<()> {
        let n = self
            .conn
            .execute("DELETE FROM sheet_sizes WHERE id = ?1", params![id])?;
        found(n, id)
    }

    /// Inserts or updates a preset. Built-in presets cannot be overwritten.
    pub fn save_preset(&mut self, p: &Preset) -> Result<()> {
        let builtin: Option<bool> = self
            .conn
            .query_row(
                "SELECT builtin FROM presets WHERE id = ?1",
                params![p.id],
                |r| r.get(0),
            )
            .optional()?;
        if builtin == Some(true) {
            return Err(StoreError::Io(format!(
                "built-in preset {} cannot be changed",
                p.id
            )));
        }
        save_preset(&self.conn, p)
    }

    /// Presets, built-in first.
    pub fn presets(&self) -> Result<Vec<Preset>> {
        let mut st = self.conn.prepare(
            "SELECT id, name, settings, builtin FROM presets ORDER BY builtin DESC, rowid",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, bool>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, name, settings, builtin) = row?;
            out.push(Preset {
                id,
                name,
                builtin,
                settings: overrides(&settings)?,
            });
        }
        Ok(out)
    }

    /// Deletes a user preset (built-in presets stay).
    pub fn delete_preset(&mut self, id: &str) -> Result<()> {
        let n = self.conn.execute(
            "DELETE FROM presets WHERE id = ?1 AND builtin = 0",
            params![id],
        )?;
        found(n, id)
    }

    /// Inserts or updates a machine profile.
    pub fn save_machine_profile(&mut self, p: &MachineProfile) -> Result<()> {
        save_machine_profile(&self.conn, p)
    }

    /// Machine profiles.
    pub fn machine_profiles(&self) -> Result<Vec<MachineProfile>> {
        let mut st = self
            .conn
            .prepare("SELECT id, name, kind, settings FROM machine_profiles ORDER BY rowid")?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, name, kind, settings) = row?;
            out.push(MachineProfile {
                id,
                name,
                kind: MachineKind::from_key(&kind).unwrap_or(MachineKind::Laser),
                settings: overrides(&settings)?,
            });
        }
        Ok(out)
    }

    // -----------------------------------------------------------------------------------------------
    // Prompt memory
    // -----------------------------------------------------------------------------------------------

    /// "Don't ask again" choices.
    pub fn prompt_memory(&self) -> Result<PromptMemory> {
        let mut st = self
            .conn
            .prepare("SELECT prompt_id, choice FROM prompts_memory")?;
        let mut m = PromptMemory::new();
        for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (k, v) = row?;
            m.remember(&k, &v);
        }
        Ok(m)
    }

    /// Replaces the stored prompt memory.
    pub fn save_prompt_memory(&mut self, m: &PromptMemory) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM prompts_memory", [])?;
        for (k, v) in m.iter() {
            tx.execute(
                "INSERT INTO prompts_memory(prompt_id, choice) VALUES (?1, ?2)",
                params![k, v],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // -----------------------------------------------------------------------------------------------
    // Library parts
    // -----------------------------------------------------------------------------------------------

    /// Inserts or updates a category.
    pub fn save_category(&mut self, c: &Category) -> Result<()> {
        self.conn.execute(
            "INSERT INTO categories(id, name, parent_id) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, parent_id = excluded.parent_id",
            params![c.id, c.name, c.parent_id],
        )?;
        Ok(())
    }

    /// Categories.
    pub fn categories(&self) -> Result<Vec<Category>> {
        let mut st = self
            .conn
            .prepare("SELECT id, name, parent_id FROM categories ORDER BY name")?;
        let rows = st.query_map([], |r| {
            Ok(Category {
                id: r.get(0)?,
                name: r.get(1)?,
                parent_id: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Adds a new part with its first revision (`rev.rev` is forced to 1).
    pub fn insert_part(&mut self, p: &LibraryPart, rev: &PartRevision) -> Result<()> {
        let tx = self.conn.transaction()?;
        let mut p = p.clone();
        p.current_rev = 1;
        upsert_part(&tx, &p)?;
        let mut r = rev.clone();
        r.part_id = p.id.clone();
        r.rev = 1;
        insert_revision(&tx, &r)?;
        tx.commit()?;
        Ok(())
    }

    /// Updates a part's library fields (name, code, tags, category, notes, archive, filler).
    pub fn update_part(&mut self, p: &LibraryPart) -> Result<()> {
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM parts WHERE id = ?1)",
            params![p.id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(StoreError::NotFound(p.id.clone()));
        }
        let mut p = p.clone();
        p.updated_at = now_iso();
        upsert_part(&self.conn, &p)
    }

    /// Adds a new revision (number = current + 1) and makes it current. Old revisions stay (R8).
    pub fn add_revision(&mut self, part_id: &str, rev: &PartRevision) -> Result<u32> {
        let tx = self.conn.transaction()?;
        let cur: u32 = tx
            .query_row(
                "SELECT current_rev FROM parts WHERE id = ?1",
                params![part_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(part_id.into()))?;
        let max: u32 = tx.query_row(
            "SELECT COALESCE(MAX(rev), 0) FROM part_revisions WHERE part_id = ?1",
            params![part_id],
            |r| r.get(0),
        )?;
        let n = max.max(cur) + 1;
        let mut r = rev.clone();
        r.part_id = part_id.into();
        r.rev = n;
        // the part's own settings follow it to the new drawing
        if r.overrides == Overrides::new() {
            let old: String = tx.query_row(
                "SELECT overrides FROM part_revisions WHERE part_id = ?1 AND rev = ?2",
                params![part_id, cur],
                |r| r.get(0),
            )?;
            r.overrides = overrides(&old)?;
        }
        insert_revision(&tx, &r)?;
        tx.execute(
            "UPDATE parts SET current_rev = ?2, updated_at = ?3 WHERE id = ?1",
            params![part_id, n, now_iso()],
        )?;
        tx.commit()?;
        Ok(n)
    }

    /// One part.
    pub fn part(&self, id: &str) -> Result<LibraryPart> {
        self.conn
            .query_row(
                &format!("SELECT {PART_COLS} FROM parts WHERE id = ?1"),
                params![id],
                part_row,
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(id.into()))?
    }

    /// Parts (archived ones only when asked), by name.
    pub fn parts(&self, include_archived: bool) -> Result<Vec<LibraryPart>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {PART_COLS} FROM parts WHERE archived = 0 OR ?1 ORDER BY name COLLATE NOCASE"
        ))?;
        let rows = st.query_map(params![include_archived], part_row)?;
        rows.map(|r| r?).collect()
    }

    /// Archives (or restores) a part.
    pub fn set_part_archived(&mut self, id: &str, archived: bool) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE parts SET archived = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, archived, now_iso()],
        )?;
        found(n, id)
    }

    /// One revision (with geometry, thumbnail and source file).
    pub fn revision(&self, part_id: &str, rev: u32) -> Result<PartRevision> {
        self.conn
            .query_row(
                "SELECT part_id, rev, geometry, shape_sig, symmetry, mirror_symmetric, area_mm2,
                        net_area_mm2, bbox_w_mm, bbox_h_mm, cut_length_mm, pierces, overrides,
                        thumbnail, source_name, source_blob, source_hash, created_at
                 FROM part_revisions WHERE part_id = ?1 AND rev = ?2",
                params![part_id, rev],
                revision_row,
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("{part_id} rev {rev}")))?
    }

    /// Revision numbers of a part, oldest first.
    pub fn revisions(&self, part_id: &str) -> Result<Vec<u32>> {
        let mut st = self
            .conn
            .prepare("SELECT rev FROM part_revisions WHERE part_id = ?1 ORDER BY rev")?;
        let rows = st.query_map(params![part_id], |r| r.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Parts whose current revision has this shape signature (duplicate candidates, §7.3).
    pub fn parts_with_signature(&self, sig: &str) -> Result<Vec<Id>> {
        let mut st = self.conn.prepare(
            "SELECT p.id FROM parts p JOIN part_revisions r ON r.part_id = p.id AND r.rev = p.current_rev
             WHERE r.shape_sig = ?1 AND p.archived = 0",
        )?;
        let rows = st.query_map(params![sig], |r| r.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Full-text search over name, code, tags and notes. Every word must match the start of a word
    /// (`brack 12` finds "Bracket-12"). Empty query = all parts by name. Archived parts are skipped.
    pub fn search_parts(&self, query: &str, limit: usize) -> Result<Vec<PartHit>> {
        let q = fts_query(query);
        let limit = limit.min(100_000) as i64;
        if q.is_empty() {
            return Ok(self
                .parts(false)?
                .into_iter()
                .take(limit as usize)
                .map(|part| PartHit { part, rank: 0.0 })
                .collect());
        }
        let mut st = self.conn.prepare(&format!(
            "SELECT {PART_COLS_P}, bm25(parts_fts) AS rank FROM parts_fts
             JOIN parts p ON p.rowid = parts_fts.rowid
             WHERE parts_fts MATCH ?1 AND p.archived = 0
             ORDER BY rank LIMIT ?2"
        ))?;
        let rows = st.query_map(params![q, limit], |r| {
            let rank: f64 = r.get(PART_COL_COUNT)?;
            Ok(part_row(r)?.map(|part| PartHit { part, rank }))
        })?;
        rows.map(|r| r?).collect()
    }

    // -----------------------------------------------------------------------------------------------
    // Jobs
    // -----------------------------------------------------------------------------------------------

    /// Saves a job and replaces its items, in one transaction.
    pub fn save_job(&mut self, job: &JobRecord, items: &[JobItemRecord]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO jobs(id, name, customer, due_date, notes, settings, created_at, updated_at, archived)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, customer = excluded.customer,
               due_date = excluded.due_date, notes = excluded.notes, settings = excluded.settings,
               updated_at = excluded.updated_at, archived = excluded.archived",
            params![
                job.id,
                job.name,
                job.customer,
                job.due_date,
                job.notes,
                job.settings.to_json(),
                job.created_at,
                now_iso(),
                job.archived
            ],
        )?;
        tx.execute("DELETE FROM job_items WHERE job_id = ?1", params![job.id])?;
        for it in items {
            tx.execute(
                "INSERT INTO job_items(id, job_id, part_id, part_rev, material_id, qty_min, qty_max,
                   qty_done, priority, settings, sort_order)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    it.id,
                    job.id,
                    it.part_id,
                    it.part_rev,
                    it.material_id,
                    it.qty_min,
                    it.qty_max,
                    it.qty_done,
                    it.priority,
                    it.settings.to_json(),
                    it.sort_order
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// A job and its items (in table order).
    pub fn job(&self, id: &str) -> Result<(JobRecord, Vec<JobItemRecord>)> {
        let job = self
            .conn
            .query_row(
                "SELECT id, name, customer, due_date, notes, settings, created_at, updated_at, archived
                 FROM jobs WHERE id = ?1",
                params![id],
                |r| {
                    Ok((
                        JobRecord {
                            id: r.get(0)?,
                            name: r.get(1)?,
                            customer: r.get(2)?,
                            due_date: r.get(3)?,
                            notes: r.get(4)?,
                            settings: Overrides::new(),
                            created_at: r.get(6)?,
                            updated_at: r.get(7)?,
                            archived: r.get(8)?,
                        },
                        r.get::<_, String>(5)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(id.into()))?;
        let (mut job, settings) = job;
        job.settings = overrides(&settings)?;
        let mut st = self.conn.prepare(
            "SELECT id, job_id, part_id, part_rev, material_id, qty_min, qty_max, qty_done, priority,
                    settings, sort_order
             FROM job_items WHERE job_id = ?1 ORDER BY sort_order, rowid",
        )?;
        let rows = st.query_map(params![id], |r| {
            Ok((
                JobItemRecord {
                    id: r.get(0)?,
                    job_id: r.get(1)?,
                    part_id: r.get(2)?,
                    part_rev: r.get(3)?,
                    material_id: r.get(4)?,
                    qty_min: r.get(5)?,
                    qty_max: r.get(6)?,
                    qty_done: r.get(7)?,
                    priority: r.get(8)?,
                    settings: Overrides::new(),
                    sort_order: r.get(10)?,
                },
                r.get::<_, String>(9)?,
            ))
        })?;
        let mut items = Vec::new();
        for row in rows {
            let (mut it, s) = row?;
            it.settings = overrides(&s)?;
            items.push(it);
        }
        Ok((job, items))
    }

    /// Jobs (newest change first).
    pub fn jobs(&self, include_archived: bool) -> Result<Vec<(Id, String, String)>> {
        let mut st = self.conn.prepare(
            "SELECT id, name, updated_at FROM jobs WHERE archived = 0 OR ?1 ORDER BY updated_at DESC",
        )?;
        let rows = st.query_map(params![include_archived], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    // -----------------------------------------------------------------------------------------------
    // Nests
    // -----------------------------------------------------------------------------------------------

    /// Saves a new version of a nest (Ctrl+S): creates the nest if needed, stores the version with the
    /// next number, updates the search index and returns the version number.
    pub fn save_nest_version(&mut self, nest: &NestRecord, v: &NestVersion) -> Result<u32> {
        let tx = self.conn.transaction()?;
        let now = now_iso();
        let cur: Option<u32> = tx
            .query_row(
                "SELECT current_version FROM nests WHERE id = ?1",
                params![nest.id],
                |r| r.get(0),
            )
            .optional()?;
        let n = cur.unwrap_or(0) + 1;
        tx.execute(
            "INSERT INTO nests(id, job_id, name, status, current_version, created_at, updated_at, archived)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, status = excluded.status,
               current_version = excluded.current_version, updated_at = excluded.updated_at,
               archived = excluded.archived",
            params![
                nest.id,
                nest.job_id,
                nest.name,
                nest.status.key(),
                n,
                nest.created_at,
                now,
                nest.archived
            ],
        )?;
        let mut status = v.sheet_status.clone();
        status.resize(v.solution.layouts(), SheetStatus::Pending);
        tx.execute(
            "INSERT INTO nest_versions(nest_id, version, settings_snapshot, solution, sheet_status, stats,
               thumbnail, note, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                nest.id,
                n,
                v.settings_snapshot.to_string(),
                blob::encode(&v.solution)?,
                json(&status)?,
                v.stats.to_string(),
                v.thumbnail,
                v.note,
                now
            ],
        )?;
        for (part, qty) in v.solution.part_counts() {
            tx.execute(
                "INSERT INTO nest_parts(nest_id, version, part_id, qty) VALUES (?1, ?2, ?3, ?4)",
                params![nest.id, n, part, qty as i64],
            )?;
        }
        tx.commit()?;
        Ok(n)
    }

    /// A nest.
    pub fn nest(&self, id: &str) -> Result<NestRecord> {
        self.conn
            .query_row(
                "SELECT id, job_id, name, status, current_version, created_at, updated_at, archived
                 FROM nests WHERE id = ?1",
                params![id],
                nest_row,
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(id.into()))
    }

    /// Nests of a job, newest first.
    pub fn nests_of_job(&self, job_id: &str) -> Result<Vec<NestRecord>> {
        let mut st = self.conn.prepare(
            "SELECT id, job_id, name, status, current_version, created_at, updated_at, archived
             FROM nests WHERE job_id = ?1 ORDER BY updated_at DESC",
        )?;
        let rows = st.query_map(params![job_id], nest_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Nests whose current version uses a part (S3: find old orders by part).
    pub fn nests_with_part(&self, part_id: &str) -> Result<Vec<Id>> {
        let mut st = self.conn.prepare(
            "SELECT DISTINCT n.id FROM nest_parts x JOIN nests n
               ON n.id = x.nest_id AND n.current_version = x.version
             WHERE x.part_id = ?1 AND n.archived = 0",
        )?;
        let rows = st.query_map(params![part_id], |r| r.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// One version of a nest.
    pub fn nest_version(&self, nest_id: &str, version: u32) -> Result<NestVersion> {
        let row = self
            .conn
            .query_row(
                "SELECT settings_snapshot, solution, sheet_status, stats, thumbnail, note, created_at
                 FROM nest_versions WHERE nest_id = ?1 AND version = ?2",
                params![nest_id, version],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Vec<u8>>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<Vec<u8>>>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("{nest_id} v{version}")))?;
        let (snap, sol, status, stats, thumbnail, note, created_at) = row;
        Ok(NestVersion {
            nest_id: nest_id.into(),
            version,
            settings_snapshot: parse_json(&snap)?,
            solution: blob::decode::<StoredSolution>(&sol)?,
            sheet_status: serde_json::from_str(&status)
                .map_err(|e| StoreError::Json(e.to_string()))?,
            stats: parse_json(&stats)?,
            thumbnail,
            note,
            created_at,
        })
    }

    /// Sets the status of a nest.
    pub fn set_nest_status(&mut self, id: &str, status: NestStatus) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE nests SET status = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, status.key(), now_iso()],
        )?;
        found(n, id)
    }

    /// Marks sheet layouts of the current version as cut or pending (S8). Out-of-range indices are
    /// ignored.
    pub fn set_sheet_status(
        &mut self,
        nest_id: &str,
        sheet: usize,
        status: SheetStatus,
    ) -> Result<()> {
        let nest = self.nest(nest_id)?;
        let v = self.nest_version(nest_id, nest.current_version)?;
        let mut st = v.sheet_status;
        if let Some(s) = st.get_mut(sheet) {
            *s = status;
        }
        self.conn.execute(
            "UPDATE nest_versions SET sheet_status = ?3 WHERE nest_id = ?1 AND version = ?2",
            params![nest_id, nest.current_version, json(&st)?],
        )?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------------

const PART_COLS: &str = "id, code, name, category_id, tags, notes, current_rev, archived, is_filler, \
                         filler_priority, filler_max, created_at, updated_at, \
                         filler_active, filler_max_per_sheet, filler_needed, filler_materials";
const PART_COLS_P: &str = "p.id, p.code, p.name, p.category_id, p.tags, p.notes, p.current_rev, \
                           p.archived, p.is_filler, p.filler_priority, p.filler_max, p.created_at, \
                           p.updated_at, p.filler_active, p.filler_max_per_sheet, p.filler_needed, \
                           p.filler_materials";
const PART_COL_COUNT: usize = 17;

fn part_row(r: &Row<'_>) -> rusqlite::Result<Result<LibraryPart>> {
    let tags: String = r.get(4)?;
    let p = LibraryPart {
        id: r.get(0)?,
        code: r.get(1)?,
        name: r.get(2)?,
        category_id: r.get(3)?,
        tags: Vec::new(),
        notes: r.get(5)?,
        current_rev: r.get(6)?,
        archived: r.get(7)?,
        is_filler: r.get(8)?,
        filler_priority: r.get(9)?,
        filler_max: r.get(10)?,
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
        filler_active: r.get(13)?,
        filler_max_per_sheet: r.get(14)?,
        filler_needed: r.get(15)?,
        filler_materials: Vec::new(),
    };
    let materials: String = r.get(16)?;
    let list = |s: &str| {
        serde_json::from_str::<Vec<String>>(s).map_err(|e| StoreError::Json(e.to_string()))
    };
    Ok((|| {
        Ok(LibraryPart {
            tags: list(&tags)?,
            filler_materials: list(&materials)?,
            ..p
        })
    })())
}

#[allow(clippy::type_complexity)]
fn revision_row(r: &Row<'_>) -> rusqlite::Result<Result<PartRevision>> {
    let geometry: Vec<u8> = r.get(2)?;
    let overrides_s: String = r.get(12)?;
    let source: Option<Vec<u8>> = r.get(15)?;
    let base = PartRevision {
        part_id: r.get(0)?,
        rev: r.get(1)?,
        geometry: nest_geom::PartGeometry::default(),
        shape_sig: r.get(3)?,
        symmetry: r.get(4)?,
        mirror_symmetric: r.get(5)?,
        area_mm2: r.get(6)?,
        net_area_mm2: r.get(7)?,
        bbox_w_mm: r.get(8)?,
        bbox_h_mm: r.get(9)?,
        cut_length_mm: r.get(10)?,
        pierces: r.get(11)?,
        overrides: Overrides::new(),
        thumbnail: r.get(13)?,
        source_name: r.get(14)?,
        source_blob: None,
        source_hash: r.get(16)?,
        created_at: r.get(17)?,
    };
    Ok((|| {
        Ok(PartRevision {
            geometry: blob::decode(&geometry)?,
            overrides: overrides(&overrides_s)?,
            source_blob: source.map(|b| blob::decompress(&b)).transpose()?,
            ..base
        })
    })())
}

fn nest_row(r: &Row<'_>) -> rusqlite::Result<NestRecord> {
    let status: String = r.get(3)?;
    Ok(NestRecord {
        id: r.get(0)?,
        job_id: r.get(1)?,
        name: r.get(2)?,
        status: NestStatus::from_key(&status).unwrap_or_default(),
        current_version: r.get(4)?,
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
        archived: r.get(7)?,
    })
}

fn upsert_part(c: &Connection, p: &LibraryPart) -> Result<()> {
    c.execute(
        "INSERT INTO parts(id, code, name, category_id, tags, notes, current_rev, archived, is_filler,
           filler_priority, filler_max, created_at, updated_at, filler_active,
           filler_max_per_sheet, filler_needed, filler_materials)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
         ON CONFLICT(id) DO UPDATE SET code = excluded.code, name = excluded.name,
           category_id = excluded.category_id, tags = excluded.tags, notes = excluded.notes,
           archived = excluded.archived, is_filler = excluded.is_filler,
           filler_priority = excluded.filler_priority, filler_max = excluded.filler_max,
           filler_active = excluded.filler_active,
           filler_max_per_sheet = excluded.filler_max_per_sheet,
           filler_needed = excluded.filler_needed, filler_materials = excluded.filler_materials,
           updated_at = excluded.updated_at",
        params![
            p.id,
            p.code,
            p.name,
            p.category_id,
            json(&p.tags)?,
            p.notes,
            p.current_rev,
            p.archived,
            p.is_filler,
            p.filler_priority,
            p.filler_max,
            p.created_at,
            p.updated_at,
            p.filler_active,
            p.filler_max_per_sheet,
            p.filler_needed,
            json(&p.filler_materials)?
        ],
    )?;
    Ok(())
}

fn insert_revision(c: &Connection, r: &PartRevision) -> Result<()> {
    let source = r.source_blob.as_deref().map(blob::compress).transpose()?;
    let hash = r
        .source_hash
        .clone()
        .or_else(|| r.source_blob.as_deref().map(blob::hash_hex));
    c.execute(
        "INSERT INTO part_revisions(part_id, rev, geometry, shape_sig, symmetry, mirror_symmetric,
           area_mm2, net_area_mm2, bbox_w_mm, bbox_h_mm, cut_length_mm, pierces, overrides, thumbnail,
           source_name, source_blob, source_hash, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        params![
            r.part_id,
            r.rev,
            blob::encode(&r.geometry)?,
            r.shape_sig,
            r.symmetry,
            r.mirror_symmetric,
            r.area_mm2,
            r.net_area_mm2,
            r.bbox_w_mm,
            r.bbox_h_mm,
            r.cut_length_mm,
            r.pierces,
            r.overrides.to_json(),
            r.thumbnail,
            r.source_name,
            source,
            hash,
            r.created_at
        ],
    )?;
    Ok(())
}

fn save_material(c: &Connection, m: &MaterialRecord) -> Result<()> {
    c.execute(
        "INSERT INTO materials(id, name, thickness_mm, density_kg_m3, price_per_kg, spacing, archived)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, thickness_mm = excluded.thickness_mm,
           density_kg_m3 = excluded.density_kg_m3, price_per_kg = excluded.price_per_kg,
           spacing = excluded.spacing, archived = excluded.archived",
        params![
            m.id,
            m.material.name,
            m.material.thickness_mm,
            m.material.density_kg_m3,
            m.price_per_kg,
            m.spacing_layer().to_json(),
            m.archived
        ],
    )?;
    Ok(())
}

fn save_sheet_size(c: &Connection, s: &SheetSizeRecord) -> Result<()> {
    c.execute(
        "INSERT INTO sheet_sizes(id, width_mm, length_mm, label) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET width_mm = excluded.width_mm, length_mm = excluded.length_mm,
           label = excluded.label",
        params![s.id, s.size.width_mm, s.size.length_mm, s.label],
    )?;
    Ok(())
}

fn save_preset(c: &Connection, p: &Preset) -> Result<()> {
    c.execute(
        "INSERT INTO presets(id, name, settings, builtin) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, settings = excluded.settings",
        params![p.id, p.name, p.settings.to_json(), p.builtin],
    )?;
    Ok(())
}

fn save_machine_profile(c: &Connection, p: &MachineProfile) -> Result<()> {
    c.execute(
        "INSERT INTO machine_profiles(id, name, kind, settings) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, kind = excluded.kind,
           settings = excluded.settings",
        params![p.id, p.name, p.kind.key(), p.settings.to_json()],
    )?;
    Ok(())
}

/// Inserts the default data; existing rows (same id) are left alone.
fn seed(tx: &Transaction<'_>, d: &DefaultData) -> Result<()> {
    for m in &d.materials {
        tx.execute(
            "INSERT OR IGNORE INTO materials(id, name, thickness_mm, density_kg_m3, price_per_kg, spacing, archived)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
            params![
                m.id,
                m.material.name,
                m.material.thickness_mm,
                m.material.density_kg_m3,
                m.price_per_kg,
                m.spacing_layer().to_json()
            ],
        )?;
    }
    for s in &d.sheet_sizes {
        tx.execute(
            "INSERT OR IGNORE INTO sheet_sizes(id, width_mm, length_mm, label) VALUES (?1, ?2, ?3, ?4)",
            params![s.id, s.size.width_mm, s.size.length_mm, s.label],
        )?;
    }
    for p in &d.presets {
        tx.execute(
            "INSERT OR IGNORE INTO presets(id, name, settings, builtin) VALUES (?1, ?2, ?3, 1)",
            params![p.id, p.name, p.settings.to_json()],
        )?;
    }
    for p in &d.machine_profiles {
        tx.execute(
            "INSERT OR IGNORE INTO machine_profiles(id, name, kind, settings) VALUES (?1, ?2, ?3, ?4)",
            params![p.id, p.name, p.kind.key(), p.settings.to_json()],
        )?;
    }
    Ok(())
}

fn overrides(s: &str) -> Result<Overrides> {
    Overrides::from_json(s).map_err(StoreError::Json)
}

fn json<T: serde::Serialize>(v: &T) -> Result<String> {
    serde_json::to_string(v).map_err(|e| StoreError::Json(e.to_string()))
}

fn parse_json(s: &str) -> Result<serde_json::Value> {
    serde_json::from_str(s).map_err(|e| StoreError::Json(e.to_string()))
}

fn found(n: usize, id: &str) -> Result<()> {
    if n == 0 {
        Err(StoreError::NotFound(id.into()))
    } else {
        Ok(())
    }
}

/// Turns user input into an FTS5 query: each word becomes a quoted prefix term (`"brack"*`); quotes
/// and operators in the input are neutralised.
pub fn fts_query(input: &str) -> String {
    input
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(16)
        .map(|w| format!("\"{w}\"*"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::VERSION.is_empty());
    }

    #[test]
    fn fts_query_is_safe() {
        assert_eq!(super::fts_query("brack 12"), "\"brack\"* \"12\"*");
        assert_eq!(super::fts_query("a\" OR b*"), "\"a\"* \"OR\"* \"b\"*");
        assert_eq!(super::fts_query("  "), "");
        assert_eq!(super::fts_query("قطعة-5"), "\"قطعة\"* \"5\"*");
    }
}
