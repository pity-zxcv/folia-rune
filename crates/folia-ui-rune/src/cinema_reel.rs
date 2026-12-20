//! The reel's light and the runtime's remaining pure math, ported from Electron
//! `cinemaReel.ts`, `cinemaCamera.ts` and `cinemaAnchors.ts`: what light a picture
//! throws into the hall (the average colours of its thirds, saturation-lifted),
//! the leader fallback grey, the seat-view fit, and the screen's surface corners.

use crate::cinema::{SCREEN_CENTER_Y, SCREEN_HEIGHT, SCREEN_WIDTH};

pub const SAMPLE_WIDTH: usize = 24;
pub const SAMPLE_HEIGHT: usize = 8;

/// sRGB 8-bit channel to linear, the sRGB EOTF as three.js `setRGB(…, SRGBColorSpace)` applies it.
fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// `asLight`: lifts the saturation a little and keeps very dark covers from going out
/// entirely. Input is the 0..255 average of one third; output is linear rgb.
pub fn as_light(r: f64, g: f64, b: f64) -> [f64; 3] {
    let mut color = [
        srgb_to_linear(r / 255.0),
        srgb_to_linear(g / 255.0),
        srgb_to_linear(b / 255.0),
    ];
    let luminance = 0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2];
    for channel in &mut color {
        *channel = (luminance + (*channel - luminance) * 1.3).max(0.0);
    }
    if luminance < 0.05 {
        let k = (0.05 / luminance.max(0.004)).sqrt();
        for channel in &mut color {
            *channel *= k;
        }
    }
    color
}

/// `thirdColors`: the light a picture throws, as the average colours of its left, middle
/// and right thirds. `pixels` is the 24×8 RGBA sample (row-major, 4 bytes per pixel) —
/// the surface layer produces it exactly as the original draws the cover onto a 24×8
/// canvas. Averages are taken in sRGB space, then linearized and lifted per third.
pub fn third_colors(pixels: &[u8]) -> [[f64; 3]; 3] {
    assert_eq!(pixels.len(), SAMPLE_WIDTH * SAMPLE_HEIGHT * 4);
    let third = SAMPLE_WIDTH / 3;
    let mut sums = [[0.0f64; 3]; 3];
    for y in 0..SAMPLE_HEIGHT {
        for x in 0..SAMPLE_WIDTH {
            let index = (y * SAMPLE_WIDTH + x) * 4;
            let sum = &mut sums[(x / third).min(2)];
            sum[0] += pixels[index] as f64;
            sum[1] += pixels[index + 1] as f64;
            sum[2] += pixels[index + 2] as f64;
        }
    }
    let count = (third * SAMPLE_HEIGHT) as f64;
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        out[i] = as_light(sums[i][0] / count, sums[i][1] / count, sums[i][2] / count);
    }
    out
}

/// `greyColors`: the leader's light — a soft warm grey with nothing on the film.
pub fn grey_colors() -> [[f64; 3]; 3] {
    [
        as_light(120.0, 116.0, 110.0),
        as_light(128.0, 124.0, 118.0),
        as_light(120.0, 116.0, 110.0),
    ]
}

/// A seated view: about 70 degrees across, the screen and some of the hall round it.
pub const SEAT_HALF_TAN: f64 = 0.7;

/// `fitView`: the vertical fov for a horizontal half-width tangent, capped for tall windows.
pub fn fit_fov(aspect: f64) -> f64 {
    (2.0 * (SEAT_HALF_TAN / aspect).min(0.78).atan()).to_degrees()
}

/// `SURFACE_Z`: the picture plane sits a hair in front of the screen mesh.
pub const SURFACE_Z: f64 = 0.02;

/// `SCREEN_CORNERS`: the picture area of the screen — top-left, top-right,
/// bottom-right, bottom-left — handed to the host each frame for the lyric surface.
pub fn screen_corners() -> [[f64; 3]; 4] {
    [
        [-SCREEN_WIDTH / 2.0, SCREEN_CENTER_Y + SCREEN_HEIGHT / 2.0, SURFACE_Z],
        [SCREEN_WIDTH / 2.0, SCREEN_CENTER_Y + SCREEN_HEIGHT / 2.0, SURFACE_Z],
        [SCREEN_WIDTH / 2.0, SCREEN_CENTER_Y - SCREEN_HEIGHT / 2.0, SURFACE_Z],
        [-SCREEN_WIDTH / 2.0, SCREEN_CENTER_Y - SCREEN_HEIGHT / 2.0, SURFACE_Z],
    ]
}


/// `projectQuad` in threeStage: the screen's four corners in surface pixels,
/// homogeneous — x/y are NOT divided by w (the surface placer does that downstream,
/// per the original's comment that behind-camera quads are still placed).
/// Uses the frame's view-projection matrix; x/y/w are unaffected by the z-range
/// difference between WebGL and WebGPU projections, so this matches exactly.
pub fn project_quad(
    corners: &[[f64; 3]; 4],
    view_proj: &crate::cinema_primitives::Mat4,
    width: f64,
    height: f64,
) -> [(f64, f64, f64); 4] {
    let m = view_proj;
    let mut out = [(0.0, 0.0, 0.0); 4];
    for (i, &[x, y, z]) in corners.iter().enumerate() {
        // Column-major transform: clip = view_proj * (x, y, z, 1).
        let cx = m[0] * x + m[4] * y + m[8] * z + m[12];
        let cy = m[1] * x + m[5] * y + m[9] * z + m[13];
        let cw = m[3] * x + m[7] * y + m[11] * z + m[15];
        out[i] = (((cx + cw) / 2.0) * width, ((cw - cy) / 2.0) * height, cw);
    }
    out
}

/// The lyric place rect inside the screen surface: centred two thirds.
pub const LYRIC_RECT: (f64, f64, f64, f64) = (1.0 / 6.0, 1.0 / 6.0, 2.0 / 3.0, 2.0 / 3.0);

/// `SAMPLE_SECONDS`: how often the screen's picture is sampled for the hall's light.
pub const SAMPLE_SECONDS: f64 = 0.25;

/// `coveOf` without the colour mixing helper: the share of the accent colour mixed into
/// the warm white (0.4) — the mixing itself is the host theme's job and already ported
/// with the visualizer's colour math; this is the ratio and the warm white constant.
pub const COVE_MIX: f64 = 0.4;
pub const WARM_WHITE: (u8, u8, u8) = (255, 214, 168);

/// `createLeaderReel`: what the screen shows with no cover — a soft warm radial gradient,
/// 64x64 RGBA. Exact port of the canvas gradient: radial (32,30,4)→(32,32,46),
/// #8a8478 at 0 to #4a4640 at 1, clamped at the rim.
pub fn leader_pixels() -> Vec<u8> {
    let mut out = vec![0u8; 64 * 64 * 4];
    let inner = (32.0f64, 30.0f64, 4.0f64);
    let outer = (32.0f64, 32.0f64, 46.0f64);
    let c0 = [0x8a as f64, 0x84 as f64, 0x78 as f64];
    let c1 = [0x4a as f64, 0x46 as f64, 0x40 as f64];
    for y in 0..64 {
        for x in 0..64 {
            // Canvas radial gradients: t solves |p - c(t)|² = r(t)² with c,r linear in t —
            // a quadratic, not a plain distance ratio (the centres drift 2px apart).
            let px = x as f64 + 0.5;
            let py = y as f64 + 0.5;
            let dx = px - inner.0;
            let dy = py - inner.1;
            // c(t) = (32, 30+2t), r(t) = 4+42t. Expand |p-c(t)|²=r(t)² into at²+bt+c=0.
            let cx1 = outer.0 - inner.0;
            let cy1 = outer.1 - inner.1;
            let rr = outer.2 - inner.2;
            let a = cx1 * cx1 + cy1 * cy1 - rr * rr;
            let b = 2.0 * (-dx * cx1 - dy * cy1 - inner.2 * rr);
            let c = dx * dx + dy * dy - inner.2 * inner.2;
            let disc = (b * b - 4.0 * a * c).max(0.0).sqrt();
            // The gradient cone reaches back from infinity: the larger root, clamped.
            let t0 = (-b + disc) / (2.0 * a);
            let t1 = (-b - disc) / (2.0 * a);
            let t = t0.max(t1).clamp(0.0, 1.0);
            let i = (y * 64 + x) * 4;
            for c in 0..3 {
                out[i + c] = (c0[c] + (c1[c] - c0[c]) * t).round() as u8;
            }
            out[i + 3] = 255;
        }
    }
    out
}
