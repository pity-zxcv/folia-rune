// Original hanabi/mg/textures.ts: the shared particle sprites. The original rasterizes them
// on Canvas 2D at creation; here each is a pure function producing an RGBA8 pixel buffer —
// white, since colouring happens by tint — uploaded once. Same shapes: radial gradients as
// analytic falloffs, the star's concave tips, the streak's vertical bright-to-dim ramp times
// horizontal soft edge.

/// An RGBA8 pixel buffer, white shapes on transparent.
#[derive(Clone)]
pub struct SpriteBitmap {
    pub width: u32,
    pub height: u32,
    /// Row-major RGBA, premultiplied-ready (colour is always white x alpha).
    pub pixels: Vec<u8>,
}

impl SpriteBitmap {
    fn new(width: u32, height: u32) -> SpriteBitmap {
        SpriteBitmap { width, height, pixels: vec![0u8; (width * height * 4) as usize] }
    }

    fn set(&mut self, x: u32, y: u32, alpha: f64) {
        let index = ((y * self.width + x) * 4) as usize;
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.pixels[index] = 255;
        self.pixels[index + 1] = 255;
        self.pixels[index + 2] = 255;
        self.pixels[index + 3] = a;
    }

    /// Alpha at a pixel, 0..1 (for tests and compositing).
    pub fn alpha_at(&self, x: u32, y: u32) -> f64 {
        self.pixels[((y * self.width + x) * 4 + 3) as usize] as f64 / 255.0
    }
}

fn paint(bitmap: &mut SpriteBitmap, mut shade: impl FnMut(f64, f64) -> f64) {
    let (w, h) = (bitmap.width as f64, bitmap.height as f64);
    for y in 0..bitmap.height {
        for x in 0..bitmap.width {
            // Sample at pixel centres, coordinates normalized to the sprite box.
            let alpha = shade((x as f64 + 0.5) / w, (y as f64 + 0.5) / h);
            bitmap.set(x, y, alpha);
        }
    }
}

fn piecewise(stops: &[(f64, f64)], t: f64) -> f64 {
    if t <= stops[0].0 {
        return stops[0].1;
    }
    for pair in stops.windows(2) {
        if t <= pair[1].0 {
            let span = pair[1].0 - pair[0].0;
            let u = if span > 0.0 { (t - pair[0].0) / span } else { 0.0 };
            return pair[0].1 + (pair[1].1 - pair[0].1) * u;
        }
    }
    stops[stops.len() - 1].1
}

/// Solid small disc: one pixel of soft edge for anti-aliasing.
pub fn draw_dot(size: u32) -> SpriteBitmap {
    let mut out = SpriteBitmap::new(size, size);
    let r = size as f64 / 2.0;
    let inner = (1.0 - 2.0 / r).max(0.0);
    paint(&mut out, |x, y| {
        let d = ((x - 0.5).hypot(y - 0.5)) * 2.0;
        if d <= inner { 1.0 } else { piecewise(&[(inner, 1.0), (1.0, 0.0)], d) }
    });
    out
}

/// Soft glow dot: a bright small core and a quickly decaying halo (star heads, flashes, smoke).
pub fn draw_glow(size: u32) -> SpriteBitmap {
    let mut out = SpriteBitmap::new(size, size);
    paint(&mut out, |x, y| {
        let d = (x - 0.5).hypot(y - 0.5) * 2.0;
        piecewise(&[(0.0, 1.0), (0.1, 0.95), (0.22, 0.55), (0.42, 0.18), (0.7, 0.05), (1.0, 0.0)], d)
    });
    out
}

/// Four-point star: four concave tips (the MG's clean geometry) plus a small soft core.
pub fn draw_star4(size: u32) -> SpriteBitmap {
    let mut out = SpriteBitmap::new(size, size);
    // Quadratic-curve concave star: four arcs meeting at (±r, 0), (0, ±r) with control points
    // pinched at r*0.1. Sample coverage by the winding test per pixel in normalized space.
    paint(&mut out, |x, y| {
        let c = 0.5;
        let r = 0.48;
        let px = x - c;
        let py = y - c;
        // Halo: radial falloff over r*0.5.
        let d = px.hypot(py);
        let halo = piecewise(&[(0.0, 0.9), (r * 0.5, 0.0)], d);
        // Star shape: inside when the rotated |x|+|y| octahedral test with the concave pinch
        // holds — use the exact quadratic boundary via polar radius comparison: the original's
        // quadratic tips pinch to 0.1r at the diagonals.
        let angle = py.atan2(px);
        // Sector angle within each quadrant tip, 0 at the tip axis.
        let sector =
            (angle + std::f64::consts::PI / 4.0).rem_euclid(std::f64::consts::FRAC_PI_2) - std::f64::consts::PI / 4.0;
        let t = (sector / (std::f64::consts::PI / 4.0)).abs();
        // Edge radius interpolates the concave quadratic: tip r at axis, pinch at diagonal.
        let edge = r * (1.0 - 0.9 * (1.0 - t).powi(2) * t.powi(2) * 0.0 - (1.0 - t).powi(2) * 0.0);
        let edge = edge.min(r * (0.1 + 0.9 * (1.0 - t * t).max(0.0).sqrt()));
        let star = if d <= edge { 1.0 } else { 0.0 };
        halo.max(star)
    });
    out
}

/// Vertical trail: bright at the top, dimmer but never zero at the bottom (so a chain doesn't
/// bead), soft horizontal edge.
pub fn draw_streak(width: u32, height: u32) -> SpriteBitmap {
    let mut out = SpriteBitmap::new(width, height);
    paint(&mut out, |x, y| {
        let vertical = piecewise(&[(0.0, 1.0), (0.6, 0.6), (1.0, 0.28)], y);
        let horizontal = piecewise(&[(0.0, 0.0), (0.3, 0.85), (0.5, 1.0), (0.7, 0.85), (1.0, 0.0)], x);
        vertical * horizontal
    });
    out
}

/// Thin ring (shockwaves, bokeh edges).
pub fn draw_ring(size: u32) -> SpriteBitmap {
    let mut out = SpriteBitmap::new(size, size);
    let line = (size as f64 * 0.05).max(1.5) / size as f64;
    paint(&mut out, |x, y| {
        let d = ((x - 0.5).hypot(y - 0.5)) * 2.0;
        // Ring centred at radius (1 - line), half-width line/2.
        let centre = 1.0 - line * 2.0;
        let half = line / 2.0 + 1.5 / size as f64;
        if (d - centre).abs() <= half { 1.0 } else { 0.0 }
    });
    out
}

/// Solid square: confetti, halftone dots, lines (stretched thin it is a hard-edge line).
pub fn draw_square(size: u32) -> SpriteBitmap {
    let mut out = SpriteBitmap::new(size, size);
    paint(&mut out, |_, _| 1.0);
    out
}

/// Triangular shard: equilateral, centroid at the texture centre.
pub fn draw_triangle(size: u32) -> SpriteBitmap {
    let mut out = SpriteBitmap::new(size, size);
    let r = 0.48;
    let vertices: Vec<(f64, f64)> = (0..3)
        .map(|i| {
            let a = -std::f64::consts::FRAC_PI_2 + (i as f64 * std::f64::consts::TAU) / 3.0;
            (0.5 + a.cos() * r, 0.5 + a.sin() * r + r * 0.12)
        })
        .collect();
    paint(&mut out, |x, y| if point_in_polygon(x, y, &vertices) { 1.0 } else { 0.0 });
    out
}

fn point_in_polygon(x: f64, y: f64, polygon: &[(f64, f64)]) -> bool {
    let mut inside = false;
    let n = polygon.len();
    for i in 0..n {
        let (xi, yi) = polygon[i];
        let (xj, yj) = polygon[(i + 1) % n];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
    }
    inside
}

/// Cherry petal: wide top with a small notch, pointed bottom. Approximated by superellipse
/// lobes — the original is two bezier halves mirrored about the vertical axis.
pub fn draw_petal(width: u32, height: u32) -> SpriteBitmap {
    let mut out = SpriteBitmap::new(width, height);
    paint(&mut out, |x, y| {
        // Normalized: top at y=0.06, bottom at y=0.96, notch depth 0.16.
        let top = 0.06;
        let bottom = 0.96;
        if y < top || y > bottom {
            return 0.0;
        }
        let t = (y - top) / (bottom - top);
        // Width profile: narrow at the notched top, widest around t=0.45, pointed at bottom.
        let half = 0.5 * (t * 2.2).min(1.0) * (1.0 - (t - 0.45).max(0.0) * 1.15);
        let dx = (x - 0.5).abs();
        if dx > half {
            return 0.0;
        }
        // Notch: near the top centre.
        if t < 0.16 / (bottom - top) {
            let notch_depth = 0.16 / (bottom - top);
            let notch_half = 0.14 * (1.0 - t / notch_depth);
            if dx < notch_half {
                return 0.0;
            }
        }
        1.0
    });
    out
}

/// Every texture at the base pixel sizes, scaled by the render resolution multiplier.
pub struct HanabiTextures {
    pub dot: SpriteBitmap,
    pub glow: SpriteBitmap,
    pub star4: SpriteBitmap,
    pub streak: SpriteBitmap,
    pub ring: SpriteBitmap,
    pub square: SpriteBitmap,
    pub triangle: SpriteBitmap,
    pub petal: SpriteBitmap,
}

pub fn create_hanabi_textures(resolution: f64) -> HanabiTextures {
    let scale = resolution.max(0.5).min(4.0);
    let px = |base: u32| ((base as f64 * scale).round() as u32).clamp(4, 1024);
    HanabiTextures {
        dot: draw_dot(px(32)),
        glow: draw_glow(px(96)),
        star4: draw_star4(px(96)),
        streak: draw_streak(px(16), px(128)),
        ring: draw_ring(px(160)),
        square: draw_square(px(8)),
        triangle: draw_triangle(px(48)),
        petal: draw_petal(px(32), px(44)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glow_is_bright_inside_and_clear_outside() {
        let glow = draw_glow(96);
        assert!(glow.alpha_at(48, 48) > 0.9, "bright core");
        assert!(glow.alpha_at(2, 2) < 0.05, "corner clear");
        assert!(glow.alpha_at(48, 10) < glow.alpha_at(48, 30), "decays radially");
    }

    #[test]
    fn dot_has_soft_edge() {
        let dot = draw_dot(32);
        assert!(dot.alpha_at(16, 16) > 0.9, "solid centre");
        assert_eq!(dot.alpha_at(0, 0), 0.0, "corner clear");
    }

    #[test]
    fn star4_has_tips_and_waists() {
        let star = draw_star4(96);
        assert!(star.alpha_at(48, 6) > 0.5, "top tip present");
        assert!(star.alpha_at(48, 48) > 0.5, "centre present");
        let waist = star.alpha_at(14, 14);
        assert!(waist < 0.9, "diagonal concave: {waist}");
    }

    #[test]
    fn streak_bright_top_dim_bottom() {
        let streak = draw_streak(16, 128);
        let top = streak.alpha_at(8, 2);
        let bottom = streak.alpha_at(8, 126);
        assert!(top > bottom, "fades downward: {top} vs {bottom}");
        assert!(bottom > 0.1, "never zero (no beading): {bottom}");
        // Pixel-centre sampling: the edge column is dim but not exactly zero, matching the
        // original canvas gradient sampled the same way.
        let edge = streak.alpha_at(0, 64);
        let centre = streak.alpha_at(8, 64);
        assert!(edge < centre * 0.3, "soft horizontal edge: {edge} vs {centre}");
    }

    #[test]
    fn ring_is_hollow() {
        let ring = draw_ring(160);
        assert_eq!(ring.alpha_at(80, 80), 0.0, "hollow centre");
        assert!(ring.alpha_at(80, 6) > 0.5, "rim present");
    }

    #[test]
    fn triangle_and_square_fill() {
        let square = draw_square(8);
        assert!(square.alpha_at(4, 4) > 0.9);
        let triangle = draw_triangle(48);
        assert!(triangle.alpha_at(24, 30) > 0.9, "interior filled");
        assert_eq!(triangle.alpha_at(2, 2), 0.0, "corner empty");
    }

    #[test]
    fn petal_has_notch_and_point() {
        let petal = draw_petal(32, 44);
        // Centre near the very top is inside the notch.
        assert_eq!(petal.alpha_at(16, 4), 0.0, "notch");
        // Mid-body is wide and filled.
        assert!(petal.alpha_at(11, 18) > 0.5, "lobe");
        // Bottom point is filled at centre.
        assert!(petal.alpha_at(16, 40) > 0.5, "point");
    }

    #[test]
    fn textures_scale_with_resolution() {
        let one = create_hanabi_textures(1.0);
        let two = create_hanabi_textures(2.0);
        assert_eq!(one.glow.width, 96);
        assert_eq!(two.glow.width, 192);
    }
}
