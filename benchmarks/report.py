#!/usr/bin/env python3
"""Generate benchmarks/REPORT.md from a raw 4-tier Rust vs Blood benchmark JSON file.

Computes medians, p95/p99, deterministic 95% bootstrap confidence intervals (seed=42),
and fair speedup/delta ratios comparing:
  - Blood --opt 3 --lto thin (BLOOD_CPU=native)
  - Rust --release (default Cargo release profile)
  - Rust --release (checked+native: -C overflow-checks=yes -C target-cpu=native)
"""

from __future__ import annotations

import argparse
import json
import math
import os
import random
import re
import sys
from pathlib import Path
from typing import Any


def sanitize_home_paths(text: str) -> str:
    """Replace any accidental user home directory paths with $HOME."""
    home = os.path.expanduser("~")
    if home and home != "/":
        text = text.replace(home, "$HOME")
    text = re.sub(r"/Users/[A-Za-z0-9._-]+", "$HOME", text)
    text = re.sub(r"/home/[A-Za-z0-9._-]+", "$HOME", text)
    return text


def percentile(sorted_vals: list[float], p: float) -> float:
    if not sorted_vals:
        return 0.0
    if len(sorted_vals) == 1:
        return sorted_vals[0]
    idx = max(0.0, min(1.0, p)) * (len(sorted_vals) - 1)
    lo = int(math.floor(idx))
    hi = int(math.ceil(idx))
    frac = idx - lo
    return sorted_vals[lo] + (sorted_vals[hi] - sorted_vals[lo]) * frac


def median_val(vals: list[float]) -> float:
    if not vals:
        return 0.0
    return percentile(sorted(vals), 0.50)


def bootstrap_median_ci95(vals: list[float], n_boot: int = 2000, seed: int = 42) -> tuple[float, float]:
    n = len(vals)
    if n == 0:
        return (0.0, 0.0)
    if n == 1:
        return (vals[0], vals[0])
    if n < 5:
        return (min(vals), max(vals))
    rng = random.Random(seed)
    meds: list[float] = []
    for _ in range(n_boot):
        sample = [vals[rng.randrange(n)] for _ in range(n)]
        sample.sort()
        meds.append(percentile(sample, 0.50))
    meds.sort()
    return (percentile(meds, 0.025), percentile(meds, 0.975))


def fmt_num(v: float, unit: str = "") -> str:
    if abs(v) >= 1000.0:
        return f"{v:,.1f}"
    if abs(v) >= 100.0:
        return f"{v:.1f}"
    if abs(v) >= 10.0:
        return f"{v:.2f}"
    if abs(v) < 1.0 or unit == "s":
        return f"{v:.3f}"
    return f"{v:.2f}"


def fmt_bytes(b: int | float | None) -> str:
    if b is None:
        return "—"
    v = float(b)
    if v >= 1024.0 * 1024.0:
        return f"{v / (1024.0 * 1024.0):.2f} MiB"
    if v >= 1024.0:
        return f"{v / 1024.0:.1f} KiB"
    return f"{int(v)} B"


def fmt_speedup(blood_val: float, rust_val: float, higher_is_better: bool = False) -> str:
    if blood_val <= 0.0 or rust_val <= 0.0:
        return "—"
    ratio = (blood_val / rust_val) if higher_is_better else (rust_val / blood_val)
    if abs(ratio - 1.0) < 0.02:
        return f"~1.00x (tie)"
    if ratio > 1.0:
        return f"**{ratio:.2f}x faster** (Blood)"
    inv = 1.0 / ratio
    return f"{inv:.2f}x slower (Rust {inv:.2f}x)"


def fmt_size_delta(blood_bytes: int | float, rust_bytes: int | float) -> str:
    if blood_bytes <= 0 or rust_bytes <= 0:
        return "—"
    pct = ((blood_bytes - rust_bytes) / rust_bytes) * 100.0
    ratio = rust_bytes / blood_bytes
    if pct < -1.0:
        return f"**{abs(pct):.1f}% smaller** ({ratio:.2f}x)"
    if pct > 1.0:
        return f"+{pct:.1f}% larger ({blood_bytes / rust_bytes:.2f}x)"
    return "~same"


def fmt_metric_cell(entry: dict[str, Any] | None) -> str:
    if not entry:
        return "—"
    unit = entry.get("unit", "")
    samples = entry.get("samples", [])
    med = entry.get("median", median_val(samples))
    p95 = entry.get("p95", percentile(sorted(samples), 0.95) if samples else med)
    if len(samples) >= 5:
        lo, hi = bootstrap_median_ci95(samples)
        return f"{fmt_num(med, unit)} [{fmt_num(lo, unit)}–{fmt_num(hi, unit)}] (p95 {fmt_num(p95, unit)})"
    if len(samples) > 1:
        return f"{fmt_num(med, unit)} (p95 {fmt_num(p95, unit)})"
    return f"{fmt_num(med, unit)}"


def index_benchmarks(tier_obj: dict[str, Any] | None) -> dict[str, dict[str, Any]]:
    if not tier_obj:
        return {}
    return {b["name"]: b for b in tier_obj.get("benchmarks", [])}


def build_report(data: dict[str, Any], raw_json_rel: str) -> str:
    meta = data.get("meta", {})
    t1 = data.get("tier1", {})
    t2 = data.get("tier2", {})
    t3 = data.get("tier3", {})
    t4 = data.get("tier4", {})

    r2_rel = index_benchmarks(t2.get("rust_release"))
    r2_chk = index_benchmarks(t2.get("rust_checked"))
    b2 = index_benchmarks(t2.get("blood_release"))

    r3_rel = index_benchmarks(t3.get("rust_release"))
    r3_chk = index_benchmarks(t3.get("rust_checked"))
    b3 = index_benchmarks(t3.get("blood_release"))

    r4 = index_benchmarks(t4.get("rust_release"))
    b4 = index_benchmarks(t4.get("blood_release"))

    lines: list[str] = []
    lines.append("# Slat 4-Tier Benchmark Report: Rust vs Blood")
    lines.append("")
    lines.append(
        "> [!NOTE]\n"
        f"> Generated directly from measured runs via `./benchmarks/run-all.sh` on **{meta.get('captured_at_utc', 'unknown')}** "
        f"(commit `{meta.get('git_commit', 'unknown')[:12]}`). Raw dataset: `{raw_json_rel}`."
    )
    lines.append("")

    # --- Executive Summary ---
    lines.append("## Executive Summary & Key Winners")
    lines.append("")

    # Compute Tier 2 win/loss counts against Rust --release and Rust checked+native
    t2_names = [n for n in b2.keys() if n in r2_rel]
    blood_wins_rel = 0
    rust_wins_rel = 0
    ties_rel = 0
    blood_wins_chk = 0
    rust_wins_chk = 0
    ties_chk = 0
    for name in t2_names:
        higher = bool((b2[name].get("extra") or {}).get("higher_is_better", False))
        bv = b2[name]["median"] or b2[name]["mean"]
        rv = r2_rel[name]["median"] or r2_rel[name]["mean"]
        if bv > 0.0 and rv > 0.0:
            ratio = (bv / rv) if higher else (rv / bv)
            if abs(ratio - 1.0) < 0.02:
                ties_rel += 1
            elif ratio > 1.0:
                blood_wins_rel += 1
            else:
                rust_wins_rel += 1
        if name in r2_chk:
            cv = r2_chk[name]["median"] or r2_chk[name]["mean"]
            if bv > 0.0 and cv > 0.0:
                cratio = (bv / cv) if higher else (cv / bv)
                if abs(cratio - 1.0) < 0.02:
                    ties_chk += 1
                elif cratio > 1.0:
                    blood_wins_chk += 1
                else:
                    rust_wins_chk += 1

    # Headline bullets
    cold = t1.get("cold_build_sec", {})
    sizes = t1.get("binary_sizes", {})
    bundles = t1.get("bundle_sizes_no_cef", {})
    smoke = t3.get("smoke_binary", {})

    lines.append("| Tier | Dimension | Rust `--release` | Rust `--release` (checked+native) | Blood `--opt 3 --lto thin` | Verdict |")
    lines.append("| :--- | :--- | ---: | ---: | ---: | :--- |")

    if cold.get("rust_release") and cold.get("blood_release"):
        rr = cold["rust_release"]
        rc = cold.get("rust_checked", 0.0)
        br = cold["blood_release"]
        lines.append(
            f"| Tier 1 | Cold clean build (full app+engine) | {rr:.2f} s | {rc:.2f} s | {br:.2f} s | {fmt_speedup(br, rr)} |"
        )

    r_app_s = (sizes.get("rust_release", {}).get("slat-app") or {}).get("stripped", 0)
    b_app_s = (sizes.get("blood_release", {}).get("slat-app") or {}).get("stripped", 0)
    rc_app_s = (sizes.get("rust_checked", {}).get("slat-app") or {}).get("stripped", 0)
    if r_app_s and b_app_s:
        lines.append(
            f"| Tier 1 | Stripped `slat-app` binary | {fmt_bytes(r_app_s)} | {fmt_bytes(rc_app_s)} | {fmt_bytes(b_app_s)} | {fmt_size_delta(b_app_s, r_app_s)} |"
        )

    if bundles.get("rust_app_bytes") and bundles.get("blood_app_bytes"):
        lines.append(
            f"| Tier 1 | `.app` bundle excl. CEF | {fmt_bytes(bundles['rust_app_bytes'])} | — | {fmt_bytes(bundles['blood_app_bytes'])} | {fmt_size_delta(bundles['blood_app_bytes'], bundles['rust_app_bytes'])} |"
        )

    lines.append(
        f"| Tier 2 | Subsystem microbenchmarks ({len(t2_names)} suites) | Rust wins: {rust_wins_rel} | Rust (chk) wins: {rust_wins_chk} | Blood wins: {blood_wins_rel} vs rel / {blood_wins_chk} vs chk | {ties_rel} ties vs rel, {ties_chk} ties vs chk |"
    )

    if "ui/warm_frame_rebuild" in r3_rel and "ui/warm_frame_rebuild" in b3:
        rv = r3_rel["ui/warm_frame_rebuild"]["median"]
        cv = r3_chk.get("ui/warm_frame_rebuild", {}).get("median", 0.0)
        bv = b3["ui/warm_frame_rebuild"]["median"]
        lines.append(
            f"| Tier 3 | Warm UI frame rebuild (median) | {rv:.2f} µs | {cv:.2f} µs | {bv:.2f} µs | {fmt_speedup(bv, rv)} |"
        )

    if smoke.get("rust_release") and smoke.get("blood_release"):
        r_rss = smoke["rust_release"].get("peak_rss_mib_median", 0.0)
        c_rss = smoke.get("rust_checked", {}).get("peak_rss_mib_median", 0.0)
        b_rss = smoke["blood_release"].get("peak_rss_mib_median", 0.0)
        lines.append(
            f"| Tier 3 | `--smoke` peak RSS | {r_rss:.1f} MiB | {c_rss:.1f} MiB | {b_rss:.1f} MiB | {fmt_size_delta(b_rss, r_rss)} |"
        )

    if "e2e/cold_launch_first_frame_ms" in r4 and "e2e/cold_launch_first_frame_ms" in b4:
        rv = r4["e2e/cold_launch_first_frame_ms"]["median"]
        bv = b4["e2e/cold_launch_first_frame_ms"]["median"]
        lines.append(
            f"| Tier 4 | Packaged cold launch → 1st IOSurface | {rv:.1f} ms | — | {bv:.1f} ms | {fmt_speedup(bv, rv)} |"
        )

    if "e2e/memory_10_slats_mib" in r4 and "e2e/memory_10_slats_mib" in b4:
        rv = r4["e2e/memory_10_slats_mib"]["median"]
        bv = b4["e2e/memory_10_slats_mib"]["median"]
        lines.append(
            f"| Tier 4 | 10-Slat physical RSS (app+engine+CEF) | {rv:.1f} MiB | — | {bv:.1f} MiB | {fmt_size_delta(bv, rv)} |"
        )

    if "e2e/crash_recovery_ms" in r4 and "e2e/crash_recovery_ms" in b4:
        rv = r4["e2e/crash_recovery_ms"]["median"]
        bv = b4["e2e/crash_recovery_ms"]["median"]
        lines.append(
            f"| Tier 4 | SIGKILL crash → auto-recovery → 1st frame | {rv:.1f} ms | — | {bv:.1f} ms | {fmt_speedup(bv, rv)} |"
        )

    lines.append("")

    # --- Environment & Methodology ---
    lines.append("## Environment & Fair Baseline Methodology")
    lines.append("")
    machine = meta.get("machine", {})
    tc = meta.get("toolchains", {})
    mem_gib = float(machine.get("mem_bytes", 0)) / (1024.0 ** 3)
    lines.append("| Parameter | Value |")
    lines.append("| :--- | :--- |")
    lines.append(f"| Host OS | macOS {machine.get('macos_version', 'unknown')} (`{machine.get('arch', 'arm64')}`) |")
    lines.append(f"| CPU / RAM | {machine.get('cpu', 'unknown')} / {mem_gib:.0f} GiB |")
    lines.append(f"| Rust Toolchain | `{tc.get('rustc', 'unknown')}` / `{tc.get('cargo', 'unknown')}` |")
    lines.append(f"| Blood Toolchain | `{tc.get('blood', 'unknown')}` |")
    lines.append(f"| Apple Clang | `{tc.get('clang', 'unknown')}` |")
    lines.append(f"| Pinned CEF Framework | `{meta.get('cef_release_tag', 'v158.0.7-slat.5')}` (identical framework shared by both bundles) |")
    lines.append("")
    lines.append("### Three-Way Comparison Policy")
    lines.append("")
    lines.append(
        "Blood `--opt 3` retains checked integer overflow traps and compiles for `BLOOD_CPU=native`. "
        "To guarantee an apples-to-apples comparison, Tiers 1–3 report **three** build configurations:"
    )
    lines.append("")
    lines.append("1. **Rust `--release`**: Default Cargo `--release` profile (wrapping integer arithmetic, generic arm64 target).")
    lines.append("2. **Rust `--release` (checked+native)**: `RUSTFLAGS=\"-C overflow-checks=yes -C target-cpu=native\"` (exact checked-arithmetic & native-CPU parity with Blood).")
    lines.append("3. **Blood `--opt 3 --lto thin`**: `BLOOD_CPU=native blood build --opt 3 --lto thin`.")
    lines.append("")
    lines.append(
        "**Statistics:** Multi-sample benchmarks report `median [95% bootstrap CI] (p95)` using 2,000 deterministic bootstrap resamples (`seed=42`) "
        "over identical generated datasets and filter corpuses (`benchmarks/corpus/easylist_bench.txt`, 3,204 active rules). "
        "Rust `crates/slat-bench` enforces `#![forbid(unsafe_code)]`, matching the workspace lint policy."
    )
    lines.append("")

    # --- Tier 1 ---
    lines.append("## Tier 1 — Build, Artifact Size & Verification Suite Metrics")
    lines.append("")

    lines.append("### 1.1 Cold Clean Build & 1-Line Incremental Timings")
    lines.append("")
    lines.append("| Benchmark | Rust `--release` / dev | Rust checked+native | Blood `--opt 3 --lto thin` / dev | Delta (Blood vs Rust) |")
    lines.append("| :--- | ---: | ---: | ---: | :--- |")

    if cold:
        rr = cold.get("rust_release", 0.0)
        rc = cold.get("rust_checked", 0.0)
        br = cold.get("blood_release", 0.0)
        lines.append(
            f"| Cold clean release build (`slat-app` + `slat-engine` + helper) | {rr:.2f} s | {rc:.2f} s | {br:.2f} s | {fmt_speedup(br, rr)} |"
        )

    incr = t1.get("incremental_sec", {})
    for pkg_label, key in [("Core (`slat-core` vs `slat_core`)", "core"), ("App (`slat-app` vs `slat_app`)", "app"), ("Engine (`slat-engine` vs `slat_engine`)", "engine")]:
        sec = incr.get(key, {})
        for op_label, op in [("1-line incremental `check`", "check"), ("1-line incremental `test`", "test"), ("1-line incremental `build` (dev)", "build")]:
            rv = sec.get("rust", {}).get(op)
            bv = sec.get("blood", {}).get(op)
            if rv is not None and bv is not None:
                lines.append(f"| {pkg_label} — {op_label} | {rv:.2f} s | — | {bv:.2f} s | {fmt_speedup(bv, rv)} |")
    lines.append("")

    lines.append("### 1.2 Release Binary & `.app` Bundle Sizes")
    lines.append("")
    lines.append("| Artifact | Rust `--release` (unstripped / stripped) | Rust checked+native (unstripped / stripped) | Blood `--opt 3 --lto thin` (unstripped / stripped) | Delta (Stripped, Blood vs Rust) |")
    lines.append("| :--- | ---: | ---: | ---: | :--- |")
    for bin_name in ["slat-app", "slat-engine", "slat-engine-helper"]:
        r_info = sizes.get("rust_release", {}).get(bin_name, {})
        c_info = sizes.get("rust_checked", {}).get(bin_name, {})
        b_info = sizes.get("blood_release", {}).get(bin_name, {})
        r_str = f"{fmt_bytes(r_info.get('unstripped'))} / {fmt_bytes(r_info.get('stripped'))}"
        c_str = f"{fmt_bytes(c_info.get('unstripped'))} / {fmt_bytes(c_info.get('stripped'))}" if c_info else "—"
        b_str = f"{fmt_bytes(b_info.get('unstripped'))} / {fmt_bytes(b_info.get('stripped'))}"
        delta = fmt_size_delta(b_info.get("stripped", 0), r_info.get("stripped", 0))
        lines.append(f"| `{bin_name}` | {r_str} | {c_str} | {b_str} | {delta} |")

    if bundles:
        r_tot = bundles.get("rust_app_total_bytes", 0)
        b_tot = bundles.get("blood_app_total_bytes", 0)
        r_no_cef = bundles.get("rust_app_bytes", 0)
        b_no_cef = bundles.get("blood_app_bytes", 0)
        cef_sz = bundles.get("cef_framework_bytes", 0)
        lines.append(
            f"| `.app` bundle (excl. {fmt_bytes(cef_sz)} CEF) | {fmt_bytes(r_no_cef)} | — | {fmt_bytes(b_no_cef)} | {fmt_size_delta(b_no_cef, r_no_cef)} |"
        )
        lines.append(
            f"| `.app` bundle (total incl. CEF) | {fmt_bytes(r_tot)} | — | {fmt_bytes(b_tot)} | {fmt_size_delta(b_tot, r_tot)} |"
        )
    lines.append("")

    lines.append("### 1.3 Verification Suite Wall Times")
    lines.append("")
    ver = t1.get("verification_sec", {})
    lines.append("| Verification Gate | Rust | Blood | Delta (Blood vs Rust) |")
    lines.append("| :--- | ---: | ---: | :--- |")
    for label, key in [
        ("Workspace unit tests (`cargo test --workspace` vs `blood test`)", "unit_tests"),
        ("Headless 7-scenario `--smoke` (dev runner)", "smoke_dev"),
        ("Model-checking suites (`./scripts/tear.sh` vs `blood test slat_verify --seeds 100`)", "model_verify"),
    ]:
        rv = ver.get("rust", {}).get(key)
        bv = ver.get("blood", {}).get(key)
        if rv is not None and bv is not None:
            lines.append(f"| {label} | {rv:.2f} s | {bv:.2f} s | {fmt_speedup(bv, rv)} |")
    lines.append("")

    # --- Tier 2 ---
    lines.append("## Tier 2 — Micro & Subsystem Benchmarks")
    lines.append("")
    groups = [
        ("2.1 `slat-core` vs `slat_core`", "core/"),
        ("2.2 `slat-privacy` vs `slat_privacy` (3,204-rule EasyList/EasyPrivacy Corpus)", "privacy/"),
        ("2.3 `slat-ipc` vs `slat_ipc` (NDJSON, `AF_UNIX`, macOS Mach `IOSurface`)", "ipc/"),
        ("2.4 `slat-deadbolt` vs `slat_deadbolt` (Origin Guard & v48 `AF_UNIX` Daemon)", "deadbolt/"),
    ]
    for title, prefix in groups:
        lines.append(f"### {title}")
        lines.append("")
        lines.append("| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |")
        lines.append("| :--- | :---: | ---: | ---: | ---: | :--- | :--- |")
        group_names = [n for n in b2.keys() if n.startswith(prefix)]
        for name in group_names:
            be = b2.get(name)
            re_ = r2_rel.get(name)
            ce = r2_chk.get(name)
            unit = (be or re_ or {}).get("unit", "")
            higher = bool(((be or {}).get("extra") or {}).get("higher_is_better", False))
            vs_rel = fmt_speedup(be["median"], re_["median"], higher) if (be and re_) else "—"
            vs_chk = fmt_speedup(be["median"], ce["median"], higher) if (be and ce) else "—"
            lines.append(
                f"| `{name}` | {unit} | {fmt_metric_cell(re_)} | {fmt_metric_cell(ce)} | {fmt_metric_cell(be)} | {vs_rel} | {vs_chk} |"
            )
        lines.append("")

        # Extra privacy parity details
        if prefix == "privacy/":
            rs_save = (r2_rel.get("privacy/snapshot_save") or {}).get("extra") or {}
            bs_save = (b2.get("privacy/snapshot_save") or {}).get("extra") or {}
            rs_chk = (r2_rel.get("privacy/check_request_100k") or {}).get("extra") or {}
            bs_chk = (b2.get("privacy/check_request_100k") or {}).get("extra") or {}
            lines.append(
                f"- **Snapshot size:** Rust `.dat` = `{fmt_bytes(rs_save.get('snapshot_bytes'))}` vs Blood `.bdat` = `{fmt_bytes(bs_save.get('snapshot_bytes'))}` ({fmt_size_delta(bs_save.get('snapshot_bytes', 0), rs_save.get('snapshot_bytes', 0))})."
            )
            lines.append(
                f"- **100k request block parity:** Rust blocked `{rs_chk.get('blocked_of_100k', '—')}` / 100,000 requests; Blood blocked `{bs_chk.get('blocked_of_100k', '—')}` / 100,000 requests."
            )
            lines.append("")

    # --- Tier 3 ---
    lines.append("## Tier 3 — Headless UI Frame & Smoke Benchmarks (`rune::Runtime` vs Blood `ui.Scene`)")
    lines.append("")
    lines.append("| Benchmark | Unit | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | vs Rust `--release` | vs Rust checked+native |")
    lines.append("| :--- | :---: | ---: | ---: | ---: | :--- | :--- |")
    for name in b3.keys():
        be = b3.get(name)
        re_ = r3_rel.get(name)
        ce = r3_chk.get(name)
        unit = (be or re_ or {}).get("unit", "")
        vs_rel = fmt_speedup(be["median"], re_["median"]) if (be and re_) else "—"
        vs_chk = fmt_speedup(be["median"], ce["median"]) if (be and ce) else "—"
        lines.append(
            f"| `{name}` | {unit} | {fmt_metric_cell(re_)} | {fmt_metric_cell(ce)} | {fmt_metric_cell(be)} | {vs_rel} | {vs_chk} |"
        )
    lines.append("")

    warm_b_extra = (b3.get("ui/warm_frame_rebuild") or {}).get("extra") or {}
    lines.append(
        f"- **Heap allocations per frame:** Blood `ui.Scene` measured `{warm_b_extra.get('allocs_per_frame', '—')}` allocs/frame on invalidated rebuild (`{warm_b_extra.get('idle_allocs_per_frame', '—')}` allocs/frame on idle step via `std.perf.heap_allocs()`). "
        "Rust `crates/slat-bench` enforces `#![forbid(unsafe_code)]`, so no `unsafe GlobalAlloc` wrapper is installed."
    )
    lines.append("")

    if smoke:
        lines.append("### 3.1 Release `--smoke` Binary Wall Time & Peak RSS (`/usr/bin/time -l`, 5 runs)")
        lines.append("")
        lines.append("| Metric | Rust `--release` | Rust checked+native | Blood `--opt 3 --lto thin` | Blood vs Rust `--release` | Blood vs Rust checked+native |")
        lines.append("| :--- | ---: | ---: | ---: | :--- | :--- |")
        sr = smoke.get("rust_release", {})
        sc = smoke.get("rust_checked", {})
        sb = smoke.get("blood_release", {})
        lines.append(
            f"| Wall time (median / p95) | {sr.get('wall_ms_median', 0):.1f} ms (p95 {sr.get('wall_ms_p95', 0):.1f}) | "
            f"{sc.get('wall_ms_median', 0):.1f} ms (p95 {sc.get('wall_ms_p95', 0):.1f}) | "
            f"{sb.get('wall_ms_median', 0):.1f} ms (p95 {sb.get('wall_ms_p95', 0):.1f}) | "
            f"{fmt_speedup(sb.get('wall_ms_median', 0), sr.get('wall_ms_median', 0))} | "
            f"{fmt_speedup(sb.get('wall_ms_median', 0), sc.get('wall_ms_median', 0))} |"
        )
        lines.append(
            f"| Peak RSS (median / p95) | {sr.get('peak_rss_mib_median', 0):.2f} MiB (p95 {sr.get('peak_rss_mib_p95', 0):.2f}) | "
            f"{sc.get('peak_rss_mib_median', 0):.2f} MiB (p95 {sc.get('peak_rss_mib_p95', 0):.2f}) | "
            f"{sb.get('peak_rss_mib_median', 0):.2f} MiB (p95 {sb.get('peak_rss_mib_p95', 0):.2f}) | "
            f"{fmt_size_delta(sb.get('peak_rss_mib_median', 0), sr.get('peak_rss_mib_median', 0))} | "
            f"{fmt_size_delta(sb.get('peak_rss_mib_median', 0), sc.get('peak_rss_mib_median', 0))} |"
        )
        lines.append("")

    # --- Tier 4 ---
    lines.append("## Tier 4 — Full Packaged App E2E Benchmarks (`Slat.app` vs `Slat Blood.app`)")
    lines.append("")
    lines.append(
        "Both packaged release bundles share the exact same pinned `Chromium Embedded Framework.framework` "
        f"(`{meta.get('cef_release_tag', 'v158.0.7-slat.5')}`) and run against `benchmarks/fixture_server.py` on loopback `127.0.0.1`."
    )
    lines.append("")
    lines.append("### 4.1 Cold Launch, Heavy Page Adblock & Crash Recovery")
    lines.append("")
    lines.append("| E2E Scenario | Unit | Rust (`Slat.app` + `Slat Engine.app`) | Blood (`Slat Blood.app` + `Slat Engine Blood.app`) | Delta (Blood vs Rust) |")
    lines.append("| :--- | :---: | ---: | ---: | :--- |")
    for label, key in [
        ("Cold launch → `EngineMsg::Ready` (10 runs)", "e2e/cold_launch_ready_ms"),
        ("Cold launch → first painted `IOSurface` (10 runs)", "e2e/cold_launch_first_frame_ms"),
        ("Heavy DOM + 24 ad/tracker page load (5 runs)", "e2e/heavy_page_adblock_ms"),
        ("Engine `SIGKILL` → auto-recovery → 1st frame (5 runs)", "e2e/crash_recovery_ms"),
    ]:
        re_ = r4.get(key)
        be = b4.get(key)
        unit = (be or re_ or {}).get("unit", "ms")
        delta = fmt_speedup(be["median"], re_["median"]) if (be and re_) else "—"
        lines.append(f"| {label} | {unit} | {fmt_metric_cell(re_)} | {fmt_metric_cell(be)} | {delta} |")
    lines.append("")

    rh_ex = (r4.get("e2e/heavy_page_adblock_ms") or {}).get("extra") or {}
    bh_ex = (b4.get("e2e/heavy_page_adblock_ms") or {}).get("extra") or {}
    lines.append(
        f"- **Adblock zero-leak verification (`fixture_server.py /stats`):** "
        f"Rust server blocked-endpoint hits = `{rh_ex.get('server_blocked_hits', '—')}` (IPC blocked/load = `{rh_ex.get('ipc_blocked_count_per_load', '—')}`); "
        f"Blood server blocked-endpoint hits = `{bh_ex.get('server_blocked_hits', '—')}` (IPC blocked/load = `{bh_ex.get('ipc_blocked_count_per_load', '—')}`)."
    )
    lines.append("")

    lines.append("### 4.2 Physical Memory Footprint (`ps -eo pid=,ppid=,rss=` across Host + Engine + CEF Helpers)")
    lines.append("")
    lines.append("| Workload | Rust Total RSS (Host / Engine+CEF / Procs) | Blood Total RSS (Host / Engine+CEF / Procs) | Delta (Total RSS) |")
    lines.append("| :--- | ---: | ---: | :--- |")
    for label, key in [
        ("Idle (0 Slats)", "e2e/memory_idle_mib"),
        ("1 Slat", "e2e/memory_1_slat_mib"),
        ("5 Slats", "e2e/memory_5_slats_mib"),
        ("10 Slats", "e2e/memory_10_slats_mib"),
    ]:
        re_ = r4.get(key)
        be = b4.get(key)
        if re_ and be:
            rx = re_.get("extra") or {}
            bx = be.get("extra") or {}
            r_cell = f"{re_['median']:.1f} MiB ({rx.get('host_rss_mib', 0):.1f} / {rx.get('engine_tree_rss_mib', 0):.1f} / {rx.get('engine_process_count', 0)}p)"
            b_cell = f"{be['median']:.1f} MiB ({bx.get('host_rss_mib', 0):.1f} / {bx.get('engine_tree_rss_mib', 0):.1f} / {bx.get('engine_process_count', 0)}p)"
            lines.append(f"| {label} | {r_cell} | {b_cell} | {fmt_size_delta(be['median'], re_['median'])} |")
    lines.append("")

    lines.append("### 4.3 OSR 60Hz & 120Hz Synthetic Scroll Frame Pacing")
    lines.append("")
    lines.append("| Target Cadence | Rust (p50 / p95 / p99 ms, FPS, dropped) | Blood (p50 / p95 / p99 ms, FPS, dropped) | FPS Delta |")
    lines.append("| :--- | ---: | ---: | :--- |")
    for label, key in [
        ("60 Hz scroll (2.0 s)", "e2e/scroll_pacing_60hz_interval_ms"),
        ("120 Hz scroll (2.0 s)", "e2e/scroll_pacing_120hz_interval_ms"),
    ]:
        re_ = r4.get(key)
        be = b4.get(key)
        if re_ and be:
            rx = re_.get("extra") or {}
            bx = be.get("extra") or {}
            r_fps = float(rx.get("achieved_fps", 0.0))
            b_fps = float(bx.get("achieved_fps", 0.0))
            r_cell = f"{re_['median']:.2f} / {re_['p95']:.2f} / {re_['p99']:.2f} ms, **{r_fps:.1f} FPS**, {rx.get('dropped_frames', 0)} drop ({rx.get('frames_received', 0)}f)"
            b_cell = f"{be['median']:.2f} / {be['p95']:.2f} / {be['p99']:.2f} ms, **{b_fps:.1f} FPS**, {bx.get('dropped_frames', 0)} drop ({bx.get('frames_received', 0)}f)"
            lines.append(f"| {label} | {r_cell} | {b_cell} | {fmt_speedup(b_fps, r_fps, higher_is_better=True)} |")
    lines.append("")

    # --- Reproducibility ---
    lines.append("## Reproducibility")
    lines.append("")
    lines.append("Run the entire 4-tier benchmark suite from the repository root:")
    lines.append("")
    lines.append("```bash")
    lines.append("./benchmarks/run-all.sh")
    lines.append("```")
    lines.append("")
    lines.append(f"Raw JSON metrics are saved to `{raw_json_rel}` and formatted into `benchmarks/REPORT.md` by `benchmarks/report.py`.")
    lines.append("")

    return sanitize_home_paths("\n".join(lines))


def main() -> int:
    parser = argparse.ArgumentParser(description="Generate benchmarks/REPORT.md from raw JSON results")
    parser.add_argument("results_json", type=Path, help="Path to raw benchmark results JSON")
    parser.add_argument("-o", "--output", type=Path, default=Path("benchmarks/REPORT.md"))
    args = parser.parse_args()

    raw_text = args.results_json.read_text(encoding="utf-8")
    sanitized_json = sanitize_home_paths(raw_text)
    if sanitized_json != raw_text:
        args.results_json.write_text(sanitized_json, encoding="utf-8")

    data = json.loads(sanitized_json)
    repo_root = Path(__file__).resolve().parent.parent
    try:
        rel_json = str(args.results_json.resolve().relative_to(repo_root))
    except ValueError:
        rel_json = str(args.results_json)

    report = build_report(data, rel_json)
    args.output.write_text(report, encoding="utf-8")

    # Sanity check: ensure zero personal home paths leaked into output
    if re.search(r"/Users/[A-Za-z0-9._-]+|/home/[A-Za-z0-9._-]+", report):
        print("error: unsanitized home path detected in generated REPORT.md", file=sys.stderr)
        return 1

    print(f"Generated {args.output} from {rel_json}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
