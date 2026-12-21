//! Opens the library database (PLAN §6.6, §12) on its own thread. The app keeps running without it: a
//! library that cannot be opened is reported once, and everything that needs it stays disabled.

use nest_core::recovery::AppPaths;
use nest_store::actor::{StoreActor, StoreHandle};

/// The data folder: `NEST_DATA` when set (portable mode, tests), else `%APPDATA%\\Nest`.
pub fn paths() -> Option<AppPaths> {
    match std::env::var_os("NEST_DATA") {
        Some(d) => Some(AppPaths::at(std::path::Path::new(&d))),
        None => AppPaths::standard(),
    }
}

/// The open library.
pub struct Library {
    /// Keeps the store thread alive.
    _actor: StoreActor,
    /// Where requests go.
    pub handle: StoreHandle,
}

/// Opens (or creates) the library and queues the daily backup and the weekly integrity check.
pub fn open() -> Result<Library, String> {
    let p = paths().ok_or_else(|| "no data folder".to_string())?;
    p.create().map_err(|e| e.to_string())?;
    let (actor, _) = StoreActor::start(Some(p.library())).map_err(|e| e.to_string())?;
    let handle = actor.handle();
    // the reply is not needed: a failed backup is tried again on the next start
    let _ = handle.call(|s| nest_store::backup::on_start(s));
    Ok(Library {
        _actor: actor,
        handle,
    })
}
