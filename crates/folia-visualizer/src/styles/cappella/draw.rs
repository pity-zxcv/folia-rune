// The frame renderer: rows of chat bubbles with avatars,逐字 revealing text, emo reactions,
// timestamps and the glow sweep — the canvas counterpart of the original's DOM tree.
// Animation is derived from the playback clock wherever the original derived it from the wall
// clock, so seeking backwards replays exactly what the listener passed.
//
// Documented simplifications of this first renderer:
// - popLayout reflow is continuous through the marginTop spring, but discrete row position
//   FLIP tweens are still approximated by immediate target layout;
// - the active→passed size change snaps instead of the width/height tween;
// - the box shadow and glow sweep are layered-alpha approximations of the CSS originals.

use std::collections::HashMap;

use folia_visualizer_core::core::border::Radius;
use folia_visualizer_core::canvas::{Frame, Image, Path, Stroke, Text};
use folia_visualizer_core::core::image::Handle;
use folia_visualizer_core::core::{Color, Point, Radians, Rectangle, Size, Vector};

use crate::anim::{Ease, SpringState, tween};
use crate::{Scene, color};

use super::layout::{
    BubbleSize, PreparedBubble, bubble_colors, format_timestamp, measure_bubble_text, prepare_bubble_metrics,
    visible_messages,
};
use super::messages::{Message, build_messages, current_line_index_at, timed_state, visible_line_index_at};
use super::senders::Side;
use super::wrap::wrap_text;
use super::{assets, intensity_of};

/// Padding above the message column: the original's responsive `pt-12 sm:pt-16 lg:pt-20`.
fn top_padding(width: f32) -> f32 {
    if width >= 1024.0 {
        80.0
    } else if width >= 640.0 {
        64.0
    } else {
        48.0
    }
}

const AVATAR_SIZE: f32 = 40.0;
const AVATAR_GAP: f32 = 12.0;
const ROW_GAP: f32 = 12.0;
/// Emo rows carry the original's `pt-12` before the image.
const EMO_TOP_PADDING: f32 = 48.0;
const BUBBLE_RADIUS: f32 = 24.0;
const BUBBLE_CORNER_SMALL: f32 = 6.0;
/// The size animation of the bubble: 0.2s easeOut in the original.
const SIZE_TWEEN_SECONDS: f64 = 0.2;

/// Per-widget cappella state: decoded packs, the built conversation and exit bookkeeping.
#[derive(Default)]
pub struct Cache {
    emo_pack: Option<Vec<Handle>>,
    avatar_pack: Option<Vec<Handle>>,
    custom_emo_key: Option<u64>,
    custom_emo_pack: Option<Vec<Handle>>,
    custom_avatar_key: Option<u64>,
    custom_avatar_pack: Option<Vec<Handle>>,
    messages_key: u64,
    messages: Vec<Message>,
    /// Active-size bubble metrics per line index, built once per line.
    prepared: HashMap<usize, PreparedBubble>,
    /// Message index → (its last laid-out row frozen in place, when it left the visible set).
    exiting: HashMap<usize, (RowLayout, f64)>,
    visible_before: Vec<usize>,
    /// Last frame's laid-out visible rows. popLayout freezes an exiting row where it was
    /// instead of flowing it into the space after the visible rows.
    rows_before: HashMap<usize, RowLayout>,
    last_time: f64,
    /// Circular cover crops by grid cell, invalidated when the portrait changes.
    cover_avatars: HashMap<usize, Handle>,
    cover_portrait: Option<u64>,
    /// Wrapped text layouts, keyed by (text, font size, width): the active line's逐字 placement
    /// and every inactive bubble reuse these, so steady-state frames measure nothing.
    wraps: HashMap<(u64, u32, u32), std::sync::Arc<super::wrap::WrappedText>>,
    springs: HashMap<usize, RowSprings>,
    spring_ms: Option<f64>,
}

#[derive(Clone, Copy)]
struct RowSprings {
    scale: SpringState,
    opacity: SpringState,
    /// The inner row's `marginTop` scale-overflow compensation. It participates in the
    /// document layout, so unlike scale/opacity it must be advanced before row positions.
    margin_top: SpringState,
}

impl RowSprings {
    fn neutral() -> Self {
        Self { scale: SpringState::new(1.0), opacity: SpringState::new(1.0), margin_top: SpringState::new(0.0) }
    }
}

/// `wrap_text` memoized: the key is the text hashed with its layout parameters.
fn wrap_cached(
    cache: &mut Cache,
    text: &str,
    font: folia_visualizer_core::core::Font,
    font_size: f32,
    max_width: f32,
) -> std::sync::Arc<super::wrap::WrappedText> {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hash);
    font.hash(&mut hash);
    let text_key = hash.finish();
    let key = (text_key, font_size.to_bits(), max_width.to_bits());
    if let Some(wrapped) = cache.wraps.get(&key) {
        return wrapped.clone();
    }
    let wrapped = std::sync::Arc::new(wrap_text(text, font, font_size, max_width));
    if cache.wraps.len() > 256 {
        cache.wraps.clear();
    }
    cache.wraps.insert(key, wrapped.clone());
    wrapped
}

fn hash_messages_key(scene: &Scene<'_>, pool_len: usize) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    scene.title.hash(&mut hash);
    scene.lyrics.lines.len().hash(&mut hash);
    for line in scene.lyrics.lines.iter().take(64) {
        line.start.to_bits().hash(&mut hash);
        line.end.to_bits().hash(&mut hash);
        line.text.hash(&mut hash);
    }
    scene.tuning.fingerprint().hash(&mut hash);
    pool_len.hash(&mut hash);
    hash.finish()
}

/// The bubble size continuously tweened between the steps of the sizes table: at each step
/// boundary the size eases out over 0.2s, as the original's width/height animation does.
fn animated_size(prepared: &PreparedBubble, time: f64) -> BubbleSize {
    let times = &prepared.plan.bubble_target_times;
    if times.is_empty() {
        return prepared.sizes[prepared.sizes.len() - 1];
    }
    let count = times.partition_point(|reveal| *reveal <= time).min(prepared.sizes.len() - 1);
    if count == 0 {
        return prepared.sizes[0];
    }
    let target = prepared.sizes[count];
    let step_time = times[count - 1];
    let elapsed = time - step_time;
    if elapsed >= SIZE_TWEEN_SECONDS || elapsed < 0.0 {
        return target;
    }
    let previous = prepared.sizes[count - 1];
    BubbleSize {
        width: tween(f64::from(previous.width), f64::from(target.width), elapsed, SIZE_TWEEN_SECONDS, Ease::OUT) as f32,
        height: tween(f64::from(previous.height), f64::from(target.height), elapsed, SIZE_TWEEN_SECONDS, Ease::OUT)
            as f32,
    }
}

/// The bubble outline: `rounded-3xl` except the bottom corner on the avatar's side,
/// which is `rounded-br-md`/`rounded-bl-md`.
fn bubble_path(origin: Point, size: Size, small_left: bool) -> Path {
    let radius = Radius::new(BUBBLE_RADIUS);
    let radius =
        if small_left { radius.bottom_left(BUBBLE_CORNER_SMALL) } else { radius.bottom_right(BUBBLE_CORNER_SMALL) };
    Path::rounded_rectangle(origin, size, radius)
}

pub fn draw(scene: &Scene<'_>, cache: &mut Cache, frame: &mut Frame, size: Size) {
    draw_with_custom(scene, cache, frame, size, None);
}

/// Draw cappella with host-supplied custom packs. This function is the exact host integration
/// point: the shell owns file picking/persistence and passes decoded-file bytes in upload order;
/// the visualizer owns decoding, masking, selection and fallback to the built-in packs.
pub fn draw_with_custom(
    scene: &Scene<'_>,
    cache: &mut Cache,
    frame: &mut Frame,
    size: Size,
    custom: Option<&assets::CustomPacks>,
) {
    let now_ms = crate::clock::wall_ms();
    let spring_dt = cache.spring_ms.map_or(1.0 / 60.0, |last| ((now_ms - last) / 1000.0).max(0.0).min(2.0));
    cache.spring_ms = Some(now_ms);
    let config = intensity_of(scene.theme.intensity);
    let motion = config.motion;
    let manifest = super::tuning::manifest();
    let show_emo = scene.tuning.flag(manifest, "showEmoMessages");
    let avatar_source = scene.tuning.choice(manifest, "avatarSource").to_owned();
    let time = scene.time;
    let lines = &scene.lyrics.lines;

    if cache.emo_pack.is_none() {
        cache.emo_pack = Some(assets::decode_emo_pack());
    }
    if cache.avatar_pack.is_none() {
        cache.avatar_pack = Some(assets::decode_avatar_pack());
    }
    let custom_emo = custom
        .filter(|packs| !packs.emo_images.is_empty())
        .map(|packs| {
            let key = assets::pack_fingerprint(&packs.emo_images);
            if cache.custom_emo_key != Some(key) {
                cache.custom_emo_pack = Some(assets::decode_custom_emo(&packs.emo_images));
                cache.custom_emo_key = Some(key);
            }
            cache.custom_emo_pack.clone().unwrap_or_default()
        })
        .unwrap_or_default();
    let custom_avatars = custom
        .filter(|packs| !packs.avatar_images.is_empty())
        .map(|packs| {
            let key = assets::pack_fingerprint(&packs.avatar_images);
            if cache.custom_avatar_key != Some(key) {
                cache.custom_avatar_pack = Some(assets::decode_custom_avatars(&packs.avatar_images));
                cache.custom_avatar_key = Some(key);
            }
            cache.custom_avatar_pack.clone().unwrap_or_default()
        })
        .unwrap_or_default();
    let use_custom_emo = scene.tuning.choice(manifest, "emojiPackSource") == "custom" && !custom_emo.is_empty();
    let use_custom_avatars = avatar_source == "custom" && !custom_avatars.is_empty();
    let pool_len = if use_custom_emo { custom_emo.len() } else { cache.emo_pack.as_deref().map_or(0, <[Handle]>::len) };

    // Conversation rebuild when the song or tuning changes.
    let key = hash_messages_key(scene, pool_len);
    if cache.messages_key != key {
        cache.messages_key = key;
        cache.messages = build_messages(lines, &scene.title, &config, show_emo, pool_len, scene.preview);
        cache.prepared.clear();
        cache.exiting.clear();
        cache.visible_before.clear();
        cache.rows_before.clear();
        cache.wraps.clear();
        cache.springs.clear();
    }

    // Layout constants from the original's viewport math.
    let base_font_size = (18.0 * scene.font_scale).clamp(15.0, 26.0);
    let max_panel_width = (size.width - 32.0).max(1.0).min(896.0);
    let ratio = if size.width >= 640.0 { 0.68 } else { 0.78 };
    let max_text_width = (max_panel_width * ratio - 56.0).floor().max(96.0);
    let panel_x = (size.width - max_panel_width) / 2.0;
    let font = scene.typography.font(folia_visualizer_core::core::Font::DEFAULT);

    let visible_line = visible_line_index_at(lines, time);
    let current_line = current_line_index_at(lines, time);

    let visible = visible_messages(
        &cache.messages,
        lines,
        visible_line,
        size.height,
        current_line,
        time,
        &motion,
        font,
        base_font_size,
        max_text_width,
    );
    // Message identity is the index into the stable per-song conversation.
    let visible_indices: Vec<usize> =
        visible.iter().filter_map(|message| cache.messages.iter().position(|m| m == message)).collect();

    // Seeking backwards rewinds the tape: no exit animations or interrupted spring
    // velocities survive it.
    if time + 0.25 < cache.last_time {
        cache.exiting.clear();
        cache.rows_before.clear();
        cache.springs.clear();
    }
    cache.exiting.retain(|index, (_, started)| {
        !visible_indices.contains(index) && time - *started < motion.row_exit_duration + 0.05
    });
    // Prepare metrics for active lyric lines on demand.
    for message in &visible {
        if let Message::Lyric { line_index, .. } = message {
            if timed_state(message, time, current_line).is_active && !cache.prepared.contains_key(line_index) {
                if let Some(line) = lines.get(*line_index) {
                    let font_size = base_font_size * motion.active_font_multiplier as f32;
                    let prepared = prepare_bubble_metrics(
                        line,
                        font,
                        font_size,
                        max_text_width,
                        motion.active_padding_x,
                        motion.active_padding_y,
                    );
                    cache.prepared.insert(*line_index, prepared);
                }
            }
        }
    }

    // Preheat the next line's bubble metrics inside the original's lead window
    // (CAPPELLA_PREHEAT_WINDOW: minLead 0.18, maxLead 1.1).
    if let Some(next) = (0..lines.len()).find(|&index| lines[index].start > time) {
        let lead = lines[next].start - time;
        if (0.18..=1.1).contains(&lead) && !cache.prepared.contains_key(&next) {
            let font_size = base_font_size * motion.active_font_multiplier as f32;
            let prepared = prepare_bubble_metrics(
                &lines[next],
                font,
                font_size,
                max_text_width,
                motion.active_padding_x,
                motion.active_padding_y,
            );
            cache.prepared.insert(next, prepared);
        }
    }

    // The original caps its metrics cache at 32 lines; drop preparations far behind the playhead.
    if cache.prepared.len() > 32 {
        let current = current_line.unwrap_or(0);
        cache.prepared.retain(|index, _| *index + 32 > current);
    }

    // Rows visible last frame but gone now freeze at their last position for the exit animation.
    let leaving: Vec<usize> = cache
        .visible_before
        .iter()
        .copied()
        .filter(|index| !visible_indices.contains(index) && !cache.exiting.contains_key(index))
        .collect();
    // The previous frame's rows are no longer available, so a leaving row is re-laid-out at the
    // position it would have now; the reflow simplification means this is close to where it was.
    // Advance marginTop before measuring row positions. In the original this margin is on
    // the inner flex item rather than being a visual-only transform: its intermediate spring
    // values change the row margin-box height and therefore every following row layout.
    for (&index, message) in visible_indices.iter().zip(visible.iter()) {
        let target = margin_target(cache, message, time, current_line, &motion);
        let [stiffness, damping, mass] = motion.avatar_spring;
        cache.springs.entry(index).or_insert_with(RowSprings::neutral).margin_top.advance(
            f64::from(target),
            spring_dt,
            stiffness,
            damping,
            mass,
        );
    }

    let mut y = top_padding(size.width);
    let mut rows: Vec<RowLayout> = Vec::new();
    for (&index, message) in visible_indices.iter().zip(visible.iter()) {
        let row = layout_row(
            scene,
            cache,
            message,
            index,
            time,
            current_line,
            &motion,
            base_font_size,
            max_text_width,
            panel_x,
            max_panel_width,
            font,
            y,
            None,
        );
        y += row.stride;
        rows.push(row);
    }
    for index in leaving {
        // popLayout removes the row from flow immediately but keeps drawing it at its last
        // layout position. Only a row first observed as missing falls back to the flow end.
        if let Some(row) = cache.rows_before.get(&index).cloned() {
            cache.exiting.insert(index, (row, time));
        } else if let Some(message) = cache.messages.get(index) {
            let row = layout_row(
                scene,
                cache,
                message,
                index,
                time,
                current_line,
                &motion,
                base_font_size,
                max_text_width,
                panel_x,
                max_panel_width,
                font,
                y,
                None,
            );
            cache.exiting.insert(index, (row, time));
        }
    }
    cache.rows_before = rows.iter().map(|row| (row.index, row.clone())).collect();
    cache.visible_before = visible_indices.clone();
    cache.last_time = time;
    // Exiting rows draw frozen at their last layout spot.
    let frozen: Vec<RowLayout> = cache
        .exiting
        .iter()
        .map(|(index, (row, started))| {
            let mut row = row.clone();
            row.index = *index;
            row.exit_started = Some(*started);
            row
        })
        .collect();
    rows.extend(frozen);

    // Handles are Arc-cheap to clone; cloning the packs once per frame keeps the row loop
    // free of borrow conflicts with the cover-avatar cache.
    // Pre-warm the wrap cache for every row about to draw, so the draw pass itself reads only.
    for row in &rows {
        let (padding_x, _) = if row.is_active {
            (motion.active_padding_x, motion.active_padding_y)
        } else {
            (motion.inactive_padding_x, motion.inactive_padding_y)
        };
        let max_width = (row.rect.width - padding_x * 2.0 - 2.0).max(1.0);
        let text: Option<String> = match row.kind {
            RowKind::Title => cache.messages.get(row.index).and_then(|message| match message {
                Message::Title { text, .. } => Some(text.clone()),
                _ => None,
            }),
            RowKind::Lyric => row.line_index.and_then(|index| lines.get(index)).map(|line| line.text.clone()),
            RowKind::Emo => None,
        };
        if let Some(text) = text {
            if !text.is_empty() {
                wrap_cached(cache, &text, font, row.font_size, max_width);
            }
        }
    }
    let avatar_pack = if use_custom_avatars { custom_avatars } else { cache.avatar_pack.clone().unwrap_or_default() };
    let emo_pack = if use_custom_emo { custom_emo } else { cache.emo_pack.clone().unwrap_or_default() };
    for row in &rows {
        draw_row(scene, cache, row, frame, time, &motion, &avatar_source, &avatar_pack, &emo_pack, spring_dt);
    }
}

/// One row's geometry before drawing.
#[derive(Clone)]
struct RowLayout {
    index: usize,
    kind: RowKind,
    /// Content box (bubble or emo image), unscaled.
    rect: Rectangle,
    avatar_center: Point,
    side: Side,
    avatar_index: usize,
    line_index: Option<usize>,
    emo_index: usize,
    stride: f32,
    is_active: bool,
    is_passed: bool,
    enter_time: f64,
    exit_started: Option<f64>,
    font_size: f32,
    timestamp: Option<String>,
    timestamp_ready: bool,
    /// When the timestamp first becomes visible; drives its 0.18s fade/slide entrance.
    timestamp_ready_at: Option<f64>,
}

#[derive(Clone, Copy, PartialEq)]
enum RowKind {
    Title,
    Lyric,
    Emo,
}

/// Target marginTop compensation for the bottom-origin active scale, before the spring.
/// The original computes it from the final full-text height (or emo size), with a 40px floor,
/// so it does not churn once per revealed character.
fn margin_target(
    cache: &Cache,
    message: &Message,
    time: f64,
    current_line: Option<usize>,
    motion: &super::IntensityMotion,
) -> f32 {
    let state = timed_state(message, time, current_line);
    if !state.is_active || motion.active_scale <= 1.0 {
        return 0.0;
    }
    let basis = match message {
        Message::Emo { .. } => motion.emo_active_size,
        Message::Lyric { line_index, .. } => cache
            .prepared
            .get(line_index)
            .and_then(|prepared| prepared.sizes.last())
            .map_or(motion.active_min_height, |size| size.height),
        Message::Title { .. } => motion.active_min_height,
    }
    .max(40.0);
    (basis as f64 * (motion.active_scale - 1.0)).ceil() as f32
}

#[allow(clippy::too_many_arguments)]
fn layout_row(
    scene: &Scene<'_>,
    cache: &Cache,
    message: &Message,
    index: usize,
    time: f64,
    current_line: Option<usize>,
    motion: &super::IntensityMotion,
    base_font_size: f32,
    max_text_width: f32,
    panel_x: f32,
    panel_width: f32,
    font: folia_visualizer_core::core::Font,
    y: f32,
    exit_started: Option<f64>,
) -> RowLayout {
    let lines = &scene.lyrics.lines;
    let state = timed_state(message, time, current_line);
    let (side, avatar_index) = match message {
        Message::Title { avatar_index, .. } => (Side::Right, *avatar_index),
        Message::Lyric { sender, .. } | Message::Emo { sender, .. } => (sender.side, sender.avatar_index),
    };

    let (kind, font_size) = match message {
        Message::Title { .. } => (RowKind::Title, base_font_size),
        Message::Lyric { .. } if state.is_active => {
            (RowKind::Lyric, base_font_size * motion.active_font_multiplier as f32)
        }
        Message::Lyric { .. } => (RowKind::Lyric, base_font_size * motion.inactive_font_multiplier as f32),
        Message::Emo { .. } => (RowKind::Emo, base_font_size),
    };

    let (content_width, content_height) = match message {
        Message::Emo { activation_start, activation_end, .. } => {
            // Upstream tweens the emo box between the inactive and active sizes over
            // `emoSizeTransitionDuration` easeOut when the activation state flips; the flips
            // are exactly the activation boundaries, so the tween is stateless.
            let target = if state.is_active { motion.emo_active_size } else { motion.emo_inactive_size };
            let (previous, flip_time) = if state.is_active {
                (motion.emo_inactive_size, *activation_start)
            } else if time >= *activation_end {
                (motion.emo_active_size, *activation_end)
            } else {
                (motion.emo_inactive_size, f64::NEG_INFINITY)
            };
            let progress = ((time - flip_time).max(0.0) / motion.emo_size_transition_duration.max(1.0e-3)).min(1.0);
            let image = (previous as f64 + (target - previous) as f64 * Ease::OUT.at(progress)) as f32;
            (image, image)
        }
        Message::Lyric { line_index, .. } if state.is_active => cache
            .prepared
            .get(line_index)
            .map(|prepared| animated_size(prepared, time))
            .map(|size| (size.width, size.height))
            .unwrap_or((96.0, 44.0)),
        Message::Lyric { line_index, .. } => {
            let text = lines.get(*line_index).map(|line| line.text.as_str()).unwrap_or("");
            let size = measure_bubble_text(
                text,
                font,
                font_size,
                font_size * super::layout::BUBBLE_LINE_HEIGHT,
                max_text_width,
                motion.inactive_padding_x,
                motion.inactive_padding_y,
            );
            (size.width, size.height)
        }
        Message::Title { text, .. } => {
            let size = measure_bubble_text(
                text,
                font,
                font_size,
                font_size * super::layout::BUBBLE_LINE_HEIGHT,
                max_text_width,
                motion.inactive_padding_x,
                motion.inactive_padding_y,
            );
            (size.width, size.height)
        }
    };

    // The bottom-origin scale overflow is marginTop in the original: a persistent spring,
    // not a direct function of playback time. Its intermediate value changes this row's
    // margin-box height and every following row position.
    let scale_overflow = cache.springs.get(&index).map_or(0.0, |springs| springs.margin_top.value() as f32);

    // Horizontal placement: rows are full-width flex rows; content and avatar align to their side.
    let row_span = content_width + AVATAR_SIZE + AVATAR_GAP;
    let left_x = if side == Side::Left { panel_x } else { panel_x + (panel_width - row_span).max(0.0) };
    let (avatar_x, bubble_x) = if side == Side::Left {
        (left_x, left_x + AVATAR_SIZE + AVATAR_GAP)
    } else {
        (left_x + content_width + AVATAR_GAP, left_x)
    };

    let emo_padding = if matches!(message, Message::Emo { .. }) { EMO_TOP_PADDING } else { 0.0 };
    let stride = emo_padding + content_height + scale_overflow + ROW_GAP;
    let content_y = y + emo_padding + scale_overflow;

    let emo_index = match message {
        Message::Emo { emo_index, .. } => *emo_index,
        _ => 0,
    };
    let (enter_time, line_index, timestamp, timestamp_ready, timestamp_ready_at) = match message {
        Message::Title { .. } => (f64::NEG_INFINITY, None, None, false, None),
        Message::Lyric { line_index, .. } => {
            let line = lines.get(*line_index);
            let start = line.map_or(0.0, |line| line.start);
            let metric_ready = cache
                .prepared
                .get(line_index)
                .map_or_else(|| line.map_or(0.0, |line| line.end), |prepared| prepared.plan.timestamp_ready_time);
            let passed_at = lines.get(*line_index + 1).map_or(f64::INFINITY, |line| line.start);
            let ready_at = metric_ready.min(passed_at);
            let ready = state.is_passed || time >= metric_ready;
            (start, Some(*line_index), line.map(|line| format_timestamp(line.end)), ready, ready.then_some(ready_at))
        }
        Message::Emo { activation_start, activation_end, line_index, .. } => {
            let line = lines.get(*line_index);
            (
                *activation_start,
                Some(*line_index),
                line.map(|line| format_timestamp(line.end)),
                time >= *activation_end,
                (time >= *activation_end).then_some(*activation_end),
            )
        }
    };

    RowLayout {
        index,
        kind,
        rect: Rectangle { x: bubble_x, y: content_y, width: content_width, height: content_height },
        avatar_center: Point::new(avatar_x + AVATAR_SIZE / 2.0, content_y + content_height - AVATAR_SIZE / 2.0),
        side,
        avatar_index,
        line_index,
        emo_index,
        stride,
        is_active: state.is_active,
        is_passed: state.is_passed,
        enter_time,
        exit_started,
        font_size,
        timestamp,
        timestamp_ready,
        timestamp_ready_at,
    }
}

fn draw_row(
    scene: &Scene<'_>,
    cache: &mut Cache,
    row: &RowLayout,
    frame: &mut Frame,
    time: f64,
    motion: &super::IntensityMotion,
    avatar_source: &str,
    avatar_pack: &[Handle],
    emo_pack: &[Handle],
    spring_dt: f64,
) {
    // Enter animation: opacity, upward slide and scale-in over rowEnterDuration.
    let enter_elapsed = (time - row.enter_time).max(0.0);
    let enter_t = (enter_elapsed / motion.row_enter_duration).min(1.0);
    let enter_eased = Ease::OUT.at(enter_t);
    let mut opacity = enter_eased as f32;
    let mut dy = motion.row_enter_y as f32 * (1.0 - enter_eased as f32);
    let mut scale = (motion.row_enter_scale + (1.0 - motion.row_enter_scale) * enter_eased) as f32;

    if let Some(started) = row.exit_started {
        let exit_t = ((time - started) / motion.row_exit_duration).clamp(0.0, 1.0);
        // The original exit tween uses easeIn; the enter tween uses easeOut.
        let eased = Ease::new(0.42, 0.0, 1.0, 1.0).at(exit_t);
        opacity *= 1.0 - eased as f32;
        dy += motion.row_exit_y as f32 * eased as f32;
        scale *= (motion.row_exit_scale + (1.0 - motion.row_exit_scale) * (1.0 - eased)) as f32;
    }
    if row.exit_started.is_none() && row.kind != RowKind::Title {
        let [stiffness, damping, mass] = motion.avatar_spring;
        let (target_scale, target_opacity) = if row.is_active {
            (motion.active_scale, 1.0)
        } else if row.is_passed {
            (motion.passed_scale, motion.passed_opacity)
        } else {
            (1.0, 1.0)
        };
        let springs = cache.springs.entry(row.index).or_insert_with(RowSprings::neutral);
        scale *= springs.scale.advance(target_scale, spring_dt, stiffness, damping, mass) as f32;
        opacity *= springs.opacity.advance(target_opacity, spring_dt, stiffness, damping, mass) as f32;
    }
    if opacity <= 0.004 {
        return;
    }

    // Transform origin: the bottom corner of the whole avatar+bubble row on its own side
    // (the avatar's outer edge, not the bubble edge).
    let origin_x = if row.side == Side::Right {
        row.avatar_center.x + AVATAR_SIZE / 2.0
    } else {
        row.avatar_center.x - AVATAR_SIZE / 2.0
    };
    let origin_y = row.rect.y + row.rect.height;

    frame.with_save(|frame| {
        frame.translate(Vector::new(origin_x, origin_y + dy));
        frame.scale(scale);
        frame.translate(Vector::new(-origin_x, -origin_y));

        draw_avatar(scene, cache, row, frame, time, avatar_source, avatar_pack, opacity);

        match row.kind {
            RowKind::Emo => {
                draw_emo(row, frame, time, motion, emo_pack, opacity);
                draw_timestamp(scene, row, frame, time, opacity, 2.0);
            }
            _ => draw_bubble(scene, cache, row, frame, time, motion, opacity),
        }
    });
}

fn draw_avatar(
    scene: &Scene<'_>,
    cache: &mut Cache,
    row: &RowLayout,
    frame: &mut Frame,
    time: f64,
    source: &str,
    avatar_pack: &[Handle],
    opacity: f32,
) {
    let size = AVATAR_SIZE;
    let top_left = Point::new(row.avatar_center.x - size / 2.0, row.avatar_center.y - size / 2.0);
    let rect = Rectangle { x: top_left.x, y: top_left.y, width: size, height: size };

    let mut handle: Option<Handle> = None;
    if source == "cover" {
        if let Some(portrait) = scene.portrait.clone() {
            let portrait_key = {
                use std::hash::{Hash, Hasher};
                let mut hash = std::collections::hash_map::DefaultHasher::new();
                portrait.id().hash(&mut hash);
                hash.finish()
            };
            if cache.cover_portrait != Some(portrait_key) {
                cache.cover_avatars.clear();
                cache.cover_portrait = Some(portrait_key);
            }
            let cell = assets::cover_crop_index(row.avatar_index, row.side);
            handle = cache.cover_avatars.get(&cell).cloned().or_else(|| {
                let cropped = assets::cover_avatar(&portrait, cell, super::AVATAR_GRID_SIZE)?;
                cache.cover_avatars.insert(cell, cropped.clone());
                Some(cropped)
            });
        }
    }
    // Any image source other than 'color' falls back to the builtin pack when its own
    // image is unavailable (notably cover-selected songs without cover art).
    if handle.is_none() && source != "color" {
        if !avatar_pack.is_empty() {
            let pick = assets::pick_builtin_avatar(avatar_pack.len(), row.avatar_index, row.side, scene.seed);
            handle = avatar_pack.get(pick).cloned();
        }
    }

    // The avatar has its own 0.2s easeOut fade nested inside the row fade.
    let avatar_t = ((time - row.enter_time).max(0.0) / 0.2).min(1.0);
    let avatar_opacity = opacity * Ease::OUT.at(avatar_t) as f32;
    if let Some(handle) = handle {
        frame.draw_image(rect, Image::new(handle).opacity(avatar_opacity));
    } else {
        // 'color' (and any missing image): the original's diagonal gradient, here a blended disc.
        let circle = Path::circle(row.avatar_center, size / 2.0);
        frame.fill(&circle, color(scene.theme.primary.mix(scene.theme.accent, 0.5), avatar_opacity));
    }
    let ring = Path::circle(row.avatar_center, size / 2.0 - 0.5);
    frame.stroke(
        &ring,
        Stroke::default().with_width(1.0).with_color(Color::from_rgba(1.0, 1.0, 1.0, 0.24 * avatar_opacity)),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_bubble(
    scene: &Scene<'_>,
    cache: &Cache,
    row: &RowLayout,
    frame: &mut Frame,
    time: f64,
    motion: &super::IntensityMotion,
    opacity: f32,
) {
    let colors = bubble_colors(row.side, row.avatar_index, scene.theme);
    let path = bubble_path(row.rect.position(), row.rect.size(), row.side == Side::Left);

    // Active shadow, approximating `0 18px 48px` with two soft enlarged copies behind the bubble.
    if row.is_active {
        let shadow_base = scene.theme.background.mix(scene.theme.accent, 0.2);
        for (spread, alpha_scale) in [(13.0_f32, 0.28_f32), (6.0, 0.42)] {
            let grown = Rectangle {
                x: row.rect.x - spread,
                y: row.rect.y - spread * 0.3 + 10.0,
                width: row.rect.width + spread * 2.0,
                height: row.rect.height + spread,
            };
            let shadow = bubble_path(grown.position(), grown.size(), row.side == Side::Left);
            frame.fill(&shadow, color(shadow_base, motion.active_shadow_alpha as f32 * alpha_scale * opacity));
        }
    }

    frame.fill(&path, color(colors.background, colors.background_alpha * opacity));
    frame.stroke(
        &path,
        Stroke::default().with_width(1.0).with_color(color(colors.border, colors.border_alpha * opacity)),
    );

    // The glow sweep across active bubbles: translucent strips panning left, seamlessly looping.
    if row.is_active && motion.glow_opacity > 0.0 {
        let alpha = if row.side == Side::Right { motion.glow_right_alpha } else { motion.glow_left_alpha };
        let phase = ((time % motion.glow_duration) / motion.glow_duration) as f32;
        let travel = row.rect.width * 1.5;
        let band_width = row.rect.width * 0.4;
        frame.with_clip(row.rect, |frame| {
            for copy in 0..2 {
                let center = row.rect.x - band_width + (phase + copy as f32 * 0.5) * (travel + band_width * 2.0);
                for strip in 0..7 {
                    let offset = strip as f32 - 3.0;
                    let falloff = 1.0 - offset.abs() / 3.5;
                    let strip_alpha =
                        (alpha * f64::from(falloff) * motion.glow_opacity * f64::from(opacity) * 0.4) as f32;
                    if strip_alpha <= 0.002 {
                        continue;
                    }
                    let width = band_width / 4.0;
                    let x = center + offset * width;
                    frame.fill_rectangle(
                        Point::new(x, row.rect.y - 2.0),
                        Size::new(width, row.rect.height + 4.0),
                        Color::from_rgba(1.0, 1.0, 1.0, strip_alpha),
                    );
                }
            }
        });
    }

    draw_bubble_text(scene, cache, row, frame, time, motion, color(colors.text, opacity));

    draw_timestamp(scene, row, frame, time, opacity, -4.0);
}

/// The timestamp beside a bubble or emo, including its own 0.18s easeOut fade and 4px rise.
/// `bottom_offset` is the original CSS `bottom` in pixels, negative meaning above the row bottom.
fn draw_timestamp(scene: &Scene<'_>, row: &RowLayout, frame: &mut Frame, time: f64, opacity: f32, bottom: f64) {
    if !row.timestamp_ready {
        return;
    }
    let Some(stamp) = &row.timestamp else {
        return;
    };
    let since = row.timestamp_ready_at.unwrap_or(time);
    let progress = ((time - since).max(0.0) / 0.18).min(1.0);
    let eased = Ease::OUT.at(progress) as f32;
    let rise = 4.0 * (1.0 - eased);
    let font = folia_visualizer_core::core::Font::DEFAULT;
    let measured = crate::measure(stamp, 11.0, font, f32::INFINITY);
    let x = if row.side == Side::Right { row.rect.x - 8.0 - measured.width } else { row.rect.x + row.rect.width + 8.0 };
    frame.fill_text(Text {
        content: stamp.clone(),
        position: Point::new(x, row.rect.y + row.rect.height + bottom as f32 + rise),
        color: color(scene.theme.secondary, 0.62 * eased * opacity),
        size: 11.0.into(),
        font,
        align_x: folia_visualizer_core::core::text::Alignment::Left,
        align_y: folia_visualizer_core::core::alignment::Vertical::Bottom,
        ..Text::default()
    });
}

fn draw_bubble_text(
    scene: &Scene<'_>,
    cache: &Cache,
    row: &RowLayout,
    frame: &mut Frame,
    time: f64,
    motion: &super::IntensityMotion,
    text_color: Color,
) {
    let lines = &scene.lyrics.lines;
    let font = scene.typography.font(folia_visualizer_core::core::Font::DEFAULT);
    let line_height = row.font_size * super::layout::BUBBLE_LINE_HEIGHT;
    let (padding_x, padding_y) = if row.is_active {
        (motion.active_padding_x, motion.active_padding_y)
    } else {
        (motion.inactive_padding_x, motion.inactive_padding_y)
    };
    let text_x = row.rect.x + padding_x + 1.0;
    let text_y = row.rect.y + padding_y + 1.0;
    let max_width = (row.rect.width - padding_x * 2.0 - 2.0).max(1.0);

    // Active lyrics reveal grapheme by grapheme with per-grapheme fade-in.
    if row.kind == RowKind::Lyric && row.is_active {
        if let Some(line_index) = row.line_index {
            if let (Some(prepared), Some(line)) = (cache.prepared.get(&line_index), lines.get(line_index)) {
                let visible = super::character_count_at(&prepared.plan.reveal_times, time);
                let key = {
                    use std::hash::{Hash, Hasher};
                    let mut hash = std::collections::hash_map::DefaultHasher::new();
                    line.text.hash(&mut hash);
                    font.hash(&mut hash);
                    (hash.finish(), row.font_size.to_bits(), max_width.to_bits())
                };
                let wrapped = match cache.wraps.get(&key) {
                    Some(wrapped) => wrapped.clone(),
                    None => std::sync::Arc::new(wrap_text(&line.text, font, row.font_size, max_width)),
                };
                for (grapheme_index, placed) in wrapped.graphemes.iter().enumerate() {
                    if grapheme_index >= visible {
                        break;
                    }
                    let reveal = prepared.plan.reveal_times.get(grapheme_index).copied().unwrap_or(0.0);
                    let fade = prepared.plan.fade_durations.get(grapheme_index).copied().unwrap_or(0.22);
                    // The CSS keyframe runs `ease-out` over the fade duration, not linearly.
                    let alpha = Ease::OUT.at(((time - reveal) / fade.max(0.001)).clamp(0.0, 1.0)) as f32;
                    if alpha <= 0.01 {
                        continue;
                    }
                    let mut fading = text_color;
                    fading.a *= alpha;
                    frame.fill_text(Text {
                        content: placed.grapheme.clone(),
                        position: Point::new(text_x + placed.x, text_y + placed.line as f32 * line_height),
                        color: fading,
                        size: row.font_size.into(),
                        font,
                        align_x: folia_visualizer_core::core::text::Alignment::Left,
                        align_y: folia_visualizer_core::core::alignment::Vertical::Top,
                        ..Text::default()
                    });
                }
                return;
            }
        }
    }

    let text = match row.kind {
        RowKind::Title => cache
            .messages
            .get(row.index)
            .and_then(|message| match message {
                Message::Title { text, .. } => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_default(),
        RowKind::Lyric => {
            row.line_index.and_then(|index| lines.get(index)).map(|line| line.text.clone()).unwrap_or_default()
        }
        RowKind::Emo => String::new(),
    };
    if text.is_empty() {
        return;
    }
    let key = {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut hash);
        font.hash(&mut hash);
        (hash.finish(), row.font_size.to_bits(), max_width.to_bits())
    };
    let wrapped = cache
        .wraps
        .get(&key)
        .cloned()
        .unwrap_or_else(|| std::sync::Arc::new(wrap_text(&text, font, row.font_size, max_width)));
    for (index, content) in wrapped.lines.iter().enumerate() {
        frame.fill_text(Text {
            content: content.clone(),
            position: Point::new(text_x, text_y + index as f32 * line_height),
            color: text_color,
            size: row.font_size.into(),
            font,
            align_x: folia_visualizer_core::core::text::Alignment::Left,
            align_y: folia_visualizer_core::core::alignment::Vertical::Top,
            ..Text::default()
        });
    }
}

fn draw_emo(
    row: &RowLayout,
    frame: &mut Frame,
    time: f64,
    motion: &super::IntensityMotion,
    emo_pack: &[Handle],
    opacity: f32,
) {
    let Some(handle) = emo_pack.get(row.emo_index % emo_pack.len().max(1)) else {
        return;
    };
    // Wiggle: ±1.6 degrees over 1.9s — a sine is indistinguishable from the eased keyframes
    // at this amplitude.
    let angle = (time / 1.9 * std::f64::consts::TAU).sin() as f32 * 1.6_f32.to_radians();
    let centre = Point::new(row.rect.x + row.rect.width / 2.0, row.rect.y + row.rect.height / 2.0);
    // The image itself also runs the enter tween (opacity plus emoEnterScale) inside the row's
    // own enter tween, so the two opacity curves multiply as the nested DOM nodes did.
    let enter_elapsed = (time - row.enter_time).max(0.0);
    let enter_t = (enter_elapsed / motion.row_enter_duration).min(1.0);
    let enter_opacity = Ease::OUT.at(enter_t) as f32;
    let enter_scale = tween(motion.emo_enter_scale, 1.0, enter_elapsed, motion.row_enter_duration, Ease::OUT) as f32;
    // object-fit: contain inside the square emo box; the pack images are close to, but not exactly, square.
    let image_rect = match &handle {
        Handle::Rgba { width, height, .. } if *width > 0 && *height > 0 => {
            let scale = (row.rect.width / *width as f32).min(row.rect.height / *height as f32);
            let size = Size::new(*width as f32 * scale, *height as f32 * scale);
            Rectangle {
                x: row.rect.x + (row.rect.width - size.width) / 2.0,
                y: row.rect.y + (row.rect.height - size.height) / 2.0,
                width: size.width,
                height: size.height,
            }
        }
        _ => row.rect,
    };
    frame.with_save(|frame| {
        frame.translate(Vector::new(centre.x, centre.y));
        frame.rotate(Radians(angle));
        frame.scale(enter_scale);
        frame.translate(Vector::new(-centre.x, -centre.y));
        frame.draw_image(image_rect, Image::new(handle.clone()).opacity(opacity * enter_opacity));
    });
}
