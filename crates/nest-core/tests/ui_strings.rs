//! PLAN G12 / T3.7: no hard-coded user-visible strings in the app. Every text shown in the UI must come
//! from `en.ftl` / `ar.ftl` through `t()`.
//!
//! The check scans `crates/nest-app/src` for string literals with words in them that are passed to UI
//! widgets (`text`, `button`, `tooltip`, `title`, `placeholder`, `label`, …) or built with `format!` for
//! them. A line may opt out with a trailing `// i18n-ok: <reason>` comment (e.g. a unit symbol or a
//! file extension). Test modules, attributes and log/panic messages are not UI text.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

const UI_CALLS: &[&str] = &[
    "text(",
    "button(",
    "tooltip(",
    ".title(",
    "title(",
    ".placeholder(",
    "text_input(",
    "checkbox(",
    "toggler(",
    "label(",
    "Text::new(",
    "rich_text(",
    "span(",
];

/// Lines that are never UI text.
const NOT_UI: &[&str] = &[
    "tracing::",
    "log::",
    "info!(",
    "warn!(",
    "error!(",
    "debug!(",
    "trace!(",
    "panic!(",
    "expect(",
    "unreachable!(",
    "assert",
    "eprintln!(",
    "println!(",
    "include_bytes!(",
    "include_str!(",
    "env::var(",
    "Font::with_name(",
    "#[",
    "//",
];

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// String literals on a line (simple lexer: `"..."` with escapes; raw strings are rare in UI code).
fn literals(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.char_indices().peekable();
    while let Some((_, c)) = chars.next() {
        if c == '/' && chars.peek().is_some_and(|(_, n)| *n == '/') {
            break;
        }
        if c == '\'' {
            // char literal: skip 'x' or '\x'
            let rest: String = chars.clone().take(3).map(|(_, c)| c).collect();
            if rest.starts_with('\\') || rest.chars().nth(1) == Some('\'') {
                let n = if rest.starts_with('\\') { 3 } else { 2 };
                for _ in 0..n {
                    chars.next();
                }
            }
            continue;
        }
        if c == '"' {
            let mut s = String::new();
            let mut esc = false;
            for (_, c) in chars.by_ref() {
                if esc {
                    esc = false;
                    s.push(c);
                } else if c == '\\' {
                    esc = true;
                } else if c == '"' {
                    break;
                } else {
                    s.push(c);
                }
            }
            out.push(s);
        }
    }
    out
}

/// Words outside `{…}` placeholders: two or more letters in a row (any script).
fn has_words(s: &str) -> bool {
    let mut depth = 0;
    let mut run = 0;
    for c in s.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ if depth == 0 && c.is_alphabetic() => {
                run += 1;
                if run >= 2 {
                    return true;
                }
            }
            _ => run = 0,
        }
    }
    false
}

/// An i18n key such as `panel.library` or `setting-nest-rotation` (passed to `t`).
fn is_key(s: &str) -> bool {
    !s.is_empty()
        && !s.contains(' ')
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c))
}

fn violations(src: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut in_tests = false;
    let mut pending_ui = 0usize; // lines of a multi-line UI call still open
    for (i, raw) in src.lines().enumerate() {
        let line = raw.trim();
        if line.starts_with("#[cfg(test)]") || line.starts_with("mod tests") {
            in_tests = true;
        }
        if in_tests {
            continue;
        }
        if raw.contains("i18n-ok") {
            continue;
        }
        let ui_here = UI_CALLS.iter().any(|c| line.contains(c));
        if ui_here {
            pending_ui = 4;
        }
        let in_ui = ui_here || pending_ui > 0;
        pending_ui = pending_ui.saturating_sub(1);
        if !in_ui
            || NOT_UI
                .iter()
                .any(|n| line.starts_with(n) || line.contains(n) && *n != "//")
        {
            continue;
        }
        for lit in literals(line) {
            if is_key(&lit) || !has_words(&lit) {
                continue;
            }
            out.push((i + 1, lit));
        }
    }
    out
}

#[test]
fn the_checker_finds_hard_coded_strings() {
    let bad = r#"
        text("Hello world")
        button(text(t(l, "canvas.fit")))
        text(format!("{}: {}", t(l, "stat.sheets"), n))
        text(format!("{} sheets", n))
        text("mm") // i18n-ok: unit symbol
        tracing::info!("loaded {} parts", n);
        text(if gpu { "GPU" } else { "CPU" })
        text("—")
        text("صفيحة ٣")
    "#;
    let v: Vec<String> = violations(bad).into_iter().map(|(_, s)| s).collect();
    assert_eq!(v, ["Hello world", "{} sheets", "GPU", "CPU", "صفيحة ٣"]);
    assert!(is_key("setting-nest-rotation"));
    assert!(!has_words("{}: {:.1} {}"));
}

#[test]
fn no_hard_coded_ui_strings_in_the_app() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../nest-app/src");
    let mut files = Vec::new();
    rs_files(&root, &mut files);
    files.sort();
    let mut report = Vec::new();
    for f in &files {
        let src = std::fs::read_to_string(f).unwrap();
        for (line, lit) in violations(&src) {
            report.push(format!(
                "{}:{line}: \"{lit}\"",
                f.strip_prefix(&root).unwrap_or(f).display()
            ));
        }
    }
    assert!(
        report.is_empty(),
        "hard-coded UI strings (use t(\"key\") and add the key to i18n/en.ftl and ar.ftl, or mark a \
         non-text literal with `// i18n-ok: reason`):\n{}",
        report.join("\n")
    );
}
