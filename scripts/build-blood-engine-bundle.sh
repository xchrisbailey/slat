#!/usr/bin/env bash
# shellcheck source-path=SCRIPTDIR
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

PROFILE="${SLAT_BUILD_PROFILE:-debug}"
APP_NAME="Slat Engine Blood.app"
OUT_DIR="${SLAT_ENGINE_BUNDLE_OUT:-$ROOT_DIR/blood/target/$PROFILE}"
APP_DIR="$OUT_DIR/$APP_NAME"
VERSION="158.0.7"
BUNDLE_ID="dev.slat.engine.blood"
ICON_SRC="$ROOT_DIR/crates/slat-app/assets/icons/AppIcon.icns"

RELEASE_ENV="$ROOT_DIR/scripts/cef-release.env"
ENTITLEMENTS="$ROOT_DIR/scripts/entitlements/engine.plist"
# Release builds set this so a failed download can't silently ship stock CEF (no codecs or privacy patches).
REQUIRE_PINNED="${SLAT_CEF_REQUIRE_PINNED:-0}"

# shellcheck source=lib/codesign.sh
source "$ROOT_DIR/scripts/lib/codesign.sh"

resolve_custom_release_framework() {
  if [[ "${SLAT_CEF_SKIP_DOWNLOAD:-0}" == "1" || ! -f "$RELEASE_ENV" ]]; then
    return 1
  fi
  if ! command -v curl >/dev/null 2>&1 || ! command -v zstd >/dev/null 2>&1; then
    echo "warning: curl and zstd are needed to fetch the pinned slat-chromium framework" >&2
    return 1
  fi
  # shellcheck source=cef-release.env
  source "$RELEASE_ENV"
  local cache_root="$HOME/Library/Caches/slat/cef/$SLAT_CEF_RELEASE_TAG"
  local fw_dir="$cache_root/Chromium Embedded Framework.framework"
  local stamp_file="$cache_root/.sha256"

  if [[ -d "$fw_dir" && -f "$stamp_file" ]] && [[ "$(cat "$stamp_file")" == "$SLAT_CEF_SHA256" ]]; then
    echo "$fw_dir"
    return 0
  fi

  local tmp_dir="$cache_root/.tmp-$$"
  rm -rf "$tmp_dir"
  mkdir -p "$cache_root" "$tmp_dir"
  local archive="$tmp_dir/$SLAT_CEF_TARBALL_NAME"
  echo "Downloading pinned slat-chromium framework ($SLAT_CEF_RELEASE_TAG)..." >&2
  if ! curl -fsSL "$SLAT_CEF_TARBALL_URL" -o "$archive"; then
    rm -rf "$tmp_dir"
    return 1
  fi

  local actual_sha
  actual_sha="$(shasum -a 256 "$archive" | awk '{print $1}')"
  if [[ "$actual_sha" != "$SLAT_CEF_SHA256" ]]; then
    echo "error: SHA256 mismatch for $SLAT_CEF_TARBALL_NAME (expected $SLAT_CEF_SHA256, got $actual_sha)" >&2
    rm -rf "$tmp_dir"
    return 1
  fi

  rm -rf "$fw_dir"
  if ! zstd -dc "$archive" | tar -C "$tmp_dir" -xf - || [[ ! -d "$tmp_dir/Chromium Embedded Framework.framework" ]]; then
    rm -rf "$tmp_dir"
    return 1
  fi

  mv "$tmp_dir/Chromium Embedded Framework.framework" "$fw_dir"
  printf '%s\n' "$SLAT_CEF_SHA256" >"$stamp_file"
  rm -rf "$tmp_dir"
  echo "$fw_dir"
  return 0
}

resolve_cef_framework() {
  if [[ "$REQUIRE_PINNED" == "1" ]]; then
    if resolve_custom_release_framework; then
      return 0
    fi
    echo "error: SLAT_CEF_REQUIRE_PINNED=1 but the pinned slat-chromium framework could not be fetched or verified" >&2
    return 1
  fi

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

  if resolve_custom_release_framework; then
    return 0
  fi

  local cached="$HOME/Library/Application Support/co.anomaly.opencode/browser-engine/cef/$VERSION/Chromium Embedded Framework.framework"
  if [[ -d "$cached" ]]; then
    echo "$cached"
    return 0
  fi

  local search_roots=("$ROOT_DIR/target")
  local git_common_dir=""
  if git_common_dir="$(git -C "$ROOT_DIR" rev-parse --git-common-dir 2>/dev/null)"; then
    local common_parent
    common_parent="$(cd "$ROOT_DIR/$git_common_dir/.." 2>/dev/null && pwd || true)"
    if [[ -n "$common_parent" && "$common_parent" != "$ROOT_DIR" && -d "$common_parent/target" ]]; then
      search_roots+=("$common_parent/target")
    fi
  fi

  local root found
  for root in "${search_roots[@]}"; do
    [[ -d "$root" ]] || continue
    found="$(find "$root" -maxdepth 8 -type d -name "Chromium Embedded Framework.framework" 2>/dev/null | head -n 1 || true)"
    if [[ -n "$found" && -d "$found" ]]; then
      echo "$found"
      return 0
    fi
  done
  return 1
}

# Ensure CEF 158.0.7 C-API headers are staged for Blood's FFI compilation.
"$ROOT_DIR/scripts/prepare-cef-headers.sh"

mkdir -p "$OUT_DIR"
MAIN_BIN="$OUT_DIR/slat-engine"
HELPER_BIN="$OUT_DIR/slat-engine-helper"

BLOOD_FLAGS=()
if [[ "$PROFILE" == "release" ]]; then
  BLOOD_FLAGS+=(--release)
fi

(
  cd "$ROOT_DIR/blood"
  blood build slat_engine.main "${BLOOD_FLAGS[@]}" -o "$MAIN_BIN"
  blood build slat_engine.helper.main "${BLOOD_FLAGS[@]}" -o "$HELPER_BIN"
)

FRAMEWORK_SRC="$(resolve_cef_framework)" || {
  echo "error: could not locate Chromium Embedded Framework.framework" >&2
  exit 1
}
echo "Using CEF framework: $FRAMEWORK_SRC"

if [[ ! -x "$MAIN_BIN" || ! -x "$HELPER_BIN" ]]; then
  echo "error: missing built binaries in $OUT_DIR" >&2
  exit 1
fi

write_plist() {
  local plist_path="$1"
  local exe_name="$2"
  local bundle_id="$3"
  local icon_name="${4:-}"
  local icon_entry=""
  if [[ -n "$icon_name" ]]; then
    icon_entry=$'\n\t<key>CFBundleIconFile</key>\n\t<string>'"$icon_name"$'</string>'
  fi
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
	<string>$exe_name</string>${icon_entry}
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
if [[ -f "$ICON_SRC" ]]; then
  cp "$ICON_SRC" "$APP_DIR/Contents/Resources/AppIcon.icns"
  write_plist "$APP_DIR/Contents/Info.plist" "slat-engine" "$BUNDLE_ID" "AppIcon"
else
  write_plist "$APP_DIR/Contents/Info.plist" "slat-engine" "$BUNDLE_ID"
fi

FRAMEWORK_DST="$APP_DIR/Contents/Frameworks/Chromium Embedded Framework.framework"
cp -R "$FRAMEWORK_SRC" "$FRAMEWORK_DST"

# Trim optional SwiftShader fallback and non-English locales to keep bundle lean.
for lib_dir in "$FRAMEWORK_DST/Libraries" "$FRAMEWORK_DST/Versions/A/Libraries"; do
  if [[ -d "$lib_dir" && ! -L "$lib_dir" ]]; then
    rm -f "$lib_dir/libvk_swiftshader.dylib" "$lib_dir/vk_swiftshader_icd.json"
  fi
done
for res_dir in "$FRAMEWORK_DST/Resources" "$FRAMEWORK_DST/Versions/A/Resources"; do
  if [[ -d "$res_dir" && ! -L "$res_dir" ]]; then
    find "$res_dir" -maxdepth 1 -type d -name "*.lproj" ! -name "en.lproj" ! -name "en_US.lproj" -exec rm -rf {} +
  fi
done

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

# Sign inside-out: framework, helpers, then the outer app bundle.
slat_sign_framework "$FRAMEWORK_DST"
for suffix in "${HELPERS[@]}"; do
  slat_sign "$APP_DIR/Contents/Frameworks/slat-engine $suffix.app" "$ENTITLEMENTS"
done
slat_sign "$APP_DIR" "$ENTITLEMENTS"
codesign --verify --deep --strict "$APP_DIR"

echo "Built and signed: $APP_DIR"
