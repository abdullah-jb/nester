//! Background work (PLAN §6.7): the task manager and the engine runner.
//!
//! * [`TaskManager`] runs any job on its own thread with a label, a progress value and a cancel token.
//!   Starting a task never blocks the caller; results arrive on a channel. A panic inside a task becomes
//!   a failed result and is logged (G9).
//! * [`EngineRunner`] runs a [`NestPlan`] on the engine and forwards its events, throttled to at most
//!   4 `Improved` and 10 `Progress` events per second (the final best result is always delivered).
//!
//! Cancellation is cooperative: tasks poll [`TaskCtx::is_cancelled`] at least every 50 ms of work.

use crate::project::NestPlan;
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use nest_engine::engine::{EngineEvent, Summary, nest};
use nest_engine::optimize::CancelToken;
use nest_engine::solution::Solution;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Task id.
pub type TaskId = u64;

/// State of a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    /// Running.
    Running,
    /// Finished normally.
    Done,
    /// Stopped by the user.
    Cancelled,
    /// Ended with an error or a panic.
    Failed,
}

/// What the status bar shows of one task.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskInfo {
    /// Id.
    pub id: TaskId,
    /// i18n key of the label (e.g. `task-import`).
    pub label: String,
    /// 0–1, `None` = indeterminate.
    pub progress: Option<f32>,
    /// State.
    pub state: TaskState,
    /// Error text when failed.
    pub error: Option<String>,
}

/// Progress value meaning "indeterminate".
const INDETERMINATE: u32 = u32::MAX;

struct Entry {
    id: TaskId,
    label: String,
    progress: Arc<AtomicU32>,
    cancel: CancelToken,
    state: TaskState,
    error: Option<String>,
}

/// Given to the task body.
#[derive(Clone)]
pub struct TaskCtx {
    progress: Arc<AtomicU32>,
    cancel: CancelToken,
}

impl TaskCtx {
    /// Reports progress 0–1.
    pub fn set_progress(&self, p: f32) {
        let v = (p.clamp(0.0, 1.0) * 1_000_000.0) as u32;
        self.progress.store(v, Ordering::Relaxed);
    }

    /// Whether the user asked to stop.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    /// The token (to pass to the engine).
    pub fn cancel_token(&self) -> CancelToken {
        self.cancel.clone()
    }
}

/// The result of a task.
#[derive(Debug)]
pub enum TaskResult<T> {
    /// The body returned.
    Done(T),
    /// The body returned after the task was cancelled (its value may be partial).
    Cancelled(Option<T>),
    /// The body returned an error or panicked.
    Failed(String),
}

/// Registry of background tasks. Cheap to clone (shared).
#[derive(Clone, Default)]
pub struct TaskManager {
    inner: Arc<Mutex<Vec<Entry>>>,
    next: Arc<AtomicU64>,
}

impl std::fmt::Debug for TaskManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskManager")
            .field("tasks", &self.list().len())
            .finish()
    }
}

impl TaskManager {
    /// An empty manager.
    pub fn new() -> TaskManager {
        TaskManager::default()
    }

    fn with<R>(&self, f: impl FnOnce(&mut Vec<Entry>) -> R) -> R {
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        f(&mut g)
    }

    /// Starts `body` on a new thread and returns at once. The result (or the panic) arrives on the
    /// returned channel; the task stays listed until [`TaskManager::clear_finished`].
    pub fn spawn<T, F>(&self, label: &str, body: F) -> (TaskId, Receiver<TaskResult<T>>)
    where
        T: Send + 'static,
        F: FnOnce(&TaskCtx) -> Result<T, String> + Send + 'static,
    {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let ctx = TaskCtx {
            progress: Arc::new(AtomicU32::new(INDETERMINATE)),
            cancel: CancelToken::new(),
        };
        self.with(|v| {
            v.push(Entry {
                id,
                label: label.to_string(),
                progress: ctx.progress.clone(),
                cancel: ctx.cancel.clone(),
                state: TaskState::Running,
                error: None,
            });
        });
        let (tx, rx) = bounded(1);
        let me = self.clone();
        let label = label.to_string();
        let spawned = std::thread::Builder::new()
            .name(format!("task-{id}"))
            .spawn(move || {
                let out = std::panic::catch_unwind(AssertUnwindSafe(|| body(&ctx)));
                let cancelled = ctx.is_cancelled();
                let (res, state, err) = match out {
                    Ok(Ok(v)) if cancelled => {
                        (TaskResult::Cancelled(Some(v)), TaskState::Cancelled, None)
                    }
                    Ok(Ok(v)) => (TaskResult::Done(v), TaskState::Done, None),
                    Ok(Err(_)) if cancelled => {
                        (TaskResult::Cancelled(None), TaskState::Cancelled, None)
                    }
                    Ok(Err(e)) => (TaskResult::Failed(e.clone()), TaskState::Failed, Some(e)),
                    Err(p) => {
                        let msg = crate::crash::panic_message(p.as_ref());
                        crate::crash::report_task_panic(&label, &msg);
                        (
                            TaskResult::Failed(format!("internal error: {msg}")),
                            TaskState::Failed,
                            Some(msg),
                        )
                    }
                };
                me.finish(id, state, err);
                let _ = tx.send(res);
            });
        if let Err(e) = spawned {
            self.finish(id, TaskState::Failed, Some(e.to_string()));
            let (tx, rx) = bounded(1);
            let _ = tx.send(TaskResult::Failed(e.to_string()));
            return (id, rx);
        }
        (id, rx)
    }

    fn finish(&self, id: TaskId, state: TaskState, error: Option<String>) {
        self.with(|v| {
            if let Some(e) = v.iter_mut().find(|e| e.id == id) {
                e.state = state;
                e.error = error;
            }
        });
    }

    /// Asks a task to stop (cooperative). Returns whether it was running.
    pub fn cancel(&self, id: TaskId) -> bool {
        self.with(|v| match v.iter().find(|e| e.id == id) {
            Some(e) if e.state == TaskState::Running => {
                e.cancel.cancel();
                true
            }
            _ => false,
        })
    }

    /// Asks every running task to stop (app exit).
    pub fn cancel_all(&self) {
        self.with(|v| v.iter().for_each(|e| e.cancel.cancel()));
    }

    /// The tasks, oldest first.
    pub fn list(&self) -> Vec<TaskInfo> {
        self.with(|v| {
            v.iter()
                .map(|e| {
                    let p = e.progress.load(Ordering::Relaxed);
                    TaskInfo {
                        id: e.id,
                        label: e.label.clone(),
                        progress: (p != INDETERMINATE).then(|| p as f32 / 1_000_000.0),
                        state: e.state,
                        error: e.error.clone(),
                    }
                })
                .collect()
        })
    }

    /// Number of running tasks.
    pub fn running(&self) -> usize {
        self.with(|v| v.iter().filter(|e| e.state == TaskState::Running).count())
    }

    /// Forgets finished tasks.
    pub fn clear_finished(&self) {
        self.with(|v| v.retain(|e| e.state == TaskState::Running));
    }
}

// ---------------------------------------------------------------------------------------------------
// Engine runner
// ---------------------------------------------------------------------------------------------------

/// An event of a nest run, as the UI receives it.
#[derive(Clone, Debug)]
pub enum RunEvent {
    /// Progress (≤ 10 per second).
    Progress {
        /// Time since the start.
        elapsed: Duration,
        /// Improvement iterations.
        iterations: u64,
        /// Best so far.
        best: Option<Summary>,
    },
    /// A better solution (≤ 4 per second; the newest one wins).
    Improved(Arc<Solution>),
    /// The final best solution (also after Stop).
    Finished(Arc<Solution>),
    /// The run failed (engine error or panic).
    Failed(String),
}

/// A running nest.
#[derive(Debug)]
pub struct RunHandle {
    /// Events; `Finished` or `Failed` comes last.
    pub events: Receiver<RunEvent>,
    cancel: CancelToken,
}

impl RunHandle {
    /// Stop: the run ends quickly and delivers its best solution as `Finished`.
    pub fn stop(&self) {
        self.cancel.cancel();
    }
}

/// Throttle limits (§6.7).
#[derive(Clone, Copy, Debug)]
pub struct Throttle {
    /// Minimum time between `Improved` events.
    pub improved: Duration,
    /// Minimum time between `Progress` events.
    pub progress: Duration,
}

impl Default for Throttle {
    fn default() -> Self {
        Throttle {
            improved: Duration::from_millis(250),
            progress: Duration::from_millis(100),
        }
    }
}

/// Starts nest runs.
#[derive(Clone, Copy, Debug, Default)]
pub struct EngineRunner {
    /// Event limits.
    pub throttle: Throttle,
}

impl EngineRunner {
    /// Starts a run of `plan` on a background thread and returns at once.
    pub fn start(&self, plan: &NestPlan) -> RunHandle {
        let requests = plan.requests();
        let opts = plan.opts;
        let cancel = CancelToken::new();
        let (out_tx, out_rx) = unbounded();
        let throttle = self.throttle;
        let token = cancel.clone();
        let spawned = std::thread::Builder::new()
            .name("engine-runner".into())
            .spawn(move || {
                let (ev_tx, ev_rx) = std::sync::mpsc::channel();
                let worker_token = token.clone();
                // the engine runs on its own thread; this thread throttles its events
                let worker = std::thread::Builder::new()
                    .name("engine".into())
                    .spawn(move || {
                        std::panic::catch_unwind(AssertUnwindSafe(|| {
                            nest(requests, opts, &worker_token, &ev_tx)
                        }))
                    });
                let worker = match worker {
                    Ok(w) => w,
                    Err(e) => {
                        let _ = out_tx.send(RunEvent::Failed(e.to_string()));
                        return;
                    }
                };
                forward(&ev_rx, &out_tx, throttle);
                let ev = match worker.join() {
                    Ok(Ok(Ok(sol))) => RunEvent::Finished(Arc::new(sol)),
                    Ok(Ok(Err(e))) => RunEvent::Failed(e.to_string()),
                    Ok(Err(p)) | Err(p) => {
                        let msg = crate::crash::panic_message(p.as_ref());
                        crate::crash::report_task_panic("engine", &msg);
                        RunEvent::Failed(format!("internal error: {msg}"))
                    }
                };
                let _ = out_tx.send(ev);
            });
        if let Err(e) = spawned {
            let (tx, rx) = unbounded();
            let _ = tx.send(RunEvent::Failed(e.to_string()));
            return RunHandle { events: rx, cancel };
        }
        RunHandle {
            events: out_rx,
            cancel,
        }
    }
}

/// Forwards engine events until the engine's channel closes, throttled; a held-back `Improved` is
/// flushed before the end.
fn forward(rx: &std::sync::mpsc::Receiver<EngineEvent>, tx: &Sender<RunEvent>, t: Throttle) {
    let t0 = Instant::now();
    let mut last_improved: Option<Instant> = None;
    let mut last_progress: Option<Instant> = None;
    let mut pending: Option<Arc<Solution>> = None;
    loop {
        let wait = match (&pending, last_improved) {
            (Some(_), Some(l)) => t.improved.saturating_sub(l.elapsed()),
            _ => Duration::from_millis(50),
        };
        match rx.recv_timeout(wait.max(Duration::from_millis(1))) {
            Ok(EngineEvent::Improved(s)) => pending = Some(s),
            Ok(EngineEvent::Progress {
                iterations, best, ..
            }) => {
                if last_progress.is_none_or(|l| l.elapsed() >= t.progress) {
                    last_progress = Some(Instant::now());
                    let _ = tx.send(RunEvent::Progress {
                        elapsed: t0.elapsed(),
                        iterations,
                        best,
                    });
                }
            }
            Ok(EngineEvent::Finished(_) | EngineEvent::Failed(_)) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if last_improved.is_none_or(|l| l.elapsed() >= t.improved)
            && let Some(s) = pending.take()
        {
            last_improved = Some(Instant::now());
            let _ = tx.send(RunEvent::Improved(s));
        }
    }
    if let Some(s) = pending {
        let _ = tx.send(RunEvent::Improved(s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_never_blocks_and_cancel_stops_quickly() {
        let tm = TaskManager::new();
        let t = Instant::now();
        let (id, rx) = tm.spawn("task-test", |ctx| {
            let mut n = 0u64;
            while !ctx.is_cancelled() {
                std::thread::sleep(Duration::from_millis(5));
                n += 1;
                ctx.set_progress((n % 100) as f32 / 100.0);
            }
            Ok(n)
        });
        assert!(
            t.elapsed() < Duration::from_millis(50),
            "spawn returned at once"
        );
        // wait for the first progress report (sleep granularity is ~15 ms on Windows)
        let deadline = Instant::now() + Duration::from_secs(2);
        while tm.list()[0].progress.is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(tm.running(), 1);
        assert!(tm.list()[0].progress.is_some());
        let c = Instant::now();
        assert!(tm.cancel(id));
        let r = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(c.elapsed() < Duration::from_millis(100));
        assert!(matches!(r, TaskResult::Cancelled(Some(_))));
        assert_eq!(tm.list()[0].state, TaskState::Cancelled);
        assert!(!tm.cancel(id), "already finished");
        tm.clear_finished();
        assert!(tm.list().is_empty());
    }

    #[test]
    fn errors_and_panics_become_failed_results() {
        let tm = TaskManager::new();
        let (_, rx) = tm.spawn::<(), _>("task-bad", |_| Err("disk full".into()));
        assert!(matches!(rx.recv().unwrap(), TaskResult::Failed(e) if e == "disk full"));
        let (_, rx) = tm.spawn::<(), _>("task-panic", |_| panic!("boom in worker"));
        match rx.recv().unwrap() {
            TaskResult::Failed(e) => assert!(e.contains("boom in worker")),
            other => panic!("{other:?}"),
        }
        let l = tm.list();
        assert!(l.iter().all(|t| t.state == TaskState::Failed));
        // the manager still works after a panic
        let (_, rx) = tm.spawn("task-ok", |_| Ok(5));
        assert!(matches!(rx.recv().unwrap(), TaskResult::Done(5)));
    }

    fn plan(n: usize, iterations: Option<u64>) -> NestPlan {
        use crate::project::{Job, JobItem};
        use crate::settings::AppSettings;
        use nest_geom::{Contour, Edge, Island, P2, PartGeometry};
        let p = |x, y| P2 { x, y };
        let s = AppSettings::default();
        let mut job = Job::new(&s);
        for i in 0..n {
            let (w, h) = (100.0 + 37.0 * i as f64, 60.0 + 13.0 * i as f64);
            let pts = [p(0.0, 0.0), p(w, 0.0), p(w, h), p(0.0, h)];
            let g = PartGeometry {
                islands: vec![Island {
                    outer: Contour::new(
                        (0..4)
                            .map(|k| Edge::Line {
                                a: pts[k],
                                b: pts[(k + 1) % 4],
                            })
                            .collect(),
                    ),
                    holes: vec![],
                }],
                ..PartGeometry::default()
            };
            let uid = job.next_uid();
            job.items
                .push(JobItem::new(uid, &format!("r{i}"), "x", &g, 6, 2, true).unwrap());
        }
        job.seed = Some(3);
        let mut plan = job.plan(&s);
        plan.opts.limits.iterations = iterations;
        plan.opts.limits.time = Some(Duration::from_secs(20));
        plan.opts.threads = 2;
        plan
    }

    #[test]
    fn engine_runner_delivers_a_result_and_stops_fast() {
        let r = EngineRunner::default();
        let t = Instant::now();
        let h = r.start(&plan(5, Some(60)));
        assert!(
            t.elapsed() < Duration::from_millis(50),
            "start returned at once"
        );
        let mut improved = 0;
        let mut finished = None;
        for ev in h.events.iter() {
            match ev {
                RunEvent::Improved(_) => improved += 1,
                RunEvent::Finished(s) => finished = Some(s),
                RunEvent::Failed(e) => panic!("{e}"),
                RunEvent::Progress { .. } => {}
            }
        }
        let sol = finished.unwrap();
        assert!(improved >= 1);
        let placed: u64 = sol.groups.iter().map(|g| g.stats.placed).sum();
        assert_eq!(placed, 30);
        // events are throttled: at most ~4 improvements per second of run time (+1 flush)
        let secs = t.elapsed().as_secs_f64();
        assert!(
            f64::from(improved) <= 4.0 * secs + 2.0,
            "{improved} in {secs:.2}s"
        );

        // a long run stops quickly and still delivers its best
        let h = r.start(&plan(6, None));
        let first = h.events.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(!matches!(first, RunEvent::Failed(_)));
        let s = Instant::now();
        h.stop();
        let mut last = None;
        for ev in h.events.iter() {
            last = Some(ev);
        }
        assert!(
            s.elapsed() < Duration::from_millis(500),
            "stop took {:?}",
            s.elapsed()
        );
        assert!(matches!(last, Some(RunEvent::Finished(_))));
    }

    #[test]
    fn many_tasks_run_in_parallel() {
        let tm = TaskManager::new();
        let t = Instant::now();
        let rxs: Vec<_> = (0..8)
            .map(|i| {
                tm.spawn("task-sleep", move |_| {
                    std::thread::sleep(Duration::from_millis(100));
                    Ok(i)
                })
                .1
            })
            .collect();
        let sum: i32 = rxs
            .iter()
            .map(|r| match r.recv().unwrap() {
                TaskResult::Done(v) => v,
                _ => -100,
            })
            .sum();
        assert_eq!(sum, 28);
        assert!(t.elapsed() < Duration::from_millis(700));
    }
}
