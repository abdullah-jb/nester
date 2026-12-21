# Nest

DXF nesting for laser cutting: a fast Windows desktop application written in Rust.

- `PLAN.md`: full plan, roadmap and progress tracker (§18)
- `CLAUDE.md`: working rules
- `docs/STATUS.md`: current status (Arabic)
- `docs/DECISIONS.md`: architecture decisions

```bash
cargo test --workspace
cargo run -p nest-cli -- --help
cargo run -p nest-app --release
```

Nest a folder of DXF files from the command line (validated DXF per sheet + PNG + manifest in a new
`nest-output` folder next to the input). On Windows, drag the folder onto `nest-quick.bat`.

```bash
cargo run --release -p nest-cli -- nest path/to/folder --sheet 3000x1500 --spacing 2 --edge-margin 5
cargo run --release -p nest-cli -- bench --suite quick --baseline testdata/bench/baseline-quick.json
```

## Windows packages

The `Package` workflow builds the installer and the portable zip on every pull request (artifact
`nester-packages`). Locally, on Windows with Inno Setup 6 and `cargo-about`:

```powershell
cargo install cargo-about --locked --features cli
./tools/package/package.ps1    # writes dist\
```
