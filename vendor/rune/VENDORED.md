# Vendored Rune

This directory vendors the exact Rune revision Folia builds, so the Folia build does not depend on remote git pins.

## Source

- `https://github.com/pity-zxcv/rune` commit `50c9bf8a060a6b6d925dea7e2e6ba120e05acac3`
- That commit is `https://github.com/anomalyco/rune` commit `afd6ec07e892747bbc90e80b55fab338f8ec15ee` plus one commit: `win32: minimize via a single direct ShowWindow(SW_MINIMIZE)`.
- Rune itself is MIT-licensed; the upstream license is `LICENSE` in this directory.

## Included

Only the crates in Folia's resolved dependency graph are included:

- `crates/`: `rune`, `rune-core`, `rune-edit`, `rune-gpu`, `rune-image`, `rune-justify`, `rune-media`, `rune-motion`, `rune-paint`, `rune-present`, `rune-preview`, `rune-spell`, `rune-staging`, `rune-taffy`, `rune-text`, `rune-transfer`, and `procwatch`
- `vendor/`: Rune's patched upstream dependencies `wgpu-hal`, `naga`, `winit`, `sctk-adwaita`, `parley_engine`, `accesskit_windows`, `accesskit_atspi_common`, `accesskit_unix`, `accesskit_macos`, and the path dependency `tiny-skia-path` (package name `rune-tiny-skia-path`)
- the corresponding upstream `.patch` files in `vendor/`, which document how those dependency copies differ from their published crates
- a reduced root `Cargo.toml` that preserves the workspace dependency, package, and lint inheritance used by the included crates while narrowing membership to those crates

The `vendor/` subtree must remain beside `crates/` because Rune crates refer to some of these dependencies by relative path.

## Removed

The import omits material not needed to build Folia:

- `.git`, CI configuration, examples, upstream repository documentation, benchmarks, demos, research notes, scripts, themes, the docs site, and unrelated upstream tooling (including the vendored naga `.cargo` xtask alias); small package README/CHANGELOG metadata and winit's compile-time `include_str!` changelog files are retained
- upstream crates outside Folia's dependency graph, including `rune-cli`, `rune-embed`, `rune-fx`, `rune-headless`, `rune-highlights`, `rune-i18n`, `rune-kit`, `rune-knobs`, `rune-light`, `rune-mac`, `rune-mermaid`, `rune-notify`, `rune-perf`, `rune-perf-monitor`, `rune-psychoscript`, `rune-ref`, and `rune-register`
- test-only sources and fixtures: `*_tests.rs`, `tests.rs`, `tests/` directories, and `*.test.mjs`
- generated, example, test, and benchmark Cargo targets were removed from the copied crate manifests

Runtime/build assets such as fonts, shaders, platform bridge code, and codec support files were retained.

## Licenses

The license files present in the pinned upstream vendored copies were retained. The AccessKit crate copies referred to `LICENSE-APACHE` and `LICENSE-MIT` files that the upstream Rune vendor import had not carried into those crate directories; those two files were restored from `https://github.com/AccessKit/accesskit` into each `accesskit_*` directory. `THIRD_PARTY_NOTICES.md` retains the upstream Chromium cursor-bitmap attribution relevant to this subset. License declarations are also recorded in each crate manifest:

- Rune crates: MIT
- `wgpu-hal`, `naga`, and AccessKit crates: MIT or Apache-2.0
- `parley_engine`: Apache-2.0 or MIT
- `winit`: Apache-2.0
- `sctk-adwaita`: MIT
- `tiny-skia-path`: BSD-3-Clause

## Local Folia patch

`crates/rune/src/window/host/draw/frame.rs` carries the small Windows transition-frame patch described in `docs/migration/RUNE-MIGRATION.md` and `docs/migration/FINAL-COMPARISON.md`.

Upstream Rune intentionally presents a settled `CoveredDraw` frame after changes are requested while a window is covered, so that the compositor already has current pixels when the window is uncovered. Those covered presents are the residual transition frames in Folia's strict-zero occlusion measurements. The vendored patch re-evaluates the cover latch with `self.look()` immediately before such an owed frame is allowed to draw. If the window is still covered, the frame runs through the normal covered-frame path without presenting and the owed redraw is cancelled; if the window has become visible, the latch clears and the frame draws normally.

This chooses literal zero covered presents over upstream's freshness optimization. The accepted trade-off is that Windows can briefly show the last presented, potentially stale frame for the normal uncover detection/redraw interval instead of showing pixels refreshed while the window was covered.

No other Folia-side changes to Rune were made.

## Maintenance

Do not run a blanket `cargo update` when touching this vendor tree. Treat it as a fork pinned at the commits above: apply deliberate patches, then re-lock only as needed and verify that resolved package versions otherwise remain unchanged.
