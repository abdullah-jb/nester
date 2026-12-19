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

## Phase 2 — Nesting engine
Written at the start of Phase 2.
