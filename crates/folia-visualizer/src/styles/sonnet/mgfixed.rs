// Original sonnet/sonnetFixedGeoVariants.ts: seed-driven fixed-geometry compositions for the
// fixedGeo layer. Fixed geometry counter-rotates against the camera, so these pieces read as
// stable print blocks (solid fill + hollow outline + hatching) behind the text.

use super::mgart::Graphics;
use super::mghud::mix_seed;

pub const FIXED_GEO_VARIANT_COUNT: u32 = 8;

/// resolveSonnetFixedGeoVariant — seeded pick, independent stream from the chaos variant.
pub fn fixed_geo_variant(seed: u32) -> u32 {
    mix_seed(seed, 0x85ebca6b) % FIXED_GEO_VARIANT_COUNT
}

/// The hatch patch of the original is diagonal strokes clipped by a static rect mask. Tessellated
/// geometry has no masks, so the 45-degree strokes are clipped analytically: a stroke runs from
/// (x+i, y) to (x+i+h, y+h), parametrically P(t) = (x+i+t, y+t) for t in [0, h], and the rect
/// constraint trims t to [max(0, -i), min(h, w-i)].
fn add_hatching(g: &mut Graphics, primary: [f32; 3], x: f32, y: f32, w: f32, h: f32, spacing: f32) {
    let mut i = -w;
    while i < w + h {
        let lo = 0.0f32.max(-i);
        let hi = h.min(w - i);
        if lo < hi {
            g.line(x + i + lo, y + lo, x + i + hi, y + hi, primary, 1.0, 0.15);
        }
        i += spacing;
    }
}

/// buildSonnetFixedGeo — the whole composition tessellated into one mesh. The original splits
/// the hatches onto separate AnimatedGraphics parts so they can grow on their own stagger
/// schedule; the growth animation is a later batch, so the parts are merged here.
pub fn draw_fixed_geo(g: &mut Graphics, variant: u32, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let accent = if seed % 2 == 0 { secondary } else { primary };
    match variant % FIXED_GEO_VARIANT_COUNT {
        1 => twin_pillars(g, radius, primary, accent),
        2 => disc_ring(g, radius, primary, accent),
        3 => diamond_pair(g, radius, seed, primary, accent),
        4 => stripe_stack(g, radius, seed, primary, accent),
        5 => corner_els(g, radius, seed, primary, accent),
        6 => twin_wedges(g, radius, seed, primary, accent),
        7 => cross_ring(g, radius, seed, primary, accent),
        _ => classic_blocks(g, radius, primary),
    }
}

/// Variant 0: the original solid block + hollow frame + hatch patch trio.
fn classic_blocks(g: &mut Graphics, r: f32, primary: [f32; 3]) {
    g.rect_fill(-r * 0.4, -r * 0.2, r * 0.6, r * 0.15, primary, 0.7);
    g.rect_stroke(-r * 0.1, r * 0.1, r * 0.5, r * 0.3, primary, 2.0, 0.6);
    add_hatching(g, primary, -r * 0.3, -r * 0.4, r * 0.4, r * 0.25, 6.0);
}

/// Variant 1: one solid pillar beside a taller hollow frame, hatch strip between.
fn twin_pillars(g: &mut Graphics, r: f32, primary: [f32; 3], accent: [f32; 3]) {
    g.rect_fill(-r * 0.34, -r * 0.28, r * 0.12, r * 0.56, accent, 0.65);
    g.rect_fill(-r * 0.34 + r * 0.035, -r * 0.28 + r * 0.035, r * 0.05, r * 0.49, primary, 0.35);
    g.rect_stroke(r * 0.06, -r * 0.34, r * 0.28, r * 0.68, primary, 2.0, 0.6);
    g.rect_stroke(r * 0.06 + r * 0.04, -r * 0.34 + r * 0.04, r * 0.2, r * 0.6, primary, 1.0, 0.3);
    add_hatching(g, primary, -r * 0.14, -r * 0.2, r * 0.12, r * 0.4, 5.0);
}

/// Variant 2: solid disc paired with a concentric hollow ring and a hatch chord.
fn disc_ring(g: &mut Graphics, r: f32, primary: [f32; 3], accent: [f32; 3]) {
    g.circle_fill(-r * 0.2, r * 0.12, r * 0.15, accent, 0.7);
    g.circle_fill(-r * 0.2, r * 0.12, r * 0.06, primary, 0.5);
    g.circle_stroke(r * 0.14, -r * 0.06, r * 0.3, primary, 2.0, 0.6);
    g.circle_stroke(r * 0.14, -r * 0.06, r * 0.22, primary, 1.0, 0.3);
    add_hatching(g, primary, r * 0.02, -r * 0.14, r * 0.24, r * 0.16, 5.0);
}

/// Variant 3: large hollow diamond with a small solid companion diamond.
fn diamond_pair(g: &mut Graphics, r: f32, seed: u32, primary: [f32; 3], accent: [f32; 3]) {
    let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    let dr = r * 0.3;
    let cx = -r * 0.08 * direction;
    g.move_to(cx, -dr)
        .line_to(cx + dr, 0.0)
        .line_to(cx, dr)
        .line_to(cx - dr, 0.0)
        .line_to(cx, -dr)
        .stroke(primary, 2.0, 0.6);
    g.move_to(cx, -dr * 0.7)
        .line_to(cx + dr * 0.7, 0.0)
        .line_to(cx, dr * 0.7)
        .line_to(cx - dr * 0.7, 0.0)
        .line_to(cx, -dr * 0.7)
        .stroke(primary, 1.0, 0.3);
    let sr = r * 0.11;
    let sx = r * 0.3 * direction;
    let sy = -r * 0.2;
    g.move_to(sx, sy - sr)
        .line_to(sx + sr, sy)
        .line_to(sx, sy + sr)
        .line_to(sx - sr, sy)
        .line_to(sx, sy - sr)
        .fill(accent, 0.7);
    add_hatching(g, primary, sx - sr * 0.8, r * 0.16, sr * 1.6, sr * 1.2, 4.0);
}

/// Variant 4: staggered horizontal stripe stack (solid / hollow / thin accent).
fn stripe_stack(g: &mut Graphics, r: f32, seed: u32, primary: [f32; 3], accent: [f32; 3]) {
    let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    g.rect_fill(-r * 0.36 * direction - r * 0.2, -r * 0.26, r * 0.56, r * 0.09, accent, 0.7);
    g.rect_stroke(-r * 0.28, -r * 0.06, r * 0.56, r * 0.16, primary, 2.0, 0.6);
    g.rect_fill(-r * 0.2 * direction, r * 0.2, r * 0.4, r * 0.045, primary, 0.5);
    add_hatching(g, primary, r * 0.26 * direction, -r * 0.3, r * 0.12, r * 0.6, 5.0);
}

/// Variant 5: two thick corner Ls on a diagonal plus a hollow center square.
fn corner_els(g: &mut Graphics, r: f32, seed: u32, primary: [f32; 3], accent: [f32; 3]) {
    let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    let arm = r * 0.24;
    let thick = r * 0.07;
    let x1 = -r * 0.3 * direction;
    let y1 = -r * 0.24;
    g.rect_fill(x1 - if direction < 0.0 { arm } else { 0.0 }, y1, arm, thick, accent, 0.7);
    g.rect_fill(if direction < 0.0 { x1 - arm } else { x1 }, y1, thick, arm, accent, 0.7);
    let x2 = r * 0.3 * direction;
    let y2 = r * 0.24;
    g.rect_fill(if direction < 0.0 { x2 } else { x2 - arm }, y2 - thick, arm, thick, primary, 0.55);
    g.rect_fill(if direction < 0.0 { x2 + arm - thick } else { x2 - thick }, y2 - arm, thick, arm, primary, 0.55);
    g.rect_stroke(-r * 0.13, -r * 0.13, r * 0.26, r * 0.26, primary, 2.0, 0.6);
    add_hatching(g, primary, -r * 0.09 * direction, r * 0.02, r * 0.16, r * 0.1, 4.0);
}

/// Variant 6: solid upward wedge against a hollow downward wedge.
fn twin_wedges(g: &mut Graphics, r: f32, seed: u32, primary: [f32; 3], accent: [f32; 3]) {
    let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    let wx = -r * 0.14 * direction;
    g.move_to(wx, -r * 0.3)
        .line_to(wx + r * 0.24, r * 0.02)
        .line_to(wx - r * 0.24, r * 0.02)
        .line_to(wx, -r * 0.3)
        .fill(accent, 0.6);
    let hx = r * 0.16 * direction;
    g.move_to(hx, r * 0.3)
        .line_to(hx + r * 0.24, -r * 0.02)
        .line_to(hx - r * 0.24, -r * 0.02)
        .line_to(hx, r * 0.3)
        .stroke(primary, 2.0, 0.6);
    g.move_to(hx, r * 0.2)
        .line_to(hx + r * 0.15, 0.0)
        .line_to(hx - r * 0.15, 0.0)
        .line_to(hx, r * 0.2)
        .stroke(primary, 1.0, 0.3);
    add_hatching(g, primary, -r * 0.3 * direction - r * 0.05, r * 0.1, r * 0.2, r * 0.18, 5.0);
}

/// Variant 7: solid plus mark centered inside a hollow ring with a hatch square.
fn cross_ring(g: &mut Graphics, r: f32, seed: u32, primary: [f32; 3], accent: [f32; 3]) {
    let cx = (seed % 3) as f32 - 1.0;
    let cx = cx * r * 0.08;
    let arm = r * 0.17;
    let thick = r * 0.075;
    g.rect_fill(cx - arm, -thick / 2.0, arm * 2.0, thick, accent, 0.7);
    g.rect_fill(cx - thick / 2.0, -arm, thick, arm * 2.0, accent, 0.7);
    g.circle_stroke(cx, 0.0, r * 0.3, primary, 2.0, 0.6);
    g.circle_stroke(cx, 0.0, r * 0.36, primary, 1.0, 0.25);
    add_hatching(g, primary, cx + r * 0.18, r * 0.14, r * 0.16, r * 0.16, 4.0);
}
