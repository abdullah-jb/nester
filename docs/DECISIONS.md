# Architecture Decision Records

Short ADRs. Each one: context, options, decision, consequences. Numbers come from measurements in this repository.
Status values: Proposed · Accepted · Provisional (waiting for the owner's check) · Superseded.

---

## ADR-000 — Settled decisions D1–D13

- **Status:** Accepted (2026-12-19, from PLAN §2)
- **Context:** The plan settles the basic product and technical decisions before any code exists.
- **Decision:**

| # | Topic | Decision |
|---|---|---|
| D1 | Platform | Windows 10/11 x64 installed desktop app, fully offline; core crates stay cross-platform |
| D2 | Language | Rust stable, edition 2024 (toolchain pinned in `rust-toolchain.toml`) |
| D3 | UI toolkit | Iced first candidate; decided by spike T0.6 against egui |
| D4 | UI language | English primary, Arabic translation of strings only; layout never mirrored |
| D5 | Machine | Laser now, wood router later through a machine-profile abstraction |
| D6 | Output | DXF files, no G-code for now |
| D7 | Rotation | none / 90° / 10° / 5° / 1° / custom step, per-part overrides |
| D8 | Pre-arranged DXF | Detected automatically; split / ask / keep as one block |
| D9 | Libraries | Parts + nests library in v1; stock and remnants in v2 |
| D10 | Storage | SQLite for libraries/jobs/nests; JSON for app settings |
| D11 | Flexibility | All optional features behind flags (PLAN §4) |
| D12 | Geometry | Original geometry f64 mm for export/validation; engine i64 µm; angles i32 millidegrees |
| D13 | Headless | `nest-cli` for tests, benchmarks and batch runs |

- **Consequences:** Every later ADR must be compatible with these, or explicitly supersede one after the owner agrees.

---

## ADR-000a — Workspace conventions (T0.1)

- **Status:** Accepted (2026-12-19)
- **Decision:**
  - Toolchain pinned to Rust **1.97.0** (current stable at T0.1) with `rustfmt` and `clippy`.
  - Workspace lints: `unsafe_code = forbid`; `clippy::unwrap_used` and `clippy::expect_used` denied everywhere, allowed in tests via `clippy.toml`.
  - `missing_docs` warned in every library crate (CI turns warnings into errors through clippy `-D warnings`).
  - Dependencies on third-party crates in dev builds are compiled with `opt-level = 2` so geometry tests and spikes run at realistic speed.
  - `deny.toml` allows MIT, Apache-2.0, BSD-2/3, ISC, Zlib, MPL-2.0, Unicode-3.0, plus CC0-1.0, BSL-1.0 and OFL-1.1 (all permit commercial use; OFL is for bundled fonts). GPL/AGPL/LGPL are not allowed.
  - Our own crates are `LicenseRef-Proprietary` until Q3 is answered (`LICENSE` is a placeholder).

---

## ADR-001 — DXF reading and writing: own reader/writer; `dxf` crate only as an independent test oracle

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run), owner to confirm · **Spike:** T0.3, data in `docs/spikes/T0.3-dxf.md`

### Context
The importer must report precise issues (PLAN §7.2) and never panic on user files. We need: ASCII and binary DXF, `$INSUNITS`, `$ACADVER`, `$DWGCODEPAGE` (Arabic `ANSI_1256` text in pre-2007 files), counts of unsupported entity types (IMP008), parse errors with a line number (IMP018), OCS, bulges, blocks/MINSERT, splines and ellipses. The writer must emit R12 and R2000 with handles.

### Options considered

#### Option A: `dxf` crate 0.6.2 (MIT)
| Dimension | Assessment (measured on the 36-file corpus) |
|---|---|
| Coverage | 35/36 files load (the broken file is rejected correctly); LINE/ARC/CIRCLE/LWPOLYLINE/POLYLINE/INSERT(MINSERT)/SPLINE/ELLIPSE/TEXT/MTEXT, OCS normals, bulges, mirrored inserts, binary DXF all read |
| Robustness | 0 panics in 1,879 loads of truncated files |
| Speed | 1.3 MB / 11,600 entities in 37 ms |
| Gaps | Ignores `$DWGCODEPAGE` (Arabic `قطعة` decoded as `ÞØÚÉ`); **silently drops** HATCH and our minimal DIMENSION, so IMP008 cannot list them; parse error text has no usable line number ("at line/offset"); typed model hides raw group codes we need for tolerant recovery |
| Size | Large generated model, extra deps (`xmltree`, `image` features, etc.) |

#### Option B: own reader and writer in `nest-dxf`
| Dimension | Assessment |
|---|---|
| Complexity | Medium: a group-code tokenizer (ASCII + binary) plus ~15 entity parsers; writer for LINE/ARC/CIRCLE/LWPOLYLINE/POLYLINE/TEXT/BLOCK/INSERT |
| Control | Full: line numbers, code pages, unknown-entity counting, tolerant recovery per entity |
| Risk | More code to test; mitigated by the corpus, golden tests and cross-checks against the `dxf` crate and `ezdxf` |

### Trade-off analysis
Option A reads geometry well, but three of its gaps hit user-visible requirements (IMP008, IMP015/Arabic text, IMP018) and none can be fixed without forking. The part of DXF we need is small and well specified (Appendix B), and the reader is the main untrusted-input surface, where owning the code makes "no panics" and precise reports easier to guarantee.

### Decision
Write our own DXF reader and writer in `nest-dxf` (T1.4, T1.10). Keep `dxf` 0.6 as a **dev-dependency only**: tests use it as an independent oracle (it must load every file our writer produces, with the same entity counts).

### Consequences
- Easier: exact issue reporting, Arabic text, fuzzing a small surface, no large runtime dependency.
- Harder: we own binary DXF and code-page handling (code pages via a small table of single-byte encodings: 1250–1258, plus UTF-8 for AC1021+).
- Revisit if real files show entity types we do not support and the crate does.

### Action items
1. [ ] T1.4: tokenizer (ASCII + binary, line numbers), header, layers, blocks, entities, code pages.
2. [ ] T1.10: writer R12/R2000; round-trip tests read our output with both our reader and the `dxf` crate.

---

## ADR-002 — Polygon boolean operations and offsetting: `i_overlay`

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run) · **Spike:** T0.4, data in `docs/spikes/T0.4-polyops.md`

### Context
We need integer (µm) polygon offsetting with round joins (collision-shape inflation, PLAN §8.2 step 3), union (self-intersection repair, pair clusters, composites) and difference (containers with forbidden zones, filler free space). Results feed conservative collision shapes, so the error must be bounded and covered by `SAFETY = 5 µm`.

### Options considered (1000 random simple polygons, avg 63 vertices, offset +1 mm, chord error ≤ 1 µm)

| Dimension | `i_overlay` 9.3 (pure Rust, MIT/Apache) | `clipper2` 0.6 (FFI to C++ Clipper2, MIT/Apache + BSL) |
|---|---|---|
| Offset time | 315 µs / polygon | **171 µs** / polygon |
| Offset validity | 0 invalid, 0 not containing the input | 0 invalid, 0 not containing the input |
| Offset accuracy | max vertex deviation 2.3 µm; max edge inward 1.7 µm | max vertex deviation 2.6 µm; max edge inward 1.9 µm |
| Union / difference of 1000 pairs | **46 ms / 34 ms** | 58 ms / 47 ms |
| Union of 1000 polygons at once | **0.95 s** | 2.27 s |
| Area identity error (relative) | 1.9e-5 | 2.3e-5 |
| Build | Pure Rust, integer math by default (bit-reproducible across machines) | Needs a C++ compiler (MSVC on Windows), `unsafe` FFI, slower CI builds |

### Trade-off analysis
Both libraries are correct on this test (identical contour counts and areas). `clipper2` offsets about 1.8× faster, but offsetting happens once per part, angle and spacing and is cached (§8.2 step 7), so 0.3 ms per polygon is not on the hot path. `i_overlay` is faster on booleans (the operations repeated during nesting, part-in-part and filler), is pure Rust (no C++ toolchain, no FFI), and its default integer math keeps results identical across machines, which supports determinism (G8).

### Decision
Use **`i_overlay` 9.x** in `nest-geom`, with `i32` coordinates in µm at the call boundary (sheets up to ±2,147 m fit; the engine keeps `i64` µm elsewhere) and `MathMode::Integer`.

### Consequences
- Easier: no C++ toolchain; deterministic results; one dependency for offset + booleans.
- Offset error up to ~2.6 µm (chord sagitta + integer rounding) is covered by SAFETY; T1.3 property tests must assert "inflated ⊇ original grown by spacing/2" with that tolerance.
- Booleans snap intersection points to the µm grid: always grow derived collision shapes by ≥ 1 µm when exactness matters.
- `clipper2` stays as the documented alternative (spike kept in `spikes/polyops`).

### Action items
1. [ ] T1.3: wrap `i_overlay` behind `nest-geom` functions (`inflate`, `union`, `difference`) so the library can be swapped.
