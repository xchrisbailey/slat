#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

PROFILE="${SLAT_BUILD_PROFILE:-debug}"
APP_NAME="Slat Engine.app"
OUT_DIR="${SLAT_ENGINE_BUNDLE_OUT:-$ROOT_DIR/target/$PROFILE}"
APP_DIR="$OUT_DIR/$APP_NAME"
VERSION="158.0.7"
BUNDLE_ID="dev.slat.engine"

resolve_cef_framework() {
  if [[ -n "${CEF_PATH:-}" ]]; then
    if [[ -d "$CEF_PATH/Chromium Embedded Framework.framework" ]]; then
      echo "$CEF_PATH/Chromium Embedded Framework.framework"
      return 0
    fi
    if [[ -d "$CEF_PATH/Release/Chromium Embedded Framework.framework" ]]; then
      echo "$CEF_PATH/Release/Chromium Embedded Framework.framework"
      return 0
    fi
  fi

  local cached="$HOME/Library/Application Support/co.anomaly.opencode/browser-engine/cef/158.0.7/Chromium Embedded Framework.framework"
  if [[ -d "$cached" ]]; then
    echo "$cached"
    return 0
  fi

  local found
  found="$(find "$ROOT_DIR/target" -maxdepth 6 -type d -name "Chromium Embedded Framework.framework" 2>/dev/null | head -n 1 || true)"
  if [[ -n "$found" && -d "$found" ]]; then
    echo "$found"
    return 0
  fi
  return 1
}

# Only pass CEF_PATH to cargo if it points to a full CEF SDK (with archive.json / CMakeLists.txt),
# so cef-dll-sys does not write downloaded SDK artifacts into a framework-only cache directory.
if [[ -n "${CEF_PATH:-}" && ! -f "$CEF_PATH/archive.json" && ! -f "$CEF_PATH/CMakeLists.txt" ]]; then
  echo "Note: CEF_PATH points to a framework-only cache; building cef-dll-sys via target cache while reusing CEF_PATH framework."
  CACHED_FRAMEWORK_OVERRIDE="$CEF_PATH"
  unset CEF_PATH
else
  CACHED_FRAMEWORK_OVERRIDE=""
fi

CARGO_FLAGS=(-p slat-engine --bin slat-engine --bin slat-engine-helper)
if [[ "$PROFILE" == "release" ]]; then
  CARGO_FLAGS+=(--release)
fi

cargo build "${CARGO_FLAGS[@]}"

if [[ -n "$CACHED_FRAMEWORK_OVERRIDE" ]]; then
  export CEF_PATH="$CACHED_FRAMEWORK_OVERRIDE"
fi

FRAMEWORK_SRC="$(resolve_cef_framework)" || {
  echo "error: could not locate Chromium Embedded Framework.framework" >&2
  exit 1
}
echo "Using CEF framework: $FRAMEWORK_SRC"

MAIN_BIN="$OUT_DIR/slat-engine"
HELPER_BIN="$OUT_DIR/slat-engine-helper"

if [[ ! -x "$MAIN_BIN" || ! -x "$HELPER_BIN" ]]; then
  echo "error: missing built binaries in $OUT_DIR" >&2
  exit 1
fi

write_plist() {
  local plist_path="$1"
  local exe_name="$2"
  local bundle_id="$3"
  cat >"$plist_path" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>English</string>
	<key>CFBundleDisplayName</key>
	<string>$exe_name</string>
	<key>CFBundleExecutable</key>
	<string>$exe_name</string>
	<key>CFBundleIdentifier</key>
	<string>$bundle_id</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>$exe_name</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>$VERSION</string>
	<key>CFBundleVersion</key>
	<string>$VERSION</string>
	<key>LSEnvironment</key>
	<dict>
		<key>MallocNanoZone</key>
		<string>0</string>
	</dict>
	<key>LSMinimumSystemVersion</key>
	<string>13.0</string>
	<key>LSUIElement</key>
	<string>1</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSSupportsAutomaticGraphicsSwitching</key>
	<true/>
</dict>
</plist>
EOF
}

rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources" "$APP_DIR/Contents/Frameworks"

cp "$MAIN_BIN" "$APP_DIR/Contents/MacOS/slat-engine"
chmod +x "$APP_DIR/Contents/MacOS/slat-engine"
write_plist "$APP_DIR/Contents/Info.plist" "slat-engine" "$BUNDLE_ID"

FRAMEWORK_DST="$APP_DIR/Contents/Frameworks/Chromium Embedded Framework.framework"
cp -R "$FRAMEWORK_SRC" "$FRAMEWORK_DST"

# Trim optional SwiftShader fallback and non-English locales to keep bundle lean.
rm -f "$FRAMEWORK_DST/Libraries/libvk_swiftshader.dylib" "$FRAMEWORK_DST/Libraries/vk_swiftshader_icd.json"
if [[ -d "$FRAMEWORK_DST/Resources" ]]; then
  find "$FRAMEWORK_DST/Resources" -maxdepth 1 -type d -name "*.lproj" ! -name "en.lproj" ! -name "en_US.lproj" -exec rm -rf {} +
fi

HELPERS=(
  "Helper"
  "Helper (GPU)"
  "Helper (Renderer)"
  "Helper (Plugin)"
  "Helper (Alerts)"
)

for suffix in "${HELPERS[@]}"; do
  helper_exe="slat-engine $suffix"
  helper_app="$APP_DIR/Contents/Frameworks/$helper_exe.app"
  mkdir -p "$helper_app/Contents/MacOS"
  cp "$HELPER_BIN" "$helper_app/Contents/MacOS/$helper_exe"
  chmod +x "$helper_app/Contents/MacOS/$helper_exe"
  slug="$(echo "$suffix" | tr '[:upper:] ()' '[:lower:]---' | tr -s '-' | sed 's/-$//')"
  write_plist "$helper_app/Contents/Info.plist" "$helper_exe" "$BUNDLE_ID.$slug"
done

# Ad-hoc sign inner bundles/framework first, then the outer app bundle.
codesign --force --sign - "$FRAMEWORK_DST"
for suffix in "${HELPERS[@]}"; do
  codesign --force --sign - "$APP_DIR/Contents/Frameworks/slat-engine $suffix.app"
done
codesign --force --sign - "$APP_DIR"
codesign --verify --deep --strict "$APP_DIR"

echo "Built and signed: $APP_DIR"
