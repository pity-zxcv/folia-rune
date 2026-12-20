//! `fumeCamera.ts` + `fumeCameraStep.ts`: where the camera looks and how it flies there.
//!
//! Unlike the article layout the camera is a physics simulation — position, velocity and a
//! focus point integrated per frame — so it is a mutable state machine, not a pure function of
//! the playback clock. On seeks the caller resyncs it (snap to the current target), exactly
//! what the original does when its frame loop jumps.

use folia_lyrics::RenderHints;

use super::article::{Article, Block};
use super::math::{clamp, ease_in_out_cubic, ease_out_cubic, mix, quadratic_bezier};
use super::reveal::{printed_grapheme_count, printed_grapheme_progress};

pub const CAMERA_SCALE_MIN: f64 = 0.22;
pub const CAMERA_SCALE_MAX: f64 = 2.24;
pub const OVERVIEW_CAMERA_SOURCE: i32 = -2;

const TELEPORT_TRIGGER_SCREENS: f64 = 2.75;

// ---------------------------------------------------------------------------
// fumeCamera.ts: focus resolution
// ---------------------------------------------------------------------------

/// Width of the graphemes `[start, end)` inside a render line (`widthBetweenOffsets`).
fn width_between(render_line: &super::article::RenderLine, start: usize, end: usize) -> f32 {
    let count = render_line.boundary_x.len().saturating_sub(1);
    if count == 0 {
        return 0.0;
    }
    let local = |offset: usize| -> usize {
        if offset <= render_line.start {
            0
        } else if offset >= render_line.end {
            count
        } else {
            (offset - render_line.start).min(count)
        }
    };
    let x0 = render_line.boundary_x[local(start)];
    let x1 = render_line.boundary_x[local(end)];
    (x1 - x0).max(0.0)
}

fn block_center(block: &Block) -> (f32, f32) {
    (block.x + block.width * 0.5, block.y + block.height * 0.5)
}

/// `resolveSteppedBlockFocusPoint`: the camera rides the printed edge in whole graphemes.
pub fn stepped_focus_point(block: &Block, printed_count: usize) -> (f32, f32) {
    if block.render_lines.is_empty() {
        return block_center(block);
    }
    let effective = printed_count.min(block.grapheme_count);
    let target = block
        .render_lines
        .iter()
        .find(|line| effective <= line.end)
        .unwrap_or_else(|| block.render_lines.last().unwrap());
    let local = effective.clamp(target.start, target.end);
    let progress_width = width_between(target, target.start, local);
    let min_x = block.x + target.left;
    let max_x = min_x + target.width;
    ((min_x + progress_width).clamp(min_x, max_x), block.y + target.top + block.line_height * 0.5)
}

/// `resolveGlyphAdvance` on boundary positions: the advance of the grapheme at `index` in the line.
fn glyph_advance(render_line: &super::article::RenderLine, local_index: usize) -> f32 {
    let count = render_line.boundary_x.len().saturating_sub(1);
    if count == 0 || local_index >= count {
        return 0.0;
    }
    let current = render_line.boundary_x[local_index];
    let next = if local_index + 1 < count { render_line.boundary_x[local_index + 1] } else { render_line.width };
    (next - current).max(0.0)
}

/// `resolveSmoothBlockFocusPoint`: fractional progress with cross-line blending.
pub fn smooth_focus_point(block: &Block, printed_progress: f64) -> (f32, f32) {
    if block.render_lines.is_empty() {
        return block_center(block);
    }
    let effective = clamp(printed_progress, 0.0, block.grapheme_count as f64);
    let line_index_of = |offset: f64| -> usize {
        block.render_lines.iter().position(|line| offset <= line.end as f64).unwrap_or(block.render_lines.len() - 1)
    };
    let point_on = |line_index: usize, offset: f64| -> (f32, f32) {
        let target = &block.render_lines[line_index.min(block.render_lines.len() - 1)];
        let clamped = clamp(offset, target.start as f64, target.end as f64);
        let base = clamped.floor() as usize;
        let fraction = clamped - base as f64;
        let base_width = width_between(target, target.start, base);
        let local_index = base.saturating_sub(target.start);
        let advance = if local_index < target.end - target.start { glyph_advance(target, local_index) } else { 0.0 };
        let min_x = block.x + target.left;
        let max_x = min_x + target.width;
        (
            (min_x + base_width + advance * fraction as f32).clamp(min_x, max_x),
            block.y + target.top + block.line_height * 0.5,
        )
    };

    let target_index = line_index_of(effective);
    let mut point = point_on(target_index, effective);
    let current = &block.render_lines[target_index];
    let blend_window = 0.7;

    if target_index > 0 && effective < current.start as f64 + blend_window {
        let previous = &block.render_lines[target_index - 1];
        let blend = ease_in_out_cubic(clamp(1.0 - (effective - previous.end as f64) / blend_window, 0.0, 1.0));
        let previous_point = point_on(target_index - 1, previous.end as f64);
        point = (
            mix(point.0 as f64, previous_point.0 as f64, blend) as f32,
            mix(point.1 as f64, previous_point.1 as f64, blend) as f32,
        );
    } else if target_index < block.render_lines.len() - 1 && effective > current.end as f64 - blend_window {
        let next = &block.render_lines[target_index + 1];
        let blend =
            ease_in_out_cubic(clamp((effective - (current.end as f64 - blend_window)) / blend_window, 0.0, 1.0));
        let next_point = point_on(target_index + 1, next.start as f64);
        point = (
            mix(point.0 as f64, next_point.0 as f64, blend) as f32,
            mix(point.1 as f64, next_point.1 as f64, blend) as f32,
        );
    }
    point
}

/// `resolveBlockEntryFocusPoint`: the first render line's start, where a block enters.
pub fn entry_focus_point(block: &Block) -> (f32, f32) {
    match block.render_lines.first() {
        None => block_center(block),
        Some(line) => (block.x + line.left, block.y + line.top + block.line_height * 0.5),
    }
}

/// `resolveCameraScaleForBlock`: zoom so the block's line height fills a share of the viewport.
pub fn scale_for_block(block: &Block, viewport: (f32, f32)) -> f64 {
    let min_side = viewport.0.min(viewport.1).max(1.0) as f64;
    let target_line_height = clamp(min_side * 0.115, 64.0, 124.0);
    clamp(target_line_height / (block.line_height as f64).max(1.0), 0.88, 2.2)
}

/// `resolveCameraRetargetDuration`: faster lines get faster camera moves.
pub fn retarget_duration(line: &folia_core::Line) -> f64 {
    let hints = RenderHints::of(line);
    let phases = hints.phases(line);
    let duration = (line.end - line.start).max(0.0);
    use folia_lyrics::Transition;
    match hints.transition {
        Transition::None => clamp(duration.max(0.08) * 0.34, 0.04, 0.075),
        Transition::Fast => clamp(phases.enter * 0.5 + phases.exit * 0.12, 0.055, 0.095),
        Transition::Normal => clamp(phases.enter * 0.44 + phases.hold * 0.22, 0.075, 0.13),
    }
}

/// `resolveOverviewRetargetDuration`.
pub fn overview_retarget_duration(viewport: (f32, f32)) -> f64 {
    clamp((viewport.0.min(viewport.1) / 1500.0) as f64, 0.38, 0.58)
}

pub struct FlightBridge {
    pub waypoint_x: f32,
    pub waypoint_y: f32,
    pub waypoint_scale: f64,
    pub waypoint_phase: f64,
    pub duration: f64,
}

/// `resolveOverviewFlightBridge`: long jumps loft through a near-overview waypoint.
#[allow(clippy::too_many_arguments)]
pub fn overview_flight_bridge(
    from: (f32, f32, f64),
    target: (f32, f32, f64),
    overview: Option<(f32, f32, f64)>,
    viewport: (f32, f32),
) -> Option<FlightBridge> {
    let overview = overview?;
    let safe_scale = from.2.max(target.2).max(overview.2).max(0.001);
    let min_side = viewport.0.min(viewport.1).max(1.0) as f64;
    let world_distance = ((from.0 - target.0).powi(2) + (from.1 - target.1).powi(2)).sqrt() as f64;
    let screen_distance = world_distance * safe_scale;
    if world_distance <= 0.0 || screen_distance < min_side * TELEPORT_TRIGGER_SCREENS {
        return None;
    }

    let loft_strength = clamp((screen_distance / min_side - TELEPORT_TRIGGER_SCREENS) / 3.4, 0.0, 1.0);
    let midpoint = (mix(from.0 as f64, target.0 as f64, 0.5), mix(from.1 as f64, target.1 as f64, 0.5));
    let center_bias = mix(0.18, 0.42, loft_strength);
    let waypoint_x = mix(midpoint.0, overview.0 as f64, center_bias) as f32;
    let waypoint_y = mix(midpoint.1, overview.1 as f64, center_bias) as f32;
    let endpoint_scale = from.2.max(target.2).max(0.001);
    let lofted_scale = endpoint_scale * mix(0.62, 0.4, loft_strength);
    let overview_limited_scale = overview.2 * mix(1.85, 1.55, loft_strength);
    let waypoint_scale = clamp(
        lofted_scale.max(overview_limited_scale),
        CAMERA_SCALE_MIN,
        (endpoint_scale * 0.92).max(CAMERA_SCALE_MIN),
    );
    let distance_from_start = (((waypoint_x - from.0).powi(2) + (waypoint_y - from.1).powi(2)).sqrt() as f64)
        * from.2.max(waypoint_scale).max(0.001);
    let distance_to_target = (((target.0 - waypoint_x).powi(2) + (target.1 - waypoint_y).powi(2)).sqrt() as f64)
        * target.2.max(waypoint_scale).max(0.001);
    let total_leg = distance_from_start + distance_to_target;
    let waypoint_phase = if total_leg <= 0.0 { 0.36 } else { clamp(distance_from_start / total_leg, 0.26, 0.44) };
    let duration = clamp(0.26 + (screen_distance / (min_side * 5.5)) * 0.28, 0.3, 0.68);
    Some(FlightBridge { waypoint_x, waypoint_y, waypoint_scale, waypoint_phase, duration })
}

/// `resolveArticleOverviewCamera`: the framing shot of the whole paper.
pub fn overview_camera(article: &Article, viewport: (f32, f32)) -> (f32, f32, f64) {
    if article.blocks.is_empty() {
        let fit_scale = (viewport.0 / article.width.max(1.0)).min(viewport.1 / article.height.max(1.0));
        return (article.width * 0.5, article.height * 0.5, clamp((fit_scale * 0.92) as f64, CAMERA_SCALE_MIN, 0.72));
    }
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for block in &article.blocks {
        min_x = min_x.min(block.x);
        min_y = min_y.min(block.y);
        max_x = max_x.max(block.x + block.width);
        max_y = max_y.max(block.y + block.height);
    }
    let padding_x = clamp((viewport.0 * 0.2) as f64, 120.0, 280.0) as f32;
    let padding_y = clamp((viewport.1 * 0.2) as f64, 96.0, 220.0) as f32;
    let framed_width = (max_x - min_x + padding_x * 2.0).max(1.0);
    let framed_height = (max_y - min_y + padding_y * 2.0).max(1.0);
    let fit_scale = (viewport.0 / framed_width).min(viewport.1 / framed_height);
    ((min_x + max_x) * 0.5, (min_y + max_y) * 0.5, clamp(fit_scale as f64, CAMERA_SCALE_MIN, 0.72))
}

/// `resolveFocusBlock`: the active line's block, the last block past the song's end, the most
/// recently printed one during interludes, or the first block before anything starts.
pub fn focus_block<'a>(
    article: &'a Article,
    lines: &[folia_core::Line],
    line_index: Option<usize>,
    time: f64,
) -> Option<&'a Block> {
    if let Some(index) = line_index {
        if let Some(block) = article
            .chronological
            .iter()
            .map(|block_index| &article.blocks[*block_index])
            .find(|block| block.source_line_index == index)
        {
            return Some(block);
        }
    }

    let chronological: Vec<&Block> = article.chronological.iter().map(|index| &article.blocks[*index]).collect();
    let last = chronological.last();
    if let Some(last) = last {
        let last_render_end = lines.get(last.source_line_index).map(|line| RenderHints::of(line).render_end);
        if last_render_end.is_some_and(|end| time >= end) {
            return Some(last);
        }
    }

    for block in chronological.iter().rev() {
        let line = &block.line;
        if printed_grapheme_count(line, &block.word_ranges, block.grapheme_count, time) > 0 {
            return Some(block);
        }
    }
    chronological.first().copied()
}

// ---------------------------------------------------------------------------
// fumeCameraStep.ts: the per-frame simulation
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct CameraTarget {
    pub x: f32,
    pub y: f32,
    pub velocity_x: f32,
    pub velocity_y: f32,
    pub focus_x: f32,
    pub focus_y: f32,
    pub scale: f64,
    pub velocity_scale: f64,
    pub focus_scale: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeMode {
    None,
    Direct,
    Overview,
}

#[derive(Debug, Clone, Copy)]
pub struct Retarget {
    /// Source line index the camera is flying to; -1 is the page centre, -2 the overview.
    pub source: i32,
    pub started_at: f64,
    pub duration: f64,
    pub from_x: f32,
    pub from_y: f32,
    pub from_scale: f64,
    pub bridge_mode: BridgeMode,
    pub waypoint_x: f32,
    pub waypoint_y: f32,
    pub waypoint_scale: f64,
    pub waypoint_phase: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct CameraState {
    pub camera: CameraTarget,
    pub retarget: Retarget,
    pub initialized: bool,
}

impl Default for CameraState {
    fn default() -> Self {
        CameraState {
            camera: CameraTarget {
                x: 0.0,
                y: 0.0,
                velocity_x: 0.0,
                velocity_y: 0.0,
                focus_x: 0.0,
                focus_y: 0.0,
                scale: 1.0,
                velocity_scale: 0.0,
                focus_scale: 1.0,
            },
            retarget: Retarget {
                source: -1,
                started_at: 0.0,
                duration: 0.18,
                from_x: 0.0,
                from_y: 0.0,
                from_scale: 1.0,
                bridge_mode: BridgeMode::None,
                waypoint_x: 0.0,
                waypoint_y: 0.0,
                waypoint_scale: 1.0,
                waypoint_phase: 0.36,
            },
            initialized: false,
        }
    }
}

/// `syncFumeCameraToArticle`: place a fresh camera or keep a running one inside the paper.
pub fn sync_camera_to_article(state: &mut CameraState, article: Option<&Article>) {
    match article {
        Some(article) if !state.initialized => {
            state.camera = CameraTarget {
                x: article.width * 0.5,
                y: article.height * 0.5,
                velocity_x: 0.0,
                velocity_y: 0.0,
                focus_x: article.width * 0.5,
                focus_y: article.height * 0.5,
                scale: 1.18,
                velocity_scale: 0.0,
                focus_scale: 1.18,
            };
            state.initialized = true;
        }
        Some(article) => {
            state.camera.x = state.camera.x.clamp(0.0, article.width);
            state.camera.y = state.camera.y.clamp(0.0, article.height);
            state.camera.focus_x = state.camera.focus_x.clamp(0.0, article.width);
            state.camera.focus_y = state.camera.focus_y.clamp(0.0, article.height);
            state.camera.scale = state.camera.scale.clamp(CAMERA_SCALE_MIN, CAMERA_SCALE_MAX);
            state.camera.focus_scale = state.camera.focus_scale.clamp(CAMERA_SCALE_MIN, CAMERA_SCALE_MAX);
        }
        None => state.initialized = false,
    }
}

pub struct StepInput<'a> {
    pub article: &'a Article,
    pub lines: &'a [folia_core::Line],
    /// Playback time, seconds.
    pub time: f64,
    /// Wall clock seconds (drives the idle float).
    pub now: f64,
    /// Frame time, seconds.
    pub dt: f64,
    pub line_index: Option<usize>,
    pub viewport: (f32, f32),
    pub overview: Option<(f32, f32, f64)>,
    pub overview_start_time: f64,
    pub camera_speed: f64,
    pub smooth_tracking: bool,
    pub static_mode: bool,
    /// 0 calm, 1 normal, 2 chaotic — the float amplitude presets.
    pub intensity: u8,
}

pub struct StepResult {
    pub show_overview: bool,
    pub overview_text_restore_progress: f64,
}

fn reset_retarget(state: &mut CameraState, source: i32, time: f64, duration: f64) {
    state.retarget = Retarget {
        source,
        started_at: time,
        duration,
        from_x: state.camera.x,
        from_y: state.camera.y,
        from_scale: state.camera.scale,
        bridge_mode: BridgeMode::None,
        waypoint_x: 0.0,
        waypoint_y: 0.0,
        waypoint_scale: 1.0,
        waypoint_phase: 0.36,
    };
}

/// `stepFumeCamera`: one frame of the simulation, mutating the state in place.
pub fn step_camera(state: &mut CameraState, input: &StepInput) -> StepResult {
    let article = input.article;
    let time = input.time;
    let focused = focus_block(article, input.lines, input.line_index, time);
    let show_overview = input.overview.is_some() && time >= input.overview_start_time;
    let mut target = (article.width * 0.5, article.height * 0.5, 1.18_f64);
    let mut entry_point: Option<(f32, f32)> = None;
    let mut retargeted = false;

    if show_overview {
        let overview = input.overview.unwrap();
        target = overview;
        if state.retarget.source != OVERVIEW_CAMERA_SOURCE {
            let duration = clamp(overview_retarget_duration(input.viewport) / input.camera_speed, 0.12, 1.2);
            reset_retarget(state, OVERVIEW_CAMERA_SOURCE, time, duration);
            retargeted = true;
        }
    } else if let Some(block) = focused {
        let point = if input.smooth_tracking {
            smooth_focus_point(
                block,
                printed_grapheme_progress(&block.line, &block.word_ranges, block.grapheme_count, time),
            )
        } else {
            stepped_focus_point(
                block,
                printed_grapheme_count(&block.line, &block.word_ranges, block.grapheme_count, time),
            )
        };
        entry_point = Some(entry_focus_point(block));
        target = (point.0, point.1, scale_for_block(block, input.viewport));
        if state.retarget.source != block.source_line_index as i32 {
            let duration = clamp(retarget_duration(&block.line) / input.camera_speed, 0.03, 0.3);
            reset_retarget(state, block.source_line_index as i32, time, duration);
            retargeted = true;
        }
    } else if state.retarget.source != -1 {
        let duration = clamp(0.18 / input.camera_speed, 0.05, 0.4);
        reset_retarget(state, -1, time, duration);
        retargeted = true;
    }

    let retarget_elapsed = (time - state.retarget.started_at).max(0.0);
    let overview_restore = if show_overview && state.retarget.source == OVERVIEW_CAMERA_SOURCE {
        ease_in_out_cubic(clamp(retarget_elapsed / state.retarget.duration.max(0.001), 0.0, 1.0))
    } else {
        0.0
    };
    let retarget_phase = clamp(retarget_elapsed / state.retarget.duration.max(0.001), 0.0, 1.0);
    let retarget_boost = 1.0 - ease_out_cubic(retarget_phase);
    let entry_bias = retarget_boost.powf(0.58);

    if let Some(entry) = entry_point {
        target.0 = mix(target.0 as f64, entry.0 as f64, entry_bias) as f32;
        target.1 = mix(target.1 as f64, entry.1 as f64, entry_bias) as f32;
    }

    if !input.static_mode {
        let (distance, duration, scale_amplitude) = match input.intensity {
            2 => (24.0_f64, 5.8, 0.014),
            0 => (14.0, 8.5, 0.008),
            _ => (18.0, 7.0, 0.011),
        };
        let float_phase = (input.now / duration) * std::f64::consts::PI * 2.0;
        let attenuation = if show_overview { 0.36 } else { 1.0 };
        let float_x = (float_phase * 0.74 + 0.8).sin() * distance * 0.34;
        let float_y = (float_phase.sin() * distance + (float_phase * 0.5 + 1.1).sin() * distance * 0.22) * attenuation;
        let divisor = target.2.max(0.001);
        target.0 = (target.0 as f64 - float_x / divisor) as f32;
        target.1 = (target.1 as f64 - float_y / divisor) as f32;
        target.2 = clamp(
            target.2 * (1.0 + (float_phase + 0.9).sin() * scale_amplitude * attenuation),
            CAMERA_SCALE_MIN,
            CAMERA_SCALE_MAX,
        );
    }

    if retargeted {
        let bridge_scale = state.camera.scale.max(target.2).max(0.001);
        let delta_x = (target.0 - state.retarget.from_x).abs() as f64 * bridge_scale;
        let delta_y = (target.1 - state.retarget.from_y).abs() as f64 * bridge_scale;
        let screen_distance = (delta_x.powi(2) + delta_y.powi(2)).sqrt();
        state.retarget.bridge_mode = if screen_distance >= (input.viewport.0.min(input.viewport.1) as f64) * 0.42 {
            BridgeMode::Direct
        } else {
            BridgeMode::None
        };
        state.retarget.waypoint_x = target.0;
        state.retarget.waypoint_y = target.1;
        state.retarget.waypoint_scale = target.2;
        state.retarget.waypoint_phase = 0.5;

        if state.retarget.source >= 0 {
            if let Some(bridge) = overview_flight_bridge(
                (state.retarget.from_x, state.retarget.from_y, state.retarget.from_scale),
                target,
                input.overview,
                input.viewport,
            ) {
                state.retarget.bridge_mode = BridgeMode::Overview;
                state.retarget.waypoint_x = bridge.waypoint_x;
                state.retarget.waypoint_y = bridge.waypoint_y;
                state.retarget.waypoint_scale = bridge.waypoint_scale;
                state.retarget.waypoint_phase = bridge.waypoint_phase;
                state.retarget.duration =
                    state.retarget.duration.max(clamp(bridge.duration / input.camera_speed, 0.16, 0.9));
            }
        }
    }

    let camera_distance = (((target.0 - state.camera.x).powi(2) + (target.1 - state.camera.y).powi(2)).sqrt()) as f64;
    let use_bridge = state.retarget.bridge_mode != BridgeMode::None && retarget_phase < 1.0;

    if use_bridge {
        let (bridged_x, bridged_y, bridged_scale) = if state.retarget.bridge_mode == BridgeMode::Overview {
            let phase = ease_out_cubic(retarget_phase);
            (
                quadratic_bezier(state.retarget.from_x as f64, state.retarget.waypoint_x as f64, target.0 as f64, phase)
                    as f32,
                quadratic_bezier(state.retarget.from_y as f64, state.retarget.waypoint_y as f64, target.1 as f64, phase)
                    as f32,
                quadratic_bezier(state.retarget.from_scale, state.retarget.waypoint_scale, target.2, phase),
            )
        } else {
            let phase = ease_in_out_cubic(retarget_phase);
            (
                mix(state.retarget.from_x as f64, target.0 as f64, phase) as f32,
                mix(state.retarget.from_y as f64, target.1 as f64, phase) as f32,
                mix(state.retarget.from_scale, target.2, phase),
            )
        };

        let catch_up_rate = if state.retarget.bridge_mode == BridgeMode::Overview {
            mix(12.5, 22.0, 1.0 - retarget_phase)
        } else {
            mix(10.5, 17.5, 1.0 - retarget_phase)
        };
        let catch_up = 1.0 - (-input.dt * catch_up_rate).exp();

        state.camera.focus_x = bridged_x;
        state.camera.focus_y = bridged_y;
        state.camera.focus_scale = bridged_scale;
        state.camera.x += (bridged_x - state.camera.x) * catch_up as f32;
        state.camera.y += (bridged_y - state.camera.y) * catch_up as f32;
        state.camera.scale += (bridged_scale - state.camera.scale) * catch_up;
        state.camera.scale = state.camera.scale.clamp(CAMERA_SCALE_MIN, CAMERA_SCALE_MAX);
        state.camera.velocity_x *= 0.72;
        state.camera.velocity_y *= 0.72;
        state.camera.velocity_scale *= 0.68;
    } else {
        let boosted_rate = clamp(4.8 / state.retarget.duration.max(0.05), 20.0, 54.0);
        let target_catch_up = 1.0 - (-input.dt * mix(11.2, boosted_rate, retarget_boost)).exp();
        state.camera.focus_x += (target.0 - state.camera.focus_x) * target_catch_up as f32;
        state.camera.focus_y += (target.1 - state.camera.focus_y) * target_catch_up as f32;
        state.camera.focus_scale +=
            (target.2 - state.camera.focus_scale) * (1.0 - (-input.dt * mix(5.4, 12.8, retarget_boost)).exp());

        let spring_strength = mix(
            208.0,
            clamp(15.8 / (state.retarget.duration * state.retarget.duration).max(0.0064), 260.0, 780.0),
            retarget_boost,
        );
        let damping = mix(24.0, clamp(spring_strength.sqrt() * 1.36, 24.0, 40.0), retarget_boost);
        let accel_x =
            (state.camera.focus_x - state.camera.x) as f64 * spring_strength - state.camera.velocity_x as f64 * damping;
        let accel_y =
            (state.camera.focus_y - state.camera.y) as f64 * spring_strength - state.camera.velocity_y as f64 * damping;
        state.camera.velocity_x += (accel_x * input.dt) as f32;
        state.camera.velocity_y += (accel_y * input.dt) as f32;
        let max_velocity = mix(
            1320.0,
            clamp(camera_distance / (state.retarget.duration * 0.28).max(0.028), 2600.0, 8800.0),
            retarget_boost,
        );
        state.camera.velocity_x = (state.camera.velocity_x as f64).clamp(-max_velocity, max_velocity) as f32;
        state.camera.velocity_y = (state.camera.velocity_y as f64).clamp(-max_velocity, max_velocity) as f32;
        state.camera.x += state.camera.velocity_x * input.dt as f32;
        state.camera.y += state.camera.velocity_y * input.dt as f32;

        let scale_spring = mix(54.0, 108.0, retarget_boost);
        let scale_damping = mix(13.5, 21.0, retarget_boost);
        let accel_scale = (state.camera.focus_scale - state.camera.scale) * scale_spring
            - state.camera.velocity_scale * scale_damping;
        state.camera.velocity_scale += accel_scale * input.dt;
        state.camera.velocity_scale = state.camera.velocity_scale.clamp(-1.6, 1.6);
        state.camera.scale += state.camera.velocity_scale * input.dt;
        state.camera.scale = state.camera.scale.clamp(CAMERA_SCALE_MIN, CAMERA_SCALE_MAX);
    }

    StepResult { show_overview, overview_text_restore_progress: overview_restore }
}
