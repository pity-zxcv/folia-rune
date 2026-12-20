//! The now-playing toast — upstream src/components/app/overlays/NowPlayingToast.tsx
//! and the now-playing-toast/ helpers. This module ports the pure logic verbatim
//! (visibility machine, card geometry, next-up resolution); the card's element
//! lives in view.rs.
//!
//! Documented adaptations vs upstream:
//! - no drag-positioning interaction yet (the position system half): the card
//!   renders at the resolved point and the saved position is honored, but the
//!   positioning session (drag/keyboard/save) is not wired — follow-up.
//! - the transition shader border (PulsingBorderProgress, @paper-design) is not
//!   ported: rune has no rounded-rect progress shader pipeline yet. The border
//!   cue itself is already consumed by transition_cue.rs.
//! - FM mode and the 舞台 stage never exist locally — resolveNextUpTrack treats
//!   both as false, which matches upstream's behavior for local playback.
//! - capsule-integrated compact form (progress-bar v3) is not ported: the card
//!   always renders in the wide form.

use folia_store::{CardPosition, TrackPillMode};

/// MARGIN — upstream nowPlayingCardPosition.ts: the card never hugs an edge.
pub const CARD_MARGIN_PX: f64 = 24.0;
/// NEXT_UP_LEAD_SEC — upstream trackEndCountdownStore.ts: a plain track end
/// previews the queue's next track during its last 5 seconds.
pub const NEXT_UP_LEAD_SEC: f64 = 5.0;

fn clamp(value: f64, min: f64, max: f64) -> f64 {
    value.max(min).min(max)
}

/// CardViewport — width/height of the window plus the measured card size.
#[derive(Debug, Clone, Copy)]
pub struct CardViewport {
    pub width: f64,
    pub height: f64,
    pub card_width: f64,
    pub card_height: f64,
}

/// cardPositionBounds, verbatim.
pub fn card_position_bounds(vp: CardViewport) -> (f64, f64, f64, f64) {
    let left = CARD_MARGIN_PX.min(((vp.width - vp.card_width) / 2.0).max(0.0));
    let top = CARD_MARGIN_PX.min(((vp.height - vp.card_height) / 2.0).max(0.0));
    let right = left.max(vp.width - vp.card_width - CARD_MARGIN_PX);
    let bottom = top.max(vp.height - vp.card_height - CARD_MARGIN_PX);
    (left, top, right, bottom)
}

/// clampCardPoint, verbatim.
pub fn clamp_card_point(x: f64, y: f64, vp: CardViewport) -> (f64, f64) {
    let (left, top, right, bottom) = card_position_bounds(vp);
    (clamp(x, left, right), clamp(y, top, bottom))
}

/// resolveCardPoint, verbatim: a saved relative position resolves inside the
/// bounds; no position means the default bottom-left at `bottom` px from the
/// window's bottom edge, clamped into the bounds.
pub fn resolve_card_point(position: Option<CardPosition>, vp: CardViewport, bottom: f64) -> (f64, f64) {
    let (left, top, right, bottom_bound) = card_position_bounds(vp);
    if let Some(pos) = position {
        (
            left + pos.x * (right - left),
            top + pos.y * (bottom_bound - top),
        )
    } else {
        clamp_card_point(CARD_MARGIN_PX, vp.height - vp.card_height - bottom, vp)
    }
}

/// relativeCardPosition, verbatim.
pub fn relative_card_position(x: f64, y: f64, vp: CardViewport) -> CardPosition {
    let (left, top, right, bottom) = card_position_bounds(vp);
    let (cx, cy) = clamp_card_point(x, y, vp);
    CardPosition {
        x: if right > left { (cx - left) / (right - left) } else { 0.0 },
        y: if bottom > top { (cy - top) / (bottom - top) } else { 0.0 },
    }
}

/// useNowPlayingCardVisibility's pure decision, given everything upstream's
/// hook reads. `hold_open` is positioning || always || next-up || mixing; the
/// caller tracks it per frame. `elapsed_since_start_sec` is how long the
/// current countdown epoch (track change, or the hold release) has been
/// running.
pub fn card_visible(mode: TrackPillMode, timeout_sec: u32, elapsed_since_start_sec: f64, hold_open: bool) -> bool {
    if hold_open {
        return true;
    }
    match mode {
        TrackPillMode::Never => false,
        TrackPillMode::Always => true,
        TrackPillMode::Auto => {
            let hide_delay = (timeout_sec.max(3).min(60)) as f64;
            elapsed_since_start_sec < hide_delay
        }
    }
}

/// isInTrackEndCountdown, verbatim.
pub fn in_track_end_countdown(enabled: bool, duration: f64, time: f64) -> bool {
    enabled
        && duration.is_finite()
        && duration > 0.0
        && duration - time > 0.0
        && duration - time <= NEXT_UP_LEAD_SEC
}

/// nextQueueIndex — upstream utils/playbackNeighbors.ts: the index a natural
/// track end advances to, -1 when the queue dies at its tail.
pub fn next_queue_index(len: usize, current: i64, loop_mode: folia_ui_rune::slots::LoopMode) -> i64 {
    if len == 0 {
        return -1;
    }
    if current < 0 {
        return 0;
    }
    let cur = current as usize;
    if cur + 1 < len {
        return current + 1;
    }
    match loop_mode {
        folia_ui_rune::slots::LoopMode::All => 0,
        // 'one' never reaches here upstream (resolveNextUpTrack rejects it
        // first); off falls off the end.
        _ => -1,
    }
}

/// resolveNextUpTrack, verbatim minus FM/stage which never exist locally.
/// Returns the queue index of the previewed track.
pub fn resolve_next_up_index(queue_len: usize, current_index: Option<usize>, loop_mode: folia_ui_rune::slots::LoopMode) -> Option<usize> {
    if queue_len == 0 || loop_mode == folia_ui_rune::slots::LoopMode::One {
        return None;
    }
    let cur = match current_index {
        Some(index) => index as i64,
        // currentIndex < 0 && !fallbackToQueueHead → null
        None => return None,
    };
    let next = next_queue_index(queue_len, cur, loop_mode);
    if next >= 0 && (next as usize) < queue_len {
        Some(next as usize)
    } else {
        None
    }
}

/// Everything the card needs this frame — computed once in the scene pump,
/// consumed by the overlay renderer in view.rs.
#[derive(Debug, Clone)]
pub struct ToastFrame {
    pub visible: bool,
    pub is_next_up: bool,
    /// The song the card shows — during the countdown/blend preview this is
    /// still the playing one; nextUp carries the previewed successor.
    pub title: String,
    pub artist: Option<String>,
    pub track_path: Option<std::path::PathBuf>,
    pub next_up_title: Option<String>,
    pub next_up_artist: Option<String>,
}

/// The visibility state machine, upstream useNowPlayingCardVisibility: the
/// countdown epoch restarts at a track change AND at the moment holdOpen
/// releases. Runs in the scene pump before the frame is drawn.
pub fn sync(state: &mut crate::state::AppState) {
    let mode = state.settings.stage.track_pill_mode;
    let now = std::time::Instant::now();

    // Track identity: upstream keys the countdown on the playback song key.
    let track_key = state.playback.current().map(|track| track.id);
    if track_key != state.toast_track_key {
        state.toast_track_key = track_key;
        state.toast_epoch_started = now;
    }

    // Next-up resolution — upstream resolveNextUpTrack. During a blend the
    // base song is the DISPLAYED (outgoing) one; upstream keeps the same
    // queue-successor rule for it, so the port needs only one lookup.
    let next_index = crate::now_playing::resolve_next_up_index(
        state.queue.len(),
        state.queue_index,
        state.loop_mode,
    );
    let next_track = next_index
        .and_then(|index| state.queue.get(index).copied())
        .and_then(|id| state.library_tracks.iter().find(|track| track.id == id).cloned());

    // isNextUp = blend tail OR plain track-end countdown, but only with a
    // track to preview (upstream: stageNextUp !== null gates both).
    let in_countdown = crate::now_playing::in_track_end_countdown(
        true,
        state.playback.status().duration,
        state.playback.status().position,
    );
    let in_tail = state.playback.automix_handoff_progress.is_some();
    let is_next_up = next_track.is_some() && mode != folia_store::TrackPillMode::Never && (in_tail || in_countdown);

    // isMixing — the transition border drawing on the card. The cue overlay
    // already carries that fact.
    let is_mixing = state.transition_cue.is_some();

    // holdOpen = positioning || always || next-up || mixing. Positioning is
    // not wired yet (documented); the rest is verbatim.
    // holdOpen = positioning || always || next-up || mixing — verbatim.
    let hold_open = state.toast_positioning
        || mode == folia_store::TrackPillMode::Always
        || is_next_up
        || is_mixing;
    if state.toast_was_held && !hold_open {
        state.toast_epoch_started = now;
    }
    state.toast_was_held = hold_open;

    let elapsed = now.duration_since(state.toast_epoch_started).as_secs_f64();
    // shouldShowNowPlayingToast: the surface gates first — player always, the
    // collection (upstream home) only when the listener opted in. Lattice
    // does not exist in the port.
    let on_screen = match state.nav {
        crate::state::NavSurface::Player => true,
        crate::state::NavSurface::Collection => state.settings.stage.track_pill_on_home,
        // Lattice is the queue collage — upstream shows the toast there the
        // same as the player page.
        crate::state::NavSurface::Lattice => true,
    };
    let visible = on_screen
        && (mode != folia_store::TrackPillMode::Never || state.toast_positioning)
        && track_key.is_some()
        && crate::now_playing::card_visible(
            mode,
            state.settings.stage.track_pill_timeout_sec,
            elapsed,
            hold_open,
        );

    // Enter/exit choreography (framer-motion, verbatim): a fresh appearance
    // tweens in from x = -32 over 0.35 s easeOut; a disappearance keeps the
    // card mounted for 0.35 s sliding to x = -16 while fading. The port has
    // no capsule, so enterX is always CARD_ENTER_X (-32) and the 0.48 s
    // dock-ease variant never applies (documented).
    if visible && !state.toast_was_visible {
        state.toast_enter_started = Some(now);
        state.toast_exit = None;
    }
    if !visible && state.toast_was_visible {
        if let Some(frame) = state.toast_frame.clone() {
            state.toast_exit = Some((frame, now));
        }
    }
    state.toast_was_visible = visible;

    state.toast_frame = if visible {
        let current = state.playback.current().cloned();
        Some(ToastFrame {
            visible,
            is_next_up,
            title: current.as_ref().map(|track| track.title.clone()).unwrap_or_default(),
            artist: current.as_ref().and_then(|track| track.artist.clone()).filter(|artist| !artist.is_empty()),
            track_path: current.as_ref().map(|track| track.path.clone()),
            next_up_title: if is_next_up { next_track.as_ref().map(|track| track.title.clone()) } else { None },
            next_up_artist: if is_next_up {
                next_track.as_ref().and_then(|track| track.artist.clone()).filter(|artist| !artist.is_empty())
            } else {
                None
            },
        })
    } else {
        None
    };
}


/// framer-motion's easeOut: cubic-bezier(0, 0, 0.58, 1) — evaluated with
/// the exact framer solver (pure binary subdivision; the Newton-Raphson
/// iteration was removed upstream in motion-utils).
fn ease_out_bezier(x: f32) -> f32 {
    folia_ui_rune::collection::framer_cubic_bezier(0.0, 0.0, 0.58, 1.0, x as f64) as f32
}

/// framer durations: 0.35 s both ways (enterX is always CARD_ENTER_X here).
pub const TOAST_TWEEN_SECONDS: f32 = 0.35;

/// The (x offset, opacity) pair for a card `age` seconds into its tween.
/// `enter` picks the direction — exit mirrors it toward x = -16.
pub fn tween_offsets(age: f32, enter: bool) -> (f32, f32) {
    let progress = ease_out_bezier((age / TOAST_TWEEN_SECONDS).clamp(0.0, 1.0));
    if enter {
        (-32.0 * (1.0 - progress), progress)
    } else {
        (-16.0 * progress, 1.0 - progress)
    }
}

#[cfg(test)]
mod tween_tests {
    #[test]
    fn ease_out_matches_framer_endpoints() {
        assert!((super::ease_out_bezier(0.0)).abs() < 1e-4);
        assert!((super::ease_out_bezier(1.0) - 1.0).abs() < 1e-4);
        // Reference values for cubic-bezier(0,0,0.58,1) computed with the
        // standard solver: fast early, decelerating into the end.
        assert!((super::ease_out_bezier(0.25) - 0.3781).abs() < 1e-3);
        assert!((super::ease_out_bezier(0.5) - 0.6846).abs() < 1e-3);
        assert!((super::ease_out_bezier(0.75) - 0.9065).abs() < 1e-3);
    }
}

// --- The card itself (NowPlayingToast.tsx) -----------------------------------
//
// Upstream: rounded-full border p-2 pr-5 backdrop-blur-xl, cover h-11 w-11
// circle with a Music-glyph fallback, label row text-[9px] uppercase
// tracking-[0.14em], title text-[13px] font-bold truncate max-w-[200px],
// artist text-[11px]. The enter/exit choreography (framer-motion layout tweens)
// is not ported — rune has no layout-animation tween for this yet, documented.

use rune::{col, el, row, text, El, TextStyle};

fn srgba(rgb: u32, a: f32) -> rune::Color {
    let ch = |shift: u32| rune::color::srgb_decode(((rgb >> shift) & 0xff) as f32 / 255.0);
    rune::Color { r: ch(16), g: ch(8), b: ch(0), a }
}

/// Card geometry: cover 44 + p-2 (8) vertical → 60 high. Width is upstream's
/// measured maximum — the text column caps at 200 (max-w-[200px]) plus cover
/// 44, gap 12, padding 8+20. The real width hugs the text, but bounds math
/// only needs the worst case.
pub const CARD_WIDTH_PX: f64 = 284.0;
pub const CARD_HEIGHT_PX: f64 = 60.0;
/// The default bottom clearance the card floats at — upstream reads the
/// bottom dock's live height; the port's capsule is 56 plus its margins.
pub const CARD_DEFAULT_BOTTOM_PX: f64 = 88.0;

/// The overlay element — positioned at the saved point or the bottom-left
/// default, above the visualizer and chrome, under the palette.
pub fn toast_overlay(s: &crate::state::AppState) -> Option<El> {
    let now = std::time::Instant::now();
    // The live frame or the exit snapshot while its tween runs.
    let mut dx = 0.0f32;
    let mut alpha = 1.0f32;
    let frame = if let Some(frame) = s.toast_frame.as_ref() {
        if let Some(started) = s.toast_enter_started {
            let age = now.duration_since(started).as_secs_f32();
            if age < TOAST_TWEEN_SECONDS {
                let (x, a) = tween_offsets(age, true);
                dx = x;
                alpha = a;
            }
        }
        frame
    } else {
        let (frame, started) = s.toast_exit.as_ref()?;
        let age = now.duration_since(*started).as_secs_f32();
        if age >= TOAST_TWEEN_SECONDS {
            return None;
        }
        let (x, a) = tween_offsets(age, false);
        dx = x;
        alpha = a;
        frame
    };
    let (vw, vh) = s.collection.viewport;
    if vw <= 0.0 || vh <= 0.0 {
        return None;
    }
    let viewport = CardViewport {
        width: vw as f64,
        height: vh as f64,
        card_width: CARD_WIDTH_PX,
        card_height: CARD_HEIGHT_PX,
    };
    // resolveCardPoint(positioning ? draft.current : saved) — while the
    // positioning session runs the card follows the draft, not the store.
    let position = if s.toast_positioning { s.toast_draft } else { s.settings.stage.track_pill_position };
    let (x, y) = resolve_card_point(position, viewport, CARD_DEFAULT_BOTTOM_PX);
    let x = x + f64::from(dx);

    // The cover: 44px circle, artwork clipped into it when decoded, the
    // note-glyph placeholder otherwise (upstream's brokenCoverUrl fallback).
    let mut cover = el()
        .key("toast_cover")
        .w(44.0)
        .h(44.0)
        .radius(22.0)
        .fill(srgba(0xffffff, 0.10))
        .center()
        .child(text("♪").font(TextStyle::new(18.0, 400.0)).color(srgba(0xffffff, 0.35)));
    if let Some(path) = &frame.track_path {
        if let Some(cache) = &s.images {
            let image = cache.file_scaled(path, 44.0, s.collection.scale.max(1.0));
            cover = el()
                .key("toast_cover")
                .w(44.0)
                .h(44.0)
                .radius(22.0)
                .pixels_fit(image.pixels(), rune::SurfaceFit::Fill);
        }
    }

    let (label, title, artist) = if frame.is_next_up {
        (
            s.i18n.t("ui.stageTrackPillNext"),
            frame.next_up_title.clone().unwrap_or_default(),
            frame.next_up_artist.clone(),
        )
    } else {
        (
            s.i18n.t("ui.stageTrackPillNow"),
            frame.title.clone(),
            frame.artist.clone(),
        )
    };

    let mut texts = col()
        .key("toast_texts")
        .gap(2.0)
        .child(text(label).font(TextStyle::new(9.0, 400.0)).color(srgba(0xffffff, 0.45)))
        .child(text(title).font(TextStyle::new(13.0, 700.0)).color(srgba(0xffffff, 0.92)));
    if let Some(artist) = artist {
        if !artist.is_empty() {
            texts = texts.child(text(artist).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.55)));
        }
    }

    let positioning_border = s.toast_positioning;
    let card = row()
        .key("now_playing_toast")
        .h(60.0)
        .items_center()
        .gap(12.0)
        .px(8.0)
        .radius(30.0)
        .fill(srgba(0x18181c, 0.72))
        // upstream positioning mode: outline 2px accent (white fallback,
        // same as the ring) — the drag-target affordance.
        .border(if positioning_border { 2.0 } else { 0.0 }, srgba(0xffffff, if positioning_border { 0.8 } else { 0.0 }))
        .child(cover)
        .child(texts)
        .press_scale(0.97)
        .on_press(|s: &mut crate::state::AppState, _tx: &mut rune::Tx| {
            // Positioning swallows activation — upstream's pointer handlers
            // capture the press before the click can fire.
            if s.toast_positioning {
                return;
            }
            // onActivate: upstream navigates home→player, lattice→locate,
            // player→open the song card panel. The panel surface does not
            // exist in the port — the navigation half is the portable truth.
            s.nav = crate::state::NavSurface::Player;
        });
    // upstream onPointerDown/Move/Up with setPointerCapture: the whole card
    // is the drag handle while positioning. rune's drag dx/dy is travel
    // since press — the draft resolution is absolute, so the new point is
    // the press-origin point plus travel, which rune hands the host as the
    // element origin plus drag delta: use the current resolved point at
    // Down as the origin.
    let card = if s.toast_positioning {
        card.on_drag(move |s: &mut crate::state::AppState, drag: &mut rune::Drag, _tx: &mut rune::Tx| {
            match drag.phase {
                rune::el::Phase::Down => {
                    // The card's resolved origin at the grab — the closure
                    // env carries this frame's resolved point, exactly
                    // upstream's drag.dx = clientX - left capture inverted.
                    s.toast_drag_origin = Some((x as f64, y as f64));
                }
                rune::el::Phase::Move => {
                    if let Some((ox, oy)) = s.toast_drag_origin {
                        s.update_toast_position(ox + drag.dx as f64, oy + drag.dy as f64);
                    }
                }
                rune::el::Phase::Up => {
                    s.toast_drag_origin = None;
                }
            }
        })
    } else {
        card
    };

    // The transition border canvas upstream is the card box plus a 22px
    // glow pad on every side, painted UNDER the card content (the card
    // background covers the stroke's inner half). The rune equivalent: the
    // effect slot wraps the card with 22px of padding, so the slot's own
    // size tracks the card's hugged width exactly — upstream measures the
    // card; the wrapper IS the measurement. The pin shifts by the pad so
    // the card keeps its resolved point, and since the padding is always
    // there the card never jumps when a blend starts.
    let border_wrap = el()
        .key("now_playing_toast_border")
        .effect(folia_visualizer_rune::toast_border_producer::MARK_TOAST_BORDER)
        .padding(22.0)
        .child(card);

    let pinned = el()
        .key("now_playing_toast_pin")
        .pin(Some(x as f32 - 22.0), Some(y as f32 - 22.0), None, None)
        .opacity(alpha)
        .child(border_wrap);

    if !s.toast_positioning {
        return Some(pinned);
    }

    // Positioning chrome — upstream: the card carries an accent outline
    // (2px) and the bar-positioning-style chip floats top-center with the
    // hint and reset/cancel/commit. Same unicode-glyph adaptation as the
    // bar positioner.
    let chip_button = |key: &'static str, glyph: &'static str, filled: bool, f: fn(&mut crate::state::AppState, &mut rune::Tx)| {
        el()
            .key(key)
            .w(28.0)
            .h(28.0)
            .radius(14.0)
            .fill(if filled { srgba(0xffffff, 0.9) } else { srgba(0xffffff, 0.0) })
            .center()
            .child(text(glyph).font(TextStyle::new(13.0, 400.0)).color(
                if filled { srgba(0x000000, 1.0) } else { srgba(0xffffff, 0.6) }))
            .on_press(f)
    };
    let chip = row()
        .key("toast_position_chip")
        .h(36.0)
        .radius(18.0)
        .fill(srgba(0x000000, 0.6))
        // Upstream bottom-bar chips / now-playing card: backdrop-blur-xl.
        .backdrop_blur(24.0)
        .border(1.0, srgba(0xffffff, 0.15))
        .padding(8.0)
        .gap(10.0)
        .items_center()
        .child(
            text(s.i18n.t("options.stageTrackPillPositioningHint"))
                .font(TextStyle::new(13.0, 400.0))
                .color(srgba(0xffffff, 0.85)),
        )
        .child(el().key("toast_position_divider").w(1.0).h(16.0).fill(srgba(0xffffff, 0.2)))
        .child(chip_button("toast_position_reset", "↺", false, |s: &mut crate::state::AppState, _tx: &mut rune::Tx| {
            s.reset_toast_positioning();
        }))
        .child(chip_button("toast_position_cancel", "✕", false, |s: &mut crate::state::AppState, _tx: &mut rune::Tx| {
            s.cancel_toast_positioning();
        }))
        .child(chip_button("toast_position_commit", "✓", true, |s: &mut crate::state::AppState, _tx: &mut rune::Tx| {
            s.commit_toast_positioning();
        }));

    Some(
        el()
            .key("now_playing_toast_positioning")
            .child(pinned)
            .child(
                col()
                    .key("toast_position_chip_row")
                    .pin(Some(0.0), Some(32.0), Some(0.0), None)
                    .items_center()
                    .child(chip),
            ),
    )
}
