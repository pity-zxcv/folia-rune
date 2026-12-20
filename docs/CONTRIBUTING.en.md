[简体中文](../CONTRIBUTING.md) | English

# Contributing guide

Thank you to everyone who contributes code, documentation, issue reports, and feedback to Folia Rune.

This is the current contribution guide for this repository. **Must** and **must not** are hard requirements; **should** and **should not** are defaults that need justification in the PR when violated; **may** is optional.

## Principles

- Folia Rune is an unofficial Rust + Rune port of [chthollyphile/folia-major](https://github.com/chthollyphile/folia-major), based on [Techuouo520/Folia-rust](https://github.com/Techuouo520/Folia-rust). Ported interfaces and animations **should** preserve the original layout, sizing, colors, durations, and easing unless the difference is intentional and documented.
- Feature additions/removals, architecture changes, and new dependencies **should** first be discussed in an Issue. Small fixes and documentation corrections may be submitted directly as PRs.
- Keep one PR to one topic. Do **not** include unrelated refactoring or formatting.

## Development environment

- The toolchain is pinned by `rust-toolchain.toml`; do **not** change it in an ordinary feature PR. Windows uses the MSVC toolchain.
- Build the workspace with `cargo build --workspace`.
- Run the application with `cargo run -p folia-app-rune`; because `crates/folia-app-rune` is the default member, plain `cargo run` also works.
- Make a release build with `cargo build --release`. On Windows the executable is `target/release/folia-rune.exe`.
- The old iced application and the separate `test/` workspace have been removed; do not restore them in build or test instructions.

## Architecture

Workspace dependencies should remain one-directional; lower layers must **not** depend on upper layers. The main layers are:

| crate | responsibility |
|---|---|
| `folia-app-rune` | program entry point, application state, host integration |
| `folia-shell-rune` | window, tray, platform shell, debug host |
| `folia-ui-rune` | Rune pages, widgets, interaction state |
| `folia-visualizer-rune` | Rune visualizer scene bridge |
| `folia-visualizer` / `folia-render` | lyric animation styles, wgpu rendering, frame scheduling |
| `folia-text-rune` / `folia-render-text` | text shaping, glyphs, lyric rendering foundations |
| `folia-player` | decoding, output, queue, volume, equalizer |
| `folia-lyrics` | lyric parsing, word timing, line breaking |
| `folia-omni` | online-provider facade and `Provider` trait |
| `folia-library` | local music, playlists, SQLite index |
| `folia-store` | settings, persistence, credentials |
| `folia-i18n` | language resources |
| `folia-core` | core data models, with no dependency on other folia crates |

- Online features **must** go through the `folia-omni` facade. Raw platform APIs and encryption algorithms belong only in the corresponding provider implementation. If omni lacks a capability, extend the trait and facade first; do **not** bypass it.
- `vendor/rune` and `vendor/librespot-core` are intentional vendored/patched dependencies. Any new fork or patch **must** have a clear reason, a pinned source, retained license text, and documentation in `NOTICE` plus the relevant vendored documentation.
- Modules interact only through public interfaces. Implement shared logic once, in the lowest crate that owns the concept.

## Code quality

Contributors and maintainers **should** weigh code quality in this order, from most to least important:

1. **Robustness**: malformed input, network failure, and missing files are handled without crashes or data loss.
2. **Readability**: accurate names and clear structure that can be understood without the author present.
3. **Maintainability**: a localized change does not drag in unrelated modules, and problems are easy to isolate.
4. **Efficiency**: no unnecessary computation, allocation, or repainting.
5. **Reusability**: one implementation of each piece of logic.
6. **Extensibility**: adding a peer feature (such as a style or provider) should not require changing existing implementations.

### Formatting and lints

- Text files **must** use LF line endings, and Rust code **must** be formatted with rustfmt.
- The workspace forbids `unsafe_code`, `unwrap_used`, `expect_used`, `panic`, `dbg_macro`, `print_stdout`, and `print_stderr`; do **not** relax those lints or use `#[allow]` to bypass them casually.
- The repository still has some historical warnings. PRs **should not** introduce new warnings. Safe localized warning cleanup is welcome, but do not mix in broad unrelated cleanup.

### Naming and structure

- Use `snake_case` for modules/files, `UpperCamelCase` for types, and `SCREAMING_SNAKE_CASE` for constants; style and provider directories keep the original IDs.
- Do **not** use vague module names such as `utils`, `helpers`, `common`, or `manager`.
- Do **not** add parameters, configuration, traits, generics, or abstraction layers for hypothetical future use; introduce a trait only when at least two implementations need it.
- Do **not** commit commented-out code, `TODO`s, or empty implementations.

### Errors, threads, and rendering

- Errors **must** be propagated or recorded; never silently discard them. Library crates generally use `thiserror`; the application layer may use `anyhow`.
- `unsafe` is limited to FFI and necessary GPU, audio, or platform interop, and every use **must** carry a one-line `// SAFETY:` explanation.
- UI and render threads must **not** perform network, disk IO, or decoding. Audio callback threads must **not** allocate memory, lock, or log.
- The frame loop **must** stop when nothing is animating. Frames must **not** rebuild pipelines or bind groups. Shaders use WGSL only.
- Use `tracing` for logs and preserve error chains.

### Interface, i18n, and persistence

- Icons come from lucide.
- Interface text **must** go through `folia-i18n`; new keys **must** be added to every supported language resource. Traditional Chinese is generated at build time and must **not** be hand-written.
- Published setting keys must **not** be renamed. Structural changes **must** increment the schema version and provide migration.
- Credentials **must** only live in the operating-system credential store and must **not** appear in settings files, logs, the UI, Issues, PRs, or screenshots.

## Comments

- Every feature and independent module (file) **must** have a comment explaining its purpose and responsibility. Add comments inside functions only where needed.
- Comments **must** be concise and explain why, not restate the code. Constants and formulas ported from the original **should** cite the original source.
- Comments **should** be in English and may be in simplified Chinese; keep one language consistent within a file.

## AI-assisted development

AI-assisted programming is allowed. Regardless of who or what generated the code, the submitter is responsible for all of it, **must** be able to explain every change, and **must** ensure it is robust.

- Personally review the complete diff and run the relevant verification before submitting.
- PRs **should** identify the major tools and models used.
- Pull requests opened directly by automation without human review will be closed.

## Commit messages

- Commit messages **must** be in English. Keep the subject within 50 characters, use the imperative mood, capitalize the first letter, and omit the final period.
- The body should identify the module, interface, data format, or algorithm changed. Empty descriptions such as `fix bug` or `update code` are forbidden.
- Commits **should** be signed.

## Pre-submission checks

Run at least:

```bash
cargo fmt --all --check
cargo check --workspace
cargo test --workspace
cargo build --release
```

- CI runs `cargo check --locked --workspace` and `cargo test --locked --workspace` on Windows for every push and PR.
- Interface changes **should** include screenshots; ported interfaces should ideally be compared with the original at the same location.
- Performance-related changes **should** include measurements from a release build.

## Issues and PRs

- Issues should state the version, operating system, reproduction steps, and expected/actual behavior. Visual-porting issues should include comparison screenshots of the original.
- PR descriptions should state the problem, the chosen approach and tradeoffs, differences from the original, verification performed and its results, and anything not verified.
- Never publish accounts, cookies, tokens, or API keys in Issues, PRs, logs, or screenshots.

## License

Folia Rune is ported from [folia-major](https://github.com/chthollyphile/folia-major) and is distributed under [AGPL-3.0-only](../LICENSE). Submitting a contribution means agreeing to license it under AGPL-3.0-only.
