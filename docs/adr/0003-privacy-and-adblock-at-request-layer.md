# ADR 0003: Privacy Lockdown and Ad/Tracker Blocking at the Request Layer

- **Status:** Accepted
- **Date:** 2026-12-19

## Context

Bolt-on browser extensions duplicate network interception overhead, introduce extension-API attack surface, and fail to prevent Chromium's own background telemetry/service traffic on startup.

## Decision

1. **Zero Startup Network Traffic**: `slat-engine` disables 34 Chromium telemetry, ad-measurement, AI, and background service features (`DISABLED_CHROMIUM_FEATURES`, preserving `PrivateStateTokens` for Turnstile) and locks down 23 `RequestContext` preferences + third-party cookie blocking (`profile.cookie_controls_mode = 1`, `profile.block_third_party_cookies = true`).
2. **Built-in `adblock-rust` (`slat-privacy`)**: Intercept subresource requests in CEF's `on_before_resource_load` using `adblock::Engine` (`adblock = "0.12"`) loaded from local `.dat`/text filter lists, cancelling blocked requests before network dispatch, injecting `Sec-GPC: 1`, and injecting cosmetic CSS hiding rules via the isolated-world bridge.
3. **Per-site Shield Toggle**: Users can toggle shields per host (`:shield`), persisted in `site_prefs`.
4. **HTTPS-First Policy**: `HttpsFirstPolicy` upgrades `http://` main-frame navigations to `https://` (exempting `localhost`, `127.0.0.1`, `::1`, `*.localhost`, `*.test`, RFC1918/link-local IPs) and automatically records a session-scoped fallback to `http://` if TLS/connection setup fails.

## Consequences

- Ad/tracker blocking and privacy defaults work out of the box with zero extensions and zero background filter fetches unless explicitly triggered (`:update-filters` or `scripts/fetch-filters.sh`).
