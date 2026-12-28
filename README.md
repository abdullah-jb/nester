<img src="crates/nest-app/assets/icon/png/nester-128.png" alt="Nester logo" width="96">

# Nester

**Open-source DXF nesting for laser cutting.** Nester takes your part drawings, arranges them on steel sheets
with as little waste as it can, and writes cut-ready DXF files. It is a Windows desktop application written in
Rust, works fully offline, and speaks English and Arabic.

> **Status: in development.** There is no release yet. Expect changes, and check exported files before cutting.

## What it does

- **Imports real-world DXF files** with its own reader (R12, R2000, binary): joins loose lines, closes small
  gaps, removes duplicates, finds holes, and reports problems instead of crashing.
- **Nests** parts on one or more sheets, with spacing, margins, rotation rules, mirroring and grain direction.
- **Validates every layout** on the original geometry before export: no overlaps, spacing respected.
- **Exports** one DXF per sheet (R12 or R2000), PNG previews and a parts list.
- **Gives the same result** for the same input, seed and iteration limit.

Work in progress (open pull requests): a parts and nests library, manual editing on the sheet, a gap filler
and a Windows installer.

## Build and run

Needs stable Rust (the version is pinned in `rust-toolchain.toml`). On Windows, also install the Visual Studio
Build Tools ("Desktop development with C++"). On Linux, the GUI needs
`libxkbcommon-dev libwayland-dev libvulkan-dev libfontconfig-dev pkg-config`.

```bash
cargo run -p nest-app --release          # the application
cargo run -p nest-cli -- --help          # command line
cargo test --workspace
```

Nest a folder of DXF files from the command line (the results go to a new `nest-output` folder next to the
input). On Windows, you can also drag the folder onto `nest-quick.bat`.

```bash
cargo run --release -p nest-cli -- nest path/to/folder --sheet 3000x1500 --spacing 2 --edge-margin 5
```

## Project documents

- [`PLAN.md`](PLAN.md): scope, architecture and roadmap
- [`docs/DECISIONS.md`](docs/DECISIONS.md): architecture decisions
- [`docs/USER_GUIDE.md`](docs/USER_GUIDE.md) · [بالعربية](docs/USER_GUIDE.ar.md): short user guide
- [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md): nesting benchmarks
- [`CONTRIBUTING.md`](CONTRIBUTING.md): how to report problems and send changes

## License

Copyright © 2026 Abdallah.

Nester is free software: you can redistribute it and/or modify it under the terms of the GNU General Public
License, version 3, as published by the Free Software Foundation. It is distributed in the hope that it will be
useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A
PARTICULAR PURPOSE. See [`LICENSE`](LICENSE).

Third-party material keeps its own license: the bundled fonts and icons
([`crates/nest-app/assets/fonts`](crates/nest-app/assets/fonts)) and the ESICUP benchmark instances
([`testdata/bench/esicup`](testdata/bench/esicup/NOTICE.md)).
