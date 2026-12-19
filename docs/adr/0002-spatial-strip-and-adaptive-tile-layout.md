# ADR 0002: Spatial Strip and Adaptive Tile Layout

- **Status:** Accepted
- **Date:** 2026-12-19

## Context

Traditional browsers compress open pages into a narrow horizontal or vertical tab strip where only one page is visible at a time and spatial relationships are lost.

## Decision

1. **Spaces**: Pages (**Slats**) live inside named **Spaces** that share a single Chromium profile/cookie store.
2. **Strip mode**: Default niri-style horizontal Strip where each Slat takes a width preset (`50%`, `75%`, or `100%` of viewport width) separated by a fixed gap. Focus changes smoothly animate `strip_scroll_x` to frame the focused Slat; 2-finger trackpad horizontal scroll pans the Strip without interfering with Spaceman WM's 3-finger swipes.
3. **Adaptive Tile mode**: Toggling Tile mode (`t`) arranges Slats into a non-overlapping viewport grid capped at 4 simultaneous Slats:
   - `1`: full viewport
   - `2`: `1×2` side-by-side
   - `3`: `1+2` (primary left pane + 2 stacked right panes)
   - `4`: `2×2` grid
   - `5+`: sliding 4-Slat window tracking the focused Slat, with a pagination indicator (`"2–5 of 7"`).
4. **Residency culling**: Only visible Slats and a `± 1` Strip preload margin stay awake in CEF; off-screen Slats are marked hidden (`was_hidden(1)`).

## Consequences

- All layout math lives in pure, deterministic functions inside `slat-core::layout` verified by `tear-pbt` property tests (zero overlap, viewport containment, bounded visible window).
- Memory and GPU overhead stay bounded regardless of how many Slats are open across Spaces.
