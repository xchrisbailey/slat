#!/usr/bin/env bash
# shellcheck source-path=SCRIPTDIR
# Reproducible 4-tier Rust vs Blood benchmark harness for Slat (Issue #46).
#
# Runs Tier 1 (Build & Artifact Metrics), Tier 2 (Micro & Subsystem Benchmarks),
# Tier 3 (Headless UI Frame & Smoke Benchmarks), and Tier 4 (Full Packaged App E2E),
# saves raw results to benchmarks/results/<timestamp>.json, and generates benchmarks/REPORT.md.
#
# Usage:
#   ./benchmarks/run-all.sh
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

TIMESTAMP="$(date -u +%Y%m%dT%H%M%SZ)"
RESULTS_DIR="$ROOT_DIR/benchmarks/results"
RESULTS_JSON="$RESULTS_DIR/${TIMESTAMP}.json"
REPORT_MD="$ROOT_DIR/benchmarks/REPORT.md"
CORPUS_PATH="$ROOT_DIR/benchmarks/corpus/easylist_bench.txt"
CEF_ENV="$ROOT_DIR/scripts/cef-release.env"

mkdir -p "$RESULTS_DIR"

TMP_DIR="$(mktemp -d /tmp/slat-bench-run.XXXXXX)"
FIXTURE_PID=""
INCR_TOUCHED_FILES=()

restore_touched_files() {
  local f
  for f in "${INCR_TOUCHED_FILES[@]}"; do
    if [[ -f "$f" ]]; then
      git -C "$ROOT_DIR" checkout -- "$f" 2>/dev/null || true
    fi
  done
  INCR_TOUCHED_FILES=()
}

cleanup() {
  restore_touched_files
  if [[ -n "$FIXTURE_PID" ]] && kill -0 "$FIXTURE_PID" 2>/dev/null; then
    kill "$FIXTURE_PID" 2>/dev/null || true
    wait "$FIXTURE_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP_DIR"
}
trap cleanup EXIT

for cmd in cargo rustc blood clang python3 strip /usr/bin/time; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    echo "error: required tool '$cmd' not found on PATH" >&2
    exit 1
  fi
done

if [[ ! -f "$CORPUS_PATH" ]]; then
  echo "==> Generating deterministic filter corpus"
  python3 "$ROOT_DIR/benchmarks/corpus/generate_corpus.py"
fi

echo "==> Staging CEF 158.0.7 C-API headers"
"$ROOT_DIR/scripts/prepare-cef-headers.sh" >/dev/null

# shellcheck source=../scripts/cef-release.env
source "$CEF_ENV"

now_ns() {
  python3 -c 'import time; print(time.monotonic_ns())'
}

elapsed_sec() {
  local start_ns="$1"
  local end_ns="$2"
  python3 -c "print(f'{($end_ns - $start_ns) / 1e9:.4f}')"
}

measure_cmd_sec() {
  local t0 t1
  t0="$(now_ns)"
  "$@" >/dev/null 2>&1
  t1="$(now_ns)"
  elapsed_sec "$t0" "$t1"
}

binary_size_bytes() {
  stat -f%z "$1"
}

stripped_size_bytes() {
  local src="$1"
  local base dst sz
  base="$(basename "$src")"
  dst="$TMP_DIR/strip_${base}_$$_${RANDOM}"
  cp "$src" "$dst"
  chmod u+w "$dst"
  strip -x "$dst" 2>/dev/null || strip "$dst" 2>/dev/null || true
  sz="$(stat -f%z "$dst")"
  rm -f "$dst"
  echo "$sz"
}

dir_size_bytes() {
  python3 - "$1" <<'PY'
import os, sys
root = sys.argv[1]
total = 0
for dp, _dn, fns in os.walk(root):
    for fn in fns:
        p = os.path.join(dp, fn)
        if not os.path.islink(p):
            try:
                total += os.path.getsize(p)
            except OSError:
                pass
print(total)
PY
}

touch_probe() {
  local rel_path="$1"
  local marker="$2"
  INCR_TOUCHED_FILES+=("$rel_path")
  printf '\n// %s\n' "$marker" >> "$ROOT_DIR/$rel_path"
}

revert_probe() {
  local rel_path="$1"
  git -C "$ROOT_DIR" checkout -- "$rel_path"
}

# ============================================================================
# TIER 1: Build, Artifact Size & Verification Suite Metrics
# ============================================================================
echo "=================================================================="
echo "TIER 1: Build, Artifact Sizes & Verification Suites"
echo "=================================================================="

RUST_CHECKED_FLAGS="-C overflow-checks=yes -C target-cpu=native"

# 1a. Cold clean release builds (isolated temp target/db directories)
echo "==> [Tier 1] Cold clean release build: Rust --release"
COLD_RUST_REL_DIR="$TMP_DIR/cold-rust-release"
T1_COLD_RUST_REL="$(measure_cmd_sec env CARGO_TARGET_DIR="$COLD_RUST_REL_DIR" cargo build --release -p slat-app -p slat-engine --bin slat-app --bin slat-engine --bin slat-engine-helper)"
echo "    Rust --release cold build: ${T1_COLD_RUST_REL} s"
rm -rf "$COLD_RUST_REL_DIR"

echo "==> [Tier 1] Cold clean release build: Rust --release (checked+native)"
COLD_RUST_CHK_DIR="$TMP_DIR/cold-rust-checked"
T1_COLD_RUST_CHK="$(measure_cmd_sec env CARGO_TARGET_DIR="$COLD_RUST_CHK_DIR" RUSTFLAGS="$RUST_CHECKED_FLAGS" cargo build --release -p slat-app -p slat-engine --bin slat-app --bin slat-engine --bin slat-engine-helper)"
echo "    Rust checked+native cold build: ${T1_COLD_RUST_CHK} s"
rm -rf "$COLD_RUST_CHK_DIR"

echo "==> [Tier 1] Cold clean release build: Blood --opt 3 --lto thin (BLOOD_CPU=native)"
COLD_BLOOD_DB="$TMP_DIR/cold-blood-db"
COLD_BLOOD_OUT="$TMP_DIR/cold-blood-out"
mkdir -p "$COLD_BLOOD_DB" "$COLD_BLOOD_OUT"
t0_bc="$(now_ns)"
(
  cd "$ROOT_DIR/blood"
  BLOOD_CPU=native blood --db "$COLD_BLOOD_DB" build slat_app.main --opt 3 --lto thin -o "$COLD_BLOOD_OUT/slat-app"
  BLOOD_CPU=native blood --db "$COLD_BLOOD_DB" build slat_engine.main --opt 3 --lto thin -o "$COLD_BLOOD_OUT/slat-engine"
  BLOOD_CPU=native blood --db "$COLD_BLOOD_DB" build slat_engine.helper.main --opt 3 --lto thin -o "$COLD_BLOOD_OUT/slat-engine-helper"
) >/dev/null 2>&1
t1_bc="$(now_ns)"
T1_COLD_BLOOD_REL="$(elapsed_sec "$t0_bc" "$t1_bc")"
echo "    Blood --opt 3 --lto thin cold build: ${T1_COLD_BLOOD_REL} s"
rm -rf "$COLD_BLOOD_DB" "$COLD_BLOOD_OUT"

# 1b. Warm up caches, then measure 1-line incremental check / test / build
echo "==> [Tier 1] Warming dev caches for 1-line incremental measurements"
cargo check --workspace >/dev/null 2>&1
cargo test --workspace --no-run >/dev/null 2>&1
cargo build -p slat-core -p slat-app -p slat-engine >/dev/null 2>&1
(
  cd "$ROOT_DIR/blood"
  blood check >/dev/null 2>&1
  blood test >/dev/null 2>&1
  blood build slat_app.main -o "$TMP_DIR/blood-dev-app" >/dev/null 2>&1
  blood build slat_engine.main -o "$TMP_DIR/blood-dev-engine" >/dev/null 2>&1
)

measure_incr_rust() {
  local pkg="$1"
  local file="$2"
  local op="$3"
  touch_probe "$file" "bench-incr-rust-${pkg}-${op}-${RANDOM}"
  local secs
  case "$op" in
    check) secs="$(measure_cmd_sec cargo check -p "$pkg")" ;;
    test)  secs="$(measure_cmd_sec cargo test -p "$pkg" --lib)" ;;
    build) secs="$(measure_cmd_sec cargo build -p "$pkg")" ;;
  esac
  revert_probe "$file"
  echo "$secs"
}

measure_incr_blood() {
  local pkg="$1"
  local file="$2"
  local op="$3"
  local entry="${4:-}"
  touch_probe "$file" "bench-incr-blood-${pkg}-${op}-${RANDOM}"
  local t0 t1
  t0="$(now_ns)"
  (
    cd "$ROOT_DIR/blood"
    case "$op" in
      check) blood check >/dev/null 2>&1 ;;
      test)  blood test "$pkg" >/dev/null 2>&1 ;;
      build)
        if [[ -n "$entry" ]]; then
          blood build "$entry" -o "$TMP_DIR/blood-incr-${pkg}" >/dev/null 2>&1
        else
          blood check >/dev/null 2>&1
        fi
        ;;
    esac
  )
  t1="$(now_ns)"
  revert_probe "$file"
  elapsed_sec "$t0" "$t1"
}

echo "==> [Tier 1] 1-line incremental timings (core, app, engine)"
INCR_R_CORE_CHECK="$(measure_incr_rust slat-core crates/slat-core/src/lib.rs check)"
INCR_R_CORE_TEST="$(measure_incr_rust slat-core crates/slat-core/src/lib.rs test)"
INCR_R_CORE_BUILD="$(measure_incr_rust slat-core crates/slat-core/src/lib.rs build)"

INCR_B_CORE_CHECK="$(measure_incr_blood slat_core blood/pkg/slat_core/src/slat_core.blood check)"
INCR_B_CORE_TEST="$(measure_incr_blood slat_core blood/pkg/slat_core/src/slat_core.blood test)"
INCR_B_CORE_BUILD="$(measure_incr_blood slat_core blood/pkg/slat_core/src/slat_core.blood build slat_app.main)"

INCR_R_APP_CHECK="$(measure_incr_rust slat-app crates/slat-app/src/lib.rs check)"
INCR_R_APP_TEST="$(measure_incr_rust slat-app crates/slat-app/src/lib.rs test)"
INCR_R_APP_BUILD="$(measure_incr_rust slat-app crates/slat-app/src/lib.rs build)"

INCR_B_APP_CHECK="$(measure_incr_blood slat_app blood/pkg/slat_app/src/slat_app.blood check)"
INCR_B_APP_TEST="$(measure_incr_blood slat_app blood/pkg/slat_app/src/slat_app.blood test)"
INCR_B_APP_BUILD="$(measure_incr_blood slat_app blood/pkg/slat_app/src/slat_app.blood build slat_app.main)"

INCR_R_ENG_CHECK="$(measure_incr_rust slat-engine crates/slat-engine/src/lib.rs check)"
INCR_R_ENG_TEST="$(measure_incr_rust slat-engine crates/slat-engine/src/lib.rs test)"
INCR_R_ENG_BUILD="$(measure_incr_rust slat-engine crates/slat-engine/src/lib.rs build)"

INCR_B_ENG_CHECK="$(measure_incr_blood slat_engine blood/pkg/slat_engine/src/slat_engine.blood check)"
INCR_B_ENG_TEST="$(measure_incr_blood slat_engine blood/pkg/slat_engine/src/slat_engine.blood test)"
INCR_B_ENG_BUILD="$(measure_incr_blood slat_engine blood/pkg/slat_engine/src/slat_engine.blood build slat_engine.main)"

# 1c. Build release bundles & binaries (all 3 configurations)
echo "==> [Tier 1] Building release Slat.app (Rust --release)"
SLAT_BUILD_PROFILE=release SLAT_REBUILD_ENGINE=1 "$ROOT_DIR/scripts/build-app-bundle.sh" >/dev/null
cargo build --release -p slat-bench >/dev/null

echo "==> [Tier 1] Building Rust --release (checked+native) binaries"
RUST_CHK_TARGET="$TMP_DIR/target-rust-checked"
CARGO_TARGET_DIR="$RUST_CHK_TARGET" RUSTFLAGS="$RUST_CHECKED_FLAGS" \
  cargo build --release -p slat-app -p slat-engine -p slat-bench --bin slat-app --bin slat-engine --bin slat-engine-helper --bin slat-bench >/dev/null

echo "==> [Tier 1] Building release Slat Blood.app (Blood --opt 3 --lto thin, BLOOD_CPU=native)"
SLAT_REBUILD_ENGINE=1 BLOOD_CPU=native "$ROOT_DIR/scripts/build-blood-app-bundle.sh" --release >/dev/null
# Ensure Blood engine binaries are also measured at --opt 3 --lto thin with BLOOD_CPU=native
BLOOD_BENCH_BIN="$TMP_DIR/blood-slat-bench"
BLOOD_ENG_OPT_BIN="$TMP_DIR/blood-slat-engine-opt3"
BLOOD_HLP_OPT_BIN="$TMP_DIR/blood-slat-engine-helper-opt3"
(
  cd "$ROOT_DIR/blood"
  BLOOD_CPU=native blood build slat_bench.main --opt 3 --lto thin -o "$BLOOD_BENCH_BIN" >/dev/null
  BLOOD_CPU=native blood build slat_engine.main --opt 3 --lto thin -o "$BLOOD_ENG_OPT_BIN" >/dev/null
  BLOOD_CPU=native blood build slat_engine.helper.main --opt 3 --lto thin -o "$BLOOD_HLP_OPT_BIN" >/dev/null
)

RUST_APP_BUNDLE="$ROOT_DIR/target/release/Slat.app"
BLOOD_APP_BUNDLE="$ROOT_DIR/blood/target/release/Slat Blood.app"
RUST_APP_BIN="$RUST_APP_BUNDLE/Contents/MacOS/slat-app"
RUST_ENG_BIN="$RUST_APP_BUNDLE/Contents/Resources/Slat Engine.app/Contents/MacOS/slat-engine"
RUST_HLP_BIN="$ROOT_DIR/target/release/slat-engine-helper"
RUST_BENCH_BIN="$ROOT_DIR/target/release/slat-bench"

RUST_CHK_APP_BIN="$RUST_CHK_TARGET/release/slat-app"
RUST_CHK_ENG_BIN="$RUST_CHK_TARGET/release/slat-engine"
RUST_CHK_HLP_BIN="$RUST_CHK_TARGET/release/slat-engine-helper"
RUST_CHK_BENCH_BIN="$RUST_CHK_TARGET/release/slat-bench"

BLOOD_APP_BIN="$BLOOD_APP_BUNDLE/Contents/MacOS/slat-app"
BLOOD_ENG_BIN="$BLOOD_APP_BUNDLE/Contents/Resources/Slat Engine Blood.app/Contents/MacOS/slat-engine"

# Binary sizes (unstripped & stripped)
SZ_R_APP_UN="$(binary_size_bytes "$RUST_APP_BIN")"
SZ_R_APP_ST="$(stripped_size_bytes "$RUST_APP_BIN")"
SZ_R_ENG_UN="$(binary_size_bytes "$RUST_ENG_BIN")"
SZ_R_ENG_ST="$(stripped_size_bytes "$RUST_ENG_BIN")"
SZ_R_HLP_UN="$(binary_size_bytes "$RUST_HLP_BIN")"
SZ_R_HLP_ST="$(stripped_size_bytes "$RUST_HLP_BIN")"

SZ_RC_APP_UN="$(binary_size_bytes "$RUST_CHK_APP_BIN")"
SZ_RC_APP_ST="$(stripped_size_bytes "$RUST_CHK_APP_BIN")"
SZ_RC_ENG_UN="$(binary_size_bytes "$RUST_CHK_ENG_BIN")"
SZ_RC_ENG_ST="$(stripped_size_bytes "$RUST_CHK_ENG_BIN")"
SZ_RC_HLP_UN="$(binary_size_bytes "$RUST_CHK_HLP_BIN")"
SZ_RC_HLP_ST="$(stripped_size_bytes "$RUST_CHK_HLP_BIN")"

SZ_B_APP_UN="$(binary_size_bytes "$BLOOD_APP_BIN")"
SZ_B_APP_ST="$(stripped_size_bytes "$BLOOD_APP_BIN")"
SZ_B_ENG_UN="$(binary_size_bytes "$BLOOD_ENG_OPT_BIN")"
SZ_B_ENG_ST="$(stripped_size_bytes "$BLOOD_ENG_OPT_BIN")"
SZ_B_HLP_UN="$(binary_size_bytes "$BLOOD_HLP_OPT_BIN")"
SZ_B_HLP_ST="$(stripped_size_bytes "$BLOOD_HLP_OPT_BIN")"

# Bundle sizes (total and excluding shared CEF framework)
RUST_BUNDLE_TOTAL="$(dir_size_bytes "$RUST_APP_BUNDLE")"
RUST_CEF_SIZE="$(dir_size_bytes "$RUST_APP_BUNDLE/Contents/Resources/Slat Engine.app/Contents/Frameworks/Chromium Embedded Framework.framework")"
RUST_BUNDLE_NO_CEF="$((RUST_BUNDLE_TOTAL - RUST_CEF_SIZE))"

BLOOD_BUNDLE_TOTAL="$(dir_size_bytes "$BLOOD_APP_BUNDLE")"
BLOOD_CEF_SIZE="$(dir_size_bytes "$BLOOD_APP_BUNDLE/Contents/Resources/Slat Engine Blood.app/Contents/Frameworks/Chromium Embedded Framework.framework")"
BLOOD_BUNDLE_NO_CEF="$((BLOOD_BUNDLE_TOTAL - BLOOD_CEF_SIZE))"

# 1d. Verification suite wall times
echo "==> [Tier 1] Measuring verification suite wall times"
VER_R_UNIT="$(measure_cmd_sec cargo test --workspace)"
VER_R_SMOKE="$(measure_cmd_sec cargo run -p slat-app -- --smoke)"
VER_R_MODEL="$(measure_cmd_sec "$ROOT_DIR/scripts/tear.sh")"

t0_vbu="$(now_ns)"; (cd "$ROOT_DIR/blood" && blood test >/dev/null 2>&1); t1_vbu="$(now_ns)"
VER_B_UNIT="$(elapsed_sec "$t0_vbu" "$t1_vbu")"

t0_vbs="$(now_ns)"; (cd "$ROOT_DIR/blood" && blood run slat_app.main -- --smoke >/dev/null 2>&1); t1_vbs="$(now_ns)"
VER_B_SMOKE="$(elapsed_sec "$t0_vbs" "$t1_vbs")"

t0_vbm="$(now_ns)"; (cd "$ROOT_DIR/blood" && blood test slat_verify --seeds 100 >/dev/null 2>&1); t1_vbm="$(now_ns)"
VER_B_MODEL="$(elapsed_sec "$t0_vbm" "$t1_vbm")"

echo "    Unit tests:   Rust=${VER_R_UNIT}s  Blood=${VER_B_UNIT}s"
echo "    Dev --smoke:  Rust=${VER_R_SMOKE}s  Blood=${VER_B_SMOKE}s"
echo "    Model verify: Rust=${VER_R_MODEL}s  Blood=${VER_B_MODEL}s"

# ============================================================================
# TIER 2: Micro & Subsystem Benchmarks
# ============================================================================
echo "=================================================================="
echo "TIER 2: Micro & Subsystem Benchmarks"
echo "=================================================================="

T2_RUST_REL_JSON="$TMP_DIR/t2_rust_release.json"
T2_RUST_CHK_JSON="$TMP_DIR/t2_rust_checked.json"
T2_BLOOD_REL_JSON="$TMP_DIR/t2_blood_release.json"

echo "==> [Tier 2] Running Rust --release"
"$RUST_BENCH_BIN" --tier2 --corpus "$CORPUS_PATH" --label rust_release > "$T2_RUST_REL_JSON"

echo "==> [Tier 2] Running Rust --release (checked+native)"
"$RUST_CHK_BENCH_BIN" --tier2 --corpus "$CORPUS_PATH" --label rust_checked > "$T2_RUST_CHK_JSON"

echo "==> [Tier 2] Running Blood --opt 3 --lto thin (BLOOD_CPU=native)"
"$BLOOD_BENCH_BIN" --tier2 --corpus "$CORPUS_PATH" --label blood_release > "$T2_BLOOD_REL_JSON"

# ============================================================================
# TIER 3: Headless UI Frame & Smoke Benchmarks
# ============================================================================
echo "=================================================================="
echo "TIER 3: Headless UI Frame & Smoke Benchmarks"
echo "=================================================================="

T3_RUST_REL_JSON="$TMP_DIR/t3_rust_release.json"
T3_RUST_CHK_JSON="$TMP_DIR/t3_rust_checked.json"
T3_BLOOD_REL_JSON="$TMP_DIR/t3_blood_release.json"

echo "==> [Tier 3] Running Rust --release headless UI frame benchmarks"
"$RUST_BENCH_BIN" --tier3 --label rust_release > "$T3_RUST_REL_JSON"

echo "==> [Tier 3] Running Rust --release (checked+native) headless UI frame benchmarks"
"$RUST_CHK_BENCH_BIN" --tier3 --label rust_checked > "$T3_RUST_CHK_JSON"

echo "==> [Tier 3] Running Blood --opt 3 --lto thin headless UI frame benchmarks"
"$BLOOD_BENCH_BIN" --tier3 --label blood_release > "$T3_BLOOD_REL_JSON"

echo "==> [Tier 3] Measuring release --smoke binary wall time & peak RSS (5 runs each)"
SMOKE_METRICS_JSON="$TMP_DIR/t3_smoke_metrics.json"
python3 - "$RUST_APP_BIN" "$RUST_CHK_APP_BIN" "$BLOOD_APP_BIN" "$SMOKE_METRICS_JSON" <<'PY'
import json, math, re, subprocess, sys, time

bins = {
    "rust_release": sys.argv[1],
    "rust_checked": sys.argv[2],
    "blood_release": sys.argv[3],
}
out_path = sys.argv[4]

def pct(vals, p):
    s = sorted(vals)
    if not s:
        return 0.0
    if len(s) == 1:
        return s[0]
    idx = p * (len(s) - 1)
    lo, hi = int(math.floor(idx)), int(math.ceil(idx))
    return s[lo] + (s[hi] - s[lo]) * (idx - lo)

results = {}
for key, path in bins.items():
    wall_ms = []
    rss_mib = []
    for _ in range(5):
        t0 = time.monotonic_ns()
        proc = subprocess.run(
            ["/usr/bin/time", "-l", path, "--smoke"],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=True,
        )
        dt_ms = (time.monotonic_ns() - t0) / 1e6
        m = re.search(r"(\d+)\s+maximum resident set size", proc.stderr)
        rss_bytes = int(m.group(1)) if m else 0
        wall_ms.append(dt_ms)
        rss_mib.append(rss_bytes / (1024.0 * 1024.0))
    results[key] = {
        "wall_ms_samples": wall_ms,
        "wall_ms_median": pct(wall_ms, 0.50),
        "wall_ms_p95": pct(wall_ms, 0.95),
        "peak_rss_mib_samples": rss_mib,
        "peak_rss_mib_median": pct(rss_mib, 0.50),
        "peak_rss_mib_p95": pct(rss_mib, 0.95),
    }

with open(out_path, "w", encoding="utf-8") as fh:
    json.dump(results, fh, indent=2)
PY

# ============================================================================
# TIER 4: Full Packaged App E2E Benchmarks (Slat.app vs Slat Blood.app)
# ============================================================================
echo "=================================================================="
echo "TIER 4: Full Packaged App E2E Benchmarks"
echo "=================================================================="

PORT_FILE="$TMP_DIR/fixture.port"
python3 "$ROOT_DIR/benchmarks/fixture_server.py" --host 127.0.0.1 --port 0 --port-file "$PORT_FILE" >"$TMP_DIR/fixture.log" 2>&1 &
FIXTURE_PID="$!"

for _ in $(seq 1 50); do
  if [[ -s "$PORT_FILE" ]]; then
    break
  fi
  sleep 0.1
done
if [[ ! -s "$PORT_FILE" ]]; then
  echo "error: fixture_server.py failed to start" >&2
  cat "$TMP_DIR/fixture.log" >&2 || true
  exit 1
fi
FIXTURE_PORT="$(cat "$PORT_FILE")"
FIXTURE_URL="http://127.0.0.1:${FIXTURE_PORT}"
echo "==> [Tier 4] Fixture server ready at $FIXTURE_URL"

FILTER_STAGE_DIR="$TMP_DIR/filters"
mkdir -p "$FILTER_STAGE_DIR"
cp "$CORPUS_PATH" "$FILTER_STAGE_DIR/easylist_bench.txt"

T4_RUST_JSON="$TMP_DIR/t4_rust_release.json"
T4_BLOOD_JSON="$TMP_DIR/t4_blood_release.json"

echo "==> [Tier 4] Running Rust E2E against packaged Slat Engine.app"
"$RUST_BENCH_BIN" --tier4 --engine "$RUST_ENG_BIN" --base-url "$FIXTURE_URL" --filter-dir "$FILTER_STAGE_DIR" --label rust_release > "$T4_RUST_JSON"

echo "==> [Tier 4] Running Blood E2E against packaged Slat Engine Blood.app"
"$BLOOD_BENCH_BIN" --tier4 --engine "$BLOOD_ENG_BIN" --base-url "$FIXTURE_URL" --filter-dir "$FILTER_STAGE_DIR" --label blood_release > "$T4_BLOOD_JSON"

# ============================================================================
# Assemble unified JSON & generate benchmarks/REPORT.md
# ============================================================================
echo "==> Assembling $RESULTS_JSON"
export BENCH_CAPTURED_AT="$TIMESTAMP"
export BENCH_GIT_COMMIT
BENCH_GIT_COMMIT="$(git -C "$ROOT_DIR" rev-parse HEAD)"
export BENCH_CEF_TAG="$SLAT_CEF_RELEASE_TAG"
export BENCH_T1_COLD_RUST_REL="$T1_COLD_RUST_REL"
export BENCH_T1_COLD_RUST_CHK="$T1_COLD_RUST_CHK"
export BENCH_T1_COLD_BLOOD_REL="$T1_COLD_BLOOD_REL"
export BENCH_INCR_R_CORE_CHECK="$INCR_R_CORE_CHECK" BENCH_INCR_R_CORE_TEST="$INCR_R_CORE_TEST" BENCH_INCR_R_CORE_BUILD="$INCR_R_CORE_BUILD"
export BENCH_INCR_B_CORE_CHECK="$INCR_B_CORE_CHECK" BENCH_INCR_B_CORE_TEST="$INCR_B_CORE_TEST" BENCH_INCR_B_CORE_BUILD="$INCR_B_CORE_BUILD"
export BENCH_INCR_R_APP_CHECK="$INCR_R_APP_CHECK" BENCH_INCR_R_APP_TEST="$INCR_R_APP_TEST" BENCH_INCR_R_APP_BUILD="$INCR_R_APP_BUILD"
export BENCH_INCR_B_APP_CHECK="$INCR_B_APP_CHECK" BENCH_INCR_B_APP_TEST="$INCR_B_APP_TEST" BENCH_INCR_B_APP_BUILD="$INCR_B_APP_BUILD"
export BENCH_INCR_R_ENG_CHECK="$INCR_R_ENG_CHECK" BENCH_INCR_R_ENG_TEST="$INCR_R_ENG_TEST" BENCH_INCR_R_ENG_BUILD="$INCR_R_ENG_BUILD"
export BENCH_INCR_B_ENG_CHECK="$INCR_B_ENG_CHECK" BENCH_INCR_B_ENG_TEST="$INCR_B_ENG_TEST" BENCH_INCR_B_ENG_BUILD="$INCR_B_ENG_BUILD"
export BENCH_SZ_R_APP_UN="$SZ_R_APP_UN" BENCH_SZ_R_APP_ST="$SZ_R_APP_ST"
export BENCH_SZ_R_ENG_UN="$SZ_R_ENG_UN" BENCH_SZ_R_ENG_ST="$SZ_R_ENG_ST"
export BENCH_SZ_R_HLP_UN="$SZ_R_HLP_UN" BENCH_SZ_R_HLP_ST="$SZ_R_HLP_ST"
export BENCH_SZ_RC_APP_UN="$SZ_RC_APP_UN" BENCH_SZ_RC_APP_ST="$SZ_RC_APP_ST"
export BENCH_SZ_RC_ENG_UN="$SZ_RC_ENG_UN" BENCH_SZ_RC_ENG_ST="$SZ_RC_ENG_ST"
export BENCH_SZ_RC_HLP_UN="$SZ_RC_HLP_UN" BENCH_SZ_RC_HLP_ST="$SZ_RC_HLP_ST"
export BENCH_SZ_B_APP_UN="$SZ_B_APP_UN" BENCH_SZ_B_APP_ST="$SZ_B_APP_ST"
export BENCH_SZ_B_ENG_UN="$SZ_B_ENG_UN" BENCH_SZ_B_ENG_ST="$SZ_B_ENG_ST"
export BENCH_SZ_B_HLP_UN="$SZ_B_HLP_UN" BENCH_SZ_B_HLP_ST="$SZ_B_HLP_ST"
export BENCH_RUST_BUNDLE_TOTAL="$RUST_BUNDLE_TOTAL" BENCH_RUST_CEF_SIZE="$RUST_CEF_SIZE" BENCH_RUST_BUNDLE_NO_CEF="$RUST_BUNDLE_NO_CEF"
export BENCH_BLOOD_BUNDLE_TOTAL="$BLOOD_BUNDLE_TOTAL" BENCH_BLOOD_CEF_SIZE="$BLOOD_CEF_SIZE" BENCH_BLOOD_BUNDLE_NO_CEF="$BLOOD_BUNDLE_NO_CEF"
export BENCH_VER_R_UNIT="$VER_R_UNIT" BENCH_VER_R_SMOKE="$VER_R_SMOKE" BENCH_VER_R_MODEL="$VER_R_MODEL"
export BENCH_VER_B_UNIT="$VER_B_UNIT" BENCH_VER_B_SMOKE="$VER_B_SMOKE" BENCH_VER_B_MODEL="$VER_B_MODEL"

python3 - "$RESULTS_JSON" "$T2_RUST_REL_JSON" "$T2_RUST_CHK_JSON" "$T2_BLOOD_REL_JSON" "$T3_RUST_REL_JSON" "$T3_RUST_CHK_JSON" "$T3_BLOOD_REL_JSON" "$SMOKE_METRICS_JSON" "$T4_RUST_JSON" "$T4_BLOOD_JSON" <<'PY'
import json, os, platform, subprocess, sys

def run_out(cmd):
    return subprocess.check_output(cmd, text=True).strip()

def load(p):
    with open(p, encoding="utf-8") as fh:
        return json.load(fh)

env = os.environ
out_path = sys.argv[1]

doc = {
    "meta": {
        "captured_at_utc": env["BENCH_CAPTURED_AT"],
        "git_commit": env["BENCH_GIT_COMMIT"],
        "cef_release_tag": env["BENCH_CEF_TAG"],
        "machine": {
            "macos_version": run_out(["sw_vers", "-productVersion"]),
            "arch": platform.machine(),
            "cpu": run_out(["sysctl", "-n", "machdep.cpu.brand_string"]),
            "mem_bytes": int(run_out(["sysctl", "-n", "hw.memsize"])),
        },
        "toolchains": {
            "rustc": run_out(["rustc", "--version"]),
            "cargo": run_out(["cargo", "--version"]),
            "blood": run_out(["blood", "--version"]),
            "clang": run_out(["clang", "--version"]).splitlines()[0],
        },
    },
    "tier1": {
        "cold_build_sec": {
            "rust_release": float(env["BENCH_T1_COLD_RUST_REL"]),
            "rust_checked": float(env["BENCH_T1_COLD_RUST_CHK"]),
            "blood_release": float(env["BENCH_T1_COLD_BLOOD_REL"]),
        },
        "incremental_sec": {
            "core": {
                "rust": {
                    "check": float(env["BENCH_INCR_R_CORE_CHECK"]),
                    "test": float(env["BENCH_INCR_R_CORE_TEST"]),
                    "build": float(env["BENCH_INCR_R_CORE_BUILD"]),
                },
                "blood": {
                    "check": float(env["BENCH_INCR_B_CORE_CHECK"]),
                    "test": float(env["BENCH_INCR_B_CORE_TEST"]),
                    "build": float(env["BENCH_INCR_B_CORE_BUILD"]),
                },
            },
            "app": {
                "rust": {
                    "check": float(env["BENCH_INCR_R_APP_CHECK"]),
                    "test": float(env["BENCH_INCR_R_APP_TEST"]),
                    "build": float(env["BENCH_INCR_R_APP_BUILD"]),
                },
                "blood": {
                    "check": float(env["BENCH_INCR_B_APP_CHECK"]),
                    "test": float(env["BENCH_INCR_B_APP_TEST"]),
                    "build": float(env["BENCH_INCR_B_APP_BUILD"]),
                },
            },
            "engine": {
                "rust": {
                    "check": float(env["BENCH_INCR_R_ENG_CHECK"]),
                    "test": float(env["BENCH_INCR_R_ENG_TEST"]),
                    "build": float(env["BENCH_INCR_R_ENG_BUILD"]),
                },
                "blood": {
                    "check": float(env["BENCH_INCR_B_ENG_CHECK"]),
                    "test": float(env["BENCH_INCR_B_ENG_TEST"]),
                    "build": float(env["BENCH_INCR_B_ENG_BUILD"]),
                },
            },
        },
        "binary_sizes": {
            "rust_release": {
                "slat-app": {"unstripped": int(env["BENCH_SZ_R_APP_UN"]), "stripped": int(env["BENCH_SZ_R_APP_ST"])},
                "slat-engine": {"unstripped": int(env["BENCH_SZ_R_ENG_UN"]), "stripped": int(env["BENCH_SZ_R_ENG_ST"])},
                "slat-engine-helper": {"unstripped": int(env["BENCH_SZ_R_HLP_UN"]), "stripped": int(env["BENCH_SZ_R_HLP_ST"])},
            },
            "rust_checked": {
                "slat-app": {"unstripped": int(env["BENCH_SZ_RC_APP_UN"]), "stripped": int(env["BENCH_SZ_RC_APP_ST"])},
                "slat-engine": {"unstripped": int(env["BENCH_SZ_RC_ENG_UN"]), "stripped": int(env["BENCH_SZ_RC_ENG_ST"])},
                "slat-engine-helper": {"unstripped": int(env["BENCH_SZ_RC_HLP_UN"]), "stripped": int(env["BENCH_SZ_RC_HLP_ST"])},
            },
            "blood_release": {
                "slat-app": {"unstripped": int(env["BENCH_SZ_B_APP_UN"]), "stripped": int(env["BENCH_SZ_B_APP_ST"])},
                "slat-engine": {"unstripped": int(env["BENCH_SZ_B_ENG_UN"]), "stripped": int(env["BENCH_SZ_B_ENG_ST"])},
                "slat-engine-helper": {"unstripped": int(env["BENCH_SZ_B_HLP_UN"]), "stripped": int(env["BENCH_SZ_B_HLP_ST"])},
            },
        },
        "bundle_sizes_no_cef": {
            "rust_app_total_bytes": int(env["BENCH_RUST_BUNDLE_TOTAL"]),
            "rust_app_bytes": int(env["BENCH_RUST_BUNDLE_NO_CEF"]),
            "blood_app_total_bytes": int(env["BENCH_BLOOD_BUNDLE_TOTAL"]),
            "blood_app_bytes": int(env["BENCH_BLOOD_BUNDLE_NO_CEF"]),
            "cef_framework_bytes": int(env["BENCH_RUST_CEF_SIZE"]),
        },
        "verification_sec": {
            "rust": {
                "unit_tests": float(env["BENCH_VER_R_UNIT"]),
                "smoke_dev": float(env["BENCH_VER_R_SMOKE"]),
                "model_verify": float(env["BENCH_VER_R_MODEL"]),
            },
            "blood": {
                "unit_tests": float(env["BENCH_VER_B_UNIT"]),
                "smoke_dev": float(env["BENCH_VER_B_SMOKE"]),
                "model_verify": float(env["BENCH_VER_B_MODEL"]),
            },
        },
    },
    "tier2": {
        "rust_release": load(sys.argv[2]),
        "rust_checked": load(sys.argv[3]),
        "blood_release": load(sys.argv[4]),
    },
    "tier3": {
        "rust_release": load(sys.argv[5]),
        "rust_checked": load(sys.argv[6]),
        "blood_release": load(sys.argv[7]),
        "smoke_binary": load(sys.argv[8]),
    },
    "tier4": {
        "rust_release": load(sys.argv[9]),
        "blood_release": load(sys.argv[10]),
    },
}

with open(out_path, "w", encoding="utf-8") as fh:
    json.dump(doc, fh, indent=2)
PY

python3 "$ROOT_DIR/benchmarks/report.py" "$RESULTS_JSON" -o "$REPORT_MD"
echo "[benchmarks] DONE: $REPORT_MD"
