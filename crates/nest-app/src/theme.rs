//! Design tokens and widget styles (PLAN §11.9). No widget hard-codes colours, sizes or fonts.

use iced::border::Radius;
use iced::widget::{button as btn, container, pick_list, text_input};
use iced::{Background, Border, Color, Font, Shadow, Theme, Vector, font};
use std::sync::LazyLock;

// ---- spacing (4 px grid) and sizes ----
pub const S1: f32 = 4.0;
pub const S2: f32 = 8.0;
pub const S3: f32 = 12.0;
pub const S4: f32 = 16.0;
pub const S6: f32 = 24.0;
pub const RADIUS: f32 = 6.0;

// ---- typography ----
pub const FONT_XS: f32 = 12.0;
pub const FONT_S: f32 = 12.0;
pub const FONT_M: f32 = 13.0;
pub const FONT_L: f32 = 14.0;
pub const FONT_XL: f32 = 16.0;
pub const FONT_XXL: f32 = 20.0;
pub const FONT_HERO: f32 = 28.0;

pub const INTER: Font = Font::with_name("Inter");
pub const INTER_SEMIBOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..INTER
};
pub const ICONS: Font = Font::with_name("lucide");

/// Colours of one theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub dark: bool,
    pub bg: Color,
    pub surface: Color,
    pub surface2: Color,
    pub surface3: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub accent_text: Color,
    pub accent_soft: Color,
    /// Brand teal: used material and the useful remnant.
    pub secondary: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub info: Color,
    pub canvas: Color,
    pub grid: Color,
    pub sheet: Color,
    pub sheet_edge: Color,
    pub margin: Color,
    pub overlay: Color,
}

const fn rgb(hex: u32) -> Color {
    Color::from_rgb8(
        (hex >> 16) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    )
}

// Brand palette from the approved logo (PLAN §11.9, ADR-021): laser orange accent, teal secondary,
// slate chrome.
pub const DARK: Tokens = Tokens {
    dark: true,
    bg: rgb(0x0F172A),
    surface: rgb(0x172033),
    surface2: rgb(0x1E293B),
    surface3: rgb(0x2B384E),
    border: rgb(0x334155),
    text: rgb(0xE7ECF3),
    muted: rgb(0x9FACBF),
    faint: rgb(0x7F8CA3),
    accent: rgb(0xF97316),
    accent_text: rgb(0x0F172A),
    accent_soft: Color::from_rgba(0.976, 0.451, 0.086, 0.16),
    secondary: rgb(0x2DD4BF),
    success: rgb(0x4ADE80),
    warning: rgb(0xFACC15),
    danger: rgb(0xF87171),
    info: rgb(0x38BDF8),
    canvas: rgb(0x0B1120),
    grid: rgb(0x172033),
    sheet: rgb(0x243044),
    sheet_edge: rgb(0x6B7A90),
    margin: rgb(0x475569),
    overlay: Color::from_rgba(0.0, 0.0, 0.0, 0.55),
};

pub const LIGHT: Tokens = Tokens {
    dark: false,
    bg: rgb(0xF1F5F9),
    surface: rgb(0xFFFFFF),
    surface2: rgb(0xF8FAFC),
    surface3: rgb(0xE2E8F0),
    border: rgb(0xCBD5E1),
    text: rgb(0x0F172A),
    muted: rgb(0x475569),
    faint: rgb(0x64748B),
    accent: rgb(0xC2410C),
    accent_text: rgb(0xFFFFFF),
    accent_soft: Color::from_rgba(0.976, 0.451, 0.086, 0.12),
    secondary: rgb(0x0F766E),
    success: rgb(0x15803D),
    warning: rgb(0x854D0E),
    danger: rgb(0xB91C1C),
    info: rgb(0x0369A1),
    canvas: rgb(0xDBE2EA),
    grid: rgb(0xCBD5E1),
    sheet: rgb(0xF8FAFC),
    sheet_edge: rgb(0x64748B),
    margin: rgb(0x94A3B8),
    overlay: Color::from_rgba(0.059, 0.09, 0.165, 0.35),
};

/// Part colours: Okabe–Ito based, colour-blind safe, 12 entries.
pub const PART_COLORS: [u32; 12] = [
    0xE69F00, 0x56B4E9, 0x009E73, 0xF0E442, 0x0072B2, 0xD55E00, 0xCC79A7, 0x7FB3A0, 0xB39DDB,
    0xA1887F, 0x90A4AE, 0xFFB74D,
];

/// Opacity of a gap-filler piece.
pub const FILLER_ALPHA: f32 = 0.32;
/// Outline dashes of a gap-filler piece, px.
pub const FILLER_DASH: [f32; 2] = [4.0, 3.0];

/// Fill colour of item `i`.
pub fn part_color(i: usize) -> Color {
    rgb(PART_COLORS[i % PART_COLORS.len()])
}

pub fn with_alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// The iced theme for the tokens.
pub fn iced_theme(t: &Tokens) -> Theme {
    let (bar, thumb) = (t.surface, t.surface3);
    Theme::custom_with_fn(
        if t.dark { "Nest dark" } else { "Nest light" },
        iced::theme::Palette {
            background: t.bg,
            text: t.text,
            primary: t.accent,
            success: t.success,
            warning: t.warning,
            danger: t.danger,
        },
        move |p| {
            let mut x = iced::theme::palette::Extended::generate(p);
            // scrollbars: Iced derives these from the background, which turns slate into blue
            x.background.weak.color = bar;
            x.background.strongest.color = thumb;
            x
        },
    )
}

fn border(c: Color, w: f32, r: f32) -> Border {
    Border {
        color: c,
        width: w,
        radius: Radius::from(r),
    }
}

// ---- containers ----
pub fn app_bg(t: Tokens) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(t.bg)),
        text_color: Some(t.text),
        ..container::Style::default()
    }
}

pub fn panel(t: Tokens) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(t.surface)),
        text_color: Some(t.text),
        border: border(t.border, 1.0, 0.0),
        ..container::Style::default()
    }
}

pub fn bar(t: Tokens) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(t.surface)),
        text_color: Some(t.text),
        border: Border {
            color: t.border,
            width: 1.0,
            radius: Radius::from(0.0),
        },
        ..container::Style::default()
    }
}

/// The shadow under menus. None on the processor renderer (`view.gpu = off`), which paints a
/// blurred shadow over the menu's own items.
fn float_shadow() -> Shadow {
    static SOFTWARE: LazyLock<bool> =
        LazyLock::new(|| std::env::var_os("ICED_BACKEND").is_some_and(|b| b == "tiny-skia"));
    if *SOFTWARE {
        Shadow::default()
    } else {
        Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.3),
            offset: Vector::new(0.0, 6.0),
            blur_radius: 16.0,
        }
    }
}

/// A menu or a small list floating over the window.
pub fn popup(t: Tokens) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(t.surface2)),
        text_color: Some(t.text),
        border: border(t.border, 1.0, RADIUS),
        shadow: float_shadow(),
        ..container::Style::default()
    }
}

pub fn card(t: Tokens) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(t.surface2)),
        text_color: Some(t.text),
        border: border(t.border, 1.0, RADIUS),
        ..container::Style::default()
    }
}

pub fn dialog(t: Tokens) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(t.surface)),
        text_color: Some(t.text),
        border: border(t.border, 1.0, 10.0),
        ..container::Style::default()
    }
}

pub fn overlay(t: Tokens) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(t.overlay)),
        ..container::Style::default()
    }
}

pub fn badge(bg: Color, fg: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(bg)),
        text_color: Some(fg),
        border: border(Color::TRANSPARENT, 0.0, 999.0),
        ..container::Style::default()
    }
}

pub fn tinted(t: Tokens, c: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(with_alpha(
            c,
            if t.dark { 0.14 } else { 0.10 },
        ))),
        text_color: Some(t.text),
        border: border(with_alpha(c, 0.55), 1.0, RADIUS),
        ..container::Style::default()
    }
}

pub fn toast(t: Tokens, c: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(t.surface3)),
        text_color: Some(t.text),
        border: border(with_alpha(c, 0.8), 1.0, 8.0),
        ..container::Style::default()
    }
}

pub fn drop_zone(t: Tokens, active: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(if active {
            t.accent_soft
        } else {
            with_alpha(t.surface2, 0.6)
        })),
        text_color: Some(t.text),
        border: border(if active { t.accent } else { t.border }, 1.5, 12.0),
        ..container::Style::default()
    }
}

// ---- buttons ----
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Btn {
    /// Filled accent (one per area).
    Primary,
    /// Outlined neutral.
    Secondary,
    /// No chrome until hovered (toolbars, icon buttons).
    Ghost,
    /// Destructive.
    Danger,
    /// Selected segment / toggle on.
    Selected,
}

pub fn button(t: Tokens, kind: Btn) -> impl Fn(&Theme, btn::Status) -> btn::Style {
    move |_, status| {
        let (bg, fg, bd) = match kind {
            Btn::Primary => (t.accent, t.accent_text, t.accent),
            Btn::Secondary => (t.surface2, t.text, t.border),
            Btn::Ghost => (Color::TRANSPARENT, t.text, Color::TRANSPARENT),
            Btn::Danger => (Color::TRANSPARENT, t.danger, with_alpha(t.danger, 0.5)),
            Btn::Selected => (t.accent_soft, t.accent, with_alpha(t.accent, 0.7)),
        };
        let hover_bg = match kind {
            Btn::Primary => mix(bg, Color::WHITE, 0.12),
            Btn::Danger => with_alpha(t.danger, 0.14),
            Btn::Selected => with_alpha(t.accent, 0.24),
            _ => t.surface3,
        };
        let (bg, fg) = match status {
            btn::Status::Active => (bg, fg),
            btn::Status::Hovered => (hover_bg, fg),
            btn::Status::Pressed => (mix(hover_bg, Color::BLACK, 0.12), fg),
            btn::Status::Disabled => (
                if bg == Color::TRANSPARENT {
                    bg
                } else {
                    with_alpha(t.surface3, 0.6)
                },
                t.faint,
            ),
        };
        btn::Style {
            background: Some(Background::Color(bg)),
            text_color: fg,
            border: border(
                if status == btn::Status::Disabled {
                    Color::TRANSPARENT
                } else {
                    bd
                },
                1.0,
                RADIUS,
            ),
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// A list row that behaves like a button.
pub fn row_button(t: Tokens, selected: bool) -> impl Fn(&Theme, btn::Status) -> btn::Style {
    move |_, status| {
        let bg = match (selected, status) {
            (true, _) => t.accent_soft,
            (false, btn::Status::Hovered) => t.surface2,
            _ => Color::TRANSPARENT,
        };
        btn::Style {
            background: Some(Background::Color(bg)),
            text_color: t.text,
            border: border(
                if selected {
                    with_alpha(t.accent, 0.6)
                } else {
                    Color::TRANSPARENT
                },
                1.0,
                RADIUS,
            ),
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

// ---- inputs ----
pub fn input(t: Tokens) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, status| {
        let bd = match status {
            text_input::Status::Focused { .. } => t.accent,
            text_input::Status::Hovered => t.faint,
            _ => t.border,
        };
        text_input::Style {
            background: Background::Color(if matches!(status, text_input::Status::Disabled) {
                t.surface2
            } else {
                t.bg
            }),
            border: border(bd, 1.0, RADIUS),
            icon: t.muted,
            placeholder: t.faint,
            value: t.text,
            selection: with_alpha(t.accent, 0.35),
        }
    }
}

/// Drop-down style. `shown` is the value in the box.
///
/// The CPU renderer (iced_tiny_skia 0.14) repaints only what changed, and for the text of a
/// drop-down it takes the area half a line too low: a new value left the top of the old one on
/// screen. A changed box outline is repainted whole, so the corner radius carries an invisible
/// trace of the value (ADR-082).
pub fn pick<D: std::fmt::Display>(
    t: Tokens,
    shown: Option<&D>,
) -> impl Fn(&Theme, pick_list::Status) -> pick_list::Style + use<D> {
    let radius = RADIUS + repaint_trace(shown.map(ToString::to_string).as_deref());
    move |_, status| {
        let bd = match status {
            pick_list::Status::Opened { .. } => t.accent,
            pick_list::Status::Hovered => t.faint,
            pick_list::Status::Active => t.border,
        };
        pick_list::Style {
            text_color: t.text,
            placeholder_color: t.faint,
            handle_color: t.muted,
            background: Background::Color(t.bg),
            border: border(bd, 1.0, radius),
        }
    }
}

/// Under an eighth of a pixel, different for different texts.
fn repaint_trace(shown: Option<&str>) -> f32 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    shown.hash(&mut h);
    (h.finish() % 1024) as f32 / 8192.0
}

pub fn menu(t: Tokens) -> impl Fn(&Theme) -> iced::overlay::menu::Style {
    move |_| iced::overlay::menu::Style {
        background: Background::Color(t.surface2),
        border: border(t.border, 1.0, RADIUS),
        text_color: t.text,
        selected_text_color: t.accent_text,
        selected_background: Background::Color(t.accent),
        shadow: float_shadow(),
    }
}

#[cfg(test)]
mod contrast_tests {
    use super::*;

    fn luminance(c: Color) -> f32 {
        let lin = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }

    fn ratio(a: Color, b: Color) -> f32 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// PLAN §11.9: text contrast is at least 4.5:1 (WCAG AA) in both themes.
    #[test]
    fn text_is_readable_in_both_themes() {
        for t in [DARK, LIGHT] {
            for bg in [t.bg, t.surface, t.surface2] {
                for fg in [
                    t.text,
                    t.muted,
                    t.accent,
                    t.secondary,
                    t.success,
                    t.warning,
                    t.danger,
                ] {
                    assert!(ratio(fg, bg) >= 4.5, "dark={} {fg:?} on {bg:?}", t.dark);
                }
            }
            assert!(ratio(t.accent_text, t.accent) >= 4.5, "dark={}", t.dark);
        }
    }
}

#[cfg(test)]
mod pick_tests {
    use super::*;

    #[test]
    fn a_new_value_changes_the_box_outline() {
        let radius = |shown: &str| {
            pick(DARK, Some(&shown))(&Theme::Dark, pick_list::Status::Active)
                .border
                .radius
                .top_left
        };
        assert_eq!(radius("Normal (30 s)"), radius("Normal (30 s)"));
        assert_ne!(radius("Normal (30 s)"), radius("عادي (30 ث)"));
        assert!((radius("Fast (5 s)") - RADIUS).abs() < 0.125);
    }
}
