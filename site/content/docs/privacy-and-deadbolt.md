---
title: Privacy & Deadbolt
order: 4
chapter: "04"
summary: Zero startup telemetry, built-in adblock-rust filtering, HTTPS-First policy, slat-chromium 158 patch layers, and direct Deadbolt daemon autofill.
prev_path: /docs/keybindings/
prev_title: Keybindings
next_path: /docs/configuration/
next_title: Configuration
---

## Zero Startup Network Traffic

`slat-privacy::chromium_policy` configures Chromium 158 before the engine loads any page so Slat emits no unsolicited telemetry, AI, or Google service requests on startup:

- **34 disabled features** (`DISABLED_CHROMIUM_FEATURES`) passed via `--disable-features=...`, covering MediaRouter/Cast, SafeBrowsing real-time lookups, Autofill server sync, BrowsingTopics/Fledge/AdInterestGroupAPI/ConversionMeasurement, SharedStorageAPI, WebPayments, Translate, OptimizationHints, OnDeviceModelService, FencedFrames, FedCM delegation, and Chromium's built-in AI APIs (`AIPromptAPI`, `AISummarizationAPI`, `AIWriterAPI`, `AIRewriterAPI`, `AIProofreadingAPI`).
- **`PrivateStateTokens` stays enabled** intentionally so Cloudflare Turnstile verification continues working.
- **23 locked `RequestContext` preferences** (`LOCK_CHROME_SERVICE_PREFS`), including `signin.allowed = false`, `credentials_enable_service = false`, `autofill.enabled = false`, `dns_prefetching.enabled = false`, `net.network_prediction_options = 2`, and `webrtc.ip_handling_policy = "disable_non_proxied_udp"`.
- **Third-party cookies blocked** (`profile.cookie_controls_mode = 1`, `profile.block_third_party_cookies = true`).
- **Global Privacy Control header** (`Sec-GPC: 1`) injected at the request layer.

## Built-In `adblock-rust` Filtering

Subresource requests are evaluated inside CEF's `on_before_resource_load` using `adblock::Engine` (`adblock = "0.12"`, `#![forbid(unsafe_code)]`) loaded from local `.txt` filter lists or a precompiled `filters.dat` snapshot:

- Blocked requests are canceled before network dispatch — zero browser extension runtime overhead.
- Cosmetic CSS hiding rules inject through CEF's isolated-world bridge.
- Toggle shields per host at any time with `:shield` (persisted in SQLite `site_prefs`).
- Refresh lists explicitly via `scripts/fetch-filters.sh` and `:update-filters`.

## Tracking Cleanup & Referrer Hardening

`slat-privacy::tracking` cleans outgoing requests while preserving functional parameters and URL fragments:

- Strips `utm_*` parameters plus 22 exact tracking click IDs: `fbclid`, `gclid`, `dclid`, `gbraid`, `wbraid`, `msclkid`, `mc_cid`, `mc_eid`, `igshid`, `igsh`, `si`, `yclid`, `_hsenc`, `_hsmi`, `mkt_tok`, `vero_id`, `oly_enc_id`, `oly_anon_id`, `rb_clickid`, `s_cid`, `twclid`, and `wickedid`.
- Enforces strict-origin cross-origin referrers (`https://host/` origin only) and clears referrers completely on `https://` → `http://` downgrades.

## HTTPS-First Policy

`slat-privacy::HttpsFirstPolicy` upgrades `http://` main-frame navigations to `https://` automatically while exempting local development hosts and private IP ranges:

- **Exempt hosts & ranges**: `localhost`, `*.localhost`, `*.test`, `127.0.0.1`, `::1`, RFC1918 IPv4 (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), IPv4 link-local (`169.254.0.0/16`), IPv6 link-local (`fe80::/10`), and IPv6 ULA (`fc00::/7`).
- **Session fallback**: If an upgraded `https://` navigation fails before committing (`on_load_error`), Slat records a session-scoped exception for that host and retries the original `http://` URL.

## `slat-chromium` Patchset Overlay

Alongside runtime hardening, the companion repository [`xchrisbailey/slat-chromium`](https://github.com/xchrisbailey/slat-chromium) maintains four ordered patch layers on Chromium `158.0.8127.108` / CEF `158.0.7` (ABI-compatible with `cef = "=158.1.0"`):

1. `patches/00-ungoogled/`: compile-time removal and domain substitution of Google telemetry/update/field-trial endpoints.
2. `patches/10-helium-privacy/`: per-`(eTLD+1, session)` Canvas/WebGL/Audio farbling and surface reduction (preserving `PrivateStateTokens`).
3. `patches/20-slat-osr/`: deterministic OSR `IOSurface` frame pacing, resize-generation tagging, and framework slimming.
4. `patches/30-slat-features/`: per-Space isolated container hooks and opt-in runtime Widevine CDM readiness (without redistributing proprietary CDM binaries).

## Direct Deadbolt Daemon Autofill & Passkeys

`slat-deadbolt` (`#![forbid(unsafe_code)]`) talks directly to the local **Deadbolt** daemon over `daemon.sock` using `deadbolt-client` and `deadbolt-proto` (with same-user peer verification):

- **Live status stream**: A background Tokio worker holds `Command::Watch { app: false }` and pushes `VaultStatus` updates to Rune via `AppHandle::update`.
- **No vault passphrase in Slat**: When locked, Slat calls `Command::UnlockBiometric` (Touch ID) or `Command::AppActivate` to open Deadbolt's own unlock window.
- **Authoritative origin checks**: `slat-engine` reads the frame origin directly from CEF `frame.url()`, never trusting page JavaScript. `slat-deadbolt` enforces eligible origins (`https://`, plus `http://` on local dev hosts only).
- **Zeroized secrets**: Filled passwords and values are wrapped in `zeroize::Zeroizing` and never touch SQLite or browser storage.
- **Save prompt & Passkeys**: Submitting a login triggers `Command::SiteCheck` to offer a native Rune save banner, and WebAuthn passkey requests relay cleanly to Deadbolt via `passkey_hook.js` / `passkey_relay.js`.

> [!IMPORTANT]
> Open the Deadbolt autofill picker anytime with <kbd>Cmd+Shift+P</kbd>. Slat's `--smoke` suite exercises the full unlock, fill, save-banner, and passkey UX deterministically using `MockDeadboltBackend`.
