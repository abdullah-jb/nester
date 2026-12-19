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
