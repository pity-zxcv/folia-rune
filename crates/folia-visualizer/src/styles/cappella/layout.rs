// Bubble measurement, the viewport's visible-message selection, bubble colours and timestamps,
// ported from `cappellaBubbleMetrics.ts` and `cappellaMessageLayout.ts`.
// Measurement goes through the crate's `measure` (cosmic-text) where the original used pretext;
// wrapping is width-driven in both, so the width and the line count carry over.

use folia_core::{Line, Rgb, Theme};
use folia_visualizer_core::core::Font;

use crate::measure;

use super::intensity::Motion;
use super::messages::{Message, timed_state};
use super::reveal::{BubbleMetricsPlan, reveal_plan};
use super::senders::Side;
use super::{AVATAR_GRID_SIZE, MAX_VISIBLE_MESSAGES};

/// Line height of bubble text as a multiple of the font size: the original's fixed `1.45`.
pub const BUBBLE_LINE_HEIGHT: f32 = 1.45;
const BUBBLE_BORDER_WIDTH: f32 = 1.0;
/// The crate-wide `measure` wraps with a relative line height of 1.22; the line count is
/// recovered from the measured height through it.
const MEASURE_LINE_HEIGHT: f32 = 1.22;

/// `BubbleSize`: the explicit pixel size a bubble animates towards.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BubbleSize {
    pub width: f32,
    pub height: f32,
}

/// `measureBubbleText`: the bubble size for a text, with a space standing in for the empty text
/// and a minimum width of one font size, exactly like the original.
pub fn measure_bubble_text(
    text: &str,
    font: Font,
    font_size: f32,
    line_height_px: f32,
    max_text_width: f32,
    padding_x: f32,
    padding_y: f32,
) -> BubbleSize {
    let safe_text = if text.is_empty() { " " } else { text };
    let bounds = measure(safe_text, font_size, font, max_text_width.max(1.0));
    let line_count = (bounds.height / (font_size * MEASURE_LINE_HEIGHT)).round().max(1.0);
    let text_width = bounds.width.max(font_size);
    let text_height = line_count * line_height_px;

    BubbleSize {
        width: (text_width.min(max_text_width) + padding_x * 2.0 + BUBBLE_BORDER_WIDTH * 2.0).ceil(),
        height: (text_height + padding_y * 2.0 + BUBBLE_BORDER_WIDTH * 2.0).ceil(),
    }
}

/// `PreparedBubbleMetrics`: the timing plan plus one measured size per visible prefix length,
/// so playback only does O(1) lookups. `sizes[count]` is the bubble size with `count`
/// characters visible; the width animation samples it through the lookahead-shifted timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedBubble {
    pub plan: BubbleMetricsPlan,
    pub sizes: Vec<BubbleSize>,
}

/// `getOrBuildBubbleMetrics` without the cache (the cache key includes font and theme, both of
/// which the caller already keys its per-song layout cache on; see the style's `LayoutCache`).
pub fn prepare_bubble_metrics(
    line: &Line,
    font: Font,
    font_size: f32,
    max_text_width: f32,
    padding_x: f32,
    padding_y: f32,
) -> PreparedBubble {
    let plan = reveal_plan(line);
    let line_height_px = font_size * BUBBLE_LINE_HEIGHT;
    let mut sizes = Vec::with_capacity(plan.characters.len() + 1);
    for visible_count in 0..=plan.characters.len() {
        let prefix: String = plan.characters[..visible_count].concat();
        sizes.push(measure_bubble_text(&prefix, font, font_size, line_height_px, max_text_width, padding_x, padding_y));
    }
    PreparedBubble { plan, sizes }
}

/// The original's `mixColors` on typed channels: per-channel linear interpolation, rounded.
pub fn mix_rgb(from: Rgb, to: Rgb, amount: f32) -> Rgb {
    let amount = amount.clamp(0.0, 1.0);
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * amount).round().clamp(0.0, 255.0) as u8;
    Rgb { r: mix(from.r, to.r), g: mix(from.g, to.g), b: mix(from.b, to.b) }
}

/// `getBubbleColors` result; the alphas apply at draw time (`mixColors`' fourth argument).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BubbleColors {
    pub background: Rgb,
    pub background_alpha: f32,
    pub border: Rgb,
    pub border_alpha: f32,
    pub text: Rgb,
}

/// `getBubbleColors`: right bubbles lean on the accent, left ones drift from secondary towards
/// accent by their avatar's tone.
pub fn bubble_colors(side: Side, avatar_index: usize, theme: &Theme) -> BubbleColors {
    if side == Side::Right {
        return BubbleColors {
            background: mix_rgb(theme.accent, theme.primary, 0.18),
            background_alpha: 0.94,
            border: mix_rgb(theme.accent, theme.primary, 0.34),
            border_alpha: 0.3,
            text: theme.background,
        };
    }

    let grid = AVATAR_GRID_SIZE * AVATAR_GRID_SIZE;
    let avatar_tone = (avatar_index % grid) as f32 / (grid - 1) as f32;
    let accent_mix = 0.18 + avatar_tone * 0.62;

    BubbleColors {
        background: mix_rgb(theme.secondary, theme.accent, accent_mix),
        background_alpha: 1.0,
        border: mix_rgb(theme.secondary, theme.accent, (accent_mix + 0.18).min(1.0)),
        border_alpha: 0.26,
        text: theme.primary,
    }
}

/// `getAvatarPosition`: the cell inside the 3x3 avatar grid, as (column, row).
pub fn avatar_position(avatar_index: usize) -> (usize, usize) {
    let safe_index = avatar_index % (AVATAR_GRID_SIZE * AVATAR_GRID_SIZE);
    (safe_index % AVATAR_GRID_SIZE, safe_index / AVATAR_GRID_SIZE)
}

/// `formatTimestamp`: `m:ss`, clamped at zero, non-finite input shown as `0:00`.
pub fn format_timestamp(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "0:00".to_owned();
    }
    let total = seconds.floor().max(0.0) as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// `getEstimatedMessageHeight`: the row height used for viewport fitting,
/// including the scale overflow and the gap below each row.
fn estimate_message_height(
    message: &Message,
    text: &str,
    is_active: bool,
    motion: &Motion,
    font: Font,
    base_font_size: f32,
    max_text_width: f32,
) -> f32 {
    if let Message::Emo { .. } = message {
        let image_size = if is_active { motion.emo_active_size } else { motion.emo_inactive_size };
        let scale_overflow = if is_active && motion.active_scale > 1.0 {
            (image_size as f64 * (motion.active_scale - 1.0)).ceil() as f32
        } else {
            0.0
        };
        // image height + scale overflow + pt-12 (48px) padding + gap-3 (12px)
        return image_size + scale_overflow + 48.0 + 12.0;
    }

    let font_size = if matches!(message, Message::Title { .. }) {
        base_font_size
    } else if is_active {
        base_font_size * motion.active_font_multiplier as f32
    } else {
        base_font_size * motion.inactive_font_multiplier as f32
    };
    let (padding_x, padding_y) = if is_active {
        (motion.active_padding_x, motion.active_padding_y)
    } else {
        (motion.inactive_padding_x, motion.inactive_padding_y)
    };
    let line_height_px = font_size * BUBBLE_LINE_HEIGHT;
    let measured =
        measure_bubble_text(text, font, font_size, line_height_px, max_text_width, padding_x, padding_y).height;
    let min_height = (if is_active { motion.active_min_height } else { motion.inactive_min_height })
        .max(line_height_px + padding_y * 2.0);
    let rendered = measured.max(min_height);
    let scale_overflow = if is_active && motion.active_scale > 1.0 {
        (rendered as f64 * (motion.active_scale - 1.0)).ceil() as f32
    } else {
        0.0
    };

    // bubble height + scale overflow + gap-3 (12px)
    rendered + scale_overflow + 12.0
}

/// `getVisibleMessages`: filter by what the time has reached, then keep the newest messages
/// that fit the usable viewport height — always at least two for context, at most twenty.
pub fn visible_messages(
    messages: &[Message],
    lines: &[Line],
    visible_line_index: Option<usize>,
    viewport_height: f32,
    current_line_index: Option<usize>,
    time: f64,
    motion: &Motion,
    font: Font,
    base_font_size: f32,
    max_text_width: f32,
) -> Vec<Message> {
    let visible: Vec<&Message> = messages
        .iter()
        .filter(|message| match message {
            Message::Title { .. } => true,
            Message::Emo { activation_start, .. } => time >= *activation_start,
            Message::Lyric { line_index, .. } => Some(*line_index) <= visible_line_index,
        })
        .collect();

    // usable height: viewport minus the bottom player chrome (~160px) and the top bar (~80px)
    let usable_height = (viewport_height - 240.0).max(200.0);
    let mut accumulated = 0.0;
    let mut result: Vec<Message> = Vec::new();

    for message in visible.iter().rev() {
        let state = timed_state(message, time, current_line_index);
        let text: String = match message {
            Message::Title { text, .. } => text.clone(),
            Message::Lyric { line_index, .. } => {
                lines.get(*line_index).map_or_else(String::new, |line| line.text.clone())
            }
            Message::Emo { .. } => String::new(),
        };
        let estimate =
            estimate_message_height(message, &text, state.is_active, motion, font, base_font_size, max_text_width);

        if accumulated + estimate > usable_height && result.len() >= 2 {
            break;
        }

        accumulated += estimate;
        result.insert(0, (*message).clone());

        if result.len() >= MAX_VISIBLE_MESSAGES {
            break;
        }
    }

    result
}
