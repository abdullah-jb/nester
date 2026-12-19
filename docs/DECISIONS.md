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
