//! The glyph source (`metaphorGlyphs.ts`): each glyph rasterized once, its alpha blurred twice —
//! tight (radius 1: thresholding it back out keeps edges clean at any zoom) and wide (radius 6:
//! the cloud a glyph condenses from, and what lets it fuse with nearby metaballs). Stroke-dense
//! glyphs (CJK) use a lighter weight and a fainter wide channel, because thresholded ink fattens
//! strokes and dense bold strokes would smear together.
//!
//! The original rasterizes on a 2D canvas; here cosmic-text's swash scaler produces the same
//! alpha bitmaps through iced's shared font system. The three-pass box blur is identical.

use std::cell::RefCell;
use std::collections::HashMap;

use folia_render_text::cosmic_text::{Align, Attrs, Buffer, Family, Metrics, Shaping, SwashCache, Weight};
use folia_render_text::font_system;

thread_local! {
    static SWASH: RefCell<SwashCache> = RefCell::new(SwashCache::new());
}

/// Glyph height within a cell, padding around it, cell size.
pub const GLYPH_EM: usize = 72;
const PAD: usize = 28;
pub const GLYPH_CELL: usize = GLYPH_EM + PAD * 2;
/// A cell's side in the world, as a multiple of the glyph height.
pub const GLYPH_WORLD: f64 = GLYPH_CELL as f64 / GLYPH_EM as f64;

const CELL: usize = GLYPH_CELL;
const BASELINE: f32 = 0.86;
const TIGHT_RADIUS: usize = 1;
const WIDE_RADIUS: usize = 6;
const WIDE_GAIN: f32 = 1.5;
/// Stroke-dense glyphs cap at this weight, and their wide channel scales down.
const DENSE_WEIGHT: u16 = 500;
const DENSE_WIDE: f32 = 0.6;
const CACHE_LIMIT: usize = 400;
/// Prefix marking a note glyph (the line art's serif italic annotations).
pub const NOTE_PREFIX: char = '\u{0001}';
const ATLAS_COLUMNS: usize = 8;

fn dense_char(c: char) -> bool {
    ('\u{2e80}'..='\u{2fdf}').contains(&c)
        || ('\u{3040}'..='\u{30ff}').contains(&c)
        || ('\u{3400}'..='\u{4dbf}').contains(&c)
        || ('\u{4e00}'..='\u{9fff}').contains(&c)
        || ('\u{ac00}'..='\u{d7af}').contains(&c)
        || ('\u{f900}'..='\u{faff}').contains(&c)
}

/// One-direction box blur pass (sliding window sum, zero outside).
fn blur_lines(source: &[f32], target: &mut [f32], radius: usize, step: usize, line_step: usize) {
    let window = (radius * 2 + 1) as f32;
    for line in 0..CELL {
        let base = line * line_step;
        let mut sum = 0.0f32;
        for index in 0..=radius {
            sum += source.get(base + index * step).copied().unwrap_or(0.0);
        }
        for index in 0..CELL {
            target[base + index * step] = sum / window;
            let add = index + radius + 1;
            let drop = index as isize - radius as isize;
            if add < CELL {
                sum += source.get(base + add * step).copied().unwrap_or(0.0);
            }
            if drop >= 0 {
                sum -= source.get(base + drop as usize * step).copied().unwrap_or(0.0);
            }
        }
    }
}

/// Three box passes approximate a gaussian; result ends in `buffer`.
fn blur(buffer: &mut [f32], scratch: &mut [f32], radius: usize) {
    for _ in 0..3 {
        blur_lines(buffer, scratch, radius, 1, CELL);
        blur_lines(scratch, buffer, radius, CELL, 1);
    }
}

/// Rasterize `text` at `weight` into the cell's alpha channel, positioned as the original's
/// canvas drew it: horizontally centered, alphabetic baseline at PAD + EM×0.86.
fn rasterize(text: &str, weight: Weight, family: Family<'_>) -> Vec<f32> {
    let mut pixels = vec![0f32; CELL * CELL];
    let mut fonts = font_system().write().unwrap_or_else(std::sync::PoisonError::into_inner);
    let system = &mut *fonts;
    let metrics = Metrics::new(GLYPH_EM as f32, GLYPH_EM as f32);
    let mut buffer = Buffer::new(system, metrics);
    let attrs = Attrs::new().weight(weight).family(family);
    let placed = {
        let mut view = buffer.borrow_with(system);
        view.set_size(None, None);
        view.set_text(text, &attrs, Shaping::Advanced, Some(Align::Left));
        view.shape_until_scroll(true);
        view.layout_runs()
            .flat_map(|run| {
                let line_y = run.line_y;
                let glyphs: Vec<_> =
                    run.glyphs.iter().map(move |glyph| (glyph.physical((0.0, line_y), 1.0), glyph.w)).collect();
                glyphs
            })
            .collect::<Vec<_>>()
    };
    let advance: f32 = placed.iter().map(|(_, w)| *w).sum();
    SWASH.with(|shared| {
        let mut cache = shared.borrow_mut();
        for (physical, _) in placed {
            let Some(image) = cache.get_image(system, physical.cache_key).as_ref() else { continue };
            let place = image.placement;
            // The original draws with textAlign center and an alphabetic baseline at PAD + EM×0.86:
            // the pen starts half the advance left of center, the bitmap lands at the pen plus its
            // left/top bearing (top is in font units, upward).
            let baseline_y = PAD as f32 + GLYPH_EM as f32 * BASELINE;
            let offset_x = CELL as f32 / 2.0 - advance / 2.0 + physical.x as f32 + place.left as f32;
            let offset_y = baseline_y - place.top as f32;
            for row in 0..place.height as i32 {
                for column in 0..place.width as i32 {
                    let x = offset_x as i32 + column;
                    let y = offset_y as i32 + row;
                    if x < 0 || y < 0 || x >= CELL as i32 || y >= CELL as i32 {
                        continue;
                    }
                    let value = image.data[(row * place.width as i32 + column) as usize];
                    pixels[y as usize * CELL + x as usize] = value as f32 / 255.0;
                }
            }
        }
    });
    pixels
}

/// Measure `text`'s advance width in em through the same shaping path.
fn measure_width(text: &str, weight: Weight, family: Family<'_>) -> f64 {
    let mut fonts = font_system().write().unwrap_or_else(std::sync::PoisonError::into_inner);
    let system = &mut *fonts;
    let metrics = Metrics::new(GLYPH_EM as f32, GLYPH_EM as f32);
    let mut buffer = Buffer::new(system, metrics);
    let attrs = Attrs::new().weight(weight).family(family);
    let mut view = buffer.borrow_with(system);
    view.set_size(None, None);
    view.set_text(text, &attrs, Shaping::Advanced, Some(Align::Left));
    view.shape_until_scroll(true);
    let advance: f32 = view.layout_runs().flat_map(|run| run.glyphs.iter().map(|glyph| glyph.w)).sum();
    (advance / GLYPH_EM as f32).max(0.2) as f64
}

/// One glyph's cell: CELL×CELL pixels, two bytes each (tight, wide).
#[derive(Clone)]
enum GlyphFamily {
    Sans,
    Serif,
    Mono,
    Name(String),
}

impl GlyphFamily {
    fn cosmic(&self) -> Family<'_> {
        match self {
            GlyphFamily::Sans => Family::SansSerif,
            GlyphFamily::Serif => Family::Serif,
            GlyphFamily::Mono => Family::Monospace,
            GlyphFamily::Name(name) => Family::Name(name),
        }
    }
}

pub struct GlyphSource {
    weight: Weight,
    dense_weight: Weight,
    family: GlyphFamily,
    cells: HashMap<String, Vec<u8>>,
    advances: HashMap<String, f64>,
}

impl GlyphSource {
    pub fn new(weight: u16) -> Self {
        GlyphSource {
            weight: Weight(weight),
            dense_weight: Weight(weight.min(DENSE_WEIGHT)),
            family: GlyphFamily::Sans,
            cells: HashMap::new(),
            advances: HashMap::new(),
        }
    }

    /// The original `resolveThemeFontWeight(theme, 300)` and the first family of its resolved stack.
    /// cosmic-text's fontdb fallback supplies the later families; there is no per-family ordered
    /// stack parameter in its shaping attributes.
    pub fn themed(theme: &folia_core::Theme, fallback: u16) -> Self {
        let mut source = Self::new(theme.font_weight.unwrap_or(fallback).clamp(100, 900));
        source.family = theme.font_family.as_ref().map_or_else(
            || match theme.font_style {
                folia_core::ThemeFontStyle::Serif => GlyphFamily::Serif,
                folia_core::ThemeFontStyle::Mono => GlyphFamily::Mono,
                folia_core::ThemeFontStyle::Sans => GlyphFamily::Sans,
            },
            |name| GlyphFamily::Name(name.clone()),
        );
        source
    }

    /// A glyph's advance width in em. The key is the glyph itself or NOTE_PREFIX + glyph.
    pub fn measure(&mut self, key: &str) -> f64 {
        if let Some(advance) = self.advances.get(key) {
            return *advance;
        }
        // Layout measuring deliberately uses the regular face even for stroke-dense glyphs:
        // the original's `measure` passes `this.font`, while only rasterization switches to
        // the capped dense weight. Note glyphs still measure in their annotation face.
        let (text, weight) = if let Some(note) = key.strip_prefix(NOTE_PREFIX) {
            (note.to_owned(), Weight(500))
        } else {
            (key.to_owned(), self.weight)
        };
        let advance = measure_width(&text, weight, self.family.cosmic());
        if self.advances.len() >= CACHE_LIMIT * 2 {
            self.advances.clear();
        }
        self.advances.insert(key.to_owned(), advance);
        advance
    }

    fn resolve(&self, key: &str) -> (String, Weight) {
        if let Some(text) = key.strip_prefix(NOTE_PREFIX) {
            // Note glyphs use the serif italic annotation face; sans italic approximates it until
            // a serif stack is wired through the theme.
            return (text.to_owned(), Weight(500));
        }
        let dense = key.chars().next().is_some_and(dense_char);
        (key.to_owned(), if dense { self.dense_weight } else { self.weight })
    }

    /// The glyph's two-channel cell. Key as in `measure`.
    pub fn cell(&mut self, key: &str) -> &[u8] {
        if !self.cells.contains_key(key) {
            if self.cells.len() >= CACHE_LIMIT {
                self.cells.clear();
            }
            let (text, weight) = self.resolve(key);
            let dense = !key.starts_with(NOTE_PREFIX) && key.chars().next().is_some_and(dense_char);
            let wide_gain = if dense { WIDE_GAIN * DENSE_WIDE } else { WIDE_GAIN };
            let family = self.family.clone();
            let mut work = rasterize(&text, weight, family.cosmic());
            let mut wide = work.clone();
            let mut scratch = vec![0f32; CELL * CELL];
            blur(&mut work, &mut scratch, TIGHT_RADIUS);
            blur(&mut wide, &mut scratch, WIDE_RADIUS);
            let mut cell = vec![0u8; CELL * CELL * 2];
            for index in 0..CELL * CELL {
                cell[index * 2] = (work[index].min(1.0) * 255.0).round() as u8;
                cell[index * 2 + 1] = ((wide[index] * wide_gain).min(1.0) * 255.0).round() as u8;
            }
            self.cells.insert(key.to_owned(), cell);
        }
        &self.cells[key]
    }
}

/// The packed atlas: RGBA with R tight, G wide, eight columns.
pub struct Atlas {
    pub data: Vec<u8>,
    pub width: usize,
    pub height: usize,
    /// Each glyph's cell as (left, top, right, bottom) in 0..1, top being the data's first row.
    pub rects: HashMap<String, [f32; 4]>,
}

pub fn build_atlas(source: &mut GlyphSource, chars: &[String]) -> Atlas {
    let mut unique: Vec<String> = Vec::new();
    for char in chars {
        if !unique.contains(char) {
            unique.push(char.clone());
        }
    }
    let columns = ATLAS_COLUMNS.min(unique.len()).max(1);
    let rows = unique.len().div_ceil(columns).max(1);
    let width = columns * CELL;
    let height = rows * CELL;
    let mut data = vec![0u8; width * height * 4];
    let mut rects = HashMap::new();
    for (order, char) in unique.iter().enumerate() {
        let column = order % columns;
        let row = order / columns;
        let cell = source.cell(char).to_vec();
        for y in 0..CELL {
            for x in 0..CELL {
                let to = ((row * CELL + y) * width + column * CELL + x) * 4;
                let from = (y * CELL + x) * 2;
                data[to] = cell[from];
                data[to + 1] = cell[from + 1];
                data[to + 3] = 255;
            }
        }
        rects.insert(
            char.clone(),
            [
                column as f32 / columns as f32,
                row as f32 / rows as f32,
                (column + 1) as f32 / columns as f32,
                (row + 1) as f32 / rows as f32,
            ],
        );
    }
    Atlas { data, width, height, rects }
}
