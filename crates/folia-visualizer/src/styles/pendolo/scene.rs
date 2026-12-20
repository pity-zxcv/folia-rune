// Original pendoloClockworkScene.ts: shared gear anchors, palette and canvas bounds.

pub struct ClockworkLayout {
    pub center_x: f32,
    pub center_y: f32,
    pub base_radius: f32,
    pub lyric_ring_radius: f32,
}

pub struct ClockworkAnchors {
    pub balance_cx: f32,
    pub balance_cy: f32,
    pub balance_r: f32,
    pub trans_cx: f32,
    pub trans_cy: f32,
    pub trans_r: f32,
    pub second_cx: f32,
    pub second_cy: f32,
    pub second_r: f32,
    pub idler_cx: f32,
    pub idler_cy: f32,
    pub idler_r: f32,
    pub focal_axis_end_radius: f32,
    pub orbit_r: f32,
    pub planet_r: f32,
    pub cover_radius: f32,
    pub gradient_r: f32,
}

/// Shared layout anchors used by both the mesh builder and the fallback path.
pub fn anchors(layout: &ClockworkLayout) -> ClockworkAnchors {
    let &ClockworkLayout { center_x, center_y, base_radius, lyric_ring_radius } = layout;
    let balance_cx = center_x + base_radius * 0.2;
    let balance_cy = center_y - base_radius * 0.75;
    let trans_cx = center_x + base_radius * 0.32;
    let trans_cy = center_y + base_radius * 0.78;
    let second_cx = center_x + base_radius * 0.68;
    let second_cy = center_y + base_radius * 0.76;
    ClockworkAnchors {
        balance_cx,
        balance_cy,
        balance_r: base_radius * 0.28,
        trans_cx,
        trans_cy,
        trans_r: base_radius * 0.34,
        second_cx,
        second_cy,
        second_r: base_radius * 0.16,
        idler_cx: (trans_cx + second_cx) * 0.5 + base_radius * 0.04,
        idler_cy: (trans_cy + second_cy) * 0.5 - base_radius * 0.02,
        idler_r: base_radius * 0.08,
        focal_axis_end_radius: lyric_ring_radius - (14.0f32).max(base_radius * 0.025),
        orbit_r: base_radius * 0.52,
        planet_r: base_radius * 0.16,
        cover_radius: base_radius * 0.88,
        gradient_r: base_radius * 1.65,
    }
}

/// The furthest clockwork pixel from the wheel centre in CSS pixels.
fn clockwork_reach(base_radius: f32, has_center_gradient: bool) -> f32 {
    base_radius * if has_center_gradient { 1.65 } else { 1.4 } + 16.0
}

pub struct ClockworkBox {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

/// Bounds the canvas to the clockwork instead of allocating transparent pixels for the viewport.
/// Tilted, the near side magnifies past the circle and the box is the whole viewport.
#[allow(clippy::too_many_arguments)]
pub fn clockwork_box(
    center_x: f32,
    center_y: f32,
    base_radius: f32,
    lyric_ring_radius: f32,
    viewport_width: f32,
    viewport_height: f32,
    has_center_gradient: bool,
    mirrored: bool,
    tilted: bool,
) -> ClockworkBox {
    if tilted {
        return ClockworkBox { left: 0.0, top: 0.0, width: viewport_width.max(0.0), height: viewport_height.max(0.0) };
    }
    let reach = clockwork_reach(base_radius, has_center_gradient);
    // The focal axis arrow reaches toward the lyrics' side — the left when mirrored.
    let side_reach = reach.max(lyric_ring_radius + 16.0);
    let left = (center_x - if mirrored { side_reach } else { reach }).floor().max(0.0);
    let top = (center_y - reach).floor().max(0.0);
    let right = (center_x + if mirrored { reach } else { side_reach }).ceil().min(viewport_width);
    let bottom = (center_y + reach).ceil().min(viewport_height);
    ClockworkBox { left, top, width: (right - left).max(0.0), height: (bottom - top).max(0.0) }
}
