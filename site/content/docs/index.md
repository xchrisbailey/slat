---
title: Documentation
order: 0
summary: Guides, spatial layout rules, keybindings, privacy hardening, Deadbolt autofill, TOML configuration, and architecture notes for Slat.
---

Welcome to the **Slat** handbook. Slat is a keyboard-first macOS daily-driver browser built in Rust (edition 2024) with [Rune](https://github.com/anomalyco/rune) for native GPU chrome and a minimal macOS CEF 158 off-screen rendering (OSR) sidecar.

## Core Terminology

| Term | Meaning |
| --- | --- |
| **Space** | A named workspace holding an ordered list of Slats, a layout mode (`Strip` or `Tile`), a horizontal scroll offset, and a focused Slat. Uses either the shared profile or an isolated cookie container. |
| **Slat** | An individual open web page inside a Space, rendered spatially rather than hidden in a tab bar, with a width preset (`50%`, `75%`, `100%`), per-site zoom and shield state, and zero-copy `NativeSurface` backing. |
| **Strip** | Default niri-style horizontal scrolling workspace layout where Slats sit side-by-side and off-screen Slats past a `±1` preload margin are culled (`was_hidden(1)`). |
| **Tile mode** | Adaptive non-overlapping grid capped at 4 simultaneous visible Slats (`1`, `1×2`, `1+2`, `2×2`, or a sliding 4-Slat window for `5+`). |
| **Overview mode** | Zoomed-out floating grid overlay (`z` / `Cmd+Shift+O` / `:overview`) displaying all open Slats in the active Space with zero-copy scaled previews and prefix-free home-row jump hints. |
| **Hint mode** | Keyboard link/control activation (`f` / `F`) rendering prefix-free home-row badges in native Rune over CEF isolated-world geometry. |
| **Vault** | The local **Deadbolt** password manager daemon reached over `daemon.sock`. Unlocking uses Touch ID or Deadbolt's own window — Slat never collects the vault passphrase. |

Use the chapter cards below or the search bar in the sidebar to jump directly to a topic.
