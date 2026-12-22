//! Embeds the Nester icon (and version info) into the Windows executable.
//! No effect when the target is not Windows.

fn main() {
    git_commit();
    println!("cargo:rerun-if-changed=assets/icon/nester.ico");
    windows_icon("assets/icon/nester.ico");
}

/// Checks the target, not the build machine, so a cross build from Linux (mingw) gets the icon too.
fn windows_icon(path: &str) {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon(path);
    res.set("ProductName", "Nester");
    res.set("FileDescription", "Nester");
    res.set("LegalCopyright", "Copyright (c) 2026 Abdallah");
    if let Err(e) = res.compile() {
        // Fail loudly: a silently icon-less release is worse than a clear build error.
        // The resource compiler comes with the Windows SDK (Visual Studio Build Tools).
        panic!("could not embed the Windows icon {path}: {e}");
    }
}

/// Sets `NEST_GIT_COMMIT` (short hash) for the About screen: from CI, else from git, else "unknown".
fn git_commit() {
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    for p in ["../../.git/HEAD", "../../.git/logs/HEAD"] {
        if std::path::Path::new(p).exists() {
            println!("cargo:rerun-if-changed={p}");
        }
    }
    let from_git = || {
        let out = std::process::Command::new("git")
            .args(["rev-parse", "HEAD"])
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let full = std::env::var("GITHUB_SHA")
        .ok()
        .or_else(from_git)
        .unwrap_or_default();
    let short: String = full.chars().take(8).collect();
    let shown = if short.is_empty() { "unknown" } else { &short };
    println!("cargo:rustc-env=NEST_GIT_COMMIT={shown}");
}
