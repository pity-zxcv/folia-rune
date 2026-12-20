//! The morph's motion vocabulary beyond the flight itself, ported verbatim
//! from upstream `morphScatter.ts`, `morphFlyIn.ts`, `gridBackdrop.ts` and the
//! page-exit constants of `collectionMorphStore.ts`. Everything here is pure:
//! the host owns the clocks and the drawing.

/// How long a scattered card is pushed for (`SCATTER_MS`).
pub const SCATTER_MS: f32 = 420.0;
/// The card farthest from the one that flies starts this much after the
/// nearest (`STAGGER_MS`).
pub const SCATTER_STAGGER_MS: f32 = 70.0;
/// The size a scattered card ends at (`SCALE`).
pub const SCATTER_SCALE: f32 = 0.92;
/// The cards nearest the one that flies; the rest go with the page's fade
/// (`MOST`).
pub const SCATTER_MOST: usize = 60;
/// The scatter's easing, cubic-bezier(0.22, 1, 0.36, 1).
pub const SCATTER_EASE: [f32; 4] = [0.22, 1.0, 0.36, 1.0];

/// The push of one card, out from the flying card by `reach` — upstream
/// `scatterPush`. `farthest` is the distance of the farthest card pushed;
/// `seed` (0 to 1) is the card's own, tilting it a little one way or the
/// other. Unlike the entrance, each card is tilted as it goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScatterPush {
    pub x: f32,
    pub y: f32,
    pub rotate: f32,
    pub delay: f32,
}

pub fn scatter_push(card: (f32, f32), origin: (f32, f32), reach: f32, farthest: f32, seed: f32) -> ScatterPush {
    // The arithmetic runs in f64 as upstream's does (JavaScript numbers); the
    // f32 interface only rounds the result for the renderer.
    let (card, origin, reach, farthest, seed) = (
        (f64::from(card.0), f64::from(card.1)),
        (f64::from(origin.0), f64::from(origin.1)),
        f64::from(reach),
        f64::from(farthest),
        f64::from(seed),
    );
    let dx = card.0 - origin.0;
    let dy = card.1 - origin.1;
    let distance = dx.hypot(dy);
    let (ux, uy) = if distance > 1.0 { (dx / distance, dy / distance) } else { (0.0, -1.0) };
    ScatterPush {
        x: (ux * reach) as f32,
        y: (uy * reach) as f32,
        rotate: (if seed < 0.5 { -1.0 } else { 1.0 } * (1.6 + ((seed * 7.0) % 1.0) * 1.6)) as f32,
        // The cards next to the one that flies go first: a wave outward.
        delay: ((distance / farthest.max(1.0)).min(1.0) * f64::from(SCATTER_STAGGER_MS)) as f32,
    }
}

/// One card offered to the scatter: its stable id (the seed source — the grid
/// item id, falling back upstream to the rounded centre `x:y` where a card
/// has none, which the host spells out the same way) and its screen rect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScatterCard<'a> {
    pub id: &'a str,
    pub rect: (f32, f32, f32, f32),
    pub centre: (f32, f32),
}

/// Which of a leaving page's cards are pushed, in upstream's order and count:
/// the visible ones (rect at least 1 px wide and intersecting the viewport),
/// nearest first, at most `SCATTER_MOST`. The card that flies — and the cards
/// upstream excludes by DOM containment — are removed by the host beforehand:
/// containment is page topology the port does not have, and the host knows
/// its own cards.
pub fn select_scatter_cards<'a>(cards: &[ScatterCard<'a>], origin: (f32, f32), viewport: (f32, f32)) -> Vec<ScatterCard<'a>> {
    let mut visible: Vec<(ScatterCard<'a>, f32)> = cards
        .iter()
        .filter(|card| {
            let (x, y, width, height) = card.rect;
            width >= 1.0 && x + width > 0.0 && x < viewport.0 && y + height > 0.0 && y < viewport.1
        })
        .map(|card| (*card, (card.centre.0 - origin.0).hypot(card.centre.1 - origin.1)))
        .collect();
    visible.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    visible.truncate(SCATTER_MOST);
    visible.into_iter().map(|(card, _)| card).collect()
}

// ---------------------------------------------------------------------------
// `morphFlyIn.ts` — the entrance animation's timing.
// ---------------------------------------------------------------------------

/// How long a card takes to settle (`FLY_IN_MS`).
pub const FLY_IN_MS: f32 = 500.0;
/// One eased tween for every card, not a spring each: the grid lands
/// together, and no card overshoots its slot — cubic-bezier(0.32, 0.72, 0, 1).
pub const FLY_IN_EASE: [f32; 4] = [0.32, 0.72, 0.0, 1.0];
/// The size a card comes in at (`FLY_IN_SCALE`).
pub const FLY_IN_SCALE: f32 = 0.94;

// ---------------------------------------------------------------------------
// `gridBackdrop.ts` — the grid's backdrop snapshot and the reduced-motion
// degradation.
// ---------------------------------------------------------------------------

/// One backdrop timing, as upstream writes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BackdropTiming {
    pub duration: f32,
    pub ease: [f32; 4],
}

/// The grid backdrop while the morph is on: the author's 0.62 s / 0.28 s.
pub const GRID_BACKDROP_ENTER: BackdropTiming = BackdropTiming { duration: 0.62, ease: [0.22, 1.0, 0.36, 1.0] };
pub const GRID_BACKDROP_EXIT: BackdropTiming = BackdropTiming { duration: 0.28, ease: [0.4, 0.0, 0.2, 1.0] };
/// `NEUTRAL_LIBRARY_BACKDROP`'s enter — what the degraded grid uses, with the
/// backdrop disabled: turning the morph off removes the transition entirely
/// rather than shortening it, because the transition is pure decoration.
pub const NEUTRAL_BACKDROP_ENTER: BackdropTiming = BackdropTiming { duration: 0.18, ease: [0.16, 1.0, 0.3, 1.0] };

/// Whether the grid backdrop is enabled at all, by the reduced-motion
/// setting — upstream `gridBackdrop.getSnapshot`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridBackdrop {
    pub enabled: bool,
    pub enter: BackdropTiming,
    pub exit: Option<BackdropTiming>,
}

pub fn grid_backdrop(reduced_motion: bool) -> GridBackdrop {
    if reduced_motion {
        GridBackdrop { enabled: false, enter: NEUTRAL_BACKDROP_ENTER, exit: None }
    } else {
        GridBackdrop { enabled: true, enter: GRID_BACKDROP_ENTER, exit: Some(GRID_BACKDROP_EXIT) }
    }
}

// ---------------------------------------------------------------------------
// The collection page's own exit (`PAGE_EXIT` / `PAGE_EXIT_WITH_FLIGHT`).
// ---------------------------------------------------------------------------

/// A page left with a flight back fades for as long as its cards are pushed
/// out, and slow to start: the cards are seen to move before the page that
/// holds them is gone. Any other page goes as it always did — plain opacity.
pub const PAGE_EXIT_WITH_FLIGHT_DURATION: f32 = 0.4;
pub const PAGE_EXIT_WITH_FLIGHT_EASE: [f32; 4] = [0.4, 0.0, 1.0, 1.0];

/// `useMorphPageExit`'s decision: the flight exit only while an exit is armed.
pub fn page_exit_with_flight(exit_armed: bool) -> Option<(f32, [f32; 4])> {
    exit_armed.then_some((PAGE_EXIT_WITH_FLIGHT_DURATION, PAGE_EXIT_WITH_FLIGHT_EASE))
}
