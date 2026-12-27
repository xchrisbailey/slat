#!/usr/bin/env bash
# Run Slat's Blood workspace verification gate (check, lint, test, optional --smoke / --verify-bugs).
#
# Usage:
#   ./scripts/blood-verify.sh                # check, lint, test (+ --smoke & verify once implemented)
#   ./scripts/blood-verify.sh --verify-bugs  # verify slat_verify catches planted bugs
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BLOOD_DIR="$ROOT_DIR/blood"

if ! command -v blood >/dev/null 2>&1; then
  echo "error: 'blood' CLI not found on PATH." >&2
  exit 1
fi

VERIFY_BUGS=0
for arg in "$@"; do
  case "$arg" in
    --verify-bugs)
      VERIFY_BUGS=1
      ;;
    *)
      echo "error: unknown argument: $arg" >&2
      exit 2
      ;;
  esac
done

cd "$BLOOD_DIR"

if [[ -x "$ROOT_DIR/scripts/prepare-cef-headers.sh" ]]; then
  echo "==> prepare-cef-headers.sh"
  "$ROOT_DIR/scripts/prepare-cef-headers.sh"
fi

if [[ "$VERIFY_BUGS" -eq 1 ]]; then
  if [[ -f "$BLOOD_DIR/pkg/slat_verify/src/planted_bugs.blood" || -f "$BLOOD_DIR/pkg/slat_verify/planted_bugs.blood" ]]; then
    echo "==> blood run slat_verify.main (verify_bugs)"
    blood run slat_verify.main
  else
    echo "error: slat_verify planted-bug suite not found" >&2
    exit 1
  fi
  exit 0
fi

echo "==> blood check"
blood check

echo "==> blood lint"
blood lint

echo "==> blood test"
blood test

echo "==> blood test slat_verify --seeds 100"
blood test slat_verify --seeds 100

if [[ -f "$BLOOD_DIR/pkg/slat_app/src/smoke.blood" || -f "$BLOOD_DIR/pkg/slat_app/smoke.blood" ]]; then
  echo "==> blood run slat_app.main -- --smoke"
  blood run slat_app.main -- --smoke
fi

echo "[blood-verify] PASS"
