// Original sonnetStaffView.ts + sonnetStaffNotation.ts: when a lyric segment is exactly '♪'
// it becomes the La Folia staff — five lines, bar lines, the public-domain D-minor theme
// looping on an eight-second cycle with a playback cursor and pulsing note heads. Redrawn
// per frame like the original's noteGraphics.clear() cycle.

use super::mgart::Graphics;

#[derive(Debug, Clone, Copy)]
pub struct StaffNote {
    pub staff_step: i32,
    pub beats: f64,
    pub sharp: bool,
}

/// La Folia's public-domain D-minor theme, transcribed from its 3/4 LilyPond notation.
pub const LA_FOLIA_STAFF_NOTES: &[StaffNote] = &[
    StaffNote { staff_step: 6, beats: 1.0, sharp: false },
    StaffNote { staff_step: 6, beats: 1.5, sharp: false },
    StaffNote { staff_step: 7, beats: 0.5, sharp: false },
    StaffNote { staff_step: 5, beats: 1.0, sharp: true },
    StaffNote { staff_step: 5, beats: 1.0, sharp: true },
    StaffNote { staff_step: 5, beats: 1.0, sharp: true },
    StaffNote { staff_step: 6, beats: 1.0, sharp: false },
    StaffNote { staff_step: 6, beats: 1.5, sharp: false },
    StaffNote { staff_step: 6, beats: 0.5, sharp: false },
    StaffNote { staff_step: 7, beats: 1.0, sharp: false },
    StaffNote { staff_step: 7, beats: 1.0, sharp: false },
    StaffNote { staff_step: 7, beats: 1.0, sharp: false },
    StaffNote { staff_step: 8, beats: 1.0, sharp: false },
    StaffNote { staff_step: 8, beats: 1.5, sharp: false },
    StaffNote { staff_step: 8, beats: 0.5, sharp: false },
    StaffNote { staff_step: 7, beats: 1.0, sharp: false },
    StaffNote { staff_step: 7, beats: 1.0, sharp: false },
    StaffNote { staff_step: 7, beats: 1.0, sharp: false },
    StaffNote { staff_step: 6, beats: 1.0, sharp: false },
    StaffNote { staff_step: 6, beats: 1.5, sharp: false },
    StaffNote { staff_step: 5, beats: 0.5, sharp: true },
    StaffNote { staff_step: 6, beats: 3.0, sharp: false },
];

pub const LA_FOLIA_TOTAL_BEATS: f64 = 24.0;
pub const LA_FOLIA_CYCLE_SECONDS: f64 = 8.0;

fn positive_modulo(value: f64, divisor: f64) -> f64 {
    value.rem_euclid(divisor)
}

/// The static staff parameters, resolved once per segment at scene build.
#[derive(Debug, Clone, Copy)]
pub struct StaffSpec {
    pub staff_width: f64,
    pub line_spacing: f64,
    pub start_time: f64,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
}

pub fn plan(rotation: f64, x: f64, y: f64, base_font_size: f64, shot_start: f64, width: f64) -> StaffSpec {
    StaffSpec {
        staff_width: (300.0f64).max(width * 0.6),
        line_spacing: base_font_size * 0.25,
        start_time: shot_start,
        x,
        y,
        rotation,
    }
}

fn ellipse_fill(g: &mut Graphics, cx: f32, cy: f32, rx: f32, ry: f32, color: [f32; 3], alpha: f32) {
    // Twelve segments read as a smooth note head at these few-pixel sizes.
    let mut points = Vec::with_capacity(12);
    for index in 0..12 {
        let angle = index as f32 / 12.0 * std::f32::consts::TAU;
        points.push((cx + angle.cos() * rx, cy + angle.sin() * ry));
    }
    g.fill_polygon(&points, color, alpha);
}

/// buildSonnetStaffView's per-frame redraw: the fixed staff furniture plus the La Folia
/// phrase with its playback cursor, centred on the origin in the segment's local space.
pub fn draw_staff(g: &mut Graphics, spec: &StaffSpec, time: f64, primary: [f32; 3], accent: [f32; 3]) {
    let staff_width = spec.staff_width;
    let line_spacing = spec.line_spacing;
    let total_height = line_spacing * 4.0;
    let half_width = staff_width / 2.0;
    let half_height = total_height / 2.0;
    let playable_width = staff_width * 0.92;
    let beat_width = playable_width / LA_FOLIA_TOTAL_BEATS;

    // Five staff lines.
    for index in 0..5 {
        let y = (-half_height + index as f64 * line_spacing) as f32;
        g.line((-half_width) as f32, y, half_width as f32, y, primary, 2.0, 0.3);
    }
    // The written 3/4 bar structure.
    for bar in 1..8 {
        let x = (-playable_width / 2.0 + beat_width * bar as f64 * 3.0) as f32;
        g.line(x, (-half_height) as f32, x, half_height as f32, primary, 1.0, 0.16);
    }
    // Decorative clef/end bar lines.
    g.line(
        (-half_width + 10.0) as f32,
        (-half_height) as f32,
        (-half_width + 10.0) as f32,
        half_height as f32,
        primary,
        4.0,
        0.5,
    );
    g.line(
        (half_width - 10.0) as f32,
        (-half_height) as f32,
        (half_width - 10.0) as f32,
        half_height as f32,
        primary,
        2.0,
        0.5,
    );
    g.line(
        (half_width - 4.0) as f32,
        (-half_height) as f32,
        (half_width - 4.0) as f32,
        half_height as f32,
        primary,
        6.0,
        0.5,
    );

    // The playback cursor and the phrase, on the normal time loop.
    let cycle_elapsed = positive_modulo(time - spec.start_time, LA_FOLIA_CYCLE_SECONDS);
    let beat_position = (cycle_elapsed / LA_FOLIA_CYCLE_SECONDS) * LA_FOLIA_TOTAL_BEATS;
    let cursor_x = (-playable_width / 2.0 + beat_width * beat_position) as f32;
    g.line(
        cursor_x,
        (-half_height - line_spacing * 0.8) as f32,
        cursor_x,
        (half_height + line_spacing * 0.8) as f32,
        accent,
        1.5,
        0.34,
    );

    let mut beat_cursor = 0.0;
    for (index, note) in LA_FOLIA_STAFF_NOTES.iter().enumerate() {
        let start_beat = beat_cursor;
        beat_cursor += note.beats;
        let active = beat_position >= start_beat && beat_position < start_beat + note.beats;
        let pulse = if active {
            (cycle_elapsed * std::f64::consts::PI * 5.0 + index as f64 * 0.4).sin() * 0.5 + 0.5
        } else {
            0.0
        };
        let note_scale = if active { 1.0 + pulse * 0.12 } else { 1.0 };
        let radius_x = line_spacing * 0.42 * note_scale;
        let radius_y = line_spacing * 0.29 * note_scale;
        let x = -playable_width / 2.0 + beat_width * (start_beat + note.beats * 0.5);
        let y = half_height - note.staff_step as f64 * line_spacing * 0.5;
        let alpha = if active { 0.78 + pulse * 0.16 } else { 0.28 + (index % 3) as f64 * 0.03 };
        let stem_down = note.staff_step >= 6;
        let stem_x = x + if stem_down { -radius_x } else { radius_x };
        let stem_end_y = y + if stem_down { line_spacing * 3.1 } else { -line_spacing * 3.1 };

        ellipse_fill(g, x as f32, y as f32, radius_x as f32, radius_y as f32, accent, alpha as f32);
        let stem_alpha = (alpha + 0.08).min(0.9) as f32;
        g.line(stem_x as f32, y as f32, stem_x as f32, stem_end_y as f32, primary, 1.6, stem_alpha);

        if note.beats <= 0.5 {
            let flag_direction = if stem_down { -1.0 } else { 1.0 };
            g.move_to(stem_x as f32, stem_end_y as f32);
            g.quadratic_curve_to(
                (stem_x + line_spacing * 1.1) as f32,
                (stem_end_y + line_spacing * 0.55 * flag_direction) as f32,
                (stem_x + line_spacing * 0.1) as f32,
                (stem_end_y + line_spacing * flag_direction) as f32,
            );
            g.stroke(primary, 1.6, stem_alpha);
        }

        if note.sharp {
            let sharp_x = x - radius_x * 2.3;
            let sharp_height = line_spacing * 1.15;
            let sharp_alpha = (alpha + 0.08).min(0.86) as f32;
            g.move_to((sharp_x - line_spacing * 0.16) as f32, (y - sharp_height * 0.5) as f32);
            g.line_to((sharp_x - line_spacing * 0.16) as f32, (y + sharp_height * 0.5) as f32);
            g.move_to((sharp_x + line_spacing * 0.16) as f32, (y - sharp_height * 0.5) as f32);
            g.line_to((sharp_x + line_spacing * 0.16) as f32, (y + sharp_height * 0.5) as f32);
            g.move_to((sharp_x - line_spacing * 0.34) as f32, (y - line_spacing * 0.12) as f32);
            g.line_to((sharp_x + line_spacing * 0.34) as f32, (y - line_spacing * 0.28) as f32);
            g.move_to((sharp_x - line_spacing * 0.34) as f32, (y + line_spacing * 0.28) as f32);
            g.line_to((sharp_x + line_spacing * 0.34) as f32, (y + line_spacing * 0.12) as f32);
            g.stroke(primary, 1.2, sharp_alpha);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn total_beats_matches_the_notation() {
        let sum: f64 = LA_FOLIA_STAFF_NOTES.iter().map(|note| note.beats).sum();
        assert!((sum - LA_FOLIA_TOTAL_BEATS).abs() < 1e-9, "constant must match the sum: {sum}");
    }

    #[test]
    fn staff_draws_at_any_time() {
        let spec = plan(0.0, 0.0, 0.0, 40.0, 0.0, 900.0);
        for time in [0.0, 2.7, 8.0, 13.3] {
            let mut g = Graphics::new();
            draw_staff(&mut g, &spec, time, [1.0; 3], [0.8; 3]);
            assert!(!g.vertices.is_empty(), "time {time}");
        }
    }

    #[test]
    fn cursor_advances_with_time() {
        // The mesh contents differ across the cycle — the cursor and pulses move.
        let spec = plan(0.0, 0.0, 0.0, 40.0, 0.0, 900.0);
        let mut a = Graphics::new();
        draw_staff(&mut a, &spec, 1.0, [1.0; 3], [0.8; 3]);
        let mut b = Graphics::new();
        draw_staff(&mut b, &spec, 2.0, [1.0; 3], [0.8; 3]);
        assert_ne!(a.vertices, b.vertices, "the playback cursor moves the drawing");
    }
}
