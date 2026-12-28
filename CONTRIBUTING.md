# Contributing to Nester

Bug reports, DXF files that fail to import, and pull requests are welcome.

## Reporting a problem

Open a GitHub issue with what you did, what you expected and what happened. A small DXF file that shows the
problem helps a lot. Issues are public: attach only drawings you are allowed to share.

## Sending a change

1. For anything larger than a fix, open an issue first. `PLAN.md` defines the scope.
2. Run the checks before you open the pull request:

   ```bash
   cargo fmt --all
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   cargo deny check
   ```

3. Keep to the project rules:
   - Code, comments and commit messages are in English.
   - Text shown in the UI goes through the translation files in `i18n/` (English and Arabic).
   - Bad input is reported to the user; it never causes a panic.
   - The engine crates (`nest-geom`, `nest-dxf`, `nest-engine`) do not depend on settings, database or UI.
   - New dependencies need a permissive license (`deny.toml`).

Contributions are licensed under GPL-3.0-only, the license of the project.
