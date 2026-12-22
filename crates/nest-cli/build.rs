//! Embeds the Nester icon (and version info) into the Windows executable.
//! No effect when the target is not Windows.

fn main() {
    println!("cargo:rerun-if-changed=../nest-app/assets/icon/nester.ico");
    windows_icon("../nest-app/assets/icon/nester.ico");
}

/// Checks the target, not the build machine, so a cross build from Linux (mingw) gets the icon too.
fn windows_icon(path: &str) {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon(path);
    if let Err(e) = res.compile() {
        // Fail loudly: a silently icon-less release is worse than a clear build error.
        // The resource compiler comes with the Windows SDK (Visual Studio Build Tools).
        panic!("could not embed the Windows icon {path}: {e}");
    }
}
