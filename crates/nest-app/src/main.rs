//! Nest desktop application (PLAN §11): import DXF parts, set quantities and rules, nest on sheets,
//! check and export. Iced 0.14 (ADR-004); the canvas runs on wgpu with the tiny-skia CPU fallback.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod autosave;
mod batch;
mod comfort_ui;
mod dialogs;
mod editing;
mod editing_ui;
mod i18n;
mod icon;
mod icons;
mod importer;
mod library_ui;
mod library_view;
mod machine;
mod paste_dialog;
mod persist;
mod presets;
mod scene;
mod settings_more;
mod settings_search;
mod sheet_canvas;
mod theme;
mod view;
mod widgets;
mod wizard;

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
        .window(iced::window::Settings {
            size: iced::Size::new(w.max(900.0), h.max(600.0)),
            icon: icon::window_icon(),
            ..iced::window::Settings::default()
        })
        .antialiasing(true)
        .exit_on_close_request(false)
        .run()
}
