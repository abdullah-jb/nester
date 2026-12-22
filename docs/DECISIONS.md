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

---

## ADR-003 — Collision engine: own integer engine (grid broad phase + hull SAT + exact edge tests)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run) · **Spike:** T0.5, data in `docs/spikes/T0.5-collision.md`

### Context
The engine needs a collision query "shape at pose vs container, forbidden zones and placed shapes" that is **never wrong in the free direction** (PLAN §8.4, G2/G3), incremental (manual editing: `LayoutIndex` with `push_to_contact`, `nearest_free`), supports sheet outlines with holes and forbidden zones, and is fast (rejection ≤ 5 µs, full check ≤ 50 µs).

### Options considered
Both were driven by the same BLF placer on 3 ESICUP instances (albano, jakobs1, shirts) and 2 corpus jobs, at 90° and 10° steps, then cross-checked on ~450,000 queries (uniform random poses plus near-contact poses at ±0.1/1/5/20 µm) against a brute-force exact checker.

| Dimension | (a) `jagua-rs` 2.0 (MPL-2.0) | (b) Own engine (integer µm) |
|---|---|---|
| Wrong "free" answers | **2,100–6,000 per instance**, all near contact: penetrations up to 1 µm common, up to **5 µm** seen (f32 coordinates) | **0** |
| Wrong "collides" answers | 96–2,449 per instance | 0 |
| Query time, ESICUP (≈7–8 vertices) | 0.17–0.24 µs | 0.17–0.25 µs |
| Query time, corpus parts (72–200 vertices after inflation) | 0.4–0.7 µs | 1.4–3.2 µs (no poles or edge buckets yet) |
| BLF utilization, 10 runs | 51–76 % | **53–79 %, higher in all 10 runs** |
| Geometry | f32, simple polygons only; API panics if a buffer polygon has a different vertex count | i64 µm, exact `i128` predicates (G3), holes and any container shape possible |
| API fit | Layout/CDE built for its own optimizer; no push-to-contact or nearest-free; hazards via quality zones | Designed for `LayoutIndex` (§6.5) from the start |
| License | MPL-2.0: modified files must be published | Our code |

### Trade-off analysis
jagua-rs is fast and mature, but its f32 precision gives false "free" answers of up to a few µm near contacts. SAFETY (5 µm) would have to grow, and the guarantee "the engine never contradicts the validator" would rest on an empirical bound. The own engine gives exact answers by construction, matches PLAN G1–G3, and its API can be built around incremental editing. Its slower queries on high-vertex parts are still 15× under the 50 µs budget, and the planned speed-ups (poles, per-shape edge buckets, conservative simplification §8.2 step 4) are not in the spike yet.

### Decision
Build our own collision engine in `nest-engine` (T2.2): uniform-grid broad phase over placed bboxes → bbox test → pole-vs-pole (certain collision) → convex-hull SAT (certain non-collision) → exact edge–edge intersection with per-shape edge buckets plus one containment test each way. Integer µm, closed-set semantics (touching = collision, so contacts are always conservative). Keep the engine behind a small trait so another engine can be tried later.

### Consequences
- Easier: exactness, holes and forbidden zones, editing API, determinism, no MPL obligations.
- Harder: we own the performance work. Benchmarks (`nest-cli bench`) must track µs/query on high-vertex parts.
- Revisit if the quick benchmark shows query time limiting utilization (more iterations per second matter for the improvement loop).

### Action items
1. [x] T2.2: `LayoutIndex` with grid, poles, hull SAT, edge buckets; 100,000-query cross-check vs the validator (0 wrong "free").
2. [x] T2.2: record µs/query in `docs/BENCHMARKS.md` (2.8 µs rejection, 2.6 µs full check).

### Implementation notes (T2.2)
- **Container semantics:** a shape must lie in the *open* interior of the container (sheet shrunk by `edge_margin − ⌊spacing/2⌋`, minus zones grown by `zone_margin − ⌊spacing/2⌋`); shapes are grown by `⌈spacing/2⌉ + SAFETY`, so odd spacings stay conservative. Touching anything is a collision, so every "free" pose has ≥ 1 µm of real clearance on top of SAFETY.
- **Error budget per shape:** SAFETY 5 µm covers round-join chords (≤ 1 µm), rotation rounding (≤ 0.71 µm) and the container's own offset chord and rounding (≤ 1.71 µm); arcs are polygonized outward and simplification only grows shapes.
- **One axis-aligned rectangle** (the normal sheet) is tested by bbox only; other outlines, sheet holes and zones use the exact ring tests.
- **`push_to_contact` is an exact sweep** (vertex-against-edge ray hits both ways, integer `ceil(s) − 1`), not a binary search, so it never jumps over a thin part. The placer (T2.4) may still use binary search where PLAN §8.5 allows it.
- **Broad phase:** uniform grid over the container, default cell = 1/32 of the longer side (the placer passes about the median part size); each entry is visited once per query (first shared cell), so queries need no scratch state and `collides(&self)` is thread-safe.
- **Edge buckets** are built once per cached `CollisionShape` (√n cells along the longer side; rings with ≤ 16 edges use one cell).
- Shapes with one convex outline skip the exact test: the hull separating-axis test is already exact for them.

---

## ADR-004 — UI toolkit: Iced 0.14 (provisional, waiting for the owner's check on Windows)

**Status:** Provisional · **Date:** 2026-12-19 · **Deciders:** owner (after running the Windows build), Claude · **Spike:** T0.6, `docs/spikes/T0.6/`

### Context
Hard requirements (D3): correct Arabic shaping, a fast canvas (60 fps with 10,000 placements on the reference PC, ≥ 30 fps with 2,000 on the CPU fallback), editable tables, and a CPU fallback for PCs without a usable GPU.

### Options considered
| Dimension | Iced 0.14 (MIT) | egui 0.38 (MIT/Apache) |
|---|---|---|
| Arabic | cosmic-text shaping + bidi: **verified** (screenshots) | Built-in text layout has no Arabic shaping (needs an external shaper); not tried because Iced passed |
| Canvas speed | Custom wgpu shader widget with instancing: 50,000 polygons, 29 fps even on a software Vulkan rasterizer in the cloud | Similar via custom paint callbacks |
| CPU fallback | tiny-skia renderer built in (`ICED_BACKEND=tiny-skia`): 48 fps with 50,000 parts at fit zoom in the cloud | Needs a separate software backend |
| Tables | Virtual table built from `scrollable` + `text_input`: works, 1,000 rows | Mature table crates |
| Architecture fit | Elm-style messages match the command/undo design (§11.7) | Immediate mode; state handling is ours |

### Decision (provisional)
Use **Iced 0.14** for `nest-app`. egui stays the fallback if the owner's check fails on a hard requirement.

### Consequences
- The canvas uses a custom wgpu pipeline (instancing) plus a `canvas` fallback; T4.2 builds on this code path.
- Fonts are bundled (Noto Sans Arabic now, Inter in T4.0) so every PC looks the same.
- To confirm: frame rate on the owner's PC (GPU and CPU modes), Arabic rendering, text input in the table, start-up time.

### Action items
1. [ ] Owner runs `nest-app.exe` from the CI artifact and reports (steps in `docs/STATUS.md`).
2. [ ] On success: status → Accepted; on failure: same prototype in egui.

---

## ADR-005 — Export defaults (pending the owner's check in the laser software)

**Status:** Proposed · **Date:** 2026-12-19 · **Deciders:** owner · **Spike:** T0.7, files in `samples/export-compat/`

### Context
Q1 is open (which software drives the laser). Working default: DXF R2000, mm, each contour a closed LWPOLYLINE with bulges, layers `CUT` and `MARK`, no sheet border, origin bottom-left.

### Options to test
Six sample files with the same sheet: R2000 vs R12; closed polylines vs LINE/ARC/CIRCLE; complete vs minimal file structure; each with text on `MARK`, a bend line, mirrored parts, holes before outlines.

### Decision (proposed, until the owner reports)
Keep the Q1 working default (`A1_R2000_polylines`). The writer (T1.10) produces the complete R2000 structure (tables, block records, OBJECTS) unless the owner's results show a minimal file is enough.

### Consequences
- If R2000 fails and R12 works: switch the default `export.dxf_version` to `R12` (no code change).
- If polylines fail and lines/arcs work: switch `export.contours` to `lines_arcs`.

### Action items
1. [ ] Owner opens each file and reports per file (checklist in `samples/export-compat/README.md`).
2. [ ] Update this ADR to Accepted with the results.

---

## ADR-006 — DXF reader details (T1.4)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

### Context
ADR-001 chose our own reader. T1.4 needed several smaller choices that the plan leaves open.

### Decisions
| Topic | Choice | Why |
|---|---|---|
| Code pages | `encoding_rs` (WHATWG encodings: windows-125x, Shift-JIS, GBK, Big5, EUC-KR) | Pure Rust, already in the dependency tree via the GUI, covers every `ANSI_*` code page AutoCAD writes |
| Text decoding order | R2007+ → UTF-8; older → valid UTF-8 first, then the declared code page; no code page → Windows-1252 and `IMP015` | Many exporters write UTF-8 into AC1015 files; single-byte text that is accidentally valid UTF-8 is very rare |
| Numbers | Parsed eagerly by group-code type; a malformed number is `IMP018` with its line | Later stages never see bad numbers; matches the corpus case `garbage` (line 8) |
| Truncated files | A section without `ENDSEC` is `IMP018`; a missing `EOF` after closed sections is accepted | Partial geometry from a cut-off file could silently miss parts |
| DWG | Detected by the `AC10xx` magic → `IMP018` "save as DXF" | Appendix A: clear message |
| Unsupported entities on ignored layers | Not counted in `IMP008` | The user already chose to ignore those layers (e.g. `DIMENSION` on `DIM`) |
| Curves | Biarc fitting (G1 continuous) with a deviation check against curve samples, split until within `import.curve_tolerance_mm`; splines span by span so kinks at knots stay sharp | Arcs keep files small and the laser path smooth |
| Arcs under non-uniform scale | Mapped as ellipses (`c + u cos t + v sin t`) and fitted like ELLIPSE, `IMP014` | One code path for ELLIPSE and scaled arcs |
| Limits | Block depth 16, MINSERT ≤ 10,000 cells per insert, ≤ 5 million edges per file | Hostile or broken files cannot exhaust memory |
| Messages | Issues carry a code and named arguments; the UI renders them through i18n (`issue-IMP0xx`), `message_en()` is only for logs/CLI | G12: engine crates have no UI strings |
| Paper space | Entities with group 67 = 1 are skipped | Title blocks and viewports live there |

### Consequences
- The CLI and logs show English messages; the UI needs one Fluent message per issue code (T4.x).
- Adding a code page means adding one line to `encoding_for_codepage`.

---

## ADR-007 — Arranged files and sheet borders (T1.7)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

### Context
PLAN §7.4 calls a top-level rectangle with ≥ 2 children a border when the children "have their own holes, or are not all the same simple shape". Taken literally, an ordinary plate with two round holes and one square hole (corpus `plate_with_holes`) and a plate with exploded text (corpus `exploded_text`) become borders, and Auto mode would delete the plate. The corpus expectations say both are single parts.

### Decisions
| Topic | Choice | Why |
|---|---|---|
| Clear border | Rectangle with ≥ 2 children, and either some child has holes of its own, or the children have different shapes **and** (the rectangle is a standard sheet size ±1 % **or** the children cover ≥ 50 % of it) | Parts on an old sheet usually have holes or fill the sheet; holes in a plate rarely cover half of it |
| Ambiguous (always Ask, default answer "keep as part") | Not clear, and either a standard sheet size, or ≥ 8 children of one shape (perforated plate) | PLAN §7.4 ambiguous case, whatever `import.sheet_border` says |
| Anything else | Not a border candidate (a plate with holes) | Avoids questions on every plate with a few holes |
| `import.sheet_border = Ask` | The border is removed provisionally and a question is raised; the dialog can restore it | The preview shows the split result, which is what the user is asked about |
| `import.arranged_file` | Auto → Split, Ask → Split + question, Off → Block (one compound part) | Split is the common answer; Block keeps the drawing as it is |
| Repaired self-intersecting contour | Its pieces (same parent) form **one** part with several islands | Corpus `self_intersecting`: a bow-tie is one part, not two |
| Quantity from file name | Pattern `(?i)[_\- ]x?(\d+)(pcs)?$` on the file stem, configurable (`qty_pattern`); applied only when the file holds exactly one unique part | `bracket_x12.dxf` → 12; numbers in multi-part files are ambiguous |
| Units sanity (`IMP002`) | All parts < 2 mm → suggest ×25.4; any part > 20 m → suggest ÷25.4 | Typical inch/mm mix-ups |
| Shared-edge drawings (`IMP007`) | v1 reports and does not split; a Block of shared-edge drawings needs face extraction (v2 F12) | Out of scope for v1 |

### Consequences
- A non-standard border holding only hole-free parts of one shape (fewer than 8) is not detected; the user sees one part with holes and can still remove it in the import dialog.
- Thresholds live as constants in `border.rs` (`BORDER_FILL`, `PERFORATED_MIN_HOLES`) and can become settings if real files need it.

---

## ADR-008 — Shape signatures, duplicates and symmetry (T1.8)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

### Context
PLAN §7.3 fixes the method (samples every Δ = max(0.5 mm, perimeter/2000), bucket key, alignment by the minimum-area rectangle and the longest hull edge, symmetric Hausdorff ≤ `import.match_tolerance_mm`). Some details are left open.

### Decisions
| Topic | Choice | Why |
|---|---|---|
| Where | `nest_geom::shape::Shape` (pure geometry, tolerance passed in); grouping in `nest_dxf::group` | Engine crates stay free of settings |
| Distance | From each sample to the other shape's **true** edges (lines and arcs), not to its samples; a grid over the samples finds candidate edges (search radius Δ/2 + tol; every edge is sampled at both ends) | Sample-to-sample distance is up to Δ/2 = 0.25 mm even for identical parts, far above 0.05 mm |
| Alignment candidates | All minimum-area-rectangle orientations within 0.01 % of the minimum (up to 8, × 4 quarter turns), the longest hull edge when unique, and the principal axes (× 2) | Ties (squares, hexagons, near-circles) can't pick the wrong frame; candidates only steer, the distance check decides, so a false match is impossible |
| Bucket key | Hole count equal; net area, perimeter and sorted hole areas within a slack derived from the tolerance (net area ±(2·tol·perimeter + 1 mm² + 0.1 %)) | Same idea as "neighbouring buckets", but robust for large parts whose fitted curves differ slightly |
| Marking | Parts group only when their marks (count, total length) and texts (same strings) agree | Different engraving is a different product |
| Mirror pairs | Linked both ways via `mirror_of`, never merged; a mirror-symmetric part is never linked | A rectangle is its own mirror image |
| Rotational symmetry | Largest n ∈ {12, 8, 6, 5, 4, 3, 2} mapping the shape onto itself within tol; n = 0 when every contour is a full circle centred on the centroid (disk, washer); otherwise 1 | PLAN §7.3; a washer is as free as a disk |
| Mirror symmetry | The mirror image matches the shape under one of the candidate rotations (this covers the rectangle and principal axes of §7.3) | One code path with duplicate matching |
| `dedupe_in_file` | Auto → group; Ask → group + `DedupeInFile` question when something was grouped; Off → every instance its own part | PLAN §3 setting |
| `auto_orient_split` | The representative is rotated about its centroid so the min-area rectangle is axis-aligned; instance transforms are corrected so nothing moves in the drawing | PLAN §7.3 canonical orientation |

### Numbers
- 2,000 rotated copies of a 120-vertex part with two holes group into one part in 0.86 s (release, one core): ~0.43 ms per part.
- Property test: 200 random star polygons, random rotation/translation → always matched; mirrored → matched only with mirror; one vertex moved ≥ 0.2 mm → never matched.

---

## ADR-009 — DXF writer details (T1.10)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

### Context
PLAN §10.2 lists what the writer must do. ADR-005 (still waiting for the owner's laser check) asks for the complete R2000 structure. Some details are open.

### Decisions
| Topic | Choice | Why |
|---|---|---|
| R2000 structure | HEADER (`$ACADVER`, `$HANDSEED`, `$INSUNITS`=4, `$MEASUREMENT`=1, extents, `$MIRRTEXT`=0), empty CLASSES, all nine tables (VPORT, LTYPE, LAYER, STYLE, VIEW, UCS, APPID, DIMSTYLE, BLOCK_RECORD), `*Model_Space`/`*Paper_Space` blocks, OBJECTS with the root dictionary, ACAD_GROUP, ACAD_LAYOUT (+ two LAYOUT objects), ACAD_MLINESTYLE, ACAD_PLOTSETTINGS, ACAD_PLOTSTYLENAME (+ placeholder); fixed handles for the skeleton, entities from 0x100 | Same skeleton ezdxf writes for a new R2000 drawing, which AutoCAD opens. Checked: ezdxf 1.4.5 strict load + audit → 0 errors, 0 fixes on 32 written files (4 corpus drawings × 8 variants); the `dxf` crate reads every variant |
| R12 structure | HEADER, LTYPE/LAYER/STYLE tables, BLOCKS (only with parts as blocks), ENTITIES; no handles | Smallest file every R12 reader accepts |
| Number format | Coordinates rounded to 1e-9 mm, angles and bulges to 1e-12, shortest decimal form | Round trip ≤ 1 µm with room to spare; files stay readable |
| Line ends | CRLF | What AutoCAD writes on Windows; every reader accepts it |
| Non-ASCII text | `\U+XXXX` escapes, `$DWGCODEPAGE = ANSI_1252` | Code-page independent; Arabic survives the round trip |
| Multi-line text | One TEXT per line, 5/3 × height apart (AutoCAD's MTEXT default spacing) | Laser programs understand TEXT; R12 has no MTEXT |
| Full-turn arcs | Split in two before writing a bulge | A bulge can't express 360° |
| Lines/arcs mode | Full circles → CIRCLE; arcs written CCW (start/end swapped for CW edges) | DXF ARC rule |
| Output rotation and origin | Rotate the layout by `export.rotate_output` first, then move the chosen corner of the rotated layout to (0, 0) | All coordinates stay ≥ 0 with the default bottom-left origin, whatever the rotation (the literal "corner first, rotate last" put sheets in negative coordinates) |
| Parts as blocks | One BLOCK per part used, INSERT with x scale −1 for mirrored placements; warning when a mirrored insert holds text (CAD programs mirror block text) | PLAN §10.2 |
| Combined file | Sheets side by side, 100 mm apart | PLAN `export.layout = combined` |
| File names | `expand_pattern` replaces `{var}`, replaces characters Windows forbids, prefixes reserved device names (CON, PRN, AUX, NUL, COM1–9, LPT1–9) with `_`; overwrite policy `ask`/`overwrite`/`rename` (" (2)", " (3)"…) | Windows-safe names |
| Manifest | CSV with UTF-8 BOM (Excel shows Arabic), CRLF, one row per part per sheet file, only placements the writer writes | `features.manifest` |
| `export.splines = polylines` | Not yet: imported splines are already arcs and the part model does not remember which arcs came from splines; the writer writes arcs. Revisit when the part model gets edge provenance (T3.x) | Recorded as an open item |

### Numbers
- Round trip (export → our importer → contours within 1 µm, texts, marks, part counts): every corpus drawing with parts, 8 variants each (R12/R2000 × polylines/lines-arcs × plain/blocks): all pass. Exception: `self_intersecting` in lines/arcs mode (two triangles touching at one vertex become a junction, IMP007, when written as separate lines); it passes as polylines.

---

## ADR-010 — Rendering for PNG export and thumbnails (T1.11)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Rasterizer | `tiny-skia` 0.11 with its PNG encoder (already chosen in PLAN §5; same version Iced uses, so one copy in the build) | Pure Rust, anti-aliased, BSD-3 |
| Parts | Arcs flattened to ¼ px; one even-odd fill per part so holes show the sheet; outline stroke; marks as thin green lines; texts as a box along the baseline | Fast and exact enough at any zoom; glyphs need a real font (later, with the app's font) |
| Part IDs | Own small stroke font (digits, Latin capitals, `-_./#`), drawn at the centre of the part's largest inscribed circle (pole of inaccessibility), sized to fit it, with a white halo | IDs stay inside the material, readable on a phone (S16); no font file needed in the engine crates |
| Colours and sizes | `Style` struct with defaults; the app passes values from its theme module | §11.9 rule: visual values come from the theme |
| CLI | `nest-cli render <files/folders> --out DIR [--width 2000] [--thumb 160]`: drawing PNG + one thumbnail per unique part; same-name inputs get `-2`, `-3`…; a failing file is reported and the rest continue | Batch use |

---

## ADR-011 — Exact validator (T1.12)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Where | `nest_engine::validate`, on original geometry (f64 mm lines/arcs), transforms as `Affine2` (the engine converts its `Pose`) | PLAN §10.1, G1 |
| Overlap rule | Material against material, for every pair the same way: boundary distance (closed-form segment/arc formulas) + one point-in-material test per island each way; host information is only used to report a guest outside its host's holes | A guest inside a hole needs no special case: it is a pair whose materials don't overlap |
| Zero spacing / zero margin | Touching allowed; crossing told from touching by sampling the boundary near the contact every 0.05 mm and looking for points deeper than `tol` inside the other part (or outside the sheet) | Distances alone can't tell touching from crossing |
| Tolerance | A distance passes when ≥ required − tol; an overlap deeper than tol fails | `validate.tolerance_um` (default 1 µm) |
| Broad phase | Sweep and prune on boxes grown by the spacing (instead of a grid) | Same result as a grid, no cell size to tune for mixed part sizes |
| Report | `Violation { kind, sheet, placements, zone, location, measured, required }`; warnings for short quantities (with sheet repeats) | PLAN §10.1 |

### Numbers
- 20 sheets × 1,125 96-gons on a hex grid (every neighbour box overlaps, shapes exactly 5 mm apart): 22,500 placements validated in 0.41 s (release, one core), 2.0 s in a debug build. 20 sheets × 200 slotted plates: 8 ms. PLAN §13 asks < 1 s for 20 sheets.
- Hand-made cases: spacing (lines and arcs, measured value exact to 1e-9), tolerance (9.9995 mm passes for 10 mm, 9.998 fails), crossing and contained overlaps, zero-spacing touching vs crossing, part-in-part too close and guest outside its host, sheet edge margin / outside / sheet with a hole, forbidden zones (inside, crossing, margin), mirrored parts, non-rigid placements, quantities with repeats; an exported and re-imported layout validates.

---

## ADR-012 — Allowed angle sets (T2.3)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Where smart angles come from | Convex hull of the part's conservative outline at angle 0 (`PartShapes::base`): minimum-area rectangle by rotating calipers (ties → smallest angle) and the longest hull edge, dropped when the longest edges point in directions that differ mod 90° | Cheap, exact integer input; same idea as the import signatures (ADR-008) but without sampling |
| Rounding | Alignment angle = −(edge direction), mod 90°, rounded to 0.001° | PLAN §8.3 |
| Mirrored poses | The mirrored side gets its own list: an edge at θ is at 180° − θ after the mirror, so its alignment angle is 90° − α (mod 90°). The base angles are shared | A plain "angles × {normal, mirrored}" would align the mirrored part wrongly |
| Order of rules | mode → (+ smart, only without grain and when the mode is not `none`: "no rotation" stays 0° only) → grain override → symmetry reduction (`a mod 360/n`, circle → {0}) → mirror | PLAN §8.3 pseudo-code |
| Custom step | Clamped to [0.001°, 360°] | A zero or negative step from a bad setting must not hang or panic |
| UI label | `AngleSet::smart_added` is true only when smart angles add angles the mode does not already have (after symmetry reduction) | "90° + smart" only when it means something |

---

## ADR-013 — Constructive placement details (T2.4)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Candidates | Start corner; beside (along the fill axis) and above (along the other axis) every placed shape's box; a 6 × 6 grid over the used part of the sheet | PLAN §8.5 (corners of placed boxes + grid samples for holes left behind) |
| Score | Lexicographic `(used length after placing, shape's far edge along the fill axis, shape's near edge on the other axis)` | Fills a column before extending the used length; keeps the front compact. The "contact bonus" of §8.5 is left out: gravity already brings every candidate into contact |
| Gravity | Exact sweeps (`push_to_contact`) toward the start corner, fill axis first, then the other axis, until stable (≤ 8 rounds) | Never jumps over a thin part |
| Cost bound | Only the 16 free candidates with the best pre-gravity score get gravity, per pose | Gravity is the expensive step; the improvement loop needs a fast decoder |
| `push_to_contact` speed-up | Nearby shapes are swept in order of their box gap and the loop stops when the gap exceeds the best slide | 106 → 34 µs per push in the T2.2 benchmark |
| Corners and axes | All four start corners and both fill axes through one coordinate helper (`Frame`); no geometry is mirrored | One code path, tested for every combination |
| Determinism | Fixed candidate order, ties keep the first; no hashing in the result path | PLAN §8.13 |

### Numbers
- Synthetic corpus (60 instances of 40 parts, step 90° + smart angles): all placed on one 3000 × 1500 sheet in 0.33 s (release); used length 694 mm; the layout passes the exact validator (tol 0); a second run is identical.

---

## ADR-014 — Several sheets, sheet kinds, groups and locked placements (T2.5)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Opening order | Sheet kinds sorted by priority (descending), then cost (ascending), then request order; a new sheet is the first kind with quantity left on which the instance fits | PLAN §8.5 "cheapest spec with qty left, by priority" (remnants first via priority) |
| First fit | Open sheets are tried in opening order; a sheet is skipped when its free-area bound (container area − placed shape areas) is below the smallest pose's area, or when the item never fits that kind | Cheap skip of full sheets |
| Fit table | `fits[item][kind]` is computed once on empty sheets (start corner + a 6 × 6 grid, no gravity) | Items that fit no kind get their reason once (`TooLargeForAnySheet` or `NeedsForbiddenRotation`, searched over whole degrees) |
| Locked placements | `FixedSheet { spec, placements: (item, pose) }`: those sheets are opened first with locked placements (any pose, even one outside the allowed angles); they count toward the item's quantity and are never moved | PLAN §6.5 `fixed` |
| Identical sheets | Canonical key = sheet kind + sorted (item, pose, locked); equal keys merge in first-occurrence order with a repeat count | PLAN §8.12 |
| Groups | `construct_all` runs each `GroupRequest` on its own `Problem`; results keep the group id; the shape cache is shared | PLAN §8.1, S7 |
| Errors | No sheet kinds, an unknown sheet kind or item in a locked sheet, or a geometry error → `EngineError`, never a panic | CLAUDE.md |

---

## ADR-015 — Objective, statistics and unplaced reasons (T2.6)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Objective | `Cost { shortfall, sheet_cost, last_used, compact }`, compared lexicographically (PLAN §8.10). Shortfall weight per missing instance = 1 + max(priority, 0); sheet cost in thousandths, rounded, so comparisons are exact integers | Priority 0 parts still count; no float ties |
| Last-sheet metric | Used length of the last sheet's collision boxes along the fill axis, for all three objectives (the strip is a one-sheet case) | Cheap during search; the reported value uses original geometry |
| Reported used length | Original geometry, from the sheet outline's start side (mm) | What the operator measures |
| Useful remnant | Beyond used length + spacing, full sheet width; useful when its short side ≥ `min_remnant` width and its long side ≥ `min_remnant` length (defaults 200 × 300 mm), only on plain rectangular sheets | PLAN §8.7, `filler.min_remnant_*` |
| Weight | Not in the engine: `nest-core` multiplies net area by thickness and density | Engine crates never read material settings |
| `NeedsForbiddenRotation` | Searched over whole degrees without mirroring, smallest angle first; the angle is part of the reason (UI one-click "allow rotation X") | PLAN §8.11 |
| `SearchEnded` | `construct_until(order, stop)` marks the rest of the order when the stop check fires (time limit or cancel) | Partial results stay valid |

---

## ADR-016 — Improvement loop (T2.7)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Methods | Odd logical workers alternate sequence search (swap / insertion / short reversal of the instance order, decoded by the constructive placer; only up to 400 instances) with ruin and recreate; even workers only ruin and recreate (remove 1–12 parts nearest a random part of a sheet chosen with a bias toward the last sheets, plus the unplaced ones, then place them again largest first with a few random swaps) | PLAN §8.6; full decodes are too slow for big jobs |
| Randomized placement | When recreating, the placer picks the best pose 75 % of the time, the 2nd 18 %, the 3rd 7 % | Plain BLF puts removed parts back where they were; on the test job the last sheet went from 125 to 65 mm only after this |
| Acceptance | A worker accepts a neighbour that is not worse (plateau moves allowed); no simulated annealing yet | Simple, deterministic; revisit with benchmark data (T2.11) |
| Determinism | Epochs of 24 iterations per logical worker; each worker starts the epoch from the global best with seed `mix(master, worker, epoch)`; the best worker result wins (ties → lowest index). Logical workers (default 8) are independent of OS threads | A fixed seed + iteration limit gives the same result on any machine and any thread count (tested with 1 and 3 threads) |
| Cancel and time limits | Checked before every placement; an interrupted iteration is dropped, the best complete layout is returned | Measured 1–8 ms from cancel to return (release) |
| Groups | `nest`/`run` construct every group, send the constructive result as the first `Improved` event, then improve the groups one after another; time is shared in proportion to instance counts | PLAN §8.1 |
| Gravity budget | Best 4 free candidates per pose, then the best 12 over all poses get gravity (was 16 per pose) | Same corpus result, about 2× faster decoding |

---

## ADR-017 — Sheet elimination and last-sheet compaction (T2.8)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| When | After the improvement loop of each group: elimination, then the last-sheet strategy; both only stop on cancel (not on the time limit) and use bounded, seeded work | PLAN §8.1 pipeline; results stay reproducible |
| Elimination | Up to 12 attempts per sheet: attempt 1 places the last sheet's parts on earlier sheets (largest first); later attempts also ruin a random region of a random earlier sheet and use randomized placement. Never opens a sheet; skipped when the earlier sheets' free-area bound is too small; repeated while it succeeds | PLAN §8.7 |
| Compaction | Binary search (≤ 8 steps, stop under 1 mm) on the used length `L`: the container is intersected with the first `L` along the fill axis and the sheet's parts are packed again (largest first, then one shuffled order). The result moves back onto a full-size container | PLAN §8.7; the full container keeps later editing free |
| Locked sheets | Neither step touches a sheet with locked parts | PLAN §6.5 |
| `fill` | Behaves like `compact` until the filler (v2) exists | PLAN §9.1 |
| Safety | Both steps keep the old layout unless the objective improves | Never worse |

### Numbers
- Test sheet (7 parts spread along 880 mm of a 1000 × 500 sheet): compacted to 351 mm, remnant 647 × 500 mm reported.

---

## ADR-018 — Coarse-to-fine angle search (T2.9)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| When | Items with ≥ 37 poses (step 5°, step 1°, custom steps under 10°, or step 10° with mirroring) | PLAN §8.8 |
| Stages | Coarse = multiples of 15° plus off-grid (smart) angles → the 3 best distinct poses → every allowed angle of the same mirror side within ±7.5° of them → within ±2.5° of the best; the results of all stages are merged | PLAN §8.8 |
| Budget | Each stage uses the normal gravity budget (best 4 per pose, best 12 overall) | Same code path as other items |
| Result | 4× faster than exhaustive step 1° with an equal or better layout; 10× step 90° and a worse greedy layout on the test job (see `docs/BENCHMARKS.md`) | Recorded honestly; the ≤ 3× target is a goal for later tuning |

---

## ADR-019 — Pair clustering (T2.10)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Switch | `NestConfig::pair_min_qty: Option<u32>` (`nest.pair_clustering` + `nest.pair_min_qty`, default 10); `None` = off, no processing | PLAN §4 flexibility |
| Search | First copy at the item's first allowed angle; second copy at +180°, +90°, +270° and mirrored (0°, 180°) when those poses are allowed; 16 approach directions, each slid to contact along x and y with exact sweeps (spacing kept); minimize the convex hull of both | PLAN §8.9 |
| Accept | Pair hull < 0.95 × 2 × single hull. Convex parts never pass (their pair hull is at least two hulls) — pairing helps L, T, U shapes and the like | PLAN §8.9 |
| Composite | A new item with the same id: geometry = both copies (centred on the outline centroid, whole µm offsets), qty ⌊free/2⌋, the rest stays single; locked copies are subtracted first. Composite angles: quarter turns that keep both members on allowed angles (smart angles are not added to composites yet) | Rigid pairs; grain and rotation limits stay valid |
| Fit check | A pair is kept only if the composite fits at least one sheet kind (after margins); otherwise the item stays single so no part that fits alone is stranded | Code review |
| Output | Each composite placement is expanded into two placements of the original item (`Member::world`, exact for quarter turns); stats, merge keys and validation see ordinary parts; unplaced composites count 2 parts and weigh 2 in the objective | Export and validation need no special case |

### Numbers
- 31 L-shapes (200 × 200, 100 mm arms) on 1500 × 1000 sheets: last-sheet used length 1232.5 mm with pairs vs 1326.4 mm without (constructive); the paired layout passes the validator with tol 0.

---

## ADR-020 — CLI nesting and benchmarks (T2.11, milestone M1)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| `nest-cli nest` input | Files or folders (not recursive); every import question gets its automatic answer (as `import --auto`); quantity from the file (instances found, or `_x5` style names), `--qty` overrides | No dialog in a CLI; the import report stays available through `nest-cli import` |
| Defaults | Sheet 3000 × 1500 mm (fills along x), spacing 2 mm, edge 5 mm (PLAN Q5, Q9), rotation step 90° + smart angles, pairs from 10, objective fewest sheets, last sheet compact, quality normal (30 s), seed from the clock (printed) | PLAN §3 and §4.6 defaults; every one is a flag |
| Output folder | Default: a new `nest-output` folder next to the input (`nest-output (2)`… when it exists), so runs never mix or overwrite; `--out` writes into the given folder and replaces files there | Never delete or mix the owner's files |
| Output files | One DXF per distinct sheet layout (`export.file_pattern`, CLI default `{job}_S{n}_x{repeat}` because material and thickness are optional here), a PNG per layout (part numbers), `{job}_manifest.csv`, `parts.txt` (number → part), `nest-summary.json` | PLAN §10.2, `features.manifest` on |
| Validation | Exact validator (tolerance 1 µm) before writing; on errors nothing is written and the command fails, unless `--force` (prints a warning) | `validate.block_export_on_error = true` default, R9 |
| `nest-quick.bat` | Next to `nest-cli.exe` (in the Windows artifact); drag a folder or files onto it; settings in variables at the top; opens the output folder (`--open`) | M1: the owner runs it without a terminal |
| Bench instances | 10 ESICUP strip instances (spacing and margins 0; strips under 500 units scaled ×10 so parts have realistic mm sizes; shortest length), `-bins` variants (square sheets of the strip height, fewest sheets), corpus jobs (×1 and ×4) | PLAN §14.3; strips test quality, bins and the corpus test multi-sheet logic with real margins |
| Bench runs | Iteration-limited (quick 200, full 2000), seed 1, no time limit: identical results on any machine and thread count | Determinism (CLAUDE.md) makes regressions visible |
| Regressions | Against `testdata/bench/baseline-quick.json`: more unplaced or sheets, length > 0.5 % longer, or > 50 % slower → GitHub warning, never a failure; an invalid or incomplete layout fails CI | PLAN §14.5 "regression = warning" |
| Full suite | `bench.yml`, manual and nightly | PLAN §15.2 |

---

## ADR-021 — Logo and application icon

**Status:** Accepted (owner approved the logo, 2026-12-19) · **Date:** 2026-12-19 · **Deciders:** Owner, Claude

| Topic | Choice | Why |
|---|---|---|
| Logo | Two staircase-shaped parts (laser orange `#F97316`, teal `#2DD4BF`) that fit into each other with a constant kerf gap, on a dark slate rounded square | Shows nesting directly and stays readable at 16 px; an earlier tab-and-hole version read as a camera |
| Sources | `crates/nest-app/assets/icon/nester-logo.svg` (32 px and up) and `nester-logo-small.svg` (16–24 px, pixel grid, wider gap) | Small sizes need their own drawing to stay sharp |
| Generated files | `png/nester-<size>.png` (16–1024), `nester.ico` (16, 20, 24, 32, 40, 48, 64, 96, 128, 256; one hand-rendered image per size), `preview.png`; made by `tools/icons/build_icons.py` (resvg + Pillow) and committed | No SVG renderer at build time; the build stays fast and offline |
| .exe icon | `build.rs` in `nest-app` and `nest-cli` embeds `nester.ico` with `winresource` (MIT), Windows only; the build fails if the resource compiler is missing | A silently icon-less release is worse than a clear error; the Windows SDK comes with the required Build Tools |
| Brand colours | Logo colours become the project palette in PLAN §11.9 (owner request, 2026-12-19): orange accent, teal secondary, slate chrome, with AA-safe text shades | One visual identity from the icon to the UI |
| Window icon | `nest-app` decodes the embedded 64 px PNG with `tiny-skia` (already a workspace dependency) and passes it to `window::Settings::icon`; a decode failure falls back to the OS default icon | No new runtime dependency, never panics |

---

## ADR-022 — Layered settings system (T3.1)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Registry | One static table `nest_core::layers::REGISTRY` with every §4.3–§4.6 key: type (`Bool`, `Int`/`Float` with range, `Choice`, `Auto`, `Text`, `List`), built-in default, allowed layers, Simple/Advanced, feature flag; i18n keys derived (`setting-nest-rotation`, `…-help`) | §4.2 "every setting is declared once"; the settings UI, validation and resolution read the same table |
| Layer storage | `Overrides`: a flat JSON object of dotted keys (`{"nest.rotation":"step5"}`) | Matches the sparse JSON columns of §6.6 (`jobs.settings`, `job_items.settings`, `presets.settings`, `materials.spacing`) |
| Writes | `Overrides::set(layer, key, value)` rejects unknown keys, keys the layer may not hold (presets cannot set `spacing.*`, materials only `spacing.*`) and invalid values | Bad data never enters through the app |
| Reads | Resolution walks Item → Job → Material → Preset → App → Built-in and skips values a layer may not hold or that are invalid (hand-edited files) | A broken file degrades to the inherited value instead of failing |
| Unknown keys | Kept in the layer, written back, ignored by resolution | §4.2: newer versions' keys survive an older version |
| Derived defaults | `spacing.part_mm` (= max(2, thickness)), `spacing.zone_mm` (= part), `nest.time_limit_s` (from quality), `export.folder` (last used) resolve to `null`; the caller computes them | They depend on other data, not on settings |
| Flags | Flags are App-layer booleans `features.*`. A setting whose flag is off resolves to its built-in default with `hidden = true`; stored values are not touched | R1 (absent) and R2 (turning it back on restores the value) |
| Flags of later phases | All 20 flags are declared; `Flag::available()` lists only v1 flags for the Features page | §4.3 "the mechanism exists from v1, later features appear when they exist" |
| Provenance | `Resolved { value, source: { layer, name }, hidden }` and `Stack::inherited` (value shown next to ↺) | §4.2 badges and one-click reset |
| Reset | `reset(key)`, `reset_page("nest")`, `reset_all()` on any layer | R6 |
| Typed App settings | The GUI's typed `AppSettings` (settings.json) stays the App-layer editor model; `layers::app_layer()` converts it to sparse overrides | Avoids two competing models; the app keeps its typed fields |
| Presets | `Preset { id, name, builtin, settings }`; `.nestpreset` files are JSON with a `format` marker and version; spacing keys dropped on import, `builtin` never trusted from a file | §4.5 export/import between PCs |
| Prompt memory | `PromptMemory` (prompt id → choice) and `decide(mode, prompt, memory)` → Auto / Off / Ask / Remembered | R3, R4; stored in `prompts_memory` (T3.3) |

---

## ADR-023 — Domain records and default data (T3.2)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Records | `nest_core::model`: `Category`, `LibraryPart`, `PartRevision`, `MaterialRecord`, `SheetSizeRecord`, `MachineProfile`, `JobRecord`, `JobItemRecord`, `NestRecord`, `NestVersion` mirror the §6.6 tables one to one | The store maps rows without logic of its own |
| IDs | UUID v7 strings for user data; stable `builtin-…` ids for shipped defaults (`builtin-material-steel-3`, `builtin-sheet-3000x1500`, `builtin-preset-fast`, `builtin-machine-laser`) | Seeding is idempotent (INSERT OR IGNORE) and defaults can be found again after edits |
| Material layer | `MaterialRecord::spacing_layer()` / `apply_spacing_layer()`: the `materials.spacing` column holds only `spacing.*` keys; `spacing.part_mm` stays derived (= max(2, thickness), Q9) unless the user sets it | Q9 values remain "starting values the user tunes" and follow thickness edits |
| Presets | Built-in Fast (5 s), Normal (30 s), Max quality (deep, smart angles, pairs), Overnight (deep, time limit 8 h, smart angles) | §4.5 examples; Overnight needs a time limit so it ends by morning |
| Machine profile | One built-in Laser profile with the Q1 export defaults (R2000, closed polylines, CUT/MARK, bottom-left, no border) stored as preset-layer keys | D5: the profile abstraction exists from day one; a router profile later is just another record |
| Solution blob | `StoredSolution { solution, items: [ItemRef{part_id, rev}], sheets: [SheetRef] }`: the engine `Solution` (now `serde`) plus the meaning of its item and sheet ids; `part_counts()` feeds `nest_parts` | Lossless, and the engine types stay the single definition of a layout |
| Serde on engine types | `serde` derives on `nest-geom` original geometry and `Pose`, and on the engine solution types | Serialization is not settings, database or UI, so G11 holds; storage format versioning is done by the store (version byte) |
| Times | ISO-8601 UTC strings computed without a date crate | §6.6; no extra dependency |

---

## ADR-024 — SQLite store (T3.3)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Driver | `rusqlite` 0.44 with `bundled` SQLite (FTS5 included and verified by the tests) | §6.1; one SQLite version on every PC |
| Connection | One `Connection` per `Store`, WAL for files, `foreign_keys=ON`, 5 s busy timeout | §6.6, §6.7 (the actor of T3.5 owns the store) |
| Migrations | Numbered SQL files in `crates/nest-store/migrations/` embedded with `include_str!`, applied in one transaction; `meta.schema_version`; an existing library is copied with `VACUUM INTO backups/library-pre-migration-v{N}-{time}.sqlite` before migrating; a library from a newer version is refused untouched | §6.6; never lose the owner's library |
| Seeding | Defaults (T3.2) inserted only when the library is created (`INSERT OR IGNORE`, stable built-in ids) | Edits and archives of defaults are never undone by an update |
| Blobs | Geometry and solutions: `zstd(level 3)( version byte ‖ postcard )`; decompression capped at 512 MiB; unknown version = error | §6.6; a corrupted blob cannot exhaust memory or be misread |
| Source files | Stored zstd-compressed with a 64-bit FNV-1a hash (non-cryptographic: only "same file again") | `import.store_source_file`; no extra dependency |
| JSON columns | `Overrides::to_json` (sparse layers), tags as JSON arrays, stats and settings snapshots as JSON | §6.6, R8 |
| Full-text search | `parts_fts` external-content FTS5 table kept in sync by triggers; user input becomes quoted prefix terms (`"brack"*`), so FTS syntax in the input is harmless; ranked by bm25; archived parts skipped | §6.6, §13 target ≤ 100 ms for 10,000 parts (measured: 1–6 ms in a debug build) |
| Revisions | Immutable; a change adds `rev = max + 1` and moves `current_rev`; old revisions stay for old nests | R8, S6 |
| Nest versions | `save_nest_version` = new version number, `nest_parts` rows for search, sheet status list sized to the layouts | §12 "Ctrl+S writes a new nest version" |
| Deletion | Materials and parts are archived, never deleted; built-in presets are read-only | R2, R8 |
| Integrity | `integrity_check()` = `PRAGMA integrity_check` + FTS5 integrity + `foreign_key_check` | §12 weekly check |

---

## ADR-025 — Commands and undo (T3.4)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Model | `nest_core::commands::Doc { job, solution }`; `Command` is an enum; `apply` records the replaced values inside the command, `revert` puts them back | Data-only commands are easy to test, compare and show in the history panel; redo = apply again |
| Commands | Item field edits (name, qty, priority, material, rotation, grain, mirror, skip), add/remove items, move a row, job settings, set pose (move/rotate/mirror), lock/unlock, remove placements (to unplaced, counting sheet repeats), apply nest result | §11.7 list; manual-editing commands of Phase 5 build on `SetPose`/`SetLocked`/`RemovePlacements` |
| Item ids in results | The solution's item ids are job-table indices (as `Job::plan` makes them): removing or moving rows renumbers the placements and unplaced entries in the same command | Placements never point at the wrong part after a table edit |
| Errors | A command whose target does not exist returns an error and leaves the document untouched | Never a half-applied change |
| Drag merging | `SetPose` steps with the same `drag` id and target merge into one entry (first old pose, last new pose) | §11.7 "a drag is merged into one command" |
| History | Done/undone stacks, limit 500 entries (oldest dropped), redo cleared by a new command, `jump_to(n)` for the history panel, labels as i18n keys (`cmd-…`) | §11.7 |
| Job settings | `Job::set_settings_from` copies job-level fields and keeps items and the id counter | Undoing settings never reuses item ids |
| Tests | Property test: random sequences of valid and invalid commands; every apply→revert restores the exact state, failed applies change nothing, undo-all = start, redo-all = end (64 cases × 60 steps in CI; 1,500 cases run once) | T3.4 "Done when" |

---

## ADR-026 — Task manager, store actor and engine runner (T3.5)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Task manager | `nest_core::tasks::TaskManager`: `spawn(label, body)` starts a thread and returns `(id, Receiver<TaskResult>)` at once; progress in an atomic (0–1 or indeterminate); `cancel(id)` / `cancel_all()` set a cooperative `CancelToken`; `list()` feeds the status bar | §6.7: callers never block; per-task threads are enough for the few long tasks the app has (import, export, thumbnails, validation) and avoid starving the engine's rayon pool |
| Panics | Task bodies, engine runs and store requests run inside `catch_unwind`; a panic becomes a `Failed` result and is reported through `crash::report_task_panic`; the app keeps running | G9; T3.8 adds logging and problem reports on top |
| Engine runner | `EngineRunner::start(&NestPlan)` runs `nest_engine::engine::nest` on its own thread and forwards events through a throttle thread: `Improved` ≤ 4/s (the newest wins, held-back one flushed before the end), `Progress` ≤ 10/s; `Finished` (best, also after Stop) or `Failed` comes last | §6.7 limits; the canvas never gets flooded and never misses the final result |
| Stop | `RunHandle::stop()` cancels; measured < 500 ms to `Finished` in a debug build (engine target: < 100 ms) | §11.6 Stop keeps the best |
| Store actor | `nest_store::actor`: one `store` thread owns the `Store`; `StoreHandle::call(closure)` queues work and returns a one-shot reply channel; requests run in order; `call_wait` only for background threads and tests | §6.7 "single Connection, request channel with one-shot replies" |
| Channels | `crossbeam-channel` | §6.1; `try_recv`/`select` in the UI loop |

---

## ADR-027 — Autosave, recovery, backups and single instance (T3.6)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Paths | `nest_core::recovery::AppPaths` (via `directories`): `%APPDATA%\Nest\` with `library.sqlite`, `settings.json`, `recovery\`, `backups\`, `logs\`; `AppPaths::at(dir)` for portable use and tests | §12 |
| Atomic writes | `write_atomic`: temp file in the same folder, `sync_all`, rename over the target; temp removed on failure | §12 "written atomically"; also for `settings.json` |
| Recovery file | `recovery\<job key>.json.zst`: zstd-compressed JSON `{format, version, written_ms, job_name, job, solution}`; `Job`/`JobItem` gained `serde` derives (additive) and `repair_uid_counter()` after loading | Human-debuggable, versioned, small; restoring never reuses item ids |
| Restore prompt | `Recovery::pending(saved_ms)` lists files newer than the job's last normal save (or never saved); damaged files are skipped and left on disk | §12 "Restore / Discard"; never delete what might be the owner's only copy |
| Autosave timing | `Autosaver`: every `general.autosave_interval_s` while there are unsaved changes, and after each nest run; 0 = off; autosave never creates nest versions | §4.6, §12 |
| Killed process | Integration test re-runs the test binary as a child that autosaves in a loop, kills it, and restores a complete state | T3.6 "Done when" |
| Daily backup | `backup::daily`: `VACUUM INTO backups\library-YYYYMMDD.sqlite` once a day, keep the newest 14 daily files; manual ("Backup now"), pre-migration and pre-restore copies are never pruned | §12 |
| Restore | `backup::restore(library, backup)`: library closed; the backup is opened read-only and integrity-checked first; the current library is kept as `library-before-restore-<time>.sqlite`; WAL/SHM files removed | A wrong restore can be undone |
| Maintenance | `backup::on_start`: daily backup + integrity check when the last one is ≥ 7 days old (time in `meta`) | §12 weekly integrity check |
| Single instance | `InstanceLock::acquire`: OS file lock on `nest.lock` (`File::try_lock`, released by the OS if the app dies); a second launch writes `focus.request`, the running app polls `focus_requested()` and comes to the front | §12; no IPC dependency; file forwarding is v1.x |

---

## ADR-028 — Core strings and display units (T3.7)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Who owns which file | The app's Fluent loader (`nest-app/src/i18n.rs`, `fluent-bundle`) and `i18n/en.ftl` / `ar.ftl` belong to the GUI work; strings that nest-core produces live in `i18n/core-en.ftl` / `core-ar.ftl`, loaded into the same bundle | Two threads work in parallel; separate files avoid merge conflicts and keep one loader |
| Core keys | `nest_core::i18n::core_keys()`: every setting label, help and choice value (`setting-nest-rotation`, `…-help`, `…-step90`; auto modes share `auto-mode-*`), feature rows (`feature-x`, `-desc`, `-off`), layer names, provenance, commands (`cmd-*`), tasks, statuses, unplaced reasons, recovery/backup/crash messages | G12: the UI never builds user text in core |
| Generation | `tools/gen_core_ftl.py` writes both core files from one table (English complete, Arabic labels for every setting, value and message; help texts fall back to English) | One place to edit; Arabic stays in step |
| Checks | Tests parse both files with `fluent-syntax`; every core key exists in English; Arabic is a subset; every Simple-mode setting has an Arabic label; `cmd-`/`task-`/`reason-` literals in core sources exist | "en.ftl complete; ar.ftl skeleton" |
| Hard-coded strings | `crates/nest-core/tests/ui_strings.rs` scans `crates/nest-app/src` for literals with words passed to widgets (`text`, `button`, `tooltip`, `title`, …) or `format!` for them; `// i18n-ok: reason` marks non-text literals; runs in `cargo test --workspace` on Linux and Windows CI | §14.5 "hard-coded UI string check" without a separate CI step |
| Units | `nest_core::units`: `Units { Mm, Inch }`, `fmt_length/size/area/percent/angle/weight/duration`, thin-space thousands, trailing zeros trimmed, inches get two more decimals; `parse_length` accepts `12,5`, `12.5 mm`, `1.2cm`, `1 1/2"`, Arabic-Indic digits | G10: display only, internals stay mm/µm; D4: digits stay Western |

---

## ADR-029 — Logging, panic handling and problem reports (T3.8)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Logs | `tracing` + `tracing-subscriber` (fmt, no ANSI, thread names) + `tracing-appender` daily rolling `logs\nest.YYYY-MM-DD.log`, 14 files kept, non-blocking writer thread; `init_logging(dir, verbose)` returns a guard that flushes on exit | §6.1, §12 "rolling daily files, kept 14 days"; logging never blocks the UI |
| Panic hook | `install_panic_hook()` logs every panic with thread, `file:line` and a forced backtrace; in debug builds the default hook still prints | One place sees every panic, also on worker threads |
| Caught panics | Tasks, the engine runner and the store actor already run inside `catch_unwind` (T3.5); `report_task_panic` logs which task failed and queues a `Problem` (at most 100); the UI polls `take_problems()` and shows "Something went wrong… your work is safe" with "Create problem report" | G9; T3.8 "a panic in a worker is logged and reported without closing the app" |
| Problem report | `problem_report(input, out)`: a zip (`zip` crate, deflate only, pure Rust) with `system.txt` (version, OS, CPU threads, time, problems of this session, the user's note), the newest 3 log files, `settings.json`, and the job's DXF files **only when the user ticks "include DXF files"**; files over 50 MB are skipped | The owner's drawings stay private unless they choose to share them |

---

## ADR-030 — Headless end-to-end test (T3.9)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (autonomous run; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Where | `crates/nest-store/tests/e2e.rs` (an integration test of the highest headless crate; `nest-dxf` is a dev-dependency only) | It touches every layer below the UI (importer, library, job, engine runner, validation, store, export) without a GUI dependency, so it runs in the Linux and Windows CI jobs |
| Scenario | S1 without UI: four synthetic corpus files (12 + 3 × 3 pieces) → library parts and revisions → stored job → library reopened, job rebuilt from the stored revisions → nest through `EngineRunner` (seed 7, 40 iterations, no time limit, 2 threads) → exact validation with zero errors and every piece placed → saved nest version → library reopened, version loaded and validated again → export with the default settings → every written DXF imports again and holds every piece | Each step uses the same public API the GUI uses, so a break anywhere fails CI |
| Determinism | A second run of the same plan must give an equal `Solution`, and its export byte-identical DXFs | CLAUDE.md "same input + fixed seed + iteration limit ⇒ identical output" |
| Speed | Iteration limit only (no clock), ~1.5 s in a debug build | Stable on slow CI runners |

---

## ADR-031 — Professional GUI on Iced (T4.1–T4.7, first pass)

**Status:** Accepted · **Date:** 2026-12-19 · **Deciders:** Claude (owner asked for a complete professional GUI now; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| T4.0 mockup gate | Skipped for this pass: the owner asked directly for a working professional GUI ("make it pro"); the design system lives in `nest-app/src/theme.rs` (tokens, dark/light, Okabe-Ito part palette) and the owner reviews the real app instead of HTML mockups | Owner request; a running app is a better review object than mockups at this stage |
| Fonts and icons | Inter Regular/SemiBold (OFL) for Latin, bundled Noto Sans Arabic, Lucide icon font subset (ISC, 29 KB; layout tables removed before subsetting) | Consistent look on every Windows PC; no system font dependency |
| Text | Fluent (`i18n/en.ftl`, `i18n/ar.ftl`), Arabic falls back to English per key; a test fails when a key used in the code is missing from either file; layout is not mirrored (D4) | PLAN §11.8, D4 |
| Canvas | `iced::widget::canvas` with a cached sheet layer and an uncached overlay (hover, selection, scale bar, cursor), LOD boxes below 4 px, even-odd fill. Replaces the T0.6 instanced GPU shader | Simpler and works on both wgpu and tiny-skia; the GPU path returns if the 10,000-placement target (T4.2) is missed on the owner's PC |
| Canvas text | Every canvas label starts with U+200E (left-to-right mark) and has a finite layout width | cosmic-text lays out a right-to-left paragraph with infinite width off-screen (and overflows in debug builds) |
| State | App-local undo/redo of job snapshots (edits of the same field within 1 s merge), background threads for import, engine run, validation and export; polled every 50 ms only while busy | Keeps the UI responsive now; moves to `nest_core::commands` / `nest_core::tasks` (T3.4/T3.5) in the next pass |
| Settings | `AppSettings` (typed, serde, unknown keys kept) in `%APPDATA%\Nest\settings.json`, written atomically; a broken file is renamed `settings.broken.json` and defaults are used | Never lose or crash on a settings file; moves to the layered settings (T3.1) in the next pass |
| Run | Nest freezes a plan (items, names, geometry) so edits during a run do not change it; edits after a result mark it stale (banner); Improve runs again with a new seed and keeps the better result; exact validation runs after every run and gates export | R8, R9, PLAN §11.6 |
| Not yet done | TSV paste and batch edit (T4.4), settings search/export/import, presets UI and first-run wizard (T4.5), lock/move editing on the canvas, editors for machine profile (T4.8) | Next pass, after the owner's first check |

---

## ADR-032 — Coordinate limit in the DXF reader

**Date:** 2026-12-21

**Context.** A damaged file with an ellipse axis of 1e21 mm made the import run practically forever in curve
fitting, because f64 rounding noise at that size is far above the fitting tolerance.

**Decision.** The reader drops any path entity whose geometry, after all transforms, leaves ±10,000,000 mm
(or is not finite), and reports it under IMP008 as "coordinates out of range". The rest of the file is read.
Arcs are judged by points on the arc, not by their centre, so nearly straight bulges stay valid.

**Consequence.** Drawings placed more than 10 km from the origin lose those entities. That is far beyond any
sheet, so no setting is offered.

---

## ADR-050 — Parts and nests library (2026-12-21)

**Status:** Accepted · **Deciders:** Claude (owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Schema | Migration `0002_library`: category order, the filler columns of `parts`, `job_fillers`, two indexes. Later features add new migrations, never edit this one | Old libraries upgrade in place; F1 builds on the same tables |
| Job ↔ library link | `JobItem.part` holds part id and revision. Adding a part already in the job (same revision, no overrides) raises its quantity | R8 (old nests keep their revision); one row per part |
| Importing | Imported files are saved to the library and, unless the library screen started the import, also added to the job. A shape already in the library is linked per `import.dedupe_library` (Auto, Ask, Off) | S1, S18; no silent duplicates |
| Saved nest | A version stores the job snapshot (without geometry), materials, mirror, grain and the layout; opening it rebuilds the run from the stored part revisions and validates again | A saved nest reopens exactly, and export stays gated by validation |
| Deleting | Archive first; permanent delete only for archived parts no job or nest uses. Deleting a category moves its parts up | Nothing gets lost (PLAN §2) |
| Packages | `.nestpkg` is a zip with one `manifest.json` | One readable format for nests and parts |
| Thumbnails | Only the PNG decoder of `image` is enabled | The full codec set brings a licence `cargo deny` rejects |
| Part defaults | Rotation, grain, mirroring and priority of a part are stored in the overrides of its current revision and copied into a job line when the part is added. A new drawing keeps them | Editing them never changes a job or a saved nest |
| History | "Use this one" copies an old drawing into a new revision. "Use the newest drawings" shows the saved layout with the new drawings and validates it again (S6); the saved version is untouched until saved | Revisions never change (R8). All behind `features.revisions` |
| Older versions | An older nest version can be opened and saved as the newest; its cut marks are read-only | Cut counts belong to the current version |
| Not yet done | Drag to the canvas (after the manual editing work), hover preview, slow-click rename, grouping nests | Follow-up work |

---

## ADR-060 — Gap filler engine and job model (F1.1)

**Status:** Accepted · **Date:** 2026-12-21 · **Deciders:** Claude (owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Where | `nest_engine::filler::fill(solution, request, options, cancel)`, a step after nesting | Job parts are fixed obstacles, so filling cannot change sheets, layout or unplaced parts; it also works on a saved solution |
| Search | Per filler and sheet, one bottom-left pass over a position grid (1/16 of the part's short side, 1–25 mm, capped at 1.5 M points) merged with the positions touching placed parts; then gravity | Adding parts never frees space, so a colliding position never needs a second look; the cost is linear in positions, and hundreds of small parts stay within the time limit |
| Dead zones | The container is cut at the far edge of the job parts when the space beyond it is a useful remnant (`filler.min_remnant_*`) | The remnant reported before filling is exactly as clean after it |
| Ids | In stored solutions filler `k` has id `FILLER_ID_BASE + k`; `NestPlan::resolve` maps it to its place after the job items in `NestPlan.parts` | Validation, rendering and DXF export handle them unchanged; job quantity counts ignore them |
| Kept with the job | `Job.filled` holds the filler parts the layout uses, with limits applied; applying or removing is one undo step (`SetJob` + `ApplyResult`) | Undo, redo, save and reopen need nothing from the library |
| Statistics | `Stats` keeps job parts only; `filler_placed/area/cut_length/pierces` are separate | PLAN §9.1.6 |
| Stored blobs | `Placement.filler` changes the postcard layout of stored solutions; no format bump | No build that saves nests has been released, so there is nothing to convert |
| Last sheet | While filling is on, `compact` becomes `fill`; `none` leaves the last sheet without filler | PLAN §8.7 |

---

## ADR-070 — Manual editing core (T5.1–T5.8)

**Status:** Accepted · **Date:** 2026-12-21 · **Deciders:** Claude (owner asked to finish the plan; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Where | `nest-core/src/edit.rs`: every operation is `Solution → Solution`, no UI | One undoable step per edit, testable headless |
| Repeated sheets | An edit changes one physical sheet: it keeps its index with `repeat = 1`, the other copies follow it. A lock applies to all copies | Moving one part must not silently change the other sheets to be cut |
| Invalid positions | Dragging uses magnetic drop or refuses; arrow nudges may overlap (red, and export stays blocked) | PLAN §11.4; nudging through a neighbour is a normal way to get to the other side |
| Contact and snapping | The engine's conservative shapes and exact sweeps | An edited part is never closer than the spacing, so it passes the validator; the gap can exceed the spacing by a few hundredths of a mm |
| Partial re-nest | Kept parts become engine `FixedSheet`s; the user's lock flags are restored afterwards | Locked parts never move |

---

## ADR-071 — Manual editing in the GUI (2026-12-21)

- Canvas gestures and keys produce one `Command::EditResult` each, so every edit is one undo step; the history list jumps with `History::jump_to`.
- In the Sheets view a left drag on empty space draws a selection box; panning is middle drag or Space + drag.
- A rotated or mirrored part that no longer fits takes the nearest free place (with magnetic drop on), else stays and shows as an error.
- Improve with locked parts, and every partial re-nest, send the kept parts to the engine as fixed sheets built from today's job, so added quantities are placed too. "Re-nest sheet" re-places that sheet's parts and may use free room on other sheets.
- Nest (F5) starts from scratch, locked parts included; it can be undone.
- Edit settings live in the edit panel of the properties column.

---

## ADR-080 — The GUI edits the job only through core commands (2026-12-21)

- `App.doc` (job + layout) and `App.history` replace the GUI's own `Vec<Job>` undo stacks; `App::exec` is the one entry point for changes. `Command::Batch` groups several commands into one undo step.
- Layout item numbers are job-table row numbers. Each run keeps its frozen inputs (R8), keyed by `Doc::run`; the GUI re-indexes them to the current rows, so removing, adding or moving rows never shifts placements onto another part, and undo brings the matching inputs back.
- A result is marked outdated by comparing the job with the one that was nested (`Job::same_layout_inputs`), so undoing a change clears the mark.
- Import, checking and export run as `TaskManager` tasks; cancelling the import dialog stops reading files.
- The library database is opened at start (`App.store`) with the daily backup; the app runs without it if it cannot be opened.

---

## ADR-081 — Spreadsheet paste maps columns first; batch edit is one command (2026-12-21)

- Pasting shows a preview where each column is given a meaning (name, quantity, priority, material). "Don't ask again" stores the mapping (`paste_mapping`) and applies it to later pastes with the same number of columns; a paste it matches nothing in asks again.
- Rows are matched to parts by name only; unmatched rows and unknown materials are counted, never guessed.
- Ctrl/Shift click selects several parts; each batch edit or paste is a single `Command::Batch`, so one undo reverts it.

---

## ADR-082: Drop-down outline carries a trace of its value (CPU renderer)
**Status:** accepted (2026-12-22).
**Context:** with the tiny-skia renderer, a drop-down whose value changed from outside (language switch, undo) showed the new text drawn over the top half of the old one. `iced_tiny_skia` 0.14.1 computes the damaged area of cached text from its anchor point and ignores vertical centering, so only the lower half of the line is repainted.
**Decision:** `theme::pick` takes the shown value and adds an invisible amount (under 0.125 px) derived from it to the corner radius. The changed outline makes the renderer repaint the whole box.
**Consequences:** remove the workaround once an Iced update fixes the damage area. The wgpu renderer repaints whole frames and was never affected.

---

## ADR-090 — Windows packaging (T7.2)

**Status:** Accepted · **Date:** 2026-12-21 · **Deciders:** Claude (owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Name | "Nester" for the program, installer and window; the data folder stays `%APPDATA%\Nest` | Matches the approved logo and repository; Q7 is still open, and keeping the folder means a rename loses no data |
| Version | One source: `[workspace.package] version` in `Cargo.toml`; About shows it with the git commit; a release tag `v<version>` must match | PLAN §15.3 |
| Installer | Inno Setup 6, `installer/nest.iss`; Program Files by default, per-user install offered; English, plus Arabic when Inno Setup ships `Arabic.isl` | PLAN §15.4 |
| Uninstall | Removes the program; asks before deleting `%APPDATA%\Nest` (default No, never in silent mode) | PLAN §15.4, "disabling never deletes data" |
| Portable zip | The same files without an installer. Settings and data still go to `%APPDATA%\Nest` | No portable-data mode in the plan |
| `.nestpkg` association | Not registered yet | The app cannot open `.nestpkg` files yet; an association that does nothing is worse than none. Add it with the job package feature |
| C runtime | Linked statically on MSVC (`.cargo/config.toml`) | A clean Windows 10/11 PC needs no redistributable |
| Notices | `cargo-about` generates `THIRD-PARTY-NOTICES.txt` at package time (font and icon licences appended); About opens it | Cannot go stale; a very long text does not belong in the UI |
| CI | `package.yml` builds both files and runs a silent install → start → uninstall check; `release.yml` (tag `v*`) makes a draft release | PLAN §15.2; publishing stays manual (T7.4) |
| Signing | None (SmartScreen will warn) | Only if the product is sold (Q3) |

---

## ADR-100 — Settings search, presets, first-run wizard and machine page (T4.5, T4.8)

**Status:** Accepted · **Date:** 2026-12-22 · **Deciders:** Claude (owner asked to finish the plan; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Search | A list of the settings rows (`settings_search.rs`) matched in the current language and in English, ignoring Arabic spelling variants; a test fails when a settings row is missing from the list. A result opens its page | No rewrite of the settings window; rows of features that are off are not found (R1) |
| Presets | Stored in `settings.json` (user presets only; built-ins are in the code). Using one sets the open job's `nest.*` values to the App defaults plus the preset, as one undo step. The App defaults are not changed. The preset shown as "in use" is the one whose values the job has | Switching presets cannot leave values behind; settings export carries the presets; no database migration |
| Preset limits | `import.*` and `export.*` keys in a `.nestpreset` file are kept but not applied yet | A hidden export layer would override what the export dialog shows |
| Machine page | One machine (laser, D5). The page edits the `export.*` values that describe it: DXF version, contours, zero point, output rotation, layer names, sheet outline, parts as blocks. These moved from the Export page | One source of truth for the export format; named profiles come with the router |
| Wizard | Shown when `settings.json` does not exist: language, sheet size, material, Simple/Advanced; "Skip" writes the defaults. Can be run again from Settings | §4.5 |

---

## ADR-101 — Units, provenance and the remaining v1 settings (T4.5)

**Status:** Accepted · **Date:** 2026-12-22 · **Deciders:** Claude (owner asked to finish the plan; owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Units | `general.units` changes display and typed input only; settings, jobs and DXF stay in mm. Material thickness stays mm in names ("Steel 2 mm") | Names are how jobs refer to materials |
| Provenance | A settings row that differs from the default shows "changed" and a reset button; a quick-bar run value that differs from the App default shows "this job" | The interface has the App, material and job layers; built-in vs changed is what a user needs to see |
| Run settings without a quick-bar control | Start corner, fill direction and priority-first change the App default and the open job (one undo step) | Otherwise the switch would seem to do nothing |
| Overwrite | Default `ask`: the export dialog asks "Keep both / Replace" with "Don't ask again". An unanswered ask never replaces a file | R4; never lose a file |
| Not offered | Settings with no code behind them (combined layout, splines as polylines, GPU, render quality, spacing halo, reopen last, autosave interval) | A switch that does nothing would mislead |

---

## ADR-102: Autosave, restore and reopening the last job

- The open job is written to `recovery\<job_id>.json.zst` (`unsaved` for a job that was never saved) while it differs from the library; a normal save removes the file.
- `recovery\session.json` records which saved nest was open and whether the window closed normally.
- On start: after a normal close with `general.reopen_last` on, unsaved work comes back without a question. Otherwise `general.restore_work` decides (`ask` by default, `auto`, `off`). With nothing unsaved, `reopen_last` opens the last saved nest.
- "Discard" renames the recovery file to `.old` instead of deleting it.
- A layout that is out of date or still running is not stored; the job is.
- Only the first window reads or writes recovery files (`InstanceLock`).

---

## ADR-103: Combined export writes each layout once

With `export.layout = combined` the DXF holds every sheet layout once, side by side, named `{job}_combined.dxf`. Repeated sheets are not drawn again (a job can repeat a layout hundreds of times); the manifest's `repeat` column says how many times to cut each. PNG pictures stay one per sheet.

`export.splines` has no effect to implement: the importer converts splines to arcs within `import.curve_tolerance_mm`, so there is no spline left at export.

---

## ADR-104: Display options

- `view.color_by = status` colours parts by their sheet: cut or pending (the nest's cut marks). `order` belongs to order batching (v2) and is read as `item`.
- `view.render_quality`: `low` draws parts under 12 px as boxes, leaves out marking and part outlines, and turns anti-aliasing off (from the next start); `high` keeps detail down to 1 px; `auto` coarsens only above 3000 placed parts. The thresholds are not measured on the owner's PC yet.
- `view.gpu = off`: Iced picks its renderer from `ICED_BACKEND` at start-up and the workspace forbids `unsafe` (needed to set it in-process), so Nest starts itself once more with `ICED_BACKEND=tiny-skia` and waits for it.

## ADR-051 — Library parts onto a shown layout (2026-12-22)

**Status:** Accepted · **Deciders:** Claude (owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Adding while a layout is shown | The layout stays on screen; new pieces are unplaced until re-nested ("re-nest unlocked", S4) or placed | Locked and good parts are kept |
| Putting a part on a sheet | "Put on the sheet" in the library, then a click per piece at the nearest free spot; Esc stops. Each piece is one undo step | The library covers the canvas, so a direct drag from it is not possible; it would need a docked library panel |

## ADR-120 — Interface pass over the finished features (2026-12-22)

**Status:** Accepted · **Deciders:** Claude (owner may revise)

| Topic | Choice | Why |
|---|---|---|
| Shortcuts | One registry (`shortcuts.rs`) with an action id and default keys; changes are kept in `settings.json` under `shortcuts` (`""` = none). Settings → Shortcuts and the `?` sheet are built from it | T4.1 asks for a registry; the list cannot drift from the handlers |
| Arabic keyboard layout | When the typed character is not Latin, the physical key decides; `?` and `؟` both open the list | Ctrl+O and friends stopped working in the Arabic layout |
| Right panel | Two tabs, "Result" and "Edit sheets"; result first, seed only in Advanced | Editing pushed the result and the exact check out of sight |
| Side panels | Drag the inner edge; 260 px up to 40 % of the window, remembered | T4.1 |
| Hover details | A card above the canvas, not text drawn on it | Part numbers were drawn over it |
| A saved nest's parts | "Add its parts to the current job" adds its items and quantities; an item that is already in the job gets the quantities added | Repeat work without replacing the open job |
| Import problems | The interface builds each message from `issue-<code>` and the arguments; the English text stays for the CLI and logs | G12 |
| Mixed direction | Sizes, dates and percentages are wrapped in Unicode isolates; the layout itself is never mirrored (D4) | They read reversed in Arabic lines |
| Colours | Brand palette of PLAN §11.9 (orange accent, teal secondary), body text at least 4.5:1 in both themes (tested) | Approved logo colours |
| Menu bar | File, Edit, View, Nest, Library, Help, drawn inside the window over the toolbar; a command that cannot run now is greyed, and a feature that is off has no entry (R1) | §11.2; Iced has no native menu |
| Parts table | The side list stays the default. The table (§11.5) takes the bottom of the window and replaces the side list; it opens from the list header, the View menu or the status bar, and its height, columns and open state are remembered. Only the rows near the view are built | The canvas keeps its width; big jobs stay smooth |
| Table columns | Code and notes come from the linked library part; the maximum quantity of §11.5 is left to v2 with the fill-to-maximum feature | A job item has neither of its own |
| "Don't ask again" on import questions | A tick on each question card; on import the chosen answer is written to its `import.*` setting (Auto or Off). Settings → Import brings the question back. An ambiguous sheet border is always asked | §4, R4 |
| Menu shadow | None on the processor renderer | It painted over the first item |

**Not done here:** grouping saved nests by customer, material and month; translating the built-in material names (they are data).

---

## ADR-121 — Performance pass (T7.1)

Measured with `nest-cli perf` (new: the §13 operations on generated parts, through the calls the app makes)
and `nest-cli bench`. Numbers in BENCHMARKS.md.

| Choice | Decision | Why |
|---|---|---|
| Poles per shape | Only as many as collision tests compare (4), not "up to 16" (PLAN §8.2 step 5) | Poles only prove a collision early; the other 12 were computed and never read. Same layouts |
| Convex-hull separation | Large hulls are climbed to their farthest vertex instead of scanning every vertex for every edge | Exact on convex polygons; a disc has about a hundred hull vertices. Same layouts (property test against the plain scan) |
| Preparing items | `Problem::new_parallel`: poses and pair search of each item on the run's threads, applied in item order | Same result for any thread count (tested); first result 2.2 s → 0.6 s |
| Candidate positions | Duplicates are dropped after sorting, not with a hash set | Same candidates in the same order |
| Time limit | Sheet elimination and compaction stop at the group's time limit. They keep a reserve out of it (estimated from the construction time, at most 3/10), also after a slow construction | They ran unbounded after the limit: Fast quality took 6–14 s. Runs limited by iterations only are unchanged |
| Editor shapes | A `NestPlan` keeps the prepared part shapes; the engine run and the editor share them. A nest opened from the library prepares them on all cores at the first edit | Starting a drag took 85–350 ms on the interface thread |

With a time limit, a last sheet that needs more than the reserve is now compacted less than before, in
exchange for finishing on time; on the test jobs the last sheet was never longer (BENCHMARKS.md). The
construction itself is not bounded by the limit (§8.11 `SearchEnded` applies only to later searches).
