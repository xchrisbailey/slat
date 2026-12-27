# ADR 0006: Side-by-Side 1:1 Slat Rewrite in Blood (`v0.0.23`) and 4-Tier Benchmarking

- **Status:** Accepted
- **Date:** 2026-12-27

## Context

Slat is a ~42.3k LOC Rust + `anomalyco/rune` + CEF 158 macOS daily-driver browser spanning 7 crates (`slat-core`, `slat-privacy`, `slat-ipc`, `slat-deadbolt`, `slat-engine`, `slat-app`, `slat-tear`). To evaluate `anomalyco/blood` (`v0.0.23`) on a full production desktop browser workload and generate a rigorous, apples-to-apples performance, memory, build-speed, and binary-size comparison against Rust Slat, we are executing a complete 1:1 rewrite of Slat in Blood.

## Decision

1. **Side-by-Side Workspace (`blood/workspace.blood`)**:
   - Place the Blood rewrite in `blood/` inside `xchrisbailey/slat`, pinned to `toolchain: "0.0.23"`, mirroring every Rust crate under `blood/pkg/`:
     - `slat_core`, `slat_privacy`, `slat_ipc`, `slat_deadbolt`, `slat_engine`, `slat_app`, `slat_verify` (port of `slat-tear`), and `slat_bench`.
   - Share binary/static assets directly with `crates/` rather than duplicating them:
     - Pinned `Chromium Embedded Framework.framework` (`scripts/cef-release.env`).
     - Isolated-world JS bridges (`crates/slat-engine/src/{bridge.js,passkey_hook.js,passkey_relay.js}`).
     - Bundled SIL OFL fonts (`crates/slat-app/assets/fonts/`) and `AppIcon.icns` (`crates/slat-app/assets/icons/AppIcon.icns`).
2. **Full 1:1 Rewrite Including CEF 158 Sidecar (`slat_engine`)**:
   - Rewrite both `slat-engine` and `slat-engine-helper` in Blood (`Slat Engine Blood.app`), using a thin ObjC/C23 CEF 158.0.7 C-API shim (`native/cef_capi_shim.m`) strictly for `SlatNsApplication` (`CefAppProtocol`), dynamic framework loading, and C-API handler trampolines.
   - Cache CEF 158.0.7 C-API headers outside git (`~/Library/Caches/slat/cef-headers/158.0.7/`, SHA256-verified) so `blood/` builds independently of Cargo's `target/`.
3. **FFI Boundaries and Pure-Blood Subsystems**:
   - **SQLite (`slat_core`)**: Use a thin C23 FFI wrapper (`native/slat_sqlite.c`) over macOS `/usr/lib/libsqlite3` to guarantee 100% WAL + FTS5 schema parity and bidirectional database compatibility with Rust `slat-core`.
   - **Adblock (`slat_privacy`)**: Implement a **100% pure-Blood** EasyList/uBlock network + cosmetic filter engine and versioned binary `.bdat` snapshot format (replacing `adblock-rust`).
   - **Deadbolt (`slat_deadbolt`)**: Implement a **100% pure-Blood** client speaking Deadbolt's `daemon.sock` line-delimited JSON protocol (`v=48`) over `std.sys.Unix` with Blood structured concurrency (`std.tasks.PoolTasks`).
   - **IPC & Mach OSR Pipe (`slat_ipc`)**: Maintain exact wire compatibility with Rust Slat (`PROTOCOL_VERSION = 2` externally tagged `snake_case` NDJSON over `AF_UNIX`, and `FRAME_MSG_ID = 0x534C_4154` Mach `IOSurface` messages via `native/slat_mach.c`), enforced by bidirectional Rust↔Blood App/Engine cross-interop gates.
   - **Native GPU UI (`slat_app`)**: Build on Blood `pkg/ui` (`UI_WINDOW_UNIFIED_TOOLBAR`, zero-copy `IOSurfaceRef` external texture slots `1..=64` via `Window.bind_external` / `ImageId.external`, `pkg/color` OKLCH themes, `ui.inbox.darwin`, headless `ui.Window.headless` + `ui.FakeShell` for `--smoke`), using a thin `native/slat_mac.m` helper for CoreText font registration, Dock icon, traffic-light inset `(12.0, 10.0)`, and drag-region wiring.
   - **Auto-Updater Security**: Because Blood's `std.crypto` / `tls` is pre-alpha and unaudited, delegate HTTPS download, SHA-256 verification, DMG mount, and `codesign`/`spctl` verification to macOS system binaries (`/usr/bin/curl`, `/usr/bin/shasum`, `/usr/bin/hdiutil`, `/usr/bin/ditto`, `/usr/bin/codesign`, `/usr/sbin/spctl`, `/usr/libexec/PlistBuddy`), matching Rust `slat-app/src/updater.rs`.
4. **4-Tier Fair Benchmark Methodology (`benchmarks/`)**:
   - Compare Rust Slat vs Blood Slat across Build/Artifact, Micro/Subsystem, Headless UI Frame & Smoke, and Full Packaged E2E (`Slat.app` vs `Slat Blood.app` against a deterministic local HTTP fixture server and identical CEF framework).
   - Because Blood `--opt 3` retains checked integer overflow traps, report **both** Rust default `--release` and Rust `--release -C overflow-checks=yes -C target-cpu=native` alongside Blood `--opt 3 --lto thin` with `BLOOD_CPU=native`.

## Consequences

- Both implementations evolve side-by-side in one repository with verifiable protocol, database, and UI parity.
- All unsafe/FFI code in Blood is isolated to explicit `package.blood` `ffi` blocks and narrow C23/ObjC shims, keeping domain, privacy, IPC framing, Deadbolt, UI state, and verification suites pure Blood.
- Benchmark results are reproducible on any Apple Silicon Mac via `./benchmarks/run-all.sh`.
