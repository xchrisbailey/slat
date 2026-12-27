# Slat 4-Tier Benchmark Report: Rust vs Blood

> [!NOTE]
> Generated directly from measured runs via `./benchmarks/run-all.sh` on **20261227T092338Z** (commit `7772e0662ba2`). Raw dataset: `benchmarks/results/20261227T092338Z.json`.

## Executive Summary & Key Winners

| Tier | Dimension | Rust `--release` | Rust `--release` (checked+native) | Blood `--opt 3 --lto thin` | Verdict |
| :--- | :--- | ---: | ---: | ---: | :--- |
| Tier 1 | Cold clean build (full app+engine) | 59.87 s | 64.44 s | 13.61 s | **4.40x faster** (Blood) |
| Tier 1 | Stripped `slat-app` binary | 55.51 MiB | 56.12 MiB | 3.68 MiB | **93.4% smaller** (15.10x) |
| Tier 1 | `.app` bundle excl. CEF | 112.58 MiB | — | 15.85 MiB | **85.9% smaller** (7.10x) |
| Tier 2 | Subsystem microbenchmarks (30 suites) | Rust wins: 12 | Rust (chk) wins: 13 | Blood wins: 16 vs rel / 16 vs chk | 2 ties vs rel, 1 ties vs chk |
| Tier 3 | Warm UI frame rebuild (median) | 49.85 µs | 49.79 µs | 32.08 µs | **1.55x faster** (Blood) |
| Tier 3 | `--smoke` peak RSS | 57.0 MiB | 57.0 MiB | 22.3 MiB | **60.9% smaller** (2.56x) |
| Tier 4 | Packaged cold launch → 1st IOSurface | 244.8 ms | — | 222.2 ms | **1.10x faster** (Blood) |
| Tier 4 | 10-Slat physical RSS (app+engine+CEF) | 2056.0 MiB | — | 2059.2 MiB | ~same |
| Tier 4 | SIGKILL crash → auto-recovery → 1st frame | 296.7 ms | — | 297.5 ms | ~1.00x (tie) |

## Environment & Fair Baseline Methodology

| Parameter | Value |
| :--- | :--- |
| Host OS | macOS 27.2.1 (`arm64`) |
| CPU / RAM | Apple M4 Max / 36 GiB |
| Rust Toolchain | `rustc 1.100.1 (20ddd0171 2026-11-25)` / `cargo 1.100.1 (3acc79c0c 2026-11-05)` |
| Blood Toolchain | `blood 0.0.23 (#d1b78d0b, store vintage #ce5d0f30)` |
| Apple Clang | `Apple clang version 21.0.0 (clang-2100.4.1.1)` |
| Pinned CEF Framework | `v158.0.7-slat.5` (identical framework shared by both bundles) |

### Three-Way Comparison Policy

Blood `--opt 3` retains checked integer overflow traps and compiles for `BLOOD_CPU=native`. To guarantee an apples-to-apples comparison, Tiers 1–3 report **three** build configurations:

1. **Rust `--release`**: Default Cargo `--release` profile (wrapping integer arithmetic, generic arm64 target).
2. **Rust `--release` (checked+native)**: `RUSTFLAGS="-C overflow-checks=yes -C target-cpu=native"` (exact checked-arithmetic & native-CPU parity with Blood).
3. **Blood `--opt 3 --lto thin`**: `BLOOD_CPU=native blood build --opt 3 --lto thin`.

**Statistics:** Multi-sample benchmarks report `median [95% bootstrap CI] (p95)` using 2,000 deterministic bootstrap resamples (`seed=42`) over identical generated datasets and filter corpuses (`benchmarks/corpus/easylist_bench.txt`, 3,204 active rules). Rust `crates/slat-bench` enforces `#![forbid(unsafe_code)]`, matching the workspace lint policy.

## Tier 1 — Build, Artifact Size & Verification Suite Metrics

### 1.1 Cold Clean Build & 1-Line Incremental Timings

| Benchmark | Rust `--release` / dev | Rust checked+native | Blood `--opt 3 --lto thin` / dev | Delta (Blood vs Rust) |
| :--- | ---: | ---: | ---: | :--- |
| Cold clean release build (`slat-app` + `slat-engine` + helper) | 59.87 s | 64.44 s | 13.61 s | **4.40x faster** (Blood) |
| Core (`slat-core` vs `slat_core`) — 1-line incremental `check` | 0.32 s | — | 0.07 s | **4.36x faster** (Blood) |
| Core (`slat-core` vs `slat_core`) — 1-line incremental `test` | 1.04 s | — | 10.68 s | 10.28x slower (Rust 10.28x) |
| Core (`slat-core` vs `slat_core`) — 1-line incremental `build` (dev) | 0.45 s | — | 3.37 s | 7.44x slower (Rust 7.44x) |
| App (`slat-app` vs `slat_app`) — 1-line incremental `check` | 0.77 s | — | 0.08 s | **9.55x faster** (Blood) |
| App (`slat-app` vs `slat_app`) — 1-line incremental `test` | 4.87 s | — | 7.89 s | 1.62x slower (Rust 1.62x) |
| App (`slat-app` vs `slat_app`) — 1-line incremental `build` (dev) | 1.96 s | — | 1.00 s | **1.96x faster** (Blood) |
| Engine (`slat-engine` vs `slat_engine`) — 1-line incremental `check` | 0.83 s | — | 0.09 s | **9.30x faster** (Blood) |
| Engine (`slat-engine` vs `slat_engine`) — 1-line incremental `test` | 2.90 s | — | 5.92 s | 2.04x slower (Rust 2.04x) |
| Engine (`slat-engine` vs `slat_engine`) — 1-line incremental `build` (dev) | 1.31 s | — | 2.12 s | 1.61x slower (Rust 1.61x) |

### 1.2 Release Binary & `.app` Bundle Sizes

| Artifact | Rust `--release` (unstripped / stripped) | Rust checked+native (unstripped / stripped) | Blood `--opt 3 --lto thin` (unstripped / stripped) | Delta (Stripped, Blood vs Rust) |
| :--- | ---: | ---: | ---: | :--- |
| `slat-app` | 65.35 MiB / 55.51 MiB | 66.12 MiB / 56.12 MiB | 3.68 MiB / 3.68 MiB | **93.4% smaller** (15.10x) |
| `slat-engine` | 42.12 MiB / 35.36 MiB | 42.86 MiB / 35.91 MiB | 1.86 MiB / 1.86 MiB | **94.8% smaller** (19.05x) |
| `slat-engine-helper` | 466.3 KiB / 405.1 KiB | 466.3 KiB / 405.1 KiB | 100.8 KiB / 100.9 KiB | **75.1% smaller** (4.02x) |
| `.app` bundle (excl. 279.28 MiB CEF) | 112.58 MiB | — | 15.85 MiB | **85.9% smaller** (7.10x) |
| `.app` bundle (total incl. CEF) | 391.86 MiB | — | 295.13 MiB | **24.7% smaller** (1.33x) |

### 1.3 Verification Suite Wall Times

| Verification Gate | Rust | Blood | Delta (Blood vs Rust) |
| :--- | ---: | ---: | :--- |
| Workspace unit tests (`cargo test --workspace` vs `blood test`) | 14.55 s | 11.38 s | **1.28x faster** (Blood) |
| Headless 7-scenario `--smoke` (dev runner) | 5.10 s | 3.87 s | **1.32x faster** (Blood) |
| Model-checking suites (`./scripts/tear.sh` vs `blood test slat_verify --seeds 100`) | 17.85 s | 8.32 s | **2.15x faster** (Blood) |

## Tier 2 — Micro & Subsystem Benchmarks

### 2.1 `slat-core` vs `slat_core`

| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |
| :--- | :---: | ---: | ---: | ---: | :--- | :--- |
| `core/strip_layout_10` | us | 0.065 [0.065–0.065] (p95 0.066) | 0.066 [0.066–0.066] (p95 0.076) | 0.036 [0.035–0.036] (p95 0.039) | **1.83x faster** (Blood) | **1.86x faster** (Blood) |
| `core/tile_layout_10` | us | 0.049 [0.049–0.049] (p95 0.049) | 0.050 [0.050–0.050] (p95 0.052) | 0.027 [0.027–0.027] (p95 0.030) | **1.80x faster** (Blood) | **1.83x faster** (Blood) |
| `core/overview_layout_10` | us | 0.054 [0.054–0.054] (p95 0.061) | 0.054 [0.054–0.054] (p95 0.061) | 0.040 [0.040–0.040] (p95 0.041) | **1.33x faster** (Blood) | **1.34x faster** (Blood) |
| `core/strip_layout_50` | us | 0.135 [0.131–0.141] (p95 0.142) | 0.139 [0.139–0.139] (p95 0.152) | 0.111 [0.107–0.111] (p95 0.125) | **1.21x faster** (Blood) | **1.25x faster** (Blood) |
| `core/tile_layout_50` | us | 0.085 [0.085–0.085] (p95 0.094) | 0.082 [0.082–0.082] (p95 0.087) | 0.066 [0.066–0.066] (p95 0.069) | **1.29x faster** (Blood) | **1.24x faster** (Blood) |
| `core/overview_layout_50` | us | 0.102 [0.099–0.103] (p95 0.104) | 0.106 [0.105–0.106] (p95 0.114) | 0.114 [0.114–0.114] (p95 0.121) | 1.11x slower (Rust 1.11x) | 1.07x slower (Rust 1.07x) |
| `core/strip_layout_200` | us | 0.363 [0.360–0.368] (p95 0.385) | 0.367 [0.367–0.371] (p95 0.393) | 0.351 [0.351–0.354] (p95 0.379) | **1.03x faster** (Blood) | **1.05x faster** (Blood) |
| `core/tile_layout_200` | us | 0.218 [0.218–0.218] (p95 0.225) | 0.216 [0.216–0.216] (p95 0.224) | 0.220 [0.219–0.220] (p95 0.235) | ~1.00x (tie) | ~1.00x (tie) |
| `core/overview_layout_200` | us | 0.308 [0.308–0.308] (p95 0.328) | 0.312 [0.312–0.312] (p95 0.332) | 0.403 [0.403–0.403] (p95 0.417) | 1.31x slower (Rust 1.31x) | 1.29x slower (Rust 1.29x) |
| `core/hints_100` | us | 1.88 [1.88–1.88] (p95 2.04) | 1.83 [1.83–1.83] (p95 1.88) | 1.17 [1.17–1.17] (p95 1.21) | **1.61x faster** (Blood) | **1.57x faster** (Blood) |
| `core/hints_1000` | us | 14.00 [13.92–14.04] (p95 16.93) | 11.29 [11.29–11.29] (p95 11.38) | 12.40 [12.33–12.42] (p95 15.00) | **1.13x faster** (Blood) | 1.10x slower (Rust 1.10x) |
| `core/hints_10000` | us | 159.4 [158.2–159.8] (p95 162.3) | 165.5 [164.9–166.4] (p95 167.6) | 126.0 [125.8–130.9] (p95 140.4) | **1.26x faster** (Blood) | **1.31x faster** (Blood) |
| `core/keyrouter_100k` | ms | 0.443 [0.443–0.446] (p95 0.451) | 0.447 [0.447–0.449] (p95 0.481) | 0.584 [0.582–0.585] (p95 0.587) | 1.32x slower (Rust 1.32x) | 1.31x slower (Rust 1.31x) |
| `core/config_toml_roundtrip` | us | 12.62 [12.62–12.67] (p95 13.52) | 12.83 [12.83–12.88] (p95 13.04) | 0.917 [0.917–0.917] (p95 0.959) | **13.77x faster** (Blood) | **14.00x faster** (Blood) |
| `core/sqlite_history_ingest_10k` | ms | 531.3 [530.5–540.0] (p95 538.4) | 528.2 [524.7–647.0] (p95 624.0) | 773.7 [769.0–820.1] (p95 813.0) | 1.46x slower (Rust 1.46x) | 1.46x slower (Rust 1.46x) |
| `core/sqlite_fts5_search` | us | 4,653.4 [4,647.8–4,662.0] (p95 4,723.9) | 4,670.5 [4,659.4–4,684.1] (p95 4,773.4) | 5,163.5 [5,156.7–5,177.5] (p95 5,308.6) | 1.11x slower (Rust 1.11x) | 1.11x slower (Rust 1.11x) |

### 2.2 `slat-privacy` vs `slat_privacy` (3,204-rule EasyList/EasyPrivacy Corpus)

| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |
| :--- | :---: | ---: | ---: | ---: | :--- | :--- |
| `privacy/filter_compile` | ms | 1.23 [1.20–1.26] (p95 1.29) | 1.20 [1.18–1.23] (p95 1.24) | 2.30 [2.28–2.33] (p95 2.35) | 1.88x slower (Rust 1.88x) | 1.91x slower (Rust 1.91x) |
| `privacy/snapshot_save` | ms | 0.030 [0.030–0.030] (p95 0.031) | 0.029 [0.029–0.030] (p95 0.030) | 0.379 [0.379–0.379] (p95 0.379) | 12.71x slower (Rust 12.71x) | 12.85x slower (Rust 12.85x) |
| `privacy/snapshot_load` | ms | 0.284 [0.283–0.286] (p95 0.293) | 0.278 [0.277–0.279] (p95 0.292) | 2.00 [2.00–2.01] (p95 2.02) | 7.03x slower (Rust 7.03x) | 7.19x slower (Rust 7.19x) |
| `privacy/check_request_100k` | ms | 94.45 [94.08–94.72] (p95 94.98) | 97.02 [96.17–97.40] (p95 97.50) | 483.0 [480.2–485.8] (p95 489.9) | 5.11x slower (Rust 5.11x) | 4.98x slower (Rust 4.98x) |
| `privacy/cosmetic_lookup_10k` | ms | 185.5 [185.1–185.8] (p95 185.9) | 186.8 [186.7–187.2] (p95 188.8) | 128.0 [127.6–128.3] (p95 128.9) | **1.45x faster** (Blood) | **1.46x faster** (Blood) |
| `privacy/tracking_strip_100k` | ms | 7.76 [7.64–7.80] (p95 7.84) | 16.54 [16.45–16.60] (p95 16.63) | 8.28 [7.88–8.33] (p95 8.36) | 1.07x slower (Rust 1.07x) | **2.00x faster** (Blood) |
| `privacy/hardened_referrer_100k` | ms | 12.33 [12.23–12.49] (p95 12.61) | 13.71 [13.64–13.88] (p95 14.12) | 7.14 [7.06–7.24] (p95 7.84) | **1.73x faster** (Blood) | **1.92x faster** (Blood) |

- **Snapshot size:** Rust `.dat` = `298.5 KiB` vs Blood `.bdat` = `330.3 KiB` (+10.7% larger (1.11x)).
- **100k request block parity:** Rust blocked `23000` / 100,000 requests; Blood blocked `23000` / 100,000 requests.

### 2.3 `slat-ipc` vs `slat_ipc` (NDJSON, `AF_UNIX`, macOS Mach `IOSurface`)

| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |
| :--- | :---: | ---: | ---: | ---: | :--- | :--- |
| `ipc/ndjson_encode_100k` | ms | 8.79 [8.74–9.00] (p95 9.08) | 8.76 [8.73–8.78] (p95 8.96) | 8.95 [8.90–9.02] (p95 9.12) | ~1.00x (tie) | 1.02x slower (Rust 1.02x) |
| `ipc/ndjson_decode_100k` | ms | 13.58 [13.50–13.60] (p95 13.62) | 14.08 [14.04–14.11] (p95 14.14) | 18.08 [18.01–18.14] (p95 18.45) | 1.33x slower (Rust 1.33x) | 1.28x slower (Rust 1.28x) |
| `ipc/unix_ping_pong` | us | 8.67 [7.88–8.83] (p95 10.75) | 8.46 [6.50–8.79] (p95 10.59) | 7.75 [7.71–7.79] (p95 10.21) | **1.12x faster** (Blood) | **1.09x faster** (Blood) |
| `ipc/mach_iosurface_rtt` | us | 9.54 [9.31–9.79] (p95 13.47) | 9.17 [9.08–9.40] (p95 12.67) | 11.50 [11.33–11.73] (p95 13.75) | 1.21x slower (Rust 1.21x) | 1.25x slower (Rust 1.25x) |
| `ipc/mach_iosurface_max_fps` | fps | 131,668.5 [128,154.1–133,883.4] (p95 133,595.0) | 131,159.4 [123,608.8–134,319.1] (p95 133,706.1) | 370,484.7 [309,601.5–393,620.1] (p95 391,739.1) | **2.81x faster** (Blood) | **2.82x faster** (Blood) |

### 2.4 `slat-deadbolt` vs `slat_deadbolt` (Origin Guard & v48 `AF_UNIX` Daemon)

| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |
| :--- | :---: | ---: | ---: | ---: | :--- | :--- |
| `deadbolt/origin_normalize_100k` | ms | 29.65 [29.44–29.89] (p95 30.74) | 29.39 [29.25–30.02] (p95 30.41) | 13.83 [13.79–13.86] (p95 13.87) | **2.14x faster** (Blood) | **2.13x faster** (Blood) |
| `deadbolt/unix_daemon_rtt` | us | 24.08 [23.79–24.40] (p95 29.01) | 24.71 [24.38–25.21] (p95 30.92) | 12.67 [12.54–12.92] (p95 15.12) | **1.90x faster** (Blood) | **1.95x faster** (Blood) |

## Tier 3 — Headless UI Frame & Smoke Benchmarks (`rune::Runtime` vs Blood `ui.Scene`)

| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |
| :--- | :---: | ---: | ---: | ---: | :--- | :--- |
| `ui/cold_initial_frame` | us | 2,044.3 [2,026.6–2,163.8] (p95 7,470.6) | 2,107.9 [2,089.1–2,181.1] (p95 7,753.8) | 50.50 [47.38–60.58] (p95 271.3) | **40.48x faster** (Blood) | **41.74x faster** (Blood) |
| `ui/warm_frame_rebuild` | us | 49.85 [49.71–50.00] (p95 57.40) | 49.79 [49.75–49.92] (p95 53.79) | 32.08 [32.04–32.08] (p95 32.33) | **1.55x faster** (Blood) | **1.55x faster** (Blood) |
| `ui/warm_frame_idle` | us | 0.604 [0.604–0.605] (p95 0.628) | 0.582 [0.581–0.582] (p95 0.595) | 0.010 [0.010–0.010] (p95 0.010) | **59.42x faster** (Blood) | **57.20x faster** (Blood) |
| `ui/transition_strip_scroll` | us | 77.50 [75.39–82.29] (p95 109.9) | 75.56 [73.63–79.02] (p95 106.2) | 32.33 [32.29–32.42] (p95 32.67) | **2.40x faster** (Blood) | **2.34x faster** (Blood) |
| `ui/transition_tile_reflow` | us | 275.5 [250.3–277.0] (p95 479.9) | 276.8 [254.5–278.6] (p95 497.2) | 39.85 [33.60–42.67] (p95 43.19) | **6.91x faster** (Blood) | **6.95x faster** (Blood) |
| `ui/transition_hint_filter` | us | 52.06 [51.75–53.58] (p95 276.2) | 51.73 [49.33–54.33] (p95 285.8) | 32.40 [32.38–32.42] (p95 37.24) | **1.61x faster** (Blood) | **1.60x faster** (Blood) |
| `ui/transition_omnibar_typing` | us | 305.4 [276.9–333.0] (p95 1,156.5) | 308.9 [275.3–336.6] (p95 1,172.4) | 127.9 [127.6–128.9] (p95 141.6) | **2.39x faster** (Blood) | **2.41x faster** (Blood) |
| `ui/transition_settings_tabs` | us | 333.0 [286.5–484.8] (p95 813.3) | 329.0 [286.3–486.5] (p95 827.3) | 54.23 [53.88–67.08] (p95 86.60) | **6.14x faster** (Blood) | **6.07x faster** (Blood) |

- **Heap allocations per frame:** Blood `ui.Scene` measured `3.0` allocs/frame on invalidated rebuild (`0.0` allocs/frame on idle step via `std.perf.heap_allocs()`). Rust `crates/slat-bench` enforces `#![forbid(unsafe_code)]`, so no `unsafe GlobalAlloc` wrapper is installed.

### 3.1 Release `--smoke` Binary Wall Time & Peak RSS (`/usr/bin/time -l`, 5 runs)

| Metric | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | Blood vs Rust `--release` | Blood vs Rust checked+native |
| :--- | ---: | ---: | ---: | :--- | :--- |
| Wall time (median / p95) | 206.9 ms (p95 1481.0) | 207.3 ms (p95 743.1) | 34.2 ms (p95 1263.2) | **6.05x faster** (Blood) | **6.06x faster** (Blood) |
| Peak RSS (median / p95) | 57.03 MiB (p95 57.12) | 57.03 MiB (p95 57.12) | 22.31 MiB (p95 22.31) | **60.9% smaller** (2.56x) | **60.9% smaller** (2.56x) |

## Tier 4 — Full Packaged App E2E Benchmarks (`Slat.app` vs `Slat Blood.app`)

Both packaged release bundles share the exact same pinned `Chromium Embedded Framework.framework` (`v158.0.7-slat.5`) and run against `benchmarks/fixture_server.py` on loopback `127.0.0.1`.

### 4.1 Cold Launch, Heavy Page Adblock & Crash Recovery

| E2E Scenario | Unit | Rust (`Slat.app` + `Slat Engine.app`) | Blood (`Slat Blood.app` + `Slat Engine Blood.app`) | Delta (Blood vs Rust) |
| :--- | :---: | ---: | ---: | :--- |
| Cold launch → `EngineMsg::Ready` (10 runs) | ms | 180.2 [164.6–405.4] (p95 445.6) | 157.3 [147.9–173.8] (p95 182.7) | **1.15x faster** (Blood) |
| Cold launch → first painted `IOSurface` (10 runs) | ms | 244.8 [231.4–470.3] (p95 509.1) | 222.2 [215.5–242.7] (p95 256.6) | **1.10x faster** (Blood) |
| Heavy DOM + 24 ad/tracker page load (5 runs) | ms | 62.97 [61.47–111.5] (p95 103.5) | 73.28 [70.50–142.8] (p95 131.7) | 1.16x slower (Rust 1.16x) |
| Engine `SIGKILL` → auto-recovery → 1st frame (5 runs) | ms | 296.7 [268.9–551.6] (p95 550.2) | 297.5 [215.6–328.3] (p95 326.3) | ~1.00x (tie) |

- **Adblock zero-leak verification (`fixture_server.py /stats`):** Rust server blocked-endpoint hits = `0` (IPC blocked/load = `44`); Blood server blocked-endpoint hits = `0` (IPC blocked/load = `43`).

### 4.2 Physical Memory Footprint (`ps -eo pid=,ppid=,rss=` across Host + Engine + CEF Helpers)

| Workload | Rust Total RSS (Host / Engine+CEF / Procs) | Blood Total RSS (Host / Engine+CEF / Procs) | Delta (Total RSS) |
| :--- | ---: | ---: | :--- |
| Idle (0 Slats) | 530.7 MiB (18.6 / 512.1 / 5p) | 538.5 MiB (11.3 / 527.3 / 5p) | +1.5% larger (1.01x) |
| 1 Slat | 808.8 MiB (19.0 / 789.9 / 7p) | 814.6 MiB (11.5 / 803.1 / 7p) | ~same |
| 5 Slats | 1360.6 MiB (19.0 / 1341.6 / 11p) | 1366.8 MiB (11.5 / 1355.3 / 11p) | ~same |
| 10 Slats | 2056.0 MiB (19.0 / 2036.9 / 16p) | 2059.2 MiB (11.6 / 2047.7 / 16p) | ~same |

### 4.3 OSR 60Hz & 120Hz Synthetic Scroll Frame Pacing

| Target Cadence | Rust (p50 / p95 / p99 ms, FPS, dropped) | Blood (p50 / p95 / p99 ms, FPS, dropped) | FPS Delta |
| :--- | ---: | ---: | :--- |
| 60 Hz scroll (2.0 s) | 16.01 / 20.19 / 21.23 ms, **64.5 FPS**, 0 drop (129f) | 16.53 / 20.41 / 25.61 ms, **63.5 FPS**, 3 drop (127f) | ~1.00x (tie) |
| 120 Hz scroll (2.0 s) | 16.78 / 19.57 / 20.67 ms, **59.5 FPS**, 116 drop (119f) | 16.74 / 19.94 / 21.06 ms, **60.0 FPS**, 118 drop (120f) | ~1.00x (tie) |

## Reproducibility

Run the entire 4-tier benchmark suite from the repository root:

```bash
./benchmarks/run-all.sh
```

Raw JSON metrics are saved to `benchmarks/results/20261227T092338Z.json` and formatted into `benchmarks/REPORT.md` by `benchmarks/report.py`.
