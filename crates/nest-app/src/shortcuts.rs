//! Keyboard shortcuts (PLAN §11.4, all remappable): the actions, their default keys, the user's
//! changes and the reading of a key press. When the keyboard is typing Arabic (or any non-Latin
//! layout) the physical key is used, so the shortcuts keep working.

use iced::keyboard::key::{Code, Named, Physical};
use iced::keyboard::{Key, Modifiers};
use std::collections::BTreeMap;

/// Something a key can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Import,
    ImportFolder,
    Paste,
    Save,
    Export,
    Nest,
    Undo,
    Redo,
    Settings,
    Mode,
    Help,
    Fit,
    ZoomIn,
    ZoomOut,
    SheetPrev,
    SheetNext,
    Delete,
    Rotate,
    RotateBack,
    Mirror,
    Lock,
    Swap,
    Compact,
    Renest,
    SelectAll,
    Measure,
    ZoomSelection,
    QuickAdd,
    Rename,
}

pub struct Def {
    pub action: Action,
    /// Stable name used in `settings.json`.
    pub id: &'static str,
    /// String key of the description.
    pub label: &'static str,
    /// Keys used until the user changes them.
    pub defaults: &'static [&'static str],
}

macro_rules! def {
    ($a:ident, $id:literal, $label:literal, $($k:literal),+) => {
        Def { action: Action::$a, id: $id, label: $label, defaults: &[$($k),+] }
    };
}

/// Every action that can be remapped, in the order the lists show them.
pub const ACTIONS: &[Def] = &[
    def!(Import, "import", "sc-import", "Ctrl+O"),
    def!(
        ImportFolder,
        "import_folder",
        "sc-import-folder",
        "Ctrl+Shift+O"
    ),
    def!(Paste, "paste_quantities", "sc-paste-qty", "Ctrl+Shift+V"),
    def!(Nest, "nest", "sc-nest", "F5"),
    def!(Save, "save", "sc-save", "Ctrl+S"),
    def!(Export, "export", "sc-export", "Ctrl+E"),
    def!(Undo, "undo", "sc-undo", "Ctrl+Z"),
    def!(Redo, "redo", "sc-redo", "Ctrl+Y", "Ctrl+Shift+Z"),
    def!(QuickAdd, "quick_add", "sc-quick-add", "Ctrl+L"),
    def!(Rename, "rename", "sc-rename", "F2"),
    def!(Settings, "settings", "sc-settings", "Ctrl+,"),
    def!(Mode, "mode", "sc-mode", "Ctrl+M"),
    def!(Help, "help", "sc-help", "?"),
    def!(Fit, "fit", "sc-fit", "F"),
    def!(ZoomIn, "zoom_in", "sc-zoom-in", "+", "="),
    def!(ZoomOut, "zoom_out", "sc-zoom-out", "-"),
    def!(SheetPrev, "sheet_prev", "sc-sheet-prev", "PgUp"),
    def!(SheetNext, "sheet_next", "sc-sheet-next", "PgDn"),
    def!(Delete, "delete", "sc-delete", "Del"),
    def!(SelectAll, "select_all", "sc-select-all", "Ctrl+A"),
    def!(Rotate, "rotate", "sc-rotate", "R"),
    def!(RotateBack, "rotate_back", "sc-rotate-back", "Shift+R"),
    def!(Mirror, "mirror", "sc-mirror", "M"),
    def!(Lock, "lock", "sc-lock", "L"),
    def!(Swap, "swap", "sc-swap", "S"),
    def!(Compact, "compact", "sc-compact", "C"),
    def!(Renest, "renest", "sc-renest", "Ctrl+Shift+N"),
    def!(Measure, "measure", "sc-measure", "D"),
    def!(ZoomSelection, "zoom_selection", "sc-zoom-selection", "Z"),
];

pub fn def(a: Action) -> &'static Def {
    ACTIONS
        .iter()
        .find(|d| d.action == a)
        .unwrap_or(&ACTIONS[0])
}

/// A key with its modifiers. `key` is `"O"`, `","`, `"F5"`, `"Del"`, `"PgUp"`, …
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Combo {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: String,
}

impl Combo {
    pub fn parse(s: &str) -> Option<Combo> {
        let mut c = Combo {
            ctrl: false,
            shift: false,
            alt: false,
            key: String::new(),
        };
        let mut rest = s;
        loop {
            if let Some(r) = rest.strip_prefix("Ctrl+") {
                c.ctrl = true;
                rest = r;
            } else if let Some(r) = rest.strip_prefix("Shift+") {
                c.shift = true;
                rest = r;
            } else if let Some(r) = rest.strip_prefix("Alt+") {
                c.alt = true;
                rest = r;
            } else {
                break;
            }
        }
        if rest.is_empty() {
            return None;
        }
        c.key = rest.to_string();
        Some(c)
    }

    pub fn text(&self) -> String {
        let mut s = String::new();
        for (on, name) in [
            (self.ctrl, "Ctrl+"),   // i18n-ok: key names as printed on the keyboard
            (self.shift, "Shift+"), // i18n-ok: key names
            (self.alt, "Alt+"),     // i18n-ok: key names
        ] {
            if on {
                s.push_str(name);
            }
        }
        s.push_str(&self.key);
        s
    }

    fn without_alt(&self) -> Combo {
        Combo {
            alt: false,
            ..self.clone()
        }
    }
}

const NAMED: &[(Named, &str)] = &[
    (Named::F1, "F1"),
    (Named::F2, "F2"),
    (Named::F3, "F3"),
    (Named::F4, "F4"),
    (Named::F5, "F5"),
    (Named::F6, "F6"),
    (Named::F7, "F7"),
    (Named::F8, "F8"),
    (Named::F9, "F9"),
    (Named::F10, "F10"),
    (Named::F11, "F11"),
    (Named::F12, "F12"),
    (Named::Delete, "Del"),
    (Named::Insert, "Ins"),
    (Named::Home, "Home"),
    (Named::End, "End"),
    (Named::PageUp, "PgUp"),
    (Named::PageDown, "PgDn"),
    (Named::Enter, "Enter"),
    (Named::Space, "Space"),
    (Named::Tab, "Tab"),
];

/// The Latin character printed on a physical punctuation key (US layout).
fn punctuation(physical: Physical) -> Option<char> {
    let Physical::Code(code) = physical else {
        return None;
    };
    Some(match code {
        Code::Comma => ',',
        Code::Period => '.',
        Code::Slash => '/',
        Code::Semicolon => ';',
        Code::Quote => '\'',
        Code::BracketLeft => '[',
        Code::BracketRight => ']',
        Code::Backslash => '\\',
        Code::Backquote => '`',
        Code::Minus | Code::NumpadSubtract => '-',
        Code::Equal => '=',
        Code::NumpadAdd => '+',
        _ => return None,
    })
}

/// The combination a key press stands for. `None` for keys that cannot be a shortcut (modifiers
/// alone, arrows, Escape, …).
pub fn pressed(key: &Key, modified: &Key, physical: Physical, mods: Modifiers) -> Option<Combo> {
    let mut c = Combo {
        ctrl: mods.command(),
        shift: mods.shift(),
        alt: mods.alt(),
        key: String::new(),
    };
    // "?" is Shift+/ on a US keyboard and "؟" on an Arabic one, "+" is often Shift+=: there Shift
    // is part of the character
    let typed = match modified.as_ref() {
        Key::Character("?" | "؟") => Some("?"),
        Key::Character("+") => Some("+"),
        _ => None,
    };
    if let Some(t) = typed {
        c.shift = false;
        c.key = t.into();
        return Some(c);
    }
    c.key = match key.as_ref() {
        Key::Named(n) => NAMED.iter().find(|(x, _)| *x == n)?.1.to_string(),
        Key::Character(s) => {
            let latin = key
                .to_latin(physical)
                .or_else(|| punctuation(physical))
                .map(|ch| ch.to_uppercase().to_string());
            latin.unwrap_or_else(|| s.to_uppercase())
        }
        Key::Unidentified => return None,
    };
    Some(c)
}

/// The keys of an action: the user's choice, or the defaults. An empty choice means none.
pub fn combos(changes: &BTreeMap<String, String>, a: Action) -> Vec<Combo> {
    let d = def(a);
    match changes.get(d.id) {
        Some(s) => Combo::parse(s).into_iter().collect(),
        None => d.defaults.iter().filter_map(|s| Combo::parse(s)).collect(),
    }
}

/// The first key of an action as text, empty when it has none.
pub fn label(changes: &BTreeMap<String, String>, a: Action) -> String {
    combos(changes, a)
        .first()
        .map(Combo::text)
        .unwrap_or_default()
}

/// The action a combination triggers. Alt is ignored for rotating and mirroring, where holding it
/// overrides the part's rules.
pub fn action(changes: &BTreeMap<String, String>, c: &Combo) -> Option<Action> {
    let find = |c: &Combo| {
        ACTIONS
            .iter()
            .map(|d| d.action)
            .find(|a| combos(changes, *a).contains(c))
    };
    find(c).or_else(|| {
        if !c.alt {
            return None;
        }
        find(&c.without_alt())
            .filter(|a| matches!(a, Action::Rotate | Action::RotateBack | Action::Mirror))
    })
}

/// Goes back to the default keys of `a`; whoever had taken one of them gives it up.
pub fn reset(changes: &mut BTreeMap<String, String>, a: Action) {
    let d = def(a);
    for c in d.defaults.iter().filter_map(|s| Combo::parse(s)) {
        assign(changes, a, &c);
    }
    changes.remove(d.id);
}

/// Gives `a` a new key. An action that had it loses it and is returned.
pub fn assign(changes: &mut BTreeMap<String, String>, a: Action, c: &Combo) -> Option<Action> {
    let taken = ACTIONS
        .iter()
        .map(|d| d.action)
        .find(|o| *o != a && combos(changes, *o).contains(c));
    if let Some(o) = taken {
        // keep the other keys of the old owner, if any
        let left = combos(changes, o)
            .into_iter()
            .find(|x| x != c)
            .map(|x| x.text())
            .unwrap_or_default();
        changes.insert(def(o).id.to_string(), left);
    }
    let d = def(a);
    if d.defaults.first().is_some_and(|s| *s == c.text()) {
        changes.remove(d.id);
    } else {
        changes.insert(d.id.to_string(), c.text());
    }
    taken
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(s: &str) -> Key {
        Key::Character(s.into())
    }

    fn combo(s: &str) -> Combo {
        Combo::parse(s).unwrap()
    }

    #[test]
    fn defaults_parse_and_are_unique() {
        let mut seen: Vec<Combo> = Vec::new();
        for d in ACTIONS {
            for s in d.defaults {
                let c = combo(s);
                assert_eq!(c.text(), *s);
                assert!(!seen.contains(&c), "{s} used twice");
                seen.push(c);
            }
        }
    }

    #[test]
    fn arabic_layout_reads_the_physical_key() {
        let p = |key: &str, code, mods| pressed(&ch(key), &ch(key), Physical::Code(code), mods);
        assert_eq!(p("خ", Code::KeyO, Modifiers::CTRL), Some(combo("Ctrl+O")));
        assert_eq!(p("و", Code::Comma, Modifiers::CTRL), Some(combo("Ctrl+,")));
        assert_eq!(p("ق", Code::KeyR, Modifiers::empty()), Some(combo("R")));
    }

    #[test]
    fn question_mark_opens_help_in_both_languages() {
        for shifted in ["?", "؟"] {
            let c = pressed(
                &ch("/"),
                &ch(shifted),
                Physical::Code(Code::Slash),
                Modifiers::SHIFT,
            )
            .unwrap();
            assert_eq!(action(&BTreeMap::new(), &c), Some(Action::Help));
        }
    }

    #[test]
    fn taking_a_key_moves_it() {
        let mut m = BTreeMap::new();
        assert_eq!(
            assign(&mut m, Action::Nest, &combo("Ctrl+E")),
            Some(Action::Export)
        );
        assert_eq!(action(&m, &combo("Ctrl+E")), Some(Action::Nest));
        assert!(combos(&m, Action::Export).is_empty());
        assert_eq!(action(&m, &combo("F5")), None);
        // back to the default clears the change
        assert_eq!(assign(&mut m, Action::Nest, &combo("F5")), None);
        assert_eq!(label(&m, Action::Nest), "F5");
        assert!(!m.contains_key("nest"));
    }

    #[test]
    fn alt_only_overrides_rotation_and_mirroring() {
        let m = BTreeMap::new();
        assert_eq!(action(&m, &combo("Alt+R")), Some(Action::Rotate));
        assert_eq!(action(&m, &combo("Alt+C")), None);
    }
}
