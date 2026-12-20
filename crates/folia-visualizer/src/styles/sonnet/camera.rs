// Original sonnet/sonnetCameraTracking.ts: the camera follows the singing — the focus point
// interpolates between glyph positions by their start times, biased toward the segment centre.
#[derive(Debug, Clone, Copy)]
pub struct TrackingGlyph {
    pub base_x: f64,
    pub base_y: f64,
    pub start_time: f64,
    pub is_background_shape: bool,
}

/// The camera focus within one segment: interpolates between the first and last glyph positions
/// by time, blended toward the segment centre by `tracking_factor`.
pub fn segment_focus(glyphs: &[TrackingGlyph], time: f64, tracking_factor: f64) -> (f64, f64) {
    let glyphs: Vec<&TrackingGlyph> = glyphs.iter().filter(|glyph| !glyph.is_background_shape).collect();
    if glyphs.is_empty() {
        return (0.0, 0.0);
    }
    let first = glyphs[0];
    let last = glyphs[glyphs.len() - 1];
    let center_x = (first.base_x + last.base_x) / 2.0;
    let center_y = (first.base_y + last.base_y) / 2.0;
    let apply = |exact_x: f64, exact_y: f64| {
        (center_x + (exact_x - center_x) * tracking_factor, center_y + (exact_y - center_y) * tracking_factor)
    };
    if time <= first.start_time {
        return apply(first.base_x, first.base_y);
    }
    if time >= last.start_time {
        return apply(last.base_x, last.base_y);
    }
    for pair in glyphs.windows(2) {
        let current = pair[0];
        let next = pair[1];
        if time < current.start_time || time > next.start_time {
            continue;
        }
        let progress = (time - current.start_time) / (next.start_time - current.start_time).max(0.001);
        return apply(
            current.base_x + (next.base_x - current.base_x) * progress,
            current.base_y + (next.base_y - current.base_y) * progress,
        );
    }
    apply(first.base_x, first.base_y)
}
