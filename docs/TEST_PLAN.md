# Test plan

Per-phase test strategy (PLAN §14, §21: written at the start of each phase).

## Phase 1 — Geometry, DXF, rendering, validation

Pyramid: many fast unit + property tests in `nest-geom`; golden tests on the corpus in `nest-dxf`; a few
integration tests (CLI, round trip, validator on hand-made layouts).

| Area | Test type | What must hold | Example cases |
|---|---|---|---|
| Geometry core (T1.1) | unit + `proptest` | transform round trip; mirror flips orientation; arc area/centroid formulas; exact `i128` predicates | rotate 360° = identity; mirror(mirror(p)) = p; area of semicircle bulge = πr²/2 |
| Polygonization (T1.2) | `proptest` | every sampled point of the original material lies inside the polygon; deviation ≤ ARC_TOL | random arcs (both directions, r 0.1–5000 mm, sweeps 1°–360°) |
| Offset/simplify/hull/poles/distances (T1.3) | `proptest` + brute force | inflated ⊇ points within spacing/2 (−tolerance); simplified ⊇ original; distances = brute force within 1 µm | random star polygons; arcs vs dense sampling |
| DXF reader (T1.4) | golden on corpus + unit | whole corpus parses; OCS, mirrored inserts, MINSERT, splines within tolerance, code pages, line numbers on errors; **never panics** | truncation/garbage test over every corpus file (prefix cuts) |
| Clean/chain, containment, arranged files, duplicates, symmetry (T1.5–T1.8) | golden: `*.expect.toml` checks | parts, unique parts, holes, texts, border, bbox, issue codes per file | symmetry orders: rectangle 2, square 4, hexagon 6, circle 0, L 1 |
| Import report + CLI (T1.9) | integration | every IMP code triggered by ≥ 1 corpus file; JSON output stable | `nest-cli import testdata/dxf/synthetic --json` |
| DXF writer (T1.10) | round trip | export → re-import (ours) = same contours within 1 µm, for R12 and R2000; the `dxf` crate oracle loads every exported file | whole corpus × {R12, R2000} × {polylines, lines/arcs} |
| Rendering (T1.11) | smoke | PNG for every corpus file, non-empty, expected size | |
| Exact validator (T1.12) | unit on hand-made layouts | each violation kind detected (overlap, too close, outside, edge margin, containment); valid layouts pass; tolerance respected | two squares 1.999 mm apart with spacing 2 → error; 2.000 → ok |

**Targets:** line coverage ≥ 80 % for `nest-geom` and `nest-dxf` (reported, not gating, PLAN §14.5).
**Rules:** test first for geometry, import and validation; regression test for every bug fixed.

## Phase 2 — Nesting engine (`nest-engine`, `nest-cli nest/bench`)

Written at the start of Phase 2 (2026-12-19). The core property of the whole phase: **the engine never
answers "free" where the exact validator (T1.12) finds a violation**, and **every layout the engine
returns validates**.

| Area | Test type | What | Example cases / target |
|---|---|---|---|
| T2.1 `PartShapes`, cache | Unit + property | Collision shape ⊇ original geometry grown by spacing/2 (sample points of the original, offset by spacing/2, lie inside); rotation/mirror keeps containment; LRU hit/miss; memory bound | 200 random parts × random angles: 0 points outside; cache with a 1 MB bound never exceeds it; second lookup is a hit |
| T2.2 `LayoutIndex` | Property (cross-check) + micro-bench | `collides` vs the exact validator on original geometry at spacing; near-contact poses (±0.1…20 µm); container margins, forbidden zones, sheet holes; insert/remove symmetry | 100,000 random queries: **0 false "free"**; false "collides" counted (conservative margin only); µs/query recorded in `docs/BENCHMARKS.md` |
| T2.3 Angle sets | Unit (table-driven) | Every rotation mode, grain `0_180`/`fixed`, symmetry n = 0/1/2/4/6, smart angles (rounded to 0.001°), mirror × mirror_symmetric | rectangle + step90 → {0, 90}; circle → {0}; L-shape + mirror allowed → 8 poses |
| T2.4 Constructive BLF | Integration + determinism | Corpus jobs on one sheet: validator passes; same input → byte-identical layout | Every corpus file with parts; 2 runs compared |
| T2.5 Multi-sheet, groups | Integration | Sheet opening, material/thickness groups never mix, locked placements unchanged, identical sheets merged with repeat | 2 materials → 2 groups; locked pose equal before/after; 6 identical sheets → 1 layout × 6 |
| T2.6 Objective, stats, reasons | Unit | Lexicographic compare; stats vs hand calculation; each unplaced reason produced by a hand-made case | Part larger than sheet → `TooLargeForAnySheet`; fits only at 90° with rotation `none` → `NeedsForbiddenRotation` |
| T2.7 Improvement loop | Integration + timing | Iteration-limited runs identical (same seed, any thread count); cancel returns best ≤ 100 ms; better than constructive on the quick suite; every `Improved` event validates | 3 runs × 2 thread counts → identical hashes |
| T2.8 Elimination, last sheet | Integration | Sheet count never increases; `compact` remnant length reported and ≤ constructed; validator passes | Bench instances with a half-empty last sheet |
| T2.9 Coarse-to-fine | Bench | step1 runtime ≤ 3 × step90 at ≥ utilization (target, recorded) | Quick suite |
| T2.10 Pair clustering | Bench + unit | Pairs accepted only when hull area < 0.95 × 2 singles; switch off = identical to no clustering | High-quantity triangles/L-shapes |
| T2.11 CLI, bench | End-to-end | `nest-cli nest` on a corpus folder → DXF + PNG + manifest; re-import of every DXF validates; `bench --suite quick` runs in CI | Folder of 5 corpus files; CI job time < 2 min |

**Coverage target:** `nest-engine` ≥ 80 % lines (reported, not gating). **Gaps to close later:** real
customer files (owner's samples, local only), very large jobs (1,000+ instances) in the full bench suite.
