---
title: Spaces & Slats
order: 2
chapter: "02"
summary: Organize work across named Spaces with optional cookie isolation, niri-style horizontal Strip scrolling, adaptive Tile grids, zoomed-out Space Overview, and persistent Library tools.
prev_path: /docs/getting-started/
prev_title: Getting Started
next_path: /docs/keybindings/
next_title: Keybindings
---

## Spaces

A **Space** holds an ordered list of Slats, its own layout mode (`Strip` or `Tile`), a horizontal `strip_scroll_x` offset, a `tile_window_start` index, and a focused Slat.

Switch Spaces with <kbd>Cmd+1</kbd>–<kbd>9</kbd>, open the Space & Slat switcher with <kbd>Cmd+K</kbd>, or manage Spaces in the panel opened by `:spaces`.

### Shared Profile vs. Isolated Cookie Containers

By default, Spaces use the `Shared` container so logins persist cleanly across workspaces. When you need separate cookies or sessions (for example, keeping a work account isolated from personal browsing), assign a named container:

```text
:space container work
:space container shared
```

Container IDs are normalized to lowercase `[a-z0-9_-]` (up to 48 characters) and persisted in SQLite (`spaces.container_id`). Isolated Spaces display a badge in the Space rail.

## Slats

A **Slat** represents a single web page rendered spatially in the workspace:

- **Adjacent opening**: New Slats opened from Hint mode (`F`) or links insert directly to the right of the focused Slat.
- **Width presets**: Cycle between `50%`, `75%` (default), and `100%` of the viewport width with <kbd>r</kbd>.
- **Reorder**: Move focus with <kbd>[</kbd> / <kbd>]</kbd> and reorder the focused Slat left or right with <kbd>{</kbd> / <kbd>}</kbd>.
- **Reopen buffer**: Closing a Slat (<kbd>x</kbd> or <kbd>Cmd+W</kbd>) pushes its URL, title, width preset, and zoom level onto a 25-entry LIFO ring buffer (`CLOSED_SLAT_CAP = 25`). Reopen it with <kbd>X</kbd> or <kbd>Cmd+Shift+T</kbd>.

## Strip Mode

**Strip** is the default layout mode, modeled after niri's scrolling workspace rail:

- Slats sit side-by-side separated by your configured `slat_gap` (`4`, `6`, or `12` pt).
- Moving focus smoothly computes `strip_scroll_x` via `ensure_focused_visible` so the active Slat fits inside `[scroll_x, scroll_x + viewport_w]`.
- Horizontal 2-finger trackpad scrolling pans the Strip directly; 3-finger swipes pass straight through for Spaceman WM.
- **Residency culling**: Only visible Slats and their immediate `±1` neighbors (`preload`) stay awake in CEF. Slats outside that margin are marked hidden (`was_hidden(1)`) to bound GPU and memory usage.

## Adaptive Tile Mode

Press <kbd>t</kbd> (or run `:tile` / `:strip`) to toggle **Tile mode**. Tile mode arranges Slats into a non-overlapping grid capped at 4 simultaneous visible panes:

| Open Slats | Layout | Notes |
| --- | --- | --- |
| `1` | Full viewport | Single Slat fills the canvas |
| `2` | `1×2` | Two equal side-by-side halves |
| `3` | `1+2` | Full-height primary left pane + 2 stacked right panes |
| `4` | `2×2` | Balanced four-pane grid |
| `5+` | Sliding 4-Slat window | Window anchors on the focused Slat with a pagination pill (e.g. `2–5 of 7`) |

```mermaid
flowchart LR
  S["Active Space"] --> M{"LayoutMode"}
  M -->|Strip| ST["Horizontal rail: 50% / 75% / 100% + ±1 preload"]
  M -->|Tile| TI{"Slat count"}
  TI -->|1| T1["Full viewport"]
  TI -->|2| T2["1x2 split"]
  TI -->|3| T3["1+2 asymmetric"]
  TI -->|4| T4["2x2 grid"]
  TI -->|5+| T5["Sliding 4-pane window"]
```

All Strip, Tile, and Overview geometry lives in pure functions inside `slat-core::layout` (`compute_strip_layout`, `compute_tile_layout`, and `compute_overview_layout`) and is verified by `tear-pbt` property tests for zero overlap, viewport containment, focused-Slat visibility, and bounded visible window size.

## Space Overview

Press <kbd>z</kbd> (Normal mode), <kbd>Cmd+Shift+O</kbd> (global, including from `WebInput` and `PassThrough`), run `:overview`, or click the grid button next to the Strip/Tile pill in the Space rail to zoom out the active Space into a floating grid of all open Slats.

- **Non-destructive**: Works from both Strip and Tile modes without changing `layout_mode`, returning to whichever mode was active on jump or dismiss.
- **Adaptive grid**: Scales columns cleanly by Slat count (`1` → `1`, `2–4` → `2`, `5–9` → `3`, `10+` → `4`), stepping down on narrow viewports and scrolling vertically once cards would shrink below `148` pt tall.
- **Live previews without waking culled pages**: Cards render zero-copy GPU-scaled `NativeSurface` previews when a frame is already latched (`surface.revision() > 0`), and clean styled fallback cards (host, title, and URL) for restored or culled Slats — preserving ADR 0002 residency guarantees.
- **Prefix-free jump hints**: Every card receives a home-row label (`sadfjklewcmpgh`) via `generate_hint_labels`. Bare letters inside Overview are strictly reserved for hint matching: matching prefixes highlight, non-matching cards dim, and completing a label immediately jumps to that Slat and reframes Strip or updates Tile pagination.
- **Keyboard & pointer controls**: Use <kbd>Backspace</kbd> to undo a hint character, Arrow keys + <kbd>Enter</kbd> to jump by grid position, click any card to jump, click a card's `×` button to close it while staying in Overview (hints regenerate automatically), or press <kbd>Esc</kbd> / <kbd>Cmd+Shift+O</kbd> / click the backdrop to dismiss without changing focus.
- **Switch Spaces live**: Press <kbd>Cmd+1</kbd>–<kbd>9</kbd> or click another Space pill in the top rail to stay in Overview and refresh the grid for the newly active Space.

## Bookmarks, History & Downloads

- **History (FTS5 frecency)**: Every committed visit is indexed in SQLite's `history_fts` virtual table and ranked in the Omnibar by `visit_count / (1.0 + age_days)`. Open the History panel with <kbd>Cmd+Y</kbd> or `:history`.
- **Bookmarks**: Toggle a bookmark for the current page with <kbd>Cmd+D</kbd> (or `:bookmark [folder]`), search with FTS5 inside the Library panel (<kbd>Cmd+Shift+B</kbd> / `:bookmarks`), and import or export standard Netscape Bookmark HTML files.
- **Downloads**: Active, completed, failed, and canceled downloads persist in SQLite (`downloads` table). Open the manager with <kbd>Cmd+Shift+J</kbd> or `:downloads` to track progress or reveal files in Finder.
- **DevTools**: Toggle DevTools with <kbd>Cmd+Shift+I</kbd> or `:devtools`. Slat opens DevTools inside an adjacent OSR Slat backed by the sidecar's local `remote_debugging_port` rather than spawning a separate Chromium window.
