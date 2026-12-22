# shellcheck shell=bash
# Shared signing helper for Slat bundle scripts.
#
# SLAT_CODESIGN_IDENTITY defaults to "-" (ad-hoc) for local builds. Any other value is treated as a
# Developer ID identity: notarization rejects binaries without the hardened runtime and a secure
# timestamp, so both are added only in that mode.
SLAT_CODESIGN_IDENTITY="${SLAT_CODESIGN_IDENTITY:--}"

slat_is_adhoc_identity() {
  [[ "$SLAT_CODESIGN_IDENTITY" == "-" ]]
}

# slat_sign <path> [entitlements-plist]
slat_sign() {
  local target="$1"
  local entitlements="${2:-}"
  local args=(--force --sign "$SLAT_CODESIGN_IDENTITY")
  if ! slat_is_adhoc_identity; then
    args+=(--timestamp --options runtime)
    if [[ -n "$entitlements" ]]; then
      args+=(--entitlements "$entitlements")
    fi
  fi
  codesign "${args[@]}" "$target"
}

# Signs every nested Mach-O inside a framework version (e.g. libcef_sandbox.dylib) before the
# framework itself; notarization checks each binary, not just the bundle seal.
slat_sign_framework() {
  local framework="$1"
  local file
  while IFS= read -r -d '' file; do
    if file -b "$file" | grep -q 'Mach-O'; then
      slat_sign "$file"
    fi
  done < <(find "$framework/Versions" -type f ! -path '*/_CodeSignature/*' ! -name "$(basename "$framework" .framework)" -print0)
  slat_sign "$framework"
}