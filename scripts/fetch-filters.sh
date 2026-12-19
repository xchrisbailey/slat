#!/usr/bin/env bash
set -euo pipefail

FILTER_DIR="${SLAT_FILTER_DIR:-$HOME/Library/Application Support/slat/filters}"
mkdir -p "$FILTER_DIR"

fetch_list() {
    local filename="$1"
    local url="$2"
    local dest="$FILTER_DIR/$filename"
    local tmp
    tmp="$(mktemp "$FILTER_DIR/.${filename}.XXXXXX")"

    if curl -fsSL --retry 3 --connect-timeout 15 --max-time 120 "$url" -o "$tmp"; then
        mv "$tmp" "$dest"
        printf 'updated %s\n' "$dest"
    else
        rm -f "$tmp"
        printf 'error: failed to fetch %s from %s\n' "$filename" "$url" >&2
        return 1
    fi
}

fetch_list "easylist.txt" "https://easylist.to/easylist/easylist.txt"
fetch_list "easyprivacy.txt" "https://easylist.to/easylist/easyprivacy.txt"
fetch_list "peter-lowe.txt" "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext"
fetch_list "ublock-filters.txt" "https://ublockorigin.github.io/uAssets/filters/filters.txt"
fetch_list "ublock-privacy.txt" "https://ublockorigin.github.io/uAssets/filters/privacy.txt"
fetch_list "ublock-unbreak.txt" "https://ublockorigin.github.io/uAssets/filters/unbreak.txt"
fetch_list "ublock-quick-fixes.txt" "https://ublockorigin.github.io/uAssets/filters/quick-fixes.txt"

# Remove stale precompiled snapshot so Slat reloads the updated .txt lists (or recompile via compile_snapshot).
if [[ -f "$FILTER_DIR/filters.dat" ]]; then
    rm -f "$FILTER_DIR/filters.dat"
    printf 'removed stale snapshot %s/filters.dat\n' "$FILTER_DIR"
fi

printf 'Filter lists ready in %s\n' "$FILTER_DIR"
