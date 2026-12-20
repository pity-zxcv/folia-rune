// Original sonnet/sonnetGlyphLayout.ts: per-glyph placement inside a segment — advances along
// the reading direction, rotation applied, staggered entry offsets alternating by index.

/// Where one glyph sits and how it enters.
#[derive(Debug, Clone, Copy)]
pub struct GlyphPlacement {
    pub base_x: f64,
    pub base_y: f64,
    pub enter_x: f64,
    pub enter_y: f64,
    pub entry_rotation: f64,
    pub start_time: f64,
    pub settle_time: f64,
}

pub fn motion_duration(window_start: f64, window_end: f64) -> f64 {
    let shot_duration = (window_end - window_start).max(0.001);
    let preferred = (shot_duration * 0.42).clamp(0.65, 1.8);
    preferred.min(shot_duration * 0.72)
}

/// The inputs glyph layout needs from the segment's typography placement.
#[derive(Debug, Clone, Copy)]
pub struct SegmentPlacement {
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub enter_x: f64,
    pub enter_y: f64,
    pub vertical: bool,
    pub emphasis: bool,
}

/// Lay out the segment's graphemes: centred along the advance direction, rotated into place,
/// entry positions staggered alternately perpendicular to the reading direction.
pub fn layout_glyphs(
    grapheme_starts: &[f64],
    font_size: f64,
    measure: &impl Fn(usize) -> f64,
    placement: &SegmentPlacement,
    window_start: f64,
    window_end: f64,
) -> Vec<GlyphPlacement> {
    let advances: Vec<f64> = (0..grapheme_starts.len())
        .map(|index| if placement.vertical { font_size * 0.9 } else { measure(index).max(font_size * 0.2) })
        .collect();
    let total_advance: f64 = advances.iter().sum();
    let duration = motion_duration(window_start, window_end);
    let mut cursor = -total_advance / 2.0;
    let cosine = placement.rotation.cos();
    let sine = placement.rotation.sin();
    grapheme_starts
        .iter()
        .enumerate()
        .map(|(index, &start_time)| {
            let advance = advances[index];
            let local_x = if placement.vertical { 0.0 } else { cursor + advance / 2.0 };
            let local_y = if placement.vertical { cursor + advance / 2.0 } else { 0.0 };
            cursor += advance;
            let stagger = if index % 2 == 0 { -1.0 } else { 1.0 };
            let settle = (start_time + duration).max(start_time);
            GlyphPlacement {
                base_x: placement.x + local_x * cosine - local_y * sine,
                base_y: placement.y + local_x * sine + local_y * cosine,
                enter_x: placement.enter_x + if placement.vertical { stagger * font_size * 0.28 } else { 0.0 },
                enter_y: placement.enter_y + if placement.vertical { 0.0 } else { stagger * font_size * 0.24 },
                entry_rotation: stagger * if placement.emphasis { 0.055 } else { 0.035 },
                start_time,
                settle_time: settle,
            }
        })
        .collect()
}
