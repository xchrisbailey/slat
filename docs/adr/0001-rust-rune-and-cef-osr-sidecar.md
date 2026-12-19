# ADR 0001: Rust + Rune Native UI and Minimal CEF 158 OSR Sidecar

- **Status:** Accepted
- **Date:** 2026-12-19

## Context

Slat aims to be a keyboard-first macOS daily-driver browser with instant startup, crisp GPU-accelerated native chrome (Spaces rail, Strip/Tile spatial canvas, Hint badges, Omnibar, Deadbolt picker), and full modern web compatibility (Google, GitHub, Linear, Gmail, Figma, Turnstile).

## Decision

1. **Native Rune UI (`slat-app`)**: Build the browser chrome and spatial workspace in Rust using `anomalyco/rune` (`#![forbid(unsafe_code)]`), keeping all UI overlays (Omnibar, Find bar, Hint badges, Deadbolt picker/banner) native to Rune rather than injecting page-visible DOM chrome.
2. **Dedicated CEF 158 OSR Sidecar (`slat-engine` + `Slat Engine.app`)**: Isolate Chromium Embedded Framework 158 in a separate macOS `.app` bundle (`LSUIElement=1`, `MallocNanoZone=0`) running windowless off-screen rendering (`windowless_rendering_enabled: 1`).
3. **IPC & Zero-Copy Frame Transfer (`slat-ipc`)**: Communicate control/input/DOM messages over `AF_UNIX` NDJSON and transfer GPU frames zero-copy via macOS `IOSurfaceCreateMachPort` -> Mach bootstrap port -> `IOSurfaceLookupFromMachPort` -> `rune::NativeSurface`.
4. **Isolated-World CDP Bridge**: Attach internal DOM observers (input focus, clickable hint geometry, login form detection/filling, cosmetic CSS injection) via CEF CDP (`Page.createIsolatedWorld` + `Runtime.addBinding`), reading `origin` authoritatively from CEF `frame.url()`.

## Consequences

- `slat-app` stays `#![forbid(unsafe_code)]` and remains responsive even if a renderer process or sidecar crashes (enabling automatic sidecar respawn).
- `unsafe` is strictly localized to Mach/IOSurface FFI in `slat-ipc` and CEF/Mach FFI in `slat-engine`.
