# Spikes

Throw-away measurement programs for Phase 0 decisions. Each is a standalone Cargo project (own workspace),
so their dependencies never enter the product build. Results are copied into `docs/spikes/` and the ADRs.

| Spike | Task | Run |
|---|---|---|
| `polyops` | T0.4 polygon operations (ADR-002) | `cargo run --release --manifest-path spikes/polyops/Cargo.toml` |
| `collision` | T0.5 collision engine (ADR-003) | `cargo run --release --manifest-path spikes/collision/Cargo.toml` |

The T0.3 DXF spike lives in `crates/nest-dxf/examples/spike_dxf_crate.rs` (its dependency, `dxf`, stays as a test oracle).
