//! UI strings through Fluent (PLAN G12, T3.7): `i18n/en.ftl` (complete) and `i18n/ar.ftl` for the GUI,
//! plus the core strings `i18n/core-en.ftl` / `i18n/core-ar.ftl` (settings, features, commands, reasons).
//! A key missing in Arabic falls back to English; a key missing everywhere shows the key itself.

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use nest_core::settings::Language;
use nest_core::units::Units;
use unic_langid::LanguageIdentifier;

const EN: &str = include_str!("../../../i18n/en.ftl");
const AR: &str = include_str!("../../../i18n/ar.ftl");
const LIB_EN: &str = include_str!("../../../i18n/library-en.ftl");
const LIB_AR: &str = include_str!("../../../i18n/library-ar.ftl");
const FILL_EN: &str = include_str!("../../../i18n/filler-en.ftl");
const FILL_AR: &str = include_str!("../../../i18n/filler-ar.ftl");

/// The string tables.
pub struct I18n {
    en: FluentBundle<FluentResource>,
    ar: FluentBundle<FluentResource>,
    /// Current language.
    pub lang: Language,
    /// Display units; strings name them as `{ $unit }`.
    pub units: Units,
}

fn bundle(lang: &str, srcs: &[&str]) -> FluentBundle<FluentResource> {
    let id: LanguageIdentifier = lang.parse().unwrap_or_default();
    let mut b = FluentBundle::new(vec![id]);
    // the isolation marks (U+2068/U+2069) would show up as boxes in some fonts
    b.set_use_isolating(false);
    for src in srcs {
        let res = match FluentResource::try_new((*src).to_string()) {
            Ok(r) => r,
            // keep the entries that parsed; a broken line only loses itself
            Err((r, _)) => r,
        };
        // a key defined twice keeps its first (GUI) definition
        let _ = b.add_resource(res);
    }
    b
}

impl I18n {
    /// Loads both tables.
    pub fn new(lang: Language) -> I18n {
        I18n {
            en: bundle("en", &[EN, LIB_EN, FILL_EN, nest_core::i18n::CORE_EN]),
            ar: bundle("ar", &[AR, LIB_AR, FILL_AR, nest_core::i18n::CORE_AR]),
            lang,
            units: Units::Mm,
        }
    }

    /// Arabic is active.
    pub fn rtl(&self) -> bool {
        self.lang == Language::Ar
    }

    fn format(&self, key: &str, args: Option<&FluentArgs>) -> String {
        let order: [&FluentBundle<FluentResource>; 2] = match self.lang {
            Language::Ar => [&self.ar, &self.en],
            Language::En => [&self.en, &self.en],
        };
        // every string may name the length unit
        let mut with_unit = FluentArgs::new();
        if let Some(a) = args {
            for (k, v) in a.iter() {
                with_unit.set(k.to_string(), v.clone());
            }
        }
        let unit_key = match self.units {
            Units::Mm => "unit-mm",
            Units::Inch => "unit-in",
        };
        let unit = order
            .iter()
            .find_map(|b| {
                let p = b.get_message(unit_key)?.value()?;
                Some(b.format_pattern(p, None, &mut Vec::new()).into_owned())
            })
            .unwrap_or_default();
        with_unit.set("unit", unit);
        for b in order {
            if let Some(p) = b.get_message(key).and_then(|m| m.value()) {
                let mut errors = Vec::new();
                return b
                    .format_pattern(p, Some(&with_unit), &mut errors)
                    .into_owned();
            }
        }
        key.to_string()
    }

    /// A string.
    pub fn t(&self, key: &str) -> String {
        self.format(key, None)
    }

    /// A string with arguments.
    pub fn ta(&self, key: &str, args: &[(&str, Arg)]) -> String {
        let mut a = FluentArgs::new();
        for (k, v) in args {
            match v {
                Arg::S(s) => a.set(*k, FluentValue::from(s.clone())),
                Arg::N(n) => a.set(*k, FluentValue::from(*n)),
            }
        }
        self.format(key, Some(&a))
    }
}

/// A Fluent argument.
pub enum Arg {
    /// Text.
    S(String),
    /// Number (plural rules apply).
    N(f64),
}

impl From<&str> for Arg {
    fn from(s: &str) -> Arg {
        Arg::S(s.to_string())
    }
}
impl From<String> for Arg {
    fn from(s: String) -> Arg {
        Arg::S(s)
    }
}
impl From<usize> for Arg {
    fn from(n: usize) -> Arg {
        Arg::N(n as f64)
    }
}
impl From<u32> for Arg {
    fn from(n: u32) -> Arg {
        Arg::N(f64::from(n))
    }
}
impl From<u64> for Arg {
    fn from(n: u64) -> Arg {
        Arg::N(n as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every key used in the sources exists in `en.ftl`, and every `ar.ftl` key exists in English.
    #[test]
    fn keys_are_complete() {
        let src_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let i = I18n::new(Language::En);
        let re = regex::Regex::new(r#"\.(?:t|ta|tr)\(\s*"([a-z0-9_.-]+)""#).unwrap();
        let mut missing = Vec::new();
        for f in std::fs::read_dir(&src_dir).unwrap() {
            let p = f.unwrap().path();
            if p.extension().is_some_and(|e| e == "rs") && !p.ends_with("i18n.rs") {
                let s = std::fs::read_to_string(&p).unwrap();
                for c in re.captures_iter(&s) {
                    let k = &c[1];
                    if i.en.get_message(k).is_none() {
                        missing.push(format!("{}: {k}", p.display()));
                    }
                }
            }
        }
        // keys built at run time
        use nest_core::settings::{AutoMode, ObjectiveChoice, QUICK_KEYS, Rotation};
        let mut dynamic: Vec<String> = Vec::new();
        dynamic.extend(Rotation::ALL.iter().map(|r| format!("rot-{}", r.key())));
        dynamic.extend(
            nest_core::library::Quality::ALL
                .iter()
                .map(|q| format!("quality-{}", q.key())),
        );
        dynamic.extend(
            ObjectiveChoice::ALL
                .iter()
                .map(|o| format!("objective-{}", o.key())),
        );
        dynamic.extend(AutoMode::ALL.iter().map(|a| format!("auto-{}", a.key())));
        dynamic.extend(
            nest_core::paste::Role::ALL
                .iter()
                .map(|r| format!("col-{}", r.key())),
        );
        dynamic.extend(["cut", "mark", "ignore"].map(|r| format!("role-{r}")));
        dynamic.extend(
            QUICK_KEYS
                .iter()
                .map(|k| format!("qb-{}", k.replace('_', "-"))),
        );
        for f in [
            "mirror",
            "grain",
            "marking",
            "png",
            "manifest",
            "live-stats",
        ] {
            dynamic.push(format!("feat-{f}"));
            dynamic.push(format!("feat-{f}-help"));
        }
        dynamic.extend(crate::app::Tab::ALL.iter().map(|t| t.key().to_string()));
        dynamic.extend(
            nest_dxf::IssueCode::ALL
                .iter()
                .map(|c| format!("issue-{}", c.as_str())),
        );
        for k in dynamic {
            if i.en.get_message(&k).is_none() {
                missing.push(k);
            }
        }
        assert!(missing.is_empty(), "keys missing in en.ftl: {missing:#?}");
        let ar = FluentResource::try_new(AR.to_string()).expect("ar.ftl parses");
        for e in ar.entries() {
            if let fluent_syntax::ast::Entry::Message(m) = e {
                assert!(
                    i.en.get_message(m.id.name).is_some(),
                    "ar.ftl key {} is not in en.ftl",
                    m.id.name
                );
            }
        }
        assert!(
            FluentResource::try_new(EN.to_string()).is_ok(),
            "en.ftl parses"
        );
    }

    #[test]
    fn arabic_falls_back_and_formats_numbers() {
        let i = I18n::new(Language::Ar);
        assert_eq!(i.t("no.such.key"), "no.such.key");
        let s = i.ta("status-sheets", &[("n", 3usize.into())]);
        assert!(s.contains('3'));
    }
}
