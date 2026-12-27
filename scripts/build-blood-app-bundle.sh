#!/usr/bin/env bash
# shellcheck source-path=SCRIPTDIR
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

PROFILE="${SLAT_BUILD_PROFILE:-debug}"
for arg in "$@"; do
  case "$arg" in
    --release)
      PROFILE="release"
      ;;
    --debug)
      PROFILE="debug"
      ;;
    *)
      echo "usage: $0 [--debug | --release]" >&2
      exit 2
      ;;
  esac
done

APP_NAME="Slat Blood.app"
OUT_DIR="${SLAT_APP_BUNDLE_OUT:-$ROOT_DIR/blood/target/$PROFILE}"
APP_DIR="$OUT_DIR/$APP_NAME"
REBUILD_ENGINE="${SLAT_REBUILD_ENGINE:-0}"
BUNDLE_ID="dev.slat.browser.blood"
ICON_SRC="$ROOT_DIR/crates/slat-app/assets/icons/AppIcon.icns"
FONTS_SRC="$ROOT_DIR/crates/slat-app/assets/fonts"
ENTITLEMENTS="$ROOT_DIR/scripts/entitlements/app.plist"

# shellcheck source=lib/codesign.sh
source "$ROOT_DIR/scripts/lib/codesign.sh"

VERSION="$(awk -F'"' '/version:/ { print $2; exit }' "$ROOT_DIR/blood/pkg/slat_app/package.blood")"
if [[ -z "$VERSION" ]]; then
  VERSION="0.1.1"
fi

# Ensure CEF C-API headers are staged before building workspace packages.
"$ROOT_DIR/scripts/prepare-cef-headers.sh"

mkdir -p "$OUT_DIR"
APP_BIN="$OUT_DIR/slat-app"

BLOOD_FLAGS=()
if [[ "$PROFILE" == "release" ]]; then
  BLOOD_FLAGS+=(--opt 3 --lto thin)
fi

(
  cd "$ROOT_DIR/blood"
  if [[ "$PROFILE" == "release" ]]; then
    BLOOD_CPU="${BLOOD_CPU:-native}" blood build slat_app.main "${BLOOD_FLAGS[@]}" -o "$APP_BIN"
  else
    blood build slat_app.main -o "$APP_BIN"
  fi
)

ENGINE_APP="$OUT_DIR/Slat Engine Blood.app"
if [[ "$REBUILD_ENGINE" == "1" || ! -d "$ENGINE_APP" ]]; then
  SLAT_BUILD_PROFILE="$PROFILE" SLAT_ENGINE_BUNDLE_OUT="$OUT_DIR" "$ROOT_DIR/scripts/build-blood-engine-bundle.sh"
fi

if [[ ! -x "$APP_BIN" ]]; then
  echo "error: missing built binary $APP_BIN" >&2
  exit 1
fi
if [[ ! -d "$ENGINE_APP" ]]; then
  echo "error: missing engine bundle $ENGINE_APP" >&2
  exit 1
fi
if [[ ! -f "$ICON_SRC" ]]; then
  echo "error: missing icon asset $ICON_SRC" >&2
  exit 1
fi
if [[ ! -d "$FONTS_SRC" ]]; then
  echo "error: missing fonts directory $FONTS_SRC" >&2
  exit 1
fi

rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"

cp "$APP_BIN" "$APP_DIR/Contents/MacOS/slat-app"
chmod +x "$APP_DIR/Contents/MacOS/slat-app"
cp "$ICON_SRC" "$APP_DIR/Contents/Resources/AppIcon.icns"
ditto "$FONTS_SRC" "$APP_DIR/Contents/Resources/fonts"
ditto "$ENGINE_APP" "$APP_DIR/Contents/Resources/Slat Engine Blood.app"

cat >"$APP_DIR/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>English</string>
	<key>CFBundleDisplayName</key>
	<string>Slat Blood</string>
	<key>CFBundleExecutable</key>
	<string>slat-app</string>
	<key>CFBundleIconFile</key>
	<string>AppIcon</string>
	<key>CFBundleIdentifier</key>
	<string>$BUNDLE_ID</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>Slat Blood</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>$VERSION</string>
	<key>CFBundleVersion</key>
	<string>$VERSION</string>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.productivity</string>
	<key>LSMinimumSystemVersion</key>
	<string>13.0</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSSupportsAutomaticGraphicsSwitching</key>
	<true/>
</dict>
</plist>
EOF

# Sign the outer app bundle (inner Slat Engine Blood.app keeps its own signature; ditto preserves it).
if [[ -f "$ENTITLEMENTS" ]]; then
  slat_sign "$APP_DIR" "$ENTITLEMENTS"
else
  slat_sign "$APP_DIR"
fi
codesign --verify --deep --strict "$APP_DIR"

echo "Built and signed: $APP_DIR"
