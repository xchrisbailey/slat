#!/usr/bin/env bash
# Populate local CEF 158.0.7 C-API headers cache and link `blood/pkg/slat_engine/native/cef_include`.
#
# Resolution order for `~/Library/Caches/slat/cef-headers/158.0.7/include`:
#   1. Reuse existing populated cache.
#   2. Copy from `$CEF_PATH/include` if set and valid.
#   3. Copy from any local Rust `target/*/build/cef-dll-sys/*/out/cef_macos_aarch64/include`
#      (checking both this worktree and the shared git common-dir root).
#   4. Download the minimal CEF 158.0.7 macOS arm64 binary distribution from Spotify CEF CDN
#      and extract only `include/`.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CEF_VERSION="158.0.7"
CEF_TARBALL="cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_macosarm64_minimal.tar.bz2"
CEF_TARBALL_URL="https://cef-builds.spotifycdn.com/cef_binary_158.0.7%2Bg8900448%2Bchromium-158.0.8127.108_macosarm64_minimal.tar.bz2"
CEF_TARBALL_SHA1="065a3f6ef3b792f634a000043e66904435a40b9f"

CACHE_DIR="$HOME/Library/Caches/slat/cef-headers/$CEF_VERSION"
CACHE_INCLUDE="$CACHE_DIR/include"
NATIVE_DIR="$ROOT_DIR/blood/pkg/slat_engine/native"
LINK_PATH="$NATIVE_DIR/cef_include"

is_valid_cef_include() {
  local dir="$1"
  [[ -f "$dir/capi/cef_app_capi.h" && -f "$dir/cef_api_versions.h" && -f "$dir/wrapper/cef_library_loader.h" ]]
}

find_local_cef_include() {
  if [[ -n "${CEF_PATH:-}" && -d "$CEF_PATH/include" ]] && is_valid_cef_include "$CEF_PATH/include"; then
    echo "$CEF_PATH/include"
    return 0
  fi

  local search_roots=("$ROOT_DIR/target")
  local common_git_dir
  if common_git_dir="$(git -C "$ROOT_DIR" rev-parse --git-common-dir 2>/dev/null)"; then
    if [[ "$common_git_dir" != /* ]]; then
      common_git_dir="$(cd "$ROOT_DIR/$common_git_dir" && pwd)"
    fi
    local shared_target
    shared_target="$(cd "$common_git_dir/.." && pwd)/target"
    if [[ "$shared_target" != "$ROOT_DIR/target" ]]; then
      search_roots+=("$shared_target")
    fi
  fi

  local root
  local candidate
  for root in "${search_roots[@]}"; do
    [[ -d "$root" ]] || continue
    while IFS= read -r candidate; do
      if is_valid_cef_include "$candidate"; then
        echo "$candidate"
        return 0
      fi
    done < <(find "$root" -maxdepth 8 -type d -path "*/build/cef-dll-sys/*/out/cef_macos_aarch64/include" 2>/dev/null)
  done

  return 1
}

populate_cache() {
  if is_valid_cef_include "$CACHE_INCLUDE"; then
    return 0
  fi

  mkdir -p "$CACHE_DIR"
  local tmp_dir="$CACHE_DIR/.tmp-$$"
  rm -rf "$tmp_dir"
  mkdir -p "$tmp_dir"

  local local_inc
  if local_inc="$(find_local_cef_include)"; then
    echo "Populating CEF $CEF_VERSION headers cache from local SDK: $local_inc" >&2
    cp -R "$local_inc" "$tmp_dir/include"
    rm -rf "$CACHE_INCLUDE"
    mv "$tmp_dir/include" "$CACHE_INCLUDE"
    rm -rf "$tmp_dir"
    return 0
  fi

  if ! command -v curl >/dev/null 2>&1 || ! command -v tar >/dev/null 2>&1; then
    rm -rf "$tmp_dir"
    echo "error: curl and tar are required to download CEF $CEF_VERSION headers" >&2
    return 1
  fi

  local archive="$tmp_dir/$CEF_TARBALL"
  echo "Downloading CEF $CEF_VERSION minimal SDK headers from Spotify CDN..." >&2
  if ! curl -fsSL "$CEF_TARBALL_URL" -o "$archive"; then
    rm -rf "$tmp_dir"
    echo "error: failed to download $CEF_TARBALL_URL" >&2
    return 1
  fi

  local actual_sha1
  actual_sha1="$(shasum -a 1 "$archive" | awk '{print $1}')"
  if [[ "$actual_sha1" != "$CEF_TARBALL_SHA1" ]]; then
    rm -rf "$tmp_dir"
    echo "error: SHA1 mismatch for $CEF_TARBALL (expected $CEF_TARBALL_SHA1, got $actual_sha1)" >&2
    return 1
  fi

  local top_dir="${CEF_TARBALL%.tar.bz2}"
  if ! tar -C "$tmp_dir" -xjf "$archive" "$top_dir/include"; then
    rm -rf "$tmp_dir"
    echo "error: failed to extract include/ from $CEF_TARBALL" >&2
    return 1
  fi

  if ! is_valid_cef_include "$tmp_dir/$top_dir/include"; then
    rm -rf "$tmp_dir"
    echo "error: extracted CEF include directory is incomplete" >&2
    return 1
  fi

  rm -rf "$CACHE_INCLUDE"
  mv "$tmp_dir/$top_dir/include" "$CACHE_INCLUDE"
  rm -rf "$tmp_dir"
}

populate_cache

mkdir -p "$NATIVE_DIR"
STAMP_FILE="$LINK_PATH/.cef-version"
if [[ -L "$LINK_PATH" ]]; then
  rm -f "$LINK_PATH"
fi
if [[ ! -f "$STAMP_FILE" || "$(cat "$STAMP_FILE")" != "$CEF_VERSION" ]] || ! is_valid_cef_include "$LINK_PATH/include"; then
  rm -rf "$LINK_PATH"
  mkdir -p "$LINK_PATH"
  cp -RL "$CACHE_INCLUDE" "$LINK_PATH/include"
  printf '%s\n' "$CEF_VERSION" >"$STAMP_FILE"
fi

echo "CEF $CEF_VERSION headers ready: $LINK_PATH/include (cached at $CACHE_INCLUDE)"
