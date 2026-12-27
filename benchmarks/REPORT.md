# Slat 4-Tier Benchmark Report: Rust vs Blood

> [!NOTE]
> Generated directly from measured runs via `./benchmarks/run-all.sh` on **20261227T101511Z** (commit `a20176cc79d6`). Raw dataset: `benchmarks/results/20261227T101511Z.json`.

## Executive Summary & Key Winners

| Tier | Dimension | Rust `--release` | Rust `--release` (checked+native) | Blood `--opt 3 --lto thin` | Verdict |
| :--- | :--- | ---: | ---: | ---: | :--- |
| Tier 1 | Cold clean build (full app+engine) | 60.90 s | 64.79 s | 19.68 s | **3.09x faster** (Blood) |
| Tier 1 | Stripped `slat-app` binary | 55.51 MiB | 56.12 MiB | 3.94 MiB | **92.9% smaller** (14.08x) |
| Tier 1 | `.app` bundle excl. CEF | 112.58 MiB | — | 16.37 MiB | **85.5% smaller** (6.88x) |
| Tier 2 | Subsystem microbenchmarks (30 suites) | Rust wins: 1 | Rust (chk) wins: 1 | Blood wins: 29 vs rel / 29 vs chk | 0 ties vs rel, 0 ties vs chk |
| Tier 3 | Warm UI frame rebuild (median) | 50.12 µs | 50.04 µs | 32.17 µs | **1.56x faster** (Blood) |
| Tier 3 | `--smoke` peak RSS | 57.1 MiB | 57.0 MiB | 22.6 MiB | **60.5% smaller** (2.53x) |
| Tier 4 | Packaged cold launch → 1st IOSurface | 220.9 ms | — | 229.1 ms | 1.04x slower (Rust 1.04x) |
| Tier 4 | 10-Slat physical RSS (app+engine+CEF) | 2050.3 MiB | — | 2050.5 MiB | ~same |
| Tier 4 | SIGKILL crash → auto-recovery → 1st frame | 292.3 ms | — | 304.0 ms | 1.04x slower (Rust 1.04x) |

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
| Cold clean release build (`slat-app` + `slat-engine` + helper) | 60.90 s | 64.79 s | 19.68 s | **3.09x faster** (Blood) |
| Core (`slat-core` vs `slat_core`) — 1-line incremental `check` | 2.38 s | — | 0.08 s | **28.08x faster** (Blood) |
| Core (`slat-core` vs `slat_core`) — 1-line incremental `test` | 1.49 s | — | 11.93 s | 8.01x slower (Rust 8.01x) |
| Core (`slat-core` vs `slat_core`) — 1-line incremental `build` (dev) | 1.85 s | — | 3.37 s | 1.82x slower (Rust 1.82x) |
| App (`slat-app` vs `slat_app`) — 1-line incremental `check` | 7.58 s | — | 0.09 s | **83.44x faster** (Blood) |
| App (`slat-app` vs `slat_app`) — 1-line incremental `test` | 4.91 s | — | 9.67 s | 1.97x slower (Rust 1.97x) |
| App (`slat-app` vs `slat_app`) — 1-line incremental `build` (dev) | 2.02 s | — | 1.01 s | **2.01x faster** (Blood) |
| Engine (`slat-engine` vs `slat_engine`) — 1-line incremental `check` | 16.76 s | — | 0.09 s | **179.86x faster** (Blood) |
| Engine (`slat-engine` vs `slat_engine`) — 1-line incremental `test` | 3.28 s | — | 7.31 s | 2.23x slower (Rust 2.23x) |
| Engine (`slat-engine` vs `slat_engine`) — 1-line incremental `build` (dev) | 1.32 s | — | 2.16 s | 1.63x slower (Rust 1.63x) |

### 1.2 Release Binary & `.app` Bundle Sizes

| Artifact | Rust `--release` (unstripped / stripped) | Rust checked+native (unstripped / stripped) | Blood `--opt 3 --lto thin` (unstripped / stripped) | Delta (Stripped, Blood vs Rust) |
| :--- | ---: | ---: | ---: | :--- |
| `slat-app` | 65.35 MiB / 55.51 MiB | 66.12 MiB / 56.12 MiB | 3.94 MiB / 3.94 MiB | **92.9% smaller** (14.08x) |
| `slat-engine` | 42.12 MiB / 35.36 MiB | 42.86 MiB / 35.91 MiB | 2.30 MiB / 2.30 MiB | **93.5% smaller** (15.39x) |
| `slat-engine-helper` | 466.3 KiB / 405.1 KiB | 466.3 KiB / 405.1 KiB | 100.8 KiB / 100.9 KiB | **75.1% smaller** (4.02x) |
| `.app` bundle (excl. 279.28 MiB CEF) | 112.58 MiB | — | 16.37 MiB | **85.5% smaller** (6.88x) |
| `.app` bundle (total incl. CEF) | 391.86 MiB | — | 295.65 MiB | **24.6% smaller** (1.33x) |

### 1.3 Verification Suite Wall Times

| Verification Gate | Rust | Blood | Delta (Blood vs Rust) |
| :--- | ---: | ---: | :--- |
| Workspace unit tests (`cargo test --workspace` vs `blood test`) | 14.93 s | 11.84 s | **1.26x faster** (Blood) |
| Headless 7-scenario `--smoke` (dev runner) | 5.01 s | 0.54 s | **9.33x faster** (Blood) |
| Model-checking suites (`./scripts/tear.sh` vs `blood test slat_verify --seeds 100`) | 17.69 s | 8.24 s | **2.15x faster** (Blood) |

## Tier 2 — Micro & Subsystem Benchmarks

### 2.1 `slat-core` vs `slat_core`

| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |
| :--- | :---: | ---: | ---: | ---: | :--- | :--- |
| `core/strip_layout_10` | us | 0.065 [0.065–0.065] (p95 0.076) | 0.066 [0.066–0.067] (p95 0.077) | 0.036 [0.033–0.036] (p95 0.036) | **1.81x faster** (Blood) | **1.84x faster** (Blood) |
| `core/tile_layout_10` | us | 0.049 [0.049–0.049] (p95 0.052) | 0.049 [0.049–0.049] (p95 0.055) | 0.026 [0.025–0.026] (p95 0.031) | **1.92x faster** (Blood) | **1.90x faster** (Blood) |
| `core/overview_layout_10` | us | 0.053 [0.053–0.053] (p95 0.059) | 0.055 [0.055–0.055] (p95 0.067) | 0.028 [0.028–0.028] (p95 0.029) | **1.87x faster** (Blood) | **1.94x faster** (Blood) |
| `core/strip_layout_50` | us | 0.140 [0.140–0.140] (p95 0.154) | 0.140 [0.140–0.140] (p95 0.155) | 0.101 [0.096–0.102] (p95 0.111) | **1.39x faster** (Blood) | **1.38x faster** (Blood) |
| `core/tile_layout_50` | us | 0.084 [0.084–0.084] (p95 0.096) | 0.084 [0.084–0.086] (p95 0.090) | 0.044 [0.044–0.044] (p95 0.047) | **1.89x faster** (Blood) | **1.90x faster** (Blood) |
| `core/overview_layout_50` | us | 0.101 [0.100–0.102] (p95 0.103) | 0.105 [0.105–0.105] (p95 0.111) | 0.060 [0.060–0.060] (p95 0.074) | **1.70x faster** (Blood) | **1.76x faster** (Blood) |
| `core/strip_layout_200` | us | 0.371 [0.366–0.376] (p95 0.410) | 0.369 [0.363–0.372] (p95 0.399) | 0.305 [0.301–0.312] (p95 0.332) | **1.22x faster** (Blood) | **1.21x faster** (Blood) |
| `core/tile_layout_200` | us | 0.217 [0.217–0.217] (p95 0.227) | 0.226 [0.226–0.227] (p95 0.242) | 0.128 [0.128–0.128] (p95 0.134) | **1.70x faster** (Blood) | **1.77x faster** (Blood) |
| `core/overview_layout_200` | us | 0.308 [0.307–0.308] (p95 0.332) | 0.312 [0.312–0.312] (p95 0.335) | 0.191 [0.191–0.191] (p95 0.199) | **1.61x faster** (Blood) | **1.63x faster** (Blood) |
| `core/hints_100` | us | 1.83 [1.83–1.88] (p95 1.96) | 1.92 [1.92–1.96] (p95 2.00) | 0.292 [0.292–0.292] (p95 0.334) | **6.28x faster** (Blood) | **6.57x faster** (Blood) |
| `core/hints_1000` | us | 12.96 [12.96–13.00] (p95 13.21) | 12.00 [12.00–12.00] (p95 12.12) | 2.88 [2.88–2.92] (p95 3.00) | **4.51x faster** (Blood) | **4.17x faster** (Blood) |
| `core/hints_10000` | us | 155.5 [155.4–162.5] (p95 177.2) | 153.2 [153.1–153.3] (p95 173.9) | 24.46 [24.42–24.50] (p95 28.17) | **6.36x faster** (Blood) | **6.26x faster** (Blood) |
| `core/keyrouter_100k` | ms | 0.457 [0.456–0.467] (p95 0.489) | 0.446 [0.446–0.449] (p95 0.477) | 0.273 [0.268–0.277] (p95 0.285) | **1.67x faster** (Blood) | **1.63x faster** (Blood) |
| `core/config_toml_roundtrip` | us | 12.46 [12.42–12.46] (p95 12.75) | 12.71 [12.67–12.71] (p95 13.00) | 0.958 [0.958–0.958] (p95 1.00) | **13.00x faster** (Blood) | **13.27x faster** (Blood) |
| `core/sqlite_history_ingest_10k` | ms | 534.6 [528.9–547.1] (p95 544.8) | 536.5 [531.7–547.7] (p95 545.9) | 434.4 [433.8–456.9] (p95 453.0) | **1.23x faster** (Blood) | **1.23x faster** (Blood) |
| `core/sqlite_fts5_search` | us | 4,682.2 [4,664.7–4,692.4] (p95 4,754.4) | 4,648.7 [4,631.1–4,661.0] (p95 4,772.9) | 2,889.3 [2,879.3–2,894.9] (p95 2,960.0) | **1.62x faster** (Blood) | **1.61x faster** (Blood) |

### 2.2 `slat-privacy` vs `slat_privacy` (3,204-rule EasyList/EasyPrivacy Corpus)

| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |
| :--- | :---: | ---: | ---: | ---: | :--- | :--- |
| `privacy/filter_compile` | ms | 1.22 [1.19–1.28] (p95 1.34) | 1.19 [1.18–1.24] (p95 1.26) | 0.370 [0.368–0.374] (p95 0.378) | **3.29x faster** (Blood) | **3.21x faster** (Blood) |
| `privacy/snapshot_save` | ms | 0.029 [0.029–0.029] (p95 0.029) | 0.029 [0.029–0.030] (p95 0.030) | 0.021 [0.021–0.021] (p95 0.021) | **1.40x faster** (Blood) | **1.40x faster** (Blood) |
| `privacy/snapshot_load` | ms | 0.282 [0.281–0.283] (p95 0.286) | 0.281 [0.279–0.282] (p95 0.290) | 0.062 [0.062–0.062] (p95 0.062) | **4.56x faster** (Blood) | **4.55x faster** (Blood) |
| `privacy/check_request_100k` | ms | 93.88 [93.66–94.28] (p95 94.70) | 97.64 [97.06–98.60] (p95 99.49) | 12.68 [12.64–12.71] (p95 12.75) | **7.40x faster** (Blood) | **7.70x faster** (Blood) |
| `privacy/cosmetic_lookup_10k` | ms | 185.5 [185.2–186.4] (p95 189.3) | 188.1 [187.7–189.2] (p95 190.6) | 38.21 [38.00–39.31] (p95 39.95) | **4.85x faster** (Blood) | **4.92x faster** (Blood) |
| `privacy/tracking_strip_100k` | ms | 7.92 [7.58–7.94] (p95 7.99) | 16.56 [16.47–16.63] (p95 16.66) | 3.69 [3.68–3.73] (p95 3.74) | **2.15x faster** (Blood) | **4.49x faster** (Blood) |
| `privacy/hardened_referrer_100k` | ms | 12.56 [12.46–12.66] (p95 12.70) | 13.80 [13.53–14.04] (p95 14.15) | 5.14 [5.10–5.24] (p95 5.32) | **2.44x faster** (Blood) | **2.69x faster** (Blood) |

- **Snapshot size:** Rust `.dat` = `298.5 KiB` vs Blood `.bdat` = `211.7 KiB` (**29.1% smaller** (1.41x)).
- **100k request block parity:** Rust blocked `23000` / 100,000 requests; Blood blocked `23000` / 100,000 requests.

### 2.3 `slat-ipc` vs `slat_ipc` (NDJSON, `AF_UNIX`, macOS Mach `IOSurface`)

| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |
| :--- | :---: | ---: | ---: | ---: | :--- | :--- |
| `ipc/ndjson_encode_100k` | ms | 9.08 [8.99–9.11] (p95 9.13) | 8.69 [8.67–8.78] (p95 8.82) | 4.03 [3.99–4.06] (p95 4.09) | **2.25x faster** (Blood) | **2.16x faster** (Blood) |
| `ipc/ndjson_decode_100k` | ms | 13.58 [13.48–13.65] (p95 13.98) | 13.94 [13.93–14.03] (p95 14.13) | 3.54 [3.50–3.56] (p95 3.59) | **3.83x faster** (Blood) | **3.93x faster** (Blood) |
| `ipc/unix_ping_pong` | us | 6.00 [6.00–6.00] (p95 9.46) | 6.33 [6.21–8.46] (p95 10.00) | 9.42 [9.38–9.46] (p95 10.79) | 1.57x slower (Rust 1.57x) | 1.49x slower (Rust 1.49x) |
| `ipc/mach_iosurface_rtt` | us | 10.00 [9.92–10.19] (p95 13.18) | 9.42 [9.29–9.50] (p95 10.92) | 4.46 [4.42–4.50] (p95 7.04) | **2.24x faster** (Blood) | **2.11x faster** (Blood) |
| `ipc/mach_iosurface_max_fps` | fps | 129,948.5 [127,900.1–130,762.8] (p95 130,669.7) | 131,546.1 [130,130.7–132,122.9] (p95 132,095.5) | 1,539,398.2 [1,476,559.6–1,586,933.8] (p95 1,579,274.5) | **11.85x faster** (Blood) | **11.70x faster** (Blood) |

### 2.4 `slat-deadbolt` vs `slat_deadbolt` (Origin Guard & v48 `AF_UNIX` Daemon)

| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |
| :--- | :---: | ---: | ---: | ---: | :--- | :--- |
| `deadbolt/origin_normalize_100k` | ms | 29.72 [29.63–30.12] (p95 30.17) | 29.78 [29.46–29.88] (p95 29.90) | 13.81 [13.74–13.98] (p95 14.17) | **2.15x faster** (Blood) | **2.16x faster** (Blood) |
| `deadbolt/unix_daemon_rtt` | us | 25.35 [25.00–25.83] (p95 31.99) | 25.60 [25.12–25.92] (p95 35.13) | 14.12 [13.88–14.38] (p95 21.56) | **1.80x faster** (Blood) | **1.81x faster** (Blood) |

## Tier 3 — Headless UI Frame & Smoke Benchmarks (`rune::Runtime` vs Blood `ui.Scene`)

| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |
| :--- | :---: | ---: | ---: | ---: | :--- | :--- |
| `ui/cold_initial_frame` | us | 2,123.7 [2,066.5–2,388.3] (p95 8,127.6) | 2,127.7 [2,098.6–2,210.5] (p95 8,106.5) | 47.67 [47.17–57.00] (p95 297.0) | **44.55x faster** (Blood) | **44.64x faster** (Blood) |
| `ui/warm_frame_rebuild` | us | 50.12 [50.00–50.25] (p95 55.75) | 50.04 [49.98–50.17] (p95 63.22) | 32.17 [32.12–32.21] (p95 32.73) | **1.56x faster** (Blood) | **1.56x faster** (Blood) |
| `ui/warm_frame_idle` | us | 0.616 [0.613–0.622] (p95 0.644) | 0.583 [0.582–0.584] (p95 0.607) | 0.010 [0.010–0.010] (p95 0.010) | **60.59x faster** (Blood) | **57.38x faster** (Blood) |
| `ui/transition_strip_scroll` | us | 78.10 [76.10–82.08] (p95 107.7) | 76.94 [74.83–79.75] (p95 112.3) | 32.54 [32.48–32.62] (p95 35.57) | **2.40x faster** (Blood) | **2.36x faster** (Blood) |
| `ui/transition_tile_reflow` | us | 276.3 [256.9–279.1] (p95 482.7) | 277.1 [261.3–278.6] (p95 481.3) | 39.69 [33.67–42.77] (p95 45.27) | **6.96x faster** (Blood) | **6.98x faster** (Blood) |
| `ui/transition_hint_filter` | us | 51.96 [51.62–54.21] (p95 277.3) | 52.52 [51.85–59.83] (p95 278.6) | 32.38 [32.35–32.42] (p95 32.88) | **1.60x faster** (Blood) | **1.62x faster** (Blood) |
| `ui/transition_omnibar_typing` | us | 311.1 [275.8–337.6] (p95 1,158.9) | 310.0 [275.4–338.5] (p95 1,170.5) | 90.35 [89.46–91.85] (p95 103.9) | **3.44x faster** (Blood) | **3.43x faster** (Blood) |
| `ui/transition_settings_tabs` | us | 334.6 [287.2–484.5] (p95 838.0) | 362.6 [294.6–485.0] (p95 820.4) | 54.15 [53.92–69.46] (p95 87.14) | **6.18x faster** (Blood) | **6.70x faster** (Blood) |

- **Heap allocations per frame:** Blood `ui.Scene` measured `3.0` allocs/frame on invalidated rebuild (`0.0` allocs/frame on idle step via `std.perf.heap_allocs()`). Rust `crates/slat-bench` enforces `#![forbid(unsafe_code)]`, so no `unsafe GlobalAlloc` wrapper is installed.

### 3.1 Release `--smoke` Binary Wall Time & Peak RSS (`/usr/bin/time -l`, 5 runs)

| Metric | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | Blood vs Rust `--release` | Blood vs Rust checked+native |
| :--- | ---: | ---: | ---: | :--- | :--- |
| Wall time (median / p95) | 208.7 ms (p95 1614.4) | 208.7 ms (p95 769.8) | 31.7 ms (p95 1269.6) | **6.59x faster** (Blood) | **6.59x faster** (Blood) |
| Peak RSS (median / p95) | 57.11 MiB (p95 58.34) | 56.98 MiB (p95 57.02) | 22.56 MiB (p95 22.59) | **60.5% smaller** (2.53x) | **60.4% smaller** (2.53x) |

## Tier 4 — Full Packaged App E2E Benchmarks (`Slat.app` vs `Slat Blood.app`)

Both packaged release bundles share the exact same pinned `Chromium Embedded Framework.framework` (`v158.0.7-slat.5`) and run against `benchmarks/fixture_server.py` on loopback `127.0.0.1`.

### 4.1 Cold Launch, Heavy Page Adblock & Crash Recovery

| E2E Scenario | Unit | Rust (`Slat.app` + `Slat Engine.app`) | Blood (`Slat Blood.app` + `Slat Engine Blood.app`) | Delta (Blood vs Rust) |
| :--- | :---: | ---: | ---: | :--- |
| Cold launch → `EngineMsg::Ready` (10 runs) | ms | 156.7 [151.5–422.8] (p95 441.7) | 155.9 [146.3–178.9] (p95 208.2) | ~1.00x (tie) |
| Cold launch → first painted `IOSurface` (10 runs) | ms | 220.9 [214.9–497.2] (p95 513.2) | 229.1 [214.1–263.9] (p95 421.7) | 1.04x slower (Rust 1.04x) |
| Heavy DOM + 24 ad/tracker page load (5 runs) | ms | 65.67 [45.13–206.6] (p95 186.6) | 84.01 [73.32–205.1] (p95 190.5) | 1.28x slower (Rust 1.28x) |
| Engine `SIGKILL` → auto-recovery → 1st frame (5 runs) | ms | 292.3 [274.3–563.1] (p95 562.6) | 304.0 [289.3–325.5] (p95 321.3) | 1.04x slower (Rust 1.04x) |

- **Adblock zero-leak verification (`fixture_server.py /stats`):** Rust server blocked-endpoint hits = `0` (IPC blocked/load = `43`); Blood server blocked-endpoint hits = `0` (IPC blocked/load = `43`).

### 4.2 Physical Memory Footprint (`ps -eo pid=,ppid=,rss=` across Host + Engine + CEF Helpers)

| Workload | Rust Total RSS (Host / Engine+CEF / Procs) | Blood Total RSS (Host / Engine+CEF / Procs) | Delta (Total RSS) |
| :--- | ---: | ---: | :--- |
| Idle (0 Slats) | 526.8 MiB (18.5 / 508.3 / 5p) | 530.4 MiB (11.4 / 519.0 / 5p) | ~same |
| 1 Slat | 804.8 MiB (18.8 / 785.9 / 7p) | 806.0 MiB (11.6 / 794.4 / 7p) | ~same |
| 5 Slats | 1357.1 MiB (18.9 / 1338.2 / 11p) | 1357.8 MiB (11.6 / 1346.2 / 11p) | ~same |
| 10 Slats | 2050.3 MiB (18.9 / 2031.3 / 16p) | 2050.5 MiB (11.6 / 2038.9 / 16p) | ~same |

### 4.3 OSR 60Hz & 120Hz Synthetic Scroll Frame Pacing

| Target Cadence | Rust (p50 / p95 / p99 ms, FPS, dropped) | Blood (p50 / p95 / p99 ms, FPS, dropped) | FPS Delta |
| :--- | ---: | ---: | :--- |
| 60 Hz scroll (2.0 s) | 16.29 / 19.89 / 21.76 ms, **64.0 FPS**, 0 drop (128f) | 16.07 / 20.60 / 27.74 ms, **64.0 FPS**, 4 drop (128f) | ~1.00x (tie) |
| 120 Hz scroll (2.0 s) | 16.87 / 19.00 / 19.88 ms, **60.0 FPS**, 119 drop (120f) | 16.65 / 19.90 / 21.45 ms, **60.0 FPS**, 117 drop (120f) | ~1.00x (tie) |

## Reproducibility

Run the entire 4-tier benchmark suite from the repository root:

```bash
./benchmarks/run-all.sh
```

Raw JSON metrics are saved to `benchmarks/results/20261227T101511Z.json` and formatted into `benchmarks/REPORT.md` by `benchmarks/report.py`.
