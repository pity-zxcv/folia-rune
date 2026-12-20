//! Frosted glass panels — the rune port of Folia's floating-panel surfaces.
//!
//! ## Provenance of the numbers
//!
//! The Electron original used `backdrop-filter: blur()` for these panels. The
//! iced port **could not** — iced has no backdrop readback — so production
//! iced compensates with more opaque fills. rune's `El::backdrop_blur`
//! restores the original effect; the spec here therefore combines:
//!
//! - **production iced geometry** (`folia-ui/src/command_palette.rs`, the
//!   flagship floating panel): palette radius 24, 1 px hairline in the ink
//!   colour at alpha 0.12 dark / 0.10 daylight, drop shadow black 25% with
//!   25 px vertical offset and 50 px blur; inner cards radius 16;
//! - **the blur sigmas and tint alphas the spike machine-verified**
//!   (`spike-2026-12/arms/arm-c-rune`): panels blur 24 over a white 8% tint,
//!   modals blur 32 under a near-opaque surface, scrims black 40% + blur 8.
//!
//! Drop shadows are not part of these constructors: rune clips layer shadows
//! to effects differently than iced and the shadow is a caller concern
//! (`.shadow(...)` composes on the returned element).

use rune::{Color, El, el};

/// One glass panel recipe. Colours are straight-alpha; `tint` and `border`
/// carry their alpha in the colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassSpec {
    /// Corner radius in points (production: 24 palette, 16 cards/modals).
    pub radius: f32,
    /// Backdrop blur sigma in points. `0.0` disables the blur.
    pub blur: f32,
    /// Fill tint over the blurred backdrop.
    pub tint: Color,
    /// Hairline border colour (production: ink at 0.12 dark / 0.10 daylight).
    pub border: Color,
    /// Hairline width in points (production: 1).
    pub border_width: f32,
}

impl GlassSpec {
    /// The command-palette-style floating panel: radius 24, blur 24 over a
    /// white 8% tint, ink hairline at the production alpha for the theme's
    /// daylight-ness.
    pub fn palette(ink: Color, daylight: bool) -> Self {
        Self {
            radius: 24.0,
            blur: 24.0,
            tint: Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 },
            border: Color { a: if daylight { 0.10 } else { 0.12 }, ..ink },
            border_width: 1.0,
        }
    }

    fn wall_tools(daylight: bool, radius: f32) -> Self {
        Self {
            radius,
            blur: crate::tokens_upstream::wall_tools::BLUR,
            tint: crate::tokens_upstream::wall_tools::fill(daylight),
            border: crate::tokens_upstream::wall_tools::border(daylight),
            border_width: 1.0,
        }
    }

    /// The wall-tools panel (`WallToolsButton.css`): black 40% over blur 24 in
    /// dark mode, white 62% in daylight — not the command palette's white tint.
    pub fn wall_tools_panel(daylight: bool) -> Self {
        Self::wall_tools(daylight, crate::tokens_upstream::wall_tools::PANEL_RADIUS)
    }

    /// The queue island floating above the wall-tools panel: the same glass,
    /// with upstream's 20px radius (`WallToolsQueueIsland.css`).
    pub fn wall_tools_island(daylight: bool) -> Self {
        Self::wall_tools(daylight, crate::tokens_upstream::wall_tools::ISLAND_RADIUS)
    }

    /// The card/modal inner surface: radius 16, heavier blur under a
    /// near-opaque surface colour so text stays readable (spike modal
    /// semantics: surface 90% over blur 32).
    pub fn modal(surface: Color, ink: Color, daylight: bool) -> Self {
        Self {
            radius: 16.0,
            blur: 32.0,
            tint: Color { a: 0.9, ..surface },
            border: Color { a: if daylight { 0.10 } else { 0.15 }, ..ink },
            border_width: 1.0,
        }
    }

    /// The dimming scrim behind modals (spike: black 40% + blur 8).
    pub fn scrim() -> Self {
        Self { radius: 0.0, blur: 8.0, tint: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.4 }, border: Color::TRANSPARENT, border_width: 0.0 }
    }
}

/// A glass panel element: rounded, tinted, backdrop-blurred, hairlined.
/// Children stack inside in painter order.
pub fn panel(key: &'static str, spec: GlassSpec) -> El {
    let mut panel = el().key(key).radius(spec.radius).fill(spec.tint).border(spec.border_width, spec.border);
    if spec.blur > 0.0 {
        panel = panel.backdrop_blur(spec.blur);
    }
    panel
}

/// A full-frame modal scrim: dims and blurs everything behind it.
/// `on_press` typically closes the modal (production/scrim semantics —
/// clicking outside dismisses).
pub fn scrim<S: 'static>(key: &'static str, on_press: impl Fn(&mut S, &mut rune::Tx) + 'static) -> El {
    panel(key, GlassSpec::scrim()).absolute(0.0, 0.0).w_full().h_full().center().on_press(on_press)
}
