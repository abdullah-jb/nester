//! Store actor (PLAN §6.7): one thread owns the [`Store`]; callers send closures and get one-shot
//! replies. Callers never block (they get a receiver back at once); the actor runs requests in order.
//! A panic inside a request is caught: that request fails, the actor keeps serving.

use crate::{Result, Store, StoreError};
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::thread::JoinHandle;

type Job = Box<dyn FnOnce(&mut Store) + Send>;

/// Handle to the store thread. Cloning gives another handle to the same thread; the thread ends when
/// the last handle is dropped (after finishing queued requests).
#[derive(Clone)]
pub struct StoreHandle {
    tx: Sender<Job>,
}

impl std::fmt::Debug for StoreHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StoreHandle")
    }
}

/// The running actor (owns the thread; join it on exit with [`StoreActor::shutdown`]).
#[derive(Debug)]
pub struct StoreActor {
    handle: StoreHandle,
    thread: Option<JoinHandle<()>>,
}

impl StoreActor {
    /// Opens the library on a new thread. `None` = in memory. The open result arrives first.
    pub fn start(path: Option<PathBuf>) -> Result<(StoreActor, crate::OpenReport)> {
        let (tx, rx) = unbounded::<Job>();
        let (open_tx, open_rx) = bounded(1);
        let thread = std::thread::Builder::new()
            .name("store".into())
            .spawn(move || {
                let opened = match &path {
                    Some(p) => Store::open(p),
                    None => Store::open_in_memory(),
                };
                let mut store = match opened {
                    Ok(s) => {
                        let _ = open_tx.send(Ok(s.open_report().clone()));
                        s
                    }
                    Err(e) => {
                        let _ = open_tx.send(Err(e));
                        return;
                    }
                };
                for job in rx {
                    let r = std::panic::catch_unwind(AssertUnwindSafe(|| job(&mut store)));
                    if let Err(p) = r {
                        let msg = nest_core::crash::panic_message(p.as_ref());
                        nest_core::crash::report_task_panic("store", &msg);
                    }
                }
            })
            .map_err(|e| StoreError::Io(e.to_string()))?;
        let report = open_rx
            .recv()
            .map_err(|_| StoreError::Io("store thread ended".into()))??;
        Ok((
            StoreActor {
                handle: StoreHandle { tx },
                thread: Some(thread),
            },
            report,
        ))
    }

    /// A handle for callers.
    pub fn handle(&self) -> StoreHandle {
        self.handle.clone()
    }

    /// Finishes queued requests and joins the thread (other handles must be dropped first, or this
    /// waits for them).
    pub fn shutdown(self) {
        let StoreActor { handle, thread } = self;
        drop(handle);
        if let Some(t) = thread {
            let _ = t.join();
        }
    }
}

impl StoreHandle {
    /// Queues `f` on the store thread and returns the reply channel at once. If `f` panics, the reply
    /// is an error.
    pub fn call<R, F>(&self, f: F) -> Receiver<Result<R>>
    where
        R: Send + 'static,
        F: FnOnce(&mut Store) -> Result<R> + Send + 'static,
    {
        let (tx, rx) = bounded(1);
        let reply = tx.clone();
        let job: Job = Box::new(move |s: &mut Store| {
            let _ = reply.send(f(s));
        });
        if self.tx.send(job).is_err() {
            let _ = tx.send(Err(StoreError::Io("the library is closed".into())));
        } else {
            // if the job panics, `reply` is dropped without a value; the receiver then sees a
            // disconnect, which `wait` maps to an error
            drop(tx);
        }
        rx
    }

    /// Calls and waits (for background threads and tests, never for the UI thread).
    pub fn call_wait<R, F>(&self, f: F) -> Result<R>
    where
        R: Send + 'static,
        F: FnOnce(&mut Store) -> Result<R> + Send + 'static,
    {
        wait(&self.call(f))
    }
}

/// Waits for a reply; a request that panicked gives an error.
pub fn wait<R>(rx: &Receiver<Result<R>>) -> Result<R> {
    rx.recv().unwrap_or_else(|_| {
        Err(StoreError::Io(
            "internal error in the library thread".into(),
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn callers_never_block_and_requests_run_in_order() {
        let (actor, rep) = StoreActor::start(None).unwrap();
        assert!(rep.seeded);
        let h = actor.handle();
        // a slow request occupies the actor
        let slow = h.call(|s| {
            std::thread::sleep(Duration::from_millis(200));
            Ok(s.presets()?.len())
        });
        let t = Instant::now();
        let fast = h.call(|s| Ok(s.sheet_sizes()?.len()));
        assert!(
            t.elapsed() < Duration::from_millis(20),
            "call returned at once"
        );
        assert!(fast.try_recv().is_err(), "queued behind the slow one");
        assert_eq!(wait(&slow).unwrap(), 4);
        assert_eq!(wait(&fast).unwrap(), 5);
        // a panicking request fails alone
        let bad = h.call::<(), _>(|_| panic!("bug in a request"));
        assert!(wait(&bad).is_err());
        assert_eq!(h.call_wait(|s| Ok(s.presets()?.len())).unwrap(), 4);
        // works from other threads
        let h2 = h.clone();
        let th = std::thread::spawn(move || h2.call_wait(|s| Ok(s.materials(false)?.len())));
        assert!(th.join().unwrap().unwrap() > 20);
        drop(h);
        actor.shutdown();
    }

    #[test]
    fn open_errors_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        // a directory is not a database file
        assert!(StoreActor::start(Some(dir.path().to_path_buf())).is_err());
    }
}
