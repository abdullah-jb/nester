//! Comfort tools for settings (PLAN §4.5, T4.5): text search over settings in English and Arabic, and
//! presets applied to the typed settings and to the open job.
//!
//! A preset is a layer above the App layer (§4.2): applying it to a job gives the job the App defaults
//! with the preset's values on top. The App settings themselves are never overwritten.

use crate::layers::{LayerKind, Overrides, Preset};
use crate::project::Job;
use crate::settings::AppSettings;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

// ---------------------------------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------------------------------

/// Lower-cases and folds the spelling differences people do not type consistently: Arabic diacritics
/// and tatweel are dropped, hamza forms of alef, taa marbuta and alef maqsura are unified, Arabic
/// digits become Latin ones.
pub fn fold(s: &str) -> String {
    s.chars()
        .filter_map(|c| match c {
            '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}' => None,
            'أ' | 'إ' | 'آ' | 'ٱ' => Some('ا'),
            'ة' => Some('ه'),
            'ى' => Some('ي'),
            '\u{0660}'..='\u{0669}' => char::from_digit(u32::from(c) - 0x0660, 10),
            _ => c.to_lowercase().next(),
        })
        .collect()
}

/// True when every word of `query` appears in at least one of `texts`. An empty query matches nothing.
pub fn matches(query: &str, texts: &[&str]) -> bool {
    let hay: Vec<String> = texts.iter().map(|t| fold(t)).collect();
    let mut words = query.split_whitespace().map(fold).peekable();
    words.peek().is_some() && words.all(|w| hay.iter().any(|h| h.contains(&w)))
}

// ---------------------------------------------------------------------------------------------------
// Presets
// ---------------------------------------------------------------------------------------------------

fn get<T: DeserializeOwned>(o: &Overrides, key: &str) -> Option<T> {
    serde_json::from_value(o.get(key)?.clone()).ok()
}

fn set<T: DeserializeOwned>(o: &Overrides, key: &str, to: &mut T) {
    if let Some(v) = get(o, key) {
        *to = v;
    }
}

/// The App settings with the preset's values on top (a copy; `app` is not changed). Use it where the
/// preset must take part, e.g. import and export options.
pub fn with_preset(app: &AppSettings, preset: &Preset) -> AppSettings {
    let mut s = app.clone();
    // keep only what a preset may hold, with a valid value
    let mut o = Overrides::new();
    o.merge_from(LayerKind::Preset, &preset.settings);

    let n = &mut s.nest;
    set(&o, "nest.rotation", &mut n.rotation);
    set(&o, "nest.rotation_custom_deg", &mut n.rotation_custom_deg);
    set(&o, "nest.smart_angles", &mut n.smart_angles);
    set(&o, "nest.mirror", &mut n.mirror);
    set(&o, "nest.quality", &mut n.quality);
    set(&o, "nest.time_limit_s", &mut n.time_limit_s);
    set(&o, "nest.objective", &mut n.objective);
    set(&o, "nest.pair_clustering", &mut n.pair_clustering);
    set(&o, "nest.pair_min_qty", &mut n.pair_min_qty);
    if let Some(v) = get::<String>(&o, "nest.last_sheet") {
        n.compact_last_sheet = v == "compact";
    }

    let i = &mut s.import;
    set(&o, "import.arranged_file", &mut i.arranged_file);
    set(&o, "import.auto_fix", &mut i.auto_fix);
    set(&o, "import.dedupe_in_file", &mut i.dedupe_in_file);
    set(&o, "import.sheet_border", &mut i.sheet_border);
    set(&o, "import.open_paths", &mut i.open_paths);
    set(&o, "import.qty_from_filename", &mut i.qty_from_filename);
    set(&o, "import.join_tolerance_mm", &mut i.join_tolerance_mm);
    set(&o, "import.gap_close_max_mm", &mut i.gap_close_max_mm);

    let e = &mut s.export;
    set(&o, "export.file_pattern", &mut e.file_pattern);
    set(&o, "export.dxf_version", &mut e.dxf_version);
    set(&o, "export.contours", &mut e.contours);
    if let Some(v) = get::<String>(&o, "export.text") {
        e.text = v == "keep";
    }
    if let Some(v) = get::<String>(&o, "export.sheet_border") {
        e.sheet_border = v == "layer";
    }
    set(&o, "export.origin", &mut e.origin);
    set(&o, "export.parts_as_blocks", &mut e.parts_as_blocks);
    set(&o, "export.layer_cut", &mut e.layer_cut);
    set(&o, "export.layer_mark", &mut e.layer_mark);
    set(&o, "export.layer_sheet", &mut e.layer_sheet);
    if let Some(v) = get::<String>(&o, "export.rotate_output") {
        e.rotate_output = v.parse().unwrap_or(0);
    }
    s.sanitize();
    s
}

/// Gives the job the App defaults with the preset on top (`None` = the App defaults alone). Items,
/// material, sheet, spacing and seed are not touched.
pub fn apply_to_job(app: &AppSettings, preset: Option<&Preset>, job: &mut Job) {
    let s = match preset {
        Some(p) => with_preset(app, p),
        None => app.clone(),
    };
    let n = s.nest;
    job.rotation = n.rotation;
    job.rotation_custom_deg = n.rotation_custom_deg;
    job.smart_angles = n.smart_angles;
    job.mirror = n.mirror && s.features.mirror;
    job.quality = n.quality;
    job.time_limit_s = n.time_limit_s;
    job.objective = n.objective;
    job.compact_last_sheet = n.compact_last_sheet;
    job.pair_clustering = n.pair_clustering;
    job.pair_min_qty = n.pair_min_qty;
}

/// The job's run settings as preset values ("Save current as preset").
pub fn job_overrides(job: &Job) -> Overrides {
    let mut o = Overrides::new();
    let last = if job.compact_last_sheet {
        "compact"
    } else {
        "none"
    };
    let values: [(&str, Value); 10] = [
        ("nest.rotation", json!(job.rotation)),
        ("nest.rotation_custom_deg", json!(job.rotation_custom_deg)),
        ("nest.smart_angles", json!(job.smart_angles)),
        ("nest.mirror", json!(job.mirror)),
        ("nest.quality", json!(job.quality)),
        ("nest.time_limit_s", json!(job.time_limit_s)),
        ("nest.objective", json!(job.objective)),
        ("nest.last_sheet", json!(last)),
        ("nest.pair_clustering", json!(job.pair_clustering)),
        ("nest.pair_min_qty", json!(job.pair_min_qty)),
    ];
    for (k, v) in values {
        // an out-of-range value (hand-edited job) is left out, so the App default applies
        let _ = o.set(LayerKind::Preset, k, v);
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Quality;
    use crate::model::builtin_presets;
    use crate::settings::{DxfVersionChoice, Rotation};

    fn preset(name: &str) -> Preset {
        builtin_presets()
            .into_iter()
            .find(|p| p.name == name)
            .unwrap()
    }

    #[test]
    fn search_ignores_case_and_arabic_spelling_variants() {
        assert!(matches("join TOL", &["Join tolerance (mm)", ""]));
        assert!(matches("الغاء", &["إلغاء"]));
        assert!(matches("مساحه", &["المِساحة"]));
        assert!(matches("tooltips help", &["Tooltips", "Show help bubbles"]));
        assert!(!matches("gap zzz", &["Close gaps"]));
        assert!(!matches("   ", &["anything"]));
    }

    #[test]
    fn switching_presets_returns_to_app_defaults() {
        let mut app = AppSettings::default();
        app.nest.rotation = Rotation::Step5;
        let mut job = Job::new(&app);
        apply_to_job(&app, Some(&preset("Overnight")), &mut job);
        assert_eq!(job.quality, Quality::Deep);
        assert_eq!(job.time_limit_s, 8 * 3600);
        apply_to_job(&app, Some(&preset("Fast")), &mut job);
        assert_eq!(job.quality, Quality::Fast);
        assert_eq!(job.time_limit_s, 0, "the Overnight limit must not stick");
        assert_eq!(job.rotation, Rotation::Step5);
        assert_eq!(app.nest.quality, Quality::Normal, "App is not overwritten");
    }

    #[test]
    fn saved_job_settings_come_back() {
        let app = AppSettings::default();
        let mut job = Job::new(&app);
        job.rotation = Rotation::Step1;
        job.compact_last_sheet = false;
        job.time_limit_s = 90;
        let (p, skipped) = Preset::new("p1", "Mine", &job_overrides(&job));
        assert!(skipped.is_empty());
        let p = Preset::from_file(&p.to_file()).unwrap();
        let mut other = Job::new(&app);
        apply_to_job(&app, Some(&p), &mut other);
        assert_eq!(other.rotation, Rotation::Step1);
        assert!(!other.compact_last_sheet);
        assert_eq!(other.time_limit_s, 90);
    }

    #[test]
    fn export_values_and_bad_values() {
        let app = AppSettings::default();
        let p = Preset {
            id: "x".into(),
            name: "x".into(),
            builtin: false,
            settings: serde_json::from_value(json!({
                "export.dxf_version": "R12",
                "nest.quality": "bogus",
                "spacing.part_mm": 9.0
            }))
            .unwrap(),
        };
        let s = with_preset(&app, &p);
        assert_eq!(s.export.dxf_version, DxfVersionChoice::R12);
        assert_eq!(s.nest.quality, Quality::Normal);
    }
}
