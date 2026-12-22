//! T3.6: a process killed while it autosaves leaves a recovery file that restores its work.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use nest_core::commands::Doc;
use nest_core::project::{Job, JobItem};
use nest_core::recovery::Recovery;
use nest_core::settings::AppSettings;
use nest_geom::{Contour, Edge, Island, P2, PartGeometry};
use std::process::Command;
use std::time::{Duration, Instant};

const CHILD_ENV: &str = "NEST_KILLED_PROCESS_CHILD_DIR";

fn doc(qty: u32) -> Doc {
    let p = |x, y| P2 { x, y };
    let pts = [p(0.0, 0.0), p(300.0, 0.0), p(300.0, 120.0), p(0.0, 120.0)];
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
    job.name = "killed job".into();
    // many items so that each write takes a moment and a kill can land mid-write
    for i in 0..400 {
        let uid = job.next_uid();
        job.items
            .push(JobItem::new(uid, &format!("part {i}"), "x.dxf", &g, qty, 2, true).unwrap());
    }
    Doc {
        job,
        solution: None,
        run: 0,
    }
}

/// The child: autosaves forever with an increasing quantity until it is killed.
#[test]
fn child_process_body() {
    let Ok(dir) = std::env::var(CHILD_ENV) else {
        return; // normal test run: nothing to do
    };
    let r = Recovery::new(std::path::Path::new(&dir));
    let mut qty = 1;
    loop {
        // a failed write (e.g. the parent reading the file on Windows) is simply retried
        if r.save("job-a", &doc(qty)).is_err() {
            continue;
        }
        qty += 1;
    }
}

#[test]
fn killed_process_work_is_restored() {
    let dir = tempfile::tempdir().unwrap();
    let exe = std::env::current_exe().unwrap();
    let mut child = Command::new(exe)
        .args([
            "--exact",
            "child_process_body",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_ENV, dir.path())
        .spawn()
        .unwrap();
    let r = Recovery::new(dir.path());
    let t = Instant::now();
    // wait until a few autosaves happened
    loop {
        if let Ok((d, _)) = r.load("job-a")
            && d.job.items[0].qty >= 3
        {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "child never autosaved"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(37));
    child.kill().unwrap(); // like a crash: no cleanup runs
    child.wait().unwrap();
    // the start-up check finds the work and it restores completely
    let pending = r.pending(|_| None);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].job_name, "killed job");
    let (d, _) = r.load("job-a").unwrap();
    let q = d.job.items[0].qty;
    assert!(q >= 3);
    assert_eq!(d, doc(q), "a complete state, never a half-written file");
}
