---
title: Getting Started
order: 1
chapter: "01"
summary: Build Slat.app and Slat Engine.app on macOS Apple Silicon, fetch local adblock filter lists, and run the headless smoke suite.
next_path: /docs/spaces-and-slats/
next_title: Spaces & Slats
---

## Requirements

- macOS 13.0 or later on Apple Silicon (`arm64`)
- Rust toolchain supporting edition 2024 and `resolver = "3"`
- Xcode Command Line Tools (`codesign`, `ditto`)
- Optional: a local [Deadbolt](https://github.com/anomalyco/deadbolt) daemon for autofill and passkeys

## Build Slat.app

`scripts/build-app-bundle.sh` builds `slat-app` and `Slat Engine.app` (fetching or linking the pinned CEF 158 framework from `slat-chromium` or `CEF_PATH`), packages `Slat.app` with `AppIcon.icns` and `Info.plist`, and ad-hoc signs both bundles inside-out:

```sh
git clone https://github.com/xchrisbailey/slat
cd slat
scripts/build-app-bundle.sh
```

For an optimized release bundle and full engine rebuild:

```sh
SLAT_BUILD_PROFILE=release SLAT_REBUILD_ENGINE=1 scripts/build-app-bundle.sh
```

The resulting app bundle lands at `target/debug/Slat.app` (or `target/release/Slat.app`).

> [!NOTE]
> `CEF_PATH` can be set to override the pinned `slat-chromium` release tarball when testing custom local Chromium/CEF builds.

## Fetch Local Filter Lists

Slat never performs unsolicited background filter downloads on startup. Populate your local filter directory once (and refresh whenever you choose):

```sh
scripts/fetch-filters.sh
```

This downloads EasyList, EasyPrivacy, Peter Lowe's server list, and uBlock Origin filter lists into `~/Library/Application Support/slat/filters/` (overridable via `SLAT_FILTER_DIR`), then removes any stale `filters.dat` snapshot so Slat reloads the updated rules. Inside Slat, run `:update-filters` in the Omnibar to reload local lists immediately.

## On-Disk Locations

| Path | Purpose |
| --- | --- |
| `~/.config/slat/config.toml` | User configuration, theme/font presets, and keybinding overrides |
| `~/Library/Application Support/slat/slat.db` | SQLite WAL database storing Spaces, Slats, FTS5 history, bookmarks, downloads, and per-site prefs |
| `~/Library/Application Support/slat/filters/` | Local `adblock-rust` `.txt` rule lists and optional precompiled `filters.dat` snapshot |

## Run Verification & Headless Smoke Suite

The full workspace verification gate runs formatting, Clippy, unit and `tear-pbt` property tests, and the headless Rune UI smoke harness:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p slat-app -- --smoke
```

`slat-app --smoke` drives the real `SlatApp` through `rune::Runtime` using `MockEngineHost`, `MockDeadboltBackend`, and an in-memory SQLite store — asserting zero Rune layout overflow warnings across all layouts and overlays.
