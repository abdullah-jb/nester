//! Window icon (title bar, taskbar, Alt+Tab). The .exe icon itself is embedded by `build.rs`.
//! Source and generator: `assets/icon/nester-logo.svg`, `tools/icons/build_icons.py`.

use iced::widget::image::Handle;
use iced::window::{Icon, icon};
use std::sync::LazyLock;

const PNG_64: &[u8] = include_bytes!("../assets/icon/png/nester-64.png");

/// Decodes the embedded 64 px logo. Returns `None` (default OS icon) if decoding fails,
/// which only happens if the embedded file is broken; the app must still start.
pub fn window_icon() -> Option<Icon> {
    let pixmap = tiny_skia::Pixmap::decode_png(PNG_64).ok()?;
    // tiny-skia stores premultiplied alpha; the window icon wants straight RGBA.
    let rgba = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    icon::from_rgba(rgba, pixmap.width(), pixmap.height()).ok()
}

/// The logo for the toolbar. Made once, so the renderer uploads it once.
pub fn logo() -> Handle {
    static LOGO: LazyLock<Handle> = LazyLock::new(|| Handle::from_bytes(PNG_64));
    LOGO.clone()
}

#[cfg(test)]
mod tests {
    #[test]
    fn embedded_icon_decodes() {
        assert!(super::window_icon().is_some());
    }
}
