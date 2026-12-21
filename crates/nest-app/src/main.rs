//! Nest desktop application (PLAN §11): import DXF parts, set quantities and rules, nest on sheets,
//! check and export. Iced 0.14 (ADR-004); the canvas runs on wgpu with the tiny-skia CPU fallback.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod dialogs;
// connected to the app together with the undo history (Phase 5); remove the allow then
#[allow(dead_code)]
mod editing;
mod i18n;
mod icons;
mod importer;
mod persist;
mod scene;
mod sheet_canvas;
mod theme;
mod tsv;
mod view;
mod widgets;

use app::App;

fn main() -> iced::Result {
    let (w, h) = persist::load().0.layout.window;
    iced::application(App::new, App::update, App::view)
        .title(App::title)
        .theme(App::theme)
        .scale_factor(App::scale)
        .subscription(App::subscription)
        .font(include_bytes!("../assets/fonts/Inter-Regular.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/Inter-SemiBold.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/NotoSansArabic-Regular.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/lucide.ttf").as_slice())
        .default_font(theme::INTER)
        .window_size(iced::Size::new(w.max(900.0), h.max(600.0)))
        .antialiasing(true)
        .run()
}
