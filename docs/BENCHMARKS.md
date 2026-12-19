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
