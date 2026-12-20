// Original tempera/temperaOverlay.ts: the frame layer above the scene — corner
// registration marks (showCornerMarks) and the paragraph-transition wipe block.
use folia_core::Rgb;

/// Screen-space mesh vertices `[x, y, r, g, b, a]` in logical pixels; the GPU converts.
pub type OverlayMesh = Vec<f32>;

fn push_vertex(into: &mut OverlayMesh, x: f32, y: f32, color: [f32; 4]) {
    into.extend_from_slice(&[x, y, color[0], color[1], color[2], color[3]]);
}

fn push_triangle(into: &mut OverlayMesh, a: (f32, f32), b: (f32, f32), c: (f32, f32), color: [f32; 4]) {
    push_vertex(into, a.0, a.1, color);
    push_vertex(into, b.0, b.1, color);
    push_vertex(into, c.0, c.1, color);
}

/// Filled convex polygon fan — every overlay shape here is convex.
fn push_polygon(into: &mut OverlayMesh, points: &[(f32, f32)], color: [f32; 4]) {
    for window in points.windows(2).skip(1).take(points.len().saturating_sub(2)) {
        push_triangle(into, points[0], window[0], window[1], color);
    }
    if points.len() == 3 {
        push_triangle(into, points[0], points[1], points[2], color);
    }
}

/// A stroked polyline segment as a thin rectangle quad.
fn push_stroke_segment(into: &mut OverlayMesh, from: (f32, f32), to: (f32, f32), width: f32, color: [f32; 4]) {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let len = (dx * dx + dy * dy).sqrt().max(1e-6);
    let nx = -dy / len * width / 2.0;
    let ny = dx / len * width / 2.0;
    push_polygon(
        into,
        &[(from.0 + nx, from.1 + ny), (to.0 + nx, to.1 + ny), (to.0 - nx, to.1 - ny), (from.0 - nx, from.1 - ny)],
        color,
    );
}

fn color_of(rgb: Rgb, alpha: f32) -> [f32; 4] {
    [rgb.r as f32 / 255.0, rgb.g as f32 / 255.0, rgb.b as f32 / 255.0, alpha]
}

/// Original draw(): minimal corner registration marks echo the print-like block aesthetic —
/// an L at the top-left and its diagonal mirror at the bottom-right, primary colour at half
/// alpha, padding proportional to the frame.
pub fn corner_marks(width: f32, height: f32, primary: Rgb) -> OverlayMesh {
    let mut into = Vec::new();
    let color = color_of(primary, 0.5);
    let padding_x = 28f32.max(width * 0.045);
    let padding_y = 28f32.max(height * 0.045);
    let arm = 14.0;
    let stroke = 1.5;
    // Top-left └ rotated — the original strokes down then right from the corner.
    push_stroke_segment(&mut into, (padding_x, padding_y + arm), (padding_x, padding_y), stroke, color);
    push_stroke_segment(&mut into, (padding_x, padding_y), (padding_x + arm, padding_y), stroke, color);
    // Bottom-right mirror.
    push_stroke_segment(
        &mut into,
        (width - padding_x - arm, height - padding_y),
        (width - padding_x, height - padding_y),
        stroke,
        color,
    );
    push_stroke_segment(
        &mut into,
        (width - padding_x, height - padding_y),
        (width - padding_x, height - padding_y - arm),
        stroke,
        color,
    );
    into
}

/// Original drawWipe(): slides a screen-sized block along `angle`. `travel` runs 0..2: at 1
/// the block covers the frame exactly, which is the instant the scene underneath is allowed
/// to swap. Drawn in a rotated local frame sized to the screen diagonal so it stays
/// full-bleed at any angle. Both edges carry the same chevron, keeping it in the diamond
/// language of the compositions.
pub fn wipe_block(travel: f64, angle: f64, width: f32, height: f32, color: Rgb) -> OverlayMesh {
    if !(0.001..1.999).contains(&travel) {
        return Vec::new();
    }
    let span = width.hypot(height);
    let notch = span * 0.08;
    let length = span + notch * 2.0;
    let start = -span / 2.0 - notch;
    let end = start + length;
    let half = span / 2.0;
    let local = [(start, -half), (end, -half), (end + notch, 0.0), (end, half), (start, half), (start + notch, 0.0)];
    let offset = (travel as f32 - 1.0) * length;
    let cos = angle.cos() as f32;
    let sin = angle.sin() as f32;
    let cx = width / 2.0 + cos * offset;
    let cy = height / 2.0 + sin * offset;
    let world: Vec<(f32, f32)> = local.iter().map(|&(x, y)| (cx + x * cos - y * sin, cy + x * sin + y * cos)).collect();
    let mut into = Vec::new();
    // The hexagon is convex — fan from the first vertex.
    for i in 1..world.len() - 1 {
        push_triangle(&mut into, world[0], world[i], world[i + 1], color_of(color, 1.0));
    }
    into
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corner_marks_emit_two_l_brackets() {
        let mesh = corner_marks(800.0, 500.0, Rgb { r: 255, g: 0, b: 0 });
        // Four stroke segments × 2 triangles × 3 vertices × 6 floats.
        assert_eq!(mesh.len(), 4 * 2 * 3 * 6);
    }

    #[test]
    fn wipe_covers_the_frame_at_travel_one() {
        let mesh = wipe_block(1.0, 0.0, 800.0, 500.0, Rgb { r: 0, g: 0, b: 0 });
        assert!(!mesh.is_empty(), "block exists mid-sweep");
        let xs: Vec<f32> = mesh.chunks(6).map(|v| v[0]).collect();
        let ys: Vec<f32> = mesh.chunks(6).map(|v| v[1]).collect();
        let (min_x, max_x) = xs.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), &x| (a.min(x), b.max(x)));
        let (min_y, max_y) = ys.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), &y| (a.min(y), b.max(y)));
        assert!(min_x <= 0.0 && max_x >= 800.0, "covers horizontally: {min_x}..{max_x}");
        assert!(min_y <= 0.0 && max_y >= 500.0, "covers vertically: {min_y}..{max_y}");
    }

    #[test]
    fn wipe_is_absent_outside_the_sweep() {
        assert!(wipe_block(0.0, 0.0, 800.0, 500.0, Rgb { r: 0, g: 0, b: 0 }).is_empty());
        assert!(wipe_block(2.0, 0.0, 800.0, 500.0, Rgb { r: 0, g: 0, b: 0 }).is_empty());
    }
}
