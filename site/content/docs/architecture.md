---
title: Architecture
order: 6
chapter: "06"
summary: Six-crate Rust workspace, zero-copy Mach IOSurface pipeline, isolated CEF 158 sidecar, Architecture Decision Records, and verification strategy.
prev_path: /docs/configuration/
prev_title: Configuration
---

## Workspace Crates

Slat enforces `unsafe_code = "deny"`, `unused_must_use = "deny"`, and `clippy::dbg_macro = "deny"` at the workspace root. Four of the six crates forbid `unsafe` completely:

| Crate | Unsafe Policy | Responsibility |
| --- | --- | --- |
| `slat-core` | `#![forbid(unsafe_code)]` | Pure domain state machine, Strip & Tile geometry, prefix-free Hint labeler, Dual-Layer `KeyRouter`, TOML config, SQLite WAL + FTS5 store |
| `slat-privacy` | `#![forbid(unsafe_code)]` | `adblock-rust` blocker, `HttpsFirstPolicy`, tracking-param stripping, referrer hardening, Chromium 158 lockdown catalog |
| `slat-deadbolt` | `#![forbid(unsafe_code)]` | Direct `deadbolt-client` / `deadbolt-proto` background worker over `daemon.sock`, origin guard, `zeroize` handling, `MockDeadboltBackend` |
| `slat-app` | `#![forbid(unsafe_code)]` | Native macOS Rune UI, Hint/Omnibar/Space/Library/Downloads/Deadbolt views, crash recovery, headless `--smoke` harness |
| `slat-ipc` | Scoped `unsafe` (Mach FFI) | App ↔ Engine NDJSON protocol over `AF_UNIX` and zero-copy macOS `IOSurface` Mach port pipe |
| `slat-engine` | Scoped `unsafe` (CEF/Mach FFI) | Minimal macOS CEF 158 OSR sidecar (`slat-engine` + `slat-engine-helper` packaged as `Slat Engine.app`) |

## Process Isolation & Frame Pipeline

`slat-app` runs native GPU chrome and spawns `Slat Engine.app` (`LSUIElement=1`, `MallocNanoZone=0`) with windowless off-screen rendering enabled (`windowless_rendering_enabled: 1`). If a renderer or the sidecar crashes, the native UI stays responsive and can respawn the engine cleanly.

```mermaid
flowchart LR
  subgraph APP["Slat.app (Rust + Rune)"]
    UI["Rune UI & KeyRouter"]
    CORE["slat-core (SQLite + Layout)"]
    DB["slat-deadbolt worker"]
  end
  subgraph ENG["Slat Engine.app (CEF 158 OSR)"]
    PRIV["slat-privacy (adblock + policy)"]
    CDP["Isolated-world CDP bridge"]
    OSR["Windowless renderer"]
  end
  DAEMON["Deadbolt daemon.sock"]
  UI <-->|"AF_UNIX NDJSON"| CDP
  OSR -->|"Mach IOSurface zero-copy"| UI
  DB <-->|"Peer-verified IPC"| DAEMON
  CORE --- UI
  PRIV --- OSR
```

- **Control channel**: `AF_UNIX` NDJSON carrying navigation, input, hint target geometry, input-focus state, login detection/fill, passkey relay, and context-menu messages.
- **Frame channel**: `IOSurfaceCreateMachPort` → Mach bootstrap port → `IOSurfaceLookupFromMachPort` → `rune::NativeSurface` for zero-copy GPU presentation.
- **Isolated-world bridge**: `Page.createIsolatedWorld` + `Runtime.addBinding` observes input focus, hint hit rectangles, login forms, and cosmetic CSS hiding rules without exposing browser UI to page scripts. Origin is read authoritatively from CEF `frame.url()`.

## Architecture Decision Records

| ADR | Decision |
| --- | --- |
| **0001** | Rust + Rune native UI and minimal CEF 158 OSR sidecar (`Slat Engine.app`) |
| **0002** | Spatial Strip scrolling rail and adaptive 4-pane Tile mode with `±1` residency culling |
| **0003** | Privacy lockdown (34 disabled features, 23 locked prefs) and `adblock-rust` at the request layer |
| **0004** | Direct Deadbolt daemon integration over `daemon.sock` with zeroized secrets and no passphrase prompts in Slat |
| **0005** | Companion `xchrisbailey/slat-chromium` 4-layer patchset overlay targeting Chromium 158 / CEF 158.0.7 |

## Property & Smoke Testing

- **`tear-pbt` property tests** (Rust 2024 `use tear_pbt::r#gen as pbt_gen;`):
  - Strip framing and Tile non-overlap / containment / bounded window invariants (`slat-core::layout`)
  - Hint label uniqueness and strict prefix-freedom across 1–500 targets (`slat-core::hints`)
  - Dual-Layer `KeyRouter` precedence, modal isolation, override suppression, and Spaceman WM `Option` rejection (`slat-core::keymap`, `slat-core::config`)
  - Workspace Space/Slat state machine and container normalization (`slat-core::model`)
  - HTTPS-First exemptions/round-trips and tracking parameter stripping (`slat-privacy`)
- **Headless Rune `--smoke`**: `cargo run -p slat-app -- --smoke` exercises the production `SlatApp` against `MockEngineHost`, `MockDeadboltBackend`, and an in-memory SQLite store, verifying zero Rune layout overflow warnings across all modes and overlays.
