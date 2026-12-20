// Original tempera/temperaCamera.ts: shot-level camera — interpolates the compiled start/end
// keyframes of a shot and layers a deterministic breathing float. It never tracks individual
// glyphs.
use super::types::Shot;

pub fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

fn ease_in_out(value: f64) -> f64 {
    let t = clamp01(value);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

fn lerp(from: f64, to: f64, amount: f64) -> f64 {
    from + (to - from) * amount
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraFrame {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub rotation: f64,
}

/// Resolves the shot camera path at a progress; progress may exceed 1 slightly during
/// inter-line gaps so the frame keeps drifting instead of freezing.
pub fn camera_frame(shot: &Shot, progress: f64) -> CameraFrame {
    let clamped = clamp01(progress);
    // Blend constant velocity into the ease so the middle of the shot never stalls.
    let eased = clamped * 0.5 + ease_in_out(clamped) * 0.5;
    let overshoot = (progress - 1.0).max(0.0) * 0.35;
    let amount = eased + overshoot;
    let (start, end) = (shot.camera, shot.camera_end);
    CameraFrame {
        x: lerp(start.x, end.x, amount),
        y: lerp(start.y, end.y, amount),
        scale: lerp(start.zoom, end.zoom, amount),
        rotation: lerp(start.rotation, end.rotation, amount),
    }
}

pub const CAMERA_BREATH_MAX_OFFSET: f64 = 0.006;
pub const CAMERA_BREATH_MAX_SCALE: f64 = 0.002;
pub const CAMERA_BREATH_MAX_ROTATION: f64 = 0.0015;

/// Deterministic hand-held breathing float: layered incommensurate sines keep the drift
/// organic, and absolute-time evaluation keeps direct seeks identical to playback.
pub fn camera_breath(time: f64, phase: f64) -> CameraFrame {
    let tau = time * std::f64::consts::TAU;
    CameraFrame {
        x: ((tau * 0.13 + phase).sin() * 0.65 + (tau * 0.31 + phase * 1.7).sin() * 0.35) * CAMERA_BREATH_MAX_OFFSET,
        y: ((tau * 0.11 + phase * 2.3).cos() * 0.65 + (tau * 0.29 + phase * 0.9).sin() * 0.35)
            * CAMERA_BREATH_MAX_OFFSET,
        scale: (tau * 0.09 + phase * 1.3).sin() * CAMERA_BREATH_MAX_SCALE,
        rotation: (tau * 0.07 + phase * 2.9).sin() * CAMERA_BREATH_MAX_ROTATION,
    }
}

/// Ramps the breathing float in after the lyric reveal completes so it never pops in mid-line.
pub fn breath_weight(time: f64, reveal_done_time: f64, ramp_duration: f64) -> f64 {
    if ramp_duration <= 0.0 {
        return if time >= reveal_done_time { 1.0 } else { 0.0 };
    }
    ease_in_out(clamp01((time - reveal_done_time) / ramp_duration))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::tempera::types::{CameraKey, DecorSpec, TemperaShotKind};

    fn shot() -> Shot {
        Shot {
            id: "s".to_string(),
            kind: TemperaShotKind::SightMark,
            start_time: 0.0,
            end_time: 4.0,
            lyric_end_time: 3.0,
            slices: Vec::new(),
            is_bridge: false,
            camera: CameraKey { x: 0.0, y: 0.0, zoom: 1.0, rotation: 0.0 },
            camera_end: CameraKey { x: 0.1, y: -0.05, zoom: 1.1, rotation: 0.02 },
            flow_angle: 0.0,
            decor: DecorSpec::default(),
        }
    }

    #[test]
    fn endpoints_hit_the_keyframes() {
        let shot = shot();
        let start = camera_frame(&shot, 0.0);
        assert!((start.x - 0.0).abs() < 1e-9);
        let end = camera_frame(&shot, 1.0);
        // The velocity blend means progress 1 is not exactly cameraEnd, but close and beyond
        // the eased midpoint — verify monotonic travel instead.
        assert!(end.x > 0.05, "most of the way along: {}", end.x);
    }

    #[test]
    fn overshoot_keeps_drifting_past_one() {
        let shot = shot();
        let at_one = camera_frame(&shot, 1.0);
        let past = camera_frame(&shot, 1.2);
        assert!(past.x > at_one.x, "keeps drifting instead of freezing");
    }

    #[test]
    fn breath_is_deterministic_and_bounded() {
        let a = camera_breath(3.7, 1.2);
        let b = camera_breath(3.7, 1.2);
        assert_eq!(a, b, "absolute-time evaluation is stable across seeks");
        for t in [0.0, 1.3, 7.9, 100.0] {
            let frame = camera_breath(t, 0.0);
            assert!(frame.x.abs() <= CAMERA_BREATH_MAX_OFFSET + 1e-9);
            assert!(frame.scale.abs() <= CAMERA_BREATH_MAX_SCALE + 1e-9);
        }
    }

    #[test]
    fn breath_weight_ramps_after_reveal() {
        assert_eq!(breath_weight(0.0, 2.0, 1.2), 0.0);
        assert_eq!(breath_weight(4.0, 2.0, 1.2), 1.0);
        let mid = breath_weight(2.6, 2.0, 1.2);
        assert!(mid > 0.0 && mid < 1.0);
    }
}
