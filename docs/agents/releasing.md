# Releasing

Bump `[workspace.package] version` in the root `Cargo.toml` in its own PR and merge it. That's the whole release.

`.github/workflows/release.yml` waits for `CI` to pass on `main`. If no `v<version>` tag exists yet, it:

1. builds `Slat.app` in release mode with the pinned slat-chromium framework (`SLAT_CEF_REQUIRE_PINNED=1`, so it never falls back to stock CEF),
2. signs everything inside-out with the Developer ID Application certificate, using the hardened runtime and `scripts/entitlements/engine.plist` for the engine and its helpers,
3. notarizes and staples `Slat.app`, then packages, signs, notarizes and staples `Slat-<version>-arm64.dmg`,
4. checks the signatures, Gatekeeper and staples, and runs the packaged `--smoke`,
5. publishes a GitHub **prerelease** `v<version>` on the CI-tested commit with auto-generated notes.

A merge that doesn't change the version does nothing. If a release run fails, re-run it or trigger `Release` manually with `workflow_dispatch` on `main`. PRs that touch the release scripts or workflow run steps 1–4 and upload the DMG as an artifact without publishing.

## Local builds

The same scripts sign ad-hoc by default (`SLAT_CODESIGN_IDENTITY` unset):

```sh
SLAT_BUILD_PROFILE=release SLAT_REBUILD_ENGINE=1 scripts/build-app-bundle.sh
scripts/package-dmg.sh   # dist/Slat-<version>-arm64.dmg, unsigned and not notarized
```

## Secrets

These are the same values Normie uses (team `5U2B7W5F39`):

| Secret | Value |
| --- | --- |
| `CSC_LINK` | base64 of the Developer ID Application `.p12` (`base64 -i cert.p12`) |
| `CSC_KEY_PASSWORD` | the `.p12` export password |
| `APPLE_API_KEY_P8` | contents of the App Store Connect API `.p8` key |
| `APPLE_API_KEY_ID` | that key's ID |
| `APPLE_API_ISSUER` | the App Store Connect issuer UUID |

The Developer ID certificate expires after five years. When it does, the import step fails with "No 'Developer ID Application' identity". Export the renewed certificate and update `CSC_LINK` and `CSC_KEY_PASSWORD`.

## Auto-updates

Packaged `Slat.app` builds include a pure-Rust GitHub Releases updater (`crates/slat-app/src/updater.rs`, `#![forbid(unsafe_code)]`) that checks `xchrisbailey/slat` releases (including prereleases) in the background when `auto_check_updates = true` (default). Users can also check or install via **Settings → General → Updates**, the top-rail update pill, or the `:update` Omnibar command.

Before swapping `Slat.app`, the updater verifies:

1. the companion `.sha256` digest matches the downloaded `.dmg`,
2. `codesign --verify --deep --strict` succeeds on the staged `Slat.app`,
3. both `Slat.app` (`dev.slat.browser`) and `Slat Engine.app` (`dev.slat.engine`) are signed with Developer ID Application for Team ID `5U2B7W5F39` with hardened runtime,
4. `spctl --assess --type execute` accepts the staged bundle, and
5. `Info.plist`'s `CFBundleShortVersionString` matches the release version.

Once verified, a detached shell helper waits for `Slat` to exit, atomically swaps the bundle via sibling rename with rollback on failure, removes the backup, and relaunches the updated `Slat.app`.