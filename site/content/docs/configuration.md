---
title: Configuration
order: 5
chapter: "05"
summary: Complete reference for ~/.config/slat/config.toml including theme, bundled fonts, layout spacing, search engine, Widevine CDM, and keymap overrides.
prev_path: /docs/privacy-and-deadbolt/
prev_title: Privacy & Deadbolt
next_path: /docs/architecture/
next_title: Architecture
---

## File Location

Slat loads configuration from `~/.config/slat/config.toml` (falling back to compiled defaults if missing). Changes made in **Settings** (<kbd>Cmd+,</kbd>) save atomically via a temp file + rename.

## Top-Level Options

| Key | Type / Values | Default | Description |
| --- | --- | --- | --- |
| `theme` | `"system"` \| `"light"` \| `"dark"` | `"system"` | OKLCH UI appearance mode |
| `ui_font` | `"open_mono"` \| `"katagami"` \| `"geist"` \| `"geist_mono"` \| `"paper_mono"` | `"open_mono"` | Bundled SIL OFL 1.1 typeface family |
| `font_size` | `"small"` \| `"regular"` \| `"large"` | `"regular"` | Global UI scale (`0.90` / `1.00` / `1.12`) |
| `accent_color` | `"blue"` \| `"indigo"` \| `"emerald"` \| `"amber"` \| `"rose"` \| `"graphite"` | `"blue"` | OKLCH chrome accent token |
| `window_padding` | `"none"` \| `"subtle"` \| `"cozy"` | `"none"` | Outer canvas padding (`0` / `6` / `12` pt) |
| `slat_gap` | `"tight"` \| `"default"` \| `"wide"` | `"default"` | Gap between Slats (`4` / `6` / `12` pt) |
| `corner_radius` | `"sharp"` \| `"rounded"` \| `"soft"` | `"rounded"` | Slat frame corner radius (`0` / `6` / `12` pt) |
| `search_engine_url` | string with `{query}` | `"https://duckduckgo.com/?q={query}"` | Omnibar search query template |
| `default_new_slat_url` | string URL | `"https://duckduckgo.com"` | Initial URL for newly created Slats |
| `auto_update_filters` | bool | `false` | Opt-in flag for automatic filter refreshes |
| `auto_check_updates` | bool | `true` | Check GitHub Releases for Slat updates in the background |
| `widevine_cdm_path` | optional path string | unset | Optional path to a user-supplied Widevine CDM directory |

## Example `config.toml`

```toml
theme                = "dark"
ui_font              = "katagami"
font_size            = "regular"
accent_color         = "amber"
window_padding       = "subtle"
slat_gap             = "default"
corner_radius        = "rounded"
search_engine_url    = "https://kagi.com/search?q={query}"
default_new_slat_url = "about:blank"
auto_update_filters  = false
auto_check_updates   = true

[keybindings.bare]
"s" = "toggle_shield"

[keybindings.cmd]
"cmd+shift+r" = "reload"
```

## Keybinding Overrides

Override bindings under `[keybindings.bare]` (Normal-mode single keys) or `[keybindings.cmd]` (`cmd+<key>` or `cmd+shift+<key>`), mapping each key to an action ID:

- **Navigation**: `open_omnibar`, `open_omnibar_cmd`, `open_omnibar_new_slat`, `go_back`, `go_forward`, `reload`, `scroll_down`, `scroll_up`, `scroll_left`, `scroll_right`, `scroll_half_down`, `scroll_half_up`, `scroll_bottom`, `open_find`, `toggle_downloads`, `toggle_bookmark`, `open_bookmarks`, `open_history`, `zoom_in`, `zoom_out`, `zoom_reset`
- **Spaces & Slats**: `focus_prev_slat`, `focus_next_slat`, `move_slat_left`, `move_slat_right`, `toggle_layout_mode`, `toggle_overview`, `toggle_overview_cmd`, `cycle_width_preset`, `new_slat`, `close_slat`, `close_slat_cmd`, `reopen_closed_slat`, `reopen_closed_slat_cmd`, `open_space_switcher`
- **Modes & Privacy**: `enter_hint_mode`, `enter_hint_mode_new_slat`, `enter_pass_through`, `open_deadbolt_picker`, `toggle_shield`, `toggle_devtools`, `toggle_settings`, `toggle_help`

### Validation Rules

When rebinding via **Settings → Keybindings**, Slat enforces:

1. `Option` / `Option+Shift` chords are rejected (reserved for Spaceman WM).
2. `Ctrl` chords are rejected (reserved for half-page scrolling).
3. `Cmd+Q`, `Cmd+Esc`, `Esc`, and `Tab` are reserved and cannot be reassigned.
4. Assigning a key already held by another action cleanly steals the binding and surfaces the displaced action's label.
