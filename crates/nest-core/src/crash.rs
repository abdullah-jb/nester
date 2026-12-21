//! Logging, panic handling and problem reports (PLAN §12 logs, G9, T3.8).
//!
//! * [`init_logging`]: daily rolling files `logs\nest.YYYY-MM-DD.log`, the last 14 kept, written on a
//!   background thread (never blocks the UI).
//! * [`install_panic_hook`]: every panic, on any thread, is logged with its location and a backtrace
//!   and queued as a [`Problem`] the UI shows ("Something went wrong… send a problem report"). Panics
//!   in tasks, the engine runner and the store actor are caught there, so the app keeps running.
//! * [`problem_report`]: a zip with the recent logs, `settings.json`, system information and —
//!   only when the user ticks it — the job's DXF files.

use std::any::Any;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

/// Daily log files kept.
pub const KEEP_LOG_DAYS: usize = 14;

/// Text of a panic payload.
pub fn panic_message(p: &(dyn Any + Send)) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".into()
    }
}

/// A problem the UI should tell the user about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// What was running (task label key, `engine`, `store`, or a thread name).
    pub task: String,
    /// Panic message.
    pub message: String,
    /// `file:line` of the panic, when known.
    pub location: Option<String>,
}

fn queue() -> &'static Mutex<Vec<Problem>> {
    static Q: OnceLock<Mutex<Vec<Problem>>> = OnceLock::new();
    Q.get_or_init(|| Mutex::new(Vec::new()))
}

/// Records a panic caught in a background task or worker (the app keeps running). The panic itself
/// was already logged by the hook; this names the task for the user.
pub fn report_task_panic(task: &str, message: &str) {
    tracing::error!(
        task,
        message,
        "background task failed with an internal error"
    );
    let mut q = queue().lock().unwrap_or_else(PoisonError::into_inner);
    if q.len() < 100 {
        q.push(Problem {
            task: task.to_string(),
            message: message.to_string(),
            location: None,
        });
    }
}

/// Problems since the last call (the UI polls this and shows one message per problem).
pub fn take_problems() -> Vec<Problem> {
    std::mem::take(&mut *queue().lock().unwrap_or_else(PoisonError::into_inner))
}

/// Installs the panic hook (once). Panics are logged with thread, location and backtrace; the
/// previous hook (stderr output) still runs in debug builds.
pub fn install_panic_hook() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let msg = panic_message(info.payload());
            let location = info
                .location()
                .map(|l| format!("{}:{}", l.file(), l.line()));
            let thread = std::thread::current()
                .name()
                .unwrap_or("unnamed")
                .to_string();
            let bt = std::backtrace::Backtrace::force_capture();
            tracing::error!(
                thread = %thread,
                location = location.as_deref().unwrap_or("?"),
                "panic: {msg}\n{bt}"
            );
            if cfg!(debug_assertions) {
                previous(info);
            }
        }));
    });
}

/// Keeps the log writer alive; drop it at exit to flush.
pub struct LogGuard {
    _guard: tracing_appender::non_blocking::WorkerGuard,
    /// Log folder.
    pub dir: PathBuf,
}

impl std::fmt::Debug for LogGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LogGuard").field("dir", &self.dir).finish()
    }
}

/// Starts logging into `dir` (daily files, [`KEEP_LOG_DAYS`] kept). `verbose` adds debug messages.
/// Fails if a global logger is already set (then the existing one keeps working).
pub fn init_logging(dir: &Path, verbose: bool) -> Result<LogGuard, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("nest")
        .filename_suffix("log")
        .max_log_files(KEEP_LOG_DAYS)
        .build(dir)
        .map_err(|e| e.to_string())?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let level = if verbose {
        tracing::Level::DEBUG
    } else {
        tracing::Level::INFO
    };
    let subscriber = tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_thread_names(true)
        .with_max_level(level)
        .finish();
    tracing::subscriber::set_global_default(subscriber).map_err(|e| e.to_string())?;
    tracing::info!(version = crate::VERSION, "Nest started");
    Ok(LogGuard {
        _guard: guard,
        dir: dir.to_path_buf(),
    })
}

/// Log files in `dir`, newest first.
pub fn log_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("nest") && n.ends_with(".log"))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v.reverse();
    v
}

/// What goes into a problem report.
#[derive(Clone, Debug, Default)]
pub struct ReportInput {
    /// Log folder (the newest 3 files are included).
    pub logs: PathBuf,
    /// `settings.json`, if it exists.
    pub settings: Option<PathBuf>,
    /// DXF files of the job; included only when the user ticked "include DXF files".
    pub dxf: Vec<PathBuf>,
    /// The user's description, if any.
    pub note: String,
}

/// Largest single file put into a report.
pub const REPORT_MAX_FILE: u64 = 50 * 1024 * 1024;

/// Writes a problem report zip to `out` and returns its path.
pub fn problem_report(input: &ReportInput, out: &Path) -> Result<PathBuf, String> {
    let err = |e: &dyn std::fmt::Display| e.to_string();
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d).map_err(|e| err(&e))?;
    }
    let file = std::fs::File::create(out).map_err(|e| err(&e))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut add = |name: &str, bytes: &[u8]| -> Result<(), String> {
        zip.start_file(name, opts).map_err(|e| err(&e))?;
        zip.write_all(bytes).map_err(|e| err(&e))
    };
    let info = format!(
        "Nest {}\nOS: {} {}\nCPU threads: {}\nTime: {}\nProblems this session:\n{}\n\nNote:\n{}\n",
        crate::VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::thread::available_parallelism().map_or(0, |n| n.get()),
        crate::model::now_iso(),
        queue()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|p| format!("- {}: {}", p.task, p.message))
            .collect::<Vec<_>>()
            .join("\n"),
        input.note
    );
    add("system.txt", info.as_bytes())?;
    for p in log_files(&input.logs).into_iter().take(3) {
        if let Some(bytes) = read_capped(&p) {
            add(&format!("logs/{}", file_name(&p)), &bytes)?;
        }
    }
    if let Some(s) = &input.settings
        && let Some(bytes) = read_capped(s)
    {
        add("settings.json", &bytes)?;
    }
    for (i, p) in input.dxf.iter().enumerate() {
        if let Some(bytes) = read_capped(p) {
            add(&format!("dxf/{i:03}_{}", file_name(p)), &bytes)?;
        }
    }
    zip.finish().map_err(|e| err(&e))?;
    Ok(out.to_path_buf())
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().replace(['/', '\\'], "_"))
        .unwrap_or_else(|| "file".into())
}

fn read_capped(p: &Path) -> Option<Vec<u8>> {
    let m = std::fs::metadata(p).ok()?;
    if !m.is_file() || m.len() > REPORT_MAX_FILE {
        return None;
    }
    std::fs::read(p).ok()
}
