// Lyric text for the wheel: wrapping with cosmic-text (the pretext replacement, internally
// consistent with rasterization), per-grapheme x offsets for the karaoke fill width, and
// rasterization into a shared alpha atlas. Rows are rasterized whole and white; colours are
// applied in the shader — the dim base pass and the masked fill passes sample matching bitmaps.
// Chorus glow bitmaps are CPU triple-box approximations of the original drop-shadow gaussian.

use std::collections::HashMap;

use folia_lyrics::{GraphemeTiming, grapheme_timeline, graphemes};
use folia_visualizer_core::core::Font;
use folia_render_text::cosmic_text::{self as ct, SwashCache};
use folia_render_text::{font_system, to_attributes};

use crate::text_typeset::typeset;

/// Rasterization scale over CSS px: rows stay sharp scaled up to the focal active scale.
pub const RASTER_SCALE: f32 = 2.0;

/// One visual row of a wrapped lyric line.
#[derive(Debug, Clone)]
pub struct LyricRow {
    /// Byte range in the line's text.
    pub start: usize,
    pub end: usize,
    /// Width in CSS px.
    pub width: f32,
    /// Grapheme index range within the whole line.
    pub grapheme_start: usize,
    pub grapheme_end: usize,
    /// X offset of each grapheme boundary in CSS px, grapheme_end - grapheme_start + 1 entries,
    /// the last being the row width. Bases the karaoke fill width.
    pub offsets: Vec<f32>,
    /// Top of the row within the line block, CSS px.
    pub y: f32,
}

/// A lyric line wrapped for the wheel.
#[derive(Debug, Clone, Default)]
pub struct LineLayout {
    pub rows: Vec<LyricRow>,
    /// Block width (widest row), height (rows × line height) in CSS px.
    pub width: f32,
    pub height: f32,
}

/// Wrap `text` at `max_width`, mirroring buildPendoloTextLayout: rows share the line height and
/// carry their grapheme span so the timed fill slices the same way the original's does.
pub fn layout_line(text: &str, font: Font, font_px: f32, max_width: f32) -> LineLayout {
    let line_height = (font_px * 1.2).round();
    let rows_text = if text.is_empty() { " " } else { text };
    let set = typeset(rows_text, font, font_px, line_height, Some(max_width.max(1.0)));
    let grapheme_ranges = graphemes(rows_text);

    // Assign each grapheme to the row containing its first byte; visual lines are contiguous
    // byte ranges, so the assignment is a walking cursor.
    let mut rows: Vec<LyricRow> = Vec::new();
    let mut grapheme_cursor = 0usize;
    for (row_index, line) in set.lines.iter().enumerate() {
        let start_index = grapheme_cursor;
        while grapheme_cursor < grapheme_ranges.len() && grapheme_ranges[grapheme_cursor].start < line.end {
            grapheme_cursor += 1;
        }
        let end_index = grapheme_cursor;
        let row_graphemes: Vec<std::ops::Range<usize>> = grapheme_ranges[start_index..end_index].to_vec();

        // Boundary offsets from the shaped pen positions: a grapheme's boundary is the pen x of
        // its first glyph; the last boundary is the row width.
        let mut offsets = Vec::new();
        for range in &row_graphemes {
            let x = line
                .glyphs
                .iter()
                .find(|glyph| glyph.start >= range.start || glyph.end > range.start)
                .map(|glyph| glyph.x)
                .unwrap_or(line.width);
            offsets.push(x);
        }
        offsets.push(line.width);
        rows.push(LyricRow {
            start: line.start,
            end: line.end,
            width: line.width,
            grapheme_start: start_index,
            grapheme_end: end_index,
            offsets,
            y: row_index as f32 * line_height,
        });
        grapheme_cursor = end_index;
    }
    if rows.is_empty() {
        rows.push(LyricRow {
            start: 0,
            end: 0,
            width: 0.0,
            grapheme_start: 0,
            grapheme_end: 0,
            offsets: vec![0.0],
            y: 0.0,
        });
    }
    let width = rows.iter().map(|row| row.width).fold(0.0f32, f32::max);
    LineLayout { height: rows.len() as f32 * line_height, width, rows }
}

/// The karaoke fill width of one row at `time`, mirroring the original sweep: linear through each
/// grapheme's span, full past the line's end, zero before its first sung grapheme.
pub fn fill_width(row: &LyricRow, timings: &[GraphemeTiming], line_end: f64, time: f64) -> f32 {
    let full = row.width;
    let slice = &timings[row.grapheme_start.min(timings.len())..row.grapheme_end.min(timings.len())];
    if slice.is_empty() {
        return if time >= line_end { full } else { 0.0 };
    }
    if time <= slice[0].start {
        return 0.0;
    }
    for (index, timing) in slice.iter().enumerate() {
        let start_width = row.offsets.get(index).copied().unwrap_or(0.0);
        let end_width = row.offsets.get(index + 1).copied().unwrap_or(start_width);
        if time < timing.start {
            return start_width;
        }
        if time <= timing.end {
            return start_width
                + (end_width - start_width) * ((time - timing.start) / (timing.end - timing.start).max(0.001)) as f32;
        }
    }
    full
}

/// Whether the sweep shows at all: hidden until the first sung grapheme starts.
pub fn fill_visible(row: &LyricRow, timings: &[GraphemeTiming], line_end: f64, time: f64) -> bool {
    let first = timings.get(row.grapheme_start).map(|timing| timing.start).unwrap_or(line_end);
    time >= first
}

/// Rasterize one row's text white-on-transparent at RASTER_SCALE. Returns the bitmap plus its
/// origin in row space (CSS px): the ink is cropped tightly, so drawing needs the offset back.
pub fn rasterize_row(text: &str, font: Font, font_px: f32) -> (u32, u32, Vec<u8>, f32, f32) {
    rasterize_row_padded(text, font, font_px, 2.0)
}

/// Rasterize with `padding` raster px of transparent safety around the ink. Glow bitmaps need the
/// extra room so their blur can spread without sampling neighbouring atlas rows.
fn rasterize_row_padded(text: &str, font: Font, font_px: f32, padding: f32) -> (u32, u32, Vec<u8>, f32, f32) {
    let size = font_px * RASTER_SCALE;
    let Ok(mut guard) = font_system().write() else { return (0, 0, Vec::new(), 0.0, 0.0) };
    let system = &mut *guard;
    let metrics = ct::Metrics::new(size.max(1.0), (size * 1.2).max(1.0));
    let mut buffer = ct::Buffer::new(system, metrics);
    buffer.set_size(system, None, None);
    buffer.set_text(system, text, &to_attributes(font), ct::Shaping::Advanced, None);
    buffer.shape_until_scroll(system, false);

    let mut width = 0.0f32;
    let mut cache = SwashCache::new();
    // First pass: the ink bounds.
    let mut placements = Vec::new();
    let mut min_y = f32::MAX;
    let mut max_y = f32::MIN;
    for run in buffer.layout_runs() {
        let line_y = run.line_y;
        width = width.max(run.line_w);
        for glyph in run.glyphs {
            let physical = glyph.physical((0.0, line_y), 1.0);
            let Some(image) = cache.get_image(system, physical.cache_key) else { continue };
            let x = physical.x as f32 + image.placement.left as f32;
            let y = -(image.placement.top as f32);
            min_y = min_y.min(y);
            max_y = max_y.max(y + image.placement.height as f32);
            placements.push((
                physical.x as f32,
                x,
                y,
                image.placement.width,
                image.placement.height,
                physical.cache_key,
            ));
        }
    }
    if placements.is_empty() || width <= 0.0 {
        return (0, 0, Vec::new(), 0.0, 0.0);
    }
    let bitmap_w = (width + padding * 2.0).ceil() as u32;
    let bitmap_h = ((max_y - min_y) + padding * 2.0).ceil().max(1.0) as u32;
    // Row space is CSS px with the pen at the left edge; the bitmap starts at the left edge
    // minus padding, vertically at the ink top minus padding.
    let origin_x = -padding / RASTER_SCALE;
    let origin_y = (min_y - padding) / RASTER_SCALE;
    let mut data = vec![0u8; (bitmap_w * bitmap_h) as usize];
    for (_, x, y, w, h, key) in &placements {
        let Some(image) = cache.get_image(system, *key) else { continue };
        let base_x = (*x + padding) as i32;
        let base_y = (*y - min_y + padding) as i32;
        for row in 0..*h as i32 {
            for column in 0..*w as i32 {
                let tx = base_x + column;
                let ty = base_y + row;
                if tx < 0 || ty < 0 || tx >= bitmap_w as i32 || ty >= bitmap_h as i32 {
                    continue;
                }
                let value = image.data[(row * (*w as i32) + column) as usize];
                let slot = &mut data[(ty as u32 * bitmap_w + tx as u32) as usize];
                *slot = (*slot).max(value);
            }
        }
    }
    (bitmap_w, bitmap_h, data, origin_x, origin_y)
}

/// One direction of a sliding-window box blur over an arbitrary bitmap, zero outside.
fn blur_lines(source: &[f32], target: &mut [f32], width: usize, height: usize, radius: usize, horizontal: bool) {
    let window = (radius * 2 + 1) as f32;
    let lines = if horizontal { height } else { width };
    let length = if horizontal { width } else { height };
    for line in 0..lines {
        let index = |at: usize| if horizontal { line * width + at } else { at * width + line };
        let mut sum = 0.0f32;
        for i in 0..=radius.min(length.saturating_sub(1)) {
            sum += source[index(i)];
        }
        for i in 0..length {
            target[index(i)] = sum / window;
            let add = i + radius + 1;
            if add < length {
                sum += source[index(add)];
            }
            if i >= radius {
                sum -= source[index(i - radius)];
            }
        }
    }
}

/// Three separable box passes approximate the CSS gaussian closely at these radii.
fn blurred_alpha(data: &[u8], width: u32, height: u32, sigma: f32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut current: Vec<f32> = data.iter().map(|value| f32::from(*value)).collect();
    let mut scratch = vec![0.0f32; current.len()];
    let radius = (sigma * 0.8).max(1.0).round() as usize;
    for _ in 0..if sigma < 2.0 { 1 } else { 3 } {
        blur_lines(&current, &mut scratch, w, h, radius, true);
        blur_lines(&scratch, &mut current, w, h, radius, false);
    }
    current.into_iter().map(|value| value.clamp(0.0, 255.0).round() as u8).collect()
}

/// Rasterize and blur a row for a chorus drop-shadow. `padding_css` matches the original filter
/// layer's expansion; `sigma_css` is the drop-shadow radius in CSS px.
pub fn rasterize_row_glow(
    text: &str,
    font: Font,
    font_px: f32,
    padding_css: f32,
    sigma_css: f32,
) -> (u32, u32, Vec<u8>, f32, f32) {
    let padding = (padding_css * RASTER_SCALE).ceil().max(4.0);
    let (width, height, data, origin_x, origin_y) = rasterize_row_padded(text, font, font_px, padding);
    if width == 0 {
        return (width, height, data, origin_x, origin_y);
    }
    let sigma = (sigma_css * RASTER_SCALE).max(0.5);
    (width, height, blurred_alpha(&data, width, height, sigma), origin_x, origin_y)
}

/// The atlas rows pack into: a simple shelf packer over a large alpha texture, rebuilt when the
/// song or font parameters change.
pub const ATLAS_SIZE: u32 = 2048;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtlasSlot {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// Where the bitmap's top-left sits in row space (CSS px): tightly cropped ink needs it back.
    pub origin_x: f32,
    pub origin_y: f32,
}

#[derive(Clone, Default)]
pub struct Atlas {
    pub data: Vec<u8>,
    slots: HashMap<String, AtlasSlot>,
    shelf_y: u32,
    shelf_x: u32,
    shelf_h: u32,
    /// Upload generation: bumped whenever pixels change so the GPU layer re-uploads.
    pub revision: u64,
}

impl Atlas {
    pub fn new() -> Self {
        Atlas { data: vec![0u8; (ATLAS_SIZE * ATLAS_SIZE) as usize], ..Atlas::default() }
    }

    pub fn slot(&self, key: &str) -> Option<AtlasSlot> {
        self.slots.get(key).copied()
    }

    /// Pack a bitmap in, or return the existing slot. None when the atlas is full (a rebuild with
    /// fewer lines is the caller's answer; in practice a song's visible rows fit easily).
    pub fn pack(
        &mut self,
        key: &str,
        width: u32,
        height: u32,
        data: &[u8],
        origin_x: f32,
        origin_y: f32,
    ) -> Option<AtlasSlot> {
        if let Some(slot) = self.slots.get(key) {
            return Some(*slot);
        }
        if width == 0 || height == 0 || width > ATLAS_SIZE || height > ATLAS_SIZE {
            return None;
        }
        if self.shelf_x + width > ATLAS_SIZE {
            self.shelf_y += self.shelf_h;
            self.shelf_x = 0;
            self.shelf_h = 0;
        }
        if self.shelf_y + height > ATLAS_SIZE {
            return None;
        }
        let slot = AtlasSlot { x: self.shelf_x, y: self.shelf_y, width, height, origin_x, origin_y };
        for row in 0..height {
            let from = (row * width) as usize;
            let to = ((self.shelf_y + row) * ATLAS_SIZE + self.shelf_x) as usize;
            self.data[to..to + width as usize].copy_from_slice(&data[from..from + width as usize]);
        }
        self.shelf_x += width;
        self.shelf_h = self.shelf_h.max(height);
        self.slots.insert(key.to_owned(), slot);
        self.revision += 1;
        Some(slot)
    }
}

/// The per-line cache key: content, size and wrap width decide the bitmaps.
pub fn row_key(seed: &str, line_index: usize, row_index: usize, font_px: f32, max_width: f32) -> String {
    format!("{seed}:{line_index}:{row_index}:{font_px:.0}:{max_width:.0}")
}

/// Re-exported for the fill computation.
pub fn line_timings(line: &folia_core::Line) -> Vec<GraphemeTiming> {
    grapheme_timeline(line)
}
