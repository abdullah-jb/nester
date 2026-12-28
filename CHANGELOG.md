# Changelog

All notable changes to this project are documented here. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow SemVer.

## [Unreleased]

### Changed
- Nester is now open source under GPL-3.0-only (ADR-130).

### Added
- T0.1: Cargo workspace with all crates, pinned toolchain, license policy (`cargo deny`), CI on Ubuntu and Windows.
- T2.11: `nest-cli nest` (folder of DXFs → validated DXF sheets, PNG previews, manifest), `nest-quick.bat`
  (drag a folder onto it), `nest-cli bench` (quick and full suites) with a CI quick bench and a nightly full bench.
