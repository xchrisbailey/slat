# ADR 0005: Slat Chromium Patchset Overlay Under CEF 158 (`xchrisbailey/slat-chromium`)

- **Status:** Accepted
- **Date:** 2026-12-19

## Context

Slat v1 uses stock CEF 158 (`158.0.7`) paired with runtime feature flags, `RequestContext` preferences, and `adblock-rust` (`ADR 0003`). While sufficient to block ads and silence Chrome background services at runtime, stock CEF 158 still:
- Excludes proprietary codecs (`H.264`, `AAC`, `HEVC`), preventing playback on common video platforms.
- Includes Chrome desktop subsystems, fallback SwiftShader binaries, and compiled-in Google service endpoints.
- Lacks Blink/Canvas/WebGL/Audio anti-fingerprinting farbling and navigation-layer tracking-parameter stripping.
- Lacks deterministic OSR `IOSurface` resize-generation tagging and per-container `CefRequestContext` privacy/storage isolation hooks.

## Decision

1. **Companion Overlay Repository (`xchrisbailey/slat-chromium`)**:
   - Maintain a clean, ordered patchset overlay, GN configuration (`gn/args.macos-arm64.gn`), and reproducible Apple Silicon build scripts in `xchrisbailey/slat-chromium` rather than vendoring Chromium source into `xchrisbailey/slat`.
   - Target Chromium **`158.0.8127.108`** (`refs/branch-heads/8127`, rev `5ff9b21a37fbc784561076fb23670ae4694bb605`) and CEF **`158.0.7`** (`89004482e7003e635a6178275ac8c294c1512103`).
2. **Strict CEF C-API ABI Compatibility**:
   - Custom builds MUST remain ABI-compatible with Slat's pinned `cef = "=158.1.0"` and `cef-dll-sys = "158.1.0+158.0.7"`. Expose new toggles through Chromium switches, preferences, or existing DevTools/isolated-world hooks unless intentionally bumping `cef-rs` in lockstep.
3. **Four Ordered Patch Layers**:
   - `patches/00-ungoogled/`: domain substitution and compile-time removal of Google telemetry/update/field-trial endpoints.
   - `patches/10-helium-privacy/`: deterministic per-`(eTLD+1, session)` Canvas/WebGL/Audio farbling, hardware/font surface reduction, and navigation-layer tracking cleanup (preserving `PrivateStateTokens` for Turnstile).
   - `patches/20-slat-osr/`: OSR `IOSurface` frame pacing, resize-generation alignment, and framework slimming.
   - `patches/30-slat-features/`: per-Space isolated container hooks and opt-in runtime Widevine CDM readiness (`enable_widevine = true` without redistributing proprietary CDM binaries).
4. **External Cache & SHA256-Pinned Releases**:
   - Large Chromium/CEF source checkouts live outside git under `$SLAT_CHROMIUM_BUILD_DIR` (default `~/Library/Caches/slat-chromium`).
   - Built `arm64` `Chromium Embedded Framework.framework` tarballs (`.tar.zst` + `.sha256` + `manifest.json`) are published to GitHub Releases on `xchrisbailey/slat-chromium` and consumed via SHA256 verification by `scripts/build-engine-bundle.sh` (while preserving `CEF_PATH` overrides).

## Consequences

- `xchrisbailey/slat` stays pure-Rust, fast to clone, and passes standard CI without compiling Chromium on every commit.
- Milestone upgrades rebase small, categorized patch series (`00`..`30`) rather than maintaining a monolithic fork history.
