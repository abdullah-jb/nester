//! Files of the app (PLAN §12): the data folder, atomic writes, autosave and crash recovery, and the
//! single-instance lock.
//!
//! * [`AppPaths`]: `%APPDATA%\Nest\` with `library.sqlite`, `settings.json`, `recovery\`, `backups\`,
//!   `logs\`.
//! * [`write_atomic`]: temp file in the same folder + flush + rename, so a crash never leaves a
//!   half-written file.
//! * [`Recovery`]: the open job's working state ([`Doc`]) in `recovery\<key>.json.zst`, written by
//!   autosave (never a new nest version) and offered on the next start when it is newer than the saved
//!   state.
//! * [`Autosaver`]: decides when to autosave (`general.autosave_interval_s`, 0 = off, plus after each
//!   nest run).
//! * [`InstanceLock`]: a second launch finds the lock held and asks the running window to come to the
//!   front.

use crate::commands::Doc;
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Where the app keeps its files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPaths {
    /// Data folder.
    pub data: PathBuf,
}

impl AppPaths {
    /// The standard location (`%APPDATA%\Nest` on Windows), or `None` if the system has no home
    /// folder.
    pub fn standard() -> Option<AppPaths> {
        directories::ProjectDirs::from("", "", "Nest").map(|d| AppPaths {
            data: d.config_dir().to_path_buf(),
        })
    }

    /// A custom folder (portable mode, tests).
    pub fn at(dir: &Path) -> AppPaths {
        AppPaths {
            data: dir.to_path_buf(),
        }
    }

    /// `library.sqlite`.
    pub fn library(&self) -> PathBuf {
        self.data.join("library.sqlite")
    }

    /// `settings.json`.
    pub fn settings(&self) -> PathBuf {
        self.data.join("settings.json")
    }

    /// `recovery\`.
    pub fn recovery(&self) -> PathBuf {
        self.data.join("recovery")
    }

    /// `backups\`.
    pub fn backups(&self) -> PathBuf {
        self.data.join("backups")
    }

    /// `logs\`.
    pub fn logs(&self) -> PathBuf {
        self.data.join("logs")
    }

    /// Creates the folders.
    pub fn create(&self) -> std::io::Result<()> {
        for d in [
            self.data.clone(),
            self.recovery(),
            self.backups(),
            self.logs(),
        ] {
            std::fs::create_dir_all(d)?;
        }
        Ok(())
    }
}

/// Writes a file atomically: a temp file next to it, flushed to disk, then renamed over the target.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".into());
    let tmp = dir.join(format!(".{name}.{}.{}.tmp", std::process::id(), unix_ms()));
    let res = (|| {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// Milliseconds since 1970.
pub fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

// ---------------------------------------------------------------------------------------------------
// Recovery files
// ---------------------------------------------------------------------------------------------------

const RECOVERY_FORMAT: &str = "nest-recovery";
const RECOVERY_VERSION: u32 = 1;

/// The content of a recovery file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecoveryFile {
    /// Format marker.
    pub format: String,
    /// Format version.
    pub version: u32,
    /// When it was written (unix ms).
    pub written_ms: u64,
    /// Job name (shown in the Restore prompt).
    pub job_name: String,
    /// The working state.
    pub job: crate::project::Job,
    /// The nest result on the canvas.
    pub solution: Option<nest_engine::solution::Solution>,
}

/// The saved nest the open job belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionNest {
    /// Job id.
    pub job_id: String,
    /// Nest id.
    pub nest_id: String,
    /// Nest name.
    pub name: String,
}

/// What the app was doing: written while it runs and when it closes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    /// The window was closed normally (`false` while the app runs, so a crash leaves `false`).
    pub clean: bool,
    /// The saved nest that was open.
    pub nest: Option<SessionNest>,
}

impl Session {
    /// The recovery key of the open work.
    pub fn key(&self) -> &str {
        self.nest.as_ref().map_or("unsaved", |n| n.job_id.as_str())
    }
}

/// A recovery file found on disk.
#[derive(Clone, Debug, PartialEq)]
pub struct RecoveryInfo {
    /// Key (the job id, or `unsaved` for a job never saved).
    pub key: String,
    /// Path.
    pub path: PathBuf,
    /// When it was written (unix ms).
    pub written_ms: u64,
    /// Job name.
    pub job_name: String,
}

/// A recovery operation failed.
#[derive(Debug, thiserror::Error)]
pub enum RecoveryError {
    /// File system.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// Broken or foreign file.
    #[error("recovery file is damaged: {0}")]
    Damaged(String),
}

/// The recovery folder.
#[derive(Clone, Debug)]
pub struct Recovery {
    dir: PathBuf,
}

impl Recovery {
    /// Recovery files live in `dir`.
    pub fn new(dir: &Path) -> Recovery {
        Recovery {
            dir: dir.to_path_buf(),
        }
    }

    fn path(&self, key: &str) -> PathBuf {
        let safe: String = key
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.dir.join(format!("{safe}.json.zst"))
    }

    /// Writes the working state of a job (atomic). Returns the time written.
    pub fn save(&self, key: &str, doc: &Doc) -> Result<u64, RecoveryError> {
        let f = RecoveryFile {
            format: RECOVERY_FORMAT.into(),
            version: RECOVERY_VERSION,
            written_ms: unix_ms(),
            job_name: doc.job.name.clone(),
            job: doc.job.clone(),
            solution: doc.solution.clone(),
        };
        let json = serde_json::to_vec(&f).map_err(|e| RecoveryError::Damaged(e.to_string()))?;
        let z = zstd::bulk::compress(&json, 3)?;
        write_atomic(&self.path(key), &z)?;
        Ok(f.written_ms)
    }

    /// Reads a recovery file.
    pub fn load(&self, key: &str) -> Result<(Doc, RecoveryInfo), RecoveryError> {
        let p = self.path(key);
        let f = read_file(&p)?;
        let info = RecoveryInfo {
            key: key.into(),
            path: p,
            written_ms: f.written_ms,
            job_name: f.job_name.clone(),
        };
        let mut job = f.job;
        job.repair_uid_counter();
        Ok((
            Doc {
                job,
                solution: f.solution,
                run: 0,
            },
            info,
        ))
    }

    /// Deletes a recovery file (after a normal save, or "Discard").
    pub fn discard(&self, key: &str) -> std::io::Result<()> {
        match std::fs::remove_file(self.path(key)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Moves a recovery file out of the way instead of deleting it: the last one set aside is kept
    /// as `<key>.old`.
    pub fn set_aside(&self, key: &str) -> std::io::Result<()> {
        let p = self.path(key);
        match std::fs::rename(&p, p.with_extension("old")) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// What the app was doing when it was last running (`session.json`). Missing or damaged = `None`.
    pub fn read_session(&self) -> Option<Session> {
        let s = std::fs::read(self.dir.join("session.json")).ok()?;
        serde_json::from_slice(&s).ok()
    }

    /// Writes `session.json` (atomic).
    pub fn write_session(&self, s: &Session) -> std::io::Result<()> {
        let json = serde_json::to_vec(s).map_err(std::io::Error::other)?;
        write_atomic(&self.dir.join("session.json"), &json)
    }

    /// Every readable recovery file (damaged ones are skipped and left alone).
    pub fn list(&self) -> Vec<RecoveryInfo> {
        let Ok(rd) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut out: Vec<RecoveryInfo> = rd
            .filter_map(Result::ok)
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                let key = name.strip_suffix(".json.zst")?.to_string();
                let f = read_file(&e.path()).ok()?;
                Some(RecoveryInfo {
                    key,
                    path: e.path(),
                    written_ms: f.written_ms,
                    job_name: f.job_name,
                })
            })
            .collect();
        out.sort_by_key(|r| std::cmp::Reverse(r.written_ms));
        out
    }

    /// Recovery files to offer on start: newer than the saved state of their job (`saved_ms(key)`:
    /// last save time in unix ms, `None` = never saved).
    pub fn pending(&self, saved_ms: impl Fn(&str) -> Option<u64>) -> Vec<RecoveryInfo> {
        self.list()
            .into_iter()
            .filter(|r| saved_ms(&r.key).is_none_or(|s| r.written_ms > s))
            .collect()
    }
}

fn read_file(p: &Path) -> Result<RecoveryFile, RecoveryError> {
    let bytes = std::fs::read(p)?;
    let mut json = Vec::new();
    let dec = zstd::stream::read::Decoder::new(bytes.as_slice())
        .map_err(|e| RecoveryError::Damaged(e.to_string()))?;
    std::io::Read::read_to_end(&mut std::io::Read::take(dec, 1 << 30), &mut json)
        .map_err(|e| RecoveryError::Damaged(e.to_string()))?;
    let f: RecoveryFile =
        serde_json::from_slice(&json).map_err(|e| RecoveryError::Damaged(e.to_string()))?;
    if f.format != RECOVERY_FORMAT || f.version > RECOVERY_VERSION {
        return Err(RecoveryError::Damaged(format!(
            "format {} v{}",
            f.format, f.version
        )));
    }
    Ok(f)
}

// ---------------------------------------------------------------------------------------------------
// Autosave timing
// ---------------------------------------------------------------------------------------------------

/// When to autosave: every `interval` while there are unsaved changes, and right after a nest run.
#[derive(Clone, Debug)]
pub struct Autosaver {
    interval: Option<Duration>,
    last: Instant,
    dirty: bool,
}

impl Autosaver {
    /// `interval_s` = `general.autosave_interval_s` (0 = off).
    pub fn new(interval_s: u64) -> Autosaver {
        Autosaver {
            interval: (interval_s > 0).then(|| Duration::from_secs(interval_s)),
            last: Instant::now(),
            dirty: false,
        }
    }

    /// The document changed.
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Call often (e.g. every second); true = write the recovery file now.
    pub fn due(&mut self, now: Instant) -> bool {
        match self.interval {
            Some(i) if self.dirty && now.duration_since(self.last) >= i => {
                self.last = now;
                self.dirty = false;
                true
            }
            _ => false,
        }
    }

    /// A nest run finished: save now (if autosave is on).
    pub fn after_run(&mut self, now: Instant) -> bool {
        if self.interval.is_some() {
            self.last = now;
            self.dirty = false;
            true
        } else {
            false
        }
    }

    /// Changes are waiting for the next autosave (and autosave is on).
    pub fn pending(&self) -> bool {
        self.interval.is_some() && self.dirty
    }

    /// Autosave is on.
    pub fn enabled(&self) -> bool {
        self.interval.is_some()
    }

    /// The job was saved normally.
    pub fn saved(&mut self, now: Instant) {
        self.dirty = false;
        self.last = now;
    }
}

// ---------------------------------------------------------------------------------------------------
// Single instance
// ---------------------------------------------------------------------------------------------------

/// The single-instance lock. Held for the life of the app; released when dropped or when the process
/// dies (the OS drops the lock).
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
    focus: PathBuf,
}

/// Result of [`InstanceLock::acquire`].
#[derive(Debug)]
pub enum Instance {
    /// This is the first instance.
    First(InstanceLock),
    /// Another instance runs; it was asked to come to the front.
    AlreadyRunning,
}

impl InstanceLock {
    /// Tries to become the only running instance (lock file `nest.lock` in `data`). When another
    /// instance holds it, a focus request is left for it and `AlreadyRunning` is returned.
    pub fn acquire(data: &Path) -> std::io::Result<Instance> {
        std::fs::create_dir_all(data)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(data.join("nest.lock"))?;
        let focus = data.join("focus.request");
        match file.try_lock() {
            Ok(()) => {
                let _ = std::fs::remove_file(&focus);
                Ok(Instance::First(InstanceLock { _file: file, focus }))
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                write_atomic(&focus, unix_ms().to_string().as_bytes())?;
                Ok(Instance::AlreadyRunning)
            }
            Err(std::fs::TryLockError::Error(e)) => Err(e),
        }
    }

    /// Whether a second launch asked this window to come to the front (poll about once a second).
    pub fn focus_requested(&self) -> bool {
        std::fs::remove_file(&self.focus).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Job, JobItem};
    use crate::settings::AppSettings;

    #[test]
    fn session_and_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let r = Recovery::new(dir.path());
        assert_eq!(r.read_session(), None);
        let s = Session {
            clean: true,
            nest: Some(SessionNest {
                job_id: "j1".into(),
                nest_id: "n1".into(),
                name: "Gate".into(),
            }),
        };
        r.write_session(&s).unwrap();
        assert_eq!(r.read_session(), Some(s.clone()));
        assert_eq!(s.key(), "j1");
        assert_eq!(Session::default().key(), "unsaved");
        std::fs::write(dir.path().join("session.json"), b"junk").unwrap();
        assert_eq!(r.read_session(), None);

        let doc = Doc {
            job: Job::new(&AppSettings::default()),
            solution: None,
            run: 0,
        };
        r.save("unsaved", &doc).unwrap();
        r.set_aside("unsaved").unwrap();
        r.set_aside("unsaved").unwrap(); // nothing there: fine
        assert!(r.load("unsaved").is_err() && r.list().is_empty());
        assert!(dir.path().join("unsaved.json.old").exists());
    }
    use nest_geom::{Contour, Edge, Island, P2, PartGeometry};

    pub(crate) fn sample_doc() -> Doc {
        let p = |x, y| P2 { x, y };
        let pts = [p(0.0, 0.0), p(40.0, 0.0), p(40.0, 20.0), p(0.0, 20.0)];
        let g = PartGeometry {
            islands: vec![Island {
                outer: Contour::new(
                    (0..4)
                        .map(|i| Edge::Line {
                            a: pts[i],
                            b: pts[(i + 1) % 4],
                        })
                        .collect(),
                ),
                holes: vec![],
            }],
            ..PartGeometry::default()
        };
        let mut job = Job::new(&AppSettings::default());
        job.name = "Order 17".into();
        for i in 0..3 {
            let uid = job.next_uid();
            job.items
                .push(JobItem::new(uid, &format!("p{i}"), "a.dxf", &g, 2 + i, 2, true).unwrap());
        }
        Doc {
            run: 0,
            job,
            solution: None,
        }
    }

    #[test]
    fn atomic_write_replaces_whole_files() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("sub").join("settings.json");
        write_atomic(&p, b"{\"a\":1}").unwrap();
        write_atomic(&p, b"{\"a\":2}").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"{\"a\":2}");
        let leftovers = std::fs::read_dir(p.parent().unwrap()).unwrap().count();
        assert_eq!(leftovers, 1, "no temp files left");
    }

    #[test]
    fn recovery_round_trip_and_pending() {
        let d = tempfile::tempdir().unwrap();
        let r = Recovery::new(d.path());
        let doc = sample_doc();
        let t = r.save("job-1", &doc).unwrap();
        let (back, info) = r.load("job-1").unwrap();
        assert_eq!(back, doc);
        assert_eq!(info.job_name, "Order 17");
        // new ids after a restore do not collide
        let mut j = back.job.clone();
        assert!(j.next_uid() > doc.job.items.iter().map(|i| i.uid).max().unwrap());
        // pending: newer than the saved state, or never saved
        assert_eq!(r.pending(|_| None).len(), 1);
        assert_eq!(r.pending(|_| Some(t - 1)).len(), 1);
        assert!(r.pending(|_| Some(t)).is_empty());
        // damaged files are skipped, not deleted
        std::fs::write(d.path().join("bad.json.zst"), b"nope").unwrap();
        assert_eq!(r.list().len(), 1);
        assert!(d.path().join("bad.json.zst").exists());
        r.discard("job-1").unwrap();
        r.discard("job-1").unwrap();
        assert!(r.list().is_empty());
        assert!(r.load("job-1").is_err());
    }

    #[test]
    fn autosave_timing() {
        let t0 = Instant::now();
        let mut a = Autosaver::new(60);
        assert!(!a.due(t0 + Duration::from_secs(120)), "nothing changed");
        a.mark_dirty();
        assert!(!a.due(t0 + Duration::from_secs(30)));
        assert!(a.due(t0 + Duration::from_secs(61)));
        assert!(!a.due(t0 + Duration::from_secs(62)));
        assert!(a.after_run(t0));
        let mut off = Autosaver::new(0);
        off.mark_dirty();
        assert!(!off.due(t0 + Duration::from_secs(10_000)));
        assert!(!off.after_run(t0));
    }

    #[test]
    fn second_instance_is_detected_and_asks_for_focus() {
        let d = tempfile::tempdir().unwrap();
        let first = match InstanceLock::acquire(d.path()).unwrap() {
            Instance::First(l) => l,
            Instance::AlreadyRunning => panic!("first launch"),
        };
        assert!(!first.focus_requested());
        assert!(matches!(
            InstanceLock::acquire(d.path()).unwrap(),
            Instance::AlreadyRunning
        ));
        assert!(first.focus_requested());
        assert!(!first.focus_requested(), "consumed");
        drop(first);
        assert!(matches!(
            InstanceLock::acquire(d.path()).unwrap(),
            Instance::First(_)
        ));
    }

    #[test]
    fn standard_paths_have_the_plan_layout() {
        let p = AppPaths::at(Path::new("/x/Nest"));
        assert!(p.library().ends_with("library.sqlite"));
        assert!(p.recovery().ends_with("recovery"));
        let d = tempfile::tempdir().unwrap();
        AppPaths::at(d.path()).create().unwrap();
        assert!(d.path().join("backups").is_dir());
    }
}
