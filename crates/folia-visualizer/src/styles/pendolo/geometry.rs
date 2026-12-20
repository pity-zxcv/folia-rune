// Original pendoloGeometry.ts: lyric placement along the wheel arc.
use super::tuning::Tuning;
use std::collections::HashMap;

pub struct LineItem {
    pub index: usize,
    pub angle_rad: f32,
    pub angle_deg: f32,
    pub x: f32,
    pub y: f32,
    pub active: bool,
    pub distance_from_active: f32,
    pub alpha: f32,
    pub scale: f32,
}

/// The wheel centre's screen x: `wheel_center_x` measured from the left edge, or from the right
/// edge when mirrored.
pub fn wheel_center_x(viewport_width: f32, tuning: &Tuning) -> f32 {
    if tuning.mirror { viewport_width * (1.0 - tuning.wheel_center_x) } else { viewport_width * tuning.wheel_center_x }
}

/// Wheel geometry and placement for the lyric lines along the escapement arc. `line_block_heights`
/// (px, parallel to the lines) lets tall lines take a wider angle step so neighbours never overlap.
#[allow(clippy::too_many_arguments)]
pub fn wheel_layout(
    line_count: usize,
    target: f64,
    escapement_offset_rad: f32,
    viewport_width: f32,
    viewport_height: f32,
    tuning: &Tuning,
    radius_offset_px: f32,
    line_block_heights: Option<&[f32]>,
) -> Vec<LineItem> {
    // Mirrored: the centre is measured from the right edge and the arc opens leftward; the
    // vertical direction is unchanged (later lines still run downward).
    let mirrored = tuning.mirror;
    let center_x = wheel_center_x(viewport_width, tuning);
    let side_sign = if mirrored { -1.0 } else { 1.0 };
    let center_y = viewport_height * tuning.wheel_center_y;
    let base_radius = viewport_width.min(viewport_height) * tuning.arc_radius + radius_offset_px;

    // The angle step between adjacent lines along the arc.
    let total_arc_rad = tuning.arc_angle_deg.to_radians();
    let visible_window_count = 9.0; // lines visible across the arc window
    let angle_step_rad = total_arc_rad / ((visible_window_count - 1.0) as f32).max(1.0);

    let integer_target = target.fract() == 0.0;
    let active_index =
        if integer_target && target >= 0.0 && (target as usize) < line_count { target as i64 } else { -1 };
    let has_active = active_index >= 0;
    let mut items = Vec::new();

    // Reference centre for the rendering window.
    let center_ref = if line_count == 0 { 0 } else { (target.max(0.0).floor() as usize).min(line_count - 1) };
    // Wide enough; actual visibility is angle-gated at ±90° (the right semicircle only).
    let window_start = center_ref.saturating_sub(8);
    let window_end = (center_ref + 8).min(line_count.saturating_sub(1));
    let mut visual_angles: HashMap<usize, f32> = HashMap::new();

    if integer_target && target >= window_start as f64 && target <= window_end as f64 {
        let active = target as usize;
        visual_angles.insert(active, 0.0);
        for index in (active + 1)..=window_end {
            let previous_height = line_block_heights.and_then(|heights| heights.get(index - 1)).copied().unwrap_or(0.0);
            let current_height = line_block_heights.and_then(|heights| heights.get(index)).copied().unwrap_or(0.0);
            let spacing = angle_step_rad.max((previous_height + current_height + 24.0) / (2.0 * base_radius));
            let angle = visual_angles.get(&(index - 1)).copied().unwrap_or(0.0) + spacing;
            visual_angles.insert(index, angle);
        }
        for index in (window_start..active).rev() {
            let next_height = line_block_heights.and_then(|heights| heights.get(index + 1)).copied().unwrap_or(0.0);
            let current_height = line_block_heights.and_then(|heights| heights.get(index)).copied().unwrap_or(0.0);
            let spacing = angle_step_rad.max((next_height + current_height + 24.0) / (2.0 * base_radius));
            let angle = visual_angles.get(&(index + 1)).copied().unwrap_or(0.0) - spacing;
            visual_angles.insert(index, angle);
        }
    }

    for i in window_start..=window_end {
        if i >= line_count {
            break;
        }
        let distance_index = i as f64 - target;
        // The focal angle is 0 (horizontal to the right). Upcoming lines curve downward
        // (positive angle), past lines upward (negative).
        let raw_angle =
            visual_angles.get(&i).copied().unwrap_or(distance_index as f32 * angle_step_rad) + escapement_offset_rad;

        // Only the right semicircle (±90° from the focal axis) renders.
        if raw_angle.abs() >= std::f32::consts::FRAC_PI_2 {
            continue;
        }

        let x = center_x + side_sign * base_radius * raw_angle.cos();
        let y = center_y + base_radius * raw_angle.sin();

        let active = has_active && i as i64 == active_index;
        let abs_distance = distance_index.abs() as f32;

        // Alpha decays smoothly as lines move away from the focal position.
        let alpha = ((raw_angle * 0.75).cos().powf(2.5) * (1.0 - abs_distance * 0.18)).max(0.12);

        // The focal line takes the active-scale boost; neighbours scale down gracefully.
        let scale = if active { tuning.active_scale } else { (1.0 - abs_distance * 0.08).max(0.7) };

        items.push(LineItem {
            index: i,
            angle_rad: raw_angle,
            angle_deg: raw_angle.to_degrees(),
            x,
            y,
            active,
            distance_from_active: abs_distance,
            alpha,
            scale,
        });
    }

    items
}
