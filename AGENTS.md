# Slat Agent Guide

**Slat** is a keyboard-first macOS daily-driver browser built in Rust (edition 2024), `anomalyco/rune` (native GPU UI), and a minimal macOS CEF 158 off-screen rendering (OSR) sidecar.

## Issue Tracker

Issues and specs live in GitHub Issues for `xchrisbailey/slat` via the `gh` CLI. See [docs/agents/issue-tracker.md](docs/agents/issue-tracker.md) and [docs/agents/triage-labels.md](docs/agents/triage-labels.md).

## Domain Docs

- [GLOSSARY.md](GLOSSARY.md): authoritative terminology (**Space**, **Strip**, **Tile mode**, **Slat**, **Hint mode**, **Vault**, **Filter list**).
- [docs/agents/rune.md](docs/agents/rune.md): Rune UI, OKLCH theming, zero-overflow, and headless smoke conventions.
- [docs/agents/releasing.md](docs/agents/releasing.md): version-bump releases, Developer ID signing, notarization, and CI secrets.
- ADRs in `docs/adr/`:
  - [0001-rust-rune-and-cef-osr-sidecar.md](docs/adr/0001-rust-rune-and-cef-osr-sidecar.md)
  - [0002-spatial-strip-and-adaptive-tile-layout.md](docs/adr/0002-spatial-strip-and-adaptive-tile-layout.md)
  - [0003-privacy-and-adblock-at-request-layer.md](docs/adr/0003-privacy-and-adblock-at-request-layer.md)
  - [0004-deadbolt-direct-daemon-autofill.md](docs/adr/0004-deadbolt-direct-daemon-autofill.md)
  - [0005-slat-chromium-patchset-fork.md](docs/adr/0005-slat-chromium-patchset-fork.md)
  - [0006-blood-1to1-rewrite-and-benchmarking.md](docs/adr/0006-blood-1to1-rewrite-and-benchmarking.md)

## Workspace Layout

### Rust Workspace (`crates/`)
- `crates/slat-core`: pure domain state machine, Strip & Tile layout geometry, prefix-free Hint labeler, Dual-Layer `KeyRouter`, TOML config loader, SQLite WAL + FTS5 store (`#![forbid(unsafe_code)]`).
- `crates/slat-ipc`: App ↔ Engine NDJSON protocol over `AF_UNIX` and zero-copy macOS Mach `IOSurface` frame pipe.
- `crates/slat-privacy`: `adblock-rust` blocker, `HttpsFirstPolicy`, and Helium-inspired Chromium 158 lockdown catalog (`#![forbid(unsafe_code)]`).
- `crates/slat-deadbolt`: direct `deadbolt-client` / `deadbolt-proto` background worker over `daemon.sock` (`#![forbid(unsafe_code)]`).
- `crates/slat-engine`: minimal macOS CEF 158 OSR sidecar (`slat-engine` + `slat-engine-helper` packaged as `Slat Engine.app`).
- `crates/slat-app`: native macOS Rune UI, Vimium/Hint/Deadbolt UX, crash recovery, and headless `--smoke` harness (`#![forbid(unsafe_code)]`).
- `crates/slat-tear`: `tear-host` model-based & concurrent test suites (`ui-state-machine`, `engine-ipc-recovery`, `deadbolt-passkey-async`, `osr-frame-pipeline`, `#![forbid(unsafe_code)]`).

### Blood Workspace (`blood/`, `toolchain = "0.0.25"`)
- `blood/pkg/slat_core`: 1:1 domain state machine, Strip/Tile/Overview layout, Hints, KeyRouter, TOML config, and macOS `libsqlite3` WAL + FTS5 store.
- `blood/pkg/slat_privacy`: pure-Blood EasyList/uBlock network + cosmetic adblock engine, `HttpsFirstPolicy`, tracking-param stripper, and Chromium 158 policy catalog.
- `blood/pkg/slat_ipc`: wire-compatible `v2` NDJSON `AF_UNIX` transport and macOS Mach `IOSurface` receiver (`0x534C_4154`).
- `blood/pkg/slat_deadbolt`: pure-Blood Deadbolt `daemon.sock` (`v48`) async worker and mock layer.
- `blood/pkg/slat_engine`: macOS CEF 158 OSR sidecar (`Slat Engine Blood.app`) sharing pinned `Chromium Embedded Framework.framework`.
- `blood/pkg/slat_app`: native macOS Blood `pkg/ui` GPU app with zero-copy `IOSurfaceRef` viewports, OKLCH themes, auto-updater, and headless `--smoke` harness.
- `blood/pkg/slat_verify`: `pkg/verify` property and model-checking suites mirroring all 4 `slat-tear` suites.
- `blood/pkg/slat_bench` & `benchmarks/`: 4-tier Rust vs Blood benchmark harness and report generator.

## Verification Gate

Run before committing or closing any ticket:

- `cargo fmt --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- `cargo run -p slat-app -- --smoke` (once `slat-app` smoke suite is in place)
- `./scripts/tear.sh` (runs all 4 `tear` model-based test suites against `slat-tear`)
- `./scripts/blood-verify.sh` (runs `blood check`, `blood lint`, `blood test`, and Blood `--smoke` / `slat_verify` in `blood/`)

## Coding Standards

- Rust edition 2024, `resolver = "3"`.
- Workspace lints: `unsafe_code = "deny"`, `unused_must_use = "deny"`, `clippy::dbg_macro = "deny"`.
- `#![forbid(unsafe_code)]` in `slat-core`, `slat-privacy`, `slat-deadbolt`, and `slat-app`.
- Scoped `#[allow(unsafe_code)]` with explicit `// SAFETY:` comments strictly for Mach/IOSurface & CEF FFI in `slat-ipc` and `slat-engine`.
- In Rust 2024 `tear-pbt` tests, `gen` is a reserved keyword: import `use tear_pbt::r#gen as pbt_gen;`.
- Spaceman WM compatibility: never bind `Option`/`Option+Shift` chords or intercept 3-finger trackpad swipes.
- Public-repo hygiene: never commit user home paths, secrets, tokens, or `.db*` files; resolve `$HOME` paths dynamically at runtime.
