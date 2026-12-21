---
name: nest-add-setting
description: Add a new setting to Nest (registry entry, default, layers, Simple/Advanced, flag, i18n, tests, PLAN §4.6 row). Use whenever a task introduces a user-tunable value.
---

# Add a setting

1. **Ask first** if the setting is not in PLAN §4.6 (CLAUDE.md: nothing outside the plan without the owner).
2. **Registry entry** in `crates/nest-core/src/layers.rs` → `REGISTRY`, in its page group:
   - `def(key, kind, default, layers, level)` or `flagged(..., Flag::X)` when it belongs to an optional feature.
   - Kind: `Bool`, `Int { min, max }`, `Float { min, max }`, `Choice(&[...])`, `Auto` (Auto/Ask/Off), `Text`, `List`.
   - Layers from the §4.6 column: `L::A`, `L::AP`, `L::APJ`, `L::APJI`, `L::MJ`, `L::M`, `L::J`, `L::I`. Presets never hold `spacing.*`.
   - Default from §4.6; use `D::Derived` only when the value is computed from other data (document how).
3. **Typed App settings**: if the GUI edits it through `crate::settings::AppSettings`, add the typed field there **and** map it in `layers::app_layer()`.
4. **Engine use**: the engine never reads settings (G11). Resolve with `Stack::resolve(key)` in `nest-core` and pass the plain value into `JobSettings`/`NestConfig`.
5. **i18n**: add `setting-<key-with-dashes>` and `setting-<key>-help` to `i18n/en.ftl` (and a line in `ar.ftl`). Keys come from `SettingDef::label_key()` / `help_key()`.
6. **Tests** in `layers.rs`: the value resolves from the right layer; with its flag off it is hidden and ignored; `registry_is_consistent` still passes.
7. **PLAN §4.6**: add the row only after the owner agreed (step 1).
