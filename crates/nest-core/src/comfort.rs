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

/// Gives the job the App defaults with the preset's `nest.*` values on top. Items, material, sheet,
/// spacing and seed are not touched.
///
/// The App settings are never overwritten, so switching presets cannot leave a value behind. The
/// `import.*` and `export.*` keys a preset file may carry are kept in the file but not applied yet.
pub fn apply_to_job(app: &AppSettings, preset: &Preset, job: &mut Job) {
    // keep only what a preset may hold, with a valid value
    let mut o = Overrides::new();
    o.merge_from(LayerKind::Preset, &preset.settings);
    let mut n = app.nest.clone();
    set(&o, "nest.rotation", &mut n.rotation);
    set(&o, "nest.rotation_custom_deg", &mut n.rotation_custom_deg);
    set(&o, "nest.smart_angles", &mut n.smart_angles);
    set(&o, "nest.mirror", &mut n.mirror);
    set(&o, "nest.quality", &mut n.quality);
    set(&o, "nest.time_limit_s", &mut n.time_limit_s);
    set(&o, "nest.objective", &mut n.objective);
    set(&o, "nest.pair_clustering", &mut n.pair_clustering);
    set(&o, "nest.pair_min_qty", &mut n.pair_min_qty);
    set(&o, "nest.start_corner", &mut n.start_corner);
    set(&o, "nest.fill_direction", &mut n.fill_direction);
    set(&o, "nest.priority_first", &mut n.priority_first);
    if let Some(v) = get::<String>(&o, "nest.last_sheet") {
        n.compact_last_sheet = v == "compact";
    }

    job.rotation = n.rotation;
    job.rotation_custom_deg = n.rotation_custom_deg;
    job.smart_angles = n.smart_angles;
    job.mirror = n.mirror && app.features.mirror;
    job.quality = n.quality;
    job.time_limit_s = n.time_limit_s;
    job.objective = n.objective;
    job.compact_last_sheet = n.compact_last_sheet;
    job.pair_clustering = n.pair_clustering;
    job.pair_min_qty = n.pair_min_qty;
    job.start_corner = n.start_corner;
    job.fill_direction = n.fill_direction;
    job.priority_first = n.priority_first;
}

/// The first preset whose values the job has now (so a hand-changed job shows no preset).
pub fn matching_preset<'a>(
    app: &AppSettings,
    presets: &'a [Preset],
    job: &Job,
) -> Option<&'a Preset> {
    let mut probe = job.clone();
    presets.iter().find(|p| {
        apply_to_job(app, p, &mut probe);
        probe == *job
    })
}

/// Reads a file written by "Export all settings". Any other JSON is refused, because reading it
/// would silently give the defaults.
pub fn settings_from_export(text: &str) -> Result<AppSettings, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if !(v.get("general").is_some() && v.get("nest").is_some() && v.get("export").is_some()) {
        return Err("not a Nest settings file".into());
    }
    AppSettings::from_json(text)
}

/// The job's run settings as preset values ("Save current as preset").
pub fn job_overrides(job: &Job) -> Overrides {
    let mut o = Overrides::new();
    let last = if job.compact_last_sheet {
        "compact"
    } else {
        "none"
    };
    let values: [(&str, Value); 13] = [
        ("nest.start_corner", json!(job.start_corner)),
        ("nest.fill_direction", json!(job.fill_direction)),
        ("nest.priority_first", json!(job.priority_first)),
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
    use crate::settings::Rotation;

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
        apply_to_job(&app, &preset("Overnight"), &mut job);
        assert_eq!(job.quality, Quality::Deep);
        assert_eq!(job.time_limit_s, 8 * 3600);
        apply_to_job(&app, &preset("Fast"), &mut job);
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
        apply_to_job(&app, &p, &mut other);
        assert_eq!(other.rotation, Rotation::Step1);
        assert!(!other.compact_last_sheet);
        assert_eq!(other.time_limit_s, 90);
    }

    #[test]
    fn bad_values_are_ignored_and_the_match_follows_the_job() {
        let app = AppSettings::default();
        let p = Preset {
            id: "x".into(),
            name: "x".into(),
            builtin: false,
            settings: serde_json::from_value(json!({
                "nest.quality": "bogus",
                "nest.rotation": "step5",
                "spacing.part_mm": 9.0
            }))
            .unwrap(),
        };
        let mut job = Job::new(&app);
        apply_to_job(&app, &p, &mut job);
        assert_eq!(job.quality, Quality::Normal);
        assert_eq!(job.rotation, Rotation::Step5);
        assert_eq!(job.spacing, None);
        let all = [preset("Fast"), p];
        assert_eq!(
            matching_preset(&app, &all, &job).map(|p| &*p.name),
            Some("x")
        );
        job.rotation = Rotation::Step1;
        assert_eq!(matching_preset(&app, &all, &job), None);
    }

    #[test]
    fn only_settings_exports_are_imported() {
        let app = AppSettings::default();
        assert_eq!(settings_from_export(&app.to_json()).unwrap(), app);
        assert!(settings_from_export("{}").is_err());
        assert!(settings_from_export("nope").is_err());
    }
}

#[cfg(test)]
mod wired_settings {
    use super::job_overrides;
    use crate::project::Job;
    use crate::settings::{AppSettings, FillChoice, LayerRuleSetting, OriginChoice};
    use nest_dxf::options::Role;

    #[test]
    fn import_settings_reach_the_importer() {
        let mut a = AppSettings::default();
        assert_eq!(a.import_options(), nest_dxf::ImportOptions::default());
        a.import.curve_tolerance_mm = 0.2;
        a.import.include_hidden_layers = true;
        a.import.layer_rules.insert(
            0,
            LayerRuleSetting {
                pattern: "SCRAP*".into(),
                role: "ignore".into(),
            },
        );
        let o = a.import_options();
        assert_eq!(o.curve_tolerance_mm, 0.2);
        assert!(o.include_hidden_layers);
        assert_eq!(o.layer_role("scrap-1"), Role::Ignore);
    }

    #[test]
    fn run_settings_reach_the_engine_plan() {
        let mut a = AppSettings::default();
        a.nest.start_corner = OriginChoice::TopRight;
        a.nest.fill_direction = FillChoice::Y;
        a.perf.tolerance_um = 5;
        a.perf.shape_cache_mb = 32;
        let mut job = Job::new(&a);
        assert_eq!(job.start_corner, OriginChoice::TopRight);
        let plan = job.plan(&a);
        assert_eq!(plan.opts.cache_bytes, 32 * 1024 * 1024);
        job.priority_first = false;
        assert_eq!(
            job_overrides(&job).get("nest.priority_first"),
            Some(&false.into())
        );
    }
}
