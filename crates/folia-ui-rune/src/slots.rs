//! The player control slot system, ported from Electron
//! `floating-player/playerControlSlotActions.ts` and `PlayerControlSlotButton.tsx`.
//!
//! Two customizable slots flank the play button (desktop: grouped at the row's
//! right edge); the same catalog feeds the touch quick-actions row. Pure logic:
//! the catalog, the resolution of one slot into its render description, and the
//! visual state constants.

/// The catalog of slot actions — `PLAYER_CONTROL_SLOT_OPTIONS` upstream. Surface
/// actions (volume/queue/...) open command palette surfaces upstream; they resolve
/// here but stay disabled until the palette lands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlotAction {
    Loop,
    Prev,
    Next,
    Shuffle,
    Like,
    LyricsTimeline,
    Volume,
    Queue,
    SongWall,
    SleepTimer,
    Locate,
    MarkMoment,
    AddToPlaylist,
    Subtitles,
    LyricStyle,
}

impl SlotAction {
    /// The upstream action id strings (playerControlSlotActions.ts l60-74) —
    /// persistence and the picker's data-slot-option both use these.
    pub fn id(self) -> &'static str {
        match self {
            SlotAction::Loop => "loop",
            SlotAction::Prev => "prev",
            SlotAction::Next => "next",
            SlotAction::Shuffle => "shuffle",
            SlotAction::Like => "like",
            SlotAction::LyricsTimeline => "lyrics-timeline",
            SlotAction::Volume => "volume",
            SlotAction::Queue => "queue",
            SlotAction::SongWall => "song-wall",
            SlotAction::SleepTimer => "sleep-timer",
            SlotAction::Locate => "locate",
            SlotAction::MarkMoment => "mark-moment",
            SlotAction::AddToPlaylist => "add-to-playlist",
            SlotAction::Subtitles => "subtitles",
            SlotAction::LyricStyle => "lyric-style",
        }
    }

    /// `isPlayerControlSlotActionId` — strict parse, unknown ids drop out.
    pub fn from_id(id: &str) -> Option<Self> {
        Some(match id {
            "loop" => SlotAction::Loop,
            "prev" => SlotAction::Prev,
            "next" => SlotAction::Next,
            "shuffle" => SlotAction::Shuffle,
            "like" => SlotAction::Like,
            "lyrics-timeline" => SlotAction::LyricsTimeline,
            "volume" => SlotAction::Volume,
            "queue" => SlotAction::Queue,
            "song-wall" => SlotAction::SongWall,
            "sleep-timer" => SlotAction::SleepTimer,
            "locate" => SlotAction::Locate,
            "mark-moment" => SlotAction::MarkMoment,
            "add-to-playlist" => SlotAction::AddToPlaylist,
            "subtitles" => SlotAction::Subtitles,
            "lyric-style" => SlotAction::LyricStyle,
            _ => return None,
        })
    }
}

/// `PLAYER_CONTROL_SLOT_OPTIONS` order — the settings dropdown's static list.
pub const PLAYER_CONTROL_SLOT_OPTIONS: &[SlotAction] = &[
    SlotAction::Loop,
    SlotAction::Prev,
    SlotAction::Next,
    SlotAction::Shuffle,
    SlotAction::Like,
    SlotAction::LyricsTimeline,
    SlotAction::Volume,
    SlotAction::Queue,
    SlotAction::SongWall,
    SlotAction::SleepTimer,
    SlotAction::Locate,
    SlotAction::MarkMoment,
    SlotAction::AddToPlaylist,
    SlotAction::Subtitles,
    SlotAction::LyricStyle,
];

/// The upstream defaults: loop in the primary slot, lyrics-timeline in the secondary.
pub const DEFAULT_SLOT_PRIMARY: SlotAction = SlotAction::Loop;
pub const DEFAULT_SLOT_SECONDARY: SlotAction = SlotAction::LyricsTimeline;

/// `CAPSULE_ISLAND_MAX` — at most this many quick actions, not counting the fixed
/// command-palette button at the row's right end.
pub const CAPSULE_ISLAND_MAX: usize = 8;

/// `DEFAULT_CAPSULE_ISLAND`: the seven commands the registry marked for the island,
/// in their original order.
pub const DEFAULT_CAPSULE_ISLAND: &[SlotAction] = &[
    SlotAction::Volume,
    SlotAction::Like,
    SlotAction::AddToPlaylist,
    SlotAction::Shuffle,
    SlotAction::Subtitles,
    SlotAction::MarkMoment,
    SlotAction::LyricStyle,
];

/// `normalizeCapsuleIsland`: unknown ids, duplicates and slot occupants out; cap at
/// CAPSULE_ISLAND_MAX.
pub fn normalize_capsule_island(value: &[SlotAction], slots: &[SlotAction]) -> Vec<SlotAction> {
    let mut island = Vec::new();
    for &entry in value {
        if slots.contains(&entry) || island.contains(&entry) {
            continue;
        }
        island.push(entry);
        if island.len() >= CAPSULE_ISLAND_MAX {
            break;
        }
    }
    island
}

/// `resolveCapsuleQuickActions` — what the island draws right now: slot occupants
/// never repeat, unavailable ones drop out *before* truncation (greyed buttons would
/// hold space and push usable ones off the row), touch rows exclude volume (phones
/// have physical keys), then truncate from the end.
pub fn resolve_capsule_quick_actions(
    island: &[SlotAction],
    slots: &[SlotAction],
    is_available: impl Fn(SlotAction) -> bool,
    limit: Option<usize>,
    touch: bool,
) -> Vec<SlotAction> {
    let limit = limit.unwrap_or(usize::MAX);
    island
        .iter()
        .copied()
        .filter(|id| !slots.contains(id) && !(touch && *id == SlotAction::Volume) && is_available(*id))
        .take(limit)
        .collect()
}

/// The three-state loop mode — the only multi-state icon in the catalog.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LoopMode {
    Off,
    All,
    One,
}

impl LoopMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

/// What one slot needs to resolve — `PlayerControlSlotContext` upstream, reduced to
/// what the host can actually answer.
#[derive(Clone, Copy, Debug)]
pub struct SlotContext {
    pub loop_mode: LoopMode,
    pub can_prev: bool,
    pub can_next: bool,
    pub can_shuffle: bool,
    pub is_liked: bool,
    pub like_disabled: bool,
    pub has_lyrics: bool,
    /// Whether the command palette surfaces exist — when false, surface actions
    /// resolve disabled (the palette is a later workstream).
    pub surfaces_available: bool,
    /// A song is playing — mark-moment availability upstream
    /// (the palette command availability: playing and not stage).
    pub has_song: bool,
}

/// One slot resolved for rendering — `ResolvedPlayerControlSlot` upstream, minus
/// the icon handle (the port maps the action id to glyphs at render time).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ResolvedSlot {
    /// Filled icon rendering — upstream only "like" fills.
    pub filled: bool,
    /// The highlighted "on" state: loop non-off, liked.
    pub active: bool,
    pub disabled: bool,
}

/// `resolvePlayerControlSlot` — the state computation exact. Activation routing is
/// the host's business (the upstream surface actions all go through the command
/// palette's invokeCommandById; the port's host maps actions to its own handlers).
pub fn resolve_slot(id: SlotAction, ctx: &SlotContext) -> ResolvedSlot {
    let surface = |available: bool| ResolvedSlot { filled: false, active: false, disabled: !available };
    match id {
        SlotAction::Loop => ResolvedSlot {
            filled: false,
            active: ctx.loop_mode != LoopMode::Off,
            disabled: false,
        },
        SlotAction::Prev => ResolvedSlot { filled: false, active: false, disabled: !ctx.can_prev },
        SlotAction::Next => ResolvedSlot { filled: false, active: false, disabled: !ctx.can_next },
        SlotAction::Shuffle => ResolvedSlot { filled: false, active: false, disabled: !ctx.can_shuffle },
        SlotAction::Like => ResolvedSlot { filled: ctx.is_liked, active: ctx.is_liked, disabled: ctx.like_disabled },
        SlotAction::LyricsTimeline => ResolvedSlot { filled: false, active: false, disabled: !ctx.has_lyrics },
        // The remaining nine open surfaces upstream; available when the palette lands.
        SlotAction::MarkMoment => surface(ctx.has_song),
        SlotAction::Volume
        | SlotAction::Queue
        | SlotAction::SongWall
        | SlotAction::SleepTimer
        | SlotAction::Locate
        | SlotAction::AddToPlaylist
        | SlotAction::Subtitles
        | SlotAction::LyricStyle => surface(ctx.surfaces_available),
    }
}

/// The icon glyphs: upstream renders lucide SVGs (Repeat/Repeat1/SkipBack/...).
/// The port approximates with unicode glyphs until a vector icon pipeline lands —
/// documented divergence, geometry (18px in the 36px button) is exact.
pub fn glyph_of(action: SlotAction, loop_mode: LoopMode) -> &'static str {
    match action {
        SlotAction::Loop => match loop_mode {
            // lucide repeat vs repeat-1: the single-track mode carries a "1" badge.
            LoopMode::One => "\u{1F502}",
            _ => "\u{1F501}",
        },
        SlotAction::Prev => "\u{23EE}",
        SlotAction::Next => "\u{23ED}",
        SlotAction::Shuffle => "\u{1F500}",
        SlotAction::Like => "\u{2665}",
        SlotAction::LyricsTimeline => "\u{1F4CA}",
        SlotAction::Volume => "\u{1F50A}",
        SlotAction::Queue => "\u{1F4DC}",
        SlotAction::SongWall => "\u{25A6}",
        SlotAction::SleepTimer => "\u{23F1}",
        SlotAction::Locate => "\u{25CE}",
        SlotAction::MarkMoment => "\u{1F4CC}",
        SlotAction::AddToPlaylist => "\u{2606}",
        SlotAction::Subtitles => "\u{1F4AC}",
        SlotAction::LyricStyle => "\u{25A4}",
    }
}

/// Visual state constants from PlayerControlSlotButton.tsx: idle icons render at
/// opacity 40 (hover 100), active gets the white/20 wash (dark) — daylight swaps to
/// black/10 — disabled presses to opacity 20. Icon 20px mobile / 18px desktop in a
/// p-2 rounded-full button (total ~36px); long-press customization at 500ms with
/// 10px slop is a customization-system concern, not yet ported.
pub mod visuals {
    pub const IDLE_OPACITY: f32 = 0.4;
    pub const DISABLED_OPACITY: f32 = 0.2;
    pub const ACTIVE_WASH_ALPHA: f32 = 0.2;
    pub const ICON_SIZE_DESKTOP: f32 = 18.0;
    pub const BUTTON_PADDING: f32 = 8.0;
    pub const LONG_PRESS_MS: u64 = 500;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> SlotContext {
        SlotContext {
            loop_mode: LoopMode::Off,
            can_prev: true,
            can_next: false,
            can_shuffle: true,
            is_liked: false,
            like_disabled: false,
            has_lyrics: true,
            surfaces_available: false,
            has_song: true,
        }
    }

    #[test]
    fn loop_is_the_only_three_state() {
        let mut c = ctx();
        assert!(!resolve_slot(SlotAction::Loop, &c).active);
        c.loop_mode = LoopMode::All;
        assert!(resolve_slot(SlotAction::Loop, &c).active);
        c.loop_mode = LoopMode::One;
        assert!(resolve_slot(SlotAction::Loop, &c).active);
        assert_eq!(LoopMode::Off.cycle(), LoopMode::All);
        assert_eq!(LoopMode::All.cycle(), LoopMode::One);
        assert_eq!(LoopMode::One.cycle(), LoopMode::Off);
    }

    #[test]
    fn like_fills_and_activates() {
        let mut c = ctx();
        assert!(!resolve_slot(SlotAction::Like, &c).filled);
        c.is_liked = true;
        let r = resolve_slot(SlotAction::Like, &c);
        assert!(r.filled && r.active && !r.disabled);
    }

    #[test]
    fn availability_gates() {
        let c = ctx();
        assert!(resolve_slot(SlotAction::Next, &c).disabled);
        assert!(!resolve_slot(SlotAction::Prev, &c).disabled);
        assert!(!resolve_slot(SlotAction::LyricsTimeline, &c).disabled);
        let mut c2 = ctx();
        c2.has_lyrics = false;
        assert!(resolve_slot(SlotAction::LyricsTimeline, &c2).disabled);
    }

    #[test]
    fn island_selection_exact() {
        // volume/like/add-to-playlist/shuffle/subtitles/mark-moment/lyric-style default,
        // slot occupants and unavailable drop before truncation.
        let island = DEFAULT_CAPSULE_ISLAND;
        let slots = [SlotAction::Shuffle, SlotAction::Loop];
        let available = |id: SlotAction| id != SlotAction::Like;
        let out = resolve_capsule_quick_actions(island, &slots, available, None, false);
        assert_eq!(out, vec![
            SlotAction::Volume,
            SlotAction::AddToPlaylist,
            SlotAction::Subtitles,
            SlotAction::MarkMoment,
            SlotAction::LyricStyle,
        ]);
        // touch drops volume.
        let out = resolve_capsule_quick_actions(island, &slots, available, None, true);
        assert!(!out.contains(&SlotAction::Volume));
        // truncation happens after filtering.
        let out = resolve_capsule_quick_actions(island, &slots, available, Some(2), false);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], SlotAction::Volume);
    }

    #[test]
    fn normalize_dedups_and_caps() {
        let input = [SlotAction::Loop, SlotAction::Volume, SlotAction::Volume, SlotAction::Like];
        let out = normalize_capsule_island(&input, &[SlotAction::Loop]);
        assert_eq!(out, vec![SlotAction::Volume, SlotAction::Like]);
    }

    #[test]
    fn surface_actions_disabled_until_palette() {
        let c = ctx();
        assert!(resolve_slot(SlotAction::Volume, &c).disabled);
        assert!(resolve_slot(SlotAction::Queue, &c).disabled);
        let mut c2 = ctx();
        c2.surfaces_available = true;
        assert!(!resolve_slot(SlotAction::Volume, &c2).disabled);
    }
}


// --- The layout placement machine: `types/playerControlSlots.ts`'s
// locatePlayerControl/placePlayerControl exact. One control lives in exactly
// one place; placing it into a slot swaps with the displaced occupant (from
// the other slot or the island), or sends the displaced occupant to the pool.

/// Where a control currently sits: a slot side, an island index, or the pool.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ControlLocation {
    Primary,
    Secondary,
    Island(usize),
    Pool,
}

/// The full layout: two slots plus the ordered island.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ControlLayout {
    pub primary: SlotAction,
    pub secondary: SlotAction,
    pub island: Vec<SlotAction>,
}

impl Default for ControlLayout {
    fn default() -> Self {
        Self {
            primary: DEFAULT_SLOT_PRIMARY,
            secondary: DEFAULT_SLOT_SECONDARY,
            island: DEFAULT_CAPSULE_ISLAND.to_vec(),
        }
    }
}

/// `locatePlayerControl` exact.
pub fn locate_player_control(layout: &ControlLayout, id: SlotAction) -> ControlLocation {
    if layout.primary == id {
        return ControlLocation::Primary;
    }
    if layout.secondary == id {
        return ControlLocation::Secondary;
    }
    match layout.island.iter().position(|&a| a == id) {
        Some(index) => ControlLocation::Island(index),
        None => ControlLocation::Pool,
    }
}

/// What a placement request asks for — upstream's PlayerControlPlacement.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ControlPlacement {
    /// Place into a slot: true = primary, false = secondary.
    Slot(bool),
    /// Insert into the island at an index.
    Island(usize),
    /// Swap a slot occupant with the island entry at the index.
    IslandSwap(usize),
    /// Remove back to the pool.
    Pool,
}

/// `placePlayerControl` exact: returns None when the placement is a no-op or
/// invalid (placing where it already is, emptying a slot, island full).
pub fn place_player_control(layout: &ControlLayout, id: SlotAction, placement: ControlPlacement) -> Option<ControlLayout> {
    let from = locate_player_control(layout, id);
    match placement {
        ControlPlacement::Slot(primary_side) => {
            let (side, other) = if primary_side { (ControlLocation::Primary, ControlLocation::Secondary) } else { (ControlLocation::Secondary, ControlLocation::Primary) };
            let displaced = if primary_side { layout.primary } else { layout.secondary };
            if from == side {
                return None;
            }
            let mut next = layout.clone();
            if from == other {
                // The two slots swap occupants.
                if primary_side {
                    next.primary = id;
                    next.secondary = displaced;
                } else {
                    next.secondary = id;
                    next.primary = displaced;
                }
                return Some(next);
            }
            if let ControlLocation::Island(index) = from {
                // The island entry and the slot swap occupants.
                next.island[index] = displaced;
            }
            if primary_side {
                next.primary = id;
            } else {
                next.secondary = id;
            }
            Some(next)
        }
        ControlPlacement::Island(index) => {
            if matches!(from, ControlLocation::Primary | ControlLocation::Secondary) {
                return None;
            }
            let rest: Vec<SlotAction> = layout.island.iter().copied().filter(|&a| a != id).collect();
            if from == ControlLocation::Pool && rest.len() >= CAPSULE_ISLAND_MAX {
                return None;
            }
            let index = index.min(rest.len());
            if from == ControlLocation::Island(index) {
                return None;
            }
            let mut island = rest;
            island.insert(index, id);
            Some(ControlLayout { island, ..layout.clone() })
        }
        ControlPlacement::IslandSwap(index) => {
            if !matches!(from, ControlLocation::Primary | ControlLocation::Secondary) {
                return None;
            }
            if index >= layout.island.len() {
                return None;
            }
            let target = layout.island[index];
            let mut next = layout.clone();
            next.island[index] = id;
            if from == ControlLocation::Primary {
                next.primary = target;
            } else {
                next.secondary = target;
            }
            Some(next)
        }
        ControlPlacement::Pool => {
            if !matches!(from, ControlLocation::Island(_)) {
                return None;
            }
            Some(ControlLayout {
                island: layout.island.iter().copied().filter(|&a| a != id).collect(),
                ..layout.clone()
            })
        }
    }
}


#[cfg(test)]
mod placement_tests {
    use super::*;

    fn layout() -> ControlLayout {
        ControlLayout::default()
    }

    #[test]
    fn placing_the_same_slot_is_a_noop() {
        let l = layout();
        assert_eq!(place_player_control(&l, SlotAction::Loop, ControlPlacement::Slot(true)), None);
    }

    #[test]
    fn slot_to_slot_swaps() {
        let l = layout();
        let next = place_player_control(&l, SlotAction::LyricsTimeline, ControlPlacement::Slot(true)).unwrap();
        assert_eq!(next.primary, SlotAction::LyricsTimeline);
        assert_eq!(next.secondary, SlotAction::Loop);
    }

    #[test]
    fn island_to_slot_swaps_the_island_entry() {
        let l = layout();
        // Volume is the first island entry by default.
        let next = place_player_control(&l, SlotAction::Volume, ControlPlacement::Slot(true)).unwrap();
        assert_eq!(next.primary, SlotAction::Volume);
        assert_eq!(next.island[0], SlotAction::Loop);
        assert!(!next.island.contains(&SlotAction::Volume));
    }

    #[test]
    fn pool_to_slot_evicts_the_occupant() {
        let l = layout();
        // SleepTimer is in neither slot nor island by default.
        let next = place_player_control(&l, SlotAction::SleepTimer, ControlPlacement::Slot(true)).unwrap();
        assert_eq!(next.primary, SlotAction::SleepTimer);
        // The displaced loop is gone — back to the pool (no duplicates anywhere).
        assert!(!next.island.contains(&SlotAction::Loop));
        assert_eq!(next.secondary, SlotAction::LyricsTimeline);
    }

    #[test]
    fn island_insertion_reorders_without_duplicates() {
        let l = layout();
        let next = place_player_control(&l, SlotAction::Volume, ControlPlacement::Island(2)).unwrap();
        assert_eq!(next.island.len(), l.island.len());
        assert_eq!(next.island.iter().filter(|&&a| a == SlotAction::Volume).count(), 1);
    }

    #[test]
    fn slot_occupant_cannot_enter_the_island_directly() {
        let l = layout();
        assert_eq!(place_player_control(&l, SlotAction::Loop, ControlPlacement::Island(0)), None);
    }

    #[test]
    fn pool_removal_only_from_the_island() {
        let l = layout();
        assert_eq!(place_player_control(&l, SlotAction::Loop, ControlPlacement::Pool), None);
        let next = place_player_control(&l, SlotAction::Volume, ControlPlacement::Pool).unwrap();
        assert!(!next.island.contains(&SlotAction::Volume));
    }

    #[test]
    fn island_swap_exchanges_slot_and_entry() {
        let l = layout();
        let next = place_player_control(&l, SlotAction::Loop, ControlPlacement::IslandSwap(0)).unwrap();
        assert_eq!(next.island[0], SlotAction::Loop);
        assert_eq!(next.primary, SlotAction::Volume);
    }

    #[test]
    fn normalize_drops_slot_occupants_duplicates_and_overflow() {
        let mut island = vec![SlotAction::Loop, SlotAction::Volume, SlotAction::Volume];
        island.extend(std::iter::repeat(SlotAction::Like).take(CAPSULE_ISLAND_MAX + 2));
        let out = normalize_capsule_island(&island, &[SlotAction::Loop, SlotAction::LyricsTimeline]);
        assert!(!out.contains(&SlotAction::Loop));
        assert_eq!(out.iter().filter(|&&a| a == SlotAction::Volume).count(), 1);
        assert!(out.len() <= CAPSULE_ISLAND_MAX);
    }
}

// --- The long-press customization machine (PlayerControlSlotButton.tsx).
// 500ms hold opens the picker; moving past 10px cancels; the press feedback
// (button shrink + charge ring) starts at 140ms so plain clicks never flash it,
// and the ring completes exactly when the picker opens.

/// `LONG_PRESS_MS` (l10).
pub const LONG_PRESS_MS: u64 = 500;
/// `LONG_PRESS_SLOP_PX` (l11).
pub const LONG_PRESS_SLOP_PX: f64 = 10.0;
/// `PRESS_FEEDBACK_DELAY_MS` (l16-19): feedback starts this late and completes
/// in the remaining window, so the ring is full exactly at LONG_PRESS_MS.
pub const PRESS_FEEDBACK_DELAY_MS: u64 = 140;

#[derive(Debug, Default)]
pub struct SlotLongPress {
    since: Option<u64>,
    /// Set when the press fired — the click that follows is swallowed
    /// (upstream's suppressClickRef, cleared on the next press).
    pub fired: bool,
}

impl SlotLongPress {
    /// Pointer down: a fresh press never carries a suppression.
    pub fn press(&mut self, now_ms: u64) {
        self.since = Some(now_ms);
        self.fired = false;
    }

    /// Up, cancel, or leave — the press ends without firing.
    pub fn cancel(&mut self) {
        self.since = None;
    }

    /// Travel past the slop cancels (upstream's pointermove hypot check).
    pub fn moved(&mut self, dx: f64, dy: f64) {
        if (dx * dx + dy * dy).sqrt() > LONG_PRESS_SLOP_PX {
            self.cancel();
        }
    }

    /// Deadline step: returns true exactly once, when the hold crosses 500ms.
    pub fn step(&mut self, now_ms: u64) -> bool {
        match self.since {
            Some(since) if now_ms >= since + LONG_PRESS_MS => {
                self.since = None;
                self.fired = true;
                true
            }
            _ => false,
        }
    }

    /// The wake deadline while a press is held.
    pub fn deadline(&self) -> Option<u64> {
        self.since.map(|since| since + LONG_PRESS_MS)
    }

    /// Whether the feedback visuals show — isPressing upstream, but only after
    /// the feedback delay (before it the button looks untouched on quick taps).
    pub fn feedback_visible(&self, now_ms: u64) -> bool {
        matches!(self.since, Some(since) if now_ms >= since + PRESS_FEEDBACK_DELAY_MS)
    }

    /// The charge ring's fill fraction: 0 at the feedback delay, 1 exactly when
    /// the picker opens — upstream's ring completes in LONG_PRESS - DELAY ms.
    pub fn charge_fraction(&self, now_ms: u64) -> f64 {
        match self.since {
            Some(since) => {
                let elapsed = now_ms.saturating_sub(since + PRESS_FEEDBACK_DELAY_MS);
                (elapsed as f64 / (LONG_PRESS_MS - PRESS_FEEDBACK_DELAY_MS) as f64).min(1.0)
            }
            None => 0.0,
        }
    }

    /// The button shrink upstream scales to 0.88 over the same window.
    pub fn press_scale(&self, now_ms: u64) -> f64 {
        1.0 - 0.12 * self.charge_fraction(now_ms)
    }

    /// A click arrives: swallow exactly the one after a fire.
    pub fn swallow_click(&mut self) -> bool {
        let swallow = self.fired;
        self.fired = false;
        swallow
    }
}

#[cfg(test)]
mod longpress_tests {
    use super::*;

    #[test]
    fn fires_exactly_at_five_hundred() {
        let mut m = SlotLongPress::default();
        m.press(1000);
        assert!(!m.step(1499));
        assert!(m.step(1500));
        assert!(m.fired);
    }

    #[test]
    fn release_before_deadline_never_fires() {
        let mut m = SlotLongPress::default();
        m.press(1000);
        m.cancel();
        assert!(!m.step(1600));
    }

    #[test]
    fn moving_past_the_slop_cancels() {
        let mut m = SlotLongPress::default();
        m.press(1000);
        m.moved(8.0, 8.0); // hypot 11.3 > 10
        assert!(!m.step(1600));
        // Inside the slop the press survives.
        m.press(1000);
        m.moved(6.0, 6.0); // 8.49 < 10
        assert!(m.step(1500));
    }

    #[test]
    fn feedback_starts_at_140_and_completes_at_500() {
        let mut m = SlotLongPress::default();
        m.press(1000);
        assert!(!m.feedback_visible(1139));
        assert!(m.feedback_visible(1140));
        assert_eq!(m.charge_fraction(1140), 0.0);
        assert!((m.charge_fraction(1500) - 1.0).abs() < 1e-9);
        assert!((m.press_scale(1500) - 0.88).abs() < 1e-9);
    }

    #[test]
    fn the_click_after_a_fire_is_swallowed_once() {
        let mut m = SlotLongPress::default();
        m.press(1000);
        m.step(1500);
        assert!(m.swallow_click());
        assert!(!m.swallow_click());
    }
}
