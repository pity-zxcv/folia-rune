// Monet (莫奈): a poster with the lyric rail on the left and a portrait on the right.

mod ink;
mod layout;
mod motion;
mod poster;
mod presence;
mod rail;
mod spectrum;
mod text;
mod tuning;

pub use layout::{Layout, layout};
pub use poster::{Cache, interaction, update};
pub use spectrum::{
    active_bar_height, energy, envelope, pulse, sample_raw_spectrum_profile, sample_spectrum_profile, wave,
};
pub use text::{Shaped, shape};
pub use tuning::manifest;

use folia_visualizer_core::canvas::Frame;
use folia_visualizer_core::core::{Point, Size};

use crate::{Place, Scene};

/// MONET_HANDOFF_TEXT_SWITCH — where on the hand-off (0..1) the words change
/// song: its halfway mark, the audio crossover (upstream handoffProgress).
pub const MONET_HANDOFF_TEXT_SWITCH: f64 = 0.5;

/// resolveMonetSongText, verbatim: the words are the props' until the
/// hand-off has passed the crossover, the incoming song's after. Returns a
/// shallow clone with the text state swapped — the port's Scene is built
/// fresh per frame, so the clone costs no extra glyphs. Only Monet resolves
/// this upstream; the other styles never switch lyric text mid-blend.
pub fn resolve_song_text<'a>(scene: &Scene<'a>) -> Scene<'a> {
    let crossed = scene
        .automix_handoff_progress
        .is_some_and(|progress| progress >= MONET_HANDOFF_TEXT_SWITCH);
    if !crossed {
        return scene.clone();
    }
    let Some(handoff) = &scene.handoff else {
        return scene.clone();
    };
    let mut resolved = scene.clone();
    resolved.lyrics = handoff.lyrics;
    resolved.time = handoff.time;
    resolved.seed = handoff.seed;
    resolved.title = handoff.title.to_owned();
    resolved.artist = handoff.artist.to_owned();
    resolved.album = handoff.album.to_owned();
    resolved
}

/// The lyric-clock position a click at `at` starts from: the line box under it, or nothing.
pub fn line_at(scene: &Scene<'_>, size: Size, at: Point) -> Option<f64> {
    let resolved = resolve_song_text(scene);
    let scene = &resolved;
    let offset = tuning::offset(&scene.tuning);
    let layout = layout::layout(scene, size, offset);
    let boxes = rail::boxes(scene, &layout);
    boxes
        .iter()
        .rev()
        .find(|(_, rect)| rect.contains(at))
        .and_then(|(index, _)| scene.lyrics.lines.get(*index))
        .map(|line| line.start)
}

/// The line boxes of the rail as drawn at `scene.time`; exposed for hit tests in other crates.
pub fn rail_boxes(scene: &Scene<'_>, layout: &Layout) -> Vec<(usize, folia_visualizer_core::core::Rectangle)> {
    rail::boxes(&resolve_song_text(scene), layout)
}

pub use crate::{LyricEvent as Event, PortraitOffset};

/// Draws the poster on a stage of `size`; `place` maps the stage onto the canvas for clipped parts.
pub fn draw(scene: &Scene<'_>, cache: &mut Cache, frame: &mut Frame, size: Size, place: Place) {
    // resolveMonetSongText: at the audio crossover the words — and with them
    // the seed, so the intro of the new song runs — become the incoming
    // song's own, exactly upstream.
    let resolved = resolve_song_text(scene);
    let scene = &resolved;
    let decor_elapsed = scene.stage.is_none().then(|| cache.decor_elapsed(scene.seed));
    decorations(scene, frame, size, decor_elapsed);
    poster::draw(scene, cache, frame, size, place);
}

fn decorations(scene: &Scene<'_>, frame: &mut Frame, size: Size, decor_elapsed: Option<f64>) {
    let icons = &scene.theme.lyrics_icons;
    if icons.is_empty() {
        return;
    }
    for i in 0..10usize {
        if (i * 37 + 11) % 100 <= 20 {
            continue;
        }
        let Some(outline) = crate::theme_icons::outline(&icons[i % icons.len()]) else { continue };
        let width = (46 + (i * 53) % 40) as f32;
        let x = ((i * 127 + 43) % 80 + 10) as f32 * size.width / 100.0;
        let y = ((i * 211 + 17) % 80 + 5) as f32 * size.height / 100.0;
        let rotation = ((i * 97) % 360) as f32;
        let opacity = 0.06 + ((i * 31) % 12) as f32 / 100.0;
        let phase = if let Some(elapsed) = decor_elapsed {
            ((elapsed - ((i * 41) % 80) as f64 / 10.0).max(0.0) / (20 + (i * 71) % 20) as f64).fract() * 4.0
        } else {
            0.0
        };
        let at = phase.floor() as usize;
        let blend = crate::anim::Ease::new(0.42, 0.0, 0.58, 1.0).at(phase.fract()) as f32;
        let sample = |values: [f32; 5]| values[at] + (values[at + 1] - values[at]) * blend;
        let direction = if i % 2 == 0 { -1.0 } else { 1.0 };
        let (dx, dy, turn, alpha) = if scene.stage.is_some() {
            (0.0, 0.0, rotation, opacity)
        } else {
            (
                sample([-15.0, 25.0, -10.0, 20.0, -15.0]) * direction,
                sample([40.0, -60.0, 20.0, -40.0, 40.0]) * direction,
                rotation + sample([0.0, 120.0, 60.0, 180.0, 0.0]) * direction,
                opacity * sample([0.6, 1.2, 1.0, 1.3, 0.7]),
            )
        };
        crate::theme_icons::draw(
            frame,
            &outline,
            Point::new(x + dx + width / 2.0, y + dy + width / 2.0),
            width,
            turn.to_radians(),
            crate::color(scene.theme.secondary, alpha),
            1.0,
        );
    }
}
