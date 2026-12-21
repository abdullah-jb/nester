//! Backups and maintenance (PLAN §12): a daily `VACUUM INTO backups\library-YYYYMMDD.sqlite` keeping
//! the last 14, "Backup now", "Restore from backup", and the weekly integrity check.

use crate::{Result, Store, StoreError};
use nest_core::model::{iso_from_unix, now_iso};
use rusqlite::{OptionalExtension, params};
use std::path::{Path, PathBuf};

/// Daily backups kept.
pub const KEEP_DAILY: usize = 14;

/// Days between integrity checks.
pub const INTEGRITY_EVERY_DAYS: u64 = 7;

fn io(e: impl std::fmt::Display) -> StoreError {
    StoreError::Io(e.to_string())
}

fn today_compact(unix_s: u64) -> String {
    iso_from_unix(unix_s)[..10].replace('-', "")
}

fn now_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Writes today's daily backup if it does not exist yet, then keeps only the newest
/// [`KEEP_DAILY`] daily backups. Returns the new file, if one was written.
pub fn daily(store: &Store, unix_s: u64) -> Result<Option<PathBuf>> {
    let dir = store.backup_dir()?;
    let p = dir.join(format!("library-{}.sqlite", today_compact(unix_s)));
    let wrote = if p.exists() {
        None
    } else {
        store.backup_to(&p)?;
        Some(p)
    };
    prune(&dir, KEEP_DAILY)?;
    Ok(wrote)
}

/// "Backup now": a timestamped copy (never pruned automatically).
pub fn backup_now(store: &Store) -> Result<PathBuf> {
    let dir = store.backup_dir()?;
    let stamp = now_iso().replace([':', '-'], "");
    let mut p = dir.join(format!("library-manual-{stamp}.sqlite"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("library-manual-{stamp}-{n}.sqlite"));
        n += 1;
    }
    store.backup_to(&p)?;
    Ok(p)
}

/// Daily backups in `dir`, newest first.
pub fn daily_backups(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(io)?
        .filter_map(std::result::Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_prefix("library-"))
                .and_then(|n| n.strip_suffix(".sqlite"))
                .is_some_and(|d| d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect();
    v.sort();
    v.reverse();
    Ok(v)
}

/// Deletes daily backups beyond the newest `keep`. Manual and pre-migration backups are never
/// touched.
pub fn prune(dir: &Path, keep: usize) -> Result<usize> {
    let all = daily_backups(dir)?;
    let mut n = 0;
    for p in all.iter().skip(keep) {
        std::fs::remove_file(p).map_err(io)?;
        n += 1;
    }
    Ok(n)
}

/// Every backup in the folder (daily, manual, pre-migration, pre-restore), newest first by name
/// time stamp.
pub fn all_backups(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .map_err(io)?
        .filter_map(std::result::Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "sqlite"))
        .map(|e| {
            let t = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            (t, e.path())
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    Ok(v.into_iter().map(|(_, p)| p).collect())
}

/// Restores a backup over the library at `library`. The library must be closed (drop its `Store`
/// first). The backup is checked first; the current library is kept as
/// `backups/library-before-restore-<time>.sqlite`. Returns that file.
pub fn restore(library: &Path, backup: &Path) -> Result<PathBuf> {
    {
        let b = Store::open_existing_readonly(backup)?;
        let problems = b.integrity_check()?;
        if !problems.is_empty() {
            return Err(StoreError::Io(format!(
                "the backup is damaged: {}",
                problems.join("; ")
            )));
        }
    }
    let dir = library
        .parent()
        .map(|p| p.join("backups"))
        .ok_or_else(|| io("library has no folder"))?;
    std::fs::create_dir_all(&dir).map_err(io)?;
    let stamp = now_iso().replace([':', '-'], "");
    let keep = dir.join(format!("library-before-restore-{stamp}.sqlite"));
    if library.exists() {
        // a consistent single-file copy of the current library (includes its WAL)
        let cur = Store::open(library)?;
        cur.backup_to(&keep)?;
        drop(cur);
    }
    let tmp = library.with_extension("sqlite.restoring");
    std::fs::copy(backup, &tmp).map_err(io)?;
    for ext in ["sqlite-wal", "sqlite-shm"] {
        let _ = std::fs::remove_file(library.with_extension(ext));
    }
    std::fs::rename(&tmp, library).map_err(io)?;
    Ok(keep)
}

/// What [`on_start`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Maintenance {
    /// Daily backup written.
    pub backup: Option<PathBuf>,
    /// Integrity problems found (empty = healthy or not checked).
    pub problems: Vec<String>,
    /// The integrity check ran.
    pub checked: bool,
}

/// Start-up maintenance (run in the background): daily backup and, once a week, the integrity check.
pub fn on_start(store: &Store) -> Result<Maintenance> {
    let now = now_s();
    let mut m = Maintenance {
        backup: daily(store, now)?,
        ..Maintenance::default()
    };
    let last: Option<u64> = store
        .connection()
        .query_row(
            "SELECT value FROM meta WHERE key = 'last_integrity_check'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|s| s.parse().ok());
    if last.is_none_or(|l| now.saturating_sub(l) >= INTEGRITY_EVERY_DAYS * 86_400) {
        m.problems = store.integrity_check()?;
        m.checked = true;
        store.connection().execute(
            "INSERT INTO meta(key, value) VALUES ('last_integrity_check', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![now.to_string()],
        )?;
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest_core::model::{LibraryPart, PartRevision};

    #[test]
    fn daily_backups_are_kept_for_14_days() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(&d.path().join("library.sqlite")).unwrap();
        let day = 86_400;
        let t0 = 1_797_000_000;
        for i in 0..20 {
            assert!(daily(&s, t0 + i * day).unwrap().is_some());
            assert!(
                daily(&s, t0 + i * day + 60).unwrap().is_none(),
                "once a day"
            );
        }
        let dir = s.backup_dir().unwrap();
        let kept = daily_backups(&dir).unwrap();
        assert_eq!(kept.len(), KEEP_DAILY);
        assert!(
            kept[0]
                .to_string_lossy()
                .contains(&today_compact(t0 + 19 * day))
        );
        let manual = backup_now(&s).unwrap();
        let manual2 = backup_now(&s).unwrap();
        assert_ne!(manual, manual2);
        prune(&dir, 1).unwrap();
        assert!(manual.exists(), "manual backups are not pruned");
        assert_eq!(all_backups(&dir).unwrap().len(), 3);
    }

    #[test]
    fn backup_and_restore() {
        let d = tempfile::tempdir().unwrap();
        let lib = d.path().join("library.sqlite");
        let mut s = Store::open(&lib).unwrap();
        let p = LibraryPart::new("Kept part");
        s.insert_part(
            &p,
            &PartRevision::new(&p.id, 1, Default::default(), 1, false),
        )
        .unwrap();
        let b = backup_now(&s).unwrap();
        // later the library changes
        let q = LibraryPart::new("Later part");
        s.insert_part(
            &q,
            &PartRevision::new(&q.id, 1, Default::default(), 1, false),
        )
        .unwrap();
        drop(s);
        let before = restore(&lib, &b).unwrap();
        let s = Store::open(&lib).unwrap();
        let names: Vec<String> = s.parts(true).unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(names, vec!["Kept part".to_string()]);
        assert_eq!(
            s.search_parts("kept", 10).unwrap().len(),
            1,
            "FTS index restored too"
        );
        // the replaced library is kept
        let old = Store::open(&before).unwrap();
        assert_eq!(old.parts(true).unwrap().len(), 2);
        // a damaged backup is refused and the library stays
        let bad = d.path().join("bad.sqlite");
        std::fs::write(&bad, b"not a database at all").unwrap();
        drop(s);
        assert!(restore(&lib, &bad).is_err());
        assert_eq!(Store::open(&lib).unwrap().parts(true).unwrap().len(), 1);
    }

    #[test]
    fn start_up_maintenance() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(&d.path().join("library.sqlite")).unwrap();
        let m = on_start(&s).unwrap();
        assert!(m.backup.is_some() && m.checked && m.problems.is_empty());
        let m = on_start(&s).unwrap();
        assert!(m.backup.is_none() && !m.checked, "once a day / once a week");
    }
}
