#!/usr/bin/env bash
# Packages a built Slat.app into dist/Slat-<version>-arm64.dmg (+ .sha256).
#
# With SLAT_NOTARIZE=1 and a Developer ID SLAT_CODESIGN_IDENTITY, notarizes and staples the app
# (so a copy dragged to /Applications works offline) and then the DMG. Needs APPLE_API_KEY (path
# to the .p8), APPLE_API_KEY_ID and APPLE_API_ISSUER.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/codesign.sh
source "$ROOT_DIR/scripts/lib/codesign.sh"

PROFILE="${SLAT_BUILD_PROFILE:-release}"
APP_DIR="${SLAT_APP_BUNDLE_OUT:-$ROOT_DIR/target/$PROFILE}/Slat.app"
DIST_DIR="${SLAT_DIST_DIR:-$ROOT_DIR/dist}"
NOTARIZE="${SLAT_NOTARIZE:-0}"

if [[ ! -d "$APP_DIR" ]]; then
  echo "error: missing $APP_DIR (run scripts/build-app-bundle.sh first)" >&2
  exit 1
fi
if [[ "$NOTARIZE" == "1" ]] && slat_is_adhoc_identity; then
  echo "error: SLAT_NOTARIZE=1 needs a Developer ID SLAT_CODESIGN_IDENTITY, not ad-hoc" >&2
  exit 1
fi

VERSION="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$APP_DIR/Contents/Info.plist")"
DMG="$DIST_DIR/Slat-$VERSION-arm64.dmg"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

# notarytool exits 0 for a finished-but-rejected submission, so check the status and dump Apple's
# log on failure instead of trusting the exit code.
notarize() {
  local artifact="$1"
  local result
  result="$WORK_DIR/notary-$(basename "$artifact").json"
  : "${APPLE_API_KEY:?APPLE_API_KEY (path to .p8) is required to notarize}"
  : "${APPLE_API_KEY_ID:?APPLE_API_KEY_ID is required to notarize}"
  : "${APPLE_API_ISSUER:?APPLE_API_ISSUER is required to notarize}"

  echo "Notarizing $(basename "$artifact")..."
  xcrun notarytool submit "$artifact" \
    --key "$APPLE_API_KEY" --key-id "$APPLE_API_KEY_ID" --issuer "$APPLE_API_ISSUER" \
    --wait --timeout 45m --output-format json >"$result"

  local status id
  status="$(plutil -extract status raw -o - "$result")"
  id="$(plutil -extract id raw -o - "$result")"
  echo "Notarization $id: $status"
  if [[ "$status" != "Accepted" ]]; then
    xcrun notarytool log "$id" \
      --key "$APPLE_API_KEY" --key-id "$APPLE_API_KEY_ID" --issuer "$APPLE_API_ISSUER" || true
    exit 1
  fi
}

if [[ "$NOTARIZE" == "1" ]]; then
  ditto -c -k --keepParent "$APP_DIR" "$WORK_DIR/Slat.zip"
  notarize "$WORK_DIR/Slat.zip"
  xcrun stapler staple "$APP_DIR"
fi

STAGE="$WORK_DIR/dmg"
mkdir -p "$STAGE" "$DIST_DIR"
ditto "$APP_DIR" "$STAGE/Slat.app"
ln -s /Applications "$STAGE/Applications"

rm -f "$DMG" "$DMG.sha256"
hdiutil create -volname "Slat" -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMG"

if ! slat_is_adhoc_identity; then
  codesign --force --timestamp --sign "$SLAT_CODESIGN_IDENTITY" "$DMG"
fi
if [[ "$NOTARIZE" == "1" ]]; then
  notarize "$DMG"
  xcrun stapler staple "$DMG"
fi

(cd "$DIST_DIR" && shasum -a 256 "$(basename "$DMG")" >"$(basename "$DMG").sha256")
echo "Packaged: $DMG"