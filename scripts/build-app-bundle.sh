#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

PROFILE="${SLAT_BUILD_PROFILE:-debug}"
APP_NAME="Slat.app"
OUT_DIR="${SLAT_APP_BUNDLE_OUT:-$ROOT_DIR/target/$PROFILE}"
APP_DIR="$OUT_DIR/$APP_NAME"
REBUILD_ENGINE="${SLAT_REBUILD_ENGINE:-0}"
BUNDLE_ID="dev.slat.browser"
ICON_SRC="$ROOT_DIR/crates/slat-app/assets/icons/AppIcon.icns"

# shellcheck source=lib/codesign.sh
source "$ROOT_DIR/scripts/lib/codesign.sh"

VERSION="$(awk -F'"' '/^version = "/ { print $2; exit }' "$ROOT_DIR/Cargo.toml")"
if [[ -z "$VERSION" ]]; then
  VERSION="0.1.0"
fi

CARGO_FLAGS=(-p slat-app)
if [[ "$PROFILE" == "release" ]]; then
  CARGO_FLAGS+=(--release)
fi

cargo build "${CARGO_FLAGS[@]}"

ENGINE_APP="$OUT_DIR/Slat Engine.app"
if [[ "$REBUILD_ENGINE" == "1" || ! -d "$ENGINE_APP" ]]; then
  SLAT_BUILD_PROFILE="$PROFILE" SLAT_ENGINE_BUNDLE_OUT="$OUT_DIR" "$ROOT_DIR/scripts/build-engine-bundle.sh"
fi

APP_BIN="$OUT_DIR/slat-app"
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

rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"

cp "$APP_BIN" "$APP_DIR/Contents/MacOS/slat-app"
chmod +x "$APP_DIR/Contents/MacOS/slat-app"
cp "$ICON_SRC" "$APP_DIR/Contents/Resources/AppIcon.icns"
ditto "$ENGINE_APP" "$APP_DIR/Contents/Resources/Slat Engine.app"

cat >"$APP_DIR/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>English</string>
	<key>CFBundleDisplayName</key>
	<string>Slat</string>
	<key>CFBundleExecutable</key>
	<string>slat-app</string>
	<key>CFBundleIconFile</key>
	<string>AppIcon</string>
	<key>CFBundleIdentifier</key>
	<string>$BUNDLE_ID</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>Slat</string>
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

# Sign the outer app bundle (inner Slat Engine.app keeps its own signature; ditto preserves it).
slat_sign "$APP_DIR"
codesign --verify --deep --strict "$APP_DIR"

echo "Built and signed: $APP_DIR"
