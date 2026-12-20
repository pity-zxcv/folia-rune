//! The collection-morph pure cores — `morphGeometry.ts`, `morphScatter.ts`
//! and the cell comparison of `samePicture.ts`, ported verbatim. The DOM
//! carriers (measured card rects, WAAPI animations) are the overlay epic;
//! these functions are the truth the overlay will run on.

/// `COLLECTION_MORPH_Z_INDEX` — informational in the port (rune has its own
/// painter order); kept for the audit trail.
pub const COLLECTION_MORPH_MIN_RECT_WIDTH: f64 = 48.0;
pub const COLLECTION_MORPH_OBSERVATION_WINDOW_MS: u64 = 450;
pub const COLLECTION_MORPH_PLAN_TTL_MS: u64 = 2400;

pub const SCATTER_MS: u64 = 420;
const SCATTER_STAGGER_MS: f64 = 70.0;
pub const SCATTER_SCALE: f64 = 0.92;
/// The nearest cards pushed on scatter; the rest go with the page fade.
pub const SCATTER_MOST: usize = 60;

/// Two pictures look the same where no cell differs by this much in any
/// colour channel, of 255 (measured upstream on the spec's 16 pictures).
pub const ALIKE_UNDER: f64 = 20.0;

/// `collectionMorphEntranceTravel` — deliberately far short of the viewport
/// diagonal: Apple's grid entrance is "settling in", not "flying in".
pub fn entrance_travel(viewport_width: f64, viewport_height: f64) -> f64 {
    (viewport_width.min(viewport_height) * 0.32).min(260.0)
}

/// `collectionMorphSeed` — deterministic string seed (0..1), stable across
/// renders so a card does not redraw with a new tilt every frame.
pub fn morph_seed(key: &str) -> f64 {
    let mut hash: u32 = 0;
    // charCodeAt indexes UTF-16 code units upstream; for ASCII keys that is
    // the byte. Non-ASCII keys take the UTF-16 unit sequence to match.
    for unit in key.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(unit as u32);
    }
    (hash % 1000) as f64 / 1000.0
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MorphFlyIn {
    pub x: f64,
    pub y: f64,
    pub rotate: f64,
    pub delay: f64,
}

/// `collectionMorphFlyIn` — the transform and stagger of a card settling
/// into its grid slot. No tilt (upstream: rotation reads as "random", not
/// "arranged"); farther cards start later on an ease-out curve with the
/// stagger capped inside 0.32 s so the whole grid arrives together.
pub fn morph_fly_in(card: (f64, f64), origin: (f64, f64), spacing: f64, reach: f64, seed: f64) -> MorphFlyIn {
    let dx = card.0 - origin.0;
    let dy = card.1 - origin.1;
    let distance = (dx * dx + dy * dy).sqrt();
    let direction = if distance > 1.0 { (dx / distance, dy / distance) } else { (0.0, -1.0) };
    let normalized = (distance / (spacing * 14.0)).min(1.0);
    let eased = normalized * normalized * (3.0 - 2.0 * normalized);
    MorphFlyIn {
        x: direction.0 * reach,
        y: direction.1 * reach,
        rotate: 0.0,
        delay: (0.04 + eased * 0.34 + seed * 0.04).min(0.32),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScatterPush {
    pub x: f64,
    pub y: f64,
    pub rotate: f64,
    pub delay: f64,
}

/// `scatterPush` — the push of one card out from the flying card, along its
/// own direction. The nearest cards go first: a wave outward. Unlike the
/// entrance each card IS tilted a little, the sign from its seed.
pub fn scatter_push(card: (f64, f64), origin: (f64, f64), reach: f64, farthest: f64, seed: f64) -> ScatterPush {
    let dx = card.0 - origin.0;
    let dy = card.1 - origin.1;
    let distance = (dx * dx + dy * dy).sqrt();
    let direction = if distance > 1.0 { (dx / distance, dy / distance) } else { (0.0, -1.0) };
    ScatterPush {
        x: direction.0 * reach,
        y: direction.1 * reach,
        rotate: if seed < 0.5 { -1.0 } else { 1.0 } * (1.6 + ((seed * 7.0) % 1.0) * 1.6),
        delay: (distance / farthest.max(1.0)).min(1.0) * SCATTER_STAGGER_MS,
    }
}

/// `cellsLookAlike` — two pictures, as the average colours of their cells
/// (red, green, blue interleaved), are nearly one where NO channel of any
/// cell differs by ALIKE_UNDER or more. Different lengths never match; empty
/// never matches.
pub fn cells_look_alike(first: &[f64], second: &[f64]) -> bool {
    if first.is_empty() || first.len() != second.len() {
        return false;
    }
    for index in 0..first.len() {
        if (first[index] - second[index]).abs() >= ALIKE_UNDER {
            return false;
        }
    }
    true
}

// —— morphFlight.ts: the flight of a card as keyframes ——

pub const FLIGHT_MS: u64 = 460;
pub const HANDOVER_MS: u64 = 140;
/// Samples of the curve, the two ends included.
pub const FLIGHT_SAMPLES: usize = 32;

// A spring let go at 0 that comes to rest at 1: damped so that it passes its
// end by under one part in a hundred.
const FLIGHT_RESPONSE: f64 = 0.36;
const FLIGHT_DAMPING: f64 = 0.86;

/// `flightProgress` — how far the flight has come, 0 to 1, at `time` of 0 to 1.
pub fn flight_progress(time: f64) -> f64 {
    if time <= 0.0 {
        return 0.0;
    }
    if time >= 1.0 {
        return 1.0;
    }
    let seconds = time * (FLIGHT_MS as f64 / 1000.0);
    let natural = (2.0 * std::f64::consts::PI) / FLIGHT_RESPONSE;
    let damped = natural * (1.0 - FLIGHT_DAMPING * FLIGHT_DAMPING).sqrt();
    let decay = (-FLIGHT_DAMPING * natural * seconds).exp();
    1.0 - decay * ((damped * seconds).cos() + ((FLIGHT_DAMPING * natural) / damped) * (damped * seconds).sin())
}

fn between(from: f64, to: f64, progress: f64) -> f64 {
    from + (to - from) * progress
}

/// `Number(value.toFixed(4))` — the upstream keyframe rounding, so the strings
/// match byte for byte.
fn rounded(value: f64) -> String {
    let text = format!("{value:.4}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-" { "0".to_string() } else { trimmed.to_string() }
}

#[derive(Debug, Clone, Copy)]
pub struct MorphRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `coverSize` — the size at which a picture of these proportions covers a box.
pub fn cover_size(box_width: f64, box_height: f64, proportions: f64) -> (f64, f64) {
    let width = box_width.max(box_height * proportions);
    (width, width / proportions)
}

struct FlightSample {
    offset: f64,
    progress: f64,
    width: f64,
    height: f64,
    x: f64,
    y: f64,
    scale_x: f64,
    scale_y: f64,
}

fn curve() -> Vec<(f64, f64)> {
    (0..FLIGHT_SAMPLES)
        .map(|sample| {
            let offset = sample as f64 / (FLIGHT_SAMPLES - 1) as f64;
            (offset, flight_progress(offset))
        })
        .collect()
}

fn samples_of(source: MorphRect, target: MorphRect) -> Vec<FlightSample> {
    curve()
        .into_iter()
        .map(|(offset, progress)| {
            let width = between(source.width, target.width, progress);
            let height = between(source.height, target.height, progress);
            FlightSample {
                offset,
                progress,
                width,
                height,
                x: between(source.x, target.x, progress) - target.x,
                y: between(source.y, target.y, progress) - target.y,
                scale_x: width / target.width,
                scale_y: height / target.height,
            }
        })
        .collect()
}

/// `flightBoxKeyframes` — the box's transform and corner keyframes, verbatim
/// strings so a DOM carrier could use them unchanged.
pub fn flight_box_keyframes(
    source: MorphRect,
    source_radius: f64,
    target: MorphRect,
    target_radius: f64,
) -> (Vec<(f64, String)>, Vec<(f64, String)>) {
    let samples = samples_of(source, target);
    let box_keys = samples
        .iter()
        .map(|sample| {
            (
                sample.offset,
                format!(
                    "translate({}px, {}px) scale({}, {})",
                    rounded(sample.x),
                    rounded(sample.y),
                    rounded(sample.scale_x),
                    rounded(sample.scale_y)
                ),
            )
        })
        .collect();
    let corners = samples
        .iter()
        .map(|sample| {
            let radius = between(source_radius, target_radius, sample.progress).max(0.0);
            (sample.offset, format!("{}px / {}px", rounded(radius / sample.scale_x), rounded(radius / sample.scale_y)))
        })
        .collect();
    (box_keys, corners)
}

/// `flightPictureKeyframes` — the picture's layout rect inside the target box
/// plus its scale keyframes.
pub fn flight_picture_keyframes(
    source: MorphRect,
    target: MorphRect,
    proportions: f64,
) -> (MorphRect, Vec<(f64, String)>) {
    let shape = if proportions > 0.0 && proportions.is_finite() { proportions } else { source.width / source.height };
    let home = cover_size(target.width, target.height, shape);
    let picture = MorphRect {
        x: (target.width - home.0) / 2.0,
        y: (target.height - home.1) / 2.0,
        width: home.0,
        height: home.1,
    };
    let image = samples_of(source, target)
        .iter()
        .map(|sample| {
            let cover = cover_size(sample.width, sample.height, shape).0 / home.0;
            (sample.offset, format!("scale({}, {})", rounded(cover / sample.scale_x), rounded(cover / sample.scale_y)))
        })
        .collect();
    (picture, image)
}

/// `flightFade` — an opacity change in one part of the flight.
pub fn flight_fade(from: f64, to: f64, start: f64, end: f64) -> Vec<(f64, f64)> {
    let mut keys = vec![(0.0, from)];
    if start > 0.0 {
        keys.push((start, from));
    }
    if end < 1.0 {
        keys.push((end, to));
    }
    keys.push((1.0, to));
    keys
}

/// `flightSwell` — opacity 0 at both ends, rising to peak over rise and
/// falling over fall.
fn flight_swell(peak: f64, rise: (f64, f64), fall: (f64, f64)) -> Vec<(f64, f64)> {
    let mut keys = vec![(0.0, 0.0)];
    if rise.0 > 0.0 {
        keys.push((rise.0, 0.0));
    }
    keys.push((rise.1, peak));
    keys.push((fall.0, peak));
    if fall.1 < 1.0 {
        keys.push((fall.1, 0.0));
    }
    keys.push((1.0, 0.0));
    keys
}

/// The frame edge swells — `flightEdge` verbatim.
pub fn flight_edge_stays() -> Vec<(f64, f64)> {
    flight_swell(0.9, (0.0, 0.16), (0.6, 1.0))
}
pub fn flight_edge_comes() -> Vec<(f64, f64)> {
    flight_swell(0.9, (0.1, 0.4), (0.6, 1.0))
}
pub fn flight_edge_goes() -> Vec<(f64, f64)> {
    flight_swell(0.9, (0.0, 0.16), (0.45, 0.8))
}

/// `flightTurn` — the crossfade parts of the flight.
pub fn flight_turn() -> (Vec<(f64, f64)>, Vec<(f64, f64)>) {
    (flight_fade(1.0, 0.0, 0.2, 0.7), flight_fade(0.0, 1.0, 0.2, 0.7))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MorphTitleAnchor {
    pub x: f64,
    pub y: f64,
    pub size: f64,
}

/// `titleAnchor` — where a title's first letter stands and how large its
/// letters are drawn.
pub fn title_anchor(rect: MorphRect, layout_width: f64, font_size: f64) -> MorphTitleAnchor {
    MorphTitleAnchor {
        x: rect.x,
        y: rect.y,
        size: font_size * (if layout_width > 0.0 { rect.width / layout_width } else { 1.0 }),
    }
}

/// `titleAnchorCarried` — where a title would stand at the other end, fixed
/// to the picture.
pub fn title_anchor_carried(anchor: MorphTitleAnchor, cover: MorphRect, cover_there: MorphRect) -> MorphTitleAnchor {
    let ratio = if cover.width > 0.0 { cover_there.width / cover.width } else { 1.0 };
    MorphTitleAnchor {
        x: cover_there.x + (anchor.x - cover.x) * ratio,
        y: cover_there.y + (anchor.y - cover.y) * ratio,
        size: anchor.size * ratio,
    }
}

/// `flightTitleKeyframes` — a title's flight between two anchors.
pub fn flight_title_keyframes(from: MorphTitleAnchor, to: MorphTitleAnchor, font_size: f64) -> Vec<(f64, String)> {
    curve()
        .into_iter()
        .map(|(offset, progress)| {
            (
                offset,
                format!(
                    "translate({}px, {}px) scale({})",
                    rounded(between(from.x, to.x, progress)),
                    rounded(between(from.y, to.y, progress)),
                    rounded(between(from.size, to.size, progress) / font_size)
                ),
            )
        })
        .collect()
}

// —— morphFlyIn.ts: the entrance cascade applicator ——

/// How long a card takes to settle.
pub const FLY_IN_MS: u64 = 500;
/// One eased tween for every card: the grid lands together, no overshoot.
pub const FLY_IN_EASING: &str = "cubic-bezier(0.32, 0.72, 0, 1)";
/// The size a card comes in at.
pub const FLY_IN_SCALE: f64 = 0.94;

/// `flyInAnimation` — the entrance keyframes of a card pushed out by `fly_in`:
/// from there, see-through and a little small, to its slot. Backwards fill so
/// the card is never seen at rest before it has come in.
pub fn fly_in_animation(fly_in: MorphFlyIn) -> ((f64, f64, f64), (f64, f64, f64), f64) {
    // Returns ((start_x, start_y, start_scale), (end_x, end_y, end_scale), delay_seconds)
    // — the two keyframes as data, the DOM serialization being the carrier's business.
    ((fly_in.x, fly_in.y, FLY_IN_SCALE), (0.0, 0.0, 1.0), fly_in.delay)
}

// —— gridBackdrop.ts: the collection backdrop timing —

/// The grid backdrop with the morph enabled: slow enter tuned for the flight.
pub const GRID_BACKDROP_ENTER_SECS: f64 = 0.62;
pub const GRID_BACKDROP_ENTER_EASE: [f64; 4] = [0.22, 1.0, 0.36, 1.0];
pub const GRID_BACKDROP_EXIT_SECS: f64 = 0.28;
pub const GRID_BACKDROP_EXIT_EASE: [f64; 4] = [0.4, 0.0, 0.2, 1.0];
/// Upstream reduced-motion semantics: the transition does not SHORTEN, it
/// disappears entirely (no hidden hero, no flying cards, the backdrop falls
/// back to the neutral 0.18s fade). Documented for the carrier.
pub const REDUCED_BACKDROP_ENTER_SECS: f64 = 0.18;
