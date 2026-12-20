// Original sonnet/sonnetMotion.ts: the easing and motion solvers — cubic-bezier inversion,
// per-shot-kind camera paths, focus smoothing, the camera breath and the timeline shake.
use super::types::ShotKind;

pub fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

fn cubic_coordinate(point1: f64, point2: f64, time: f64) -> f64 {
    let inverse = 1.0 - time;
    3.0 * inverse * inverse * time * point1 + 3.0 * inverse * time * time * point2 + time * time * time
}

/// Cubic-bezier easing by bisection inversion, matching CSS.
pub fn resolve_cubic_bezier(x1: f64, y1: f64, x2: f64, y2: f64, value: f64) -> f64 {
    let target = clamp01(value);
    if target == 0.0 || target == 1.0 {
        return target;
    }
    let mut low = 0.0;
    let mut high = 1.0;
    let mut parameter = target;
    for _ in 0..12 {
        let x = cubic_coordinate(x1, x2, parameter);
        if x < target {
            low = parameter
        } else {
            high = parameter
        }
        parameter = (low + high) / 2.0;
    }
    cubic_coordinate(y1, y2, parameter)
}

pub fn ease_in_out(value: f64) -> f64 {
    resolve_cubic_bezier(0.65, 0.0, 0.35, 1.0, value)
}

pub fn ease_enter(value: f64) -> f64 {
    resolve_cubic_bezier(0.22, 1.0, 0.36, 1.0, value)
}

pub fn ease_expo_out(value: f64) -> f64 {
    if value == 1.0 { 1.0 } else { 1.0 - 2f64.powf(-10.0 * value) }
}

pub fn ease_elastic_out(value: f64) -> f64 {
    let p = 0.3f64;
    2f64.powf(-10.0 * value) * ((value - p / 4.0) * (2.0 * std::f64::consts::PI) / p).sin() + 1.0
}

/// The theme's animation intensity as a scale on motion amplitudes.
pub fn animation_scale(intensity: folia_core::AnimationIntensity) -> f64 {
    match intensity {
        folia_core::AnimationIntensity::Calm => 0.65,
        folia_core::AnimationIntensity::Chaotic => 1.35,
        _ => 1.0,
    }
}

pub fn shot_progress(start_time: f64, end_time: f64, time: f64) -> f64 {
    clamp01((time - start_time) / (end_time - start_time).max(0.001))
}

pub fn segment_progress(start_time: f64, end_time: f64, time: f64) -> f64 {
    ease_expo_out(clamp01((time - start_time) / (end_time - start_time).max(0.08)))
}

/// The decoration depth drift: a random sign at a random magnitude.
pub fn segment_depth(decoration: bool, random: &mut impl FnMut() -> f64) -> f64 {
    if !decoration {
        return 0.0;
    }
    if random() > 0.5 { 0.5 + random() * 0.8 } else { -0.5 - random() * 0.8 }
}

/// The support role's small offset perpendicular to the line direction.
pub fn segment_normal_offset(
    support: bool,
    vertical: bool,
    rotation: f64,
    font_size: f64,
    random_value: f64,
) -> (f64, f64) {
    if !support {
        return (0.0, 0.0);
    }
    let distance = (random_value.clamp(0.0, 1.0) * 2.0 - 1.0) * font_size * 0.3;
    let normal_angle = rotation + if vertical { 0.0 } else { std::f64::consts::PI / 2.0 };
    (normal_angle.cos() * distance, normal_angle.sin() * distance)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MotionFrame {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub rotation: f64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FocusPoint {
    pub x: f64,
    pub y: f64,
}

const CAMERA_SMOOTHING_SAMPLES: [(f64, f64); 5] = [(-1.0, 1.0), (-0.5, 4.0), (0.0, 6.0), (0.5, 4.0), (1.0, 1.0)];

/// Gaussian-ish smoothing of the camera focus: five weighted samples inside the window, samples
/// jumping too far from the centre one dropped so a cut does not smear across the frame.
pub fn smoothed_camera_focus(
    time: f64,
    start_time: f64,
    end_time: f64,
    mut sample_focus: impl FnMut(f64) -> FocusPoint,
    smoothing_window: f64,
    max_blend_distance: f64,
) -> FocusPoint {
    let safe_start = start_time.min(end_time);
    let safe_end = start_time.max(end_time);
    let radius = smoothing_window.max(0.0);
    if radius == 0.0 || safe_start == safe_end {
        return sample_focus(time.clamp(safe_start, safe_end));
    }
    let samples: Vec<(FocusPoint, f64)> = CAMERA_SMOOTHING_SAMPLES
        .iter()
        .map(|(offset, weight)| {
            let sample_time = (time + offset * radius).clamp(safe_start, safe_end);
            (sample_focus(sample_time), *weight)
        })
        .collect();
    let center = samples[2].0;
    let max_distance_squared = max_blend_distance.max(0.0).powi(2);
    let mut x = 0.0;
    let mut y = 0.0;
    let mut total_weight = 0.0;
    for (point, weight) in samples {
        let distance_squared = (point.x - center.x).powi(2) + (point.y - center.y).powi(2);
        if distance_squared > max_distance_squared {
            continue;
        }
        x += point.x * weight;
        y += point.y * weight;
        total_weight += weight;
    }
    if total_weight == 0.0 {
        return center;
    }
    FocusPoint { x: x / total_weight, y: y / total_weight }
}

/// Gaussian weights over the focus time ranges at `time`, normalized to sum to one.
pub fn focus_weights(ranges: &[(f64, f64)], time: f64, sigma: f64) -> Vec<f64> {
    if ranges.is_empty() {
        return Vec::new();
    }
    let safe_sigma = sigma.max(0.001);
    let log_weights: Vec<f64> = ranges
        .iter()
        .map(|&(start_time, end_time)| {
            let start = start_time.min(end_time);
            let end = start_time.max(end_time);
            let distance = if time < start {
                start - time
            } else if time > end {
                time - end
            } else {
                0.0
            };
            -(distance * distance) / (2.0 * safe_sigma * safe_sigma)
        })
        .collect();
    let max_log = log_weights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let weights: Vec<f64> = log_weights.iter().map(|weight| (weight - max_log).exp()).collect();
    let total: f64 = weights.iter().sum();
    weights.iter().map(|weight| weight / total).collect()
}

/// The per-kind shot path: how far along its camera drift the shot is at `progress`.
pub fn shot_path_progress(kind: ShotKind, progress: f64) -> f64 {
    let linear = clamp01(progress);
    if matches!(
        kind,
        ShotKind::TrackingRibbon | ShotKind::FragmentCollage | ShotKind::QuietTableau | ShotKind::PosterBlocks
    ) {
        return linear * 0.55 + ease_in_out(linear) * 0.45;
    }
    if linear < 0.18 {
        return ease_expo_out(linear / 0.18) * 0.22;
    }
    if linear < 0.78 {
        return 0.22 + ((linear - 0.18) / 0.6) * 0.56;
    }
    let settle = (linear - 0.78) / 0.22;
    0.78 + (1.0 - (1.0 - settle) * (1.0 - settle)) * 0.22
}

/// The shot's camera drift frame at `progress`, in viewport share units.
pub fn shot_motion_frame(kind: ShotKind, progress: f64) -> MotionFrame {
    let linear = clamp01(progress);
    let eased = shot_path_progress(kind, linear);
    match kind {
        ShotKind::EditorialColumn => MotionFrame {
            x: -0.055 + eased * 0.095,
            y: 0.025 - eased * 0.04,
            scale: 0.98 + eased * 0.07,
            rotation: -0.006 + eased * 0.01,
        },
        ShotKind::TypeImpact => MotionFrame {
            x: -0.035 + eased * 0.07,
            y: 0.018 - eased * 0.028,
            scale: 1.0 + (1.0 - ease_expo_out((linear / 0.18).min(1.0))) * 0.22 + eased * 0.08,
            rotation: -0.01 + eased * 0.016,
        },
        ShotKind::FragmentCollage => MotionFrame {
            x: -0.045 + eased * 0.085,
            y: 0.028 - (eased * std::f64::consts::PI).sin() * 0.055,
            scale: 0.97 + eased * 0.09,
            rotation: -0.014 + eased * 0.028,
        },
        ShotKind::TrackingRibbon => MotionFrame {
            x: -0.16 + eased * 0.28,
            y: 0.05 - eased * 0.085,
            scale: 0.98 + eased * 0.07,
            rotation: 0.008 - eased * 0.014,
        },
        ShotKind::MaskReveal => MotionFrame {
            x: 0.035 - eased * 0.065,
            y: 0.1 - eased * 0.135,
            scale: 0.96 + eased * 0.12,
            rotation: -0.006 + eased * 0.009,
        },
        ShotKind::PosterBlocks => MotionFrame {
            x: -0.012 + eased * 0.024,
            y: 0.008 - eased * 0.016,
            scale: 0.99 + eased * 0.025,
            rotation: -0.0015 + eased * 0.003,
        },
        ShotKind::QuietTableau => MotionFrame {
            x: -0.022 + eased * 0.04,
            y: 0.014 - eased * 0.025,
            scale: 1.0 + eased * 0.028,
            rotation: -0.002 + eased * 0.003,
        },
    }
}

pub const CAMERA_BREATH_MAX_OFFSET: f64 = 0.006;
pub const CAMERA_BREATH_MAX_SCALE: f64 = 0.002;
pub const CAMERA_BREATH_MAX_ROTATION: f64 = 0.0015;

/// The idle camera breath: layered incommensurate sines at tiny amplitudes.
pub fn camera_breath(time: f64, phase: f64) -> MotionFrame {
    let tau = time * std::f64::consts::PI * 2.0;
    MotionFrame {
        x: ((tau * 0.13 + phase).sin() * 0.65 + (tau * 0.31 + phase * 1.7).sin() * 0.35) * CAMERA_BREATH_MAX_OFFSET,
        y: ((tau * 0.11 + phase * 2.3).cos() * 0.65 + (tau * 0.29 + phase * 0.9).sin() * 0.35)
            * CAMERA_BREATH_MAX_OFFSET,
        scale: (tau * 0.09 + phase * 1.3).sin() * CAMERA_BREATH_MAX_SCALE,
        rotation: (tau * 0.07 + phase * 2.9).sin() * CAMERA_BREATH_MAX_ROTATION,
    }
}

/// How much the breath shows: ramps in after the reveal finishes.
pub fn breath_weight(time: f64, reveal_done_time: f64, ramp_duration: f64) -> f64 {
    if ramp_duration <= 0.0 {
        return if time >= reveal_done_time { 1.0 } else { 0.0 };
    }
    ease_in_out(clamp01((time - reveal_done_time) / ramp_duration))
}

/// Deterministic shake from layered irrational-frequency sines.
pub fn timeline_shake(time: f64, intensity: f64) -> (f64, f64, f64) {
    if intensity <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let shake_x = (time * 123.456).sin() * (time * 789.123).cos();
    let shake_y = (time * 345.678).cos() * (time * 901.234).sin();
    let shake_rot = (time * 567.890).sin();
    (shake_x * 0.02 * intensity, shake_y * 0.02 * intensity, shake_rot * 0.005 * intensity)
}
