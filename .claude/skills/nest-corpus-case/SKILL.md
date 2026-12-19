---
name: nest-corpus-case
description: Add a new DXF edge case to the synthetic corpus (generator case, expectation, README row, Appendix A). Use when an importer bug or a new DXF feature needs a test file.
---

# Add a corpus case

1. Add a case to `crates/nest-cli/src/corpus/cases.rs` (inside `all()`), using the builders in `emit.rs`.
   Keep the emitter independent from `nest-dxf`. Give the case a short snake_case `name`.
2. Fill `Expect` honestly: `parts`, `unique_parts`, `holes`, `texts`, `border`, `part_bbox_mm`, `issues`, `notes`.
   Leave a field `None` when the result is a user choice. Semantics: `testdata/dxf/synthetic/README.md`.
3. Regenerate: `cargo run -p nest-cli -- gen-corpus`.
4. Optional independent check: `pip install ezdxf` and load the file with `ezdxf.recover.readfile` (bbox, texts).
5. Add a row to the case table in `testdata/dxf/synthetic/README.md` and tick the matching line in PLAN Appendix A if new.
6. Run `cargo test -p nest-cli` (the stale-corpus test) and the importer golden tests (`cargo test -p nest-dxf`).
