---
title: Keybindings
order: 3
chapter: "03"
summary: Dual-Layer KeyRouter precedence, Spaceman WM compatibility, Hint mode, full shortcut tables, Omnibar :commands, and live rebinding.
prev_path: /docs/spaces-and-slats/
prev_title: Spaces & Slats
next_path: /docs/privacy-and-deadbolt/
next_title: Privacy & Deadbolt
---

## Dual-Layer KeyRouter

Slat dispatches every keystroke through `slat-core::keymap::KeyRouter` with strict, predictable precedence:

```mermaid
flowchart TD
  K["KeyStroke"] --> O{"Option without Cmd?"}
  O -->|Yes| FWD1["Forward untouched (Spaceman WM)"]
  O -->|No| C{"Cmd held?"}
  C -->|Yes| CMD["Slat Cmd layer (always preempts page)"]
  C -->|No| M{"Modal overlay open?"}
  M -->|Yes| MOD["Esc exits / ? closes Help / overlay consumes"]
  M -->|No| PT{"PassThrough mode?"}
  PT -->|Yes| PTE["Esc exits; other keys forward to CEF"]
  PT -->|No| WI{"WebInput or input focused?"}
  WI -->|Yes| WIE["Esc blurs input; other keys forward to CEF"]
  WI -->|No| N["Normal mode Vimium bindings + gg / yy chords"]
```

- **Spaceman WM safe**: `Option` and `Option+Shift` chords (without `Cmd`) and 3-finger trackpad swipes are never intercepted or rebound.
- **Auto-yield (`WebInput`)**: When a page text field gains focus, reported from CEF's isolated world, bare Vimium keys automatically forward to the page. Pressing <kbd>Esc</kbd> blurs back to `Normal`.
- **Explicit Pass-through**: Press <kbd>i</kbd> to send all non-`Cmd` keys straight to keyboard-heavy apps (Gmail, Linear, Notion). Press <kbd>Esc</kbd> or <kbd>Cmd+Esc</kbd> to exit.

## Hint Mode

Press <kbd>f</kbd> to follow a link or control in the focused Slat, or <kbd>F</kbd> to open it in a new adjacent Slat.

- Slat scans visible clickable element geometry through CEF's isolated world (`Page.createIsolatedWorld`).
- `slat-core::hints::generate_hint_labels` assigns unique, strictly **prefix-free** labels using a Kraft-optimal breadth-first trie over the home-row alphabet `sadfjklewcmpgh`.
- Badges render natively in Rune over the Slat's `NativeSurface`, never injected into the page DOM. Because labels are prefix-free, matching activates immediately on the final keystroke.
- **Space Overview** reuses the same prefix-free `sadfjklewcmpgh` hint labels to jump directly to any open Slat in the active Space, keeping bare letters strictly reserved for hint matching.

## Default Shortcuts

### Navigation & Scrolling

| Key | Action |
| --- | --- |
| <kbd>o</kbd> / <kbd>Cmd+L</kbd> | Open Omnibar (current Slat) |
| <kbd>O</kbd> | Open Omnibar (new Slat) |
| <kbd>H</kbd> / <kbd>L</kbd> | Back / Forward |
| <kbd>Cmd+R</kbd> | Reload page |
| <kbd>j</kbd> / <kbd>k</kbd> / <kbd>h</kbd> / <kbd>l</kbd> | Scroll down / up / left / right (`80` px) |
| <kbd>d</kbd> / <kbd>u</kbd> (or <kbd>Ctrl+D</kbd> / <kbd>Ctrl+U</kbd>) | Half-page down / up (`320` px) |
| <kbd>gg</kbd> / <kbd>G</kbd> | Scroll to top / bottom |
| <kbd>yy</kbd> | Copy current URL |
| <kbd>Cmd+F</kbd> | Find in page |
| <kbd>Cmd+D</kbd> | Toggle bookmark for current page |
| <kbd>Cmd+Shift+B</kbd> / <kbd>Cmd+Y</kbd> | Open Bookmarks / History manager |
| <kbd>Cmd+Shift+J</kbd> | Open Downloads manager |
| <kbd>Cmd+=</kbd> / <kbd>Cmd+-</kbd> / <kbd>Cmd+0</kbd> | Zoom in / out / reset |

### Spaces & Slats

| Key | Action |
| --- | --- |
| <kbd>[</kbd> / <kbd>]</kbd> (or <kbd>Cmd+[</kbd> / <kbd>Cmd+]</kbd>) | Focus previous / next Slat |
| <kbd>{</kbd> / <kbd>}</kbd> (or <kbd>Cmd+Shift+[</kbd> / <kbd>Cmd+Shift+]</kbd>) | Move Slat left / right |
| <kbd>t</kbd> | Toggle Strip / Tile mode |
| <kbd>z</kbd> / <kbd>Cmd+Shift+O</kbd> | Toggle Space Overview |
| <kbd>r</kbd> | Cycle Strip width preset (`50%` → `75%` → `100%`) |
| <kbd>Cmd+T</kbd> | Open new Slat |
| <kbd>x</kbd> / <kbd>Cmd+W</kbd> | Close focused Slat |
| <kbd>X</kbd> / <kbd>Cmd+Shift+T</kbd> | Reopen closed Slat |
| <kbd>Cmd+1</kbd>–<kbd>9</kbd> | Switch Space by index |
| <kbd>Cmd+K</kbd> | Space & Slat switcher |

### Modes, Privacy & Deadbolt

| Key | Action |
| --- | --- |
| <kbd>f</kbd> / <kbd>F</kbd> | Hint mode (current / new Slat) |
| <kbd>i</kbd> | Enter Pass-through mode |
| <kbd>Esc</kbd> / <kbd>Cmd+Esc</kbd> | Exit overlay / mode or blur web input |
| <kbd>Cmd+Shift+P</kbd> | Deadbolt autofill picker |
| <kbd>Cmd+Shift+I</kbd> | Toggle DevTools (adjacent Slat) |
| <kbd>Cmd+,</kbd> | Toggle Settings & Keybindings editor |
| <kbd>?</kbd> / <kbd>Cmd+?</kbd> / <kbd>Cmd+Shift+/</kbd> | Toggle keybinding cheatsheet |
| <kbd>Cmd+Q</kbd> | Quit Slat |

## Omnibar `:commands`

Open the Omnibar and prefix input with `:` to run workspace, privacy, or panel commands:

| Command | Description |
| --- | --- |
| `:space new <name>` | Create a new Space |
| `:space rename <name>` | Rename the active Space |
| `:space delete` | Delete the active Space (if more than one exists) |
| `:space container <shared\|name>` | Set the active Space's cookie container |
| `:spaces` | Open the Space management panel |
| `:tile` / `:strip` | Switch layout mode |
| `:overview` | Open Space Overview grid |
| `:shield` | Toggle adblock shield for the current host |
| `:update-filters` | Reload local filter lists from disk |
| `:theme <system\|light\|dark>` | Set the UI theme mode |
| `:downloads` | Open Downloads manager |
| `:devtools` | Toggle DevTools for the focused Slat |
| `:bookmark [folder]` | Toggle or save a bookmark for the focused page |
| `:bookmarks` / `:history` | Open Bookmarks or History manager |
| `:settings` | Open the Settings panel |
| `:update` | Check for or install Slat updates |
| `:help` | Open the keybinding cheatsheet |

## Interactive Keybindings Editor

Open **Settings → Keybindings** with <kbd>Cmd+,</kbd> to rebind any customizable shortcut interactively. Changes validate against reserved guardrails — rejecting `Option` chords (Spaceman WM), `Ctrl` chords (reserved for half-page scroll), `Cmd+Q`, `Cmd+Esc`, `Esc`, and `Tab` — report and clear conflicts automatically, and persist to `~/.config/slat/config.toml`.
