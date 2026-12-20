//! The floating player capsule's expansion state machine, ported from Electron
//! `FloatingPlayerControls.tsx` (handleMouseEnter/handleMouseLeave/revealOnTouch).
//! Pure logic: time is milliseconds passed in by the caller, so tests need no clock.
//!
//! The semantics are exact: entering hover cancels a pending collapse but never
//! restarts a running expand timer; leaving hover cancels a pending expand and
//! only schedules a collapse when the capsule is actually expanded (isHovered).

use crate::playerbar::timing;

/// Whether the capsule shows its expanded content — `isHovered` in the original:
/// the hover-driven expansion, distinct from the compact/desktop layout mode.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Expansion {
    Collapsed,
    Expanded,
}

/// One pending timer: fires at the deadline unless cancelled first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Timer {
    deadline_ms: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CapsuleExpansionMachine {
    expansion: Option<Expansion>,
    expand_timer: Option<Timer>,
    collapse_timer: Option<Timer>,
    /// Touch-revealed quick actions auto-hide at this deadline.
    touch_reveal_until: Option<u64>,
    /// Swallow the click the browser synthesizes after a touch reveal.
    stray_click_until: Option<u64>,
    /// The quick-actions dwell: hover entered at this deadline plus DWELL_MS —
    /// `useCapsuleQuickActionsDwell` upstream. Hover leave clears it.
    dwell_at: Option<u64>,
    has_dwelled: bool,
}

impl CapsuleExpansionMachine {
    pub fn new() -> Self {
        Self::default()
    }

    /// `isHovered` in the original — true once the expand timer fired, false again
    /// once the collapse timer fired.
    pub fn expanded(&self) -> bool {
        matches!(self.expansion, Some(Expansion::Expanded))
    }

    /// The touch-revealed quick action row is showing.
    pub fn touch_revealed(&self, now_ms: u64) -> bool {
        self.touch_reveal_until.is_some_and(|until| now_ms < until)
    }

    /// A click inside the capsule in this window is the browser's synthesized
    /// after-touch click, not a user tap — swallow it.
    pub fn swallow_stray_click(&self, now_ms: u64) -> bool {
        self.stray_click_until.is_some_and(|until| now_ms < until)
    }

    fn expand_delay(compact: bool) -> u64 {
        if compact { timing::COMPACT_HOVER_EXPAND_DELAY_MS as u64 } else { timing::HOVER_EXPAND_DELAY_MS as u64 }
    }

    fn collapse_delay(compact: bool) -> u64 {
        if compact { timing::COMPACT_HOVER_COLLAPSE_DELAY_MS as u64 } else { timing::HOVER_COLLAPSE_DELAY_MS as u64 }
    }

    /// `handleMouseEnter`: cancel a pending collapse; if an expand timer is already
    /// running keep it (never restart); otherwise schedule expansion.
    pub fn mouse_enter(&mut self, now_ms: u64, compact: bool) {
        self.collapse_timer = None;
        // The quick-actions dwell clock (250ms) starts at hover enter regardless of
        // the expand timer's state — upstream's useEffect keys on isHovered alone.
        self.dwell_at = Some(now_ms + timing::QUICK_ACTION_DWELL_MS as u64);
        if self.expand_timer.is_some() {
            return;
        }
        self.expand_timer = Some(Timer { deadline_ms: now_ms + Self::expand_delay(compact) });
    }

    /// `handleMouseLeave`: cancel a pending expand; schedule collapse only when the
    /// capsule actually expanded and no collapse timer is already running.
    pub fn mouse_leave(&mut self, now_ms: u64, compact: bool) {
        self.expand_timer = None;
        self.dwell_at = None;
        self.has_dwelled = false;
        if !self.expanded() || self.collapse_timer.is_some() {
            return;
        }
        self.collapse_timer = Some(Timer { deadline_ms: now_ms + Self::collapse_delay(compact) });
    }

    /// `revealOnTouch`: the touch-tap reveal — quick actions show for TOUCH_REVEAL_MS,
    /// and the synthesized click after it is swallowed for TOUCH_STRAY_CLICK_MS.
    pub fn reveal_on_touch(&mut self, now_ms: u64) {
        self.touch_reveal_until = Some(now_ms + timing::TOUCH_REVEAL_MS as u64);
        self.stray_click_until = Some(now_ms + timing::TOUCH_STRAY_CLICK_MS as u64);
    }

    /// Any interaction with the revealed row re-arms its auto-hide.
    pub fn touch_reveal_interact(&mut self, now_ms: u64) {
        if self.touch_reveal_until.is_some() {
            self.touch_reveal_until = Some(now_ms + timing::TOUCH_REVEAL_MS as u64);
        }
    }

    /// Whether the pointer has dwelled long enough for the quick-actions island —
    /// upstream `hasDwelled`: only ever true while hovered.
    pub fn has_dwelled(&self) -> bool {
        self.has_dwelled
    }

    /// Time progresses: fire due timers. Returns true when anything changed (the
    /// caller invalidates the frame).
    pub fn step(&mut self, now_ms: u64) -> bool {
        let mut changed = false;
        if let Some(dwell_at) = self.dwell_at {
            if now_ms >= dwell_at {
                // One-shot: clearing keeps next_deadline from re-firing the wake.
                self.dwell_at = None;
                if !self.has_dwelled {
                    self.has_dwelled = true;
                    changed = true;
                }
            }
        }
        if let Some(timer) = self.expand_timer {
            if now_ms >= timer.deadline_ms {
                self.expand_timer = None;
                self.expansion = Some(Expansion::Expanded);
                changed = true;
            }
        }
        if let Some(timer) = self.collapse_timer {
            if now_ms >= timer.deadline_ms {
                self.collapse_timer = None;
                self.expansion = Some(Expansion::Collapsed);
                changed = true;
            }
        }
        if let Some(until) = self.touch_reveal_until {
            if now_ms >= until {
                self.touch_reveal_until = None;
                changed = true;
            }
        }
        if let Some(until) = self.stray_click_until {
            if now_ms >= until {
                self.stray_click_until = None;
            }
        }
        changed
    }

    /// The next deadline the machine cares about, so the host can schedule a wake.
    pub fn next_deadline(&self) -> Option<u64> {
        [
            self.expand_timer.map(|t| t.deadline_ms),
            self.collapse_timer.map(|t| t.deadline_ms),
            self.touch_reveal_until,
            self.dwell_at,
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

// ---------------------------------------------------------------------------
// The capsule widget itself: the view composition ported from FloatingPlayerControls.
// ---------------------------------------------------------------------------

use rune::{Color, El, TextStyle, col, el, row, text};

/// The control layout spring — framer-motion `{ stiffness: 280, damping: 24 }` in
/// FloatingPlayerControls.tsx (CONTROL_LAYOUT_SPRING_* in playerbar.rs), mapped to
/// rune's closed-form spring at unit mass. Applied to the capsule subtree: expansion
/// size/position changes and the glass colour shifts spring on it.
pub fn control_layout_spring() -> rune::Spring {
    rune::Spring::from_stiffness_damping(
        crate::playerbar::CONTROL_LAYOUT_SPRING_STIFFNESS as f32,
        crate::playerbar::CONTROL_LAYOUT_SPRING_DAMPING as f32,
        1.0,
    )
}

/// The HiFi progress-row badge in its three upstream container widths. `icon`
/// is a unicode stand-in for the lucide verdict icon until rune's vector icon
/// pipeline exists; the text itself comes from upstream `formatHifiBadge`.
#[derive(Debug, Clone, PartialEq)]
pub struct CapsuleHifiBadge {
    pub text: String,
    pub short_text: String,
    pub chip_text: String,
    pub icon: char,
    pub accent: bool,
}

/// What the capsule reads and commands on its host. Mirrors the collection screen's
/// trait pattern: the app implements this over its playback/settings state.
pub trait CapsuleHost: Send + 'static {
    /// Wall-clock milliseconds for the expansion machine (any epoch, monotonic).
    fn capsule_now_ms(&self) -> u64;
    /// Step the expansion machine (called once per frame by the view builder).
    fn capsule_step(&mut self);
    fn capsule_expanded(&self) -> bool;
    fn capsule_compact(&self) -> bool;
    /// Hover in/out of the capsule hit area.
    fn capsule_hover(&mut self, inside: bool, tx: &mut rune::Tx);

    // Playback surface.
    fn capsule_playing(&self) -> bool;
    /// Upstream suppresses paused-playback auto-expansion while `currentView`
    /// is home, even though the capsule remains mounted there. Compact lane
    /// hosts override this from their navigation surface.
    fn capsule_auto_expand_allowed(&self) -> bool {
        true
    }
    fn capsule_title(&self) -> String;
    fn capsule_can_toggle(&self) -> bool;
    fn capsule_position(&self) -> f64;
    fn capsule_duration(&self) -> f64;
    /// Chorus fraction of the bar, when the lyric data marks one.
    fn capsule_chorus_fraction(&self) -> Option<f64> {
        None
    }
    /// Present only on the HiFi route. The full/short/chip texts are already
    /// localized; the capsule chooses by its own row width like upstream's
    /// container queries.
    fn capsule_hifi_badge(&self) -> Option<CapsuleHifiBadge> {
        None
    }

    // Actions.
    fn capsule_toggle_play(&mut self, tx: &mut rune::Tx);
    /// Commit a seek. During a progress-bar drag this is upstream's pointer-up
    /// commit; note-mark presses also call it directly because they are buttons.
    fn capsule_seek_fraction(&mut self, fraction: f64, tx: &mut rune::Tx);
    /// Upstream `onSeekStart`: the host pauses clock ownership/shows drag state.
    fn capsule_seek_start(&mut self, tx: &mut rune::Tx) {
        let _ = tx;
    }
    /// Upstream range `input` while captured: update the visible bar without
    /// committing playback. Hosts that have no separate preview can leave this
    /// empty; the pointer-up commit still lands.
    fn capsule_seek_preview_fraction(&mut self, fraction: f64, tx: &mut rune::Tx) {
        let _ = (fraction, tx);
    }
    /// Upstream `onSeekEnd`, including cancellation cleanup.
    fn capsule_seek_end(&mut self, tx: &mut rune::Tx) {
        let _ = tx;
    }
    fn capsule_open_hifi_signal(&mut self, tx: &mut rune::Tx) {
        let _ = tx;
    }
    /// Song-note timeline marks as (ratio, at_seconds) — upstream SongNoteMarks
    /// on the progress bar. Empty default: surfaces without notes draw none.
    fn capsule_note_marks(&self) -> Vec<(f64, f64)> {
        Vec::new()
    }

    // The two customizable slots (playerControlSlotActions.ts). Defaults and the
    // resolution logic are upstream-exact; the host answers the context from its
    // playback state.
    fn capsule_slot_primary(&self) -> crate::slots::SlotAction {
        crate::slots::DEFAULT_SLOT_PRIMARY
    }
    fn capsule_slot_secondary(&self) -> crate::slots::SlotAction {
        crate::slots::DEFAULT_SLOT_SECONDARY
    }
    /// The now-playing cover art, decoded: upstream's capsule disc is the
    /// track's artwork, falling back to the placeholder glyph when missing or
    /// broken. Default None — hosts without a cover pipeline stay exact for
    /// the no-cover case.
    fn capsule_cover_pixels(&self) -> Option<(u32, u32, std::sync::Arc<[u8]>)> {
        None
    }
    fn capsule_slot_context(&self) -> crate::slots::SlotContext;
    fn capsule_slot_activate(&mut self, action: crate::slots::SlotAction, tx: &mut rune::Tx);

    // Long-press customization (PlayerControlSlotButton.tsx): the machine is
    // driven through the drag phases — rune's press is release-only, so
    // press-down arrives as the drag Down phase. `primary` keys the slot.
    /// The click path, swallow-aware: returns without acting when the long
    /// press just fired (upstream's suppressClickRef).
    fn capsule_slot_click(&mut self, primary: bool, action: crate::slots::SlotAction, tx: &mut rune::Tx) {
        let _ = primary;
        self.capsule_slot_activate(action, tx);
    }
    fn capsule_slot_longpress_down(&mut self, primary: bool, tx: &mut rune::Tx) {
        let _ = (primary, tx);
    }
    fn capsule_slot_longpress_move(&mut self, primary: bool, dx: f64, dy: f64) {
        let _ = (primary, dx, dy);
    }
    fn capsule_slot_longpress_up(&mut self, primary: bool) {
        let _ = primary;
    }
    /// The press feedback scale — 0.88 fully charged (upstream l145-152).
    fn capsule_slot_press_scale(&self, primary: bool) -> f64 {
        let _ = primary;
        1.0
    }
    /// The charge-ring fill 0..1 — drawn when positive.
    fn capsule_slot_charge(&self, primary: bool) -> f64 {
        let _ = primary;
        0.0
    }
    /// Open the picker over this slot.
    fn capsule_slot_customize(&mut self, primary: bool, tx: &mut rune::Tx) {
        let _ = (primary, tx);
    }
    /// The slot button's layout rect, reported each frame — the picker anchors
    /// to it exactly as upstream reads the DOMRect at open time (the capsule
    /// stays expanded while the picker is open, so the rect is stable).
    fn capsule_slot_layout(&mut self, primary: bool, rect: [f32; 4]) {
        let _ = (primary, rect);
    }
    /// The picker state: which slot's picker is open, if any.
    fn capsule_slot_picker_open(&self) -> Option<bool> {
        None
    }
    /// Pick an action in the open picker — placePlayerControl into the slot.
    fn capsule_slot_pick(&mut self, action: crate::slots::SlotAction, tx: &mut rune::Tx) {
        let _ = (action, tx);
    }
    fn capsule_slot_picker_close(&mut self) {}

    // The quick-actions island: the user's ordered list (defaults until
    // customization lands), the fixed palette button, and the machine visibility.
    fn capsule_island_actions(&self) -> Vec<crate::slots::SlotAction> {
        crate::slots::DEFAULT_CAPSULE_ISLAND.to_vec()
    }
    fn capsule_open_command_palette(&mut self, tx: &mut rune::Tx);
    /// `hoverHitboxBufferPx` — the hover region extends this far below the
    /// capsule. Default none.
    fn capsule_hitbox_buffer(&self) -> f32 {
        0.0
    }
    /// `showQuickActions`: hover dwell (fine pointer) or the touch reveal window.
    fn capsule_quick_actions_visible(&self) -> bool;

    // The title navigator (TrackTitleNavigator.tsx): neighbor titles and the
    // zone/switch handlers. With an empty queue both titles are None and the
    // arrows don't render — upstream renders the plain title in exactly that case.
    fn capsule_prev_title(&self) -> Option<String> {
        None
    }
    fn capsule_next_title(&self) -> Option<String> {
        None
    }
    fn capsule_title_zone_hover(&mut self, side: Option<crate::titlenav::NavSide>, tx: &mut rune::Tx);
    /// Upstream `alwaysShowTrackSwitchButtons` or a touch pointer: arrows stay
    /// visible instead of revealing on the title hover zone.
    fn capsule_title_arrows_visible(&self) -> bool {
        true
    }
    fn capsule_nav_switch(&mut self, side: crate::titlenav::NavSide, tx: &mut rune::Tx);
    /// Reads display/preview titles; steps the confirm clock.
    fn capsule_title_display(&self) -> (String, Option<String>, String);

    // Compact capsule extras: the artist line and the companion reserve (the panel/
    // wall tools button floating over the right end — the companion itself is a
    // later workstream; the reserve geometry is upstream-exact already).
    fn capsule_artist(&self) -> Option<String> {
        None
    }
    fn capsule_has_companion(&self) -> bool {
        false
    }
    /// A tap on the capsule body (not a control): opens the command palette in
    /// production; navigation until that lands.
    fn capsule_tap(&mut self, tx: &mut rune::Tx);

    // Theme colours (linear, as rune Colors): the song's primary, the dimmed
    // secondary and the track colour — upstream defaults white / white-50 / white-10.
    fn capsule_primary(&self) -> Color;
    fn capsule_on_primary(&self) -> Color {
        Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }
    }
    fn capsule_secondary(&self) -> Color {
        Color { a: 0.5, ..self.capsule_primary() }
    }
    fn capsule_track(&self) -> Color {
        crate::tokens_upstream::capsule::track(self.capsule_is_daylight())
    }
    /// Daylight theme mode (the theme controller's isDaylight) — the glass
    /// recipe switches palettes on it. Default dark: the daylight theme system
    /// is a later surface, but the recipe is parameterized exactly now.
    fn capsule_is_daylight(&self) -> bool {
        false
    }
    /// The bottom rest offset in DIP, user-adjustable upward (the baseline system).
    fn capsule_bottom_offset(&self, viewport_height: f32) -> f32 {
        let _ = viewport_height;
        crate::playerbar::PLAYER_BOTTOM_BAR_BASE_OFFSET_PX as f32
    }
}

/// The progress bar, ported from ProgressBar.tsx: time — track — duration row,
/// 10px mono time labels at opacity 60, track h-1.5 rounded, fill in the primary.
/// `key` prefixes the part keys so `/api/debug/layout` finds them.
pub fn progress_bar<S: CapsuleHost>(
    key: &'static str,
    position: f64,
    duration: f64,
    primary: Color,
    secondary: Color,
    track_color: Color,
    chorus: Option<f64>,
    collapsed: bool,
) -> El {
    progress_bar_variant::<S>(key, position, duration, primary, secondary, track_color, chorus, false, &[])
}

/// `variant` upstream: the compact capsule's info mode uses `line` — a 3px strip
/// under the title with no time labels; everything else uses the full row.
#[allow(clippy::too_many_arguments)]
pub fn progress_bar_variant<S: CapsuleHost>(
    key: &'static str,
    position: f64,
    duration: f64,
    primary: Color,
    secondary: Color,
    track_color: Color,
    chorus: Option<f64>,
    line: bool,
    note_marks: &[(f64, f64)],
) -> El {
    progress_bar_variant_with_badge::<S>(key, position, duration, primary, secondary, track_color, chorus, line, note_marks, None, false)
}

#[allow(clippy::too_many_arguments)]
pub fn progress_bar_variant_with_badge<S: CapsuleHost>(
    key: &'static str,
    position: f64,
    duration: f64,
    primary: Color,
    secondary: Color,
    track_color: Color,
    chorus: Option<f64>,
    line: bool,
    note_marks: &[(f64, f64)],
    hifi_badge: Option<&CapsuleHifiBadge>,
    compact_width: bool,
) -> El {
    let fraction = if duration > 0.0 { (position / duration).clamp(0.0, 1.0) } else { 0.0 };
    let time_style = TextStyle::new(10.0, 500.0);
    let mono_dim = Color { a: 0.6 * secondary.a, ..secondary };

    // The track: fill width is the fraction of its laid-out width — expressed as a
    // percentage width child, same visual as the upstream clip-path inset.
    let fill = el()
        .key("progress.fill")
        .pin(Some(0.0), Some(0.0), None, None)
        .h_full()
        .w_frac(fraction as f32)
        .radius(999.0)
        .fill(primary);
    let mut track_children = vec![fill];
    if let Some(ch) = chorus {
        // The chorus tick: 2px wide, stands proud of the track at opacity 50, positioned
        // by a fractional spacer (rune has no percentage absolute positioning).
        track_children.push(
            row()
                .key("progress.chorus_row")
                .w_full()
                .h_full()
                .items_center()
                .child(el().key("progress.chorus_spacer").w_frac(ch as f32))
                .child(
                    el()
                        .key("progress.chorus")
                        .w(2.0)
                        .h(if line { 7.0 } else { 10.0 })
                        .radius(1.0)
                        .fill(Color { a: 0.5 * primary.a, ..primary }),
                ),
        );
    }
    for (mark_index, (ratio, _at)) in note_marks.iter().enumerate() {
        if line {
            break;
        }
        let ratio = *ratio as f32;
        track_children.push(
            row()
                .key(format!("progress.note_mark_row_{mark_index}"))
                .w_full()
                .h_full()
                .items_center()
                .child(el().key(format!("progress.note_mark_spacer_{mark_index}")).w_frac(ratio))
                .child(
                    el()
                        .key(format!("progress.note_mark_{mark_index}"))
                        .w(5.0)
                        .h(5.0)
                        .radius(2.5)
                        .fill(Color { a: 0.85 * primary.a, ..primary })
                        .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                            s.capsule_seek_fraction(ratio as f64, tx);
                        }),
                ),
        );
    }
    let visual_track = el()
        .key("progress.track")
        .w_full()
        .h(if line { 3.0 } else { 6.0 })
        .radius(999.0)
        .fill(track_color)
        .children(track_children);
    // Upstream's invisible range input is the real hit target. In `line` mode
    // it starts 1.5px above the 3px track and is 12px taller (15px total);
    // the default input exactly covers the 6px track. The drag x/w values are
    // local to this hit carrier, whose width matches the track width.
    let track = el()
        .key("progress.hit")
        .grow(1.0)
        .h(if line { 15.0 } else { 6.0 })
        .child(if line { visual_track.absolute(0.0, 1.5) } else { visual_track })
        .on_drag(move |s: &mut S, drag: &mut rune::Drag, tx: &mut rune::Tx| {
            let fraction = (drag.x / drag.w.max(1.0)).clamp(0.0, 1.0) as f64;
            match drag.phase {
                rune::Phase::Down => {
                    s.capsule_seek_start(tx);
                    s.capsule_seek_preview_fraction(fraction, tx);
                }
                rune::Phase::Move => s.capsule_seek_preview_fraction(fraction, tx),
                rune::Phase::Up => {
                    if !drag.cancelled() {
                        s.capsule_seek_fraction(fraction, tx);
                    }
                    s.capsule_seek_end(tx);
                }
            }
        });

    let mut r = row()
        .key(key)
        .w_full()
        .items_center()
        .gap(12.0);
    if !line {
        r = r.child(text(crate::playerbar::format_time(position)).font(time_style.clone()).color(mono_dim).w(32.0));
    }
    r = r.child(track);
    if !line {
        r = r.child(text(crate::playerbar::format_time(duration)).font(time_style).color(mono_dim).w(32.0));
    }
    if !line && let Some(badge) = hifi_badge {
        let label = if compact_width { badge.short_text.clone() } else { badge.text.clone() };
        let tone = if badge.accent { primary } else { secondary };
        r = r.child(
            el()
                .key("progress.hifi_badge")
                .radius(6.0)
                .px(6.0)
                .h(20.0)
                .center()
                .fill(Color { a: if badge.accent { 0.14 } else { 0.10 }, ..tone })
                .on_press(|s: &mut S, tx: &mut rune::Tx| s.capsule_open_hifi_signal(tx))
                .child(
                    row().key("progress.hifi_badge_row").items_center().gap(3.0).child(
                        text(format!("{} {label}", badge.icon))
                            .font(TextStyle::new(10.0, 600.0))
                            .color(Color { a: 0.92 * tone.a, ..tone }),
                    ),
                ),
        );
    }
    r
}

/// The OR of `showExpanded` in FloatingPlayerControls.tsx line 339: hover expansion
/// or auto-expand-when-paused (canAutoExpand = canTogglePlay && duration > 0,
/// playerState !== PLAYING). The view-not-home clause is vacuous in the port — the
/// collection surface replaces the capsule entirely. Slot picker/suggestion states
/// join when the slot system lands. Pure for testing.
pub fn effective_expanded(hover_expanded: bool, can_toggle: bool, duration: f64, playing: bool, auto_expand_allowed: bool) -> bool {
    hover_expanded || (auto_expand_allowed && can_toggle && duration > 0.0 && !playing)
}

/// The quick-actions island (CapsuleQuickActions.tsx): the floating glass pill above
/// the capsule with the user's chosen actions, the fixed command-palette button at
/// the right end. `pb-3` upstream bridges the hover gap; here the island sits inside
/// the capsule's own column so the hover area is continuous by construction.
/// Enter/exit is opacity 0 / y+6 over 0.16s easeOut upstream — animation pending.
pub fn quick_actions_island<S: CapsuleHost>(s: &S) -> El {
    let primary = s.capsule_primary();
    let slot_context = s.capsule_slot_context();
    let slots = [s.capsule_slot_primary(), s.capsule_slot_secondary()];
    let island = s.capsule_island_actions();
    let actions = crate::slots::resolve_capsule_quick_actions(
        &island,
        &slots,
        |id| !crate::slots::resolve_slot(id, &slot_context).disabled,
        None,
        false,
    );
    let button = |action: crate::slots::SlotAction, key: &'static str| -> El {
        el()
            .key(key)
            .w(32.0)
            .h(32.0)
            .radius(16.0)
            .center()
            .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                if !crate::slots::resolve_slot(action, &s.capsule_slot_context()).disabled {
                    s.capsule_slot_activate(action, tx);
                }
            })
            .child(
                text(crate::slots::glyph_of(action, slot_context.loop_mode))
                    .font(TextStyle::new(16.0, 400.0))
                    .color(Color { a: crate::slots::visuals::IDLE_OPACITY * primary.a, ..primary }),
            )
    };
    let mut row = row().key("capsule_island_row").gap(4.0).items_center();
    for (i, action) in actions.iter().enumerate() {
        let key: &'static str = match i {
            0 => "island_0", 1 => "island_1", 2 => "island_2", 3 => "island_3",
            4 => "island_4", 5 => "island_5", 6 => "island_6", _ => "island_7",
        };
        row = row.child(button(*action, key));
    }
    // The fixed palette button, never counted against the island cap.
    row = row.child(
        el()
            .key("island_palette")
            .w(32.0)
            .h(32.0)
            .radius(16.0)
            .center()
            .on_press(|s: &mut S, tx: &mut rune::Tx| s.capsule_open_command_palette(tx))
            .child(
                text("\u{2318}")
                    .font(TextStyle::new(16.0, 400.0))
                    .color(Color { a: crate::slots::visuals::IDLE_OPACITY * primary.a, ..primary }),
            ),
    );
    // The island glass (capsuleGlass.ts): the floating surfaces share the
    // expanded capsule's fill, but their edge is the panel edge — white 0.09
    // dark / black 0.06 daylight — not the capsule's own white/5.
    let (island_fill, island_edge) = if s.capsule_is_daylight() {
        (Color { r: 1.0, g: 1.0, b: 1.0, a: 0.6 }, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.06 })
    } else {
        (Color { r: 0.0, g: 0.0, b: 0.0, a: 0.4 }, Color { r: 1.0, g: 1.0, b: 1.0, a: 0.09 })
    };
    el()
        .key("capsule_island")
        .radius(999.0)
        .fill(island_fill)
        .border(1.0, island_edge)
        .px(8.0)
        .py(4.0)
        .child(row)
}

/// The title navigator view (TrackTitleNavigator.tsx): the current title centered,
/// hover zones w-14 on both sides carrying the 24px arrows, the preview layer
/// crossfading at opacity 55. The text layers are hit-transparent upstream
/// (pointer-events-none); in rune the zones are the only interactive children.
/// Enter-direction slide animation pending (needs the enter/exit transition API).
pub fn title_navigator<S: CapsuleHost>(s: &S, title: &str, primary: Color) -> El {
    let (display, preview, _shown) = s.capsule_title_display();
    let _ = title;
    let prev_title = s.capsule_prev_title();
    let next_title = s.capsule_next_title();
    let arrows_visible = s.capsule_title_arrows_visible();
    let font = TextStyle::new(14.0, 700.0);

    let zone = |side: crate::titlenav::NavSide, neighbor: &Option<String>, key: &'static str| -> El {
        let mut z = el()
            .key(key)
            .w(56.0)
            .h(24.0)
            .on_hover_change(move |s: &mut S, inside: bool, tx: &mut rune::Tx| {
                s.capsule_title_zone_hover(if inside { Some(side) } else { None }, tx);
            });
        if neighbor.is_some() {
            let glyph = match side {
                crate::titlenav::NavSide::Prev => "\u{2039}",
                crate::titlenav::NavSide::Next => "\u{203A}",
            };
            z = z.child(
                el()
                    .key(if matches!(side, crate::titlenav::NavSide::Prev) { "title_prev_arrow" } else { "title_next_arrow" })
                    .w(24.0)
                    .h(24.0)
                    .radius(12.0)
                    .center()
                    .on_press(move |s: &mut S, tx: &mut rune::Tx| s.capsule_nav_switch(side, tx))
                    .child(
                        text(glyph)
                            .font(TextStyle::new(16.0, 700.0))
                            .color(Color { a: if arrows_visible { 0.7 * primary.a } else { 0.0 }, ..primary }),
                    ),
            );
        }
        z
    };

    // Center column: the display title at full opacity, or the preview at 55 when
    // a zone hovers — upstream crossfades the two layers; showing one at a time is
    // the same end state, transition animation pending.
    let shown = preview.as_deref().unwrap_or(&display);
    let alpha = if preview.is_some() { crate::titlenav::PREVIEW_OPACITY } else { 1.0 };
    row()
        .key("capsule_title_row")
        .w_full()
        .items_center()
        .child(zone(crate::titlenav::NavSide::Prev, &prev_title, "title_zone_prev"))
        .child(
            el().key("title_text_box").grow(1.0).center().child(
                text(shown).font(font).color(Color { a: alpha * primary.a, ..primary }),
            ),
        )
        .child(zone(crate::titlenav::NavSide::Next, &next_title, "title_zone_next"))
}

/// The compact capsule (CompactCapsuleViews.tsx): windows under the 960 breakpoint.
/// Collapsed 56px: `[cover][title·artist / 3px line progress][play 40px]` with the
/// info/progress crossfade modes; expanded grows upward — quick row, title row,
/// progress row — over an invariant bottom row (h-12, center 28px from the bottom).
/// The cover disc is the placeholder glyph until the cover pipeline wires in
/// (documented divergence — upstream falls back to the same music note when the
/// artwork is missing or broken, so the no-cover case is exact).
pub fn compact_capsule_view<S: CapsuleHost>(s: &S, key: &'static str) -> El {
    let expanded = s.capsule_expanded();
    let primary = s.capsule_primary();
    let secondary = s.capsule_secondary();
    let track_color = s.capsule_track();
    let playing = s.capsule_playing();
    let title = s.capsule_title();
    let artist = s.capsule_artist();
    let position = s.capsule_position();
    let duration = s.capsule_duration();
    let chorus = s.capsule_chorus_fraction();
    let note_marks = s.capsule_note_marks();
    let can_toggle = s.capsule_can_toggle();

    let play_label = if playing { "\u{23F8}" } else { "\u{25B6}" };
    let play_button = el()
        .key("compact_play")
        .w(40.0)
        .h(40.0)
        .radius(20.0)
        .fill(primary)
        .center()
        .on_press(move |s: &mut S, tx: &mut rune::Tx| {
            if s.capsule_can_toggle() {
                s.capsule_toggle_play(tx);
            }
        })
        .child(
            text(play_label)
                .font(TextStyle::new(17.0, 400.0))
                .color(Color { a: if can_toggle { 1.0 } else { 0.45 }, ..s.capsule_on_primary() }),
        );

    // The cover disc: 40px circle. The artwork clips to the disc when present
    // (upstream's object-cover rounded image); the placeholder note glyph stays
    // for missing or broken art — upstream's exact fallback.
    let mut cover = el()
        .key("compact_cover")
        .w(40.0)
        .h(40.0)
        .radius(20.0)
        .fill(Color { a: 0.15, ..primary })
        .center()
        .child(text("\u{266A}").font(TextStyle::new(16.0, 400.0)).color(Color { a: 0.35 * primary.a, ..primary }));
    if let Some((w, h, rgba)) = s.capsule_cover_pixels() {
        cover = el()
            .key("compact_cover")
            .w(40.0)
            .h(40.0)
            .radius(20.0)
            .pixels_fit(&rune::Pixels::from_shared(w, h, rgba), rune::SurfaceFit::Fill);
    }

    let content: El = if expanded {
        // Expanded: quick row / title row / progress row over the invariant bottom row.
        let slot_context = s.capsule_slot_context();
        let slot_button = |action: crate::slots::SlotAction, key: &'static str, primary_slot: bool| -> El {
            let resolved = crate::slots::resolve_slot(action, &slot_context);
            let alpha = if resolved.disabled {
                crate::slots::visuals::DISABLED_OPACITY
            } else if resolved.active {
                1.0
            } else {
                crate::slots::visuals::IDLE_OPACITY
            };
            el()
                .key(key)
                .w(36.0)
                .h(36.0)
                .radius(18.0)
                .center()
                .press_scale(0.88)
                .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                    if !crate::slots::resolve_slot(action, &s.capsule_slot_context()).disabled {
                        s.capsule_slot_activate(action, tx);
                    }
                })
                .on_long_press(move |s: &mut S, _event: rune::PointerEvent, tx: &mut rune::Tx| {
                    s.capsule_slot_customize(primary_slot, tx);
                })
                .on_secondary_press(move |s: &mut S, _event: rune::PointerPress, tx: &mut rune::Tx| {
                    s.capsule_slot_customize(primary_slot, tx);
                })
                .on_layout_tx(move |s: &mut S, rect: [f32; 4], _tx: &mut rune::Tx| {
                    s.capsule_slot_layout(primary_slot, rect);
                })
                .child(
                    text(crate::slots::glyph_of(action, slot_context.loop_mode))
                        .font(TextStyle::new(crate::slots::visuals::ICON_SIZE_DESKTOP, 400.0))
                        .color(Color { a: alpha * primary.a, ..primary }),
                )
        };
        let hifi_badge = s.capsule_hifi_badge();
        let mut column = col().key("compact_expanded").w_full().gap(12.0);
        if s.capsule_quick_actions_visible() {
            column = column.child(quick_actions_island::<S>(s));
        }
        column = column
            .child(title_navigator::<S>(s, &title, primary))
            .child(progress_bar_variant_with_badge::<S>(
                "progress.full", position, duration, primary, secondary, track_color, chorus, false, &note_marks,
                hifi_badge.as_ref(), true,
            ))
            .child(
                row()
                    .key("compact_bottom_row")
                    .w_full()
                    .h(48.0)
                    .items_center()
                    .gap(8.0)
                    .child(cover)
                    .child(
                        col().key("compact_meta").grow(1.0).gap(2.0).child(
                            text(artist.unwrap_or_default()).font(TextStyle::new(12.0, 400.0)).color(Color { a: 0.6 * secondary.a, ..secondary }),
                        ),
                    )
                    .child(slot_button(s.capsule_slot_primary(), "compact_slot_primary", true))
                    .child(slot_button(s.capsule_slot_secondary(), "compact_slot_secondary", false))
                    .child(play_button),
            );
        column
    } else {
        // Collapsed info mode: cover / title·artist / 3px line progress, play right.
        // (The progress mode — full bar with times when the song card is disabled —
        // joins when the card mode settings land; info mode is the default.)
        let mut collapsed_row = row()
            .key("compact_collapsed")
            .w_full()
            .h(56.0)
            .items_center()
            .gap(8.0)
            .child(cover)
            .child(
                col()
                    .key("compact_info")
                    .grow(1.0)
                    .gap(6.0)
                    .child(
                        row().key("compact_title_line").gap(6.0).items_center().child(
                            text(title).font(TextStyle::new(13.0, 600.0)).color(primary),
                        ),
                    )
                    .child(progress_bar_variant::<S>("progress.line", position, duration, primary, secondary, track_color, chorus, true, &[])),
            )
            .child(play_button);
        if s.capsule_has_companion() {
            collapsed_row = collapsed_row
                .child(el().key("compact_divider").w(1.0).h(24.0).fill(Color { a: 0.15, ..primary }))
                .child(el().key("compact_companion_reserve").w(40.0).h(40.0));
        }
        collapsed_row
    };

    el()
        .key(key)
        .w_full()
        .radius(crate::playerbar::COMPACT_CAPSULE_RADIUS_PX as f32)
        .fill(crate::tokens_upstream::capsule::glass(true, s.capsule_is_daylight()))
        .border(1.0, crate::tokens_upstream::capsule::edge(s.capsule_is_daylight()))
        .px(8.0)
        .on_press(|s: &mut S, tx: &mut rune::Tx| s.capsule_tap(tx))
        // CLICK_DRAG_SLOP_PX 10 (FloatingPlayerControls.tsx l85): a press that
        // travels past 10px is a drag (usually a slightly-missed seek), never a
        // capsule tap. Presses on the seek track never reach this handler at
        // all — innermost-claims is upstream's isOnSeekTrack structurally.
        .click_slop(10.0)
        .on_hover_change(|s: &mut S, inside: bool, tx: &mut rune::Tx| s.capsule_hover(inside, tx))
        .motion(control_layout_spring())
        .child(content)
}

/// The capsule widget: collapsed is the progress row alone in a slim pill;
/// expanded adds the title row, the 48px play button and the slot positions.
pub fn capsule_view<S: CapsuleHost>(s: &S, key: &'static str) -> El {
    // `showExpanded` in the original is an OR, not just the hover machine:
    // hover expansion, the touch reveal, and — critically — auto-expand whenever
    // playback is not playing with a loaded track (canAutoExpand = canTogglePlay
    // && duration > 0; the view-not-home clause is vacuous here because the
    // collection surface replaces the capsule entirely). Slot picker/suggestion
    // states join when the slot system lands.
    let expanded = effective_expanded(
        s.capsule_expanded(),
        s.capsule_can_toggle(),
        s.capsule_duration(),
        s.capsule_playing(),
        s.capsule_auto_expand_allowed(),
    );
    let compact = s.capsule_compact();
    let primary = s.capsule_primary();
    let secondary = s.capsule_secondary();
    let track_color = s.capsule_track();
    let playing = s.capsule_playing();
    let title = s.capsule_title();
    let position = s.capsule_position();
    let duration = s.capsule_duration();
    let chorus = s.capsule_chorus_fraction();
    let can_toggle = s.capsule_can_toggle();

    // Glass surfaces from capsuleGlass/FloatingPlayerControls: expanded is black/40,
    // collapsed black/20 with the white/5 hairline (the daylight variants are the
    // host theme's job — same alphas, inverted paper).
    // The glass recipe (FloatingPlayerControls.tsx l223-224): the fills are
    // fixed black/white alphas — never theme-derived — and the border is a
    // fixed white alpha too, not the primary color. Daylight switches fill
    // and border palette together; backdrop-blur-xl is the compositor's
    // business (documented divergence — rune glass blur pending).
    let daylight = s.capsule_is_daylight();
    let glass = crate::tokens_upstream::capsule::glass(expanded, daylight);
    let edge = crate::tokens_upstream::capsule::edge(daylight);

    let hifi_badge = s.capsule_hifi_badge();
    let progress = progress_bar_variant_with_badge::<S>(
        "progress.root", position, duration, primary, secondary, track_color, chorus, false, &[],
        hifi_badge.as_ref(), compact,
    );

    let content: El = if expanded {
        // Expanded grid, upstream rows: title centered / play+slots / progress.
        let play_label = if playing { "\u{23F8}" } else { "\u{25B6}" };
        let play_button = el()
            .key("capsule_play")
            .w(48.0)
            .h(48.0)
            .radius(24.0)
            .fill(primary)
            .center()
            .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                if s.capsule_can_toggle() {
                    s.capsule_toggle_play(tx);
                }
            })
            .child(text(play_label).font(TextStyle::new(18.0, 400.0)).color(Color { a: if can_toggle { 1.0 } else { 0.45 }, ..s.capsule_on_primary() }));
        // Desktop grid truth (FloatingPlayerControls.tsx:1030): the play button is
        // col 1 spanning both rows, title/progress share the growing center column,
        // the two slots group at col 3 (right edge) with gap-1. The mobile stacking
        // order is the compact capsule's own file upstream — not this layout.
        let slot_context = s.capsule_slot_context();
        let slot_button = |action: crate::slots::SlotAction, key: &'static str, primary_slot: bool| -> El {
            let resolved = crate::slots::resolve_slot(action, &slot_context);
            let glyph = crate::slots::glyph_of(action, slot_context.loop_mode);
            let alpha = if resolved.disabled {
                crate::slots::visuals::DISABLED_OPACITY
            } else if resolved.active {
                1.0
            } else {
                crate::slots::visuals::IDLE_OPACITY
            };
            let wash = if resolved.active && !resolved.disabled {
                Color { a: crate::slots::visuals::ACTIVE_WASH_ALPHA, ..primary }
            } else {
                Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }
            };
            // Long-press customization rides rune's native gesture: the hold
            // threshold is 0.5s — exactly upstream's LONG_PRESS_MS — with slop
            // cancellation and click suppression built in (upstream's
            // suppressClickRef is structural here). The shrink feedback is
            // press_scale at upstream's 0.88. Divergences documented: rune's
            // feedback starts at press-down rather than after upstream's 140ms
            // delay, and the charge ring needs a vector arc pipeline. A
            // secondary (right-click) press opens the picker too, matching
            // upstream's onContextMenu.
            el()
                .key(key)
                .w(36.0)
                .h(36.0)
                .radius(18.0)
                .fill(wash)
                .center()
                .press_scale(0.88)
                .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                    if !crate::slots::resolve_slot(action, &s.capsule_slot_context()).disabled {
                        s.capsule_slot_activate(action, tx);
                    }
                })
                .on_long_press(move |s: &mut S, _event: rune::PointerEvent, tx: &mut rune::Tx| {
                    s.capsule_slot_customize(primary_slot, tx);
                })
                .on_secondary_press(move |s: &mut S, _event: rune::PointerPress, tx: &mut rune::Tx| {
                    s.capsule_slot_customize(primary_slot, tx);
                })
                .on_layout_tx(move |s: &mut S, rect: [f32; 4], _tx: &mut rune::Tx| {
                    s.capsule_slot_layout(primary_slot, rect);
                })
                .child(
                    text(glyph)
                        .font(TextStyle::new(crate::slots::visuals::ICON_SIZE_DESKTOP, 400.0))
                        .color(Color { a: alpha * primary.a, ..primary }),
                )
        };
        row()
            .key("capsule_expanded")
            .w_full()
            .items_center()
            .gap(16.0)
            .child(play_button)
            .child(
                col()
                    .key("capsule_center")
                    .grow(1.0)
                    .gap(8.0)
                    .child(title_navigator::<S>(s, &title, primary))
                    .child(progress),
            )
            .child(
                row()
                    .key("capsule_slots")
                    .gap(4.0)
                    .items_center()
                    .child(slot_button(s.capsule_slot_primary(), "capsule_slot_primary", true))
                    .child(slot_button(s.capsule_slot_secondary(), "capsule_slot_secondary", false)),
            )
    } else {
        el().key("capsule_collapsed").w_full().h(32.0).center().child(progress)
    };

    let body = el()
        .key(key)
        .w_full()
        .radius(if compact { crate::playerbar::COMPACT_CAPSULE_HEIGHT_PX as f32 / 2.0 } else { 999.0 })
        .fill(glass)
        // capsuleGlass.ts: backdrop-blur-xl — Tailwind blur(24px), the CSS
        // parameter is the gaussian sigma.
        .backdrop_blur(crate::tokens_upstream::capsule::BLUR)
        .border(1.0, edge)
        .px(if expanded { 12.0 } else { 16.0 })
        .py(if expanded { 12.0 } else { 8.0 })
        .on_press(|s: &mut S, tx: &mut rune::Tx| s.capsule_tap(tx))
        .click_slop(10.0)
        .motion(control_layout_spring())
        .child(content);

    // The hover region is the outer column — island included — so moving the
    // pointer from the capsule up onto the island never fires a leave (upstream
    // bridges the same gap with the island's pb-3).
    let mut region = col()
        .key("capsule_hover_region")
        .w_full()
        .items_center()
        .on_hover_change(|s: &mut S, inside: bool, tx: &mut rune::Tx| s.capsule_hover(inside, tx));
    if s.capsule_quick_actions_visible() {
        region = region.gap(12.0).child(quick_actions_island::<S>(s));
    }
    region = region.child(body);
    // paddingBottom/marginBottom pair upstream: the hitbox patch extends below
    // the capsule without moving it — the pin is lowered by the same amount in
    // the app view, so this trailing strip exactly covers the gap.
    let buffer = s.capsule_hitbox_buffer();
    if buffer > 0.0 {
        region = region.child(el().key("hitbox_buffer").w(1.0).h(buffer));
    }
    region
}

// ---------------------------------------------------------------------------
// Compact capsule phase machine — FloatingPlayerControls.tsx l68/l358-394.
// Compact expansion does not scale: the capsule is already final size and a
// clip-path reveals it from the bottom edge (open 420ms), the quick row's
// extra strip grows (grow 340ms), collapse closes downward (close 280ms) while
// still painting the expanded content, swapping to collapsed only after.

/// COMPACT_CLOSE_MS.
pub const COMPACT_CLOSE_MS: u64 = 280;
/// compact-capsule-open keyframe duration.
pub const COMPACT_OPEN_MS: u64 = 420;
/// compact-capsule-grow keyframe duration.
pub const COMPACT_GROW_MS: u64 = 340;
/// `--dock-ease` cubic-bezier(0.32, 0.72, 0, 1) — open/grow.
pub const DOCK_EASE: [f32; 4] = [0.32, 0.72, 0.0, 1.0];
/// `--dock-ease-in-out` cubic-bezier(0.45, 0, 0.2, 1) — close.
pub const DOCK_EASE_IN_OUT: [f32; 4] = [0.45, 0.0, 0.2, 1.0];

/// The capsule dock state input — rest / expanded / quick / none.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockCapsuleState {
    None,
    Rest,
    Expanded,
    Quick,
}

/// `compactPhase` — 'none' | 'open' | 'grow' | 'close'.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CompactPhase {
    None,
    Open,
    Grow,
    Close,
}

/// The phase machine plus the closing-quick memory: collapsing from quick
/// keeps the quick row painted for the close animation so the capsule's top
/// edge does not jump down a strip first.
#[derive(Clone, Copy, Debug)]
pub struct CompactPhaseMachine {
    phase: CompactPhase,
    prev_state: DockCapsuleState,
    /// Milliseconds into the close animation; reaches COMPACT_CLOSE_MS →
    /// phase returns to None.
    close_elapsed_ms: u64,
    /// Whether the closing capsule still paints its quick row.
    pub closing_quick: bool,
}

impl CompactPhaseMachine {
    pub fn new() -> Self {
        Self {
            phase: CompactPhase::None,
            prev_state: DockCapsuleState::None,
            close_elapsed_ms: 0,
            closing_quick: false,
        }
    }

    pub fn phase(&self) -> CompactPhase {
        self.phase
    }

    /// `renderCompactExpanded` — expanded content renders while expanded OR
    /// while the close animation is still playing.
    pub fn render_expanded(&self, show_expanded: bool) -> bool {
        show_expanded || self.phase == CompactPhase::Close
    }

    /// The dock-state transition effect. `is_compact` false or a 'none' state
    /// resets the machine. Mirrors the useLayoutEffect chain exactly.
    pub fn transition(&mut self, state: DockCapsuleState, is_compact: bool) {
        let prev = self.prev_state;
        self.prev_state = state;
        if prev == state {
            return;
        }
        if !is_compact || state == DockCapsuleState::None {
            self.phase = CompactPhase::None;
            self.closing_quick = false;
            self.close_elapsed_ms = 0;
        } else if state == DockCapsuleState::Rest {
            let closing = prev == DockCapsuleState::Expanded || prev == DockCapsuleState::Quick;
            self.closing_quick = closing && prev == DockCapsuleState::Quick;
            self.phase = if closing { CompactPhase::Close } else { CompactPhase::None };
            self.close_elapsed_ms = 0;
        } else if prev == DockCapsuleState::Rest || prev == DockCapsuleState::None {
            self.phase = CompactPhase::Open;
        } else if state == DockCapsuleState::Quick {
            self.phase = CompactPhase::Grow;
        }
    }

    /// Advance the close timer — the upstream setTimeout(COMPACT_CLOSE_MS).
    pub fn step(&mut self, dt_ms: u64) {
        if self.phase != CompactPhase::Close {
            return;
        }
        self.close_elapsed_ms += dt_ms;
        if self.close_elapsed_ms >= COMPACT_CLOSE_MS {
            self.phase = CompactPhase::None;
            self.closing_quick = false;
            self.close_elapsed_ms = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_expands_after_desktop_delay() {
        let mut m = CapsuleExpansionMachine::new();
        m.mouse_enter(1000, false);
        assert!(!m.expanded());
        assert!(!m.step(1019));
        assert!(m.step(1020));
        assert!(m.expanded());
    }

    #[test]
    fn compact_delays_are_longer() {
        let mut m = CapsuleExpansionMachine::new();
        m.mouse_enter(0, true);
        assert!(!m.step(20));
        assert!(!m.step(69));
        assert!(m.step(70));
        assert!(m.expanded());
    }

    #[test]
    fn enter_cancels_pending_collapse() {
        let mut m = CapsuleExpansionMachine::new();
        m.mouse_enter(0, false);
        m.step(20);
        assert!(m.expanded());
        m.mouse_leave(100, false);
        m.mouse_enter(150, false);
        m.step(300);
        assert!(m.expanded());
    }

    #[test]
    fn leave_before_expand_fires_never_expands() {
        let mut m = CapsuleExpansionMachine::new();
        m.mouse_enter(0, false);
        m.mouse_leave(10, false);
        m.step(1000);
        assert!(!m.expanded());
    }

    #[test]
    fn leave_unexpanded_schedules_nothing() {
        let mut m = CapsuleExpansionMachine::new();
        m.mouse_leave(0, false);
        assert_eq!(m.next_deadline(), None);
    }

    #[test]
    fn collapse_fires_after_delay() {
        let mut m = CapsuleExpansionMachine::new();
        m.mouse_enter(0, false);
        m.step(20);
        m.mouse_leave(100, false);
        assert!(m.expanded());
        assert!(!m.step(199));
        assert!(m.step(200));
        assert!(!m.expanded());
    }

    #[test]
    fn enter_while_expand_pending_does_not_restart_timer() {
        // handleMouseEnter returns early when an expand timer is already running.
        let mut m = CapsuleExpansionMachine::new();
        m.mouse_enter(0, false);
        m.mouse_enter(10, false);
        assert!(m.step(20));
        assert!(m.expanded());
    }

    #[test]
    fn leave_then_reenter_gets_a_fresh_delay() {
        // mouseLeave clears the expand timeout — a re-entry starts a NEW timer,
        // so the deadline is measured from the second entry, not the first.
        let mut m = CapsuleExpansionMachine::new();
        m.mouse_enter(0, false);
        m.mouse_leave(5, false);
        m.mouse_enter(10, false);
        assert!(!m.step(20));
        assert!(m.step(30));
        assert!(m.expanded());
    }

    #[test]
    fn touch_reveal_auto_hides() {
        let mut m = CapsuleExpansionMachine::new();
        m.reveal_on_touch(0);
        assert!(m.touch_revealed(3999));
        assert!(!m.touch_revealed(4000));
        assert!(m.step(4000));
        assert!(!m.touch_revealed(4001));
    }

    #[test]
    fn stray_click_window() {
        let mut m = CapsuleExpansionMachine::new();
        m.reveal_on_touch(0);
        assert!(m.swallow_stray_click(399));
        assert!(!m.swallow_stray_click(400));
    }

    #[test]
    fn auto_expands_when_paused_with_loaded_track() {
        // FloatingPlayerControls.tsx:339 — paused/idle/ended with a loaded track shows
        // expanded without any hover.
        assert!(effective_expanded(false, true, 200.0, false, true));
        assert!(!effective_expanded(false, true, 200.0, false, false));
        // Playing collapses again (hover drives expansion then).
        assert!(!effective_expanded(false, true, 200.0, true, true));
        // No track or no duration: never auto-expands.
        assert!(!effective_expanded(false, false, 200.0, false, true));
        assert!(!effective_expanded(false, true, 0.0, false, true));
        // Hover expands regardless.
        assert!(effective_expanded(true, false, 0.0, true, true));
    }

    use super::{CompactPhaseMachine, CompactPhase, DockCapsuleState, COMPACT_CLOSE_MS};

    #[test]
    fn open_from_rest_then_close_with_timer() {
        let mut m = CompactPhaseMachine::new();
        m.transition(DockCapsuleState::Rest, true);
        assert_eq!(m.phase(), CompactPhase::None);
        m.transition(DockCapsuleState::Expanded, true);
        assert_eq!(m.phase(), CompactPhase::Open);
        m.transition(DockCapsuleState::Rest, true);
        assert_eq!(m.phase(), CompactPhase::Close);
        assert!(m.render_expanded(false), "expanded content paints through the close");
        m.step(COMPACT_CLOSE_MS - 1);
        assert_eq!(m.phase(), CompactPhase::Close);
        m.step(1);
        assert_eq!(m.phase(), CompactPhase::None);
        assert!(!m.render_expanded(false));
    }

    #[test]
    fn quick_close_keeps_quick_row() {
        let mut m = CompactPhaseMachine::new();
        m.transition(DockCapsuleState::Expanded, true);
        m.transition(DockCapsuleState::Quick, true);
        assert_eq!(m.phase(), CompactPhase::Grow);
        m.transition(DockCapsuleState::Rest, true);
        assert!(m.closing_quick);
    }

    #[test]
    fn expanded_close_has_no_quick_row() {
        let mut m = CompactPhaseMachine::new();
        m.transition(DockCapsuleState::Expanded, true);
        m.transition(DockCapsuleState::Rest, true);
        assert!(!m.closing_quick);
    }

    #[test]
    fn non_compact_resets() {
        // Upstream truth: a bare isCompact flip does NOT reset (the effect
        // early-returns when the state is unchanged; the phase attribute is
        // only applied in compact mode anyway). A state CHANGE while not
        // compact does reset through the !isCompact branch.
        let mut m = CompactPhaseMachine::new();
        m.transition(DockCapsuleState::Expanded, true);
        assert_eq!(m.phase(), CompactPhase::Open);
        m.transition(DockCapsuleState::Expanded, false);
        assert_eq!(m.phase(), CompactPhase::Open, "bare compact flip keeps the phase");
        m.transition(DockCapsuleState::Rest, false);
        assert_eq!(m.phase(), CompactPhase::None, "state change while not compact resets");
    }
}
