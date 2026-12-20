// Original sonnetFrameDecor.ts: decorative open frames around a deterministic 40% subset of
// segments. Each frame traces its sides in with a growth animation, never fully closes at the
// corners, and finishes with a small floral/geometric ornament per corner. Unlike the baked
// meshes this one is re-tessellated per frame — the traced tips move with the progress.

use super::mgart::Graphics;
use super::motion::{clamp01, ease_elastic_out, ease_expo_out};

pub const FRAME_DECOR_PROBABILITY: f64 = 0.4;
pub const FRAME_DECOR_VARIANTS: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameDecorSpec {
    pub applied: bool,
    pub variant: u32,
}

/// resolveSonnetFrameDecorSpec: the deterministic per-segment choice so seeks and replays
/// keep the same frames — hash of text and offsets, low 10 bits gate, next bits the variant.
pub fn resolve_spec(text: &str, start_offset: usize, end_offset: usize) -> FrameDecorSpec {
    let hash = crate::seed_hash::hash_seed(&format!("{text}:{start_offset}:{end_offset}:frame-decor"));
    FrameDecorSpec {
        applied: (hash & 1023) as f64 / 1024.0 < FRAME_DECOR_PROBABILITY,
        variant: (hash >> 10) % FRAME_DECOR_VARIANTS,
    }
}

fn clamp(value: f64, min: f64, max: f64) -> f64 {
    value.clamp(min, max)
}

/// The static frame parameters, resolved once per segment at scene build.
#[derive(Debug, Clone, Copy)]
pub struct FrameDecor {
    pub variant: u32,
    pub half_w: f64,
    pub half_h: f64,
    pub corner_gap: f64,
    pub pad: f64,
    pub stroke_width: f64,
    pub dash: f64,
    pub start_time: f64,
    pub end_time: f64,
    /// The container anchor: the raw placement position (NOT the normal-offset text position)
    /// and rotation, exactly the original's container.position/rotation.
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
}

/// buildSonnetFrameDecor's geometry: padded box around the (quarter-turn-aware) measured text
/// block, corner gap proportional to the smaller half-extent. Timing rides the first glyph.
pub fn plan(
    variant: u32,
    font_size: f64,
    measured_width: f64,
    measured_height: f64,
    rotation: f64,
    shot_start: f64,
    shot_end: f64,
    first_glyph_start: f64,
    x: f64,
    y: f64,
) -> FrameDecor {
    let pad = clamp(font_size * 0.22, 8.0, 20.0);
    // resolveSonnetFrameLocalDimensions: odd quarter turns swap width and height.
    let quarter_turns = (rotation / std::f64::consts::FRAC_PI_2).round() as i64;
    let snapped = quarter_turns as f64 * std::f64::consts::FRAC_PI_2;
    let odd_quarter = (rotation - snapped).abs() < 1e-6 && quarter_turns % 2 != 0;
    let (width, height) =
        if odd_quarter { (measured_height, measured_width) } else { (measured_width, measured_height) };
    let half_w = width / 2.0 + pad;
    let half_h = height / 2.0 + pad;
    let corner_gap = clamp(half_w.min(half_h) * if variant == 1 { 0.42 } else { 0.3 }, 6.0, 30.0);
    let grow = super::glyphs::motion_duration(shot_start, shot_end) * 1.25;
    FrameDecor {
        variant,
        half_w,
        half_h,
        corner_gap,
        pad,
        stroke_width: clamp(font_size * 0.03, 1.2, 2.2),
        dash: clamp(font_size * 0.14, 5.0, 8.0),
        start_time: first_glyph_start,
        end_time: first_glyph_start + grow,
        x,
        y,
        rotation,
    }
}

fn corners(half_w: f64, half_h: f64) -> [(f64, f64, f64, f64); 4] {
    [
        (-half_w, -half_h, -1.0, -1.0),
        (half_w, -half_h, 1.0, -1.0),
        (half_w, half_h, 1.0, 1.0),
        (-half_w, half_h, -1.0, 1.0),
    ]
}

/// resolveSideEnds: sides run clockwise from each corner to the next, inset by the corner gap
/// so the outline stays deliberately unclosed.
fn side_ends(decor: &FrameDecor, side: usize) -> (f64, f64, f64, f64) {
    let cs = corners(decor.half_w, decor.half_h);
    let from = cs[side];
    let to = cs[(side + 1) % 4];
    let inset_x = if to.0 == from.0 { 0.0 } else { decor.corner_gap * if to.0 > from.0 { 1.0 } else { -1.0 } };
    let inset_y = if to.1 == from.1 { 0.0 } else { decor.corner_gap * if to.1 > from.1 { 1.0 } else { -1.0 } };
    (from.0 + inset_x, from.1 + inset_y, to.0 - inset_x, to.1 - inset_y)
}

fn ornament_progress(eased: f64, corner: usize) -> f64 {
    ease_elastic_out(clamp01((eased - 0.35 - corner as f64 * 0.14) / 0.3))
}

/// The per-frame redraw: tessellate the frame at `progress` (0..1 across start..end time)
/// into the graphics recorder, centred on the origin in the segment's local space. Colors are
/// the dimmed primary of the original — multiplied down so frames read as a quiet layer.
pub fn draw_frame_decor(g: &mut Graphics, decor: &FrameDecor, progress: f64, color: [f32; 3]) {
    let clamped = clamp01(progress);
    let eased = ease_expo_out(clamped);
    if eased <= 0.0 {
        return;
    }
    let sw = decor.stroke_width;
    let dashed = decor.variant == 3;
    // Traces the four sides clockwise, each side growing over its own window.
    for side in 0..4 {
        let side_progress = clamp01((eased - side as f64 * 0.2) / 0.4);
        if side_progress <= 0.0 {
            continue;
        }
        let (sx, sy, ex, ey) = side_ends(decor, side);
        let tip_x = sx + (ex - sx) * side_progress;
        let tip_y = sy + (ey - sy) * side_progress;
        if !dashed {
            g.line(sx as f32, sy as f32, tip_x as f32, tip_y as f32, color, sw as f32, 0.85);
            continue;
        }
        // Dashed variant: only dashes fully inside the traced tip are drawn.
        let side_length = ((ex - sx).powi(2) + (ey - sy).powi(2)).sqrt();
        if side_length < 1.0 {
            continue;
        }
        let ux = (ex - sx) / side_length;
        let uy = (ey - sy) / side_length;
        let gap = decor.dash * 0.7;
        let traced = side_length * side_progress;
        let mut offset = 0.0;
        while offset + decor.dash <= traced + 0.001 {
            g.line(
                (sx + ux * offset) as f32,
                (sy + uy * offset) as f32,
                (sx + ux * (offset + decor.dash)) as f32,
                (sy + uy * (offset + decor.dash)) as f32,
                color,
                sw as f32,
                0.85,
            );
            offset += decor.dash + gap;
        }
    }
    let cs = corners(decor.half_w, decor.half_h);
    match decor.variant {
        0 => {
            // Crop-mark ticks sitting just outside each corner.
            let arm = clamp(decor.pad * 0.8, 5.0, 12.0);
            let offset = 3.0;
            for (index, corner) in cs.iter().enumerate() {
                let op = ornament_progress(eased, index);
                if op <= 0.02 {
                    continue;
                }
                let inner_x = corner.0 + corner.2 * offset;
                let inner_y = corner.1 + corner.3 * offset;
                g.move_to((inner_x + corner.2 * arm * op) as f32, inner_y as f32);
                g.line_to(inner_x as f32, inner_y as f32);
                g.line_to(inner_x as f32, (inner_y + corner.3 * arm * op) as f32);
                g.stroke(color, sw as f32, (0.9 * op.min(1.0)) as f32);
            }
        }
        1 => {
            // A four-petal flower blooming at each corner.
            let radius = clamp(decor.pad * 0.55, 4.0, 9.0);
            for (index, corner) in cs.iter().enumerate() {
                let op = ornament_progress(eased, index);
                if op <= 0.02 {
                    continue;
                }
                let petal = radius * 0.44 * op;
                for (dx, dy) in [(-radius, 0.0), (radius, 0.0), (0.0, -radius), (0.0, radius)] {
                    g.circle_fill((corner.0 + dx) as f32, (corner.1 + dy) as f32, petal as f32, color, 0.8);
                }
                g.circle_fill(corner.0 as f32, corner.1 as f32, (radius * 0.3 * op) as f32, [1.0, 1.0, 1.0], 0.5);
            }
        }
        2 => {
            // Nested right-angle brackets plus a diamond at each side middle.
            let arm = clamp(decor.pad, 6.0, 14.0);
            let offset = 2.5;
            for (index, corner) in cs.iter().enumerate() {
                let op = ornament_progress(eased, index);
                if op <= 0.02 {
                    continue;
                }
                let inner_x = corner.0 + corner.2 * offset;
                let inner_y = corner.1 + corner.3 * offset;
                g.move_to((inner_x + corner.2 * arm * op) as f32, inner_y as f32);
                g.line_to(inner_x as f32, inner_y as f32);
                g.line_to(inner_x as f32, (inner_y + corner.3 * arm * op) as f32);
                g.stroke(color, (sw * 1.4) as f32, 0.9);
                g.move_to((inner_x + corner.2 * (arm * op + 4.0)) as f32, (inner_y + corner.3 * 4.0) as f32);
                g.line_to((inner_x + corner.2 * 4.0) as f32, (inner_y + corner.3 * 4.0) as f32);
                g.line_to((inner_x + corner.2 * 4.0) as f32, (inner_y + corner.3 * (arm * op + 4.0)) as f32);
                g.stroke(color, (sw * 0.8) as f32, 0.5);
            }
            let diamond = clamp(decor.pad * 0.45, 3.5, 7.0);
            for side in 0..4 {
                let op = ornament_progress(eased, side);
                if op <= 0.02 {
                    continue;
                }
                let (sx, sy, ex, ey) = side_ends(decor, side);
                let mid_x = ((sx + ex) / 2.0) as f32;
                let mid_y = ((sy + ey) / 2.0) as f32;
                let size = (diamond * op) as f32;
                g.fill_polygon(
                    &[(mid_x, mid_y - size), (mid_x + size, mid_y), (mid_x, mid_y + size), (mid_x - size, mid_y)],
                    color,
                    0.85,
                );
            }
        }
        _ => {
            // Small triangles pointing diagonally outward at each corner.
            let size = clamp(decor.pad * 0.6, 4.0, 9.0);
            let offset = 2.0;
            let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
            for (index, corner) in cs.iter().enumerate() {
                let op = ornament_progress(eased, index);
                if op <= 0.02 {
                    continue;
                }
                let diag_x = corner.2 * inv_sqrt2;
                let diag_y = corner.3 * inv_sqrt2;
                let perp_x = corner.3 * inv_sqrt2;
                let perp_y = -corner.2 * inv_sqrt2;
                let tip_x = corner.0 + diag_x * (offset + size * op);
                let tip_y = corner.1 + diag_y * (offset + size * op);
                let base_x = corner.0 + diag_x * offset;
                let base_y = corner.1 + diag_y * offset;
                let half = size * 0.7 * op;
                g.fill_polygon(
                    &[
                        (tip_x as f32, tip_y as f32),
                        ((base_x + perp_x * half) as f32, (base_y + perp_y * half) as f32),
                        ((base_x - perp_x * half) as f32, (base_y - perp_y * half) as f32),
                    ],
                    color,
                    0.85,
                );
                g.circle_fill(corner.0 as f32, corner.1 as f32, sw as f32, color, 0.9);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_is_deterministic_and_bounded() {
        let a = resolve_spec("hello", 0, 5);
        let b = resolve_spec("hello", 0, 5);
        assert_eq!(a, b);
        assert!(a.variant < 4);
        // Across varied segments roughly 40% apply — deterministic but spread.
        let applied = (0..40).filter(|index| resolve_spec(&format!("word{index}"), *index, index + 4).applied).count();
        assert!(applied >= 6 && applied <= 30, "spread sanity, got {applied}");
    }

    #[test]
    fn frame_grows_then_holds() {
        let decor = plan(0, 40.0, 200.0, 60.0, 0.0, 0.0, 10.0, 1.0, 0.0, 0.0);
        let mut empty = Graphics::new();
        draw_frame_decor(&mut empty, &decor, 0.0, [1.0; 3]);
        assert!(empty.vertices.is_empty(), "nothing before the growth starts");
        let mut partial = Graphics::new();
        draw_frame_decor(&mut partial, &decor, 0.02, [1.0; 3]);
        let mut full = Graphics::new();
        draw_frame_decor(&mut full, &decor, 1.0, [1.0; 3]);
        assert!(partial.vertices.len() < full.vertices.len(), "the trace grows");
        assert!(!full.vertices.is_empty());
    }

    #[test]
    fn all_variants_draw() {
        for variant in 0..4 {
            let decor = plan(variant, 40.0, 200.0, 60.0, 0.0, 0.0, 10.0, 1.0, 0.0, 0.0);
            let mut g = Graphics::new();
            draw_frame_decor(&mut g, &decor, 1.0, [1.0; 3]);
            assert!(!g.vertices.is_empty(), "variant {variant}");
        }
    }
}
