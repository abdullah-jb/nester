# Nest — DXF Nesting Software for Laser Cutting: Full Implementation Plan

| | |
|---|---|
| **Plan version** | 2.0 (full review; supersedes all earlier drafts) |
| **Date** | 2026-12-19 |
| **Status** | Ready for implementation. Open questions have working defaults (§3), so no task is blocked by them |
| **Working name** | **Nest** (final product name TBD). All crates are prefixed `nest-` |
| **Companion file** | `CLAUDE.md` — working rules for Claude Code |
| **User language** | The product owner speaks Arabic (Levantine). Talk to them in Arabic; everything in the repo is in English |

---

## Table of contents
0. How to use this plan
1. Vision and principles
2. Settled decisions
3. Open questions and working defaults
4. **Flexibility: settings system and feature flags**
5. User scenarios
6. Architecture
7. DXF import in detail
8. Nesting engine in detail
9. Optional features (all behind flags)
10. Validation and export
11. User interface
12. Storage, autosave, backup
13. Performance and weak hardware
14. Testing and quality
15. Dev environment, CI, packaging, release
16. Risks
17. **Roadmap: phases, tasks, acceptance criteria**
18. **Progress tracker**
19. Out of scope
20. Glossary
21. **Claude Code skills and professional practices**

Appendix A: Edge-case checklist
Appendix B: DXF implementation notes (pitfalls)

---

## 0. How to use this plan

### 0.1 For the product owner
1. Create a **private** GitHub repository and connect it to Claude Code.
2. Put `PLAN.md` (this file) and `CLAUDE.md` in the repository root.
3. Put real sample DXF files in `testdata/dxf/real/` (now or later).
4. Start a Claude Code session: *"Read PLAN.md and CLAUDE.md and start task T0.1."*
5. In every later session: *"Continue with the next task in the plan"* (or name a task).
6. Once the UI exists, download the Windows `.exe` built by CI from GitHub, test it, and give feedback.

### 0.2 For Claude Code
- **This file is the single source of truth.** New technical decisions go to `docs/DECISIONS.md` (short ADRs). Changes to scope or behavior are edited into this file **only after the owner agrees**.
- **Before any task:** read §1, §2, §3, §4, §6, then the section(s) for the task, then §18.
- **Every task has an ID and acceptance criteria** (e.g. `T2.4`). A task is done only when its criteria hold, all tests pass, and lint is clean. Then tick it in §18.
- **Missing answer to an open question?** Use the working default from §3, make it configurable, and keep going.
- **No features outside the plan without asking.** Write suggestions down for the owner instead.
- **Every optional feature obeys §4:** it has a flag; when the flag is off the feature is invisible and inactive.
- When a spec here turns out to be wrong or impossible, stop, explain the problem to the owner, propose a fix, and update the plan after agreement.
- **Use the skills listed in §21** at the moments listed there (architecture decisions, test strategy, code review, debugging, UI/UX design, releases).

---

## 1. Vision and principles

### 1.1 Vision
A **very fast** Windows desktop program that packs DXF parts onto steel sheets with minimum waste, rotating parts by whatever angle step the user chooses. It understands old, already-arranged DXF files and can split them into parts. It gives the user **full control**: automatic when they want it, manual when they want it, and any feature can be switched off when it is not needed or gets in the way.

### 1.2 Principles (every implementation decision must respect these)
1. **Works on first launch with zero configuration:** drag files in → Nest → Export.
2. **No feature is mandatory.** Every optional feature has a flag. A disabled feature is **not shown, does not run, and asks no questions.**
3. **Every automatic behavior has three modes:** `Auto` / `Ask` / `Off`.
4. **Every prompt has "Don't ask again"**, and Settings has "Reset all prompts".
5. **Layered settings:** set once, override only where needed; each value shows where it comes from and can be reset with one click.
6. **Correctness first:** no exported file may contain overlaps. Final validation runs on the original geometry.
7. **Speed:** the UI never freezes. Heavy work runs in the background and can be cancelled at any moment.
8. **Nothing gets lost:** undo, autosave, backups, revisions, archive instead of delete.
9. **New settings never change old work:** each saved nest stores a snapshot of the settings it was made with.
10. **Respect weak hardware:** performance switches exist; the app runs without a strong GPU.
11. **Simple by default, powerful on demand:** Simple and Advanced UI modes.
12. **Engine separate from UI:** the engine is a standalone library, testable and benchmarkable on its own (and through a CLI).

---

## 2. Settled decisions

| # | Topic | Decision |
|---|---|---|
| D1 | Platform | Windows 10/11 x64, installed desktop application, fully offline. **Not a web app.** Core crates stay cross-platform (development and tests may run on Linux) |
| D2 | Language | Rust, stable toolchain, edition 2024 |
| D3 | UI toolkit | **Iced** is the first candidate; final choice made by spike T0.6 against egui. Hard requirements: correct Arabic text rendering (shaping), fast canvas rendering, editable tables |
| D4 | UI language | English primary; Arabic as a translation of strings only. The layout is **never mirrored** (stays left-to-right) |
| D5 | Machine | Laser now; wood CNC router later, through a **machine profile** abstraction that exists from day one |
| D6 | Output | DXF files. No G-code for now |
| D7 | Rotation | User-selectable: none / 90° / 10° / 5° / 1°, plus a custom step (Advanced), plus per-part overrides |
| D8 | Pre-arranged DXF files | Detected automatically; behavior per setting: split / ask / keep as one block |
| D9 | Libraries | Parts library + nests library in v1. Sheet stock and remnants in v2 |
| D10 | Storage | Local SQLite for libraries, jobs, and nests; JSON file for app-level settings |
| D11 | Flexibility | All optional features behind flags (§4) |
| D12 | Geometry | Original geometry is kept exactly as read (f64, millimetres) and used for export and validation. All engine computations use integers (`i64` micrometres). Angles are `i32` millidegrees |
| D13 | Headless | A command-line tool (`nest-cli`) for testing, benchmarking, and batch runs |

---

## 3. Open questions and working defaults

**Rule:** no work waits on these. Use the default and make it configurable.

| # | Question | Working default until answered | Affects |
|---|---|---|---|
| Q1 | Which software runs the laser (CypCut or other)? | DXF R2000, mm, each contour as a closed LWPOLYLINE with bulges, layers `CUT` and `MARK`, no sheet border, origin at bottom-left of the sheet | T0.7, T1.10 |
| Q2 | Who compensates kerf: the laser software or us? | The laser software. We export geometry unchanged; kerf is informational only | T1.10 |
| Q3 | Personal use or for sale? | Personal/internal first: no licensing system. All dependencies must still have licenses that allow commercial use (checked with `cargo-deny`) | §15 |
| Q4 | Typical job size? | Typical: up to 500 part instances (50 unique) and 20 sheets per job. The engine must cope with 5,000 instances | §13 |
| Q5 | Standard sheet sizes | 1000×2000, 1250×2500, 1500×3000, 1500×6000, 2000×4000 mm (editable list) | T3.2 |
| Q6 | Real DXF samples | Start with a synthetic corpus generated by our own tool; add real files when the owner provides them | T0.2 |
| Q7 | Final product name | "Nest" | T7.2 |
| Q8 | May real sample files be committed? | No. `testdata/dxf/real/` is git-ignored unless the owner agrees; tests on real files run locally only | T0.1 |
| Q9 | Default spacing per thickness | Part spacing = max(2 mm, thickness); edge margin = 5 mm. **Starting values the user is expected to tune** | T3.2 |

---

## 4. Flexibility: settings system and feature flags

> **Owner's requirement, in their words (translated):** "I don't want to be forced into any option or setting. I want to switch on and off features I may not need, or that get in my way instead of helping."

### 4.1 Flexibility rules (mandatory everywhere)

| Rule | Meaning in code and UI |
|---|---|
| **R1 — Off means absent** | A disabled feature has no button, menu entry, table column, panel, or prompt. It does no background work |
| **R2 — Disabling never deletes data** | Turning a feature off and on again restores everything it had |
| **R3 — Automatic behaviors are tri-state** | `AutoMode { Auto, Ask, Off }` |
| **R4 — Every prompt can be silenced** | "Don't ask again" stores the choice; Settings → "Reset all prompts" |
| **R5 — Sensible defaults** | The app is fully usable without touching any setting |
| **R6 — Everything resets** | Reset one setting, one page, or everything |
| **R7 — Settings live where they are used** | Important settings appear next to the tool that uses them, not only in a big dialog |
| **R8 — Old work is never changed by new settings** | Each nest version stores a settings snapshot |
| **R9 — Dangerous settings warn, they do not forbid** | E.g. "export even with validation errors" is allowed, but a permanent warning badge is shown while it is on |

### 4.2 Settings layers (inheritance)

```
Built-in → App → Preset → Material → Job → Item
(code)     (user    (named      (spacing &    (the     (one part
            global)  bundle)     margins)      job)     inside a job)
```

- **The most specific value wins:** Item, then Job, then Material, then Preset, then App, then Built-in.
- The **Material** layer defines only `spacing.*` keys. Presets cannot set `spacing.*`.
- **Provenance is always visible:** each setting in the UI shows a badge ("from Preset: Laser fast", "set here") and a ↺ button to return to the inherited value.
- **Sparse storage:** each layer stores only the keys it overrides, as JSON. New keys added in later versions get their defaults automatically; unknown keys are ignored and preserved.
- **Every setting is declared once** in a registry, with: key, type, default, allowed layers, Simple/Advanced, label and help (i18n keys), and the feature flag it depends on (if the flag is off, the setting is hidden and its value is ignored).

### 4.3 Feature flags

Shown on **Settings → Features**. Each row: name, one-line description, switch, and what disappears when off. Features of later phases do not appear until they exist, but the flag mechanism (one enum and one page) exists from v1.

| Flag | Default | What it enables | When off | Phase |
|---|---|---|---|---|
| `features.mirror` | OFF | Mirroring (flipping) parts | Mirror options are hidden; no part is ever mirrored | v1 |
| `features.grain` | OFF | Grain-direction constraints per part | Grain fields are hidden | v1 |
| `features.marking` | ON | Marking/engraving geometry and text (`MARK` layer) | Text and mark paths are ignored on import and not exported | v1 |
| `features.revisions` | ON | Revision history UI and "newer revision available" notices | History and notices are hidden; new jobs always use the latest revision. **Revisions are still stored internally** so old nests never change (R8) | v1 |
| `features.png_export` | ON | PNG image of each sheet (e.g. to send to the operator) | Button hidden | v1 |
| `features.manifest` | ON | CSV manifest (parts per sheet) written next to the DXFs | Not written | v1 |
| `features.live_stats` | ON | Live statistics bar | Bar hidden | v1 |
| `features.filler` | OFF | Fill leftover space with consumable parts | Filler menus, settings, and library category hidden | v2 |
| `features.part_in_part` | OFF | Nest small parts inside holes of big parts | Hidden | v2 |
| `features.multiple_results` | OFF | Keep 3 different results to compare | Single result | v2 |
| `features.flexible_qty` | OFF | Minimum and maximum quantity per item | "Max qty" column hidden | v2 |
| `features.stock` | OFF | Sheet stock and remnant inventory | Stock panel hidden; one sheet size with unlimited quantity | v2 |
| `features.clusters` | OFF | Saved groups of arranged parts | Hidden | v2 |
| `features.shape_generator` | OFF | Parametric simple shapes without CAD | Hidden | v2 |
| `features.operator_report` | OFF | PDF report for the operator | Hidden | v2 |
| `features.part_labels` | OFF | Engrave part IDs on parts | Hidden | v2 |
| `features.forbidden_zones` | OFF | Drawing forbidden zones (defects, clamps) on a sheet | Hidden | v2 |
| `features.command_palette` | OFF | Ctrl+K command palette | Hidden | v2 |
| `features.costing` | OFF | Cost and quote | Hidden | v3 |
| `features.statistics` | OFF | Monthly statistics | Hidden | v3 |

### 4.4 Automatic behaviors (`Auto` / `Ask` / `Off`)

| Key | Default | `Auto` | `Ask` | `Off` |
|---|---|---|---|---|
| `import.arranged_file` | Ask | Always split into parts | Ask with a preview | Always keep as one block |
| `import.auto_fix` | Auto | Fix and report what was fixed | List problems; the user decides per problem | Reject broken parts with a report |
| `import.dedupe_in_file` | Auto | Group identical parts as quantity | Ask | Each instance is its own part |
| `import.dedupe_library` | Ask | Link to the existing library part | Ask | Always create a new part |
| `import.sheet_border` | Ask | Drop the detected border | Ask | Treat it as a part |
| `import.open_paths` | Ask | Open paths inside parts become marking | Ask | Ignore them |
| `import.qty_from_filename` | Auto | Take quantity from the file name | Suggest; the user confirms | Do not read |
| `edit.auto_compact` | Off | Compact after each manual edit | Ask | Do nothing |
| `library.folders_as_categories` | Ask | Importing a folder with subfolders into the library creates one category per subfolder | Ask | Everything goes into the selected category |
| `filler.after_nest` | Ask | Fill the gaps as soon as a nest run finishes | Show the preview of §9.1.4; the user confirms | Only when the user clicks **Fill gaps** (requires `features.filler`) |

### 4.5 Comfort tools for settings

1. **Simple / Advanced UI mode** (`general.ui_mode`). Simple shows only: material, sheet, rotation mode, quality (Fast / Normal / Deep). Advanced shows everything. One-click toggle in the top bar.
2. **Quick bar** above the canvas with 4–6 settings. **The user chooses what is pinned** (right-click any setting → "Pin to quick bar").
3. **Presets:** e.g. "Laser – Fast", "Laser – Max quality", "Overnight". One-click switching; "Save current as preset"; export/import as `.nestpreset` files (to move between PCs).
4. **Settings window:** search box, categories, "Show advanced" switch, provenance badges, reset (one / page / all), export and import of all settings.
5. **First-run wizard (optional):** units, machine type, default sheet size, default material. "Skip" accepts the defaults; can be re-run from Settings.
6. **"Don't ask again"** on every prompt; "Reset all prompts" in Settings.
7. **Performance switches** for weak PCs (§13).
8. **Flexible layout:** panels can be shown, hidden, and resized; table columns are selectable; shortcuts are editable; the layout is remembered.

### 4.6 Settings catalogue (v1 keys)

**Layers:** A = App, P = Preset, M = Material, J = Job, I = Item. **Level:** S = Simple, Adv = Advanced.

#### General — `general.*`
| Key | Default | Layers | Level | Notes |
|---|---|---|---|---|
| `general.language` | `en` | A | S | `en` / `ar` |
| `general.units` | `mm` | A | S | `mm` / `inch` (display only; internals are always µm) |
| `general.decimals` | 2 | A | Adv | Display decimals |
| `general.theme` | `system` | A | S | `light` / `dark` / `system` |
| `general.ui_mode` | `simple` | A | S | `simple` / `advanced` |
| `general.reopen_last` | true | A | Adv | Reopen the last job on start |
| `general.autosave_interval_s` | 60 | A | Adv | 0 = off |
| `general.restore_work` | Ask | A | Adv | `Auto` restore / `Ask` / `Off`: unsaved work after a crash |
| `general.tooltips` | true | A | S | |
| `general.ui_scale` | 1.0 | A | S | 0.8–2.0, for small or high-resolution monitors |

#### Import — `import.*` (plus the tri-state keys of §4.4)
| Key | Default | Layers | Level | Notes |
|---|---|---|---|---|
| `import.default_units` | `mm` | A,P | Adv | Used when the file declares no units |
| `import.join_tolerance_mm` | 0.01 | A,P | Adv | Endpoints closer than this are merged |
| `import.gap_close_max_mm` | 0.1 | A,P | Adv | Largest gap closed automatically |
| `import.curve_tolerance_mm` | 0.01 | A,P | Adv | Max deviation when converting SPLINE/ELLIPSE to arcs |
| `import.match_tolerance_mm` | 0.05 | A,P | Adv | Max shape difference for two parts to count as identical (§7.3) |
| `import.layer_rules` | list | A,P | Adv | Ordered glob → `cut`/`mark`/`ignore`. Defaults: `*DIM*`, `DEFPOINTS`, `*TITLE*`, `*FRAME*` → ignore; `*MARK*`, `*ENGRAVE*`, `*BEND*`, `*ETCH*` → mark; everything else → cut |
| `import.hidden_layers` | `ignore` | A,P | Adv | `ignore` / `include` for off/frozen layers |
| `import.text` | `mark` | A,P | Adv | `mark` / `ignore` (requires `features.marking`) |
| `import.qty_pattern` | `(?i)[_\- ]x?(\d+)(pcs)?$` | A | Adv | Regex on the file stem |
| `import.auto_orient_split` | false | A,P | Adv | Rotate parts split from an arranged file to an upright orientation (min-area rectangle aligned) |
| `import.store_source_file` | true | A | Adv | Keep a compressed copy of the source DXF |

#### Nesting — `nest.*`
| Key | Default | Layers | Level | Notes |
|---|---|---|---|---|
| `nest.rotation` | `step90` | A,P,J,I | S | `none` / `step90` / `step10` / `step5` / `step1` / `custom` |
| `nest.rotation_custom_deg` | 15 | A,P,J,I | Adv | Used by `custom` (0.001° resolution) |
| `nest.smart_angles` | true | A,P,J,I | Adv | Add alignment angles (§8.3) |
| `nest.mirror` | false | A,P,J,I | Adv | Requires `features.mirror` |
| `nest.grain_lock` | `none` | I | Adv | `none` / `0_180` / `fixed`; requires `features.grain`; overrides rotation |
| `nest.quality` | `normal` | A,P,J | S | `fast` (5 s) / `normal` (30 s) / `deep` (180 s) / `until_stop` |
| `nest.time_limit_s` | from quality | A,P,J | Adv | Overrides the quality time |
| `nest.threads` | 0 | A | Adv | 0 = auto (logical cores − 1, min 1) |
| `nest.objective` | `fewest_sheets` | A,P,J | Adv | `fewest_sheets` / `best_remnant` / `shortest_length` |
| `nest.start_corner` | `bottom_left` | A,P,J | Adv | Any of the four corners |
| `nest.fill_direction` | `x` | A,P,J | Adv | `x` / `y` (direction in which sheets fill up) |
| `nest.last_sheet` | `compact` | A,P,J | Adv | `compact` (clean remnant) / `fill` (requires filler) / `none` |
| `nest.pair_clustering` | true | A,P,J | Adv | Pre-pair identical parts with large quantities |
| `nest.pair_min_qty` | 10 | A,P,J | Adv | Minimum quantity to try pairing |
| `nest.priority_first` | true | A,P,J | Adv | Higher-priority items go on the first sheets |
| `nest.seed` | `auto` | J | Adv | Fixed seed to reproduce a run |
| `nest.results_count` | 3 | A,P,J | Adv | Requires `features.multiple_results` |
| `nest.pip_min_hole_mm` | 50 | A,P,J | Adv | Requires `features.part_in_part`; minimum inscribed size of a usable hole |

#### Spacing — `spacing.*` (primary source: Material)
| Key | Default | Layers | Level | Notes |
|---|---|---|---|---|
| `spacing.part_mm` | max(2, thickness) | M,J | S | Minimum distance between parts |
| `spacing.edge_mm` | 5 | M,J | S | Minimum distance to the sheet edge |
| `spacing.zone_mm` | = `part_mm` | M,J | Adv | Minimum distance to forbidden zones |
| `spacing.kerf_mm` | 0.2 | M | Adv | Informational (Q2); not applied to geometry |

#### Library — `library.*` (§11.10; declared in the registry by T6.1 and T6.6)
| Key | Default | Layers | Level | Notes |
|---|---|---|---|---|
| `library.view` | `grid` | A | S | `grid` (thumbnails) / `list` (table) |
| `library.sort` | `recent` | A | S | `recent` / `name` / `code` / `size` / `most_used` |
| `library.double_click` | `add_to_job` | A | Adv | `add_to_job` / `open_editor` |
| `library.default_qty` | 1 | A | Adv | Quantity used when a part is added without typing one |

#### Filler — `filler.*` (requires `features.filler`; layers A, P, J; `filler.after_nest` is in §4.4)
| Key | Default | Notes |
|---|---|---|
| `filler.mode` | `dead_zones` | `dead_zones` (keep the useful remnant clean) / `all_free_space` (fit as many as possible) |
| `filler.min_remnant_w_mm` | 200 | A free region at least this wide… |
| `filler.min_remnant_l_mm` | 300 | …and this long counts as a useful remnant and is not filled |
| `filler.selection` | `all_matching` | `all_matching` (every active filler part that suits the material) / `chosen` (only the parts ticked for this job). New key, added by F1.2 |
| `filler.distribution` | `by_priority` | `by_priority` (finish the highest priority first) / `balanced` (take turns, so every filler part gets a share). New key, added by F1.1 |
| `filler.time_limit_s` | 10 | Time limit of one filling run. New key, added by F1.1 |
| `filler.respect_stock` | true | Do not make more than the "still needed" count of a filler part (§9.1.1) |

#### Editing — `edit.*`
| Key | Default | Notes |
|---|---|---|
| `edit.live_collision` | true | Collision feedback while dragging |
| `edit.snap` | true | Snap to edges and parts; hold Alt while dragging to bypass |
| `edit.snap_distance_px` | 8 | Snap distance in screen pixels |
| `edit.magnetic_drop` | true | A dropped part moves to the nearest valid position |
| `edit.nudge_mm` | 1 | Arrow-key step; Shift ×10, Ctrl ÷10 |
| `edit.rotate_step_deg` | 90 | Step of the R key |
| `edit.respect_rotation_rules` | true | Manual rotation limited to allowed angles; Alt overrides with a warning |

#### View — `view.*`
| Key | Default | Notes |
|---|---|---|
| `view.color_by` | `item` | `item` / `order` / `status` / `mono` |
| `view.show_ids` | true | Part numbers on the canvas |
| `view.show_spacing_halo` | false | Draw the spacing halo around parts |
| `view.show_machine_origin` | true | Origin marker on each sheet |
| `view.show_dead_zones` | false | Colour dead zones and useful remnant |
| `view.render_quality` | `auto` | `auto` / `high` / `low` |
| `view.gpu` | `auto` | `auto` / `off` (CPU rendering) |

#### Export — `export.*`
| Key | Default | Notes |
|---|---|---|
| `export.folder` | last used | |
| `export.file_pattern` | `{job}_{material}_{thk}_S{n}_x{repeat}` | Variables: `{job}` `{customer}` `{material}` `{thk}` `{n}` `{count}` `{repeat}` `{date}` |
| `export.layout` | `per_sheet` | `per_sheet` / `combined` |
| `export.dxf_version` | `R2000` | `R12` / `R2000` |
| `export.contours` | `closed_polylines` | `closed_polylines` / `lines_arcs` |
| `export.parts_as_blocks` | false | Each part as BLOCK + INSERT |
| `export.splines` | `to_arcs` | `to_arcs` / `polylines` |
| `export.text` | `keep` | `keep` / `drop` |
| `export.sheet_border` | `off` | `off` / `layer` (separate non-cut layer) |
| `export.origin` | `bottom_left` | Any of the four corners |
| `export.rotate_output` | 0 | 0 / 90 / 180 / 270 |
| `export.layer_cut` / `export.layer_mark` / `export.layer_sheet` | `CUT` / `MARK` / `SHEET` | Layer names |
| `export.overwrite` | `ask` | `ask` / `overwrite` / `rename` |
| `export.open_folder_after` | true | |

#### Validation — `validate.*`
| Key | Default | Notes |
|---|---|---|
| `validate.block_export_on_error` | true | false = warn only, with a permanent badge (R9) |
| `validate.tolerance_um` | 1 | Tolerance in micrometres |

#### Performance — `perf.*`
| Key | Default | Notes |
|---|---|---|
| `perf.shape_cache_mb` | 256 | Memory for the rotated-shape cache |
| `perf.thumbnails` | true | Generate thumbnails |
| `perf.keep_core_free` | true | Leave one core for the UI |

---

## 5. User scenarios

Each scenario is also an acceptance test (see §17). "Phase" = the phase in which the scenario must work end-to-end.

| ID | Scenario | Flow and expected behavior | Phase |
|---|---|---|---|
| S1 | **New job from files** | Drag a folder of DXFs onto the window → Import dialog shows parts, problems, auto-fixes, quantities read from file names → confirm → parts saved to library and added to the job table → pick material (spacing auto-filled) → pick rotation and quality → **Nest** → best result improves live; stop any time → validation green → **Export** DXF per sheet (+ manifest) | P4 |
| S2 | **Old arranged file** | Open a DXF containing many parts already laid out → detection: "37 parts, 5 unique, sheet border found" → per `import.arranged_file`: **Split** (5 library parts with quantities) or **Block** (one compound part) | P4 (split/block), v2 (compare) |
| S3 | **Repeat an old order** | Nests library → search by customer → open → export again, or "repeat ×3" | P6 |
| S4 | **Edit a saved nest** | Open → lock the good parts → add parts from the library → re-nest only the unlocked ones → save (new nest version; the old version stays) | P6 |
| S5 | **Last sheet half empty** | `nest.last_sheet = compact`: parts pushed to one end, remnant is a clean rectangle; or `fill` (v2): dead zones filled with filler parts | P2 (compact), v2 (fill) |
| S6 | **Part revised in library** | Old nests keep their revision. Notice "newer revision available" → "Update and re-validate" (only if `features.revisions` is on) | P6 |
| S7 | **Mixed materials in one order** | Items with different material/thickness are split into groups automatically; each group is nested separately; sheets are labelled by group | P2 / P4 |
| S8 | **Partially cut nest** | Operator cut sheets 1–2, then the order changed → mark sheets 1–2 as cut → done quantities update → re-nest the remainder | P6 |
| S9 | **Use remnants** | Stock contains remnants → the engine uses them before new sheets | v2 |
| S10 | **Weak PC** | User picks Fast quality, turns off live collision and thumbnails; the app stays responsive | P7 |
| S11 | **Beginner** | Simple mode, zero configuration: drag → Nest → Export, without opening Settings | P4 |
| S12 | **Quick job without CAD** | Shape generator: washer Ø60/Ø22 × 200 → nest | v2 |
| S13 | **Large run** | 2,000 washers + 30 big parts → pair clustering for washers; optional filler | P2 (pairs), v2 (filler) |
| S14 | **Broken DXF** | Open contour → issue list with location highlighted → auto-fix, skip the part, or cancel. The app never crashes | P4 |
| S15 | **Sheet with a defect** | Draw a forbidden zone on one sheet → re-nest that sheet around it | v2 |
| S16 | **Send the layout to the operator** | Export PNG per sheet (part IDs visible) to print or send by phone | P4 |
| S17 | **Move to a new PC** | Backup → restore library, settings, presets on the new PC | P6 |
| S18 | **Organize the library and reuse it** | Drop a folder of DXFs on the library panel → choose or create categories → parts are saved without touching the open job → rename some with `F2`, rename a group with a pattern → later: `Ctrl+L`, type `bracket x20`, `Enter` → 20 brackets are in the job | P6 |
| S19 | **Use the gaps for consumables** | Mark small parts as filler once (priority, limits, materials) → nest a job → **Fill gaps** → preview shows how many of each fit and utilization before/after → untick one part → Apply → job parts have not moved; the manifest lists the filler parts separately | v2 |

---

## 6. Architecture

### 6.1 Dependencies

Versions are those current at plan time; T0.1 pins the latest compatible versions. **Every dependency must pass `cargo-deny` license checks** (allowed: MIT, Apache-2.0, BSD-2/3, ISC, Zlib, MPL-2.0, Unicode-3.0; denied: GPL/AGPL/LGPL).

| Purpose | Crate | Version / license | Status |
|---|---|---|---|
| DXF read/write | `dxf` | 0.6 / MIT | Candidate — verified in T0.3; fallback: own ASCII DXF reader/writer |
| Polygon boolean ops and offsetting | `i_overlay` | 9.x / MIT or Apache-2.0 | Candidate — T0.4; alternative `clipper2` (0.6, wraps the C++ Clipper2 library) |
| Collision detection engine | `jagua-rs` | 2.0 / **MPL-2.0** | Candidate — T0.5; alternative: own engine (§8.4). MPL-2.0 allows commercial use; modified jagua-rs files must be published |
| Parallelism | `rayon`, `crossbeam-channel` | MIT/Apache | Chosen |
| Database | `rusqlite` (feature `bundled`) | 0.44 / MIT | Chosen |
| Serialization | `serde`, `serde_json`, `postcard`, `zstd` | MIT/Apache/BSD | Chosen |
| IDs | `uuid` (v7, time-ordered) | MIT/Apache | Chosen |
| UI | `iced` (wgpu + tiny-skia fallback) | 0.14 / MIT | Candidate — T0.6; alternative `egui` (0.38, MIT/Apache) |
| Tessellation | `lyon` | MIT/Apache | Chosen for GPU rendering |
| Spatial index (UI hit-testing) | `rstar` | MIT/Apache | Chosen |
| CPU rasterizing (PNG, thumbnails) | `tiny-skia`, `png` | BSD-3 / MIT-Apache | Chosen |
| File dialogs | `rfd` | MIT | Chosen |
| Paths | `directories` | MIT/Apache | Chosen |
| i18n | `fluent-bundle` | Apache/MIT | Chosen |
| Logging | `tracing`, `tracing-subscriber`, `tracing-appender` | MIT | Chosen |
| Errors | `thiserror` (libraries), `anyhow` (binaries) | MIT/Apache | Chosen |
| CLI | `clap` | MIT/Apache | Chosen |
| Matching | `regex`, `globset` | MIT/Apache | Chosen |
| Testing | `proptest`, `insta`, `criterion` | MIT/Apache | Chosen |
| License checks | `cargo-deny`, `cargo-about` (third-party notices) | tools | Chosen |

### 6.2 Workspace layout

```
nest/
├── Cargo.toml                 # workspace
├── rust-toolchain.toml        # pinned stable
├── deny.toml                  # license policy
├── CLAUDE.md
├── PLAN.md
├── CHANGELOG.md
├── docs/
│   ├── DECISIONS.md           # ADRs
│   └── BENCHMARKS.md          # benchmark history
├── crates/
│   ├── nest-geom/             # geometry types, transforms, predicates, arcs→polygons, offset, simplify, hull, poles, distance
│   ├── nest-dxf/              # DXF reader → PartCandidates + ImportReport; DXF writer
│   ├── nest-engine/           # shape cache, collision engine, placer, optimizer, clustering, validator
│   ├── nest-render/           # CPU rendering (PNG export, thumbnails) — shared by CLI and app
│   ├── nest-core/             # domain model, settings system, feature flags, commands/undo, job logic, stats
│   ├── nest-store/            # SQLite store actor, migrations, repositories, backup
│   ├── nest-cli/              # import / inspect / nest / render / bench / gen-corpus
│   └── nest-app/              # UI
├── i18n/
│   ├── en.ftl
│   └── ar.ftl
├── testdata/
│   ├── dxf/synthetic/         # generated, committed, each with *.expect.toml
│   ├── dxf/real/              # owner's files (git-ignored unless agreed)
│   └── bench/                 # benchmark instances (ESICUP + ours)
├── installer/                 # Inno Setup script
└── .github/workflows/         # CI
```

**Dependency direction (enforced):** `geom ← dxf ← engine ← core ← store ← app`, with `render` depending only on `geom`. `nest-geom`, `nest-dxf`, `nest-engine` must not depend on settings, database, or UI.

### 6.3 Core engineering rules

| ID | Rule |
|---|---|
| G1 | **Two geometries per part.** *Original geometry* (f64 mm, lines/arcs/text exactly as imported after unit conversion and cleanup) is used for export, validation, and display. *Collision geometry* (i64 µm polygons) is used only by the engine |
| G2 | **Collision shapes are conservative:** they always contain the original outline grown by `spacing/2 + SAFETY` (`SAFETY = 5 µm`). Arcs are polygonized on the non-material side (§8.2) |
| G3 | **Integer predicates** (orientation, intersection) use `i128` for products, so they are exact |
| G4 | **Angles** are `i32` millidegrees normalized to `[0, 360000)` |
| G5 | **One pose type and one transform function** (`Pose → Affine2`) applied to both geometries. Local origin of a part = area centroid of its outline(s). Transform order: mirror (x → −x) → rotate → translate |
| G6 | **Orientation:** outer contours CCW, holes CW (normalized at import). World is Y-up like DXF; only the renderer flips Y for the screen |
| G7 | **Validation** on original geometry is mandatory before export (§10.1) |
| G8 | **Determinism:** same input + same seed + iteration limit ⇒ identical result (tests rely on this). Time-limited runs record the seed they used |
| G9 | **No panics on user input.** Importer and engine return errors/issues. Each file import and each engine worker runs behind `catch_unwind`; a panic becomes an issue/error and is logged |
| G10 | **Units:** internal µm. Display units are only a formatting concern |
| G11 | **The engine never reads settings or flags.** `nest-core` resolves layers and flags and passes a fully resolved `NestConfig` |
| G12 | **Every user-visible string goes through i18n** (`t!("key")`), even before Arabic exists |

### 6.4 Core types (sketch — names are binding, details may evolve)

```rust
// ---------- nest-geom: original geometry (f64, millimetres) ----------
pub struct P2 { pub x: f64, pub y: f64 }
pub enum Edge {
    Line { a: P2, b: P2 },
    Arc  { c: P2, r: f64, start: f64, sweep: f64 }, // radians; sweep > 0 = CCW
}
pub struct Contour  { pub edges: Vec<Edge> }                      // closed and continuous
pub struct Island   { pub outer: Contour, pub holes: Vec<Contour> } // outer CCW, holes CW
pub struct MarkPath { pub edges: Vec<Edge>, pub closed: bool }
pub struct TextMark { pub pos: P2, pub height: f64, pub rot_deg: f64, pub text: String }
pub struct PartGeometry {
    pub islands: Vec<Island>,  // 1 for a normal part; >1 for a block (compound) part
    pub marks: Vec<MarkPath>,
    pub texts: Vec<TextMark>,
}

// ---------- nest-geom: engine geometry (i64, micrometres) ----------
pub type Um = i64;
pub type MilliDeg = i32;
pub struct IP { pub x: Um, pub y: Um }
pub struct IPoly { pub pts: Vec<IP> }                    // simple, CCW, not closed explicitly
pub struct IPolyHoles { pub outer: IPoly, pub holes: Vec<IPoly> }
pub struct IRect { pub min: IP, pub max: IP }
pub struct Circle { pub c: IP, pub r: Um }
pub struct CollisionShape {
    pub poly: IPolyHoles,   // inflated by spacing/2 + SAFETY
    pub hull: IPoly,
    pub bbox: IRect,
    pub poles: Vec<Circle>, // inscribed circles for fast rejection
    pub area: i128,
}
pub struct Pose { pub x: Um, pub y: Um, pub rot: MilliDeg, pub mirror: bool }
```

### 6.5 Engine API (sketch)

```rust
pub struct NestRequest { pub groups: Vec<GroupRequest> }   // one group per (material, thickness)
pub struct GroupRequest {
    pub group: GroupId,
    pub sheets: Vec<SheetSpec>,
    pub items: Vec<ItemSpec>,
    pub fixed: Vec<FixedPlacement>,  // locked parts: re-nest around them
    pub cfg: NestConfig,
}
pub struct SheetSpec {
    pub id: SheetSpecId,
    pub outline: IPolyHoles,         // rectangle in v1; any polygon later (remnants)
    pub forbidden: Vec<IPolyHoles>,
    pub qty: Option<u32>,            // None = unlimited
    pub cost: f64,                   // default: area
    pub priority: i32,               // e.g. remnants first
}
pub struct ItemSpec {
    pub id: ItemId,
    pub shapes: Arc<PartShapes>,     // original geometry + per-angle collision shapes (lazy, cached)
    pub qty_min: u32,
    pub qty_max: u32,                // = qty_min unless flexible quantity is on
    pub priority: i32,
    pub angles: AngleSet,            // fully resolved (mode + overrides + grain + symmetry + smart angles)
    pub mirror_allowed: bool,
}
pub struct NestConfig {
    pub spacing: Um, pub edge_margin: Um, pub zone_margin: Um,
    pub objective: Objective, pub start_corner: Corner, pub fill_dir: Axis,
    pub last_sheet: LastSheet,
    pub limits: Limits,              // time and/or iterations
    pub threads: usize,
    pub seed: Option<u64>,
    pub pair_clustering: Option<PairCfg>,
    pub part_in_part: Option<PipCfg>,
    pub results: usize,
}
pub enum EngineEvent {
    Progress { elapsed_ms: u64, iterations: u64, best: Option<Summary> },
    Improved(Arc<Solution>),
    Finished(Vec<Arc<Solution>>),    // best first
    Failed(EngineError),
}
pub struct Solution { pub groups: Vec<GroupSolution>, pub seed: u64 }
pub struct GroupSolution {
    pub sheets: Vec<SheetLayout>,    // identical layouts merged with a repeat count
    pub unplaced: Vec<Unplaced>,     // item, count, reason
    pub stats: Stats,
}
pub struct SheetLayout { pub spec: SheetSpecId, pub repeat: u32, pub placements: Vec<Placement> }
pub struct Placement { pub item: ItemId, pub pose: Pose, pub locked: bool, pub children: Vec<Placement> }
pub enum UnplacedReason { TooLargeForAnySheet, NeedsForbiddenRotation, NoSheetsLeft, SearchEnded }

pub fn run(req: NestRequest, cancel: CancelToken) -> Receiver<EngineEvent>;
pub fn improve(from: &Solution, req: NestRequest, cancel: CancelToken) -> Receiver<EngineEvent>;

/// Incremental collision index for one sheet — used by manual editing (must answer in < 1 ms typical).
pub struct LayoutIndex { /* ... */ }
impl LayoutIndex {
    pub fn new(sheet: &SheetSpec, cfg: &NestConfig) -> Self;
    pub fn insert(&mut self, key: PlacementKey, shape: &CollisionShape, pose: Pose);
    pub fn remove(&mut self, key: PlacementKey);
    pub fn collides(&self, shape: &CollisionShape, pose: Pose, ignore: &[PlacementKey]) -> bool;
    pub fn push_to_contact(&self, shape: &CollisionShape, pose: Pose, dir: Dir) -> Pose;
    pub fn nearest_free(&self, shapes: &PartShapes, near: Pose, angles: &AngleSet, radius: Um) -> Option<Pose>;
}
```

**Stats** (`Stats`): sheet count (with repeats), total sheet area, net part area (outer − holes), gross part area (outer only), net utilization, gross utilization, last-sheet used length, useful remnant area, cut length (outer + holes), pierce count (number of closed cut contours), weight (if density known). **Definitions:** utilization_net = Σ net part area / Σ full sheet area. The UI shows net utilization by default; gross is shown in the tooltip.

### 6.6 Data model and SQLite schema

IDs are UUID v7 strings. Times are ISO-8601 UTC strings. JSON columns hold sparse setting overrides. Geometry blobs are `postcard`-encoded with a leading format-version byte, then `zstd`-compressed.

```sql
CREATE TABLE meta            (key TEXT PRIMARY KEY, value TEXT NOT NULL);       -- schema_version, created_at
CREATE TABLE categories      (id TEXT PRIMARY KEY, name TEXT NOT NULL, parent_id TEXT REFERENCES categories(id));
CREATE TABLE parts (
  id TEXT PRIMARY KEY, code TEXT, name TEXT NOT NULL, category_id TEXT REFERENCES categories(id),
  tags TEXT NOT NULL DEFAULT '[]', notes TEXT NOT NULL DEFAULT '',
  current_rev INTEGER NOT NULL, archived INTEGER NOT NULL DEFAULT 0,
  is_filler INTEGER NOT NULL DEFAULT 0, filler_priority INTEGER, filler_max INTEGER,
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE TABLE part_revisions (
  part_id TEXT NOT NULL REFERENCES parts(id), rev INTEGER NOT NULL,
  geometry BLOB NOT NULL,            -- PartGeometry (original)
  shape_sig TEXT NOT NULL,           -- duplicate-detection signature
  symmetry INTEGER NOT NULL,         -- rotational symmetry order n (0 = circle)
  mirror_symmetric INTEGER NOT NULL,
  area_mm2 REAL NOT NULL, net_area_mm2 REAL NOT NULL, bbox_w_mm REAL NOT NULL, bbox_h_mm REAL NOT NULL,
  cut_length_mm REAL NOT NULL, pierces INTEGER NOT NULL,
  overrides TEXT NOT NULL DEFAULT '{}',  -- item-level setting defaults (rotation, grain, mirror…)
  thumbnail BLOB, source_name TEXT, source_blob BLOB, source_hash TEXT,
  created_at TEXT NOT NULL,
  PRIMARY KEY (part_id, rev)
);
CREATE VIRTUAL TABLE parts_fts USING fts5(name, code, tags, notes, content='parts', content_rowid='rowid'); -- kept in sync by triggers; verify FTS5 is enabled in the bundled SQLite (T3.3)
CREATE TABLE materials (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, thickness_mm REAL NOT NULL,
  density_kg_m3 REAL, price_per_kg REAL, spacing TEXT NOT NULL DEFAULT '{}',  -- spacing.* overrides
  archived INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE presets (id TEXT PRIMARY KEY, name TEXT NOT NULL, settings TEXT NOT NULL, builtin INTEGER NOT NULL DEFAULT 0);
CREATE TABLE machine_profiles (id TEXT PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL, settings TEXT NOT NULL); -- kind: laser|router
CREATE TABLE sheet_sizes (id TEXT PRIMARY KEY, width_mm REAL NOT NULL, length_mm REAL NOT NULL, label TEXT);
CREATE TABLE sheet_stock (                                    -- v2 (features.stock)
  id TEXT PRIMARY KEY, material_id TEXT NOT NULL REFERENCES materials(id), outline BLOB NOT NULL,
  width_mm REAL NOT NULL, length_mm REAL NOT NULL, qty INTEGER, is_remnant INTEGER NOT NULL DEFAULT 0,
  label TEXT, source_nest_id TEXT, created_at TEXT NOT NULL, archived INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE jobs (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, customer TEXT, due_date TEXT, notes TEXT NOT NULL DEFAULT '',
  settings TEXT NOT NULL DEFAULT '{}', created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
  archived INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE job_items (
  id TEXT PRIMARY KEY, job_id TEXT NOT NULL REFERENCES jobs(id), part_id TEXT NOT NULL REFERENCES parts(id),
  part_rev INTEGER NOT NULL, material_id TEXT REFERENCES materials(id),
  qty_min INTEGER NOT NULL, qty_max INTEGER NOT NULL, qty_done INTEGER NOT NULL DEFAULT 0,
  priority INTEGER NOT NULL DEFAULT 0, settings TEXT NOT NULL DEFAULT '{}', sort_order INTEGER NOT NULL
);
CREATE TABLE nests (
  id TEXT PRIMARY KEY, job_id TEXT NOT NULL REFERENCES jobs(id), name TEXT NOT NULL,
  status TEXT NOT NULL,                -- draft | sent | partially_cut | cut
  current_version INTEGER NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
  archived INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE nest_versions (
  nest_id TEXT NOT NULL REFERENCES nests(id), version INTEGER NOT NULL,
  settings_snapshot TEXT NOT NULL,     -- fully resolved settings used (R8)
  solution BLOB NOT NULL,              -- sheets, repeats, placements (part_id, rev, pose, locked)
  sheet_status TEXT NOT NULL DEFAULT '[]', -- per sheet: pending|cut
  stats TEXT NOT NULL, thumbnail BLOB, note TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL,
  PRIMARY KEY (nest_id, version)
);
CREATE TABLE nest_parts (nest_id TEXT NOT NULL, version INTEGER NOT NULL, part_id TEXT NOT NULL, qty INTEGER NOT NULL); -- search index
CREATE TABLE clusters (id TEXT PRIMARY KEY, name TEXT NOT NULL, content BLOB NOT NULL, thumbnail BLOB, created_at TEXT NOT NULL); -- v2
CREATE TABLE prompts_memory (prompt_id TEXT PRIMARY KEY, choice TEXT NOT NULL); -- "don't ask again"
CREATE INDEX idx_job_items_job ON job_items(job_id);
CREATE INDEX idx_nests_job ON nests(job_id);
CREATE INDEX idx_nest_parts_part ON nest_parts(part_id);
```

- **Migrations:** numbered SQL files embedded in the binary, applied in a transaction at start-up; `meta.schema_version` records the current version. A backup copy is made automatically before any migration.
- **App settings and feature flags** live in `%APPDATA%\Nest\settings.json` (easy to back up, reset, or share). Presets, materials, profiles live in the database.
- Placement data stays inside the `solution` blob; `nest_parts` exists only for searching.
- **Planned additions for the library and the filler** (new numbered migrations; the shipped `0001_initial.sql` is never edited):
  ```sql
  -- T6.6
  ALTER TABLE categories ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0;
  -- F1.2  (the existing parts.filler_max is the limit per job)
  ALTER TABLE parts ADD COLUMN filler_active INTEGER NOT NULL DEFAULT 1;       -- paused fillers keep their data
  ALTER TABLE parts ADD COLUMN filler_max_per_sheet INTEGER;                   -- NULL = no limit
  ALTER TABLE parts ADD COLUMN filler_needed INTEGER;                          -- still needed; NULL = no limit
  ALTER TABLE parts ADD COLUMN filler_materials TEXT NOT NULL DEFAULT '[]';    -- material ids; [] = any material
  CREATE TABLE job_fillers (                                                   -- per-job choice and overrides
    job_id TEXT NOT NULL REFERENCES jobs(id), part_id TEXT NOT NULL REFERENCES parts(id),
    enabled INTEGER NOT NULL DEFAULT 1, max_per_sheet INTEGER, max_per_job INTEGER,
    PRIMARY KEY (job_id, part_id)
  );
  ```

### 6.7 Threads and tasks

| Thread / pool | Owns | Communication |
|---|---|---|
| UI (Iced runtime) | App state, view models | Messages; subscriptions for task events |
| Engine runner | One nesting run; uses a rayon pool sized by `nest.threads` | `crossbeam` channel of `EngineEvent`; `Improved` throttled to ≤ 4/s and `Progress` to ≤ 10/s |
| Store actor | The single `rusqlite::Connection` (WAL mode) | Request channel with one-shot replies; every write in a transaction |
| Background pool | Import (parallel per file), thumbnails, PNG/PDF export, validation | Task manager: id, label, progress, cancel token |

**Task manager:** every background task is registered with a label, progress (0–1 or indeterminate), and a cancel token. The status bar shows running tasks; clicking one shows details and a Cancel button. Cancellation is cooperative (checked at least every 50 ms of work).

---

## 7. DXF import in detail

### 7.1 Pipeline

| # | Stage | Input → output | Key rules |
|---|---|---|---|
| 1 | **Read** | bytes → `RawDrawing` (header, layers, blocks, entities) | ASCII and binary DXF. Read `$INSUNITS`, `$ACADVER`, `$DWGCODEPAGE`. Parse errors → `IMP018` with line number |
| 2 | **Expand blocks** | INSERT/MINSERT → flat WCS entities | Recursive with transform (insertion point, base point, scale, rotation, rows/cols). Max depth 16, cycle detection (`IMP009`). **Entities on layer `0` inside a block take the INSERT's layer** |
| 3 | **Layer classification** | entities → cut / mark / ignore | `import.layer_rules` (first match wins), hidden/frozen layers per `import.hidden_layers`, text per `import.text` |
| 4 | **Convert to edges** | entities → `Edge::{Line, Arc}` in mm | Units scale; OCS → WCS (Appendix B); LWPOLYLINE/POLYLINE bulges; CIRCLE; ARC; ELLIPSE and SPLINE → arcs (biarc fitting within `import.curve_tolerance_mm`); arcs under non-uniform scale → ellipse → arcs (`IMP014`); extrusion not ±Z → skip and `IMP013`; unsupported types → counted in `IMP008` |
| 5 | **Clean** | edges → clean edges | Snap endpoints within `join_tolerance` (spatial hash); remove zero-length (`IMP005`); remove duplicates and overlapping collinear lines and coincident arcs (`IMP004`) |
| 6 | **Chain** | edges → closed contours + open paths | Node graph. Degree-2 nodes chain. Gaps ≤ `gap_close_max` are closed with a line (auto-fix, `IMP003` info). Larger gaps → `IMP003` warning with location. Nodes of degree ≠ 2 → shared edges or branches (`IMP007`) |
| 7 | **Orient and nest** | contours → containment tree | Normalize orientation. Containment by bbox pre-filter + point-in-contour test. Depth parity: even = outline of material, odd = hole. A contour inside a hole is **a separate part** (depth 2) |
| 8 | **Sheet border detection** | tree → tree without border | See §7.4. Behavior per `import.sheet_border`. When a border is removed, depths shift by −1 |
| 9 | **Part extraction** | tree → `PartCandidate`s | Each even-depth contour + its direct odd-depth children = an island. Mark paths, open paths (per `import.open_paths`) and texts lying inside an island outline (and not inside a hole) attach to that part; others → `IMP011` |
| 10 | **Self-intersection repair** | contour → valid contour | Self-intersecting contour (`IMP006`): auto-fix = boolean union outline (via the polygon library), then reported; otherwise reject the part |
| 11 | **Tiny-contour check** | parts → parts | Many tiny closed contours inside a part (typical for exploded text) → `IMP016`: ask whether they are holes or marking |
| 12 | **Arranged-file handling** | candidates → parts | If a file yields > 1 part candidate: behavior per `import.arranged_file` (split / ask / block). Block = one compound part whose `islands` hold everything |
| 13 | **Duplicates** | parts → unique parts + quantities | §7.3. Exact copies at the same location (copy-paste mistakes) → `IMP020`, removed in Auto mode |
| 14 | **Quantity from file name** | file stem → quantity | Only when the file yields exactly one unique part; otherwise ignored with an info note |
| 15 | **Units sanity** | parts → warnings | No units → `import.default_units` (`IMP001`). All parts < 2 mm or any part > 20 m → `IMP002` with a suggested scale (×25.4 or ÷25.4) |
| 16 | **Metrics** | parts → metrics | Area, net area, bbox, cut length, pierces, rotational symmetry order, mirror symmetry, thumbnail |
| 17 | **Report** | → `ImportReport` | Per file: parts, issues (code, severity, location, auto-fixed?), statistics |

### 7.2 Issue catalogue

| Code | Severity | Auto-fix | Meaning |
|---|---|---|---|
| IMP001 | info | yes | No units in file; default used |
| IMP002 | warning | suggest | Suspicious size; probably wrong units |
| IMP003 | info/warning | ≤ gap max | Open contour; gap size and location |
| IMP004 | info | yes | Duplicate or overlapping entities removed (count) |
| IMP005 | info | yes | Zero-length entities removed |
| IMP006 | error | union outline | Self-intersecting contour |
| IMP007 | warning | v1: offer Block / reject; v2: split (F12) | Shared edges (parts touching through common lines) |
| IMP008 | info | — | Unsupported entities ignored (type: count), e.g. HATCH, DIMENSION, IMAGE, REGION, 3DSOLID |
| IMP009 | error | — | Block recursion or depth > 16 |
| IMP010 | info/ask | per setting | Sheet border detected |
| IMP011 | info | — | Marking/text outside any part, ignored |
| IMP012 | warning | — | Tiny part (bbox < 3 mm): probably drawing debris |
| IMP013 | warning | skip | Non-planar entity (extrusion not ±Z) |
| IMP014 | info | yes | Arc under non-uniform scale converted via ellipse approximation |
| IMP015 | info | yes | Text decoded with fallback code page |
| IMP016 | warning | ask | Many tiny closed contours inside a part: holes or exploded text? |
| IMP017 | error | — | No usable geometry in file |
| IMP018 | error | — | File cannot be parsed (line number) |
| IMP019 | warning | — | Contour too small to cut (hole diameter < 0.5 mm), kept but flagged |
| IMP020 | warning | Auto: remove | Identical parts at the same location (double-drawn) |

Every issue carries: file, part (if any), location (point or bbox in drawing coordinates) so the UI can zoom to it.

### 7.3 Duplicate detection and symmetry

- **Sampling:** boundary points every Δ = max(0.5 mm, perimeter / 2000) along outer and hole contours.
- **Bucket key** (cheap, coarse): rounded net area (1 mm²), perimeter (0.1 mm), hole count, sorted hole areas (1 mm²). Neighbouring buckets are also compared to avoid rounding splits.
- **Exact match:** candidate alignments = min-area-rectangle orientation (4 variants) and longest-hull-edge alignment; for each, symmetric Hausdorff distance between sampled sets (grid-accelerated) ≤ 0.05 mm (`import.match_tolerance_mm`, Advanced). Match → same part; the relative transform is kept per instance.
- **Mirror images are never merged automatically.** They are stored as separate parts and linked as a "mirror pair" (the cut result differs).
- **Rotational symmetry order n:** test n ∈ {12, 8, 6, 5, 4, 3, 2} about the area centroid; the largest passing n is stored. A single full circle → n = 0 (any angle is equivalent).
- **Mirror symmetry:** test reflection across the min-area-rectangle axes and principal axes through the centroid.
- **Canonical orientation of a group:** the first instance's orientation, or upright (min-area rectangle axis-aligned) if `import.auto_orient_split` is on.

### 7.4 Sheet border detection

A depth-0 contour is a **border candidate** when: it is a rectangle (4 lines, right angles within 0.01°); it contains ≥ 2 other depth-1 contours; and those contained contours look like parts (they have their own holes, or are not all the same simple shape). Confidence increases when its size matches a standard sheet size (±1 %). **Ambiguous case:** a large rectangular part with many simple holes (perforated plate) → always *Ask* with a preview, whatever the setting. If no border is found, a later "compare with old file" (v2 F13) uses the bounding box of all parts as the old sheet.

### 7.5 What the import dialog needs (UI contract)

Per file: name, status, parts (thumbnail, generated name `stem` or `stem-01…`, size, quantity (editable), status icons), issues (click → zoom to location; per-issue Fix / Ignore), layer table (layer name, entity count, role dropdown cut/mark/ignore), units (dropdown with live size preview), mode (Split / Block) for arranged files, library-duplicate matches (Link / New part). Buttons: *Fix all*, *Import*, *Cancel*, and *Remember these layer rules* (saves them to `import.layer_rules`).

---

## 8. Nesting engine in detail

### 8.1 Run pipeline

```
resolve items (nest-core) → build PartShapes (lazy, per angle)
  → [pair clustering]           (nest.pair_clustering)
  → [part-in-part composites]   (features.part_in_part, v2)
  → constructive placement (BLF + gravity)
  → improvement loop (parallel workers)  ⟲ emits Improved events
  → sheet elimination → last-sheet strategy (compact / fill / none)
  → merge identical sheets → stats → exact validation (always)
```
Material groups are independent: run them one after another (each with all threads), report per group.

### 8.2 Shape preparation (conservative)

1. **Conservative arc polygonization** (tolerance `ARC_TOL = 10 µm`). Material is always on the **left** of the travel direction (outer CCW, holes CW). An arc's centre is on the left when `sweep > 0`. Therefore:
   - `sweep > 0` (material on the centre side): chords would cut into material → use **circumscribed** vertices. Split the arc into n sub-arcs of angle δ with `δ ≤ 2·acos(r / (r + ARC_TOL))`; vertices = start point, then for each sub-arc the tangent intersection at mid-angle and radius `r / cos(δ/2)`, then the end point.
   - `sweep < 0` (material outside the circle): chords lie on the non-material side → plain points on the arc, `δ ≤ 2·acos(1 − ARC_TOL / r)`.
2. **To integers:** round to µm (error ≤ 0.5 µm, covered by SAFETY).
3. **Inflate** the outline by `spacing/2 + SAFETY` (SAFETY = 5 µm) with round joins whose chord error ≤ 1 µm. Holes are ignored for collision when part-in-part is off.
4. **Simplify conservatively:** Douglas–Peucker with ε = min(20 µm, spacing/20), then grow by ε. The result contains the inflated shape.
5. **Surrogates:** convex hull, bbox, up to 16 poles (largest inscribed circles, polylabel-style).
6. **Rotation:** rotate the prepared base polygon, round to µm (≤ 0.71 µm error, covered by SAFETY), rebuild bbox and surrogates.
7. **Cache:** key `(part_id, rev, angle, mirror, spacing)` → `Arc<CollisionShape>`, LRU bounded by `perf.shape_cache_mb`.

Container for a sheet: sheet outline shrunk by `(edge_margin − spacing/2)` (grown if negative), minus forbidden zones grown by `(zone_margin − spacing/2)`. With these formulas the original geometries end up at least `spacing` apart and at least `edge_margin` from the sheet edge.

### 8.3 Allowed angles (resolved per item)

```
base = match rotation {
  none   => {0}
  step90 => {0, 90, 180, 270}
  step10 => {0, 10, …, 350}      step5 => {0, 5, …, 355}      step1 => {0, 1, …, 359}
  custom(s) => {0, s, 2s, … < 360}
}
if smart_angles and grain == none:
    base ∪= { α_mabr + k·90 } ∪ { α_longest_hull_edge + k·90 }   for k = 0..3
    // α = angle that makes that edge/rectangle axis-parallel to the sheet; rounded to 0.001°
match grain { 0_180 => base = {0, 180}, fixed => base = {0}, none => {} }
if symmetry n > 0: angles = { a mod (360/n) } (deduplicated);   if n == 0 (circle): angles = {0}
if mirror allowed and not mirror_symmetric: angles × {normal, mirrored}
```
Smart angles matter most for parts split from old arranged files, which may sit at arbitrary angles. The UI labels the mode e.g. "90° + smart" when smart angles add angles.

### 8.4 Collision detection

**Requirements:** test a shape at a pose against the container boundary, forbidden zones, and all placed shapes; incremental insert/remove; typical rejection ≤ 5 µs, full check ≤ 50 µs; exact (no false "free" answers).

**Option A — `jagua-rs`:** provides quadtree-based collision detection with fail-fast surrogates, strip and bin packing models, and allowed orientations. Adapter converts our µm polygons; conservativeness is preserved by SAFETY. Check its internal float precision and that results never contradict our exact validator.

**Option B — own engine:** broad phase = uniform grid over the sheet (cell ≈ median item size) storing bboxes; narrow phase = bbox overlap → pole-vs-pole overlap (certain collision) → convex hull separation by SAT (certain non-collision) → exact polygon test (edge–edge intersection with per-shape edge buckets, plus one containment test each way). All integer arithmetic.

**Decision in T0.5 (ADR-003)** by: correctness (randomized cross-check against the exact validator), speed, API fit (incremental use for editing, forbidden zones, sheet outlines with holes), and license.

### 8.5 Constructive placement (bottom-left fill with gravity)

```
construct(order, sheets):
  for inst in order:                                   # priority desc, then area desc (default)
    for sheet in open_sheets:                          # first-fit over sheets already opened
      if pose = best_pose(sheet, inst): place; continue to next inst
    open a new sheet (cheapest spec with qty left, by priority) and retry
    if it fits nowhere → unplaced(inst, reason)

best_pose(sheet, inst):
  for angle in angle_schedule(inst):                   # coarse-to-fine, §8.8
    shape = cache(inst, angle)
    for cand in candidates(sheet, shape):              # container corners, corners of placed bboxes, adaptive grid samples
      if sheet.collides(shape, cand): continue
      pose = gravity(sheet, shape, cand)               # slide toward start corner along fill axis, then the other axis; repeat until stable; binary search per slide
      score(pose)                                      # lexicographic: extent along fill axis after placement, then position on the other axis, minus a contact bonus
  return best
```
Alternative orders used by the improvement loop: bbox length desc, perimeter desc, random perturbations.

### 8.6 Improvement loop

Parallel workers (`nest.threads`), each with its own seed. Two complementary methods (workers alternate or specialize):
1. **Sequence search:** genome = instance order + preferred angle per instance; decoded by BLF. Mutations: swap, insertion move, angle change; order crossover. Small populations (20–40) per worker.
2. **Ruin and recreate on the layout:** remove a region of a sheet (random window or the k items around a random point; biased toward the last sheets) plus any unplaced items, reinsert with randomized BLF; accept improvements, and early on accept slight worsening with a simulated-annealing probability.

Workers share the global best (mutex-guarded `Arc<Solution>`), restart from it periodically, and stop on time limit, iteration limit, cancel, or (Fast quality only) no improvement for 30 % of the budget.

### 8.7 Sheet elimination and last sheet

- **Elimination:** repeatedly try to empty the last sheet: remove its items and reinsert them into earlier sheets using ruin-and-recreate neighbourhoods. Success → drop the sheet → new best.
- **`compact`:** minimize the used length L of the last sheet along the fill axis: binary search on L, restrict the container to [0, L], repack the last sheet's items. The rest of the sheet beyond L + spacing is the remnant (useful if ≥ min remnant size).
- **`fill` (v2):** compact first, then the last sheet is filled like every other sheet, following `filler.mode` (§9.1). With `compact` or `none` the last sheet gets no filler. While the filler is on for a job and the user has not set `nest.last_sheet` themselves, its value is `fill`.
- **`none`:** keep as constructed.

### 8.8 Coarse-to-fine angles (step5, step1, small custom steps)

```
coarse = allowed angles that are multiples of 15° (+ smart angles)
evaluate coarse → keep the 3 best angles
step5: evaluate allowed angles within ±7.5° of each → best
step1: then evaluate allowed angles within ±2.5° of that → best
```
In the improvement loop, angle mutations draw from the full allowed set, biased toward the current angle.

### 8.9 Pair clustering (large quantities)

For items with qty ≥ `nest.pair_min_qty`: search the best pair (A at angle a; B at a + 180° and other allowed angles, mirrored if allowed): sample relative offsets where bboxes overlap, slide B to contact, minimize the pair's convex hull area. Accept if the pair hull area < 0.95 × 2 × single hull area. Then nest ⌊q/2⌋ composites (rigid pairs; collision shape = union of both) plus the remainder as singles. Composite angles: {0, 90, 180, 270} + smart angles.

### 8.10 Objective (lexicographic, lower is better)

1. Required instances not placed (Σ qty_min shortfall, weighted by priority).
2. Total cost of used sheets (default cost = area, so mixed sheet sizes compare fairly).
3. Last-sheet metric: used length of the last sheet (`fewest_sheets`, `best_remnant`) or of the strip (`shortest_length`).
4. Compactness: sum of placement positions along the fill axis (tie-breaker).
5. (v2, flexible quantity) more optional instances placed.

### 8.11 Unplaced reasons

| Reason | Meaning | UI advice |
|---|---|---|
| `TooLargeForAnySheet` | Does not fit any sheet at any angle | "Choose a bigger sheet" |
| `NeedsForbiddenRotation` | Fits only at an angle that is not allowed | "Allow rotation X for this part" (one-click) |
| `NoSheetsLeft` | Stock exhausted (v2) | "Add sheets to stock" |
| `SearchEnded` | Time ran out with items left | "Give it more time" / "Improve" |

### 8.12 Identical sheets

Canonical hash of a sheet layout (sheet spec + sorted (item, pose) list) → equal layouts merge into one `SheetLayout` with `repeat` count. Exported once, with the repeat count in the file name.

### 8.13 Determinism

Master seed → worker seed = master + worker index. With an iteration limit the result is identical across runs and machines (ties broken by worker index). Every saved nest version stores its seed; "Re-run with same seed" is available in Advanced mode.

### 8.14 Performance tactics (checklist)

Symmetry reduction · coarse-to-fine angles · shape cache · pole and hull fast rejects · grid broad phase · parallelism at worker level only (no nested rayon inside hot loops) · conservative simplification · first-fit early exit for small items · no allocation in hot loops (reuse buffers, `SmallVec`) · every engine change benchmarked (§14.3).

---

## 9. Optional features (all behind flags)

Each feature below is invisible and inactive while its flag is off (R1). Phase tags: **v2** = after release 1.0, **v3** = later. IDs `F*` are used in the roadmap (§17).

### 9.1 F1 — Gap filler (`features.filler`, v2)

> **Owner's requirement (translated):** "We have small consumable parts we use in the shop. After the nesting is finished and packed as tightly as possible, distribute these parts in the gaps that are left, as many as fit. And I want a way to manage this."

#### 9.1.1 Filler parts
- A filler part is a **normal library part with the "Filler" mark** (`is_filler`). The mark is separate from its category, so the part keeps its own category and tags, and the same part can also be ordered as a normal job item. The library shows all marked parts in the built-in view **Filler** (§11.10.1).
- **Fields of a filler part:**

| Field | Default | Meaning |
|---|---|---|
| Active | on | Off = paused: not used, nothing lost |
| Priority | 0 | Higher is placed first |
| Max per sheet | none | Limit on one physical sheet |
| Max per job | none | Limit on the whole job, counting repeated sheets |
| Still needed | none | How many the shop still wants. Goes down when a sheet holding the part is marked **cut** (and back up if that is reverted). At 0 the part is skipped. Respected while `filler.respect_stock` is on |
| Materials | any | The materials and thicknesses it may be cut from (e.g. washers only from 3 mm steel) |

- Rotation, mirror, and grain follow the part's own overrides, as for any other part.

#### 9.1.2 Managing filler parts
- **Mark or unmark:** right-click in the library → *Use as filler*; also in the part editor and in the batch edit. Several parts can be marked at once.
- **Filler manager** (the library's *Filler* view, shown as a table): thumbnail, name, size, active, priority, max per sheet, max per job, still needed, materials. All limits are edited in place; multi-select edits many rows; drag rows to change priority. **Add filler parts** picks from the library or imports DXF files that are marked straight away.
- Unmarking removes the part from filling only. The part and its limits stay stored (R2).

#### 9.1.3 Choosing fillers for a job
- The job's **Filler panel** has a switch for this job, the fill mode (*Only dead zones* / *All free space*), and the list of filler parts that suit the job's materials, with a tick and optional limits for this job only (`job_fillers`).
- With `filler.selection = all_matching` all of them start ticked and new filler parts join automatically; with `chosen` only the ticked ones are used. A job override wins over the part's own limit, but never exceeds "still needed".

#### 9.1.4 Running it
1. It runs **after** the nest is finished and compacted: automatically, after a question, or only on request (`filler.after_nest`). It never takes part in the search, so it cannot change the sheet count, the job layout, or the unplaced list.
2. The **Fill gaps** button also works on any open or saved nest, for all sheets, the current sheet, or selected sheets, without nesting again.
3. The **preview** shows the filler parts on the canvas in their own style, the count per part, utilization before → after, and the added cut length and pierces (extra machine time). The user can untick a part, change a limit, *Apply*, or *Cancel*. Applying is one undo step.
4. **Remove filler** clears it from the sheet or the whole nest in one undo step.
5. If nothing fits, the message says why: no active filler part, none for this material, limits reached, or no gap large enough.

#### 9.1.5 Algorithm (per sheet, after compaction)
```
free     = container − union(placed inflated shapes)
useful   = the region beyond the used length along the fill axis, if ≥ min remnant width × length
fill_area = free − useful            (dead_zones)   |   free   (all_free_space)
fillers  = active ∧ ticked for the job ∧ material matches ∧ limit left
by_priority:  for filler in fillers (priority desc, area desc, id):
                  place repeatedly with BLF restricted to fill_area until it fails or a limit is reached
balanced:     loop over the same order, one placement each turn, until a full turn places nothing
```
- Job parts and locked parts are fixed obstacles; filler parts never move them. Spacing, margins, and forbidden zones apply to filler parts too.
- With `features.part_in_part` on, usable holes left empty in job parts belong to `free`.
- **Repeated sheets:** a layout with `repeat = r` is filled once for all copies, so each filler part gets at most ⌊limit left ÷ r⌋ per copy.
- **Order between sheets:** first to last, so limits are used up in a predictable way. Same input ⇒ same result (§8.13). Stopping or running out of time keeps what is already placed.
- Engine API: `GroupRequest.fillers: Vec<FillerSpec>` (shapes, angles, priority, limits), a separate entry point `fill(solution, request, cancel)`, and `Placement.filler: bool`.

#### 9.1.6 Afterwards: editing, validation, export, repeat
- **Re-nest or Improve** removes unlocked filler parts first, then `filler.after_nest` decides whether to fill again. Locked filler parts stay.
- **Manual editing:** filler parts can be moved, locked, and deleted like any other. A job part always wins: dropping it on filler parts removes those filler parts in the same undo step.
- **Validation** checks filler parts exactly like job parts (§10.1).
- **Counts:** filler parts never count as placed, remaining, or done quantities of job items, even when the same part is also a job item. Statistics show utilization for *job parts only* and *with filler*.
- **Export:** on the same cut layer as normal parts. The manifest and the operator report list them in a separate *Filler* section.
- **Saved nests:** filler parts are part of the nest version. *Repeat ×N* keeps them and warns if that exceeds "still needed".

### 9.2 F2 — Part-in-part (`features.part_in_part`, v2)
- **Approach: composite pre-nesting** (works with any collision engine).
  ```
  hosts = instances with holes whose largest inscribed circle ≥ pip_min_hole_mm
  for host in hosts (largest holes first):
      for hole in usable holes:
          container = hole shrunk by spacing/2 (+SAFETY)
          place small remaining instances into it with BLF (each guest's own allowed angles)
      host + guests = rigid composite; its collision shape = host outline shape
  identical hosts reuse the same composite while demand allows
  then nest composites and remaining items normally
  ```
- **Cut order:** a guest must be cut before the hole that surrounds it. Laser software normally cuts inner contours first; we also write guests before their host in the DXF. Confirm with the laser software (Q1).

### 9.3 F3 — Multiple results (`features.multiple_results`, v2)
Keep up to `nest.results_count` solutions that differ meaningfully (different sheet count, ≥ 1 % utilization difference, or different remnant). Show them as cards (sheets, utilization, remnant, time) side by side; the user picks one.

### 9.4 F4 — Flexible quantity (`features.flexible_qty`, v2)
Each job item has `qty_min..qty_max`. Required instances first; optional instances fill the remaining space (after compaction, before filler). Extra parts are listed as "extra" in the manifest.

### 9.5 F5 — Sheet stock and remnants (`features.stock`, v2)
- Stock of standard sheets (with quantities) and remnants per material.
- Remnants are used first (priority), then standard sheets; quantity limits are respected (`NoSheetsLeft` reason).
- When a sheet is marked **cut**, its useful remnant (if ≥ min size) is added to stock automatically with a label `R-YYYY-NNNN`; with `features.part_labels` the label can be engraved on the remnant (MARK layer).
- Remnant outlines are rectangles in v2.0 (data model already allows any polygon).

### 9.6 F6 — Shape generator (`features.shape_generator`, v2)
Parametric shapes with exact lines/arcs: rectangle (w, h, corner radius), circle, ring (Ø out, Ø in), flange (Ø out, Ø in, bolt circle, hole count, hole Ø), gusset triangle (a, b, chamfer), slot (length, width), rectangle with hole grid. Saved as normal library parts, parameters kept for later editing.

### 9.7 F7 — Fill-region and array tools (v2)
- **Fill region:** draw a rectangle or polygon on a sheet, pick a part → place as many as fit (BLF restricted to the region).
- **Array:** rows × columns (or staggered) of one part, with automatic spacing, only where collision-free.

### 9.8 F8 — Clusters (`features.clusters`, v2)
Select placements → "Save as cluster" (relative poses) → appears in the library under *Clusters* → drag into a job as a unit → nested as a rigid composite.

### 9.9 F9 — Operator report (`features.operator_report`, v2)
PDF: one page per sheet (image with part IDs, parts table, repeat count, material, thickness) plus a summary page. PDF crate chosen at that time.

### 9.10 F10 — Part labels (`features.part_labels`, v2)
Engrave part code or sequence number inside each part (TEXT on MARK layer) at the largest inscribed circle, height configurable; skipped if it does not fit.

### 9.11 F11 — Forbidden zones (`features.forbidden_zones`, v2)
Draw rectangles/polygons on a specific sheet (defects, clamps); zone margin applies; re-nest that sheet.

### 9.12 F12 — Shared-edge splitting (v2)
For files where parts touch through common lines: build a planar arrangement (split all edges at intersections, half-edge structure, extract bounded faces); faces become parts, holes by containment. Replaces the v1 behaviour of `IMP007` (Block or reject).

### 9.13 F13 — Compare with old file (v2)
For a split arranged file: old utilization (old border or bounding box) versus a fresh nest of the same parts → "you would save X % material".

### 9.14 F14 — Command palette (`features.command_palette`, v2)
Ctrl+K: fuzzy search over commands, parts, nests, settings.

### 9.15 F15 — Repeat patterns (v2)
For high-volume jobs: build one or a few sheet patterns with proportional item mixes, repeat them while demand allows, nest the remainder normally. Fewer distinct cutting programs.

### 9.16 F16 — Manufacturability warnings (v2)
Configurable rules, warnings only: minimum hole diameter relative to thickness, minimum web between contours, minimum part size (small parts may fall through the laser bed).

### 9.17 F17 — Material from names (v2)
Regex rules on file or layer names (e.g. `(\d+(\.\d+)?)\s*mm`) → thickness/material suggestion on import.

### 9.18 v3 features
- **Costing and quotes** (`features.costing`): material cost (sheets × area × thickness × density × price/kg), machine time (cut length / speed + pierces × pierce time), quote = material + time × hourly rate + margin. Cut speeds and pierce times are user-entered per material.
- **Statistics** (`features.statistics`): monthly material use, average utilization, scrap weight.
- **Order batching:** nest several jobs of the same material together; parts coloured by order.
- **Sheet-size comparison:** run the same job on several sheet sizes and compare cost/waste.
- **Router profile:** tool diameter as minimum spacing, tabs, inner-first order, small-part rules, G-code post-processors.
- **Common-line cutting**, **watch folder**, **auto-update**, **licensing** (if sold).

---

## 10. Validation and export

### 10.1 Exact validation (always runs; mandatory before export)
```
for each sheet layout:
  for each placement P (original geometry transformed, f64):
     inside sheet outline, distance to sheet boundary ≥ edge_margin − tol
     no overlap with forbidden zones, distance ≥ zone_margin − tol
  for each pair (P, Q) whose bboxes grown by spacing overlap (grid broad phase):
     if Q is a guest inside a hole of P: Q fully inside that hole, distance(Q, hole) ≥ spacing − tol
     else: no edge intersection, neither inside the other's outline, min distance ≥ spacing − tol
  quantities: placed vs required → warning if short
→ ValidationReport { errors[], warnings[] }   (kind, sheet, placements, location, measured, required)
```
Distances use closed-form segment–segment, segment–arc, and arc–arc formulas in f64; `tol = validate.tolerance_um`. Validation of 20 sheets must take < 1 s (§13). Export is blocked on errors unless `validate.block_export_on_error = false` (then a permanent warning badge is shown, R9).

### 10.2 DXF writer
- **Header:** `$ACADVER` (`AC1009` for R12, `AC1015` for R2000), `$INSUNITS = 4` (mm), `$MEASUREMENT = 1`, `$EXTMIN`/`$EXTMAX`.
- **Tables:** layers `CUT`, `MARK`, `SHEET` (names configurable; SHEET marked non-plotting where the version allows), linetype CONTINUOUS, text style STANDARD.
- **Contours:** `closed_polylines` → LWPOLYLINE (R2000) or POLYLINE/VERTEX (R12) with bulges and the closed flag; `lines_arcs` → LINE/ARC, full circles as CIRCLE.
- **Mirrored parts:** arc direction flips → bulge sign flips; ARC entities are recomputed so they stay CCW from start to end angle (DXF rule).
- **Order inside the file:** part-in-part guests before hosts; within a part, holes before the outline.
- **Text:** TEXT on MARK layer, position and rotation transformed; on mirrored parts the text stays readable (not mirrored) and a warning is shown.
- **Splines:** written as the converted arcs (`to_arcs`) or as polylines.
- **Origin and orientation:** chosen sheet corner becomes (0,0); `export.rotate_output` applied last.
- **Sheet border:** only with `export.sheet_border = layer`, on the SHEET layer.
- **Parts as blocks (option):** one BLOCK per part revision, one INSERT per placement (mirror via negative X scale).
- **Files:** name from `export.file_pattern`; one file per distinct sheet layout with `{repeat}` in the name, or one combined file with sheets side by side; overwrite policy per `export.overwrite`.
- **Manifest** (`features.manifest`): CSV with file, repeat, part code, name, quantity on sheet, material, thickness.
- **PNG** (`features.png_export`): one image per sheet, part IDs visible, ~2000 px wide.
- **Round-trip requirement:** export → re-import with our importer → identical contours within 1 µm, and the re-imported layout validates.

---

## 11. User interface

### 11.1 Main window

```
┌───────────────────────────────────────────────────────────────────────────────────┐
│ Menu · Toolbar: Import | Nest ▾(quality) | Stop | Improve | Validate | Export | ↶ ↷ │
│ Quick bar (user-pinned): Material ▾ | Sheet ▾ | Rotation ▾ | Quality ▾ | Simple/Adv │
├───────────────┬─────────────────────────────────────────────────┬─────────────────┤
│ LIBRARY       │                                                 │ PROPERTIES      │
│ [Parts][Nests]│                CANVAS (sheet)                   │ (selection,     │
│ search…       │                                                 │  sheet, job,    │
│ thumbnails    │                                                 │  provenance ↺)  │
│               ├─────────────────────────────────────────────────┤                 │
│               │ Sheet strip: [S1 87% ×3] [S2 91%] [S3 42%] …     │                 │
├───────────────┴─────────────────────────────────────────────────┴─────────────────┤
│ JOB TABLE: ● | thumb | code | name | material | qty | placed | left | prio | rot …  │
│ UNPLACED (only when not empty): item · count · reason · [fix]                       │
├───────────────────────────────────────────────────────────────────────────────────┤
│ Status: util 87.4 % | 3 sheets | 412 kg | tasks ⟳ | validation ✓ | autosave 12:41   │
└───────────────────────────────────────────────────────────────────────────────────┘
```
Every panel can be hidden, shown, and resized; the layout is remembered. Optional features add their own UI only when their flag is on.

### 11.2 Screens and dialogs
Start screen (recent jobs and nests, New job, Import, Library) · Workspace · Import dialog (§7.5) · Settings (§4.5) · Materials, presets, and machine profiles editor · Sheet sizes list · Parts library and category manager (§11.10) · Part editor (properties, overrides, revisions, preview) · Export dialog · First-run wizard · About (version, third-party licenses) · v2: Results comparison, Stock and remnants, Shape generator, Filler manager and Filler panel (§9.1).

### 11.3 Canvas
- **GPU path:** each unique (part revision, mirror) is tessellated once (`lyon`) into a vertex buffer; each placement is an instance (affine transform, colour, flags). Level of detail: parts smaller than ~3 px are drawn as boxes; labels only when large enough. Selection and collision overlays in separate passes.
- **CPU fallback** (`view.gpu = off`, or no usable GPU): cached geometry, LOD, and simplified overlays.
- **Hit-testing:** `rstar` R-tree of placement bboxes, then exact point-in-polygon.
- World is Y-up; the canvas flips Y. Machine origin marker per `view.show_machine_origin`.
- Display options per §4.6 `view.*`.

### 11.4 Editing tools and default shortcuts (all remappable)

| Action | Default |
|---|---|
| Pan / zoom / fit / zoom to selection | Middle-drag or Space+drag / wheel / `F` / `Z` |
| Select, add to selection, box select, select all on sheet | Click / Shift+click / drag on empty area / `Ctrl+A` |
| Move | Drag; arrows nudge by `edit.nudge_mm` (Shift ×10, Ctrl ÷10) |
| Push to contact | `Alt+Arrow` (slides until it touches a neighbour or the margin) |
| Rotate | `R` / `Shift+R` by `edit.rotate_step_deg`; `Ctrl+R` typed angle; rotation handle |
| Mirror (if allowed) | `M` |
| Lock / unlock | `L` |
| Remove to unplaced list | `Del` |
| Re-nest unlocked / selection / this sheet | `Ctrl+Shift+N` / context menu |
| Compact sheet | `C` |
| Move to sheet | Drag onto a sheet thumbnail |
| Swap two selected parts | `S` |
| Measure | `D` |
| Undo / redo | `Ctrl+Z` / `Ctrl+Y` |
| Save / export / nest / stop | `Ctrl+S` / `Ctrl+E` / `F5` / `Esc` |
| Library: quick add / rename | `Ctrl+L` / `F2` |
| Bypass snap and collision while dragging | hold `Alt` |

Live collision overlay (red) while dragging when `edit.live_collision` is on. Dropping a part on an invalid spot: with `edit.magnetic_drop` it moves to the nearest valid pose; otherwise it returns to where it was.

### 11.5 Job table
Virtualized and inline-editable. Columns: status, thumbnail, code, name, material, qty required, placed, remaining, (max qty), priority, rotation override, (grain), notes; the user chooses visible columns. Paste from Excel (TSV) with a column-mapping step. Multi-select batch edit. Remaining > 0 shows in red. Right-click: open part, remove, override settings, show in library.

### 11.6 Nest run experience
Nest button with quality dropdown → progress bar, elapsed time, best utilization and sheet count, live canvas update of the best layout → **Stop** keeps the best → **Improve** continues from the current result. Applying a result is one undoable command. Unplaced items appear in the Unplaced panel with reasons and one-click fixes (§8.11).

### 11.7 Undo and redo
Every change to the open job or nest is a command (`apply` / `revert`): move, rotate, mirror, lock, remove, add, apply nest result, job table edits, job/item setting overrides. A drag is merged into one command. History panel: click an entry to jump. Library operations are not part of undo; they use revisions and archive and ask for confirmation.

### 11.8 Comfort
Keyboard navigation everywhere, tooltips with shortcut hints, light/dark theme, UI scale (`general.ui_scale`, for small or old monitors), remembered window size and layout, drag-and-drop of files and folders from Windows Explorer, files passed on the command line open on start.

### 11.9 Design system (professional look and feel)
Finalized in T4.0 (`docs/design/DESIGN_SYSTEM.md`) and implemented as one `theme` module; no widget may hard-code colours, sizes, or fonts.

| Element | Rule |
|---|---|
| **Character** | A professional, calm, compact CAD tool: dense but never cramped; the canvas is the hero, the chrome stays quiet |
| **Spacing** | 4 px base grid (4, 8, 12, 16, 24, 32). Table row height 28 px. Panel padding 8–12 px |
| **Typography** | Bundled fonts so every PC looks the same: **Inter** (Latin, tabular figures for numbers) + **Noto Sans Arabic** (Arabic), both under the SIL Open Font License. Sizes 12 / 13 (default) / 14 / 16 / 20 px. Numbers always with units and tabular alignment |
| **Brand colours** | From the approved logo (ADR-021): **laser orange `#F97316`** (brand, accent), **teal `#2DD4BF`** (secondary), **dark slate `#0F172A` / `#1E293B`** (dark chrome, logo tile). Where text sits on the accent or the accent is text, use a shade that meets AA: orange `#C2410C` on light, `#FB923C` on dark; teal `#0F766E` on light, `#2DD4BF` on dark. Logo sources: `crates/nest-app/assets/icon/` |
| **Colour** | Neutral grey scale for chrome (slate family, matching the brand); one accent colour = brand orange (selection, primary buttons); semantic colours: success green, warning amber, error red, info blue. Light and dark themes. Text contrast ≥ 4.5:1 (WCAG AA) |
| **Part colours** | A 12-colour palette that stays distinguishable for colour-blind users (Okabe–Ito based) and works on light and dark sheets |
| **Icons** | One icon set only: **Lucide** (ISC license), 16 and 20 px, same stroke width everywhere; every icon button has a tooltip with its shortcut |
| **States** | Every interactive element has hover, pressed, focused (visible focus ring), and disabled states |
| **Canvas look** | Sheet: light grey with a thin border; parts: item colour fill at ~85 % with a darker outline; holes cut out; selection: accent outline with handles; collision: red fill with hatching; locked: lock badge with diagonal hatch; spacing halo: translucent; machine origin: small axis marker |
| **Feedback** | Success → short non-blocking toast; progress → status bar; problems → inline, next to their cause, with a "Show me" button that zooms to the location |
| **Error messages** | Always three parts: what happened, why, how to fix (with a button when possible). Never raw error codes alone |
| **Empty states** | Every empty panel says what to do next, with the action button (e.g. "Drag DXF files here or click Import") |
| **Confirmations** | Prefer undo over "Are you sure?". Confirm only irreversible actions (e.g. deleting a backup) |
| **Copy** | Short, consistent terms from the glossary (§20); verbs on buttons ("Import", "Nest", "Export"); sentence case |
| **Motion** | Minimal: ≤ 150 ms for panel transitions; none on canvas updates |

### 11.10 Libraries

> **Owner's requirement (translated):** "A library for the parts and a library for the finished nests, so I can add from them, or open, edit, and save back easily and quickly." "Designs are added to the library with categories, with renaming, management, and quick adding."

#### 11.10.1 Organizing parts
- **Categories** are a tree. Create, rename, reorder, and move them by drag and drop. A name is unique inside its parent. A part has **one category and any number of tags**.
- **Deleting a category never deletes parts:** its parts and subcategories move up to its parent (or to *Uncategorized*), after a confirmation that states how many are affected. **Merge into…** joins two categories.
- **Tags** can be renamed, merged, and removed everywhere at once.
- **Built-in views** above the tree: *All*, *Recently added*, *Most used*, *Uncategorized*, *Archived*, and *Filler* (only with `features.filler`). They are computed, not categories, and cannot be edited.
- **Search** covers name, code, tags, and notes as you type, in Arabic and Latin text. Filters: category (with subcategories), tag, size range, used/never used. Search and filters combine.
- **Views:** thumbnail grid or table (`library.view`), sorting (`library.sort`), a large preview on hover with size, area, and number of jobs using the part.

#### 11.10.2 Renaming and managing parts
- **Rename:** `F2` or a slow second click edits the name in place; `Enter` saves, `Esc` cancels. The code is edited the same way in the table view. Empty names are refused. A duplicate name is allowed; a duplicate code shows a warning.
- **Rename many:** find and replace, prefix/suffix, or a pattern with `{name}`, `{code}`, `{category}`, `{w}`, `{h}`, `{n}`. A before → after list is shown first; nothing changes until the user confirms.
- **What a rename does:** it changes the label only. No new revision, geometry untouched. Open jobs and saved nests show the new name because they refer to the part by ID; files already exported stay as they are.
- **Batch edit** of the selected parts: category, add/remove tags, notes, item-level overrides, archive, and the filler mark.
- **Duplicate** (a new part from the current revision) · **Replace drawing…** (imports a DXF as a new revision; old nests keep theirs) · **Export DXF** of the selected parts · **Show jobs and nests** that use the part.
- **Archive** hides a part and is reversible. **Delete permanently** is offered only in *Archived*, only for parts no job or nest uses, and asks for confirmation.

#### 11.10.3 Quick add into the library
- **Drop DXF files or folders on the library panel**, or use *Add to library*: the normal import dialog (§7.5) opens, parts are saved, and the open job is not touched. Dropping on a category puts them there; otherwise the selected category is used.
- A folder with subfolders can become categories (`library.folders_as_categories`). Known shapes follow `import.dedupe_library`.
- The import dialog has **category and tags for the whole batch**, changeable per part, and names can be edited there before saving. This also applies to files imported into a job, whose parts land in *Uncategorized* unless a category is chosen.

#### 11.10.4 Quick add from the library into a job
- **Quick add box** (`Ctrl+L`): type part of a name or code, optionally with a quantity (`bracket x20`), choose with the arrow keys, `Enter` adds it, and the box stays open for the next part.
- **Double-click** adds `library.default_qty` (or opens the editor, `library.double_click`). **Drag** one or many parts to the job table, or to the canvas once manual editing exists (T5.5). **Add to job…** on a multi-selection asks for one quantity for all, or one per part.
- The new item takes the material currently chosen in the quick bar. If the job already has the same part with the same material and settings, its **quantity increases** instead of a second row. Each add is one undo step of the job.

#### 11.10.5 Nests library
- Finished nests with thumbnail, name, customer, material, date, status, sheet count, and utilization. **Rename** (`F2`), **Duplicate**, **Archive** and **Restore** work as for parts, and nests can be grouped by customer, material, or month.
- **Open** → edit → save makes a new version of the same nest; **Save as new nest** keeps the original apart. Opening a nest never changes it.
- **Add its parts to the current job** copies the nest's job items and quantities into the open job.

---

## 12. Storage, autosave, backup

| Item | Location / behavior |
|---|---|
| Data folder | `%APPDATA%\Nest\` (via `directories`) |
| Library and work | `library.sqlite` (WAL, `foreign_keys=ON`) |
| App settings and flags | `settings.json` (written atomically: temp file + rename) |
| Save | `Ctrl+S` writes the job and a **new nest version**; autosave never creates versions |
| Autosave | Every `general.autosave_interval_s` and after each nest run: the open job's working state → `recovery\<job_id>.json.zst` (atomic write). On start, a recovery file newer than the saved state → "Restore / Discard" |
| Backups | Daily automatic `VACUUM INTO backups\library-YYYYMMDD.sqlite`, keep the last 14; always before a migration; "Backup now" and "Restore from backup" in the menu |
| Packages | `.nestpkg` (zip: manifest JSON, parts, job, nest versions) to move a job between PCs (T6.5) |
| Single instance | A second launch shows a message and focuses the running window (file forwarding is v1.x) |
| Integrity | `PRAGMA integrity_check` in the background once a week; problems → message + offer to restore a backup |
| Logs | `logs\` rolling daily files, kept 14 days |

---

## 13. Performance and weak hardware

**Reference PC:** 4-core CPU (2018 or newer), 8 GB RAM, integrated GPU. **Minimum PC:** 2 cores, 4 GB RAM, no usable GPU (CPU rendering).

| Operation | Target (reference PC) |
|---|---|
| Cold start | ≤ 2 s |
| Import 100 typical DXF files | ≤ 3 s |
| First complete result (500 instances, 50 unique, 90°) | ≤ 2 s; Fast quality finishes in 5 s |
| Validation of 20 sheets | ≤ 1 s |
| Export of 20 sheets (DXF + manifest) | ≤ 1 s |
| Canvas pan/zoom | 60 fps with 10,000 placements (GPU); ≥ 30 fps with 2,000 placements (CPU fallback) |
| Drag feedback (collision check + redraw) | ≤ 16 ms |
| Library search, 10,000 parts | ≤ 100 ms |
| UI thread | Never blocked > 50 ms; any work > 10 ms goes to the background |
| Memory (typical job) | ≤ 1 GB; shape cache bounded by `perf.shape_cache_mb` |

**Quality targets:** v1 utilization ≥ Deepnest at equal time on our corpus (measured and recorded in `docs/BENCHMARKS.md`). After v1, no engine change may lower the quick-suite average utilization by more than 0.3 % at equal iterations without an explicit, recorded reason.

**Weak-PC switches** (all in Settings → Performance and View): quality preset, thread count, `view.gpu = off`, `view.render_quality = low`, `perf.thumbnails = off`, `edit.live_collision = off`, `perf.shape_cache_mb`. The rotation dropdown marks fine modes as slower ("×9", "×18", "×90" relative cost).

---

## 14. Testing and quality

### 14.1 Test layers
| Layer | What | Tools |
|---|---|---|
| Unit | Geometry predicates, transforms, polygonization, offsets, distances, DXF primitives, settings resolution, commands | `cargo test`, `proptest` |
| Golden import | Every corpus file → `ImportReport` snapshot + key numbers in `*.expect.toml` (parts, holes, units, issue codes) | `insta` |
| Engine properties | Random instances → validator passes; same seed + iteration limit → identical output; cancel → returns best quickly | `proptest` |
| Round-trip | Export → re-import → identical contours within 1 µm; re-imported layout validates | |
| Store | Migrations from every past schema version; backup/restore; integrity | |
| End-to-end (headless) | S1 without UI: import → job → nest → save → reload → export → validate | |
| UI | View-model logic tested headless; visual checks by the owner on Windows builds | |
| Flags | For every feature flag: with the flag off, its UI is absent and its code path is not executed (R1) | |

### 14.2 Synthetic corpus (`nest-cli gen-corpus`)
Generates one DXF per edge case in Appendix A (open gaps, duplicates, OCS arcs, nested and mirrored blocks, MINSERT, splines, ellipses, inch units, arranged file with border, common-line file, exploded text, perforated plate, marking text, layer rules, R12 and R2000), each with its `*.expect.toml`. Real files in `testdata/dxf/real/` get the same treatment locally.

### 14.3 Benchmarks (`nest-cli bench`)
- **Suites:** `quick` (a few instances, iteration-limited → deterministic, runs in CI) and `full` (manual or nightly).
- **Instances:** ESICUP academic nesting instances (albano, dagli, fu, jakobs, mao, marques, shapes, shirts, swim, trousers; public JSON versions exist, e.g. in the jagua-rs repository assets) converted to our format, plus jobs built from our corpus.
- **Output:** JSON/CSV per instance (mode, utilization, sheets or length, time) appended to `docs/BENCHMARKS.md` with date and commit.

### 14.4 Fuzzing (v1.x)
`cargo-fuzz` target on the DXF reader (Linux). The importer must never panic.

### 14.5 CI gates
`cargo fmt --check` · `cargo clippy --workspace --all-targets -- -D warnings` · `cargo test --workspace` (Linux and Windows) · `cargo deny check` · quick benchmark report (regression = warning) · hard-coded UI string check (G12) · line coverage of `nest-geom`, `nest-dxf`, `nest-engine`, `nest-core` measured with `cargo-llvm-cov` (target ≥ 80 %, reported as a warning).

### 14.6 Definition of done (every task)
Code + tests · acceptance criteria met · lint clean · new decisions recorded as ADRs · i18n keys for any new UI text · feature flags respected · §18 ticked with a one-line note · committed and pushed.

---

## 15. Dev environment, CI, packaging, release

### 15.1 Development machines
- **Windows (owner PC or Claude Code on Windows):** `rustup` (stable, MSVC target), Visual Studio Build Tools (Desktop development with C++), Git. Run the app with `cargo run -p nest-app --release`.
- **Linux (cloud Claude Code sessions):** every crate except `nest-app` builds and tests normally. `nest-app` needs the windowing/GPU/font development packages listed by the UI toolkit's documentation (installed in T0.1). The GUI is verified by the owner on Windows using CI artifacts.

### 15.2 GitHub Actions
- `ci.yml` (push, PR): Ubuntu — fmt, clippy, test, deny, quick bench; Windows — test, build release `nest-cli.exe` and `nest-app.exe`, upload as artifacts.
- `bench.yml` (manual/nightly): full benchmark suite.
- `release.yml` (tag `v*`): build installer and portable zip, create a draft GitHub Release.

### 15.3 Versioning
SemVer. `CHANGELOG.md` (Keep a Changelog style). About dialog shows version and git commit.

### 15.4 Packaging
Inno Setup script `installer/nest.iss`: installs to Program Files, Start-menu shortcut, optional desktop icon, `.nestpkg` file association; the uninstaller keeps user data unless the user asks to remove it. Also a portable zip. Third-party license notices generated by `cargo-about`. Code signing only if the product is sold (Q3).

### 15.5 Release checklist (v1.0)
All P0–P7 tasks done · v1 scenarios pass on the owner's PC · benchmarks recorded · installer tested on clean Windows 10 and 11 · backup/restore tested · exported files opened in the laser software · user guide (EN + AR) · changelog · tag `v1.0.0`.

### 15.6 After release
Bugs and requests in GitHub Issues · patch releases (`v1.0.x`) · the owner orders the v2 backlog.

---

## 16. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| Engine slower or weaker than expected | High | Spike T0.5 decides with numbers; pluggable collision engine; benchmark gate |
| Real-world DXF files are messy | High | Synthetic corpus from day one; real files added as soon as available; auto-fix with reports; fuzzing |
| Overlap in cut parts due to approximation | Very high | Conservative shapes (G2), integer engine, exact validation on original geometry before every export |
| Feature creep | Medium | Phases; flags; "no features outside the plan" rule |
| UI toolkit limits (Arabic, canvas speed, tables) | Medium | Spike T0.6; UI isolated in `nest-app`; egui fallback |
| Export not accepted by the laser software | High | Q1 + spike T0.7 early; flexible export settings |
| Development on Linux, product on Windows | Medium | Cross-platform core; Windows CI builds; owner tests artifacts |
| Old workshop PCs | Medium | CPU fallback renderer; performance switches; minimum-PC test in T7.1 |
| Toolkit API churn (Iced releases) | Low–medium | Pin versions; upgrade deliberately |
| MPL-2.0 obligations (jagua-rs) | Low | Use unmodified, or publish modified jagua-rs files; listed in third-party notices |
| Data loss (crash, power cut) | High | Autosave, recovery, atomic writes, daily backups, migrations with backup |

---

## 17. Roadmap: phases, tasks, acceptance criteria

> Work strictly in order unless the owner says otherwise. One task per commit (or small PR). Each phase ends with an owner check where marked 👤.

### Phase 0 — Foundation and spikes

| Task | Deliverables | Done when |
|---|---|---|
| **T0.1** Repository scaffold and CI | Workspace with all crates (empty, documented), `rust-toolchain.toml` (current stable, pinned), `deny.toml`, `.gitignore` (`target/`, `testdata/dxf/real/*`, `*.sqlite`), `CLAUDE.md`, `docs/DECISIONS.md` (ADR-000 = decisions D1–D13), `docs/BENCHMARKS.md`, `CHANGELOG.md`, `LICENSE` (proprietary placeholder until Q3), `ci.yml` | Build and tests pass locally and in CI on Ubuntu and Windows; `cargo deny check` passes |
| **T0.2** Minimal corpus generator | `nest-cli gen-corpus` writing ~15 DXFs (simple parts, holes, arcs, bulges, inch units, arranged file with border, open gap, duplicates) with `*.expect.toml` | Files generated and committed; each expectation documented |
| **T0.3** Spike: DXF reading | Read corpus (and real files if present) with `dxf`; coverage table (entities, OCS, bulges, blocks, splines, binary DXF, encodings) | ADR-001: use `dxf` or write own reader |
| **T0.4** Spike: polygon operations | `i_overlay` vs `clipper2`: round-join offset, union, difference on 1,000 random polygons; speed and validity | ADR-002 |
| **T0.5** Spike: collision engine | Minimal BLF with (a) jagua-rs, (b) own grid + SAT + exact checks; 3 ESICUP instances + 2 corpus jobs at 90° and 10°; utilization, speed, cross-check against a simple exact checker, API fit | ADR-003 with numbers |
| **T0.6** Spike: UI toolkit | Iced prototype: panels; canvas with 50,000 instanced polygons (pan/zoom); Arabic label; virtual table with 1,000 editable rows; CPU fallback. If a hard requirement fails, same prototype in egui | 👤 Owner runs the Windows build and reports; ADR-004 |
| **T0.7** Spike: export compatibility | Sample sheets: R12 and R2000; closed polylines vs lines/arcs; text; mirrored parts | 👤 Owner opens them in the laser software; ADR-005 confirms export defaults |

### Phase 1 — Geometry and DXF (`nest-geom`, `nest-dxf`, `nest-render`)

| Task | Deliverables | Done when |
|---|---|---|
| **T1.1** Geometry core | Types of §6.4; `Pose → Affine2`; orientation normalization; area, centroid, and bbox with arcs; point-in-contour; exact integer predicates (`i128`) | Unit + property tests (transform round-trip, mirror flips orientation, arc areas) |
| **T1.2** Conservative polygonization | §8.2 step 1, both arc cases | Property test: no sampled point of the original material lies outside the polygon; deviation ≤ `ARC_TOL` |
| **T1.3** Offset, simplify, surrogates, distances | Inflate (round joins ≤ 1 µm chord error), conservative simplification, hull, poles, segment/arc distance functions | Property tests: inflated shape contains every sampled point within spacing/2; simplified ⊇ original; distances match brute force within 1 µm |
| **T1.4** DXF reader | §7.1 stages 1–4 (incl. layer-0 rule, MINSERT, OCS, splines/ellipses → biarcs, units, encodings, text) | Whole corpus parses; dedicated OCS and mirrored-insert tests; spline deviation within tolerance |
| **T1.5** Clean and chain | Stages 5–6 with issues | Corpus expectations for gaps, duplicates, zero-length met; snapshots |
| **T1.6** Containment and part extraction | Stages 7, 9, 10, 11 (marks/text attachment, self-intersection repair, tiny contours) | Corpus files with holes, parts-in-holes, marks correct |
| **T1.7** Arranged files and borders | Stages 8, 12, 13, 14, 15 | Arranged file split counts correct; border detected; perforated plate → Ask |
| **T1.8** Signatures, duplicates, symmetry | §7.3 | Rotated copies grouped; mirror copies linked, not merged; symmetry orders: rectangle 2, square 4, hexagon 6, circle 0, L-shape 1 |
| **T1.9** Import report and CLI | Complete issue catalogue; `nest-cli import <paths> [--json]` | Every IMP code triggered by at least one corpus file; readable CLI output |
| **T1.10** DXF writer | §10.2 (mirrored arcs, text, layers, versions, origin, output rotation, blocks option, manifest) | Round-trip passes for the whole corpus in R12 and R2000 |
| **T1.11** Rendering | `nest-render`: sheet PNGs and part thumbnails; `nest-cli render` | Images generated for corpus |
| **T1.12** Exact validator | §10.1 with report | All hand-made violation cases detected; valid layouts pass; tolerance respected |

### Phase 2 — Nesting engine (`nest-engine`)

| Task | Deliverables | Done when |
|---|---|---|
| **T2.1** Shapes and cache | `PartShapes`, per angle/mirror collision shapes, bounded LRU | Hit/miss tests; memory bound respected |
| **T2.2** Collision engine | Per ADR-003; `LayoutIndex` API (§6.5); container with margins and forbidden zones | 100,000 random queries cross-checked with the validator: zero false "free"; speed recorded |
| **T2.3** Angle sets | §8.3 | Tests for every mode, grain, symmetry reduction, smart angles, mirror |
| **T2.4** Constructive placement | §8.5 on one sheet | Valid layouts on corpus; deterministic |
| **T2.5** Multi-sheet and groups | Sheet opening, material groups (S7), locked placements, identical-sheet merge | Grouping test; locked parts untouched; repeat counts produced |
| **T2.6** Objective, stats, reasons | §8.10, §8.11, Stats of §6.5 | Unit tests per reason; stats equal hand calculations |
| **T2.7** Improvement loop | §8.6: workers, seeds, limits, cancel, events, determinism | Iteration-limited runs identical; cancel returns best within 100 ms; utilization better than constructive on quick suite |
| **T2.8** Sheet elimination and last sheet | §8.7 (`compact`, `none`) | Sheet count reduced where possible on bench; remnant length reported |
| **T2.9** Coarse-to-fine angles | §8.8 | step1 runtime ≤ 3× step90 at equal or better utilization on quick suite (target; record result) |
| **T2.10** Pair clustering | §8.9 | High-quantity instances equal or better; switchable |
| **T2.11** CLI nesting and benchmarks | `nest-cli nest` (folder of DXFs → validated DXF sheets + PNGs + manifest), `nest-cli bench`, baseline in `docs/BENCHMARKS.md`, CI quick bench, `nest-quick.bat` (drag a folder onto it) | 👤 **Milestone M1:** owner nests real files with the CLI and checks the DXFs on the laser |

### Phase 3 — Core model and storage (`nest-core`, `nest-store`)

| Task | Deliverables | Done when |
|---|---|---|
| **T3.1** Settings system | §4.2–§4.6: registry, typed keys, layers, provenance, sparse JSON, presets, flags, `AutoMode`, prompt memory | Tests: precedence, hidden-when-flag-off, unknown keys preserved, reset at every level |
| **T3.2** Domain model and default data | Materials (steel, stainless, aluminium; common thicknesses; densities; spacing per Q9), sheet sizes (Q5), presets (Fast, Normal, Max quality, Overnight), laser machine profile | Defaults load into an empty database |
| **T3.3** Store | Schema §6.6, migrations, repositories, FTS search, blobs, thumbnails, source files | CRUD tests; search of 10,000 parts < 100 ms; migration from empty; integrity check |
| **T3.4** Commands and undo | §11.7 | Property test: apply then revert restores state for every command; drag merging |
| **T3.5** Tasks and actors | Task manager, store actor, engine runner (§6.7) | Cancellation tests; callers never block |
| **T3.6** Autosave, recovery, backups, single instance | §12 | Killed-process test restores work; backup/restore test |
| **T3.7** i18n and units | Fluent; `en.ftl` complete; `ar.ftl` skeleton; unit formatting | CI check finds no hard-coded UI strings; formatting tests |
| **T3.8** Logging and crash handling | Rolling logs, panic hook, problem-report bundle (logs + settings + optional DXF) | A panic in a worker is logged and reported without closing the app |
| **T3.9** Headless end-to-end | S1 without UI | Passes in CI |

### Phase 4 — User interface v1 (`nest-app`)

| Task | Deliverables | Done when |
|---|---|---|
| **T4.0** UX design pass | `docs/design/DESIGN_SYSTEM.md` (finalizes §11.9: tokens, palette, fonts, icons, states); clickable HTML mockups of 5 screens (Start, Workspace with canvas and job table, Import dialog, Settings → Features, Export dialog) in light and dark themes, published for the owner to review; a design-critique pass on the mockups (§21) | 👤 Owner approves the mockups; the Iced `theme` module spec is derived from the tokens |
| **T4.1** App shell | Window, theme, UI scale, panels (show/hide/resize, remembered), start screen, menus, shortcut registry, file drag-and-drop, command-line files, Simple/Advanced switch | Owner can open, arrange, and close the app; layout persists |
| **T4.2** Canvas | GPU instanced renderer, CPU fallback, LOD, pan/zoom, sheet strip, display options (§11.3) | 👤 60 fps with 10,000 placements on the reference PC; ≥ 30 fps with 2,000 on fallback |
| **T4.3** Import dialog | §7.5 | S2 (split and block) and S14 work |
| **T4.4** Job table | §11.5 | Inline edit, TSV paste, batch edit, counters |
| **T4.5** Settings UI | Quick bar with pinning, settings window (search, advanced, provenance, reset, export/import), presets, Features page, first-run wizard, "Reset all prompts" | Every v1 setting reachable; flags hide their UI (R1) |
| **T4.6** Nest run experience | §11.6 + Unplaced panel with one-click fixes | Live updates, Stop, Improve, undoable result |
| **T4.7** Validation and export UI | Validation panel (click → zoom), export dialog, PNG, manifest | S16 works; export blocked on errors per setting |
| **T4.8** Editors | Materials, presets, machine profile, sheet sizes | Changes apply through the settings layers |
| **Phase gate** | | 👤 S1, S2, S7, S11, S14, S16 pass on the owner's Windows PC |

### Phase 5 — Manual editing

| Task | Deliverables | Done when |
|---|---|---|
| **T5.1** Selection and properties | Click, Shift, box, select all; properties panel for placements | |
| **T5.2** Move, nudge, rotate, mirror | Keys, handle, typed angle; `edit.respect_rotation_rules` with Alt override | |
| **T5.3** Live collision and snapping | Overlay, snapping, Alt bypass, both switchable | Drag feedback ≤ 16 ms with 500 parts on the sheet |
| **T5.4** Push to contact | `Alt+Arrow` via `LayoutIndex::push_to_contact` | Stops exactly at spacing distance (validator passes) |
| **T5.5** Magnetic drop | From library and Unplaced list via `nearest_free` | |
| **T5.6** Lock and partial re-nest | Lock/unlock; re-nest unlocked, selection, or one sheet; add parts to an existing nest | Locked parts never move |
| **T5.7** Sheet operations | Move between sheets, swap, compact sheet, remove to unplaced, lock a whole sheet | |
| **T5.8** Measure and history | Measure tool; history panel | |
| **Phase gate** | | 👤 Every edit is undoable; validation stays correct; owner usability check |

### Phase 6 — Libraries

| Task | Deliverables | Done when |
|---|---|---|
| **T6.1** Parts library panel | §11.10.1 browsing: FTS search, filters, sorting, grid and table views, built-in views, category tree, tags, thumbnails, drag to job and canvas; archive | Search ≤ 100 ms with 10,000 parts (§13); a part goes from the library to the job by drag and by double-click |
| **T6.2** Part editor and revisions | Properties, item-level overrides, revision history, dedupe prompt on import (`import.dedupe_library`) | S6 works |
| **T6.3** Nests library | §11.10.5: search/filter (customer, material, date, part), rename, duplicate, archive, versions, status workflow (draft → sent → partially_cut → cut), repeat ×N, re-export | S3, S4 work |
| **T6.4** Partial cut flow | Mark sheets cut → `qty_done` → re-nest remaining | S8 works |
| **T6.5** Backup and packages UI | Backup/restore, `.nestpkg` export/import, settings and presets export/import | S17 works |
| **T6.6** Library management and quick add (do right after T6.1) | §11.10.1–§11.10.4: category and tag management (create, rename, move, merge, delete), rename one and many, batch edit, duplicate, replace drawing, export, permanent delete; adding files and folders straight to the library; quick add box | S18 works; tests: a rename creates no revision and saved nests still open; deleting a category keeps every part; adding the same part twice increases the quantity |
| **Phase gate** | | 👤 S3, S4, S6, S8, S17, S18 pass |

### Phase 7 — Release v1.0

| Task | Deliverables | Done when |
|---|---|---|
| **T7.1** Performance pass | Measure §13 on reference and minimum PCs; fix the gaps | S10 passes; numbers recorded |
| **T7.2** Packaging | Inno Setup installer, portable zip, versioning, changelog, About with third-party notices, icon, final name (Q7) | Installs and uninstalls cleanly on Windows 10 and 11 |
| **T7.3** Documentation, Arabic, UX polish | Short user guide (EN + AR) with screenshots, sample files, complete `ar.ftl`; UX-copy review and accessibility review of every screen (§21), findings fixed | 👤 Owner reviews |
| **T7.4** Release | §15.5 checklist; tag `v1.0.0` | 👤 Owner accepts v1 |

### v2 backlog (owner orders it after v1)
F1 filler · F2 part-in-part · F5 stock and remnants · F4 flexible quantity · F3 multiple results · F6 shape generator · F7 fill-region and array · F8 clusters · F9 operator report · F10 part labels · F11 forbidden zones · F12 shared edges · F13 compare with old file · F14 command palette · F15 repeat patterns · F16 manufacturability warnings · F17 material from names.
**Every F task:** implemented behind its flag · tests · a flag-off test proving R1 · docs · its scenarios pass (S5-fill, S9, S12, S13-filler, S15, S19).

**F1 filler, split into tasks** (needs T6.1 and T6.6):

| Task | Deliverables | Done when |
|---|---|---|
| **F1.1** Engine | §9.1.5: `fill()`, both modes, both distributions, limits, repeats; `nest-cli` option to try it | Property tests: job placements are identical before and after; the validator passes; no limit is exceeded; same input ⇒ same output; the useful remnant stays empty in `dead_zones` |
| **F1.2** Data and management | Migration, *Use as filler*, filler manager (§9.1.2), per-job choice (§9.1.3) | Limits survive unmarking and turning the flag off and on |
| **F1.3** Run experience | §9.1.4: *Fill gaps*, preview, apply/remove as one undo step, `filler.after_nest` | S5-fill and S13-filler work |
| **F1.4** Editing, export, repeat | §9.1.6: re-nest and edit rules, separate counts, manifest section, "still needed" countdown | 👤 S19 passes |

### v3 backlog
Costing and quotes · statistics · order batching · sheet-size comparison · router profile and G-code · common-line cutting · watch folder · auto-update · licensing (if sold).

---

## 18. Progress tracker

> Claude Code ticks tasks here when done, with a one-line note (date, commit, anything notable).

**Phase 0** — [x] T0.1 · [x] T0.2 · [x] T0.3 · [x] T0.4 · [x] T0.5 · [ ] T0.6 · [ ] T0.7
**Phase 1** — [x] T1.1 · [x] T1.2 · [x] T1.3 · [x] T1.4 · [x] T1.5 · [x] T1.6 · [x] T1.7 · [x] T1.8 · [x] T1.9 · [x] T1.10 · [x] T1.11 · [x] T1.12
**Phase 2** — [x] T2.1 · [x] T2.2 · [x] T2.3 · [x] T2.4 · [x] T2.5 · [x] T2.6 · [x] T2.7 · [x] T2.8 · [x] T2.9 · [x] T2.10 · [ ] T2.11 (M1: built, waiting for owner check)
**Phase 3** — [x] T3.1 · [x] T3.2 · [x] T3.3 · [x] T3.4 · [x] T3.5 · [x] T3.6 · [x] T3.7 · [x] T3.8 · [x] T3.9
**Phase 4** — [ ] T4.0 (skipped at owner request, ADR-031) · [ ] T4.1 · [ ] T4.2 · [ ] T4.3 · [ ] T4.4 · [ ] T4.5 (partly) · [ ] T4.6 · [ ] T4.7 · [x] T4.8 · [ ] gate (T4.1–T4.7 first pass built, waiting for owner check)
**Phase 5** — [x] T5.1 · [x] T5.2 · [x] T5.3 · [x] T5.4 · [x] T5.5 · [x] T5.6 · [x] T5.7 · [x] T5.8 · [ ] gate (built, waiting for owner check)
**Phase 6** — [x] T6.1 · [x] T6.2 · [x] T6.3 · [x] T6.4 · [x] T6.5 · [x] T6.6 · [ ] gate (waiting for owner check on Windows)
**Phase 7** — [ ] T7.1 · [ ] T7.2 · [ ] T7.3 · [ ] T7.4

**Notes log**
- 2026-12-19 · T0.1 · Workspace (8 crates), toolchain 1.97.0 pinned, deny.toml, CI (Linux fmt/clippy/test, cargo-deny, Windows test + release .exe artifacts).
- 2026-12-19 · T0.2 · nest-cli gen-corpus: 36 DXF edge cases (ASCII R12/R2000, binary, code pages) with *.expect.toml; independent emitter; all files cross-checked with ezdxf; stale-corpus test.
- 2026-12-19 · T0.3 · Spike: dxf crate 0.6.2 reads 35/36 corpus files, 0 panics/1,879 truncated loads, 11.6k entities in 37 ms, but ignores $DWGCODEPAGE, drops HATCH/DIMENSION silently, no line numbers → ADR-001: own reader/writer, dxf crate as test oracle.
- 2026-12-19 · T0.4 · Spike i_overlay 9.3 vs clipper2 0.6 on 1000 random polygons: both valid; offset 315 vs 171 µs, booleans faster in i_overlay (46 vs 58 ms /1000 unions; 0.95 vs 2.27 s big union); max offset error ≈2.6 µm (< SAFETY) → ADR-002: i_overlay (pure Rust, deterministic).
- 2026-12-19 · T0.5 · Spike jagua-rs 2.0 vs own integer engine with one BLF on albano/jakobs1/shirts + 2 corpus jobs at 90°/10°: own engine 0 wrong answers in ~450k cross-checked queries (jagua-rs: thousands of near-contact false-free, up to 5 µm, f32), utilization higher in 10/10 runs, 0.2–3 µs/query → ADR-003: own engine.
- 2026-12-19 · T0.6 · ⏳ **Waiting for owner check.** Iced 0.14 prototype in nest-app: panels, 50,000 instanced polygons (wgpu shader widget) + CPU canvas fallback (culling, LOD) + tiny-skia renderer, shaped Arabic (bundled Noto Sans Arabic), virtual table with 1,000 editable rows; Windows .exe from CI. Cloud numbers (software Vulkan): 29 fps GPU path, 48 fps tiny-skia. ADR-004 provisional.
- 2026-12-19 · T0.7 · ⏳ **Waiting for owner check.** 6 sample sheets in `samples/export-compat/` (R2000/R12 × polylines/lines-arcs, plus minimal R2000/R12), text and bend line on MARK, mirrored parts, holes before outlines; generated by `tools/t07_export_samples.py` (ezdxf); checklist in the folder README. ADR-005 proposed.
- 2026-12-19 · T1.1 · nest-geom core: §6.4 original + integer types, Pose→Affine2 (mirror→rotate→translate, exact at right angles), orientation normalization, analytic arc area/centroid/bbox, winding-based point-in-contour (arc-aware), i128 predicates; 21 unit+property tests
- 2026-12-19 · T1.2 · nest-geom::polygonize: circumscribed vertices for sweep>0, on-arc chords for sweep<0 (ARC_TOL 10 µm), on-curve flatten for display, µm rounding with dedup; property test (64 cases, 2000 run once): every material sample inside, two-way deviation ≤ tol
- 2026-12-19 · T1.3 · nest-geom::ops (i_overlay offset with round joins ≤1 µm chord error, booleans, range checks → GeomError), conservative DP simplify (grow ε+2 µm, ∪ input), surrogate (exact hull, up to 16 polylabel poles strictly inside), dist (line/arc edge distances incl. intersections); property tests: offset covers spacing/2, simplified ⊇ original, distances vs brute force ≤1 µm
- 2026-12-19 · T1.4 · nest-dxf reader stages 1–4: ASCII+binary tags (typed, line numbers), sections/tables/blocks, INSERT/MINSERT with depth 16 + cycle detection, layer-0 rule, layer rules + hidden layers, OCS (±Z, IMP013), LINE/ARC/CIRCLE/LWPOLYLINE/POLYLINE/ELLIPSE/SPLINE (biarcs, IMP014), TEXT/MTEXT/ATTRIB with code pages (encoding_rs, IMP015), IMP001/008/009/018; whole corpus parses, 0 panics on 3,492 truncated + 2,304 corrupted inputs; ADR-006
- 2026-12-19 · T1.5 · nest-dxf::chain: endpoint snapping (grid + union-find, join tol), zero-length (IMP005), whole-contour double-drawn set aside for IMP020, duplicate/overlapping collinear lines and coincident arcs merged (IMP004), node-graph chaining, gap closing ≤ gap_close_max in Auto (IMP003 info) else IMP003 warning with gap, junctions (IMP007); corpus tests + snapshot (tests/snapshots/chain.txt)
- 2026-12-19 · T1.6 · nest-dxf::parts: self-intersection detection (edge sweep, adjacent-edge trimming) + Auto repair via i_overlay union (IMP006), containment tree (smallest container, 3-point majority), depth parity orientation, parts = even-depth contour + children, marks/texts/open paths attached by location (IMP011 outside), IMP016 exploded-text heuristic (≥8 tiny non-circular holes, ≥2 shapes), IMP019 holes < 0.5 mm, IMP012 parts < 3 mm
- 2026-12-19 · T1.7 · Border rule refined (ADR-007: holes, or varied + standard size / ≥50 % fill; ambiguous = standard size or ≥8 equal holes); arranged Split/Block; qty from name; units sanity; bow-tie pieces = one part. Grouping (stage 13) lands in T1.8.
- 2026-12-19 · T1.8 · nest_geom::shape (exact edge-distance Hausdorff, rect/hull/principal frames), grouping with instance transforms, mirror pairs, symmetry n and mirror symmetry; 2,000 copies grouped in 0.86 s (ADR-008).
- 2026-12-19 · T1.9 · ImportReport (stage 16 metrics + stage 17 report, serde), issue parts/questions remapped to final parts, nest-cli import <paths> [--json] [--auto]; all 20 IMP codes triggered by the corpus (test). Thumbnail metric deferred to T1.11 (render).
- 2026-12-19 · T1.10 · Own writer: R12 + full R2000 skeleton (ezdxf audit 0 errors on 32 files), polylines or lines/arcs, blocks, text (multi-line → TEXT per line), origin/rotation, sheet border layer, combined, file names, manifest; round trip ≤1 µm for the whole corpus × 8 variants (ADR-009). export.splines=polylines open.
- 2026-12-19 · T1.11 · nest-render (tiny-skia): sheet PNG with part IDs (own stroke font at the pole of inaccessibility), thumbnails; nest-cli render; images generated for the whole corpus in a test (ADR-010).
- 2026-12-19 · T1.12 · nest_engine::validate on original geometry: sheet/margin/zones/pairs/guests/quantities, zero-spacing crossing test, sweep-and-prune; 22,500 dense placements in 0.41 s; exported+re-imported layout validates (ADR-011).
- 2026-12-19 · T2.1 · PartShapes (conservative outline polygons, inflate spacing/2+SAFETY, conservative simplify, hull, poles, exact quarter turns) + bounded LRU ShapeCache shared by threads; 9 tests incl. a 48-case pose/spacing containment property
- 2026-12-19 · T2.2 · LayoutIndex (grid broad phase, poles, hull SAT, edge buckets, exact sweep push_to_contact, nearest_free) + Container with margins/zones/sheet holes; 100,000 queries vs validator: 0 false free; 2.8 µs reject / 2.6 µs full check / 106 µs push (release)
- 2026-12-19 · T2.3 · AngleSet::resolve (modes incl. custom, smart angles from hull MABR + longest edge, grain override, symmetry reduction, per-side mirrored lists); rotation none never gains smart angles (code review); ADR-012
- 2026-12-19 · T2.4 · BLF with exact gravity on one sheet (candidates: start corner, beside/above placed boxes, 6x6 grid; top-16 gravity; lexicographic score); corpus 60/60 instances valid (tol 0) and deterministic, 0.33 s; all corners/axes + zones valid; push_to_contact 34 µs; ADR-013
- 2026-12-19 · T2.5 · Problem (sheet kinds by priority/cost, qty limits, first fit with free-area skip, fit table), FixedSheet locked placements, identical-sheet merge with repeat, construct_all per material group, EngineError; last-sheet stat fixed after merge (code review); ADR-014
- 2026-12-19 · T2.6 · Cost (weighted shortfall, sheet cost, last-sheet length, compactness), Stats from original geometry (areas, utilization, used length, useful remnant, cut length, pierces), reasons TooLarge/NeedsForbiddenRotation(angle)/NoSheetsLeft/SearchEnded (construct_until); hand-calculated stats tests; ADR-015
- 2026-12-19 · T2.7 · improve(): epochs of logical workers (ruin&recreate with randomized BLF + sequence search), seed mix(master,worker,epoch), exact iteration limits; run()/nest() with Progress/Improved/Finished/Failed events; same result for 1 or 3 threads; cancel 1–8 ms; test job last sheet 125 → 65 mm; ADR-016
- 2026-12-19 · T2.8 · eliminate() (last sheet onto earlier sheets, with ruins of earlier sheets, area pre-check) and last_sheet() Compact via binary search on a restricted container (None keeps; Fill = Compact until v2); wired into nest(); test: 880 → 351 mm, remnant 647×500 reported; bench numbers come with T2.11; ADR-017
- 2026-12-19 · T2.9 · coarse-to-fine for items with ≥37 poses (15° + smart → ±7.5° of best 3 → ±2.5° of best); 4× faster than exhaustive step1 with equal/better layout; target ≤3× step90 NOT met (10×, greedy picks odd angles: +10% length on test job) — recorded in BENCHMARKS, to tune with the quick suite; ADR-018
- 2026-12-19 · T2.10 · pair clustering (pairs.rs): best interlocking pose of two copies by hull area, composite items expanded on output; 31 L-shapes 1232.5 vs 1326.4 mm; off when pair_min_qty = None; ADR-019
- 2026-12-19 · T2.11 · ⏳ **Waiting for owner check (M1).** nest-cli nest (folder → validated DXF per layout + PNG + manifest + summary JSON; new nest-output folder per run), nest-quick.bat (in the Windows artifact), nest-cli bench quick/full (ESICUP strips + bins + corpus, iteration-limited, seed 1), baseline in BENCHMARKS.md + testdata/bench/baseline-quick.json, CI quick bench (regression = warning), nightly bench.yml, nest-bench skill; ADR-020.
- 2026-12-19 · T3.1 · Layered settings (nest_core::layers): registry of all §4.3–§4.6 keys with type/default/layers/level/flag, sparse Overrides (unknown keys kept, invalid skipped), Stack resolution with provenance and inherited value, flags (off = hidden + default, value kept), reset key/page/all, presets + .nestpreset files, PromptMemory + decide(); bridge from the GUI's typed AppSettings; 10 tests; ADR-022.
- 2026-12-19 · T3.2 · nest_core::model: records for every §6.6 table (library parts/revisions with metrics, materials with the spacing-only Material layer, sheet sizes, machine profiles, jobs/items, nests/versions, StoredSolution with part_counts), UUID v7 ids, ISO times; DefaultData::builtin() (materials Q9, sheets Q5, presets Fast/Normal/Max quality/Overnight, laser profile) with stable builtin ids; serde on geometry and solution types; seeding into an empty database is tested in T3.3; ADR-023.
- 2026-12-19 · T3.3 · nest-store: schema v1 (§6.6) as embedded migration with schema_version, pre-migration VACUUM INTO backup, newer-schema refusal, defaults seeded on creation (T3.2 check), repositories for materials/sheet sizes/presets (built-ins read-only)/machine profiles/prompt memory/categories/parts+revisions/jobs+items/nests+versions+sheet status, FTS5 prefix search (10,000 parts: 1–6 ms debug), zstd+postcard blobs with version byte, compressed source files with hash, integrity check; ADR-024.
- 2026-12-19 · T3.4 · nest_core::commands: Doc {job, solution}, data-only Command enum (item edits, add/remove/move items with result renumbering, job settings, set pose with drag merging, lock, remove placements to unplaced, apply result), History (limit 500, redo cleared, jump_to, i18n labels); property test apply→revert = identity incl. failed applies, undo-all/redo-all; found and fixed a duplicate-target revert bug; ADR-025.
- 2026-12-19 · T3.5 · nest_core::tasks (TaskManager: spawn returns at once, progress, cooperative cancel, list for the status bar, panics → Failed; EngineRunner: engine on its own thread, Improved ≤4/s with final flush, Progress ≤10/s, Stop delivers the best) and nest_store::actor (one store thread, closure requests with one-shot replies, panics isolated); tests: spawn < 50 ms, cancel < 100 ms, stop < 500 ms debug, queued calls don't block; ADR-026.
- 2026-12-19 · T3.6 · nest_core::recovery (AppPaths per §12, write_atomic, recovery\<key>.json.zst with format/version, pending() newer than saved, Autosaver, InstanceLock via File::try_lock + focus.request) and nest_store::backup (daily VACUUM INTO keep 14, backup_now, restore with integrity check and pre-restore copy, weekly integrity on start); killed-process test (child autosaves, gets killed, complete state restored); serde on Job/JobItem; ADR-027.
- 2026-12-19 · T3.7 · nest_core::units (mm/inch formatting for length/size/area/percent/angle/weight/duration, parse_length incl. fractions, comma and Arabic-Indic digits), nest_core::i18n core_keys() + i18n/core-en.ftl (complete) and core-ar.ftl (labels/values/messages) generated by tools/gen_core_ftl.py, fluent-syntax checks, hard-coded UI string test over nest-app/src (T0.6 prototype lines marked i18n-ok); app loader stays the GUI's; ADR-028.
- 2026-12-19 · T3.8 · nest_core::crash: daily rolling logs (tracing-appender, 14 kept, non-blocking), panic hook with location + backtrace, caught worker/engine/store panics queued as Problems for the UI (take_problems), problem_report zip (system info, last 3 logs, settings.json, DXF only on request, 50 MB cap); test: worker panic logged + reported, app continues, report contents; ADR-029.
- 2026-12-19 · T3.9 · Headless S1 end-to-end test (crates/nest-store/tests/e2e.rs): import → library → job → nest → validate → save → reload → export → re-import, plus a determinism check; ADR-030.
- 2026-12-19 · T4.1–T4.7 (first pass) · ⏳ **Waiting for owner check.** New Iced GUI replacing the T0.6 prototype: toolbar, quick bar, parts panel with overrides, canvas (sheets, margins, used length, remnant, hover, selection, scale bar), import dialog with questions and layer roles, settings window (9 pages), live nesting with Stop/Improve/unplaced fixes, exact check gating export, export dialog (DXF/PNG/manifest), English + Arabic. Still open: TSV paste, batch edit, settings search/presets/wizard, canvas editing, T4.8 editors. ADR-031.
- 2026-12-21 · T4.4 (partial) · Quantity paste from Excel/CSV on the job table (button + Ctrl+Shift+V): rows matched by part name (case-insensitive, `.dxf` optional), unmatched rows reported, one undo step; English + Arabic. Column-mapping step and batch edit still open.
- 2026-12-22 · Plan edit (owner request, no code) · Detailed the parts library (§11.10, new T6.6, S18) and the gap filler (§9.1, F1.1–F1.4, S19), with their settings, planned schema additions, and edge cases. Phase order unchanged.
- 2026-12-22 · T4.5 + T4.8 (not ticked) · Settings search (English + Arabic), presets (use / save current / delete / `.nestpreset` export and import, quick-bar picker), first-run wizard, machine page (DXF version, contours, zero point, rotation, layer names, sheet outline, blocks), export/import of all settings, reset all prompts. Materials and sheet sizes editors existed. Still open for T4.5: provenance badges on every setting and the v1 keys with no behaviour yet (inch units, reopen last, autosave interval, layer rules, curve/match tolerance, export layout/overwrite). ADR-100.
- 2026-12-21 · F1.1 · `nest_engine::filler` (dead zones / all free space, by priority / balanced, limits, repeated sheets, remove), `nest_core::filler` (materials, job ticks and limits, still needed, manifest section), `filler.*` settings, `nest-cli nest --filler`. Screens (F1.2–F1.3) follow the library branch. ADR-060.
- 2026-12-22 · F1.2/F1.3 (partial) · Filler mark and limits in the library, *Fill gaps* with preview, apply and remove as one undo step, `filler.after_nest`. Then the filler manager table (priority by up/down buttons instead of dragging), per-job switch and limits, fill or remove on one sheet; screens checked on a virtual display.
- 2026-12-22 · T4.5 (not ticked) · "changed" marker + reset on every settings row and "this job" on the quick bar, inch units (display and typing) and decimals, and the settings that had no effect: import tolerances, default units, layer rules, hidden layers, text, auto-orient, quantity pattern, start corner, fill direction, priority first, overwrite (ask/replace/keep both), check tolerance, shape cache, free core, thumbnails. Material renames now follow into the job. Open: reopen last + autosave (saving/opening jobs), spacing halo (canvas), combined export layout, splines as polylines, GPU/render quality. ADR-101.

- 2026-12-22 · Autosave and reopen (PLAN §12) · Recovery file of unsaved work (timer, after a run, on close), Restore / Discard question with "don't ask again", reopen last job, new `general.restore_work`. ADR-102. Not tried on Windows.
- 2026-12-22 · Spacing halo and combined export · `view.show_spacing_halo` draws half the spacing around each part (follows a drag); `export.layout = combined` writes one DXF with each layout once (the manifest gives the repeat counts). Not done: `export.splines` (the importer already turns splines into arcs), `view.color_by` order/status, `view.render_quality`, `view.gpu`, dead zones (with the filler screens).
- 2026-12-22 · T4.8 ticked, T4.5 partly · Display options: colour by cut state (`view.color_by = status`), `view.render_quality`, `view.gpu = off` (Nest restarts itself on the CPU renderer). ADR-104. T4.5 stays open: some v1 keys have no behaviour (`view.color_by = order` needs order batching, v2; dead zones with the filler screens; `export.splines`), and preset files do not apply `import.*`/`export.*`.
- 2026-12-21 · T5.1–T5.8 · Manual editing (ADR-070): `nest-core/src/edit.rs` + canvas gestures, edit panel, keys, history list, edit.* settings. T5.5 places from the Unplaced list; dragging from the parts library waits for T6.1. Shortcuts are not remappable yet.
- 2026-12-22 · T7.1 (not ticked) · `nest-cli perf` measures §13. About 2× faster nesting with the same layouts, Fast quality now ends within 5 s, drag start 350 → 5 ms (ADR-121, BENCHMARKS.md). Open: numbers from the reference and minimum PCs, cold start, canvas fps, S10 by hand.

- 2026-12-22 · T7.3 (documentation part) · ⏳ **Waiting for owner review.** User guide in English and Arabic with screenshots from the Linux build (`docs/USER_GUIDE*.md`, `docs/guide/`), sample job (`samples/getting-started/`, `tools/gen_getting_started.py`); UX-copy and accessibility review done, fixes made in the interface pass. Open: built-in material names stay English, no Tab-key or screen-reader access (toolkit limit), import questions have no "Don't ask again", stray marks in the software renderer.
- 2026-12-22 · T7.3 (documentation part) · ⏳ **Waiting for owner review.** User guide in English and Arabic with screenshots from the Linux build (`docs/USER_GUIDE*.md`, `docs/guide/`), sample job (`samples/getting-started/`, `tools/gen_getting_started.py`); UX-copy and accessibility review done, fixes made in the interface pass. Open: built-in material names stay English, no Tab-key or screen-reader access (toolkit limit), stray marks over dialogs in the software renderer. Screenshots retaken on the final screens (menu bar, parts table).
---

## 19. Out of scope (for now)
DWG import (users save as DXF) · full CAD drawing and editing · multi-user network database · cloud features · camera capture of remnants · micro-joints and lead-ins (the laser software does them) · G-code before the router phase · macOS/Linux releases (code stays portable, nothing is packaged).

---

## 20. Glossary

| Term | Meaning |
|---|---|
| Nesting | Arranging parts on sheets to minimize waste |
| Part | A shape in the library (with revisions) |
| Item | A part inside a job, with quantity and overrides |
| Instance | One physical copy of an item |
| Sheet | A plate of material (standard sheet or remnant) |
| Remnant | Usable leftover of a sheet |
| Spacing | Minimum distance between parts |
| Edge margin | Minimum distance from parts to the sheet edge |
| Kerf | Width of material removed by the cut |
| Forbidden zone | Sheet area where nothing may be placed |
| Original geometry | Exact imported lines/arcs/text (f64 mm), used for export and validation |
| Collision shape | Conservative integer polygon used by the engine |
| Pose | Position, rotation, mirror of an instance |
| Container | Sheet area available to collision shapes after margins |
| Utilization | Net part area ÷ sheet area |
| Dead zone | Free space too small or awkward to be a useful remnant |
| Filler part | Small consumable part (a library part with the filler mark) placed in the gaps left after nesting; never moves job parts |
| Category / tag | A part has one category (its place in the library tree) and any number of tags |
| Part-in-part | Small parts nested inside holes of larger parts |
| Cluster | Saved rigid group of placed parts |
| Preset | Named bundle of settings |
| Feature flag | On/off switch for an optional feature |
| AutoMode | `Auto` / `Ask` / `Off` for automatic behaviors |
| Provenance | Which settings layer a value comes from |
| Nest version | Saved snapshot of a nest, with its settings |

---

## 21. Claude Code skills and professional practices

### 21.1 Which skill to use, and when

| Moment | Skill | Why |
|---|---|---|
| Writing an ADR (spikes, any technical decision) | `engineering:architecture` | Consistent decision records with options and trade-offs |
| Designing crate APIs and data flow (Phase 0, start of Phases 2 and 3) | `engineering:system-design` | Review boundaries before code exists |
| Start of every phase | `engineering:testing-strategy` | Test plan for the phase's tasks |
| Before marking a task done | `/code-review` (built-in) on the diff | Catch correctness bugs early |
| After a feature works | `/simplify` | Remove duplication, keep the code lean |
| Importer, file handling, installer changes | `/security-review` | DXF files are untrusted input |
| Any non-obvious bug | `engineering:debug` | Reproduce → isolate → fix → regression test |
| Every phase gate | `engineering:tech-debt` | Keep `docs/TECH_DEBT.md` honest |
| User guide, README, developer docs | `engineering:documentation` | Clear docs |
| Release (T7.4) | `engineering:deploy-checklist` | Nothing forgotten |
| Running the app, screenshots for the owner | `run` | See the real app, not just tests |
| Design tokens and component rules (T4.0) | Design plugin: `design-system` | Professional, consistent design system |
| HTML mockups of screens (T4.0) | `frontend-design` | Fast, high-quality mockups for owner approval before Iced code |
| Reviewing mockups and screenshots | Design plugin: `design-critique`; `anthropic-skills:artifact-emulator` for published mockups | Catch UX problems before and after implementation |
| UI wording | Design plugin: `ux-copy` | Short, consistent, clear labels and messages |
| Accessibility (T7.3) | Design plugin: `accessibility-review` | Contrast, focus, keyboard, colour-blind safety |
| Benchmark charts, statistics (v3) | `dataviz` | Clear, consistent charts |
| Rust performance, concurrency, memory, errors, tests | Rust CLI Skills plugin: `rust-performance`, `rust-concurrency`, `rust-memory`, `rust-errors`, `rust-testing`, `rust-idiomatic` | Idiomatic and fast Rust (its CLI-specific advice applies only to `nest-cli`; this plan wins on conflicts) |
| Repeated project workflows | `skill-creator` → project skills (§21.3) | Same quality in every session |
| Too many permission prompts | `fewer-permission-prompts` | Allowlist routine `cargo`/`git` commands |
| Optional automation (e.g. format after edits) | `update-config` | Hooks in settings |

### 21.2 Plugins the owner installs once
- **Design** (Anthropic) — design-system, design-critique, ux-copy, accessibility-review, design-handoff, user research.
- **frontend-design** (Anthropic) — UI/UX implementation skill, used here for HTML mockups.
- **Rust CLI Skills** (community publisher, listed in the Anthropic directory) — Rust build, performance, concurrency, memory, errors, testing, idioms, distribution.
- Already in the owner's account (check at session start; if one is missing, tell the owner): the **engineering** plugin and the built-in skills `/code-review`, `/simplify`, `/security-review`, `run`, `skill-creator`, `dataviz`, `fewer-permission-prompts`, `update-config`.

### 21.3 Project skills to create (with `skill-creator`)

| Skill | Create in | What it encodes |
|---|---|---|
| `nest-corpus-case` | T0.2 | Add a DXF edge case: generator function, `*.expect.toml`, snapshot, Appendix A entry |
| `nest-bench` | T2.11 | Run quick/full benchmarks, compare with the baseline, update `docs/BENCHMARKS.md`, flag regressions |
| `nest-add-setting` | T3.1 | Add a setting: registry entry, default, layers, Simple/Advanced, i18n label and help, flag dependency, tests, row in §4.6 |
| `nest-add-feature` | T3.1 | Add an optional feature: flag, UI gating, flag-off test (R1), Features page row, row in §4.3 |
| `nest-release` | T7.4 | §15.5 checklist, installer build, changelog, tag |

### 21.4 Professional engineering practices
- **Small steps:** one task, one focused commit; no unrelated refactoring mixed in.
- **Test first** for geometry, import, and validation: write the failing property or golden test, then the code.
- **Measure before optimizing:** profile with `samply` (or `cargo flamegraph`) and `criterion`; put before/after numbers in the commit message of every performance change.
- **Lints:** `#![forbid(unsafe_code)]` in our crates (an ADR is required to lift it); `clippy::unwrap_used` and `clippy::expect_used` denied in library crates outside tests; `missing_docs` warned on public items of `nest-geom`, `nest-dxf`, `nest-engine`.
- **Errors:** typed with `thiserror` in libraries, `anyhow` context at the edges; user-facing messages follow §11.9 (what, why, how to fix).
- **Logging:** `tracing` spans around import, nest, export; no `println!` in libraries.
- **Dependencies:** as few as possible; each new one justified in the commit message and passing `cargo deny`.
- **Tech debt:** `docs/TECH_DEBT.md`, reviewed at every phase gate.

### 21.5 Professional UX practices
- **Mockups before code** (T4.0), owner feedback at every 👤 gate, design critique on screenshots of each new screen.
- **One source of visual truth:** the `theme` module built from §11.9.
- **Every new UI text** goes through ux-copy review and i18n.
- **Accessibility basics:** everything reachable by keyboard, visible focus, AA contrast, never information by colour alone (add icons or hatching).
- **Measure UX speed:** S1 with default settings takes **≤ 5 clicks** from launch to exported DXF (drag files → Import → Nest → Export → choose folder).

---

## Appendix A — Edge-case checklist
Each line needs a corpus file or a test (§14.2).

**Import:** inch or missing units · duplicate and overlapping entities · gaps between entities · OCS-mirrored arcs (extrusion −Z) · SPLINE and ELLIPSE · nested, scaled, mirrored blocks · non-uniform block scale · MINSERT · layer-0 entities inside blocks · dimensions, title block, frame · marking text · exploded text as tiny contours · parts touching through shared edges · parts inside holes · old sheet border · perforated plate (ambiguous border) · quantity in file name · zero-length and tiny segments · self-intersecting contour · huge file · binary DXF · DWG (clear message) · Arabic or other code-page text · Z ≠ 0 or tilted extrusion · double-drawn identical parts · empty file · unreadable file.

**Nesting:** part larger than any sheet (try diagonal angles) · 1,000+ identical parts · left/right mirror parts (mirroring off by default) · mixed materials and thicknesses · priorities · half-empty last sheet · odd angles · locked parts with re-nest · stop at any moment · grain-locked parts · forbidden zones · nothing fits · zero spacing · zero edge margin · circle parts (symmetry 0) · very long thin parts · parts with huge vertex counts.

**Laser:** lead-in room (spacing) · heat on thin sheets (spacing per thickness) · small parts falling (warning, v2) · thin skeleton webs (v2) · marking text · compatibility of exported files.

**Libraries:** editing a part used by nests · deleting a used part (archive) · same part in several thicknesses · 10,000+ parts · backup and restore · second app instance · renaming a part used by saved nests · two parts with the same name or code · deleting or merging a category that has parts and subcategories · Arabic names in search and pattern rename · the same file added twice.

**Filler:** no filler part for the material · the same part as job item and as filler · limits with repeated sheets · "still needed" reaching 0 in the middle of a job · filler larger than every gap · full sheet with no gaps · locked filler with re-nest · hundreds of tiny parts on one sheet · cancel during filling.

**Export:** sheet border never on the cut layer · arcs stay arcs · round-trip · identical sheets with repeat count · origin corner and output rotation · mirrored arcs and text · existing files (overwrite policy).

---

## Appendix B — DXF implementation notes (pitfalls)

- **File kinds:** ASCII DXF (group code / value line pairs) and binary DXF (starts with the sentinel `AutoCAD Binary DXF`).
- **OCS (arbitrary axis algorithm):** for extrusion (0,0,−1) the OCS X axis is WCS −X: point (x, y) → (−x, y); an arc from a₀ to a₁ (CCW in OCS) becomes the WCS CCW arc from (180° − a₁) to (180° − a₀). Other extrusions: apply the full algorithm; if not parallel to Z → skip with `IMP013`.
- **LWPOLYLINE:** flag 70 bit 1 = closed; bulge (42) = tan(θ/4), positive = CCW; radius = chord / (2·sin(θ/2)); width ignored; elevation (38) ignored.
- **POLYLINE (R12):** VERTEX entities with bulge 42, ended by SEQEND; 3D polyline flag → planar check; polyface/mesh → unsupported (`IMP008`).
- **INSERT:** WCS = insertion + R(rotation) · S(sx, sy) · (p − block base point). sx·sy < 0 → mirror (arc direction flips). |sx| ≠ |sy| → arcs become elliptical (`IMP014`). MINSERT: column/row spacing in the insert's rotated frame. ATTRIB → text.
- **Layer 0 in blocks:** entities on layer `0` inside a block take the INSERT's layer.
- **ARC:** angles in degrees, always CCW from start to end. **ELLIPSE:** centre, major-axis vector, ratio, start/end parameters (radians, CCW). **SPLINE:** degree, knots, control points, weights, fit points; evaluate with de Boor (rational if weighted); closed/periodic flags.
- **TEXT/MTEXT:** strip MTEXT formatting codes (`\P` new line, `{\f…}` fonts, etc.); use alignment point (11/21) when justified; `\U+XXXX` escapes.
- **Units (`$INSUNITS`):** 0 unitless, 1 inch, 2 feet, 4 mm, 5 cm, 6 m (convert others too).
- **Encoding:** before AutoCAD 2007 (`$ACADVER` < `AC1021`) text uses `$DWGCODEPAGE` (e.g. `ANSI_1252`, `ANSI_1256` for Arabic); 2007 and later use UTF-8.
- **Writing:** R12 has no LWPOLYLINE (use POLYLINE/VERTEX with bulges); R2000 requires handles and owner references (the library or our writer must produce them); write coordinates with at least 6 decimals.
- **Axes:** world is Y-up like DXF; only the screen flips Y.
- 2026-12-21 · T6.1 · Library screen: search, filters, sorting, grid and table, built-in views, category tree, tags, thumbnails, add by double-click or drag to the job panel, archive; ADR-050. A part reaches a sheet with "Put on the sheet" and a click, not by dragging (ADR-051).
- 2026-12-21 · T6.2 · Code and notes, per-part rotation, grain, mirroring and priority, drawing history, "Use the newest drawings" with re-validation, dedupe prompt on import.
- 2026-12-22 · T6.3 · Save (Ctrl+S), search, open, rename, duplicate, archive, repeat ×N, versions, "sent", export again; S4 works with the locks of T5 (ADR-051).
- 2026-12-21 · T6.4 · Mark sheets cut, then nest what is left.
- 2026-12-21 · T6.5 · Back up, restore, `.nestpkg` export and import, settings export and import.
- 2026-12-21 · T6.6 · Categories, tags, rename one and many, batch edit, duplicate, export, permanent delete, add straight to the library, quick add (Ctrl+L).
- 2026-12-22 · T4.1 (interface pass over Phases 4–6) · ⏳ Waiting for owner check on Windows. Brand colours, name and logo; editable shortcuts that work in an Arabic layout; resizable panels; result and editing tabs; dead zones and used-length marker; a saved nest's parts can be added to the job; import problems translated; Arabic wording, plurals and number order. Menu bar, wide parts table of §11.5 and "don't ask again" on import questions added the same day. Not built: saved nests grouped by customer, material and month (ADR-120).
