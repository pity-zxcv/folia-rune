# Changelog

All notable public-release changes are documented here. Folia Rune uses semantic versioning; the workspace version is the release version.

## [0.1.3] - 2026-12-20

First public preview release of **Folia Rune**, the unofficial native Rust + Rune port of chthollyphile/folia-major, based on Techuouo520/Folia-rust.

### Added

- Native Windows x64 desktop application using the vendored Rune toolkit as the only application shell.
- GPU-rendered lyric visualizer styles, cover-wall home, collection browsing, queue and playlist surfaces, command palette, player controls, settings, workbench, and remote-control window.
- Local music library scanning and folder import, metadata, directory watching, lyrics, and `.fia` lyric support.
- Online provider integration for NetEase Cloud Music, KuGou, QQ Music, Bodian, Qishui, and Spotify, subject to each service's account and membership rules, plus LX Music custom source support.
- Operating-system credential storage, tray integration, global media keys, Windows media-session integration, deep links, and single-instance handoff.
- Multilingual interface key coverage for English, Simplified Chinese, Traditional Chinese, Indonesian, Vietnamese, and Japanese.
- AccessKit-backed accessibility exposure, document-order keyboard focus, visible focus rings, keyboard-operable sliders, and semantic roles/names for the main reusable controls.
- Windows x64 release workflow that builds the executable, downloads pinned runtime assets, packages the zip, and attaches it to a GitHub Release.

### Changed

- Removed the legacy iced application and made `folia-app-rune` the workspace's sole/default application.
- Vendored the pinned Rune dependency graph so builds no longer depend on remote git pins.
- Synchronized locale files with upstream folia-major and added exact cross-locale keyset coverage.
- Documented product identity, public-audit results, accessibility status, and release evidence under `docs/release`.

### Known limitations

- This is a preview, not a drop-in replacement for the Electron application. The largest remaining visual/interaction gap is the upstream seam-and-wall spatial model; see `docs/internal/VISUAL-PARITY-GAP.md` and the detailed inventories under `docs/internal/migration/`.
- Linux and macOS are not claimed as supported release targets yet.
- Electron profiles are not migrated automatically; see the import notes in `README.md` and `docs/release/RELEASE-NOTES-v0.1.3.md`.
