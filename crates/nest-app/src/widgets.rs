//! Small building blocks so every screen looks the same (PLAN §11.9).

use crate::i18n::I18n;
use crate::shortcuts::{self, Action};
use crate::theme::{self, Btn, Tokens};
use iced::widget::{button, container, row, text, text_input, tooltip};
use iced::{Alignment, Color, Element, Length, Padding};
use nest_core::units::{Units, fmt_number};
use std::collections::BTreeMap;

/// Keeps a run of keys, numbers or symbols left to right inside Arabic text (LRI … PDI).
pub fn ltr(s: &str) -> String {
    format!("\u{2066}{s}\u{2069}")
}

/// A length in mm as the text a box starts with.
pub fn input_value(mm: f64, units: Units) -> String {
    let d = match units {
        Units::Mm => 3,
        Units::Inch => 4,
    };
    fmt_number(units.from_mm(mm), d)
}

/// What every view function needs.
#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub t: Tokens,
    pub i: &'a I18n,
    pub advanced: bool,
    pub tooltips: bool,
    pub units: Units,
    pub decimals: u8,
    /// The user's changes to the keyboard shortcuts.
    pub keys: &'a BTreeMap<String, String>,
}

impl Ctx<'_> {
    pub fn tr(&self, key: &str) -> String {
        self.i.t(key)
    }

    /// A label followed by the keys of its action: `Undo (Ctrl+Z)`.
    pub fn hint(&self, key: &str, action: Action) -> String {
        let keys = shortcuts::label(self.keys, action);
        if keys.is_empty() {
            self.tr(key)
        } else {
            format!("{} ({})", self.tr(key), ltr(&keys))
        }
    }

    /// A length for a text box: the display unit, without losing typed precision.
    pub fn num(&self, mm: f64) -> String {
        input_value(mm, self.units)
    }

    /// A length for reading (`general.decimals`), without the unit.
    pub fn len(&self, mm: f64) -> String {
        let d = self.units.length_decimals(self.decimals);
        fmt_number(self.units.from_mm(mm), d)
    }

    /// An area in the display unit squared, without the unit.
    pub fn len_area(&self, mm2: f64) -> String {
        let k = self.units.from_mm(1.0);
        fmt_number(mm2 * k * k, usize::from(self.decimals.min(2)))
    }

    /// `3000 × 1500`, without the unit.
    pub fn size(&self, x_mm: f64, y_mm: f64) -> String {
        ltr(&format!("{} × {}", self.len(x_mm), self.len(y_mm)))
    }
}

pub fn icon<'a>(c: char, size: f32, color: Color) -> iced::widget::Text<'a> {
    text(c.to_string())
        .font(theme::ICONS)
        .size(size)
        .color(color)
        .line_height(1.0)
}

/// Plain body text.
pub fn body<'a>(s: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(s).size(theme::FONT_M)
}

/// Muted small text.
pub fn muted<'a>(c: Ctx, s: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(s).size(theme::FONT_S).color(c.t.muted)
}

/// Semibold text.
pub fn strong<'a>(s: impl text::IntoFragment<'a>, size: f32) -> iced::widget::Text<'a> {
    text(s).size(size).font(theme::INTER_SEMIBOLD)
}

/// A small section header.
pub fn section<'a, M: 'a>(c: Ctx, title: String) -> Element<'a, M> {
    container(
        text(title.to_uppercase())
            .size(theme::FONT_XS)
            .font(theme::INTER_SEMIBOLD)
            .color(c.t.faint),
    )
    .padding(Padding {
        top: theme::S3,
        bottom: theme::S1,
        left: 0.0,
        right: 0.0,
    })
    .into()
}

/// Wraps an element in a tooltip (when tooltips are on).
pub fn tip<'a, M: 'a>(
    c: Ctx,
    content: impl Into<Element<'a, M>>,
    tip_text: String,
) -> Element<'a, M> {
    if !c.tooltips || tip_text.is_empty() {
        return content.into();
    }
    let t = c.t;
    tooltip(
        content,
        container(text(tip_text).size(theme::FONT_S).color(t.text))
            .padding([6, 10])
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(t.surface3)),
                border: iced::Border {
                    color: t.border,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..container::Style::default()
            }),
        tooltip::Position::Bottom,
    )
    .gap(6)
    .into()
}

/// Toolbar button: icon + label.
pub fn tool_button<'a, M: Clone + 'a>(
    c: Ctx,
    ic: char,
    label: String,
    msg: Option<M>,
    kind: Btn,
    tip_text: String,
) -> Element<'a, M> {
    let fg = match kind {
        Btn::Primary => c.t.accent_text,
        _ if msg.is_none() => c.t.faint,
        _ => c.t.text,
    };
    let content = row![icon(ic, 15.0, fg), text(label).size(theme::FONT_M)]
        .spacing(6)
        .align_y(Alignment::Center);
    let b = button(content)
        .padding([6, 12])
        .style(theme::button(c.t, kind))
        .on_press_maybe(msg);
    tip(c, b, tip_text)
}

/// Square icon-only button.
pub fn icon_button<'a, M: Clone + 'a>(
    c: Ctx,
    ic: char,
    msg: Option<M>,
    tip_text: String,
) -> Element<'a, M> {
    let color = if msg.is_some() { c.t.muted } else { c.t.faint };
    let b = button(icon(ic, 15.0, color))
        .padding(7)
        .style(theme::button(c.t, Btn::Ghost))
        .on_press_maybe(msg);
    tip(c, b, tip_text)
}

/// Small icon-only button (rows).
pub fn mini_button<'a, M: Clone + 'a>(
    c: Ctx,
    ic: char,
    msg: M,
    color: Color,
    tip_text: String,
) -> Element<'a, M> {
    let b = button(icon(ic, 13.0, color))
        .padding(5)
        .style(theme::button(c.t, Btn::Ghost))
        .on_press(msg);
    tip(c, b, tip_text)
}

/// Text button.
pub fn text_button<'a, M: Clone + 'a>(
    c: Ctx,
    label: String,
    msg: Option<M>,
    kind: Btn,
) -> button::Button<'a, M> {
    button(text(label).size(theme::FONT_M))
        .padding([6, 14])
        .style(theme::button(c.t, kind))
        .on_press_maybe(msg)
}

/// Segmented control: one button per option.
pub fn segmented<'a, M: Clone + 'a, T: PartialEq + Copy + 'a>(
    c: Ctx,
    options: &[(T, String)],
    current: T,
    on: impl Fn(T) -> M + 'a,
) -> Element<'a, M> {
    let mut r = row![].spacing(2);
    for (v, label) in options {
        let kind = if *v == current {
            Btn::Selected
        } else {
            Btn::Ghost
        };
        r = r.push(
            button(text(label.clone()).size(theme::FONT_S))
                .padding([4, 10])
                .style(theme::button(c.t, kind))
                .on_press(on(*v)),
        );
    }
    container(r).padding(2).style(theme::card(c.t)).into()
}

/// Number input of a fixed width.
pub fn num_input<'a, M: Clone + 'a>(
    c: Ctx,
    value: &str,
    width: f32,
    on: impl Fn(String) -> M + 'a,
) -> Element<'a, M> {
    text_input("", value)
        .on_input(on)
        .size(theme::FONT_M)
        .padding([5, 8])
        .width(Length::Fixed(width))
        .align_x(iced::alignment::Horizontal::Right)
        .style(theme::input(c.t))
        .into()
}

/// A labelled field: label on top of the control.
pub fn field<'a, M: 'a>(
    c: Ctx,
    label: String,
    control: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    iced::widget::column![muted(c, label), control.into()]
        .spacing(4)
        .into()
}

/// A settings row: label (+ help) on the left, control on the right.
pub fn setting_row<'a, M: 'a>(
    c: Ctx,
    label: String,
    help: String,
    control: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    let mut left = iced::widget::column![body(label)].spacing(2);
    if !help.is_empty() {
        left = left.push(muted(c, help));
    }
    row![left.width(Length::Fill), control.into()]
        .spacing(theme::S4)
        .align_y(Alignment::Center)
        .padding([6, 0])
        .into()
}

/// A pill badge.
pub fn pill<'a, M: 'a>(label: String, bg: Color, fg: Color) -> Element<'a, M> {
    container(text(label).size(theme::FONT_XS).font(theme::INTER_SEMIBOLD))
        .padding([2, 8])
        .style(theme::badge(bg, fg))
        .into()
}

/// A metric: big value, small label.
pub fn metric<'a, M: 'a>(c: Ctx, value: String, label: String) -> Element<'a, M> {
    iced::widget::column![
        text(value).size(theme::FONT_XL).font(theme::INTER_SEMIBOLD),
        muted(c, label),
    ]
    .spacing(2)
    .width(Length::Fill)
    .into()
}
