// Port of machi/engine/camera.ts — the orthographic tilt-shift camera's pure logic. The
// original's drag interaction rides three.js OrbitControls; the Rust port keeps the
// interaction-independent core: framing fit, rest-view composition, the drift synthesis,
// idle return and motion-weight stepping, all as pure functions over explicit state.

pub const DEG: f64 = std::f64::consts::PI / 180.0;

/// Drag limits and the idle return timing (shared by all three scenes).
pub const AZIMUTH_RANGE: f64 = 75.0 * DEG;
pub const MIN_ELEVATION: f64 = 20.0 * DEG;
pub const MAX_ELEVATION: f64 = 70.0 * DEG;
pub const MIN_ZOOM: f64 = 0.75;
pub const MAX_ZOOM: f64 = 3.6;
/// Ground-plane pan limit in metres, along the default orientation's right/back axes.
pub const PAN_LIMIT: f64 = 5.0;
pub const IDLE_RETURN_SECONDS: f64 = 8.0;
/// Seconds the drift weight ramps from still to full (or back), in real time.
pub const DRIFT_RAMP_SECONDS: f64 = 4.0;

const MARGIN: f64 = 0.02;
const SUBTITLE_RESERVE: f64 = 0.05;
/// At default zoom, the vertical overflow crops mostly from the bottom edge (the plinth's
/// near corner), so the target shifts UP to keep the signage on the top edge.
const CROP_FROM_BOTTOM: f64 = 0.85;

#[derive(Debug, Clone, Copy, Default)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub fn dot(self, other: Vec3) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }
    pub fn cross(self, other: Vec3) -> Vec3 {
        Vec3 {
            x: self.y * other.z - self.z * other.y,
            y: self.z * other.x - self.x * other.z,
            z: self.x * other.y - self.y * other.x,
        }
    }
    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }
    pub fn normalized(self) -> Vec3 {
        let len = self.length().max(1e-12);
        self.scale(1.0 / len)
    }
    pub fn scale(self, s: f64) -> Vec3 {
        Vec3 { x: self.x * s, y: self.y * s, z: self.z * s }
    }
    pub fn add(self, other: Vec3) -> Vec3 {
        Vec3 { x: self.x + other.x, y: self.y + other.y, z: self.z + other.z }
    }
    pub fn sub(self, other: Vec3) -> Vec3 {
        Vec3 { x: self.x - other.x, y: self.y - other.y, z: self.z - other.z }
    }
    pub fn lerp(self, other: Vec3, t: f64) -> Vec3 {
        self.add(other.sub(self).scale(t))
    }
}

/// A camera orientation: azimuth/elevation in radians (three.js spherical convention —
/// azimuth from +z toward +x), zoom as the orthographic zoom factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MachiView {
    pub azimuth: f64,
    pub elevation: f64,
    pub zoom: f64,
}

/// The user's custom offset from the default composition, degrees for angles.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CustomView {
    pub azimuth: f64,
    pub elevation: f64,
    pub zoom: f64,
    pub pan_x: f64,
    pub pan_z: f64,
}

/// The scene's framing request: the points to fit and the default orientation.
pub struct Framing {
    pub points: Vec<Vec3>,
    pub view: MachiView,
}

pub fn clamp(value: f64, min: f64, max: f64) -> f64 {
    value.min(max).max(min)
}

/// The orbit direction at azimuth/elevation — the camera sits at target + direction × distance.
pub fn orbit_direction(azimuth: f64, elevation: f64) -> Vec3 {
    Vec3 { x: azimuth.sin() * elevation.cos(), y: elevation.sin(), z: azimuth.cos() * elevation.cos() }
}

/// The drift offset at ambient `time`: several slow sines with mutually non-multiple periods
/// so the composite never visibly repeats. Azimuth/elevation in DEGREES (the caller scales),
/// zoom multiplicative, pan in metres.
pub fn resolve_drift(time: f64) -> CustomView {
    let wave = |period: f64, phase: f64| ((time / period) * std::f64::consts::TAU + phase).sin();
    CustomView {
        azimuth: 15.0 * wave(67.0, 0.0) + 5.0 * wave(29.0, 1.3),
        elevation: 4.0 * wave(47.0, 0.7),
        zoom: (0.08 * wave(41.0, 2.1)).exp(),
        pan_x: 0.45 * wave(53.0, 0.4),
        pan_z: 0.3 * wave(71.0, 2.6),
    }
}

/// The framing fit: project the framing points onto the camera plane of the default
/// orientation and take the bounding box — the target is its centre, the half extents size
/// the frustum. Returns (centre, up direction, half width, half height).
pub fn fit_framing(points: &[Vec3], view: MachiView) -> (Vec3, Vec3, f64, f64) {
    let direction = orbit_direction(view.azimuth, view.elevation);
    let forward = direction.scale(-1.0);
    let right = forward.cross(Vec3 { x: 0.0, y: 1.0, z: 0.0 }).normalized();
    let up = right.cross(forward).normalized();
    let (mut min_r, mut max_r, mut min_u, mut max_u) =
        (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for point in points {
        min_r = min_r.min(point.dot(right));
        max_r = max_r.max(point.dot(right));
        min_u = min_u.min(point.dot(up));
        max_u = max_u.max(point.dot(up));
    }
    let center_r = (min_r + max_r) / 2.0;
    let center_u = (min_u + max_u) / 2.0;
    let centre = right.scale(center_r).add(up.scale(center_u));
    (centre, up, (max_r - min_r) / 2.0, (max_u - min_u) / 2.0)
}

/// The orthographic half height at zoom 1, leaving the margin plus the subtitle strip, and
/// the target's upward shift cropping the overflow mostly from the bottom edge.
pub fn frustum_fit(fit_half_width: f64, fit_half_height: f64, aspect: f64, default_zoom: f64) -> (f64, f64) {
    let usable = 1.0 - MARGIN * 2.0 - SUBTITLE_RESERVE;
    let half_height = fit_half_height.max(fit_half_width / aspect) / usable;
    let overflow = (fit_half_height / usable - half_height / default_zoom).max(0.0);
    (half_height, overflow * (CROP_FROM_BOTTOM - 0.5) * 2.0)
}

/// The default orientation's ground-plane axes: pan is measured along them so a pan keeps
/// its meaning when the view rotates.
pub fn ground_axes(azimuth: f64) -> (Vec3, Vec3) {
    (Vec3 { x: azimuth.cos(), y: 0.0, z: -azimuth.sin() }, Vec3 { x: -azimuth.sin(), y: 0.0, z: -azimuth.cos() })
}

/// The resting orientation: the default composition plus the custom offset, clamped into
/// the drag ranges.
pub fn rest_view(home: MachiView, custom: Option<CustomView>) -> MachiView {
    let Some(custom) = custom else { return home };
    MachiView {
        azimuth: home.azimuth + custom.azimuth * DEG,
        elevation: clamp(home.elevation + custom.elevation * DEG, MIN_ELEVATION, MAX_ELEVATION),
        zoom: clamp(home.zoom * custom.zoom, MIN_ZOOM, MAX_ZOOM),
    }
}

/// The resting target: the framing centre plus the custom pan (and any drift pan), clamped
/// into the pan limit.
pub fn rest_target(base: Vec3, azimuth_home: f64, custom: Option<CustomView>, extra_x: f64, extra_z: f64) -> Vec3 {
    if custom.is_none() && extra_x == 0.0 && extra_z == 0.0 {
        return base;
    }
    let (right, back) = ground_axes(azimuth_home);
    let x = clamp(custom.map(|c| c.pan_x).unwrap_or(0.0) + extra_x, -PAN_LIMIT, PAN_LIMIT);
    let z = clamp(custom.map(|c| c.pan_z).unwrap_or(0.0) + extra_z, -PAN_LIMIT, PAN_LIMIT);
    base.add(right.scale(x)).add(back.scale(z))
}

/// Compose the settled pose: the rest view plus the drift at the current motion weight
/// (smoothstepped so the drift eases in and out), everything clamped into the drag ranges.
pub fn settle_view(
    home: MachiView,
    custom: Option<CustomView>,
    motion_weight: f64,
    motion_time: f64,
) -> (MachiView, f64, f64) {
    let rest = rest_view(home, custom);
    let weight = motion_weight * motion_weight * (3.0 - 2.0 * motion_weight);
    if weight <= 0.0 {
        return (rest, 0.0, 0.0);
    }
    let drift = resolve_drift(motion_time);
    // The closer the camera, the larger a pan reads on screen — scale by the zoom ratio.
    let pan_scale = weight * (home.zoom / rest.zoom).min(1.0);
    let view = MachiView {
        azimuth: clamp(
            rest.azimuth + drift.azimuth * DEG * weight,
            home.azimuth - AZIMUTH_RANGE,
            home.azimuth + AZIMUTH_RANGE,
        ),
        elevation: clamp(rest.elevation + drift.elevation * DEG * weight, MIN_ELEVATION, MAX_ELEVATION),
        zoom: clamp(rest.zoom * drift.zoom.powf(weight), MIN_ZOOM, MAX_ZOOM),
    };
    (view, drift.pan_x * pan_scale, drift.pan_z * pan_scale)
}

/// Step the drift weight: it rises toward 1 only while the camera sits still at its rest
/// pose with motion on, falls back when motion turns off, and freezes at 0 while the user
/// drags. Returns the new weight.
pub fn step_motion_weight(weight: f64, motion_on: bool, still: bool, real_delta: f64) -> f64 {
    if !still {
        return 0.0;
    }
    let step = real_delta / DRIFT_RAMP_SECONDS;
    if motion_on { (weight + step).min(1.0) } else { (weight - step).max(0.0) }
}

/// The idle-return blend step: exponential approach at rate 1.6/s in real time.
pub fn return_blend(real_delta: f64) -> f64 {
    1.0 - (-real_delta * 1.6).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> MachiView {
        MachiView { azimuth: 45.0 * DEG, elevation: 31.0 * DEG, zoom: 1.0 }
    }

    #[test]
    fn drift_periods_never_align_visibly() {
        // The composite drift at t=0 and t=duration should differ — no obvious repeat.
        let a = resolve_drift(0.0);
        let b = resolve_drift(1000.0);
        assert!((a.azimuth - b.azimuth).abs() > 1.0, "the composite wanders");
        // Zoom is multiplicative around 1.
        assert!(resolve_drift(3.0).zoom > 0.85 && resolve_drift(3.0).zoom < 1.18);
    }

    #[test]
    fn framing_fit_centres_the_bounding_box() {
        let points =
            vec![Vec3 { x: -2.0, y: 0.0, z: 0.0 }, Vec3 { x: 2.0, y: 0.0, z: 0.0 }, Vec3 { x: 0.0, y: 4.0, z: 0.0 }];
        let (_, _, half_w, half_h) = fit_framing(&points, home());
        assert!(half_w > 0.5 && half_h > 0.5, "real extents");
    }

    #[test]
    fn rest_view_applies_custom_in_degrees() {
        let custom = CustomView { azimuth: 30.0, elevation: 0.0, zoom: 1.5, pan_x: 0.0, pan_z: 0.0 };
        let rest = rest_view(home(), Some(custom));
        assert!((rest.azimuth - 75.0 * DEG).abs() < 1e-9, "azimuth adds in degrees");
        assert!((rest.zoom - 1.5).abs() < 1e-9);
        // Elevation clamps into the drag range.
        let high =
            rest_view(home(), Some(CustomView { azimuth: 0.0, elevation: 80.0, zoom: 1.0, pan_x: 0.0, pan_z: 0.0 }));
        assert!(high.elevation <= MAX_ELEVATION + 1e-9);
    }

    #[test]
    fn rest_target_clamps_the_pan() {
        let base = Vec3 { x: 1.0, y: 0.0, z: 2.0 };
        let custom = CustomView { azimuth: 0.0, elevation: 0.0, zoom: 1.0, pan_x: 99.0, pan_z: 0.0 };
        let target = rest_target(base, home().azimuth, Some(custom), 0.0, 0.0);
        let (right, _) = ground_axes(home().azimuth);
        let offset = target.sub(base).dot(right);
        assert!(offset <= PAN_LIMIT + 1e-9, "the pan clamps: {offset}");
    }

    #[test]
    fn settle_zero_weight_is_the_rest_pose() {
        let (view, pan_x, pan_z) = settle_view(home(), None, 0.0, 100.0);
        assert_eq!(view, home());
        assert_eq!(pan_x, 0.0);
        assert_eq!(pan_z, 0.0);
    }

    #[test]
    fn motion_weight_ramps_only_when_still() {
        let rising = step_motion_weight(0.5, true, true, 1.0);
        assert!(rising > 0.5);
        let frozen = step_motion_weight(0.5, true, false, 1.0);
        assert_eq!(frozen, 0.0, "a drag zeroes the weight");
        let falling = step_motion_weight(0.5, false, true, 1.0);
        assert!(falling < 0.5);
    }
}
