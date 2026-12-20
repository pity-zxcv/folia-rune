// Original pendoloDialProjection.ts: the dial's tilt and hub-view homographies.
// Points on the dial plane (CSS px relative to the wheel centre) map to the screen through a
// 3x3 homography; layers above the plane lift along the projection's lift vector. The mirror
// flips the plane first. At zero tilt the matrix is the identity and every consumer can take
// its old affine path.

/// The tilt angle's adjustable range in degrees; beyond it the dial thins to a line and the far
/// side crosses the eye.
pub const TILT_LIMIT_DEG: f32 = 70.0;

/// The eye's distance in units of the viewport's long edge; 1.2 reads like CSS `perspective`.
const PERSPECTIVE_FACTOR: f32 = 1.2;

#[derive(Clone)]
pub struct DialProjection {
    /// Row-major 3x3: `[x', y', w] = M · [x, y, 1]`; the screen point (still hub-relative) is `(x'/w, y'/w)`.
    pub matrix: [f32; 9],
    /// Whether the tilt is zero (mirroring does not count): the perspective division is then
    /// constantly 1 and consumers may draw affinely.
    pub flat: bool,
    /// Layered parallax: the homogeneous extra `[x', y', w]` of a point raised 1px toward the
    /// viewer — the tilted dial normal's viewer-facing direction (its w already divided by the
    /// focal distance). Flat it is `(0, 0, -1/f)`.
    pub lift: [f32; 3],
    /// `1 / focal`: a layer raised h first shrinks inside the plane by `1 - h/f`; flat this
    /// exactly cancels the perspective magnification.
    pub inv_focal: f32,
}

/// Tilt alone (no mirroring). Positive `tilt_deg` sends the side above the tilt axis into the
/// screen; `axis_deg` is the axis direction on screen, 0 horizontal (pitch), 90 vertical (yaw).
pub fn tilt_projection(tilt_deg: f32, axis_deg: f32, viewport_width: f32, viewport_height: f32) -> DialProjection {
    let mut matrix = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let focal = PERSPECTIVE_FACTOR * viewport_width.max(viewport_height).max(1.0);
    if tilt_deg == 0.0 {
        return DialProjection { matrix, flat: true, lift: [0.0, 0.0, -1.0 / focal], inv_focal: 1.0 / focal };
    }
    let theta = tilt_deg.clamp(-TILT_LIMIT_DEG, TILT_LIMIT_DEG).to_radians();
    let phi = axis_deg.to_radians();
    let ux = phi.cos();
    let uy = phi.sin();
    let cos = theta.cos();
    let sin = theta.sin();
    // Rodrigues: a plane point p rotated by θ about u: xy = p·cosθ + u(u·p)(1−cosθ),
    // depth z = (uy·x − ux·y)·sinθ (positive away from the viewer). Perspective:
    // screen = xy · f / (f + z), homogeneous third row z/f + 1.
    let k = 1.0 - cos;
    matrix[0] = cos + ux * ux * k;
    matrix[1] = ux * uy * k;
    matrix[3] = ux * uy * k;
    matrix[4] = cos + uy * uy * k;
    matrix[6] = (uy * sin) / focal;
    matrix[7] = (-ux * sin) / focal;
    // The same rotation carries the normal (0,0,1) to (−uy·sinθ, ux·sinθ, cosθ); negated toward
    // the viewer. Raised layers shift toward the dial's far side, matching real 3D occlusion.
    DialProjection { matrix, flat: false, lift: [uy * sin, -ux * sin, -cos / focal], inv_focal: 1.0 / focal }
}

/// The hub-view camera height / back-distance adjustable range, in wheel radii.
pub const HUB_VIEW_HEIGHT_MIN: f32 = 0.4;
pub const HUB_VIEW_HEIGHT_MAX: f32 = 3.0;
// A back distance under 0 puts the camera straight above the hub with the arc's ends against the
// camera plane; a little distance plus the end fade keeps them readable.
pub const HUB_VIEW_BACK_MIN: f32 = 0.2;
pub const HUB_VIEW_BACK_MAX: f32 = 3.0;

/// The hub view's focal in viewport long edges: wider than the tilt's 1.2 so the lyric lines at
/// the sides still enter the frame.
const HUB_VIEW_FOCAL_FACTOR: f32 = 0.75;
/// Where the focal line lands on screen as a share of the viewport: slightly high, so the near
/// gears keep the lower half.
const HUB_VIEW_TARGET_X: f32 = 0.5;
const HUB_VIEW_TARGET_Y: f32 = 0.42;

/// Hub view: the camera steps back from the wheel centre against the pointer by `back_px` and up
/// by `height_px`, looking across the hub at the focal line (`target_px` out along the pointer);
/// `side` is the pointer's direction (1 rightward, −1 mirrored). Points are hub-relative screen
/// layout coordinates. The focal line projects to a fixed viewport point. Height enters linearly,
/// so layers simply add `h · lift` without the `1 − h/f` shrink (`inv_focal` is 0). Points with
/// `w ≤ 0` are behind the camera; shaders clip them in homogeneous space.
#[allow(clippy::too_many_arguments)]
pub fn hub_view_projection(
    height_px: f32,
    back_px: f32,
    target_px: f32,
    side: f32,
    hub_x: f32,
    hub_y: f32,
    viewport_width: f32,
    viewport_height: f32,
) -> DialProjection {
    let s = side;
    let h = height_px.max(1.0);
    let b = back_px.max(0.0);
    let d = target_px.max(1.0);
    let dc = d + b;
    let l2 = dc * dc + h * h;
    let l = l2.sqrt();
    let focal = HUB_VIEW_FOCAL_FACTOR * viewport_width.max(viewport_height).max(1.0);
    // The focal line's on-screen position relative to the hub.
    let sx = viewport_width * HUB_VIEW_TARGET_X - hub_x;
    let sy = viewport_height * HUB_VIEW_TARGET_Y - hub_y;
    // w = forward / L; x' = F·right/L + sx·w; y' = −F·up/L + sy·w
    let w0 = (s * dc) / l2;
    let wc = (dc * b + h * h) / l2;
    let matrix = [
        sx * w0,
        (focal * s) / l,
        sx * wc,
        (-focal * s * h) / l2 + sy * w0,
        0.0,
        (focal * d * h) / l2 + sy * wc,
        w0,
        0.0,
        wc,
    ];
    let lw = -h / l2;
    DialProjection { matrix, flat: false, lift: [sx * lw, (-focal * dc) / l2 + sy * lw, lw], inv_focal: 0.0 }
}

/// The dial's own projection: mirrored first (the plane flips horizontally), then tilted.
pub fn mirror_dial_projection(tilt: &DialProjection, mirror: bool) -> DialProjection {
    if !mirror {
        return tilt.clone();
    }
    let m = tilt.matrix;
    // M · diag(−1, 1, 1): the first column negated.
    DialProjection {
        matrix: [-m[0], m[1], m[2], -m[3], m[4], m[5], -m[6], m[7], m[8]],
        flat: tilt.flat,
        lift: tilt.lift,
        inv_focal: tilt.inv_focal,
    }
}

/// Layered parallax: the projection of a layer raised `height_px` toward the viewer. Inside the
/// plane it first shrinks by `1 − h/f`, then adds the lift share; flat, `w = 1 − h/f` exactly
/// cancels the shrink and the layer coincides with height 0, so layers only part under tilt.
pub fn layer_projection(projection: &DialProjection, height_px: f32) -> DialProjection {
    if projection.flat || height_px == 0.0 {
        return projection.clone();
    }
    let m = projection.matrix;
    let shrink = 1.0 - height_px * projection.inv_focal;
    let [lx, ly, lw] = projection.lift;
    DialProjection {
        matrix: [
            m[0] * shrink,
            m[1] * shrink,
            m[2] + height_px * lx,
            m[3] * shrink,
            m[4] * shrink,
            m[5] + height_px * ly,
            m[6] * shrink,
            m[7] * shrink,
            m[8] + height_px * lw,
        ],
        ..projection.clone()
    }
}

/// Projects a hub-relative point onto the screen (still hub-relative); `depth_scale` is the
/// perspective magnification there (nearer larger).
pub fn project_point(projection: &DialProjection, x: f32, y: f32) -> (f32, f32, f32) {
    let m = projection.matrix;
    let w = m[6] * x + m[7] * y + m[8];
    let safe_w = if w > 1e-3 { w } else { 1e-3 };
    ((m[0] * x + m[1] * y + m[2]) / safe_w, (m[3] * x + m[4] * y + m[5]) / safe_w, 1.0 / safe_w)
}

/// 3x3 inverse (row-major), for the centre gradient tracing screen pixels back onto the dial
/// plane; singular matrices invert to the identity.
pub fn invert_matrix(m: &[f32; 9]) -> [f32; 9] {
    let [a, b, c, d, e, f, g, h, i] = *m;
    let ca = e * i - f * h;
    let cb = -(d * i - f * g);
    let cc = d * h - e * g;
    let det = a * ca + b * cb + c * cc;
    if det.abs() < 1e-9 {
        return [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    }
    let inv = 1.0 / det;
    [
        ca * inv,
        -(b * i - c * h) * inv,
        (b * f - c * e) * inv,
        cb * inv,
        (a * i - c * g) * inv,
        -(a * f - c * d) * inv,
        cc * inv,
        -(a * h - b * g) * inv,
        (a * e - b * d) * inv,
    ]
}
