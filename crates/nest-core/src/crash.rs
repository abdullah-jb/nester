//! Crash handling helpers (PLAN G9). Extended with logging and problem reports in T3.8.

use std::any::Any;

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

/// Records a panic caught in a background task or worker (the app keeps running).
pub fn report_task_panic(task: &str, message: &str) {
    eprintln!("panic in {task}: {message}");
}
