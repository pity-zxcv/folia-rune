//! # folia-text-rune — lyric/karaoke text on the rune shell
//!
//! The rune-migration rendering path for Folia's centerpiece lyric UI. The
//! iced-free glyph stack (`folia-render-text`: cosmic-text shaping, swash
//! rasterization into an R8 atlas, one instanced draw) is driven as a
//! [`VisualProducer`](folia_shell_rune::compositor::VisualProducer) on the
//! shell compositor boundary — the same contract the visualizer bridge
//! (`folia-visualizer-rune`) implements, so lyrics composite into the rune UI
//! on the same wgpu device/encoder with no extra surfaces.
//!
//! ## Pieces
//!
//! - [`karaoke`]: pure CPU layout — [`karaoke::ShapedLine`] shapes a line once
//!   and evaluates per-grapheme sung progress from the production timing model
//!   ([`folia_lyrics::grapheme_timeline`], bit-identical to the Electron
//!   original's `buildLineGraphemeTimeline`). Syllable-level timing (TTML
//!   syllable subspans) and line-level progression (even division fallback)
//!   are both handled by that model.
//! - [`producer`]: [`producer::KaraokeProducer`], the state-driven compositor
//!   producer. The app implements [`producer::KaraokeState`] (lines + playback
//!   position in seconds); the producer shapes/caches lines, recolors
//!   graphemes every frame as position advances, and draws into the
//!   `El::effect` slot tagged with its mark.
//!
//! ## Stage placement (RUNE-MIGRATION.md)
//!
//! Stage 3+ content: like `folia-app-rune` this is a consumer of the Stage 1
//! shell compositor contract, not part of the shell itself. It depends only
//! on iced-free crates (`folia-core`, `folia-lyrics`, `folia-render-text`,
//! `folia-shell-rune`) and compiles without the iced host closure.
//!
//! ## Validation
//!
//! `tests/shaping.rs` covers the shaping/measurement layer against the spike
//! karaoke fixture (grapheme coverage, timing monotonicity, cluster mapping,
//! determinism). `tests/headless.rs` drives the full compositor path through
//! rune's `HeadlessStepper` on a real GPU: painted-pixel coverage in the
//! lyric region and karaoke progression (sung coverage grows with position).

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::dbg_macro,
    clippy::print_stdout,
    clippy::print_stderr
)]

pub mod karaoke;
pub mod producer;

pub use karaoke::{EXIT_TAIL, KaraokeStyle, LineTransition, ShapedLine, active_index, shape_block, spring, tween_out};
pub use producer::{KaraokeProducer, KaraokeState, MARK_KARAOKE};
