#!/usr/bin/env bash
# Run Slat's tear model-based test suite (`crates/slat-tear`).
#
# Usage:
#   ./scripts/tear.sh                  # run all 4 model tests (default runs)
#   ./scripts/tear.sh --runs 100       # pass extra flags to every `tear test` call
#   ./scripts/tear.sh --verify-bugs    # verify every model test catches its planted bug
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

TEAR_REV="0ec1fd441f5b0ab795ccaf195c20804da3d31a1a"

if ! command -v tear >/dev/null 2>&1; then
  echo "error: 'tear' CLI not found on PATH." >&2
  echo "Install it with:" >&2
  echo "  cargo install --locked --git https://github.com/anomalyco/tear --rev ${TEAR_REV} tear-cli" >&2
  exit 1
fi

VERIFY_BUGS=0
EXTRA_ARGS=()
for arg in "$@"; do
  if [[ "$arg" == "--verify-bugs" ]]; then
    VERIFY_BUGS=1
  else
    EXTRA_ARGS+=("$arg")
  fi
done

cargo build -p slat-tear
HOST_BIN="${ROOT_DIR}/target/debug/slat-tear"

if [[ "$VERIFY_BUGS" -eq 1 ]]; then
  for test_id in ui-state-machine engine-ipc-recovery deadbolt-passkey-async osr-frame-pipeline; do
    echo "==> [plant-bug] ${test_id}"
    if tear test --host "$HOST_BIN" --test "$test_id" --plant-bug --runs 40 ${EXTRA_ARGS[@]+"${EXTRA_ARGS[@]}"}; then
      echo "ERROR: ${test_id} failed to catch its planted bug!" >&2
      exit 1
    fi
  done
  echo "[slat-tear] PASS: all 4 model tests caught and shrank their planted bugs"
  exit 0
fi

DEFAULT_RUNS="${TEAR_RUNS:-}"
run_suite() {
  local test_id="$1"
  local runs="$2"
  if [[ -n "$DEFAULT_RUNS" ]]; then
    runs="$DEFAULT_RUNS"
  fi
  echo "==> tear test: ${test_id} (${runs} runs)"
  tear test --host "$HOST_BIN" --test "$test_id" --runs "$runs" ${EXTRA_ARGS[@]+"${EXTRA_ARGS[@]}"}
}

run_suite ui-state-machine 40
run_suite engine-ipc-recovery 25
run_suite deadbolt-passkey-async 50
run_suite osr-frame-pipeline 100
echo "[slat-tear] PASS: all 4 model-based test suites passed"
