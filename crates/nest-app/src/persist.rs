//! `settings.json` in the user's config folder (`%APPDATA%\Nest` on Windows, D10).

use nest_core::settings::AppSettings;
use std::path::PathBuf;

/// The settings file.
pub fn path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("NEST_SETTINGS") {
        return Some(PathBuf::from(p));
    }
    directories::BaseDirs::new().map(|b| b.config_dir().join("Nest").join("settings.json"))
}

/// Loads the settings; a broken file is kept as `settings.broken.json` and the defaults are used.
pub fn load() -> (AppSettings, Option<String>) {
    let Some(p) = path() else {
        return (AppSettings::default(), None);
    };
    match std::fs::read_to_string(&p) {
        Ok(s) => match AppSettings::from_json(&s) {
            Ok(a) => (a, None),
            Err(e) => {
                let _ = std::fs::rename(&p, p.with_file_name("settings.broken.json"));
                (AppSettings::default(), Some(e))
            }
        },
        Err(_) => (AppSettings::default(), None),
    }
}

/// Writes the settings (through a temporary file, so a crash never leaves half a file).
pub fn save(s: &AppSettings) -> Result<(), String> {
    let p = path().ok_or_else(|| "no settings folder".to_string())?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, s.to_json()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}
