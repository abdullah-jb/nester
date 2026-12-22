//! Machine profile editor (PLAN T4.8). One machine exists in v1, the laser (D5); its profile is the
//! export format it needs, so the page edits the `export.*` values that describe the machine.

use crate::icons;
use crate::settings_more::differs;
use crate::theme::{self, Btn};
use crate::view::Choice;
use crate::widgets::{Ctx, mini_button, muted, pill, segmented, setting_row, text_button};
use iced::widget::{column, pick_list, row, text_input, toggler};
use iced::{Alignment, Element, Length};
use nest_core::settings::{
    AppSettings, ContoursChoice, DxfVersionChoice, ExportSettings, OriginChoice, valid_layer_name,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Cut,
    Mark,
    Sheet,
}

#[derive(Debug, Clone)]
pub enum Msg {
    ResetRow(&'static str),
    Version(DxfVersionChoice),
    Contours(ContoursChoice),
    Origin(OriginChoice),
    Rotate(u16),
    Border(bool),
    Blocks(bool),
    LayerName(Layer, String),
    Reset,
}

/// Layer names as typed; a name is stored only while it is valid.
#[derive(Default)]
pub struct State {
    typed: Vec<(Layer, String)>,
}

fn name_of(e: &mut ExportSettings, l: Layer) -> &mut String {
    match l {
        Layer::Cut => &mut e.layer_cut,
        Layer::Mark => &mut e.layer_mark,
        Layer::Sheet => &mut e.layer_sheet,
    }
}

impl State {
    /// Drops half-typed names (call when the page is closed).
    pub fn clear(&mut self) {
        self.typed.clear();
    }

    /// Applies a message; true when the settings changed and must be saved.
    pub fn update(&mut self, m: Msg, s: &mut AppSettings) -> bool {
        let before = s.export.clone();
        if let Msg::ResetRow(label) = m {
            let d = AppSettings::default();
            crate::settings_more::reset_row(label, s, &d);
            self.typed.clear();
            return s.export != before;
        }
        let e = &mut s.export;
        match m {
            Msg::ResetRow(_) => {}
            Msg::Version(v) => e.dxf_version = v,
            Msg::Contours(v) => e.contours = v,
            Msg::Origin(v) => e.origin = v,
            Msg::Rotate(v) => e.rotate_output = v,
            Msg::Border(v) => e.sheet_border = v,
            Msg::Blocks(v) => e.parts_as_blocks = v,
            Msg::LayerName(l, v) => {
                self.typed.retain(|(x, _)| *x != l);
                if valid_layer_name(&v) {
                    *name_of(e, l) = v.trim().to_string();
                }
                self.typed.push((l, v));
            }
            Msg::Reset => {
                let d = ExportSettings::default();
                e.dxf_version = d.dxf_version;
                e.contours = d.contours;
                e.origin = d.origin;
                e.rotate_output = d.rotate_output;
                e.sheet_border = d.sheet_border;
                e.parts_as_blocks = d.parts_as_blocks;
                e.layer_cut = d.layer_cut;
                e.layer_mark = d.layer_mark;
                e.layer_sheet = d.layer_sheet;
                self.typed.clear();
            }
        }
        s.export != before
    }

    fn shown(&self, l: Layer, stored: &str) -> String {
        self.typed
            .iter()
            .find(|(x, _)| *x == l)
            .map_or_else(|| stored.to_string(), |(_, v)| v.clone())
    }
}

fn origin_key(o: OriginChoice) -> &'static str {
    match o {
        OriginChoice::BottomLeft => "corner-bottom-left",
        OriginChoice::BottomRight => "corner-bottom-right",
        OriginChoice::TopLeft => "corner-top-left",
        OriginChoice::TopRight => "corner-top-right",
    }
}

/// A row with the "changed" marker and reset button of the other settings pages.
fn mrow<'a>(
    c: Ctx<'a>,
    s: &AppSettings,
    defaults: &AppSettings,
    label: &'static str,
    help: String,
    control: impl Into<Element<'a, Msg>>,
) -> Element<'a, Msg> {
    let mut right = row![].spacing(theme::S2).align_y(Alignment::Center);
    if differs(label, s, defaults) {
        right = right
            .push(pill(c.tr("setting-changed"), c.t.surface3, c.t.accent))
            .push(mini_button(
                c,
                icons::REFRESH_CW,
                Msg::ResetRow(label),
                c.t.accent,
                c.tr("tip-reset-default"),
            ));
    }
    setting_row(c, c.tr(label), help, right.push(control.into()))
}

pub fn page<'a>(
    state: &'a State,
    c: Ctx<'a>,
    s: &'a AppSettings,
    defaults: &'a AppSettings,
) -> Element<'a, Msg> {
    let t = c.t;
    let e = &s.export;
    let corners: Vec<Choice<OriginChoice>> = [
        OriginChoice::BottomLeft,
        OriginChoice::BottomRight,
        OriginChoice::TopLeft,
        OriginChoice::TopRight,
    ]
    .into_iter()
    .map(|o| Choice(o, c.tr(origin_key(o))))
    .collect();
    let layer = |l: Layer, label: &'static str, stored: &str| {
        let shown = state.shown(l, stored);
        let help = if valid_layer_name(&shown) {
            String::new()
        } else {
            c.tr("machine-layer-invalid")
        };
        mrow(
            c,
            s,
            defaults,
            label,
            help,
            text_input("", &shown)
                .on_input(move |v| Msg::LayerName(l, v))
                .size(theme::FONT_M)
                .padding([5, 8])
                .width(Length::Fixed(160.0))
                .style(theme::input(t)),
        )
    };
    let mut col = column![
        muted(c, c.tr("machine-help")),
        setting_row(
            c,
            c.tr("wiz-machine"),
            c.tr("wiz-machine-help"),
            muted(c, c.tr("machine-laser"))
        ),
        mrow(
            c,
            s,
            defaults,
            "exp-version",
            c.tr("exp-version-help"),
            segmented(
                c,
                &[
                    (DxfVersionChoice::R2000, "R2000".into()), // i18n-ok: format names
                    (DxfVersionChoice::R12, "R12".into())
                ],
                e.dxf_version,
                Msg::Version
            )
        ),
        mrow(
            c,
            s,
            defaults,
            "exp-contours",
            c.tr("exp-contours-help"),
            segmented(
                c,
                &[
                    (ContoursChoice::ClosedPolylines, c.tr("exp-polylines")),
                    (ContoursChoice::LinesArcs, c.tr("exp-lines-arcs"))
                ],
                e.contours,
                Msg::Contours
            )
        ),
        mrow(
            c,
            s,
            defaults,
            "machine-origin",
            c.tr("machine-origin-help"),
            pick_list(
                corners,
                Some(Choice(e.origin, c.tr(origin_key(e.origin)))),
                |o: Choice<OriginChoice>| Msg::Origin(o.0)
            )
            .text_size(theme::FONT_M)
            .padding([5, 10])
            .width(180)
            .style(theme::pick(
                t,
                Some(&Choice(e.origin, c.tr(origin_key(e.origin))))
            ))
            .menu_style(theme::menu(t))
        ),
        mrow(
            c,
            s,
            defaults,
            "machine-rotate",
            c.tr("machine-rotate-help"),
            segmented(
                c,
                &[0u16, 90, 180, 270].map(|d| (d, format!("{d}°"))),
                e.rotate_output,
                Msg::Rotate
            )
        ),
        layer(Layer::Cut, "machine-layer-cut", &e.layer_cut),
    ]
    .spacing(2);
    if s.features.marking {
        col = col.push(layer(Layer::Mark, "machine-layer-mark", &e.layer_mark));
    }
    col = col.push(mrow(
        c,
        s,
        defaults,
        "exp-border",
        c.tr("exp-border-help"),
        toggler(e.sheet_border).on_toggle(Msg::Border).size(18),
    ));
    if e.sheet_border {
        col = col.push(layer(Layer::Sheet, "machine-layer-sheet", &e.layer_sheet));
    }
    if c.advanced {
        col = col.push(mrow(
            c,
            s,
            defaults,
            "machine-blocks",
            c.tr("machine-blocks-help"),
            toggler(e.parts_as_blocks).on_toggle(Msg::Blocks).size(18),
        ));
    }
    col.push(text_button(
        c,
        c.tr("machine-reset"),
        Some(Msg::Reset),
        Btn::Secondary,
    ))
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_layer_names_are_not_stored() {
        let mut s = AppSettings::default();
        let mut st = State::default();
        assert!(!st.update(Msg::LayerName(Layer::Cut, "a*b".into()), &mut s));
        assert_eq!(s.export.layer_cut, "CUT");
        assert!(st.update(Msg::LayerName(Layer::Cut, "LASER".into()), &mut s));
        assert_eq!(s.export.layer_cut, "LASER");
        assert!(st.update(Msg::Rotate(90), &mut s));
        assert!(st.update(Msg::Reset, &mut s));
        assert_eq!(s.export, ExportSettings::default());
    }
}
