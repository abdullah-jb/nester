# Benchmarks

History of `nest-cli bench` results and spike measurements (PLAN §14.3). Newest entries at the bottom.
Machine for cloud entries: Linux container, 4 logical cores, no GPU (numbers are relative; the reference PC is in PLAN §13).

## 2026-12-19 — T0.5 collision spike (BLF only, no improvement loop)

| instance | rotation | engine | utilization | µs/query |
|---|---|---|---|---|
| albano | 90° / 10° | own | 77.8 % / 78.8 % | 0.22 / 0.25 |
| jakobs1 | 90° / 10° | own | 70.0 % / 67.7 % | 0.20 / 0.24 |
| shirts | 90° / 10° | own | 78.5 % / 72.6 % | 0.19 / 0.18 |
| corpus_mix | 90° / 10° | own | 61.7 % / 53.3 % | 1.14 / 1.44 |
| corpus_obround_gusset | 90° / 10° | own | 63.7 % / 60.2 % | 1.95 / 1.83 |

Full table (both engines): `docs/spikes/T0.5-collision.md`.

## 2026-12-19 — T2.2 collision engine (`LayoutIndex`), release build

Test `crates/nest-engine/tests/collide.rs` (`cargo test --release -p nest-engine --test collide -- --nocapture`):
1200 × 800 mm sheet with a forbidden zone, spacing 3 mm, edge margin 8 mm, zone margin 5 mm, 8 test parts
(concave, arcs, compound, thin 200 × 4 mm bar, 240-vertex gear), 7 angles × mirror, 40 parts placed by the
index itself (random poses pushed left/down to contact). 100,000 queries: 40 % uniform random, 60 % at a
contact and 1/3/10/30 µm into it.

| measure | result |
|---|---|
| wrong "free" answers vs the exact validator (tol 0) | **0 / 19,661 free answers** |
| `collides` → true (rejection), mean | 2.81 µs |
| `collides` → false (full check), mean | 2.61 µs |
| `push_to_contact` (exact sweep, from a free pose to the left), mean | 106 µs |
| debug build, whole test file | 15.6 s |

Budgets (PLAN §8.4): rejection ≤ 5 µs, full check ≤ 50 µs, editing answers < 1 ms — all met.

## 2026-12-19 — T2.7 improvement loop (release, 4 threads, 4 logical workers)

Test job `crates/nest-engine/tests/optimize.rs` (5 part types, 44 instances, 1000 × 600 mm sheets, spacing 3 mm):

| | sheets | last-sheet used length | time |
|---|---|---|---|
| constructive | 3 | 125.0 mm | — |
| + 400 improvement iterations (seed 1) | 3 | 65.0 mm | ≈ 2.5 s |

Cancel → `improve` returns in 1–8 ms (target 100 ms).

## 2026-12-19 — T2.9 coarse-to-fine angles (constructive only, release)

Test job `crates/nest-engine/tests/c2f.rs` (34 instances: plates with holes, two triangle sizes, squares; 2000 × 1000 mm sheet):

| rotation | search | time | last-sheet used length |
|---|---|---|---|
| step 90° | all 4 angles | 0.008 s | 957.4 mm |
| step 5° | coarse to fine | 0.046 s | 1074.9 mm |
| step 1° | coarse to fine | 0.080 s | 1057.1 mm |
| step 1° | exhaustive (360 angles, for comparison) | 0.319 s | 1070.5 mm |

- Coarse to fine is **4× faster** than trying every angle and gives an equal or better layout.
- Target "step 1° ≤ 3× step 90° at equal or better utilization" is **not met**: 10× the time, and the greedy
  placer picks odd angles that fit locally but leave worse gaps (+10 % used length on this job). Step 1° is
  meant for parts that need it (odd shapes, parts that only fit diagonally); the improvement loop then works
  on the result. To revisit with the quick suite (T2.11): bias toward axis-aligned angles unless an odd angle
  gains clearly.

## 2026-12-19 — T2.11 baseline: `nest-cli bench` (release, 4 threads, 8 logical workers, seed 1)

Instances (details in `.claude/skills/nest-bench/SKILL.md`): ESICUP strip packing (no spacing or margins; length in
the instance's units; utilization = part area / (strip height × length)); `-bins` = the same parts on square sheets
(side = strip height, fewest sheets); `corpus-1x` / `corpus-4x` = the synthetic corpus (quantity capped at 3, ×1 or
×4) on 3000 × 1500 / 2500 × 1250 mm sheets, spacing 2 mm, edge 5 mm, rotation 90° + smart angles. Every layout passes
the exact validator; results are identical with 1, 3 or 4 threads.

**Quick suite** (200 iterations per instance, CI; baseline `testdata/bench/baseline-quick.json`), 2.7 s in total:

| Instance | Kind | Pieces | Sheets | Length (constructive → final) | Utilization | Time (s) |
|---|---|---:|---:|---|---:|---:|
| shapes0 | strip | 43 | 1 | 82.7 → 73.7 | 54.1 % | 0.09 |
| jakobs1 | strip | 25 | 1 | 14.0 → 13.0 | 75.4 % | 0.15 |
| fu | strip | 12 | 1 | 43.0 → 36.0 | 79.2 % | 0.05 |
| dagli | strip | 30 | 1 | 73.7 → 69.0 | 73.3 % | 0.11 |
| trousers-bins | sheets | 64 | 5 | 590.0 → 560.0 | 55.1 % | 0.17 |
| corpus-1x | sheets | 50 | 1 | 649.1 → 629.1 | 18.1 % | 0.63 |
| corpus-4x | sheets | 200 | 2 | 460.2 → 448.2 | 52.0 % | 1.50 |

**Full suite** (2000 iterations per instance), 31 s in total:

| Instance | Kind | Pieces | Sheets | Length (constructive → final) | Utilization | Time (s) |
|---|---|---:|---:|---|---:|---:|
| albano | strip | 24 | 1 | 12131.4 → 10724.3 | 81.2 % | 0.57 |
| dagli | strip | 30 | 1 | 73.7 → 66.2 | 76.4 % | 0.76 |
| fu | strip | 12 | 1 | 43.0 → 34.0 | 83.8 % | 0.36 |
| jakobs1 | strip | 25 | 1 | 14.0 → 13.0 | 75.4 % | 1.05 |
| mao | strip | 20 | 1 | 1965.2 → 1936.9 | 76.1 % | 1.13 |
| marques | strip | 24 | 1 | 83.7 → 82.4 | 83.9 % | 1.02 |
| shapes0 | strip | 43 | 1 | 82.7 → 73.0 | 54.6 % | 0.64 |
| shirts | strip | 99 | 1 | 71.9 → 67.6 | 79.9 % | 2.43 |
| swim | strip | 48 | 1 | 7871.9 → 7207.5 | 61.4 % | 2.70 |
| trousers | strip | 64 | 1 | 286.0 → 269.0 | 81.0 % | 1.50 |
| albano-bins | sheets | 24 | 3 | 2705.0 → 2676.0 | 59.2 % | 0.39 |
| shirts-bins | sheets | 99 | 2 | 330.0 → 295.1 | 67.5 % | 1.86 |
| swim-bins | sheets | 48 | 2 | 2623.9 → 1939.7 | 38.5 % | 2.23 |
| trousers-bins | sheets | 64 | 5 | 590.0 → 560.0 | 55.1 % | 0.94 |
| corpus-1x | sheets | 50 | 1 | 649.1 → 629.1 | 18.1 % | 3.01 |
| corpus-4x | sheets | 200 | 2 | 460.2 → 447.4 | 52.0 % | 10.07 |

Notes:
- T2.7 (improvement loop): every instance improves on the constructive result, e.g. albano 12131 → 10724 (−12 %),
  fu 43 → 34 (−21 %), swim-bins last sheet 2624 → 1940 mm.
- T2.8 (sheet elimination): no instance here loses a sheet. On `trousers-bins` (5 sheets, 55 %), a run limited to
  4 sheets still leaves parts out after 2000 iterations, so the 5th sheet is not removable by this engine yet. The
  reduction shown in the T2.8 test (880 → 351 mm) is a compaction; sheet removal is covered by unit tests only.
  Remnants are reported per sheet by `nest-cli nest`.
- T2.9 (coarse-to-fine) with the improvement loop, synthetic corpus as found (66 pieces, 3000 × 1500 mm, 200
  iterations): step 90° 719.4 mm in 0.9 s, step 5° 719.1 mm in 6.7 s, step 1° 712.8 mm in 9.8 s. Fine angles now
  give a slightly better layout but cost ~10× the time.
- For scale only (not a target): published best strip densities on these instances are much higher (often
  85–90 %). The quick suite is for regressions; quality work comes later (PLAN §8).

## 2026-12-22 — T7.1 performance pass (release, cloud container, Xeon 2.1 GHz)

Base `04279b4` against the performance changes (ADR-120), same machine.

**Same layouts:** the 16 instances of the full suite give the same sheets, lengths and utilization, and
three `nest-cli nest` runs with iteration limits write byte-identical DXFs. Full suite 30.9 s → 21.2 s
(`corpus-1x` 2.87 → 1.52 s, `corpus-4x` 10.83 → 5.96 s).

**PLAN §13** (`nest-cli perf`: 500 pieces, 50 parts, 90°, Fast; "typical" = 13 sheets, "small parts" = all
on one sheet):

| Operation (target) | Before, typical / small | After, typical / small | After, 2 cores |
|---|---|---|---|
| Import 100 DXF files (≤ 3 s) | 0.16 / 0.09 s | 0.16 / 0.08 s | 0.15 / 0.08 s |
| First complete result (≤ 2 s) | 2.19 / 1.54 s | 0.57 / 0.53 s | 0.96 / 0.83 s |
| Fast quality finishes (≤ 5 s) | 5.79 / 14.12 s | 4.95 / 5.01 s | 4.94 / 5.00 s |
| Exact check of all sheets (≤ 1 s) | < 0.01 s | < 0.01 s | < 0.01 s |
| Export DXF + manifest (≤ 1 s) | 0.01 s | 0.01 s | 0.01 s |
| Drag start (UI thread ≤ 50 ms) | 138 / 349 ms | 5 / 5 ms | 4 / 3 ms |
| Drag step, worst (≤ 16 ms) | 13.5 / 9.0 ms | 2.2 / 2.6 ms | 2.2 / 1.6 ms |
| Peak memory (≤ 1 GB) | 13 MB | 14 MB | 13 MB |

Library search over 10,000 parts (`nest-store` test, release): 0.3–5 ms (target ≤ 100 ms).

Fast quality against the old build (synthetic corpus, seven quantity and sheet choices): same sheet count
and utilization, last sheet equal or a few mm shorter, always within 5 s (old: up to 11.7 s).

**Still open:** the same measurements on the reference and minimum PCs (Windows: `nest-cli perf`), cold
start, canvas frame rate, and S10 by hand (Fast quality, live collision and thumbnails off).
