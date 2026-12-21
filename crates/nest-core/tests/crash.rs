//! T3.8: a panic in a worker is logged and reported without closing the app; problem reports.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use nest_core::crash::{
    ReportInput, init_logging, install_panic_hook, log_files, problem_report, take_problems,
};
use nest_core::tasks::{TaskManager, TaskResult};
use std::io::Read;

#[test]
fn worker_panic_is_logged_and_reported_and_the_app_continues() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("logs");
    let guard = init_logging(&logs, false).unwrap();
    install_panic_hook();

    let tm = TaskManager::new();
    let (_, rx) = tm.spawn::<u32, _>("task-import", |_| {
        let v: Vec<u32> = Vec::new();
        // an out-of-bounds bug inside a worker
        let i = v.len() + 3;
        Ok(v[i])
    });
    match rx.recv().unwrap() {
        TaskResult::Failed(e) => assert!(e.contains("index out of bounds"), "{e}"),
        other => panic!("{other:?}"),
    }
    // the app keeps working
    let (_, rx) = tm.spawn("task-export", |_| Ok(7));
    assert!(matches!(rx.recv().unwrap(), TaskResult::Done(7)));

    // the UI gets one problem to show
    let problems = take_problems();
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].task, "task-import");
    assert!(take_problems().is_empty());

    // a problem report: logs + settings, DXF only when asked
    let settings = dir.path().join("settings.json");
    std::fs::write(&settings, br#"{"general":{"language":"ar"}}"#).unwrap();
    let dxf = dir.path().join("part_x5.dxf");
    std::fs::write(&dxf, b"0\nEOF\n").unwrap();
    drop(guard); // flush the log writer
    let files = log_files(&logs);
    assert_eq!(files.len(), 1);
    let log = std::fs::read_to_string(&files[0]).unwrap();
    assert!(log.contains("Nest started"));
    assert!(log.contains("panic: index out of bounds"), "{log}");
    assert!(log.contains("task-import"));

    let names = |p: &std::path::Path| {
        let mut z = zip::ZipArchive::new(std::fs::File::open(p).unwrap()).unwrap();
        let mut v: Vec<String> = (0..z.len())
            .map(|i| z.by_index(i).unwrap().name().unwrap().to_string())
            .collect();
        v.sort();
        let mut sys = String::new();
        z.by_name("system.txt")
            .unwrap()
            .read_to_string(&mut sys)
            .unwrap();
        (v, sys)
    };
    let mut input = ReportInput {
        logs: logs.clone(),
        settings: Some(settings),
        dxf: vec![],
        note: "the import crashed".into(),
    };
    let r1 = problem_report(&input, &dir.path().join("out/report1.zip")).unwrap();
    let (n1, sys) = names(&r1);
    assert!(n1.iter().any(|n| n.starts_with("logs/nest")));
    assert!(n1.contains(&"settings.json".to_string()));
    assert!(
        !n1.iter().any(|n| n.starts_with("dxf/")),
        "no DXF unless asked"
    );
    assert!(sys.contains("the import crashed"));
    input.dxf = vec![dxf];
    let r2 = problem_report(&input, &dir.path().join("out/report2.zip")).unwrap();
    let (n2, _) = names(&r2);
    assert!(n2.contains(&"dxf/000_part_x5.dxf".to_string()));
}
