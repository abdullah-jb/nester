//! i18n keys produced by `nest-core` (PLAN G12). The strings live in `i18n/core-en.ftl` (complete) and
//! `i18n/core-ar.ftl` (Arabic; missing keys fall back to English). The app's Fluent loader reads them
//! together with its own `en.ftl` / `ar.ftl`. `tools/gen_core_ftl.py` writes both files from one table.

use crate::layers::{Flag, REGISTRY};

/// English strings of nest-core.
pub const CORE_EN: &str = include_str!("../../../i18n/core-en.ftl");
/// Arabic strings of nest-core.
pub const CORE_AR: &str = include_str!("../../../i18n/core-ar.ftl");

/// Every key nest-core can hand to the UI: setting labels, help texts and choice values, feature
/// rows, and the fixed message keys.
pub fn core_keys() -> Vec<String> {
    let mut out = Vec::new();
    for d in REGISTRY {
        out.push(d.label_key());
        out.push(d.help_key());
        for v in d.choices() {
            out.push(d.value_key(v));
        }
    }
    for f in Flag::ALL {
        let k = f.key().replace('_', "-");
        out.push(format!("feature-{k}"));
        out.push(format!("feature-{k}-desc"));
        out.push(format!("feature-{k}-off"));
    }
    for l in [
        crate::layers::LayerKind::Builtin,
        crate::layers::LayerKind::App,
        crate::layers::LayerKind::Preset,
        crate::layers::LayerKind::Material,
        crate::layers::LayerKind::Job,
        crate::layers::LayerKind::Item,
    ] {
        out.push(format!("layer-{}", l.key()));
    }
    out.extend(MESSAGE_KEYS.iter().map(|k| (*k).to_string()));
    out.sort();
    out.dedup();
    out
}

/// Fixed message keys used by nest-core and the app around it.
pub const MESSAGE_KEYS: &[&str] = &[
    "auto-mode-auto",
    "auto-mode-ask",
    "auto-mode-off",
    "provenance-set-here",
    "provenance-from",
    "provenance-default",
    "provenance-reset",
    "settings-reset-page",
    "settings-reset-all",
    "prompt-dont-ask-again",
    "prompts-reset-all",
    "preset-builtin-fast",
    "preset-builtin-normal",
    "preset-builtin-max-quality",
    "preset-builtin-overnight",
    "machine-laser",
    "machine-router",
    "task-import",
    "task-export",
    "task-nest",
    "task-validate",
    "task-thumbnails",
    "task-backup",
    "task-cancel",
    "nest-status-draft",
    "nest-status-sent",
    "nest-status-partially-cut",
    "nest-status-cut",
    "sheet-status-pending",
    "sheet-status-cut",
    "reason-too-large",
    "reason-forbidden-rotation",
    "reason-no-sheets-left",
    "reason-search-ended",
    "recovery-title",
    "recovery-body",
    "recovery-restore",
    "recovery-discard",
    "instance-running",
    "backup-now",
    "backup-restore",
    "backup-done",
    "backup-restore-confirm",
    "integrity-problem",
    "library-newer",
    "crash-title",
    "crash-body",
    "crash-report",
    "crash-include-dxf",
    "crash-report-saved",
    "units-mm",
    "units-inch",
];

/// i18n key of an unplaced reason (with `$angle` for a forbidden rotation).
pub fn reason_key(r: &nest_engine::problem::UnplacedReason) -> &'static str {
    use nest_engine::problem::UnplacedReason as R;
    match r {
        R::TooLargeForAnySheet => "reason-too-large",
        R::NeedsForbiddenRotation { .. } => "reason-forbidden-rotation",
        R::NoSheetsLeft => "reason-no-sheets-left",
        R::SearchEnded => "reason-search-ended",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fluent_bundle::FluentResource;
    use std::collections::BTreeSet;

    fn keys_of(src: &str, name: &str) -> BTreeSet<String> {
        let res = FluentResource::try_new(src.to_string())
            .unwrap_or_else(|(_, e)| panic!("{name} has syntax errors: {e:?}"));
        res.entries()
            .filter_map(|e| match e {
                fluent_syntax::ast::Entry::Message(m) => Some(m.id.name.to_string()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn english_is_complete_and_arabic_is_a_subset() {
        let en = keys_of(CORE_EN, "core-en.ftl");
        let ar = keys_of(CORE_AR, "core-ar.ftl");
        let missing: Vec<_> = core_keys()
            .into_iter()
            .filter(|k| !en.contains(k))
            .collect();
        assert!(missing.is_empty(), "missing in core-en.ftl: {missing:?}");
        let extra: Vec<_> = ar.difference(&en).collect();
        assert!(extra.is_empty(), "keys only in core-ar.ftl: {extra:?}");
        // the skeleton covers at least every label, value and message the Simple mode shows
        for d in REGISTRY
            .iter()
            .filter(|d| d.level == crate::layers::Level::Simple)
        {
            assert!(ar.contains(&d.label_key()), "{} has no Arabic label", d.key);
        }
    }

    #[test]
    fn keys_used_in_core_sources_exist() {
        let en = keys_of(CORE_EN, "core-en.ftl");
        let sources = [
            include_str!("commands.rs"),
            include_str!("tasks.rs"),
            include_str!("i18n.rs"),
        ];
        for src in sources {
            let code = src.split("#[cfg(test)]").next().unwrap_or(src);
            for lit in code.split('"').skip(1).step_by(2) {
                let is_key = ["cmd-", "task-", "reason-", "recovery-", "crash-"]
                    .iter()
                    .any(|p| lit.starts_with(p))
                    && lit
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                    && !lit.ends_with('-');
                if is_key {
                    assert!(en.contains(lit), "{lit} is not in core-en.ftl");
                }
            }
        }
    }
}
