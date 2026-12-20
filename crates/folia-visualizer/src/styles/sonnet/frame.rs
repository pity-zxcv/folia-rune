// Original sonnet/sonnetShotFrame.ts + sonnetSceneFrame.ts + sonnetCameraTracking.ts: pose a
// scene shot for a given time — the camera transform (motion path, gap drift, breath, smoothed
// focus tracking, shake) and every glyph's position, alpha, scale, rotation, chromatic
// aberration separation and ghost envelope.
use super::motion;
use super::roles::{self, SegmentRole};
use super::scene::{Scene, SceneGlyph, SceneSegment, SceneShot};
use super::types::ShotKind;

/// The camera pose of the shot container for one frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct CameraPose {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub rotation: f64,
    pub pivot_x: f64,
    pub pivot_y: f64,
}

/// One glyph's posed state for one frame.
#[derive(Debug, Clone, Copy)]
pub struct GlyphPose {
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub scale: f64,
    pub alpha: f64,
    pub visible: bool,
    /// Chromatic aberration pixel offset this frame (already eased toward merged).
    pub ca_offset: f64,
    /// Ghost spread factor and envelope alpha per ghost layer, same order as SceneGlyph.ghosts.
    pub ghost_spread: f64,
    pub ghost_envelope: f64,
}

/// Which shot of the scene is active at `time` — the last one that has started.
pub fn active_shot_index(scene: &Scene, time: f64) -> usize {
    let mut active = 0usize;
    for (index, shot) in scene.shots.iter().enumerate().rev() {
        if time >= shot.start_time {
            active = index;
            break;
        }
    }
    active
}

/// The camera-focus point a segment's tracking glyphs imply at `time`, factored toward the
/// segment centre by `tracking_factor`.
pub fn segment_camera_focus(segment: &SceneSegment, time: f64, tracking_factor: f64) -> (f64, f64) {
    let glyphs: Vec<&SceneGlyph> = segment.tracking.iter().filter_map(|index| segment.glyphs.get(*index)).collect();
    if glyphs.is_empty() {
        return (0.0, 0.0);
    }
    let first = glyphs[0];
    let last = glyphs[glyphs.len() - 1];
    let centre_x = (first.base_x + last.base_x) / 2.0;
    let centre_y = (first.base_y + last.base_y) / 2.0;
    let apply = |exact_x: f64, exact_y: f64| {
        (centre_x + (exact_x - centre_x) * tracking_factor, centre_y + (exact_y - centre_y) * tracking_factor)
    };
    if time <= first.start_time {
        return apply(first.base_x, first.base_y);
    }
    if time >= last.start_time {
        return apply(last.base_x, last.base_y);
    }
    for pair in glyphs.windows(2) {
        let (current, next) = (pair[0], pair[1]);
        if time < current.start_time || time > next.start_time {
            continue;
        }
        let progress = (time - current.start_time) / (next.start_time - current.start_time).max(0.001);
        return apply(
            current.base_x + (next.base_x - current.base_x) * progress,
            current.base_y + (next.base_y - current.base_y) * progress,
        );
    }
    apply(first.base_x, first.base_y)
}

/// Per-shot cached tracking facts (segments worth following and their focus ranges).
pub struct ShotTracking {
    pub segments: Vec<usize>,
    pub reveal_done_time: f64,
    pub focus_ranges: Vec<(f64, f64)>,
}

pub fn resolve_tracking(shot: &SceneShot) -> ShotTracking {
    let mut segments: Vec<usize> = shot
        .segments
        .iter()
        .enumerate()
        .filter(|(_, segment)| segment.role != SegmentRole::Decoration && !segment.tracking.is_empty())
        .map(|(index, _)| index)
        .collect();
    if segments.is_empty() {
        segments = shot
            .segments
            .iter()
            .enumerate()
            .filter(|(_, segment)| !segment.tracking.is_empty())
            .map(|(index, _)| index)
            .collect();
    }
    let reveal_done_time = if segments.is_empty() {
        shot.end_time
    } else {
        segments
            .iter()
            .filter_map(|&index| {
                let segment = &shot.segments[index];
                segment.tracking.last().and_then(|&glyph| segment.glyphs.get(glyph)).map(|g| g.start_time)
            })
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let focus_ranges = segments
        .iter()
        .map(|&index| {
            let segment = &shot.segments[index];
            let first = segment
                .tracking
                .first()
                .and_then(|&glyph| segment.glyphs.get(glyph))
                .map_or(shot.start_time, |g| g.start_time);
            let last = segment
                .tracking
                .last()
                .and_then(|&glyph| segment.glyphs.get(glyph))
                .map_or(shot.end_time, |g| g.start_time);
            (first, last)
        })
        .collect();
    ShotTracking { segments, reveal_done_time, focus_ranges }
}

/// The camera pose of a shot at `time` — motion path, post-shot drift, breath, focus tracking
/// and timeline shake combined, scaled by the tuning's camera intensity and the theme's motion
/// scale. `animation_scale` is the theme intensity factor already resolved, `mod_scale` the
/// smart-beat modulation (1.0 when absent).
#[allow(clippy::too_many_arguments)]
pub fn camera_pose(
    shot: &SceneShot,
    tracking: &ShotTracking,
    time: f64,
    width: f64,
    height: f64,
    shake_intensity: f64,
    camera_intensity: f64,
    animation_scale: f64,
) -> CameraPose {
    let camera = camera_intensity * animation_scale;
    let progress = motion::shot_progress(shot.start_time, shot.end_time, time);
    let mut frame = motion::shot_motion_frame(shot.kind, progress);
    let gap_time = (time - shot.end_time).max(0.0);
    if gap_time > 0.0 {
        let tail_start = motion::shot_motion_frame(shot.kind, 0.8);
        let dx = frame.x - tail_start.x;
        let dy = frame.y - tail_start.y;
        let dscale = frame.scale - tail_start.scale;
        let drot = frame.rotation - tail_start.rotation;
        let drift_speed = (1.0 - (-gap_time * 0.4).exp()) * 2.0;
        frame.x += dx * drift_speed;
        frame.y += dy * drift_speed;
        frame.scale += dscale * drift_speed;
        frame.rotation += drot * drift_speed;
    }
    let shake = motion::timeline_shake(time, shake_intensity);
    let breath_weight = motion::breath_weight(time, tracking.reveal_done_time, 1.2);
    if breath_weight > 0.0 {
        let breath = motion::camera_breath(time, shot.breath_phase);
        frame.x += breath.x * breath_weight;
        frame.y += breath.y * breath_weight;
        frame.scale += breath.scale * breath_weight;
        frame.rotation += breath.rotation * breath_weight;
    }
    let mut focus_x = shot.base_pivot_x;
    let mut focus_y = shot.base_pivot_y;
    if !tracking.segments.is_empty() {
        let focus_time = time.clamp(shot.start_time, shot.end_time);
        let weights_at = |t: f64| motion::focus_weights(&tracking.focus_ranges, t, 0.35);
        let focus_at = |t: f64| {
            let weights = weights_at(t);
            let mut fx = 0.0;
            let mut fy = 0.0;
            for (i, &seg_index) in tracking.segments.iter().enumerate() {
                let weight = weights.get(i).copied().unwrap_or(0.0);
                if weight <= 0.0 {
                    continue;
                }
                let pos = segment_camera_focus(&shot.segments[seg_index], t, 0.5);
                fx += pos.0 * weight;
                fy += pos.1 * weight;
            }
            motion::FocusPoint { x: fx, y: fy }
        };
        // Original: smoothing window 0.12s, samples jumping over 96px from the centre dropped.
        let smoothed = motion::smoothed_camera_focus(focus_time, shot.start_time, shot.end_time, &focus_at, 0.12, 96.0);
        focus_x = smoothed.x;
        focus_y = smoothed.y;
    }
    CameraPose {
        pivot_x: shot.base_pivot_x + (focus_x - shot.base_pivot_x) * camera,
        pivot_y: shot.base_pivot_y + (focus_y - shot.base_pivot_y) * camera,
        scale: shot.camera_zoom * (1.0 + (frame.scale - 1.0) * camera),
        rotation: (shot.camera_rotation + frame.rotation + shake.2) * camera,
        x: shot.base_x + (frame.x * width + shake.0 * width) * camera,
        y: shot.base_y + (frame.y * height + shake.1 * height) * camera,
    }
}

/// Pose one glyph for the frame — everything updateSonnetShot writes into the pixi nodes,
/// as plain data. `motion_scale` is typographyMotion × theme scale.
#[allow(clippy::too_many_arguments)]
pub fn glyph_pose(
    glyph: &SceneGlyph,
    role: SegmentRole,
    kind: ShotKind,
    time: f64,
    motion_scale: f64,
    parallax_x: f64,
    parallax_y: f64,
    parallax_scale: f64,
    show_decorations: bool,
) -> GlyphPose {
    let progress = motion::segment_progress(glyph.start_time, glyph.settle_time, time);
    let waiting = time < glyph.start_time;
    let offset = (1.0 - progress) * motion_scale;
    let alpha = if waiting { 0.0 } else { 0.16 + progress * 0.84 };
    let scale = if roles::is_emphasis(role) && kind == ShotKind::TypeImpact {
        0.52 + progress * 0.48
    } else {
        0.86 + progress * 0.14
    };
    let x = glyph.base_x + glyph.enter_x * offset;
    let y = glyph.base_y + glyph.enter_y * offset;
    let rotation = glyph.final_rotation + glyph.entry_rotation * offset;
    let is_decoration = role == SegmentRole::Decoration;
    let visible = if !glyph.is_text_glyph { true } else { !is_decoration || show_decorations };
    let depth = glyph.z_depth;
    let gx = x + parallax_x * depth * 2.5 * parallax_scale;
    let gy = y + parallax_y * depth * 2.5 * parallax_scale;
    let depth_scale = 1.0 + depth * 0.45 * parallax_scale;
    let ca_offset = glyph.ca_offset.map_or(0.0, |base| {
        let merge_eased = motion::ease_in_out(progress);
        base * (1.0 - merge_eased * 0.8)
    });
    let (ghost_spread, ghost_envelope) = if let Some(duration) = glyph.ghost_duration {
        let ghost_progress = motion::clamp01((time - glyph.start_time) / duration);
        let envelope = if ghost_progress <= 0.0 || ghost_progress >= 1.0 {
            0.0
        } else if ghost_progress <= 0.2 {
            ghost_progress / 0.2
        } else {
            (1.0 - (ghost_progress - 0.2) / 0.8).powi(2)
        };
        let spread = 1.0 - (1.0 - ghost_progress).powi(3);
        (spread, envelope)
    } else {
        (0.0, 0.0)
    };
    GlyphPose {
        x: gx,
        y: gy,
        rotation,
        scale: scale * depth_scale,
        alpha,
        visible: visible && alpha > 0.0,
        ca_offset,
        ghost_spread,
        ghost_envelope,
    }
}
