# Changelog

All notable changes to this project are documented here. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow SemVer.

## [Unreleased]

### Added
- T7.2: Windows installer (Inno Setup) and portable zip, built and checked in CI; draft release on version tags;
  About screen with version, commit and third-party notices; application icon.
- T0.1: Cargo workspace with all crates, pinned toolchain, license policy (`cargo deny`), CI on Ubuntu and Windows.
- T2.11: `nest-cli nest` (folder of DXFs → validated DXF sheets, PNG previews, manifest), `nest-quick.bat`
  (drag a folder onto it), `nest-cli bench` (quick and full suites) with a CI quick bench and a nightly full bench.
