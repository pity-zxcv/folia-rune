//! Port of upstream `transitions/morphFlight.ts` — the flight of a card as
//! numeric keyframe samples.
//!
//! Adaptation: upstream emits CSS transform strings because the DOM consumes
//! strings; the port draws the carrier itself, so every piece is numeric.
//! Upstream's `toFixed(4)` rounding applies to the string form only — the
//! underlying math (which the fixture verifies) is identical. The carrier
//! is laid out AT THE TARGET upstream so it ends with no movement left;
//! the port follows the same convention: all x/y samples are relative to
//! the target rect's origin.

use crate::morph::flight_progress;

/// Samples of the curve, both ends included.
pub const SAMPLES: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn between(from: Rect, to: Rect, progress: f32) -> Rect {
        let lerp = |a: f32, b: f32| a + (b - a) * progress;
        Rect {
            x: lerp(from.x, to.x),
            y: lerp(from.y, to.y),
            width: lerp(from.width, to.width),
            height: lerp(from.height, to.height),
        }
    }
}

/// The curve at each sample: time offset and flight progress.
pub fn curve() -> Vec<(f32, f32)> {
    (0..SAMPLES)
        .map(|sample| {
            let offset = sample as f32 / (SAMPLES - 1) as f32;
            (offset, flight_progress(offset))
        })
        .collect()
}

/// One box sample: position relative to the target's origin, plus the
/// scale that gives a box laid out at `target` the interpolated size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxSample {
    pub offset: f32,
    pub progress: f32,
    pub x: f32,
    pub y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub width: f32,
    pub height: f32,
}

/// `samplesOf` — the box at each sample.
pub fn samples_of(source: Rect, target: Rect) -> Vec<BoxSample> {
    curve()
        .iter()
        .map(|&(offset, progress)| {
            let width = source.width + (target.width - source.width) * progress;
            let height = source.height + (target.height - source.height) * progress;
            BoxSample {
                offset,
                progress,
                width,
                height,
                x: source.x + (target.x - source.x) * progress - target.x,
                y: source.y + (target.y - source.y) * progress - target.y,
                scale_x: width / target.width,
                scale_y: height / target.height,
            }
        })
        .collect()
}

/// The corner radius at each sample, as the two ellipse axes that undo the
/// box's uneven scale (`borderRadius: Rx px / Ry px` upstream).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CornerSample {
    pub offset: f32,
    pub radius_x: f32,
    pub radius_y: f32,
}

pub fn corner_samples(source_radius: f32, target_radius: f32, samples: &[BoxSample]) -> Vec<CornerSample> {
    samples
        .iter()
        .map(|sample| {
            let radius = (source_radius + (target_radius - source_radius) * sample.progress).max(0.0);
            CornerSample {
                offset: sample.offset,
                radius_x: radius / sample.scale_x,
                radius_y: radius / sample.scale_y,
            }
        })
        .collect()
}

/// The size at which a picture of these proportions covers a box.
pub fn cover_size(box_width: f32, box_height: f32, proportions: f32) -> (f32, f32) {
    let width = box_width.max(box_height * proportions);
    (width, width / proportions)
}

/// One picture sample: the inverse scale against the box's own — the
/// picture as `object-fit: cover` shows it at every moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PictureSample {
    pub offset: f32,
    pub scale_x: f32,
    pub scale_y: f32,
}

/// `flightPictureKeyframes` — returns where the picture is laid out in the
/// target box (centred, covering), plus the per-sample inverse scale.
pub fn picture_flight(source: Rect, target: Rect, proportions: f32) -> (Rect, Vec<PictureSample>) {
    let shape = if proportions > 0.0 && proportions.is_finite() { proportions } else { source.width / source.height };
    let (home_width, home_height) = cover_size(target.width, target.height, shape);
    let layout = Rect {
        x: (target.width - home_width) / 2.0,
        y: (target.height - home_height) / 2.0,
        width: home_width,
        height: home_height,
    };
    let samples = samples_of(source, target)
        .iter()
        .map(|sample| {
            let (cover_width, _) = cover_size(sample.width, sample.height, shape);
            let cover = cover_width / home_width;
            PictureSample {
                offset: sample.offset,
                scale_x: cover / sample.scale_x,
                scale_y: cover / sample.scale_y,
            }
        })
        .collect();
    (layout, samples)
}

/// `flightFade` — opacity keyframes: `from` until `start`, `to` from `end`.
pub fn flight_fade(from: f32, to: f32, start: f32, end: f32) -> Vec<(f32, f32)> {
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

/// `flightSwell` — 0 at both ends, rising to peak over `rise`, falling over `fall`.
pub fn flight_swell(peak: f32, rise: (f32, f32), fall: (f32, f32)) -> Vec<(f32, f32)> {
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

// The parts of a flight in which one thing turns into another.
pub const TURN: (f32, f32) = (0.2, 0.7);
pub const COMES: (f32, f32) = (0.0, 0.4);
pub const GOES: (f32, f32) = (0.6, 1.0);
pub const EDGE_PEAK: f32 = 0.9;

/// `flightTurn` — the leaving/arriving crossfade pair.
pub fn flight_turn() -> (Vec<(f32, f32)>, Vec<(f32, f32)>) {
    (flight_fade(1.0, 0.0, TURN.0, TURN.1), flight_fade(0.0, 1.0, TURN.0, TURN.1))
}

/// `flightEdge` — how strongly the frame's outline is lit: in the air only.
pub fn flight_edge_stays() -> Vec<(f32, f32)> {
    flight_swell(EDGE_PEAK, (0.0, 0.16), (0.6, 1.0))
}
pub fn flight_edge_comes() -> Vec<(f32, f32)> {
    flight_swell(EDGE_PEAK, (0.1, 0.4), (0.6, 1.0))
}
pub fn flight_edge_goes() -> Vec<(f32, f32)> {
    flight_swell(EDGE_PEAK, (0.0, 0.16), (0.45, 0.8))
}

/// Where a title's first letter stands and how large its letters draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TitleAnchor {
    pub x: f32,
    pub y: f32,
    pub size: f32,
}

/// `titleAnchor` — `width` is the laid-out text width, `rect_width` the
/// drawn width (their ratio is the card's scale).
pub fn title_anchor(rect_x: f32, rect_y: f32, rect_width: f32, width: f32, font_size: f32) -> TitleAnchor {
    TitleAnchor {
        x: rect_x,
        y: rect_y,
        size: font_size * if width > 0.0 { rect_width / width } else { 1.0 },
    }
}

/// `titleAnchorCarried` — where a title would stand at the other end of a
/// flight were it fixed to the picture.
pub fn title_anchor_carried(anchor: TitleAnchor, cover: Rect, cover_there: Rect) -> TitleAnchor {
    let ratio = if cover.width > 0.0 { cover_there.width / cover.width } else { 1.0 };
    TitleAnchor {
        x: cover_there.x + (anchor.x - cover.x) * ratio,
        y: cover_there.y + (anchor.y - cover.y) * ratio,
        size: anchor.size * ratio,
    }
}

/// One title sample: position plus uniform scale against the layout font size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TitleSample {
    pub offset: f32,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

/// `flightTitleKeyframes` — uniform scale both ways so letters keep shape.
pub fn title_flight(from: TitleAnchor, to: TitleAnchor, font_size: f32) -> Vec<TitleSample> {
    curve()
        .iter()
        .map(|&(offset, progress)| {
            let lerp = |a: f32, b: f32| a + (b - a) * progress;
            TitleSample {
                offset,
                x: lerp(from.x, to.x),
                y: lerp(from.y, to.y),
                scale: lerp(from.size, to.size) / font_size,
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// `planFlight` — the flight of a card piece by piece (frame/edge/title/shade).
// ---------------------------------------------------------------------------

/// The box a card draws around its picture and title, as the flight carries
/// it. `background`/`border`/`shadow`/`edge` are the card's drawn look,
/// passed through opaquely — upstream reads them off the DOM as CSS values;
/// the port's host supplies its own drawing values at capture time.
#[derive(Debug, Clone, PartialEq)]
pub struct FlightFrame {
    pub rect: Rect,
    pub radius: f32,
    pub background: String,
    pub border: String,
    pub shadow: String,
    pub edge: String,
}

/// A card's title line. `width`/`height` are the laid-out size; against
/// `rect` they give the scale the card is drawn at. Upstream also carries the
/// DOM-computed text styles; the port's renderer draws text with its own
/// style, so only the layout inputs the flight math uses are carried.
#[derive(Debug, Clone, PartialEq)]
pub struct FlightTitle {
    pub rect: Rect,
    pub text: String,
    pub width: f32,
    pub height: f32,
    pub font_size: f32,
}

/// One end of a flight: a card as it stands on the page, in the pieces
/// `planFlight` decides over (upstream `CollectionMorphCard` minus `url` and
/// `proportions`, which the flight composition never reads — the picture
/// inverse-scale samples come from `picture_flight`).
#[derive(Debug, Clone, PartialEq)]
pub struct FlightCard {
    pub rect: Rect,
    pub radius: f32,
    pub frame: Option<FlightFrame>,
    pub title: Option<FlightTitle>,
    pub shade: Option<String>,
}

/// The box flight of one piece: laid out at the target end, moved by the
/// per-sample transform math.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxFlight {
    pub rect: Rect,
    pub radius: f32,
    pub samples: Vec<BoxSample>,
    pub corners: Vec<CornerSample>,
}

fn box_flight(source_rect: Rect, source_radius: f32, target_rect: Rect, target_radius: f32) -> BoxFlight {
    let samples = samples_of(source_rect, target_rect);
    let corners = corner_samples(source_radius, target_radius, &samples);
    BoxFlight { rect: target_rect, radius: target_radius, samples, corners }
}

/// The frame's flight: how it is drawn, whether it fades on the way, and how
/// strongly its outline is lit (0 at both ends).
#[derive(Debug, Clone, PartialEq)]
pub struct FrameFlight {
    pub flight: BoxFlight,
    pub background: String,
    pub border: String,
    pub shadow: String,
    pub edge: String,
    /// `(offset, opacity)` keys; `None` when both ends draw a frame (stays).
    pub fade: Option<Vec<(f32, f32)>>,
    pub edge_keys: Vec<(f32, f32)>,
}

/// A title's flight: the line, its move samples, and its fade keys.
#[derive(Debug, Clone, PartialEq)]
pub struct TitleFlight {
    pub title: FlightTitle,
    pub move_samples: Vec<TitleSample>,
    pub fade: Vec<(f32, f32)>,
}

/// The shade layer's flight: the look both ends agree on, fading in or out
/// where only one end has it.
#[derive(Debug, Clone, PartialEq)]
pub struct ShadeFlight {
    pub look: String,
    pub fade: Option<Vec<(f32, f32)>>,
}

/// A card's flight, piece by piece — upstream `MorphFlightPlan`.
#[derive(Debug, Clone, PartialEq)]
pub struct FlightPlan {
    pub cover: BoxFlight,
    pub frame: Option<FrameFlight>,
    pub leaving_title: Option<TitleFlight>,
    pub arriving_title: Option<TitleFlight>,
    pub shade: Option<ShadeFlight>,
}

fn title_anchor_of(title: &FlightTitle) -> TitleAnchor {
    title_anchor(title.rect.x, title.rect.y, title.rect.width, title.width, title.font_size)
}

/// `planFlight` verbatim: an end with no frame of its own has the frame come
/// out of, or go into, its picture; an end with no title has the title fixed
/// to its picture; a shade only one end has is whole at that end and there
/// for the nearest part of the flight only.
pub fn plan_flight(from: &FlightCard, to: &FlightCard) -> FlightPlan {
    let look = to.frame.as_ref().or(from.frame.as_ref());
    let shade = from.shade.as_ref().or(to.shade.as_ref());
    let frame_way = if from.frame.is_some() && to.frame.is_some() {
        "stays"
    } else if from.frame.is_some() {
        "goes"
    } else {
        "comes"
    };
    let from_anchor = from.title.as_ref().map(title_anchor_of);
    let to_anchor = to.title.as_ref().map(title_anchor_of);
    let leaves_from = from_anchor.or(to_anchor.map(|anchor| title_anchor_carried(anchor, to.rect, from.rect)));
    let lands_at = to_anchor.or(from_anchor.map(|anchor| title_anchor_carried(anchor, from.rect, to.rect)));
    let title_flight = |title: Option<&FlightTitle>, fade: Vec<(f32, f32)>| -> Option<TitleFlight> {
        match (title, leaves_from, lands_at) {
            (Some(title), Some(leaves), Some(lands)) => Some(TitleFlight {
                title: title.clone(),
                move_samples: crate::morph_flight::title_flight(leaves, lands, title.font_size),
                fade,
            }),
            _ => None,
        }
    };
    let (turn_leaving, turn_arriving) = flight_turn();
    FlightPlan {
        cover: box_flight(from.rect, from.radius, to.rect, to.radius),
        frame: look.map(|look| {
            let source_end = from.frame.as_ref().map_or((from.rect, from.radius), |frame| (frame.rect, frame.radius));
            let target_end = to.frame.as_ref().map_or((to.rect, to.radius), |frame| (frame.rect, frame.radius));
            FrameFlight {
                flight: box_flight(source_end.0, source_end.1, target_end.0, target_end.1),
                background: look.background.clone(),
                border: look.border.clone(),
                shadow: look.shadow.clone(),
                edge: look.edge.clone(),
                fade: match frame_way {
                    "stays" => None,
                    "goes" => Some(flight_fade(1.0, 0.0, GOES.0, GOES.1)),
                    _ => Some(flight_fade(0.0, 1.0, COMES.0, COMES.1)),
                },
                edge_keys: match frame_way {
                    "stays" => flight_edge_stays(),
                    "goes" => flight_edge_goes(),
                    _ => flight_edge_comes(),
                },
            }
        }),
        leaving_title: title_flight(
            from.title.as_ref(),
            if to.title.is_some() { turn_leaving } else { flight_fade(1.0, 0.0, COMES.0, COMES.1) },
        ),
        arriving_title: title_flight(
            to.title.as_ref(),
            if from.title.is_some() { turn_arriving } else { flight_fade(0.0, 1.0, GOES.0, GOES.1) },
        ),
        shade: shade.map(|shade| ShadeFlight {
            look: shade.clone(),
            fade: if from.shade.is_some() && to.shade.is_some() {
                None
            } else if from.shade.is_some() {
                Some(flight_fade(1.0, 0.0, COMES.0, COMES.1))
            } else {
                Some(flight_fade(0.0, 1.0, GOES.0, GOES.1))
            },
        }),
    }
}

/// Linear sampling of a keyframe list at time t in 0..=1 — upstream's Web
/// Animations interpolation between keyframes is linear unless a keyframe
/// carries its own easing; morphFlight's lists use none.
pub fn sample_keyframes(keys: &[(f32, f32)], t: f32) -> f32 {
    if keys.is_empty() {
        return 0.0;
    }
    if t <= keys[0].0 {
        return keys[0].1;
    }
    if t >= keys[keys.len() - 1].0 {
        return keys[keys.len() - 1].1;
    }
    for pair in keys.windows(2) {
        let (t0, v0) = pair[0];
        let (t1, v1) = pair[1];
        if t >= t0 && t <= t1 {
            let span = (t1 - t0).max(1e-6);
            return v0 + (v1 - v0) * ((t - t0) / span);
        }
    }
    keys[keys.len() - 1].1
}
