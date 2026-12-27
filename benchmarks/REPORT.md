# Slat 4-Tier Benchmark Report: Rust vs Blood

> [!NOTE]
> Generated directly from measured runs via `./benchmarks/run-all.sh` on **20261227T104949Z** (commit `022e5dba0868`). Raw dataset: `benchmarks/results/20261227T104949Z.json`.

## Executive Summary & Key Winners

| Tier | Dimension | Rust `--release` | Rust `--release` (checked+native) | Blood `--opt 3 --lto thin` | Verdict |
| :--- | :--- | ---: | ---: | ---: | :--- |
| Tier 1 | Cold clean build (full app+engine) | 59.82 s | 64.04 s | 19.39 s | **3.09x faster** (Blood) |
| Tier 1 | Stripped `slat-app` binary | 55.51 MiB | 56.12 MiB | 3.96 MiB | **92.9% smaller** (14.02x) |
| Tier 1 | `.app` bundle excl. CEF | 112.58 MiB | — | 16.40 MiB | **85.4% smaller** (6.86x) |
| Tier 2 | Subsystem microbenchmarks (30 suites) | Rust wins: 0 | Rust (chk) wins: 0 | Blood wins: 30 vs rel / 30 vs chk | 0 ties vs rel, 0 ties vs chk |
| Tier 3 | Warm UI frame rebuild (median) | 50.29 µs | 49.83 µs | 31.96 µs | **1.57x faster** (Blood) |
| Tier 3 | `--smoke` peak RSS | 57.0 MiB | 57.0 MiB | 22.5 MiB | **60.6% smaller** (2.54x) |
| Tier 4 | Packaged cold launch → 1st IOSurface | 293.6 ms | — | 227.1 ms | **1.29x faster** (Blood) |
| Tier 4 | 10-Slat physical RSS (app+engine+CEF) | 2050.2 MiB | — | 2049.8 MiB | ~same |
| Tier 4 | SIGKILL crash → auto-recovery → 1st frame | 303.5 ms | — | 270.3 ms | **1.12x faster** (Blood) |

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
| Cold clean release build (`slat-app` + `slat-engine` + helper) | 59.82 s | 64.04 s | 19.39 s | **3.09x faster** (Blood) |
| Core (`slat-core` vs `slat_core`) — 1-line incremental `check` | 0.34 s | — | 0.08 s | **4.03x faster** (Blood) |
| Core (`slat-core` vs `slat_core`) — 1-line incremental `test` | 1.06 s | — | 11.20 s | 10.60x slower (Rust 10.60x) |
| Core (`slat-core` vs `slat_core`) — 1-line incremental `build` (dev) | 0.48 s | — | 3.40 s | 7.14x slower (Rust 7.14x) |
| App (`slat-app` vs `slat_app`) — 1-line incremental `check` | 0.78 s | — | 0.09 s | **8.78x faster** (Blood) |
| App (`slat-app` vs `slat_app`) — 1-line incremental `test` | 4.66 s | — | 9.28 s | 1.99x slower (Rust 1.99x) |
| App (`slat-app` vs `slat_app`) — 1-line incremental `build` (dev) | 1.95 s | — | 1.01 s | **1.93x faster** (Blood) |
| Engine (`slat-engine` vs `slat_engine`) — 1-line incremental `check` | 0.84 s | — | 0.10 s | **8.59x faster** (Blood) |
| Engine (`slat-engine` vs `slat_engine`) — 1-line incremental `test` | 3.01 s | — | 6.28 s | 2.08x slower (Rust 2.08x) |
| Engine (`slat-engine` vs `slat_engine`) — 1-line incremental `build` (dev) | 1.29 s | — | 2.14 s | 1.66x slower (Rust 1.66x) |

### 1.2 Release Binary & `.app` Bundle Sizes

| Artifact | Rust `--release` (unstripped / stripped) | Rust checked+native (unstripped / stripped) | Blood `--opt 3 --lto thin` (unstripped / stripped) | Delta (Stripped, Blood vs Rust) |
| :--- | ---: | ---: | ---: | :--- |
| `slat-app` | 65.35 MiB / 55.51 MiB | 66.12 MiB / 56.12 MiB | 3.96 MiB / 3.96 MiB | **92.9% smaller** (14.02x) |
| `slat-engine` | 42.12 MiB / 35.36 MiB | 42.86 MiB / 35.91 MiB | 2.30 MiB / 2.30 MiB | **93.5% smaller** (15.38x) |
| `slat-engine-helper` | 466.3 KiB / 405.0 KiB | 466.3 KiB / 405.0 KiB | 100.8 KiB / 100.9 KiB | **75.1% smaller** (4.02x) |
| `.app` bundle (excl. 279.28 MiB CEF) | 112.58 MiB | — | 16.40 MiB | **85.4% smaller** (6.86x) |
| `.app` bundle (total incl. CEF) | 391.86 MiB | — | 295.68 MiB | **24.5% smaller** (1.33x) |

### 1.3 Verification Suite Wall Times

| Verification Gate | Rust | Blood | Delta (Blood vs Rust) |
| :--- | ---: | ---: | :--- |
| Workspace unit tests (`cargo test --workspace` vs `blood test`) | 14.46 s | 12.01 s | **1.20x faster** (Blood) |
| Headless 7-scenario `--smoke` (dev runner) | 5.14 s | 0.55 s | **9.42x faster** (Blood) |
| Model-checking suites (`./scripts/tear.sh` vs `blood test slat_verify --seeds 100`) | 17.78 s | 8.38 s | **2.12x faster** (Blood) |

## Tier 2 — Micro & Subsystem Benchmarks

### 2.1 `slat-core` vs `slat_core`

| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |
| :--- | :---: | ---: | ---: | ---: | :--- | :--- |
| `core/strip_layout_10` | us | 0.066 [0.066–0.066] (p95 0.076) | 0.066 [0.060–0.066] (p95 0.067) | 0.034 [0.034–0.034] (p95 0.034) | **1.95x faster** (Blood) | **1.95x faster** (Blood) |
| `core/tile_layout_10` | us | 0.049 [0.049–0.049] (p95 0.055) | 0.051 [0.046–0.051] (p95 0.051) | 0.026 [0.025–0.026] (p95 0.026) | **1.93x faster** (Blood) | **1.99x faster** (Blood) |
| `core/overview_layout_10` | us | 0.054 [0.053–0.054] (p95 0.059) | 0.054 [0.054–0.054] (p95 0.055) | 0.028 [0.028–0.028] (p95 0.028) | **1.95x faster** (Blood) | **1.98x faster** (Blood) |
| `core/strip_layout_50` | us | 0.140 [0.140–0.140] (p95 0.156) | 0.135 [0.129–0.138] (p95 0.139) | 0.101 [0.101–0.101] (p95 0.112) | **1.38x faster** (Blood) | **1.34x faster** (Blood) |
| `core/tile_layout_50` | us | 0.083 [0.082–0.083] (p95 0.096) | 0.082 [0.082–0.082] (p95 0.083) | 0.045 [0.045–0.045] (p95 0.045) | **1.83x faster** (Blood) | **1.82x faster** (Blood) |
| `core/overview_layout_50` | us | 0.101 [0.101–0.101] (p95 0.107) | 0.102 [0.101–0.103] (p95 0.106) | 0.059 [0.059–0.059] (p95 0.060) | **1.70x faster** (Blood) | **1.71x faster** (Blood) |
| `core/strip_layout_200` | us | 0.369 [0.362–0.373] (p95 0.401) | 0.360 [0.359–0.364] (p95 0.387) | 0.306 [0.300–0.317] (p95 0.332) | **1.21x faster** (Blood) | **1.18x faster** (Blood) |
| `core/tile_layout_200` | us | 0.220 [0.220–0.220] (p95 0.228) | 0.215 [0.215–0.216] (p95 0.217) | 0.128 [0.128–0.128] (p95 0.130) | **1.72x faster** (Blood) | **1.68x faster** (Blood) |
| `core/overview_layout_200` | us | 0.308 [0.307–0.308] (p95 0.320) | 0.312 [0.312–0.312] (p95 0.319) | 0.191 [0.190–0.191] (p95 0.194) | **1.61x faster** (Blood) | **1.64x faster** (Blood) |
| `core/hints_100` | us | 1.88 [1.83–1.88] (p95 2.00) | 1.83 [1.83–1.83] (p95 1.96) | 0.292 [0.292–0.292] (p95 0.334) | **6.42x faster** (Blood) | **6.28x faster** (Blood) |
| `core/hints_1000` | us | 13.08 [13.04–13.12] (p95 14.17) | 12.00 [11.92–12.00] (p95 12.17) | 2.88 [2.88–2.88] (p95 2.96) | **4.55x faster** (Blood) | **4.17x faster** (Blood) |
| `core/hints_10000` | us | 155.6 [152.0–156.4] (p95 161.1) | 153.4 [153.3–153.5] (p95 153.6) | 24.50 [24.50–24.54] (p95 24.62) | **6.35x faster** (Blood) | **6.26x faster** (Blood) |
| `core/keyrouter_100k` | ms | 0.443 [0.440–0.444] (p95 0.450) | 0.444 [0.444–0.444] (p95 0.450) | 0.252 [0.244–0.252] (p95 0.252) | **1.76x faster** (Blood) | **1.76x faster** (Blood) |
| `core/config_toml_roundtrip` | us | 12.29 [12.29–12.29] (p95 12.58) | 12.62 [12.62–12.67] (p95 12.92) | 0.958 [0.958–0.958] (p95 0.959) | **12.83x faster** (Blood) | **13.18x faster** (Blood) |
| `core/sqlite_history_ingest_10k` | ms | 530.5 [526.2–534.3] (p95 533.6) | 525.2 [523.1–529.2] (p95 528.7) | 431.8 [428.8–659.8] (p95 614.2) | **1.23x faster** (Blood) | **1.22x faster** (Blood) |
| `core/sqlite_fts5_search` | us | 4,673.2 [4,665.7–4,688.5] (p95 4,753.5) | 4,631.0 [4,628.1–4,637.5] (p95 4,678.9) | 2,835.0 [2,831.6–2,838.4] (p95 2,863.7) | **1.65x faster** (Blood) | **1.63x faster** (Blood) |

### 2.2 `slat-privacy` vs `slat_privacy` (3,204-rule EasyList/EasyPrivacy Corpus)

| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |
| :--- | :---: | ---: | ---: | ---: | :--- | :--- |
| `privacy/filter_compile` | ms | 1.21 [1.18–1.26] (p95 1.30) | 1.21 [1.19–1.23] (p95 1.24) | 0.366 [0.363–0.367] (p95 0.369) | **3.30x faster** (Blood) | **3.31x faster** (Blood) |
| `privacy/snapshot_save` | ms | 0.029 [0.029–0.029] (p95 0.029) | 0.029 [0.029–0.029] (p95 0.030) | 0.021 [0.021–0.021] (p95 0.022) | **1.38x faster** (Blood) | **1.39x faster** (Blood) |
| `privacy/snapshot_load` | ms | 0.282 [0.280–0.288] (p95 0.291) | 0.280 [0.279–0.281] (p95 0.284) | 0.062 [0.062–0.062] (p95 0.064) | **4.53x faster** (Blood) | **4.51x faster** (Blood) |
| `privacy/check_request_100k` | ms | 93.97 [93.40–94.85] (p95 95.10) | 96.42 [96.05–96.59] (p95 97.06) | 12.13 [12.11–12.39] (p95 12.44) | **7.75x faster** (Blood) | **7.95x faster** (Blood) |
| `privacy/cosmetic_lookup_10k` | ms | 184.9 [184.5–185.2] (p95 185.7) | 186.1 [185.9–186.2] (p95 186.3) | 38.48 [37.68–39.22] (p95 39.55) | **4.80x faster** (Blood) | **4.84x faster** (Blood) |
| `privacy/tracking_strip_100k` | ms | 7.70 [7.66–7.73] (p95 7.75) | 16.44 [16.28–16.47] (p95 16.64) | 3.78 [3.74–3.87] (p95 3.88) | **2.03x faster** (Blood) | **4.34x faster** (Blood) |
| `privacy/hardened_referrer_100k` | ms | 12.41 [12.35–12.45] (p95 12.46) | 13.93 [13.91–13.97] (p95 14.01) | 5.73 [5.54–5.95] (p95 6.03) | **2.17x faster** (Blood) | **2.43x faster** (Blood) |

- **Snapshot size:** Rust `.dat` = `298.5 KiB` vs Blood `.bdat` = `211.7 KiB` (**29.1% smaller** (1.41x)).
- **100k request block parity:** Rust blocked `23000` / 100,000 requests; Blood blocked `23000` / 100,000 requests.

### 2.3 `slat-ipc` vs `slat_ipc` (NDJSON, `AF_UNIX`, macOS Mach `IOSurface`)

| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |
| :--- | :---: | ---: | ---: | ---: | :--- | :--- |
| `ipc/ndjson_encode_100k` | ms | 8.60 [8.56–8.63] (p95 8.65) | 8.75 [8.72–8.76] (p95 8.77) | 3.89 [3.88–3.91] (p95 3.93) | **2.21x faster** (Blood) | **2.25x faster** (Blood) |
| `ipc/ndjson_decode_100k` | ms | 14.02 [13.75–14.11] (p95 14.13) | 13.93 [13.91–13.94] (p95 13.96) | 3.49 [3.47–3.55] (p95 3.62) | **4.01x faster** (Blood) | **3.99x faster** (Blood) |
| `ipc/unix_ping_pong` | us | 6.08 [6.08–6.12] (p95 9.34) | 6.08 [6.04–6.10] (p95 9.80) | 2.21 [2.17–2.21] (p95 2.46) | **2.76x faster** (Blood) | **2.75x faster** (Blood) |
| `ipc/mach_iosurface_rtt` | us | 9.58 [8.92–10.00] (p95 13.08) | 8.98 [8.71–9.31] (p95 12.42) | 7.04 [7.00–7.12] (p95 8.46) | **1.36x faster** (Blood) | **1.28x faster** (Blood) |
| `ipc/mach_iosurface_max_fps` | fps | 131,956.9 [125,910.2–136,980.4] (p95 136,521.9) | 131,329.8 [130,977.6–133,333.3] (p95 133,194.7) | 1,460,475.5 [1,457,283.0–1,499,157.1] (p95 1,492,330.1) | **11.07x faster** (Blood) | **11.12x faster** (Blood) |

### 2.4 `slat-deadbolt` vs `slat_deadbolt` (Origin Guard & v48 `AF_UNIX` Daemon)

| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |
| :--- | :---: | ---: | ---: | ---: | :--- | :--- |
| `deadbolt/origin_normalize_100k` | ms | 29.42 [29.19–29.64] (p95 29.93) | 29.27 [29.16–29.66] (p95 30.12) | 14.25 [14.22–14.30] (p95 14.32) | **2.06x faster** (Blood) | **2.05x faster** (Blood) |
| `deadbolt/unix_daemon_rtt` | us | 24.29 [23.94–24.69] (p95 28.36) | 24.58 [24.25–24.85] (p95 30.23) | 13.17 [12.88–13.42] (p95 15.00) | **1.84x faster** (Blood) | **1.87x faster** (Blood) |

## Tier 3 — Headless UI Frame & Smoke Benchmarks (`rune::Runtime` vs Blood `ui.Scene`)

| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |
| :--- | :---: | ---: | ---: | ---: | :--- | :--- |
| `ui/cold_initial_frame` | us | 2,086.6 [2,040.1–2,119.2] (p95 7,785.5) | 2,107.1 [2,091.1–2,163.2] (p95 8,195.1) | 50.00 [48.67–58.08] (p95 290.5) | **41.73x faster** (Blood) | **42.14x faster** (Blood) |
| `ui/warm_frame_rebuild` | us | 50.29 [50.17–50.54] (p95 60.54) | 49.83 [49.79–49.96] (p95 62.75) | 31.96 [31.92–31.96] (p95 34.69) | **1.57x faster** (Blood) | **1.56x faster** (Blood) |
| `ui/warm_frame_idle` | us | 0.606 [0.604–0.610] (p95 0.632) | 0.610 [0.608–0.612] (p95 0.632) | 0.010 [0.010–0.010] (p95 0.010) | **62.72x faster** (Blood) | **63.13x faster** (Blood) |
| `ui/transition_strip_scroll` | us | 75.48 [74.06–79.10] (p95 112.8) | 76.38 [74.42–79.88] (p95 110.9) | 32.29 [32.23–32.38] (p95 32.62) | **2.34x faster** (Blood) | **2.37x faster** (Blood) |
| `ui/transition_tile_reflow` | us | 277.6 [266.0–282.0] (p95 489.1) | 277.7 [254.8–279.2] (p95 489.6) | 42.48 [33.42–42.67] (p95 43.49) | **6.53x faster** (Blood) | **6.54x faster** (Blood) |
| `ui/transition_hint_filter` | us | 53.75 [52.38–58.12] (p95 289.4) | 51.98 [51.58–54.50] (p95 281.6) | 32.29 [32.29–32.33] (p95 36.16) | **1.66x faster** (Blood) | **1.61x faster** (Blood) |
| `ui/transition_omnibar_typing` | us | 305.9 [274.6–332.7] (p95 1,119.5) | 307.5 [275.7–334.4] (p95 1,164.0) | 88.29 [87.96–89.29] (p95 100.4) | **3.46x faster** (Blood) | **3.48x faster** (Blood) |
| `ui/transition_settings_tabs` | us | 347.1 [292.3–485.6] (p95 837.1) | 343.5 [301.6–485.5] (p95 837.3) | 54.06 [53.73–76.46] (p95 86.59) | **6.42x faster** (Blood) | **6.35x faster** (Blood) |

- **Heap allocations per frame:** Blood `ui.Scene` measured `3.0` allocs/frame on invalidated rebuild (`0.0` allocs/frame on idle step via `std.perf.heap_allocs()`). Rust `crates/slat-bench` enforces `#![forbid(unsafe_code)]`, so no `unsafe GlobalAlloc` wrapper is installed.

### 3.1 Release `--smoke` Binary Wall Time & Peak RSS (`/usr/bin/time -l`, 5 runs)

| Metric | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | Blood vs Rust `--release` | Blood vs Rust checked+native |
| :--- | ---: | ---: | ---: | :--- | :--- |
| Wall time (median / p95) | 206.8 ms (p95 1584.8) | 206.6 ms (p95 747.1) | 32.2 ms (p95 1262.8) | **6.42x faster** (Blood) | **6.42x faster** (Blood) |
| Peak RSS (median / p95) | 57.03 MiB (p95 58.38) | 56.95 MiB (p95 57.06) | 22.47 MiB (p95 22.48) | **60.6% smaller** (2.54x) | **60.5% smaller** (2.53x) |

## Tier 4 — Full Packaged App E2E Benchmarks (`Slat.app` vs `Slat Blood.app`)

Both packaged release bundles share the exact same pinned `Chromium Embedded Framework.framework` (`v158.0.7-slat.5`) and run against `benchmarks/fixture_server.py` on loopback `127.0.0.1`.

### 4.1 Cold Launch, Heavy Page Adblock & Crash Recovery

| E2E Scenario | Unit | Rust (`Slat.app` + `Slat Engine.app`) | Blood (`Slat Blood.app` + `Slat Engine Blood.app`) | Delta (Blood vs Rust) |
| :--- | :---: | ---: | ---: | :--- |
| Cold launch → `EngineMsg::Ready` (10 runs) | ms | 200.4 [179.2–416.2] (p95 571.3) | 162.7 [143.3–184.7] (p95 193.7) | **1.23x faster** (Blood) |
| Cold launch → first painted `IOSurface` (10 runs) | ms | 293.6 [244.0–482.0] (p95 637.5) | 227.1 [205.2–249.0] (p95 267.8) | **1.29x faster** (Blood) |
| Heavy DOM + 24 ad/tracker page load (5 runs) | ms | 69.22 [60.20–98.05] (p95 92.71) | 39.13 [32.55–91.89] (p95 81.34) | **1.77x faster** (Blood) |
| Engine `SIGKILL` → auto-recovery → 1st frame (5 runs) | ms | 303.5 [279.5–576.8] (p95 576.8) | 270.3 [260.5–298.6] (p95 293.3) | **1.12x faster** (Blood) |

- **Adblock zero-leak verification (`fixture_server.py /stats`):** Rust server blocked-endpoint hits = `0` (IPC blocked/load = `44`); Blood server blocked-endpoint hits = `0` (IPC blocked/load = `44`).

### 4.2 Physical Memory Footprint (`ps -eo pid=,ppid=,rss=` across Host + Engine + CEF Helpers)

| Workload | Rust Total RSS (Host / Engine+CEF / Procs) | Blood Total RSS (Host / Engine+CEF / Procs) | Delta (Total RSS) |
| :--- | ---: | ---: | :--- |
| Idle (0 Slats) | 527.8 MiB (18.6 / 509.2 / 5p) | 528.9 MiB (11.3 / 517.6 / 5p) | ~same |
| 1 Slat | 806.7 MiB (18.9 / 787.8 / 7p) | 805.4 MiB (11.6 / 793.8 / 7p) | ~same |
| 5 Slats | 1358.3 MiB (18.9 / 1339.3 / 11p) | 1358.8 MiB (11.6 / 1347.2 / 11p) | ~same |
| 10 Slats | 2050.2 MiB (19.0 / 2031.2 / 16p) | 2049.8 MiB (11.6 / 2038.2 / 16p) | ~same |

### 4.3 OSR 60Hz & 120Hz Synthetic Scroll Frame Pacing

| Target Cadence | Rust (p50 / p95 / p99 ms, FPS, dropped) | Blood (p50 / p95 / p99 ms, FPS, dropped) | FPS Delta |
| :--- | ---: | ---: | :--- |
| 60 Hz scroll (2.0 s) | 16.60 / 19.74 / 21.78 ms, **64.0 FPS**, 1 drop (128f) | 16.73 / 18.59 / 20.18 ms, **64.0 FPS**, 0 drop (128f) | ~1.00x (tie) |
| 120 Hz scroll (2.0 s) | 16.79 / 19.89 / 20.85 ms, **60.0 FPS**, 114 drop (120f) | 16.77 / 18.86 / 19.44 ms, **60.0 FPS**, 119 drop (120f) | ~1.00x (tie) |

## Reproducibility

Run the entire 4-tier benchmark suite from the repository root:

```bash
./benchmarks/run-all.sh
```

Raw JSON metrics are saved to `benchmarks/results/20261227T104949Z.json` and formatted into `benchmarks/REPORT.md` by `benchmarks/report.py`.
