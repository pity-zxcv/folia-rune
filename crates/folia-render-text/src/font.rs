// Vendored from iced_core::font (iced 0.14): field-identical so conversion at the iced boundary is
// a literal copy. Keeps the text stack iced-free; folia-render exposes the iced-typed shims.

use std::hash::Hash;
use std::sync::{OnceLock, RwLock};

/// A font.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Font {
    /// The [`Family`] of the [`Font`].
    pub family: Family,
    /// The [`Weight`] of the [`Font`].
    pub weight: Weight,
    /// The [`Stretch`] of the [`Font`].
    pub stretch: Stretch,
    /// The [`Style`] of the [`Font`].
    pub style: Style,
}

impl Font {
    /// A non-monospaced sans-serif font with normal [`Weight`].
    pub const DEFAULT: Font = Font {
        family: Family::SansSerif,
        weight: Weight::Normal,
        stretch: Stretch::Normal,
        style: Style::Normal,
    };

    /// A monospaced font with normal [`Weight`].
    pub const MONOSPACE: Font = Font {
        family: Family::Monospace,
        ..Self::DEFAULT
    };

    /// Creates a non-monospaced [`Font`] with the given [`Family::Name`] and
    /// normal [`Weight`].
    pub const fn with_name(name: &'static str) -> Self {
        Font {
            family: Family::Name(name),
            ..Self::DEFAULT
        }
    }
}

/// A font family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Family {
    /// The name of a font family of choice.
    Name(&'static str),

    /// Serif fonts represent the formal text style for a script.
    Serif,

    /// Glyphs in sans-serif fonts, as the term is used in CSS, are generally low
    /// contrast and have stroke endings that are plain — without any flaring,
    /// cross stroke, or other ornamentation.
    #[default]
    SansSerif,

    /// Glyphs in cursive fonts generally use a more informal script style, and
    /// the result looks more like handwritten pen or brush writing than printed
    /// letterwork.
    Cursive,

    /// Fantasy fonts are primarily decorative or expressive fonts that contain
    /// decorative or expressive representations of characters.
    Fantasy,

    /// The sole criterion of a monospace font is that all glyphs have the same
    /// fixed width.
    Monospace,
}

/// The weight of some text.
#[allow(missing_docs)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Weight {
    Thin,
    ExtraLight,
    Light,
    #[default]
    Normal,
    Medium,
    Semibold,
    Bold,
    ExtraBold,
    Black,
}

/// The width of some text.
#[allow(missing_docs)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Stretch {
    UltraCondensed,
    ExtraCondensed,
    Condensed,
    SemiCondensed,
    #[default]
    Normal,
    SemiExpanded,
    Expanded,
    ExtraExpanded,
    UltraExpanded,
}

/// The style of some text.
#[allow(missing_docs)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Style {
    #[default]
    Normal,
    Italic,
    Oblique,
}

/// Returns the global [`cosmic_text::FontSystem`] for the iced-free text stack.
///
/// fontdb face IDs are local to a `FontSystem`; callers shaping in one system must rasterize and
/// draw with the same one. `typeface::install` keeps this database and iced's configured
/// identically.
pub fn font_system() -> &'static RwLock<cosmic_text::FontSystem> {
    static FONT_SYSTEM: OnceLock<RwLock<cosmic_text::FontSystem>> = OnceLock::new();
    FONT_SYSTEM.get_or_init(|| RwLock::new(cosmic_text::FontSystem::new()))
}

/// Converts a [`Font`] to [`cosmic_text::Attrs`].
pub fn to_attributes(font: Font) -> cosmic_text::Attrs<'static> {
    cosmic_text::Attrs::new()
        .family(to_family(font.family))
        .weight(to_weight(font.weight))
        .stretch(to_stretch(font.stretch))
        .style(to_style(font.style))
}

fn to_family(family: Family) -> cosmic_text::Family<'static> {
    match family {
        Family::Name(name) => cosmic_text::Family::Name(name),
        Family::SansSerif => cosmic_text::Family::SansSerif,
        Family::Serif => cosmic_text::Family::Serif,
        Family::Cursive => cosmic_text::Family::Cursive,
        Family::Fantasy => cosmic_text::Family::Fantasy,
        Family::Monospace => cosmic_text::Family::Monospace,
    }
}

fn to_weight(weight: Weight) -> cosmic_text::Weight {
    match weight {
        Weight::Thin => cosmic_text::Weight::THIN,
        Weight::ExtraLight => cosmic_text::Weight::EXTRA_LIGHT,
        Weight::Light => cosmic_text::Weight::LIGHT,
        Weight::Normal => cosmic_text::Weight::NORMAL,
        Weight::Medium => cosmic_text::Weight::MEDIUM,
        Weight::Semibold => cosmic_text::Weight::SEMIBOLD,
        Weight::Bold => cosmic_text::Weight::BOLD,
        Weight::ExtraBold => cosmic_text::Weight::EXTRA_BOLD,
        Weight::Black => cosmic_text::Weight::BLACK,
    }
}

fn to_stretch(stretch: Stretch) -> cosmic_text::Stretch {
    match stretch {
        Stretch::UltraCondensed => cosmic_text::Stretch::UltraCondensed,
        Stretch::ExtraCondensed => cosmic_text::Stretch::ExtraCondensed,
        Stretch::Condensed => cosmic_text::Stretch::Condensed,
        Stretch::SemiCondensed => cosmic_text::Stretch::SemiCondensed,
        Stretch::Normal => cosmic_text::Stretch::Normal,
        Stretch::SemiExpanded => cosmic_text::Stretch::SemiExpanded,
        Stretch::Expanded => cosmic_text::Stretch::Expanded,
        Stretch::ExtraExpanded => cosmic_text::Stretch::ExtraExpanded,
        Stretch::UltraExpanded => cosmic_text::Stretch::UltraExpanded,
    }
}

fn to_style(style: Style) -> cosmic_text::Style {
    match style {
        Style::Normal => cosmic_text::Style::Normal,
        Style::Italic => cosmic_text::Style::Italic,
        Style::Oblique => cosmic_text::Style::Oblique,
    }
}
