// Vendored `iced_core::text` enums + `iced_graphics::text` shaping helpers + a cosmic-text
// [`Paragraph`]. These are the layout/measure primitives the canvas text path and the lyric
// layout parity tests rely on; they use this crate's `font_system` so font resolution matches
// the glyph sprite pipeline exactly.

use crate::font::{Font, font_system, to_attributes};
use crate::geom::{Color, Pixels, Size};
use crate::geom::alignment;

use std::sync::Arc;

/// The horizontal alignment of some text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Alignment {
    /// No specific alignment.
    ///
    /// Content will be aligned to the left in Left-to-Right contexts and to
    /// the right in Right-to-Left contexts.
    #[default]
    Default,

    /// Align to the left.
    Left,

    /// Align to the center.
    Center,

    /// Align to the right.
    Right,

    /// Justify the text.
    Justified,
}

/// The height of a line of text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineHeight {
    /// A factor of the size of the text (e.g. `1.2`).
    Relative(f32),

    /// An absolute height in logical pixels.
    Absolute(Pixels),
}

impl LineHeight {
    /// The default [`LineHeight`].
    ///
    /// It is currently `1.2`.
    pub const DEFAULT: Self = Self::Relative(1.2);

    /// Computes the [`LineHeight`] as absolute pixels for the given font size.
    pub fn to_absolute(self, size: impl Into<Pixels>) -> Pixels {
        match self {
            Self::Relative(factor) => Pixels(size.into().0 * factor),
            Self::Absolute(pixels) => pixels,
        }
    }
}

impl Default for LineHeight {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The shaping strategy of some text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Shaping {
    /// The shaper will use the fastest strategy for the given text.
    ///
    /// Currently, this means that the text will be shaped with a basic font
    /// shaping strategy if it contains only ASCII characters.
    #[default]
    Auto,

    /// No advanced font shaping will be used.
    ///
    /// This can be used to speed up text rendering when font aesthetics
    /// and correctness are not crucial.
    Basic,

    /// Full font shaping will be used.
    Advanced,
}

/// The strategy used to wrap text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Wrapping {
    /// Do not wrap text.
    None,

    /// Wrap text at word boundaries.
    #[default]
    Word,

    /// Wrap text at individual glyphs.
    Glyph,

    /// Wrap text at word boundaries and, if a word does not fit,
    /// inside the word.
    WordOrGlyph,
}

/// A bunch of text.
#[derive(Debug, Clone, PartialEq)]
pub struct Text<Content = String, FontType = Font> {
    /// The content of the text.
    pub content: Content,

    /// The bounds of the text.
    pub bounds: Size,

    /// The size of the text in logical pixels.
    pub size: Pixels,

    /// The line height of the text.
    pub line_height: LineHeight,

    /// The font of the text.
    pub font: FontType,

    /// The horizontal alignment of the text.
    pub align_x: Alignment,

    /// The vertical alignment of the text.
    pub align_y: alignment::Vertical,

    /// The shaping strategy of the text.
    pub shaping: Shaping,

    /// The wrapping strategy of the text.
    pub wrapping: Wrapping,
}

/// Measures the dimensions of the given [`cosmic_text::Buffer`].
pub fn measure(buffer: &cosmic_text::Buffer) -> (Size, bool) {
    let (width, height, has_rtl) = buffer.layout_runs().fold(
        (0.0, 0.0, false),
        |(width, height, has_rtl), run| {
            (
                run.line_w.max(width),
                height + run.line_height,
                has_rtl || run.rtl,
            )
        },
    );

    (Size::new(width, height), has_rtl)
}

/// Aligns the given [`cosmic_text::Buffer`] with the given [`Alignment`]
/// and returns its minimum [`Size`].
pub fn align(
    buffer: &mut cosmic_text::Buffer,
    font_system: &mut cosmic_text::FontSystem,
    alignment: Alignment,
) -> Size {
    let (min_bounds, has_rtl) = measure(buffer);
    let mut needs_relayout = has_rtl;

    if let Some(align) = to_align(alignment) {
        let has_multiple_lines = buffer.lines.len() > 1
            || buffer.lines.first().is_some_and(|line| {
                line.layout_opt().is_some_and(|layout| layout.len() > 1)
            });

        if has_multiple_lines {
            for line in &mut buffer.lines {
                let _ = line.set_align(Some(align));
            }

            needs_relayout = true;
        } else if let Some(line) = buffer.lines.first_mut() {
            needs_relayout = line.set_align(None);
        }
    }

    if needs_relayout {
        buffer.set_size(
            font_system,
            Some(min_bounds.width),
            Some(min_bounds.height),
        );
    }

    min_bounds
}

fn to_align(alignment: Alignment) -> Option<cosmic_text::Align> {
    match alignment {
        Alignment::Default => None,
        Alignment::Left => Some(cosmic_text::Align::Left),
        Alignment::Center => Some(cosmic_text::Align::Center),
        Alignment::Right => Some(cosmic_text::Align::Right),
        Alignment::Justified => Some(cosmic_text::Align::Justified),
    }
}

/// Converts some [`Shaping`] strategy to a [`cosmic_text::Shaping`] strategy.
pub fn to_shaping(shaping: Shaping, text: &str) -> cosmic_text::Shaping {
    match shaping {
        Shaping::Auto => {
            if text.is_ascii() {
                cosmic_text::Shaping::Basic
            } else {
                cosmic_text::Shaping::Advanced
            }
        }
        Shaping::Basic => cosmic_text::Shaping::Basic,
        Shaping::Advanced => cosmic_text::Shaping::Advanced,
    }
}

/// Converts some [`Wrapping`] strategy to a [`cosmic_text::Wrap`] strategy.
pub fn to_wrap(wrapping: Wrapping) -> cosmic_text::Wrap {
    match wrapping {
        Wrapping::None => cosmic_text::Wrap::None,
        Wrapping::Word => cosmic_text::Wrap::Word,
        Wrapping::Glyph => cosmic_text::Wrap::Glyph,
        Wrapping::WordOrGlyph => cosmic_text::Wrap::WordOrGlyph,
    }
}

/// Converts some [`Color`] to a [`cosmic_text::Color`].
pub fn to_color(color: Color) -> cosmic_text::Color {
    let [r, g, b, a] = color.into_rgba8();

    cosmic_text::Color::rgba(r, g, b, a)
}

/// A laid-out paragraph of text backed by a [`cosmic_text::Buffer`] shaped in
/// this crate's [`font_system`].
///
/// Equivalent to iced's `text::Paragraph`; used by canvas `fill_text` fallbacks
/// and direct lyric measurement code.
#[derive(Clone)]
pub struct Paragraph(Arc<Internal>);

struct Internal {
    buffer: cosmic_text::Buffer,
    font: Font,
    shaping: Shaping,
    wrapping: Wrapping,
    align_x: Alignment,
    align_y: alignment::Vertical,
    bounds: Size,
    min_bounds: Size,
}

impl Paragraph {
    /// Creates a new empty [`Paragraph`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a [`Paragraph`] with the given [`Text`].
    pub fn with_text(text: Text<&str>) -> Self {
        let mut font_system = font_system().write().expect("Write font system");
        let font_system = &mut *font_system;

        let mut buffer = cosmic_text::Buffer::new(
            font_system,
            cosmic_text::Metrics::new(
                text.size.0,
                text.line_height.to_absolute(text.size).0,
            ),
        );

        buffer.set_size(
            font_system,
            Some(text.bounds.width),
            Some(text.bounds.height),
        );

        buffer.set_wrap(font_system, to_wrap(text.wrapping));

        buffer.set_text(
            font_system,
            text.content,
            &to_attributes(text.font),
            to_shaping(text.shaping, text.content),
            None,
        );

        let min_bounds = align(&mut buffer, font_system, text.align_x);

        Self(Arc::new(Internal {
            buffer,
            font: text.font,
            align_x: text.align_x,
            align_y: text.align_y,
            shaping: text.shaping,
            wrapping: text.wrapping,
            bounds: text.bounds,
            min_bounds,
        }))
    }

    /// Returns the [`cosmic_text::Buffer`] of the [`Paragraph`].
    pub fn buffer(&self) -> &cosmic_text::Buffer {
        &self.0.buffer
    }

    /// Returns the minimum [`Size`] of the [`Paragraph`].
    pub fn min_bounds(&self) -> Size {
        self.0.min_bounds
    }

    /// Returns the minimum width of the [`Paragraph`].
    pub fn min_width(&self) -> f32 {
        self.min_bounds().width
    }

    /// Returns the minimum height of the [`Paragraph`].
    pub fn min_height(&self) -> f32 {
        self.min_bounds().height
    }
}

impl Default for Paragraph {
    fn default() -> Self {
        Self::with_text(Text {
            content: "",
            bounds: Size::ZERO,
            size: Pixels(16.0),
            line_height: LineHeight::default(),
            font: Font::default(),
            align_x: Alignment::default(),
            align_y: alignment::Vertical::Top,
            shaping: Shaping::default(),
            wrapping: Wrapping::default(),
        })
    }
}

impl std::fmt::Debug for Paragraph {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let internal = &self.0;
        f.debug_struct("Paragraph")
            .field("font", &internal.font)
            .field("shaping", &internal.shaping)
            .field("wrapping", &internal.wrapping)
            .field("align_x", &internal.align_x)
            .field("align_y", &internal.align_y)
            .field("bounds", &internal.bounds)
            .field("min_bounds", &internal.min_bounds)
            .finish_non_exhaustive()
    }
}
