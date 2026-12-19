# CLAUDE.md — Nest (DXF nesting for laser cutting)

## What this project is
A Windows desktop application, written in Rust, that nests DXF parts on steel sheets with minimum waste. **`PLAN.md` is the single source of truth** for scope, decisions, architecture, and the task roadmap.

## Talking to the owner
- The owner writes mostly in Arabic (Levantine), sometimes in English. Reply in the owner's language (default Arabic), short and clear.
- Everything in the repository is English: code, comments, docs, commit messages.
- Ask before: adding anything that is not in `PLAN.md`, changing a settled decision (PLAN §2), or changing user-visible behavior defined in the plan.

## Before each task
1. Read PLAN §1–§4 and §6, then the sections the task refers to, then the tracker (§18).
2. Take the first unchecked task in §18, unless the owner names another one.
3. Re-read the task's deliverables and its "Done when" criteria.
4. Open question without an answer? Use the working default from PLAN §3 and make it configurable.
5. Use the skills listed in PLAN §21 at the moments listed there.

## Rules that are never broken
- **Flexibility (PLAN §4):** every optional feature has a flag; off = no UI, no processing, no prompts; disabling never deletes data; automatic behaviors are `Auto`/`Ask`/`Off`; every prompt has "don't ask again".
- **Geometry (PLAN §6.3):** original geometry (f64 mm) for export and validation; engine geometry in `i64` micrometres; angles in `i32` millidegrees; collision shapes always conservative (+5 µm SAFETY); exact validation before every export.
- **No panics on user input.** The importer reports issues; panics are bugs.
- **Engine crates** (`nest-geom`, `nest-dxf`, `nest-engine`) never depend on settings, database, or UI.
- **All UI strings** go through i18n (`en.ftl`, `ar.ftl`); all visual values come from the `theme` module (PLAN §11.9).
- **Determinism:** same input + fixed seed + iteration limit ⇒ identical output.
- **Real sample DXFs** in `testdata/dxf/real/` are not committed unless the owner agrees.

## Commands
```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo run -p nest-cli -- bench --suite quick   # after any engine change
cargo run -p nest-app --release                # the GUI
```

## Finishing a task
1. All commands above pass.
2. The task's "Done when" criteria are met.
3. Any technical decision is recorded as an ADR in `docs/DECISIONS.md`.
4. Tick the task in PLAN §18 with a one-line note (date, what was done, anything notable).
5. Commit in English, task ID first (e.g. `T1.4: DXF reader with OCS and block expansion`), and push.
6. Tell the owner, in their language: what was done, how to check it, and what comes next.

## Environment notes
- **Cloud (Linux) sessions:** all core crates build and test; the GUI crate needs the windowing/GPU/font development packages; the owner checks the GUI on Windows using the CI artifacts.
- **Windows:** `rustup` stable (MSVC) + Visual Studio Build Tools (Desktop development with C++).
