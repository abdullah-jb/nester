---
name: nest-bench
description: Run the Nest benchmarks (quick or full), compare with the baseline, record results in docs/BENCHMARKS.md and flag regressions. Use after any change to nest-engine or nest-geom, and before ticking an engine task.
---

# Run the benchmarks

1. Build and run the quick suite against the baseline (release build; results do not depend on threads):
   `cargo run --release -p nest-cli -- bench --suite quick --baseline testdata/bench/baseline-quick.json`
   - The suite is iteration-limited with seed 1, so the same code gives the same layouts on any machine.
   - `REGRESSION:` lines: more sheets, more unplaced pieces, a length more than 0.5 % longer, or 50 % slower.
     Times are noisy; quality regressions are real and need a reason or a fix before the task is done.
   - A non-zero exit means an invalid or incomplete layout: that is a bug, use the `debug` skill.
2. For larger engine changes, run the full suite (about 31 s on 4 cores):
   `cargo run --release -p nest-cli -- bench --suite full`
3. Record the result in `docs/BENCHMARKS.md` (date, commit, what changed):
   `cargo run --release -p nest-cli -- bench --suite quick --append docs/BENCHMARKS.md`
   then add one line above the table that says what changed and why the numbers moved.
4. When a change improves quality on purpose, refresh the baseline in the same commit and say so in the
   commit message: `... bench --suite quick --json testdata/bench/baseline-quick.json`.
5. Useful options: `--only <text>` (instances whose name contains it), `--iterations N`, `--json <file>`.

Instances: ESICUP strip-packing instances in `testdata/bench/esicup/` (no spacing or margins; strips under
500 units are scaled ×10 to mm; length is reported in the instance's units; utilization = density),
`<name>-bins` (the same parts on square sheets with the strip height as side, fewest sheets), and
`corpus-1x` / `corpus-4x` (the synthetic corpus on 3000 × 1500 and 2500 × 1250 sheets, spacing 2 mm, edge
5 mm, rotation 90° with smart angles).
