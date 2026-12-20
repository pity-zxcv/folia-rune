// Cappella (群唱): lyrics as a chat conversation of alternating bubbles, deterministic per song.
// Port of the original `src/components/visualizer/cappella/`. Logic layer first; drawing follows.

pub mod assets;
pub mod draw;
mod intensity;
pub mod layout;
mod messages;
mod reveal;
mod senders;
mod tuning;
pub mod wrap;

pub use intensity::{
    Config as IntensityConfig, Motion as IntensityMotion, Sequencing as IntensitySequencing, of as intensity_of,
};
pub use layout::{
    BubbleColors, BubbleSize, PreparedBubble, avatar_position, bubble_colors, format_timestamp, measure_bubble_text,
    mix_rgb, prepare_bubble_metrics, visible_messages,
};
pub use messages::{Message, TimedState, build_messages, timed_state, visible_line_index_at};
pub use reveal::{BubbleMetricsPlan, character_count_at, reveal_plan};
pub use senders::{Sender, Side, agent_resolver};
pub use tuning::manifest;

/// `SHORT_LINE_CHAR_LIMIT`: compact characters under which a line may carry the previous sender.
pub const SHORT_LINE_CHAR_LIMIT: usize = 12;
/// `MAX_VISIBLE_MESSAGES`: the most rows the viewport stacking keeps.
pub const MAX_VISIBLE_MESSAGES: usize = 20;
/// `AVATAR_GRID_SIZE`: the cover crop grid is 3×3.
pub const AVATAR_GRID_SIZE: usize = 3;
/// `LEFT_AVATAR_INDICES`: left speakers cycle through these grid indices.
pub const LEFT_AVATAR_INDICES: [usize; 5] = [0, 3, 6, 1, 4];
/// `RIGHT_AVATAR_INDEX`: the right speaker's fixed grid index.
pub const RIGHT_AVATAR_INDEX: usize = 8;
/// `CAPPELLA_WIDTH_LOOKAHEAD_SECONDS`: the bubble starts widening this early
/// so a character never briefly drops to the next line at a critical wrap.
pub const WIDTH_LOOKAHEAD_SECONDS: f64 = 0.2;
/// `DEFAULT_CHAR_FADE_MS` / `MIN_CHAR_FADE_MS`: per-character fade-in clamp.
pub const DEFAULT_CHAR_FADE_MS: f64 = 220.0;
pub const MIN_CHAR_FADE_MS: f64 = 40.0;

/// The original's `hashString`: FNV-1a over UTF-16 code units, as JavaScript iterates them.
/// Iterating UTF-16 matters for non-BMP characters (emoji), which are surrogate pairs in JS.
pub fn hash_string(input: &str) -> u32 {
    let mut hash: u32 = 2166136261;
    for unit in input.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(16777619);
    }
    hash
}

/// JavaScript's `String(number)` for the values seeded here: integers without a decimal point,
/// the rest in shortest round-trip form, which is also Rust's `Display` for `f64`.
pub fn js_number(value: f64) -> String {
    if value == value.trunc() && value.is_finite() { format!("{}", value as i64) } else { format!("{}", value) }
}

/// The original's `seededUnit(...parts)`: hash of the pipe-joined parts as a fraction of u32::MAX.
/// Parts are strings or numbers; numbers format as JavaScript would print them.
pub fn seeded_unit(parts: &[&str]) -> f64 {
    f64::from(hash_string(&parts.join("|"))) / f64::from(u32::MAX)
}

/// Convenience for the common string+number part mix.
pub fn seed_parts(parts: &[SeedPart]) -> Vec<String> {
    parts
        .iter()
        .map(|part| match part {
            SeedPart::Text(text) => text.to_string(),
            SeedPart::Number(value) => js_number(*value),
            SeedPart::Index(index) => index.to_string(),
        })
        .collect()
}

/// A part of a seed input, typed so numbers format the JavaScript way.
pub enum SeedPart<'a> {
    Text(&'a str),
    Number(f64),
    Index(usize),
}

/// `seededUnit` over typed parts.
pub fn seeded(parts: &[SeedPart<'_>]) -> f64 {
    let joined = seed_parts(parts).join("|");
    f64::from(hash_string(&joined)) / f64::from(u32::MAX)
}
