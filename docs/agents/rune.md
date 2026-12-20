# Rune Conventions

Slat pins `anomalyco/rune` to revision `521264d37095fc50112d955e08dfcfebd3f56433`.

## UI and Theme

- Use OKLCH color tokens (`rune::oklch` / `rune::oklcha`) supporting `System | Light | Dark` modes with minimal chrome.
- Bundle OpenMono (`v1.002`), Katagami (`v2.0`), Geist / Geist Mono (`v1.10.0`), and Paper Mono (`v1.000`) (all SIL OFL 1.1) in `crates/slat-app/assets/fonts/`, defaulting `AppSpec::families` to `("OpenMono", "OpenMono")` and switching at runtime via `Tx::set_font_families`.
- Keep every view free of Rune layout overflow warnings; the headless smoke suite (`--smoke`) asserts zero overflow warnings across all layouts and overlays.
- Render web pages zero-copy via `El::native_surface` backed by `rune::NativeSurface` fed from `slat-ipc`'s `MachSurfacePipe`.
- Render Hint mode badges, Omnibar, Space rail, Find bar, Downloads toast, and Deadbolt picker/banner natively in Rune rather than injecting UI into web pages.

## Threading and Live Updates

- Never block the Rune UI thread with subprocess spawning, socket I/O, SQLite writes, or Deadbolt daemon calls.
- Push background `EngineMsg` and `VaultStatus` updates onto the Rune UI thread via `AppHandle::update`.
- Ensure all `Option`/`Option+Shift` chords and 3-finger trackpad swipes pass through untouched for Spaceman WM.

## Headless Smoke Testing

- Drive the production `SlatApp` through `rune::Runtime` (`app.headless_runtime(size, env)`) backed by `MockEngineHost`, `MockDeadboltBackend`, and a temporary SQLite store.
- Run with `cargo run -p slat-app -- --smoke`.
