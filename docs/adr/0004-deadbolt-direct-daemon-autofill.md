# ADR 0004: Direct Deadbolt Daemon Integration for Autofill

- **Status:** Accepted
- **Date:** 2026-12-19

## Context

Passwords and TOTP codes should come directly from the user's existing local **Deadbolt** vault without copying secrets into browser storage or handling the master passphrase inside the browser.

## Decision

1. **Direct IPC via `deadbolt-client` / `deadbolt-proto`**: `slat-deadbolt` (`#![forbid(unsafe_code)]`) connects directly to Deadbolt's `daemon.sock` using `deadbolt_client::Paths::default()` + `deadbolt_client::daemon` (which enforces same-user peer verification) on a background Tokio worker.
2. **Live Status Subscription**: Maintain a persistent `Command::Watch { app: false }` stream pushing `VaultStatus` changes onto Rune's UI thread via `AppHandle::update`.
3. **Never Collect Vault Passphrases in Slat**: When locked, `slat` triggers `Command::UnlockBiometric` (Touch ID) if available, or `Command::AppActivate` to surface Deadbolt's own unlock window.
4. **Authoritative Origin & Zeroize**: `slat-engine` reads frame `origin` directly from CEF `frame.url()` (never trusting page JS), `slat-deadbolt` enforces Deadbolt's origin eligibility rules (`https://`, plus `http://` only on local dev hosts), and filled secrets are wrapped in `zeroize::Zeroizing`.
5. **Non-blocking Save Prompt**: On form submission (`LoginSubmitted`), `Command::SiteCheck` determines whether a native Rune "Save login in Deadbolt?" banner should be shown.

## Consequences

- Vault credentials never touch SQLite or browser storage, and `slat-app --smoke` tests the full UX deterministically via a `MockDeadboltBackend` trait implementation.
