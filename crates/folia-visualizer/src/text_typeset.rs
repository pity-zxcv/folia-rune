//! The typesetting foundation for fume, replacing pretext: cosmic-text shaping through iced's
//! shared font system, the same engine iced draws with — so measurement and drawing cannot
//! disagree. pretext breaks lines at UAX#14-ish opportunities with per-segment widths; cosmic's
//! `Wrap::WordOrGlyph` is the closest semantic (words where possible, anywhere a word overflows).
//! Where the original measures per segment and sums, we measure the shaped run as a whole:
//! internally consistent either way, and the fit/draw pipeline never mixes the two.
use folia_visualizer_core::core::Font;
use folia_render_text::cosmic_text::{self as ct};
use folia_render_text::{font_system, to_attributes};
/// A shaped glyph: byte range in the original text, pen position and advance within its line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypesetGlyph {
    pub start: usize,
    pub end: usize,
    pub x: f32,
    pub w: f32,
}
/// One visual line of a wrapped block.
#[derive(Debug, Clone, Default)]
pub struct TypesetLine {
    /// Byte range in the original text.
    pub start: usize,
    pub end: usize,
    pub width: f32,
    pub glyphs: Vec<TypesetGlyph>,
}
/// A block of text shaped and wrapped: the replacement for pretext's prepared+layout pair.
#[derive(Debug, Clone, Default)]
pub struct Typeset {
    pub lines: Vec<TypesetLine>,
    /// Widest visual line.
    pub width: f32,
    pub line_count: usize,
}
fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect()
}
/// Shape `text` at `font_size` with `line_height_px`, wrapping at `wrap_width` when set.
pub fn typeset(text: &str, font: Font, font_size: f32, line_height_px: f32, wrap_width: Option<f32>) -> Typeset {
    let Ok(mut guard) = font_system().write() else { return Typeset::default() };
    let system = &mut *guard;
    let mut buffer = ct::Buffer::new(system, ct::Metrics::new(font_size.max(1.0), line_height_px.max(1.0)));
    buffer.set_size(system, wrap_width, None);
    buffer.set_wrap(system, ct::Wrap::WordOrGlyph);
    buffer.set_text(system, text, &to_attributes(font), ct::Shaping::Advanced, None);
    buffer.shape_until_scroll(system, false);
    let starts = line_starts(text);
    let mut out = Typeset::default();
    for run in buffer.layout_runs() {
        let base = starts.get(run.line_i).copied().unwrap_or(0);
        let mut line = TypesetLine { width: run.line_w, ..TypesetLine::default() };
        for glyph in run.glyphs {
            line.glyphs.push(TypesetGlyph { start: base + glyph.start, end: base + glyph.end, x: glyph.x, w: glyph.w });
        }
        if let (Some(first), Some(last)) = (line.glyphs.first(), line.glyphs.last()) {
            line.start = first.start;
            line.end = last.end;
        }
        out.width = out.width.max(run.line_w);
        out.lines.push(line);
    }
    out.line_count = out.lines.len().max(1);
    out
}
/// The unwrapped width: pretext's `measureNaturalWidth`.
pub fn natural_width(text: &str, font: Font, font_size: f32) -> f32 {
    typeset(text, font, font_size, font_size.max(1.0) * 1.2, None).width
}
/// Pen x of byte offset `at` within a line: the start of the first glyph at or past it.
pub fn x_at(line: &TypesetLine, byte_offset: usize) -> f32 {
    line.glyphs
        .iter()
        .find(|glyph| glyph.start >= byte_offset || (glyph.start..glyph.end).contains(&byte_offset))
        .map_or(line.width, |glyph| glyph.x)
}
