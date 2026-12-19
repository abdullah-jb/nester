---
name: nest-add-feature
description: Add an optional Nest feature behind a feature flag (flag, gating, flag-off test, Features page row, PLAN §4.3 row). Use for every F-task and any optional behaviour.
---

# Add an optional feature

PLAN §4.1 rules: off = absent (R1), disabling never deletes data (R2), automatic behaviours are Auto/Ask/Off (R3), every prompt has "don't ask again" (R4).

1. **Flag**: in `crates/nest-core/src/layers.rs` add the variant to `Flag`, `Flag::ALL`, `key()`, `default_on()`, `phase()`, and a `feature(Flag::X, "features.x")` entry in `REGISTRY`. Set its phase to `V1` only when the feature ships in this build (`Flag::available()` drives the Features page).
2. **Settings of the feature**: declare them with `flagged(..., Flag::X)` so they are hidden and ignored while the flag is off (see `nest-add-setting`).
3. **Gating**:
   - Core/app code asks `Stack::flag(Flag::X)` (or the typed `AppSettings.features.x`).
   - Engine crates never read flags: `nest-core` passes `None`/off values in `NestConfig` instead (G11).
   - No button, menu, column, panel or prompt when off; no background work.
4. **Data**: turning the flag off must not delete or rewrite stored data. Stored values stay in their layer and come back when the flag is on.
5. **Prompts**: any question goes through `layers::decide(mode, prompt_id, &PromptMemory)` and offers "don't ask again".
6. **Tests**: a flag-off test proving R1 (setting hidden, code path not executed) and a test that switching off and on restores the values (R2).
7. **Docs**: row in PLAN §4.3 (owner agreement for new features), i18n keys `feature-<key>` + `feature-<key>-desc` + `feature-<key>-off` (what disappears).
