//! The morph flight carrier — upstream `CollectionMorphOverlay.tsx` reduced to
//! what rune's 2D absolute renderer can draw honestly.
//!
//! Upstream truth kept: the flight motion curve is the spring of
//! `flight_progress` over FLIGHT_MS 460 exactly; the frame interpolates the
//! captured card rect to the landing rect by that curve; the frame's edge is
//! lit only in the air (EDGE_PEAK 0.9 through flight_edge keyframes); the
//! carrier dissolves over the landed card in HANDOVER_MS 140 once down; a
//! flight with nowhere to land shrinks to NO_LANDING_SCALE 0.86 and fades
//! where it is; END_MARGIN_MS 250 after the animation should have ended the
//! flight is ended anyway. The carrier takes no input and blocks none.
//!
//! Documented reductions (all upstream-mechanism, no rune analog yet): no
//! waiting-for-landing probes (the port resolves landing rects when the
//! flight arms), no mid-flight turn into a different picture, no scatter
//! push of the surrounding cards, the end cards stay drawn beneath the
//! carrier instead of hiding (the carrier is opaque over its own rect, so
//! the double-draw is not visible in practice).

use rune::{col, el, text, Color, El, TextStyle};

use crate::state::AppState;
use folia_ui_rune::cover::{cover_cell, CoverGridSpec, CoverLibrary};
use folia_ui_rune::morph::{flight_progress, FLIGHT_MS, HANDOVER_MS};
use folia_ui_rune::morph_flight::{flight_edge_stays, sample_keyframes};

/// CollectionMorphOverlay.tsx END_MARGIN_MS.
const END_MARGIN_MS: f32 = 250.0;
/// NO_LANDING_SCALE.
const NO_LANDING_SCALE: f32 = 0.86;

/// The whole-life seconds clock of the active flight: Some((elapsed_ms,
/// in_flight)) while a carrier draws.
fn flight_clock(s: &AppState) -> Option<(f32, bool)> {
    let (_, started, _) = s.morph_flight.as_ref()?;
    let elapsed = started.elapsed().as_secs_f32() * 1000.0;
    if elapsed > FLIGHT_MS + HANDOVER_MS + END_MARGIN_MS {
        return None;
    }
    Some((elapsed, elapsed < FLIGHT_MS))
}

/// The pump half: true while a carrier needs frames. Clears the flight when
/// the end margin passes — upstream's "a hidden window does not advance
/// animations" guard.
pub fn pump_morph_flight(s: &mut AppState) -> bool {
    if s.morph_flight.is_none() {
        return false;
    }
    if flight_clock(s).is_none() {
        s.morph_flight = None;
        return false;
    }
    true
}

pub fn morph_overlay(s: &AppState) -> Option<El> {
    let (elapsed, in_flight) = flight_clock(s)?;
    let (pending, _, target) = s.morph_flight.as_ref()?;
    let from = pending.card.rect;
    let bg = s.config.theme.background;
    let fg = s.config.theme.primary;
    let paper = rune::Color {
        r: rune::color::srgb_decode(bg.r as f32 / 255.0),
        g: rune::color::srgb_decode(bg.g as f32 / 255.0),
        b: rune::color::srgb_decode(bg.b as f32 / 255.0),
        a: 1.0,
    };
    let ink = rune::Color {
        r: rune::color::srgb_decode(fg.r as f32 / 255.0),
        g: rune::color::srgb_decode(fg.g as f32 / 255.0),
        b: rune::color::srgb_decode(fg.b as f32 / 255.0),
        a: 1.0,
    };

    let t = (elapsed / FLIGHT_MS).clamp(0.0, 1.0);
    let progress = flight_progress(t);

    // The frame's rect this frame. Handover holds the landing pose; the
    // no-landing flight shrinks and fades where it is.
    let frame = if let Some(target) = target {
        if in_flight {
            from.lerp(*target, progress)
        } else {
            *target
        }
    } else {
        let shrink = if in_flight {
            1.0 + (NO_LANDING_SCALE - 1.0) * progress
        } else {
            NO_LANDING_SCALE
        };
        let (cx, cy) = from.center();
        let w = from.width * shrink;
        let h = from.height * shrink;
        folia_ui_rune::morph::MorphRect::new(cx - w / 2.0, cy - h / 2.0, w, h)
    };

    // Opacities: the edge only in the air, the whole carrier dissolving over
    // the landed card in the handover, the no-landing flight fading out.
    let edge_opacity = if in_flight {
        sample_keyframes(&flight_edge_stays(), t)
    } else {
        0.0
    };
    let mut carrier_opacity = 1.0f32;
    if !in_flight {
        let dissolve = ((elapsed - FLIGHT_MS) / HANDOVER_MS).clamp(0.0, 1.0);
        carrier_opacity *= 1.0 - dissolve;
    }
    if target.is_none() && in_flight {
        carrier_opacity *= 1.0 - progress;
    }
    if carrier_opacity <= 0.001 {
        return None;
    }

    let mut carrier = el()
        .key("morph_carrier")
        .absolute(frame.x, frame.y)
        .w(frame.width.max(1.0))
        .h(frame.height.max(1.0))
        .radius(pending.card.radius.max(0.0))
        .fill(Color { a: 0.94 * carrier_opacity, ..paper })
        .border(
            if edge_opacity > 0.01 { 1.5 } else { 0.5 },
            Color { a: (0.14 + edge_opacity * 0.5) * carrier_opacity, ..ink },
        )
        .clip_x()
        .clip_y();

    // The picture piece: covers the frame minus its padding, cover-sized.
    if let Some(ref url) = pending.card.url {
        let path = std::path::PathBuf::from(url);
        let pad = 6.0f32;
        let cell = (frame.width - pad * 2.0).max(1.0);
        let spec = CoverGridSpec { cell, gap: 0.0, radius: (pending.card.radius - pad).max(2.0) };
        let scale = s.window_scale();
        carrier = carrier.child(
            el()
                .key("morph_carrier_picture")
                .absolute(pad, pad)
                .child(cover_cell("morph_carrier_cover".to_owned(), s.image_cache(), &path, spec, scale)),
        );
    }

    // The title piece: bottom strip as the card draws it.
    if let Some(ref title) = pending.card.title {
        carrier = carrier.child(
            col()
                .key("morph_carrier_title")
                .absolute(0.0, (frame.height - 30.0).max(0.0))
                .w(frame.width.max(1.0))
                .px(8.0)
                .py(4.0)
                .child(
                    text(title.clone())
                        .font(TextStyle::new(11.5, 600.0))
                        .color(Color { a: carrier_opacity, ..ink }),
                ),
        );
    }

    Some(carrier.opacity(carrier_opacity))
}
