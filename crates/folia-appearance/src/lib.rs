//! Pure appearance configuration codec.
//!
//! This is the native counterpart of upstream `src/utils/appearanceCodec.ts` and the leaf helpers it
//! imports. Values intentionally remain JSON-shaped: upstream's contract is a dynamic settings bundle,
//! including mod-contributed `visualizerTunings` and Folium parameter scopes.

mod codec;
mod helpers;
mod jsjson;
mod random_visualizer_controller;
mod tunings;

pub use codec::{AppearanceCodecError, compress_config, compress_theme, decompress_config, decompress_theme};
pub use helpers::{
    CardPosition, CardViewport, LyricRenderQuality, builtin_visualizer_modes, card_position_bounds, clamp_card_point,
    normalize_card_position, normalize_lumiere_tuning, normalize_lyric_render_override, normalize_lyric_render_quality,
    normalize_random_visualizer_modes, pick_random_visualizer_mode_with, relative_card_position, resolve_card_point,
    resolve_lyric_antialias, resolve_lyric_pixel_ratio, resolve_lyric_render_quality,
};
pub use jsjson::stringify_js_json;
pub use random_visualizer_controller::{RandomVisualizerModeController, random_visualizer_mode_write_options};
pub use tunings::{VISUALIZER_TUNING_ADAPTERS, collect_visualizer_tunings};
