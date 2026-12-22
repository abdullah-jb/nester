//! Search box of the settings window (PLAN §4.5): finds a setting by its name or help text, in the
//! current language or in English, and opens its page.

use crate::app::Tab;
use crate::i18n::I18n;
use nest_core::comfort::matches;
use nest_core::settings::AppSettings;

/// One searchable row of the settings window.
pub struct Entry {
    pub tab: Tab,
    /// i18n key of the row label.
    pub label: &'static str,
    /// i18n key of the help text (`""` = none).
    pub help: &'static str,
    /// Shown only in Advanced mode.
    pub advanced: bool,
    /// The feature that must be on for the row to exist.
    flag: Option<fn(&AppSettings) -> bool>,
}

const fn e(tab: Tab, label: &'static str, help: &'static str) -> Entry {
    Entry {
        tab,
        label,
        help,
        advanced: false,
        flag: None,
    }
}

const fn adv(tab: Tab, label: &'static str, help: &'static str) -> Entry {
    Entry {
        advanced: true,
        ..e(tab, label, help)
    }
}

const fn flagged(entry: Entry, flag: fn(&AppSettings) -> bool) -> Entry {
    Entry {
        flag: Some(flag),
        ..entry
    }
}

fn mirror(s: &AppSettings) -> bool {
    s.features.mirror
}
fn marking(s: &AppSettings) -> bool {
    s.features.marking
}
fn png(s: &AppSettings) -> bool {
    s.features.png_export
}
fn manifest(s: &AppSettings) -> bool {
    s.features.manifest
}

#[rustfmt::skip]
pub const ENTRIES: &[Entry] = &[
    e(Tab::General, "set-language", ""),
    e(Tab::General, "set-theme", ""),
    e(Tab::General, "set-ui-mode", "set-ui-mode-help"),
    e(Tab::General, "set-ui-scale", "set-ui-scale-help"),
    e(Tab::General, "set-tooltips", ""),
    e(Tab::Nesting, "qb-rotation", "set-rotation-help"),
    e(Tab::Nesting, "qb-quality", "set-quality-help"),
    e(Tab::Nesting, "qb-smart", "set-smart-help"),
    e(Tab::Nesting, "qb-compact", "set-compact-help"),
    e(Tab::Nesting, "qb-pairs", "set-pairs-help"),
    adv(Tab::Nesting, "qb-objective", "set-objective-help"),
    adv(Tab::Nesting, "set-threads", "set-threads-help"),
    adv(Tab::Nesting, "set-time-limit", "set-time-limit-help"),
    adv(Tab::Nesting, "set-seed", "set-seed-help"),
    adv(Tab::Nesting, "set-pair-min", "set-pair-min-help"),
    flagged(e(Tab::Nesting, "qb-mirror", "set-mirror-help"), mirror),
    e(Tab::Import, "set-arranged", "set-arranged-help"),
    e(Tab::Import, "set-border", "set-border-help"),
    e(Tab::Import, "set-open-paths", "set-open-paths-help"),
    e(Tab::Import, "set-qty-name", "set-qty-name-help"),
    e(Tab::Import, "set-dedupe", "set-dedupe-help"),
    e(Tab::Import, "set-auto-fix", "set-auto-fix-help"),
    e(Tab::Import, "import-only-when-needed", ""),
    adv(Tab::Import, "set-join-tol", "set-join-tol-help"),
    adv(Tab::Import, "set-gap-close", "set-gap-close-help"),
    e(Tab::Machine, "exp-version", "exp-version-help"),
    e(Tab::Machine, "exp-contours", "exp-contours-help"),
    e(Tab::Export, "exp-open-after", ""),
    e(Tab::Export, "exp-block", "exp-block-help"),
    flagged(e(Tab::Export, "exp-png", ""), png),
    flagged(e(Tab::Export, "exp-manifest", ""), manifest),
    flagged(e(Tab::Export, "exp-text", ""), marking),
    e(Tab::Machine, "exp-border", "exp-border-help"),
    e(Tab::Machine, "machine-origin", "machine-origin-help"),
    e(Tab::Machine, "machine-rotate", "machine-rotate-help"),
    e(Tab::Machine, "machine-layer-cut", ""),
    flagged(e(Tab::Machine, "machine-layer-mark", ""), marking),
    adv(Tab::Machine, "machine-blocks", "machine-blocks-help"),
    e(Tab::Presets, "tab-presets", "preset-help"),
    e(Tab::General, "set-wizard", ""),
    e(Tab::General, "set-prompts", ""),
    e(Tab::General, "set-export-all", ""),
    e(Tab::General, "set-import-all", ""),
    e(Tab::General, "set-units", "set-units-help"),
    e(Tab::General, "set-decimals", ""),
    e(Tab::General, "set-reopen-last", ""),
    e(Tab::General, "set-autosave", "set-autosave-help"),
    e(Tab::General, "set-restore-work", "set-restore-work-help"),
    e(Tab::Export, "set-layout", "set-layout-help"),
    adv(Tab::Nesting, "set-start-corner", "set-start-corner-help"),
    adv(Tab::Nesting, "set-fill-direction", "set-fill-direction-help"),
    adv(Tab::Nesting, "set-priority-first", "set-priority-first-help"),
    adv(Tab::Nesting, "set-keep-core", "set-keep-core-help"),
    adv(Tab::Nesting, "set-cache", "set-cache-help"),
    e(Tab::Import, "set-default-units", "set-default-units-help"),
    flagged(e(Tab::Import, "set-text-mark", "set-text-mark-help"), marking),
    adv(Tab::Import, "set-hidden-layers", ""),
    adv(Tab::Import, "set-auto-orient", "set-auto-orient-help"),
    adv(Tab::Import, "set-curve-tol", "set-curve-tol-help"),
    adv(Tab::Import, "set-match-tol", "set-match-tol-help"),
    adv(Tab::Import, "set-qty-pattern", "set-qty-pattern-help"),
    adv(Tab::Import, "set-layer-rules", "set-layer-rules-help"),
    e(Tab::Export, "exp-overwrite", ""),
    adv(Tab::Export, "set-tolerance", "set-tolerance-help"),
    e(Tab::View, "set-thumbnails", ""),
    e(Tab::View, "view-ids", ""),
    e(Tab::View, "view-origin", ""),
    e(Tab::View, "view-margins", ""),
    e(Tab::View, "view-halo", "view-halo-help"),
    e(Tab::View, "view-dead-zones", "view-dead-zones-help"),
    e(Tab::View, "view-quality", "view-quality-help"),
    e(Tab::View, "view-gpu", "view-gpu-help"),
    e(Tab::View, "view-color", ""),
    e(Tab::Features, "feat-mirror", "feat-mirror-help"),
    e(Tab::Features, "feat-grain", "feat-grain-help"),
    e(Tab::Features, "feat-marking", "feat-marking-help"),
    e(Tab::Features, "feat-png", "feat-png-help"),
    e(Tab::Features, "feat-manifest", "feat-manifest-help"),
    e(Tab::Features, "feat-live-stats", "feat-live-stats-help"),
    e(Tab::Materials, "tab-materials", "mat-help"),
    e(Tab::Sheets, "tab-sheets", "sheets-help"),
    e(Tab::QuickBar, "tab-quickbar", "quick-help"),
    e(Tab::Shortcuts, "tab-shortcuts", "sc-help-settings"),
];

/// The rows that match `query`, without those of features that are off (R1).
pub fn find(
    query: &str,
    current: &I18n,
    english: &I18n,
    settings: &AppSettings,
) -> Vec<&'static Entry> {
    ENTRIES
        .iter()
        .filter(|x| x.flag.is_none_or(|f| f(settings)))
        .filter(|x| {
            let mut texts = vec![current.t(x.label), english.t(x.label)];
            if !x.help.is_empty() {
                texts.push(current.t(x.help));
                texts.push(english.t(x.help));
            }
            let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
            matches(query, &refs)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest_core::settings::Language;

    #[test]
    fn every_key_exists() {
        let en = I18n::new(Language::En);
        for x in ENTRIES {
            assert_ne!(en.t(x.label), x.label);
            if !x.help.is_empty() {
                assert_ne!(en.t(x.help), x.help);
            }
        }
    }

    /// A row added to the settings window must be searchable.
    #[test]
    fn every_setting_row_is_listed() {
        let src = concat!(include_str!("dialogs.rs"), include_str!("settings_more.rs"));
        let re = regex::Regex::new(r#"\.row\(\s*c,\s*"([a-z0-9-]+)""#).unwrap();
        for m in re.captures_iter(src) {
            assert!(
                ENTRIES.iter().any(|x| x.label == &m[1]),
                "{} is not in the search list",
                &m[1]
            );
        }
    }

    #[test]
    fn finds_in_both_languages_and_hides_off_features() {
        let (ar, en) = (I18n::new(Language::Ar), I18n::new(Language::En));
        let mut s = AppSettings::default();
        let hit = |q: &str, s: &AppSettings| {
            find(q, &ar, &en, s)
                .iter()
                .map(|x| x.label)
                .collect::<Vec<_>>()
        };
        assert!(hit("tooltips", &s).contains(&"set-tooltips"));
        assert!(hit("اللغه", &s).contains(&"set-language"));
        assert!(!hit("mirror", &s).contains(&"qb-mirror"));
        s.features.mirror = true;
        assert!(hit("mirror", &s).contains(&"qb-mirror"));
    }
}
