# Folia Rune

<div align="center">
<img src="assets/icon.png" width="128" alt="Folia Rune icon">
</div>

Folia Rune is an **unofficial native Rust + Rune port** of [chthollyphile/folia-major](https://github.com/chthollyphile/folia-major). It is based on [Techuouo520/Folia-rust](https://github.com/Techuouo520/Folia-rust), replacing the legacy Electron-style application shell and the old iced shell with a single native application built on the vendored Rune toolkit.

The project is licensed under **AGPL-3.0-only**. It is not affiliated with chthollyphile or with any music service.

## Status

Folia Rune is a public preview. The Windows x64 desktop application is the verified target. Linux and macOS support is not currently claimed or released; those targets need platform-specific validation before publication.

The old iced application has been removed. `crates/folia-app-rune` is the only application and the workspace default member.

## Features

- Native desktop window, tray integration, global media keys, and Windows media-session integration.
- GPU-rendered lyric visualizations ported from the Electron original, including classic, partita, still, tilt, claddagh, cadenza, nebbia, lumiere, monet, and additional in-progress visual styles.
- Cover-wall home surface, collection browsing, playlists/queues, player controls, lyric panel, command palette, and visualization settings.
- Local music library scanning, metadata, directory watching, and folder import.
- Online providers for NetEase Cloud Music, KuGou, QQ Music, Bodian, Qishui, and Spotify, subject to each service's account and membership rules.
- LX Music custom source scripts for supported Chinese services, with per-source priority and fallback.
- Multilingual interface resources carried over from Folia-rust.
- Credentials are stored through the operating-system credential store rather than plain configuration files.

Feature completeness is still being audited against folia-major; treat this repository as a port in progress rather than a drop-in replacement.

## Memory and idle behavior

The most recent preserved measurement from the Folia-rust performance program is a dev-profile Windows run after 20 minutes idle: **163.5 MB working set / 211.6 MB private memory**, with idle CPU time reduced to **0.68 seconds over 20 minutes** in that test profile. Playing and visible rendering remained a 60 fps workload at roughly one seventh of one core in that measurement.

These are historical development-profile measurements from `docs/internal/perf-worker-report.md`, not a release-build guarantee. They are included to document the port's performance direction: no Chromium or Node.js runtime is shipped, and rendering is suspended when the window is covered or idle.

## Build

Requirements:

- Rust **1.99.1**, pinned by `rust-toolchain.toml`
- Windows: MSVC build tools
- enough disk and memory for a large Rust/wgpu dependency graph

```powershell
git clone https://github.com/pity-zxcv/folia-rune.git
cd folia-rune
cargo build --release
```

`cargo build --release` and `cargo run --release` build the only application because `crates/folia-app-rune` is the workspace default member. The executable is `target/release/folia-rune.exe` on Windows.

Runtime neural/acoustic analysis assets are not committed as large binaries. Use the pinned fetch helper before packaging or copy a prepared runtime tree:

```powershell
python .github/fetch_runtime.py --target x86_64-pc-windows-msvc --output target/runtime-assets --cache-dir target/runtime-downloads
```

The release workflow places the downloaded `models`, `acoustics`, and `analysis` directories under `assets/` beside the executable.

## Importing from the Electron app

Folia Rune includes a command-line importer for an existing Electron profile (settings, local library, playlists and related state). Close the Electron app first, then run:

```powershell
folia-rune.exe --import-electron-profile "%APPDATA%\Folia"
# optional, repeatable: map an Electron folder-access root name to its current path
folia-rune.exe --import-electron-profile "%APPDATA%\Folia" --electron-root "Music=D:\Music"
```

The importer only reads the Electron profile; it never modifies it. It prints a report of what was imported and what was skipped, without printing secret values. Songs that cannot be matched yet are kept as pending and matched after the next library scan. See [`docs/cutover/IMPORTER.md`](docs/cutover/IMPORTER.md) for the full mapping and limitations. Signing in to online providers again may still be required.

Folia Rune keeps the Folia-rust data-directory names (`Folia-rust` and `Folia-rust-dev`) for continuity with the Rust predecessor; see `docs/release/PRODUCT.md`.

## Repository layout

- `crates/folia-app-rune` — the application executable and host integration
- `crates/folia-*-rune` — native Rune UI, shell, scene, and visualizer crates
- `crates/folia-player`, `folia-library`, `folia-media`, `folia-omni`, `folia-lyrics`, and related crates — shared non-UI playback, library, provider, and lyrics services
- `vendor/rune` — the pinned, vendored Rune toolkit and its patched dependency graph; see `vendor/rune/VENDORED.md`
- `assets` — icons, shaders, provider assets, licenses, and runtime-asset manifests
- `docs/release` — product, release, and public-audit documentation

## Contributing

See `CONTRIBUTING.md`. Internal multi-agent migration notes and unfinished parity audits are not contributor-facing documentation; the public API and architecture are still settling.

## License and attribution

Folia Rune is distributed under [AGPL-3.0-only](LICENSE). Because the original folia-major is AGPL-licensed and this project derives from its design, animation algorithms, shaders, text, and assets, recipients of binaries must also be able to obtain the corresponding complete source code.

See [NOTICE](NOTICE) for third-party components. Platform logos in `assets/platforms/` are trademarks of their respective owners, are not covered by AGPL, and are used only to identify the corresponding services. `assets/nebbia/nebbia-strokes.bin.gz` is distributed under the Arphic Public License as described in `assets/nebbia/NOTICE.txt`; `assets/nebbia/nebbiaRaindrop.png` is MIT-licensed as described beside it.

---

## 日本語

Folia Rune は [chthollyphile/folia-major](https://github.com/chthollyphile/folia-major) の非公式なネイティブ移植です。Rust と vendored Rune toolkit で構成され、[Techuouo520/Folia-rust](https://github.com/Techuouo520/Folia-rust) を基盤としています。ライセンスは **AGPL-3.0-only** です。

現在は公開プレビューで、検証済みターゲットは Windows x64 のみです。ローカル音楽ライブラリ、オンライン provider、歌詞ビジュアライズ、カバーウォール、コマンドパレットなどを備えていますが、folia-major との完全な互換性は作業中です。

ビルドは Rust 1.99.1 で `cargo build --release` を実行してください。生成物は Windows では `target/release/folia-rune.exe` です。Electron 版のデータは `folia-rune.exe --import-electron-profile "%APPDATA%\Folia"` で取り込めます（Electron 版は終了しておいてください。元のプロファイルは変更しません）。詳しくは `docs/cutover/IMPORTER.md` を参照してください。オンラインサービスには再ログインが必要な場合があります。
