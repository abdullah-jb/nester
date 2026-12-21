//! Presets (PLAN §4.5): the list, "save current as preset", `.nestpreset` export and import, and the
//! quick-bar picker. Built-in presets can be applied and exported but not deleted.

use crate::icons;
use crate::theme::{self, Btn};
use crate::widgets::{Ctx, mini_button, muted, pill, text_button};
use iced::widget::{Space, column, row, text, text_input};
use iced::{Alignment, Element, Length};
use nest_core::layers::Preset;

#[derive(Debug, Clone)]
pub enum Msg {
    Name(String),
    Apply(String),
    Save,
    Delete(String),
    Export(String),
    Import,
}

/// What the application has to do for a message (it owns the store and the file dialogs).
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    None,
    /// Make this preset the active one and give the job its values.
    Apply(Preset),
    /// Save the open job's settings under this name.
    SaveCurrent(String),
    Delete(String),
    /// Ask for a file and write the preset to it.
    Export(Preset),
    /// Ask for a file and read a preset from it.
    Import,
}

#[derive(Default)]
pub struct State {
    /// Built-in presets, then the user's (a copy of `AppSettings::presets`).
    pub list: Vec<Preset>,
    /// The name being typed.
    pub name: String,
}

/// The name to show: built-in presets are translated.
pub fn display_name(c: Ctx, p: &Preset) -> String {
    match p.id.strip_prefix("builtin-preset-") {
        Some(id) => c.tr(&format!("preset-name-{id}")),
        None => p.name.clone(),
    }
}

impl State {
    pub fn get(&self, id: &str) -> Option<&Preset> {
        self.list.iter().find(|p| p.id == id)
    }

    /// A name no other preset has (`Mine`, `Mine 2`, …).
    pub fn free_name(&self, wanted: &str) -> String {
        let taken = |n: &str| self.list.iter().any(|p| p.name == n);
        let mut name = wanted.trim().to_string();
        let mut k = 1;
        while taken(&name) {
            k += 1;
            name = format!("{} {k}", wanted.trim());
        }
        name
    }

    pub fn update(&mut self, m: Msg) -> Effect {
        match m {
            Msg::Name(s) => self.name = s.chars().take(60).collect(),
            Msg::Apply(id) => {
                if let Some(p) = self.get(&id) {
                    return Effect::Apply(p.clone());
                }
            }
            Msg::Save => {
                if !self.name.trim().is_empty() {
                    let name = self.free_name(&self.name);
                    self.name.clear();
                    return Effect::SaveCurrent(name);
                }
            }
            Msg::Delete(id) => {
                if self.get(&id).is_some_and(|p| !p.builtin) {
                    return Effect::Delete(id);
                }
            }
            Msg::Export(id) => {
                if let Some(p) = self.get(&id) {
                    return Effect::Export(p.clone());
                }
            }
            Msg::Import => return Effect::Import,
        }
        Effect::None
    }
}

/// The Presets page of the settings window.
pub fn page<'a>(state: &'a State, c: Ctx<'a>, active: Option<&str>) -> Element<'a, Msg> {
    let t = c.t;
    let mut col = column![muted(c, c.tr("preset-help"))].spacing(theme::S2);
    for p in &state.list {
        let is_active = active == Some(p.id.as_str());
        let mut r = row![text(display_name(c, p)).size(theme::FONT_M)]
            .spacing(theme::S2)
            .align_y(Alignment::Center);
        if p.builtin {
            r = r.push(pill(c.tr("preset-builtin"), t.surface3, t.muted));
        }
        r = r.push(Space::new().width(Length::Fill));
        r = r.push(text_button(
            c,
            c.tr(if is_active {
                "preset-active"
            } else {
                "preset-use"
            }),
            Some(Msg::Apply(p.id.clone())),
            if is_active {
                Btn::Selected
            } else {
                Btn::Secondary
            },
        ));
        r = r.push(mini_button(
            c,
            icons::DOWNLOAD,
            Msg::Export(p.id.clone()),
            t.muted,
            c.tr("preset-export"),
        ));
        if !p.builtin {
            r = r.push(mini_button(
                c,
                icons::TRASH_2,
                Msg::Delete(p.id.clone()),
                t.danger,
                c.tr("tip-remove"),
            ));
        }
        col = col.push(r);
    }
    col.push(
        row![
            text_input(&c.tr("preset-name"), &state.name)
                .on_input(Msg::Name)
                .on_submit(Msg::Save)
                .size(theme::FONT_M)
                .padding([6, 8])
                .width(220)
                .style(theme::input(t)),
            text_button(
                c,
                c.tr("preset-save"),
                (!state.name.trim().is_empty()).then_some(Msg::Save),
                Btn::Primary
            ),
            text_button(c, c.tr("preset-import"), Some(Msg::Import), Btn::Secondary),
        ]
        .spacing(theme::S2)
        .align_y(Alignment::Center),
    )
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest_core::model::builtin_presets;

    #[test]
    fn names_are_unique_and_builtins_stay() {
        let mut s = State {
            list: builtin_presets(),
            name: String::new(),
        };
        let id = s.list[0].id.clone();
        assert_eq!(s.update(Msg::Delete(id)), Effect::None);
        assert_eq!(s.update(Msg::Save), Effect::None);
        s.update(Msg::Name(" Fast ".into()));
        assert_eq!(s.update(Msg::Save), Effect::SaveCurrent("Fast 2".into()));
        assert!(s.name.is_empty());
    }
}
