//! The parts library (PLAN §11.10.1–§11.10.3): browsing with search, filters and sorting, the category
//! tree, tags, renaming, batch edits, duplicates and permanent deletion.

use crate::{
    PART_COL_COUNT, PART_COLS_P, Result, Store, StoreError, fts_query, part_row, upsert_part,
};
use nest_core::library_ops::PartDefaults;
use nest_core::model::{Category, Id, LibraryPart, PartRevision, new_id, now_iso};
use nest_geom::PartGeometry;
use nest_geom::shape::Shape;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter, types::Value};
use std::collections::BTreeMap;

/// One entry of a part's drawing history.
#[derive(Clone, Debug, PartialEq)]
pub struct RevisionInfo {
    /// Revision number.
    pub rev: u32,
    /// When it was added.
    pub created_at: String,
    /// Width, mm.
    pub width: f64,
    /// Height, mm.
    pub height: f64,
}

/// Built-in views above the category tree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PartView {
    /// Everything that is not archived.
    #[default]
    All,
    /// Added in the last 30 days.
    Recent,
    /// Used by at least one job, most used first.
    MostUsed,
    /// No category.
    Uncategorized,
    /// Archived parts.
    Archived,
    /// Parts marked as filler.
    Filler,
}

/// `library.sort`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PartSort {
    /// Newest first.
    #[default]
    Recent,
    /// By name.
    Name,
    /// By code.
    Code,
    /// Largest first.
    Size,
    /// Most used first.
    MostUsed,
}

/// What to show. Every filter combines with the others.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartQuery {
    /// Search words (name, code, tags, notes).
    pub text: String,
    /// Built-in view.
    pub view: PartView,
    /// Category, including its subcategories.
    pub category: Option<Id>,
    /// Exact tag.
    pub tag: Option<String>,
    /// Longest side at least this, mm.
    pub min_size: Option<f64>,
    /// Longest side at most this, mm.
    pub max_size: Option<f64>,
    /// Used by a job (`true`) or never used (`false`).
    pub used: Option<bool>,
    /// Order.
    pub sort: PartSort,
    /// Page size (0 = 100).
    pub limit: usize,
    /// Rows to skip.
    pub offset: usize,
}

/// One row of the library.
#[derive(Clone, Debug, PartialEq)]
pub struct PartRow {
    /// The part.
    pub part: LibraryPart,
    /// Width of the current revision, mm.
    pub width: f64,
    /// Height, mm.
    pub height: f64,
    /// Net area, mm².
    pub net_area: f64,
    /// Number of jobs using the part.
    pub jobs: u32,
}

/// A page of results.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartPage {
    /// Rows of this page.
    pub rows: Vec<PartRow>,
    /// Matching parts in all pages.
    pub total: usize,
}

/// A change applied to several parts at once; `None` / empty = unchanged.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatchEdit {
    /// Move to a category (`Some(None)` = Uncategorized).
    pub category: Option<Option<Id>>,
    /// Tags to add.
    pub add_tags: Vec<String>,
    /// Tags to remove.
    pub remove_tags: Vec<String>,
    /// Replace the notes.
    pub notes: Option<String>,
    /// Archive or restore.
    pub archived: Option<bool>,
    /// Filler mark.
    pub filler: Option<bool>,
}

const USED: &str = "(SELECT COUNT(DISTINCT j.job_id) FROM job_items j WHERE j.part_id = p.id)";

fn bad(msg: &str) -> StoreError {
    StoreError::Invalid(msg.into())
}

/// Trimmed, without empty entries and duplicates, in the given order.
pub fn clean_tags<S: AsRef<str>>(tags: &[S]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tags {
        let t = t.as_ref().trim();
        if !t.is_empty() && !out.iter().any(|x| x == t) {
            out.push(t.to_string());
        }
    }
    out
}

impl Store {
    /// Parts matching a query, one page at a time.
    pub fn query_parts(&self, q: &PartQuery) -> Result<PartPage> {
        let mut wh: Vec<String> = Vec::new();
        let mut args: Vec<Value> = Vec::new();
        let put = |args: &mut Vec<Value>, v: Value| {
            args.push(v);
            format!("?{}", args.len())
        };
        wh.push(format!(
            "p.archived = {}",
            u8::from(q.view == PartView::Archived)
        ));
        match q.view {
            PartView::Uncategorized => wh.push("p.category_id IS NULL".into()),
            PartView::Filler => wh.push("p.is_filler = 1".into()),
            PartView::MostUsed => wh.push(format!("{USED} > 0")),
            PartView::Recent => {
                let since = nest_core::model::iso_from_unix(
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_secs())
                        .saturating_sub(30 * 86_400),
                );
                let n = put(&mut args, since.into());
                wh.push(format!("p.created_at >= {n}"));
            }
            PartView::All | PartView::Archived => {}
        }
        let words = fts_query(&q.text);
        if !words.is_empty() {
            let n = put(&mut args, words.into());
            wh.push(format!(
                "p.rowid IN (SELECT rowid FROM parts_fts WHERE parts_fts MATCH {n})"
            ));
        } else if !q.text.trim().is_empty() {
            wh.push("0".into());
        }
        if let Some(c) = &q.category {
            let n = put(&mut args, c.clone().into());
            wh.push(format!(
                "p.category_id IN (WITH RECURSIVE sub(id) AS (SELECT {n} UNION
                   SELECT c.id FROM categories c JOIN sub ON c.parent_id = sub.id) SELECT id FROM sub)"
            ));
        }
        if let Some(t) = &q.tag {
            let n = put(&mut args, t.clone().into());
            wh.push(format!(
                "EXISTS (SELECT 1 FROM json_each(p.tags) WHERE value = {n})"
            ));
        }
        if let Some(v) = q.min_size {
            let n = put(&mut args, v.into());
            wh.push(format!("MAX(r.bbox_w_mm, r.bbox_h_mm) >= {n}"));
        }
        if let Some(v) = q.max_size {
            let n = put(&mut args, v.into());
            wh.push(format!("MAX(r.bbox_w_mm, r.bbox_h_mm) <= {n}"));
        }
        if let Some(u) = q.used {
            wh.push(format!("{USED} {} 0", if u { ">" } else { "=" }));
        }
        let from =
            "FROM parts p JOIN part_revisions r ON r.part_id = p.id AND r.rev = p.current_rev";
        let wh = wh.join(" AND ");
        let total: i64 = self.conn.query_row(
            &format!("SELECT COUNT(*) {from} WHERE {wh}"),
            params_from_iter(args.iter()),
            |r| r.get(0),
        )?;
        let order = match (q.view, q.sort) {
            (PartView::MostUsed, _) | (_, PartSort::MostUsed) => "jobs DESC, p.name COLLATE NOCASE",
            (_, PartSort::Recent) => "p.created_at DESC, p.id DESC",
            (_, PartSort::Name) => "p.name COLLATE NOCASE, p.id",
            (_, PartSort::Code) => "p.code IS NULL, p.code COLLATE NOCASE, p.name COLLATE NOCASE",
            (_, PartSort::Size) => "r.bbox_w_mm * r.bbox_h_mm DESC, p.name COLLATE NOCASE",
        };
        let limit = if q.limit == 0 { 100 } else { q.limit };
        let mut st = self.conn.prepare(&format!(
            "SELECT {PART_COLS_P}, r.bbox_w_mm, r.bbox_h_mm, r.net_area_mm2, {USED} AS jobs
             {from} WHERE {wh} ORDER BY {order} LIMIT {limit} OFFSET {}",
            q.offset
        ))?;
        let rows = st.query_map(params_from_iter(args.iter()), |r| {
            let width = r.get(PART_COL_COUNT)?;
            let height = r.get(PART_COL_COUNT + 1)?;
            let net_area = r.get(PART_COL_COUNT + 2)?;
            let jobs = r.get(PART_COL_COUNT + 3)?;
            Ok(part_row(r)?.map(|part| PartRow {
                part,
                width,
                height,
                net_area,
                jobs,
            }))
        })?;
        Ok(PartPage {
            rows: rows.map(|r| r?).collect::<Result<_>>()?,
            total: total as usize,
        })
    }

    // ---------- categories ----------

    /// Creates a category; the name must be new inside its parent.
    pub fn create_category(&mut self, name: &str, parent: Option<&str>) -> Result<Id> {
        let name = name.trim();
        check_category_name(&self.conn, name, parent, None)?;
        let id = new_id();
        self.conn.execute(
            "INSERT INTO categories(id, name, parent_id, sort_order) VALUES (?1, ?2, ?3,
               (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM categories))",
            params![id, name, parent],
        )?;
        Ok(id)
    }

    /// Categories in display order (siblings by `sort_order`, then name).
    pub fn category_tree(&self) -> Result<Vec<Category>> {
        let mut st = self.conn.prepare(
            "SELECT id, name, parent_id FROM categories ORDER BY sort_order, name COLLATE NOCASE",
        )?;
        let rows = st.query_map([], |r| {
            Ok(Category {
                id: r.get(0)?,
                name: r.get(1)?,
                parent_id: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Parts (not archived) directly in each category.
    pub fn category_counts(&self) -> Result<BTreeMap<Id, usize>> {
        let mut st = self.conn.prepare(
            "SELECT category_id, COUNT(*) FROM parts
             WHERE archived = 0 AND category_id IS NOT NULL GROUP BY category_id",
        )?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Renames a category.
    pub fn rename_category(&mut self, id: &str, name: &str) -> Result<()> {
        let parent = parent_of(&self.conn, id)?;
        let name = name.trim();
        check_category_name(&self.conn, name, parent.as_deref(), Some(id))?;
        self.conn.execute(
            "UPDATE categories SET name = ?2 WHERE id = ?1",
            params![id, name],
        )?;
        Ok(())
    }

    /// Moves a category under another one (`None` = top level). A category cannot move into itself.
    pub fn move_category(&mut self, id: &str, parent: Option<&str>) -> Result<()> {
        let name: String = self.conn.query_row(
            "SELECT name FROM categories WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )?;
        let mut up = parent.map(str::to_string);
        while let Some(u) = up {
            if u == id {
                return Err(bad("a category cannot be moved into itself"));
            }
            up = parent_of(&self.conn, &u)?;
        }
        check_category_name(&self.conn, &name, parent, Some(id))?;
        self.conn.execute(
            "UPDATE categories SET parent_id = ?2 WHERE id = ?1",
            params![id, parent],
        )?;
        Ok(())
    }

    /// Moves a category one step up or down among its siblings.
    pub fn reorder_category(&mut self, id: &str, down: bool) -> Result<()> {
        let parent = parent_of(&self.conn, id)?;
        let mut siblings: Vec<Id> = self
            .category_tree()?
            .into_iter()
            .filter(|c| c.parent_id == parent)
            .map(|c| c.id)
            .collect();
        if let Some(i) = siblings.iter().position(|s| s == id) {
            let j = if down { i + 1 } else { i.wrapping_sub(1) };
            if j < siblings.len() {
                siblings.swap(i, j);
            }
        }
        let tx = self.conn.transaction()?;
        for (n, s) in siblings.iter().enumerate() {
            tx.execute(
                "UPDATE categories SET sort_order = ?2 WHERE id = ?1",
                params![s, n as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Deletes a category. Its parts and subcategories move up to its parent; no part is deleted.
    /// Returns (parts moved, subcategories moved).
    pub fn delete_category(&mut self, id: &str) -> Result<(usize, usize)> {
        let parent = parent_of(&self.conn, id)?;
        self.dissolve_category(id, parent.as_deref())
    }

    /// Moves everything of `from` into `into` and removes `from`.
    pub fn merge_category(&mut self, from: &str, into: &str) -> Result<(usize, usize)> {
        parent_of(&self.conn, into)?;
        let mut up = Some(into.to_string());
        while let Some(u) = up {
            if u == from {
                return Err(bad("a category cannot be merged into itself"));
            }
            up = parent_of(&self.conn, &u)?;
        }
        self.dissolve_category(from, Some(into))
    }

    fn dissolve_category(&mut self, id: &str, target: Option<&str>) -> Result<(usize, usize)> {
        let tx = self.conn.transaction()?;
        let parts = tx.execute(
            "UPDATE parts SET category_id = ?2, updated_at = ?3 WHERE category_id = ?1",
            params![id, target, now_iso()],
        )?;
        let children: Vec<(Id, String)> = tx
            .prepare("SELECT id, name FROM categories WHERE parent_id = ?1")?
            .query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        for (child, name) in &children {
            let mut new_name = name.clone();
            let mut n = 2;
            while sibling_exists(&tx, &new_name, target, Some(child), Some(id))? {
                new_name = format!("{name} ({n})");
                n += 1;
            }
            tx.execute(
                "UPDATE categories SET parent_id = ?2, name = ?3 WHERE id = ?1",
                params![child, target, new_name],
            )?;
        }
        let n = tx.execute("DELETE FROM categories WHERE id = ?1", params![id])?;
        if n == 0 {
            return Err(StoreError::NotFound(id.into()));
        }
        tx.commit()?;
        Ok((parts, children.len()))
    }

    // ---------- tags ----------

    /// Every tag with the number of parts carrying it.
    pub fn all_tags(&self) -> Result<Vec<(String, usize)>> {
        let mut st = self.conn.prepare(
            "SELECT t.value, COUNT(*) FROM parts p, json_each(p.tags) t
             GROUP BY t.value ORDER BY t.value COLLATE NOCASE",
        )?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Renames a tag everywhere (renaming to an existing tag merges them); `None` removes it.
    pub fn rename_tag(&mut self, tag: &str, new: Option<&str>) -> Result<usize> {
        let ids: Vec<Id> = self
            .conn
            .prepare("SELECT p.id FROM parts p, json_each(p.tags) t WHERE t.value = ?1")?
            .query_map(params![tag], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let tx = self.conn.transaction()?;
        for id in &ids {
            let mut p = load_part(&tx, id)?;
            let tags: Vec<String> = p
                .tags
                .iter()
                .filter_map(|t| {
                    if t == tag {
                        new.map(str::to_string)
                    } else {
                        Some(t.clone())
                    }
                })
                .collect();
            p.tags = clean_tags(&tags);
            p.updated_at = now_iso();
            upsert_part(&tx, &p)?;
        }
        tx.commit()?;
        Ok(ids.len())
    }

    // ---------- parts ----------

    /// Renames parts (the label only: no revision, geometry untouched). Empty names are refused and
    /// nothing changes.
    pub fn rename_parts(&mut self, names: &[(Id, String)]) -> Result<()> {
        if names.iter().any(|(_, n)| n.trim().is_empty()) {
            return Err(bad("a part name cannot be empty"));
        }
        let tx = self.conn.transaction()?;
        for (id, name) in names {
            let mut p = load_part(&tx, id)?;
            p.name = name.trim().to_string();
            p.updated_at = now_iso();
            upsert_part(&tx, &p)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Other parts that already have this code.
    pub fn parts_with_code(&self, code: &str, except: &str) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM parts WHERE code = ?1 COLLATE NOCASE AND id <> ?2",
            params![code.trim(), except],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }

    /// Applies one change to several parts, all or nothing.
    pub fn batch_edit(&mut self, ids: &[Id], e: &BatchEdit) -> Result<()> {
        let tx = self.conn.transaction()?;
        for id in ids {
            let mut p = load_part(&tx, id)?;
            if let Some(c) = &e.category {
                p.category_id.clone_from(c);
            }
            let mut tags = p.tags.clone();
            tags.retain(|t| !e.remove_tags.iter().any(|r| r.trim() == t));
            tags.extend(e.add_tags.iter().cloned());
            p.tags = clean_tags(&tags);
            if let Some(n) = &e.notes {
                p.notes.clone_from(n);
            }
            if let Some(a) = e.archived {
                p.archived = a;
            }
            if let Some(f) = e.filler {
                p.is_filler = f;
            }
            p.updated_at = now_iso();
            upsert_part(&tx, &p)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// A new part from the current revision of another one.
    pub fn duplicate_part(&mut self, id: &str, name: &str) -> Result<Id> {
        let src = self.part(id)?;
        let mut rev: PartRevision = self.revision(id, src.current_rev)?;
        let now = now_iso();
        let mut p = src.clone();
        p.id = new_id();
        p.name = name.trim().to_string();
        p.code = None;
        p.archived = false;
        p.created_at.clone_from(&now);
        p.updated_at.clone_from(&now);
        rev.created_at = now;
        self.insert_part(&p, &rev)?;
        Ok(p.id)
    }

    /// Names of the jobs and nests that use a part.
    pub fn part_usage(&self, id: &str) -> Result<(Vec<String>, Vec<String>)> {
        let names = |sql: &str| -> Result<Vec<String>> {
            Ok(self
                .conn
                .prepare(sql)?
                .query_map(params![id], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?)
        };
        Ok((
            names(
                "SELECT DISTINCT j.name FROM job_items i JOIN jobs j ON j.id = i.job_id
                 WHERE i.part_id = ?1 ORDER BY j.name",
            )?,
            names(
                "SELECT DISTINCT n.name FROM nest_parts x JOIN nests n ON n.id = x.nest_id
                 WHERE x.part_id = ?1 ORDER BY n.name",
            )?,
        ))
    }

    /// The drawing history of a part, newest first.
    pub fn revision_list(&self, part_id: &str) -> Result<Vec<RevisionInfo>> {
        let mut st = self.conn.prepare(
            "SELECT rev, created_at, bbox_w_mm, bbox_h_mm FROM part_revisions
             WHERE part_id = ?1 ORDER BY rev DESC",
        )?;
        let rows = st.query_map(params![part_id], |r| {
            Ok(RevisionInfo {
                rev: r.get(0)?,
                created_at: r.get(1)?,
                width: r.get(2)?,
                height: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Makes an older drawing current again, as a new revision (history never changes, R8).
    pub fn restore_revision(&mut self, part_id: &str, rev: u32) -> Result<u32> {
        let mut old = self.revision(part_id, rev)?;
        old.created_at = now_iso();
        old.overrides = self
            .revision(part_id, self.part(part_id)?.current_rev)?
            .overrides;
        self.add_revision(part_id, &old)
    }

    /// The item defaults of a part.
    pub fn part_defaults(&self, part_id: &str) -> Result<PartDefaults> {
        let rev = self.part(part_id)?.current_rev;
        Ok(PartDefaults::read(&self.revision(part_id, rev)?.overrides))
    }

    /// Changes the item defaults of several parts. Jobs that already hold them are not touched.
    pub fn edit_part_defaults(
        &mut self,
        ids: &[Id],
        edit: impl Fn(&mut PartDefaults),
    ) -> Result<()> {
        for id in ids {
            let rev = self.part(id)?.current_rev;
            let old = self.revision(id, rev)?.overrides;
            let mut d = PartDefaults::read(&old);
            edit(&mut d);
            let new = d.write(&old).map_err(StoreError::Json)?;
            self.conn.execute(
                "UPDATE part_revisions SET overrides = ?3 WHERE part_id = ?1 AND rev = ?2",
                params![id, rev, new.to_json()],
            )?;
        }
        Ok(())
    }

    /// Deletes a part for good: only an archived part that no job or nest uses.
    pub fn delete_part(&mut self, id: &str) -> Result<()> {
        if !self.part(id)?.archived {
            return Err(bad("only archived parts can be deleted"));
        }
        let (jobs, nests) = self.part_usage(id)?;
        if !jobs.is_empty() || !nests.is_empty() {
            return Err(bad("the part is used by a job or a nest"));
        }
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM job_fillers WHERE part_id = ?1", params![id])?;
        tx.execute("DELETE FROM part_revisions WHERE part_id = ?1", params![id])?;
        tx.execute("DELETE FROM parts WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(())
    }

    /// A library part with the same shape and marking (any position or rotation; mirror images are
    /// different parts).
    pub fn find_same_shape(&self, g: &PartGeometry) -> Result<Option<Id>> {
        const TOL: f64 = 0.02;
        let s = Shape::new(g);
        let slack = TOL * 2.0 * s.perimeter + 1.0 + 1e-3 * s.net_area;
        let mut st = self.conn.prepare(
            "SELECT p.id, p.current_rev FROM parts p
             JOIN part_revisions r ON r.part_id = p.id AND r.rev = p.current_rev
             WHERE p.archived = 0 AND r.net_area_mm2 BETWEEN ?1 AND ?2
             ORDER BY p.created_at, p.id",
        )?;
        let cands: Vec<(Id, u32)> = st
            .query_map(params![s.net_area - slack, s.net_area + slack], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<std::result::Result<_, _>>()?;
        let marks = |g: &PartGeometry| {
            let mut t: Vec<&str> = g.texts.iter().map(|t| t.text.as_str()).collect();
            t.sort_unstable();
            let len: f64 = g
                .marks
                .iter()
                .flat_map(|m| m.edges.iter())
                .map(|e| e.length())
                .sum();
            (g.marks.len(), len, t.join("\n"))
        };
        let (n, len, text) = marks(g);
        for (id, rev) in cands {
            let other = self.revision(&id, rev)?.geometry;
            let (n2, len2, text2) = marks(&other);
            if n == n2
                && text == text2
                && (len - len2).abs() <= 0.01 * len.max(1.0)
                && Shape::new(&other).match_transform(&s, TOL, false).is_some()
            {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }
}

fn load_part(c: &Connection, id: &str) -> Result<LibraryPart> {
    c.query_row(
        &format!("SELECT {PART_COLS_P} FROM parts p WHERE p.id = ?1"),
        params![id],
        part_row,
    )
    .optional()?
    .ok_or_else(|| StoreError::NotFound(id.into()))?
}

fn parent_of(c: &Connection, id: &str) -> Result<Option<Id>> {
    c.query_row(
        "SELECT parent_id FROM categories WHERE id = ?1",
        params![id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| StoreError::NotFound(id.into()))
}

fn sibling_exists(
    c: &Connection,
    name: &str,
    parent: Option<&str>,
    except: Option<&str>,
    also_except: Option<&str>,
) -> Result<bool> {
    let mut st = c.prepare("SELECT id, name FROM categories WHERE parent_id IS ?1")?;
    let rows: Vec<(Id, String)> = st
        .query_map(params![parent], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    let name = name.to_lowercase();
    Ok(rows.iter().any(|(id, n)| {
        Some(id.as_str()) != except && Some(id.as_str()) != also_except && n.to_lowercase() == name
    }))
}

fn check_category_name(
    c: &Connection,
    name: &str,
    parent: Option<&str>,
    except: Option<&str>,
) -> Result<()> {
    if name.is_empty() {
        return Err(bad("a category name cannot be empty"));
    }
    if sibling_exists(c, name, parent, except, None)? {
        return Err(bad("a category with this name already exists here"));
    }
    Ok(())
}
