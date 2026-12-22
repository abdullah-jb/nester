//! First-run wizard (PLAN §4.5): language, machine, default sheet and default material. "Skip" keeps
//! the defaults; it can be run again from Settings.

use crate::theme::{self, Btn};
use crate::view::Choice;
use crate::widgets::{Ctx, muted, segmented, setting_row, strong, text_button};
use iced::widget::{Space, column, pick_list, row};
use iced::{Alignment, Element, Length};
use nest_core::library::SheetSize;
use nest_core::settings::{AppSettings, Language, UiMode};

#[derive(Debug, Clone)]
pub enum Msg {
    Language(Language),
    Mode(UiMode),
    Sheet(SheetSize),
    Material(String),
    Finish,
    Skip,
}

/// The answers so far. Only the language is applied while the wizard is open, so the user can read it.
pub struct State {
    pub language: Language,
    pub mode: UiMode,
    pub sheet: SheetSize,
    pub material: String,
}

/// What to do after a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Stay,
    /// Switch the interface language now.
    Language(Language),
    /// Close and save the answers ([`State::apply`]).
    Finish,
    /// Close and keep what was there before.
    Skip,
}

impl State {
    pub fn new(s: &AppSettings) -> State {
        State {
            language: s.general.language,
            mode: s.general.ui_mode,
            sheet: s.default_sheet,
            material: s.default_material.clone(),
        }
    }

    pub fn update(&mut self, m: Msg) -> Effect {
        match m {
            Msg::Language(l) => {
                self.language = l;
                return Effect::Language(l);
            }
            Msg::Mode(m) => self.mode = m,
            Msg::Sheet(s) => self.sheet = s,
            Msg::Material(m) => self.material = m,
            Msg::Finish => return Effect::Finish,
            Msg::Skip => return Effect::Skip,
        }
        Effect::Stay
    }

    pub fn apply(&self, s: &mut AppSettings) {
        s.general.language = self.language;
        s.general.ui_mode = self.mode;
        s.default_sheet = self.sheet;
        s.default_material = self.material.clone();
        s.sanitize();
    }
}

pub fn view<'a>(state: &'a State, c: Ctx<'a>, s: &'a AppSettings) -> Element<'a, Msg> {
    let sizes: Vec<Choice<SheetSize>> = s
        .sheet_sizes
        .iter()
        .map(|z| Choice(*z, z.label()))
        .collect();
    let materials: Vec<String> = s.materials.iter().map(|m| m.label()).collect();
    column![
        strong(c.tr("wiz-title"), theme::FONT_XL),
        muted(c, c.tr("wiz-intro")),
        setting_row(
            c,
            c.tr("set-language"),
            String::new(),
            segmented(
                c,
                &[
                    (Language::En, "English".into()), // i18n-ok: language names
                    (Language::Ar, "العربية".into())
                ],
                state.language,
                Msg::Language
            )
        ),
        setting_row(
            c,
            c.tr("wiz-machine"),
            c.tr("wiz-machine-help"),
            muted(c, c.tr("machine-laser"))
        ),
        setting_row(
            c,
            c.tr("wiz-sheet"),
            String::new(),
            pick_list(
                sizes,
                Some(Choice(state.sheet, state.sheet.label())),
                |z: Choice<SheetSize>| Msg::Sheet(z.0)
            )
            .text_size(theme::FONT_M)
            .padding([5, 10])
            .width(200)
            .style(theme::pick(
                c.t,
                Some(&Choice(state.sheet, state.sheet.label()))
            ))
            .menu_style(theme::menu(c.t))
        ),
        setting_row(
            c,
            c.tr("wiz-material"),
            String::new(),
            pick_list(materials, Some(state.material.clone()), Msg::Material)
                .text_size(theme::FONT_M)
                .padding([5, 10])
                .width(200)
                .style(theme::pick(c.t, Some(&state.material)))
                .menu_style(theme::menu(c.t))
        ),
        setting_row(
            c,
            c.tr("set-ui-mode"),
            c.tr("set-ui-mode-help"),
            segmented(
                c,
                &[
                    (UiMode::Simple, c.tr("mode-simple")),
                    (UiMode::Advanced, c.tr("mode-advanced"))
                ],
                state.mode,
                Msg::Mode
            )
        ),
        Space::new().height(Length::Fill),
        row![
            text_button(c, c.tr("wiz-skip"), Some(Msg::Skip), Btn::Ghost),
            Space::new().width(Length::Fill),
            text_button(c, c.tr("wiz-finish"), Some(Msg::Finish), Btn::Primary),
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(theme::S3)
    .padding(theme::S6)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_finish_changes_settings() {
        let mut s = AppSettings::default();
        let mut w = State::new(&s);
        let label = s.materials[3].label();
        w.update(Msg::Material(label.clone()));
        w.update(Msg::Sheet(s.sheet_sizes[0]));
        assert_eq!(w.update(Msg::Skip), Effect::Skip);
        assert_eq!(s, AppSettings::default());
        assert_eq!(w.update(Msg::Finish), Effect::Finish);
        w.apply(&mut s);
        assert_eq!(s.default_material, label);
        assert_eq!(s.default_sheet, s.sheet_sizes[0]);
    }
}
