# Slat Domain Glossary

- **Space**: A named organizational workspace holding an ordered list of Slats, a layout mode (`Strip` or `Tile`), a horizontal Strip scroll offset, and a focused Slat. All Spaces share one Chromium profile/cookie store so logins persist seamlessly across Spaces.
- **Slat**: An individual open web page inside a Space (analogous to a browser tab, but rendered spatially in a Strip or Tile grid rather than hidden in a tab bar). Each Slat has a width preset (`50%`, `75%`, `100%`), per-site zoom and shield state, input-focus state, and zero-copy `NativeSurface` backing.
- **Strip**: Niri-style horizontal scrolling workspace layout where Slats sit side-by-side at their chosen width preset (`50%`, `75%`, `100%` of viewport width). Focusing a Slat smoothly scrolls the Strip so the focused Slat is framed inside the viewport, while off-screen Slats beyond a `± 1` preload margin are culled (`was_hidden(1)`).
- **Tile mode**: Adaptive spatial grid layout inside a Space that displays up to 4 Slats simultaneously without overlap (`1`: full, `2`: `1×2`, `3`: `1+2`, `4`: `2×2`, `5+`: sliding 4-Slat window anchored around the focused Slat with a pagination indicator).
- **Hint mode**: Keyboard-driven link/control activation (`f` to follow in the focused Slat, `F` to open in a new adjacent Slat). Renders prefix-free home-row badges (`sadfjklewcmpgh`) in native Rune over the Slat's `NativeSurface` using geometry scanned from CEF's isolated world.
- **Dual-Layer KeyRouter**: Slat's keyboard dispatch architecture:
  1. `Cmd` chords always belong to `slat` (preempting page focus and pass-through).
  2. `Option` / `Option+Shift` chords are never bound by `slat` (preserving Spaceman WM).
  3. Bare Normal-mode Vimium keys work when no page text input is focused, auto-yield (`WebInput`) when a page input gains focus (`Esc` blurs back to `Normal`), and yield completely in explicit `PassThrough` mode (`i` to enter, `Esc` / `Cmd+Esc` to exit).
- **Pass-through mode**: Explicit input mode (`i` to enter, `Esc` or `Cmd+Esc` to exit) forwarding all non-`Cmd` keystrokes directly to CEF for keyboard-heavy web apps (Gmail, Linear, Notion).
- **Vault**: The local **Deadbolt** password manager daemon accessed over `daemon.sock` (`deadbolt-client` / `deadbolt-proto`). Unlock happens via Touch ID or Deadbolt's own window — `slat` never collects the vault passphrase.
- **Filter list**: Local adblock-rust rule lists (EasyList, EasyPrivacy, Peter Lowe's list, uBlock filters) or precompiled `.dat` snapshots loaded from disk with zero startup background network traffic.
