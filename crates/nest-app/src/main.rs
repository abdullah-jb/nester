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
mod filler_ui;
mod i18n;
mod icon;
mod icons;
mod importer;
mod library_ui;
mod library_view;
mod machine;
mod menu;
mod paste_dialog;
mod persist;
mod presets;
mod scene;
mod settings_more;
mod settings_search;
mod sheet_canvas;
mod shortcuts;
mod table;
mod theme;
mod view;
mod widgets;
mod wizard;

use app::App;
use nest_core::settings::{AppSettings, GpuChoice, RenderQuality};

/// `view.gpu = off`: the renderer is chosen from the environment when the program starts, and safe
/// code cannot change its own environment, so run once more with the variable set. `None`: nothing
/// to do (or it could not start), carry on in this process.
fn restart_on_processor(gpu: GpuChoice) -> Option<std::process::ExitCode> {
    const BACKEND: &str = "ICED_BACKEND";
    if gpu != GpuChoice::Off || std::env::var_os(BACKEND).is_some() {
        return None;
    }
    let status = std::process::Command::new(std::env::current_exe().ok()?)
        .args(std::env::args_os().skip(1))
        .env(BACKEND, "tiny-skia")
        .status()
        .ok()?;
    Some(if status.success() {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    })
}

fn main() -> std::process::ExitCode {
    let settings = persist::load().0;
    if let Some(code) = restart_on_processor(settings.view.gpu) {
        return code;
    }
    match run(&settings) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}"); // i18n-ok: startup failure, no window to show it in
            std::process::ExitCode::FAILURE
        }
    }
}

fn run(settings: &AppSettings) -> iced::Result {
    let (w, h) = settings.layout.window;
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
        .antialiasing(settings.view.render_quality != RenderQuality::Low)
        .exit_on_close_request(false)
        .run()
}
