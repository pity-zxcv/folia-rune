//! The player bottom-baseline geometry, ported from Electron
//! `src/utils/playerBottomBarLayout.ts`. Exact constants and clamping —
//! the capsule's resting height is user-adjustable upward, and every
//! bottom-anchored component (subtitle, side panels, song card) derives
//! its bottom from this one baseline.

/// `PLAYER_BOTTOM_BAR_BASE_OFFSET_PX`: the resting bottom offset (`bottom-8`),
/// also the lower bound — the user can only raise the capsule, never lower it.
pub const PLAYER_BOTTOM_BAR_BASE_OFFSET_PX: f64 = 32.0;

/// `HOVER_HITBOX_BOTTOM_BUFFER_PX` — the hit area extends this far below the
/// capsule at rest (FloatingPlayerControls.tsx l77).
pub const HOVER_HITBOX_BOTTOM_BUFFER_PX: f64 = 32.0;
/// The compact resting bottom inset (bottom-4).
pub const COMPACT_BASE_BOTTOM_PX: f64 = 16.0;

/// `hoverHitboxBufferPx` (l583-588): the patch shrinks as the user drags the
/// bar upward from its rest offset — raised capsules must not leave a dead
/// strip below them. Reads the saved (committed) offset upstream; same here.
pub fn hover_hitbox_buffer_px(compact: bool, saved_offset_px: f64) -> f64 {
    let base_bottom = if compact { COMPACT_BASE_BOTTOM_PX } else { PLAYER_BOTTOM_BAR_BASE_OFFSET_PX };
    (HOVER_HITBOX_BOTTOM_BUFFER_PX.min(base_bottom) - (saved_offset_px - PLAYER_BOTTOM_BAR_BASE_OFFSET_PX))
        .round()
        .max(0.0)
}


/// `PLAYER_BOTTOM_BAR_SUBTITLE_CLEARANCE_PX`: the clearance above the capsule
/// the subtitle layer keeps (the hardcoded 112 - 32 it replaces).
pub const PLAYER_BOTTOM_BAR_SUBTITLE_CLEARANCE_PX: f64 = 80.0;

/// `EXPANDED_CAPSULE_HEIGHT_PX`: title row + 48px play-button row + progress row + p-3.
pub const EXPANDED_CAPSULE_HEIGHT_PX: f64 = 132.0;

/// `resolvePlayerBottomBarMaxOffset`: the capsule's top may not cross mid-viewport;
/// collapses to the base when the viewport is short.
pub fn resolve_player_bottom_bar_max_offset(viewport_height_px: f64) -> f64 {
    if !viewport_height_px.is_finite() || viewport_height_px <= 0.0 {
        return PLAYER_BOTTOM_BAR_BASE_OFFSET_PX;
    }
    PLAYER_BOTTOM_BAR_BASE_OFFSET_PX.max((viewport_height_px * 0.5 - EXPANDED_CAPSULE_HEIGHT_PX).round())
}

/// `clampPlayerBottomBarOffset`: clamp into [base, max]; non-finite falls back to base.
pub fn clamp_player_bottom_bar_offset(offset_px: f64, viewport_height_px: f64) -> f64 {
    if !offset_px.is_finite() {
        return PLAYER_BOTTOM_BAR_BASE_OFFSET_PX;
    }
    let max = resolve_player_bottom_bar_max_offset(viewport_height_px);
    max.min(PLAYER_BOTTOM_BAR_BASE_OFFSET_PX.max(offset_px.round()))
}

/// `resolvePlayerBottomComponentBottomPx`: other bottom-anchored components keep
/// their own base and add only the user's delta above the baseline.
pub fn resolve_player_bottom_component_bottom_px(global_offset_px: f64, component_base_bottom_px: f64) -> f64 {
    component_base_bottom_px + global_offset_px - PLAYER_BOTTOM_BAR_BASE_OFFSET_PX
}

/// `resolvePlayerSubtitleBottomFromPresence`: the subtitle layer's bottom, with the
/// control bar's presence as a continuous 0..1 so dragging stays direct while
/// show/hide transitions spring separately. Desktop geometry is the default;
/// compact mode (progress-bar v3) is base 16 + clearance 72.
pub fn resolve_player_subtitle_bottom_from_presence(
    offset_px: f64,
    control_bar_presence: f64,
    base_bottom_px: f64,
    clearance_px: f64,
) -> f64 {
    // Exact upstream formula: the user offset delta AND the clearance are both
    // scaled by presence — the bar leaving lowers the subtitle to the baseline,
    // regardless of where the user raised the capsule to.
    base_bottom_px + control_bar_presence.clamp(0.0, 1.0) * ((offset_px - PLAYER_BOTTOM_BAR_BASE_OFFSET_PX) + clearance_px)
}

/// Compact mode geometry (progress-bar v3): below 944 enter, at 976 exit, first
/// judgment at 960 — the 32px hysteresis keeps the layout from flickering while
/// the window is dragged across the breakpoint.
pub const COMPACT_BOTTOM_LAYOUT_ENTER_BELOW_PX: f64 = 944.0;
pub const COMPACT_BOTTOM_LAYOUT_EXIT_AT_PX: f64 = 976.0;
pub const COMPACT_BOTTOM_LAYOUT_BREAKPOINT_PX: f64 = 960.0;
/// `COMPACT_CAPSULE_BASE_BOTTOM_PX`: lower than the desktop 32 — vertical space is tighter.
pub const COMPACT_CAPSULE_BASE_BOTTOM_PX: f64 = 16.0;
/// `COMPACT_CAPSULE_HEIGHT_PX`: the collapsed compact capsule.
pub const COMPACT_CAPSULE_HEIGHT_PX: f64 = 56.0;
/// `COMPACT_SUBTITLE_CLEARANCE_PX` = capsule height + 16 (= 72).
pub const COMPACT_SUBTITLE_CLEARANCE_PX: f64 = COMPACT_CAPSULE_HEIGHT_PX + 16.0;
/// `COMPACT_COMPANION_SIZE_PX`: the buttons hanging off the capsule's right end.
pub const COMPACT_COMPANION_SIZE_PX: f64 = 40.0;
/// `COMPACT_CAPSULE_RADIUS_PX` — collapsed pill and expanded card share one radius.
pub const COMPACT_CAPSULE_RADIUS_PX: f64 = 28.0;
/// The compact cover disc.
pub const COMPACT_COVER_SIZE_PX: f64 = 40.0;
/// Collapsed/expanded bottom row height (h-12) — invariant across the shape change,
/// with the 4px bottom padding putting the row center 28px from the capsule bottom.
pub const COMPACT_BOTTOM_ROW_HEIGHT_PX: f64 = 48.0;
/// The small play button in the compact capsule (h-10 w-10, icon 17 vs desktop 48/20).
pub const COMPACT_PLAY_BUTTON_PX: f64 = 40.0;

/// `resolveBottomLayout`: the bottom layout by viewport width with hysteresis —
/// between 944 and 975 the previous layout holds; the first judgment cuts at 960.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BottomLayout {
    Compact,
    Desktop,
}

pub fn resolve_bottom_layout(viewport_width_px: f64, prev: Option<BottomLayout>) -> BottomLayout {
    if !viewport_width_px.is_finite() || viewport_width_px <= 0.0 {
        return prev.unwrap_or(BottomLayout::Desktop);
    }
    match prev {
        None => {
            if viewport_width_px < COMPACT_BOTTOM_LAYOUT_BREAKPOINT_PX { BottomLayout::Compact } else { BottomLayout::Desktop }
        }
        Some(layout) => {
            if viewport_width_px < COMPACT_BOTTOM_LAYOUT_ENTER_BELOW_PX {
                BottomLayout::Compact
            } else if viewport_width_px >= COMPACT_BOTTOM_LAYOUT_EXIT_AT_PX {
                BottomLayout::Desktop
            } else {
                layout
            }
        }
    }
}

/// Animation timing constants from FloatingPlayerControls.tsx — behavior, not visuals.
pub mod timing {
    /// Compact collapsed-content redraw window, matching bottomDock.css's duration.
    pub const COMPACT_CLOSE_MS: u32 = 280;
    pub const HOVER_EXPAND_DELAY_MS: u32 = 20;
    pub const HOVER_COLLAPSE_DELAY_MS: u32 = 100;
    pub const COMPACT_HOVER_EXPAND_DELAY_MS: u32 = 70;
    pub const COMPACT_HOVER_COLLAPSE_DELAY_MS: u32 = 180;
    /// The hover hitbox extends this far below the capsule.
    pub const HOVER_HITBOX_BOTTOM_BUFFER_PX: f64 = 32.0;
    /// Touch quick-action row auto-hide.
    pub const TOUCH_REVEAL_MS: u32 = 4000;
    /// Movement beyond this is a seek drag, not a capsule tap.
    pub const TOUCH_TAP_SLOP_PX: f64 = 10.0;
    pub const CLICK_DRAG_SLOP_PX: f64 = 10.0;
    /// Suppression window for the synthesized click after a touch reveal.
    pub const TOUCH_STRAY_CLICK_MS: u32 = 400;
    /// Hover must persist this long before the quick-actions island floats out
    /// (`DWELL_MS` in CapsuleQuickActions.tsx).
    pub const QUICK_ACTION_DWELL_MS: u32 = 250;
}

/// The control layout spring: framer-motion stiffness 280, damping 24.
pub const CONTROL_LAYOUT_SPRING_STIFFNESS: f64 = 280.0;
pub const CONTROL_LAYOUT_SPRING_DAMPING: f64 = 24.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_offset_matches_upstream_formula() {
        // 800px viewport: max(32, round(400 - 132)) = 268.
        assert_eq!(resolve_player_bottom_bar_max_offset(800.0), 268.0);
        // Short viewport collapses to the base: max(32, round(150 - 132)) = 32.
        assert_eq!(resolve_player_bottom_bar_max_offset(300.0), 32.0);
        // Non-finite and non-positive fall back to base.
        assert_eq!(resolve_player_bottom_bar_max_offset(f64::NAN), 32.0);
        assert_eq!(resolve_player_bottom_bar_max_offset(0.0), 32.0);
    }

    #[test]
    fn clamp_bounds_and_fallback() {
        assert_eq!(clamp_player_bottom_bar_offset(10.0, 800.0), 32.0); // never below base
        assert_eq!(clamp_player_bottom_bar_offset(500.0, 800.0), 268.0); // never above max
        assert_eq!(clamp_player_bottom_bar_offset(100.0, 800.0), 100.0);
        assert_eq!(clamp_player_bottom_bar_offset(f64::INFINITY, 800.0), 32.0); // non-finite → base
    }

    #[test]
    fn component_bottom_adds_only_user_delta() {
        // At the default baseline the component keeps its own base exactly.
        assert_eq!(resolve_player_bottom_component_bottom_px(32.0, 112.0), 112.0);
        // Raised by 20: the component rises by exactly 20.
        assert_eq!(resolve_player_bottom_component_bottom_px(52.0, 112.0), 132.0);
    }

    #[test]
    fn bottom_layout_hysteresis() {
        assert_eq!(resolve_bottom_layout(500.0, None), BottomLayout::Compact);
        assert_eq!(resolve_bottom_layout(1200.0, None), BottomLayout::Desktop);
        // Inside the hysteresis band the previous layout holds.
        assert_eq!(resolve_bottom_layout(960.0, Some(BottomLayout::Compact)), BottomLayout::Compact);
        assert_eq!(resolve_bottom_layout(960.0, Some(BottomLayout::Desktop)), BottomLayout::Desktop);
        // Outside it the width decides.
        assert_eq!(resolve_bottom_layout(943.0, Some(BottomLayout::Desktop)), BottomLayout::Compact);
        assert_eq!(resolve_bottom_layout(976.0, Some(BottomLayout::Compact)), BottomLayout::Desktop);
        // Non-finite keeps the previous, defaulting to desktop.
        assert_eq!(resolve_bottom_layout(f64::NAN, Some(BottomLayout::Compact)), BottomLayout::Compact);
        assert_eq!(resolve_bottom_layout(f64::NAN, None), BottomLayout::Desktop);
    }

    #[test]
    fn subtitle_presence_interpolates_clearance() {
        // Bar fully present: base + delta + full clearance.
        assert_eq!(resolve_player_subtitle_bottom_from_presence(32.0, 1.0, 32.0, 80.0), 112.0);
        // Bar absent: no clearance.
        assert_eq!(resolve_player_subtitle_bottom_from_presence(32.0, 0.0, 32.0, 80.0), 32.0);
        // Half-way transition.
        assert_eq!(resolve_player_subtitle_bottom_from_presence(32.0, 0.5, 32.0, 80.0), 72.0);
        // Raised capsule, half presence: BOTH the delta and the clearance halve —
        // 32 + 0.5 * (20 + 80) = 82, not 92.
        assert_eq!(resolve_player_subtitle_bottom_from_presence(52.0, 0.5, 32.0, 80.0), 82.0);
        // Raised capsule, bar absent: the subtitle sits at the baseline.
        assert_eq!(resolve_player_subtitle_bottom_from_presence(52.0, 0.0, 32.0, 80.0), 32.0);
    }
}

// ---------------------------------------------------------------------------
// Progress fill stepping, ported from Electron `progressFillStep.ts`: the fill
// repaints only when its edge visibly moves — snapped to quarter device pixels,
// because the capsule sits on a backdrop blur and every repaint is expensive.
// ---------------------------------------------------------------------------

/// `PROGRESS_FILL_STEPS_PER_DEVICE_PIXEL`: quarter-pixel steps — below what the
/// anti-aliased edge's coverage steps read on screen.
pub const PROGRESS_FILL_STEPS_PER_DEVICE_PIXEL: f64 = 4.0;

/// `getProgressFillStep`: which drawable step a progress fraction falls on, for a
/// track `device_width` device pixels wide. None when the width is unknown —
/// the caller then paints every value as before.
pub fn get_progress_fill_step(progress: f64, device_width: f64) -> Option<u64> {
    if !(device_width > 0.0) {
        return None;
    }
    let clamped = progress.clamp(0.0, 1.0);
    Some((clamped * device_width * PROGRESS_FILL_STEPS_PER_DEVICE_PIXEL).round() as u64)
}

/// `getProgressFillStepFraction`: the fraction a step stands for, so every frame
/// on the same step paints the same edge.
pub fn get_progress_fill_step_fraction(step: u64, device_width: f64) -> f64 {
    (step as f64 / (device_width * PROGRESS_FILL_STEPS_PER_DEVICE_PIXEL)).min(1.0)
}

/// `formatTime` in ProgressBar.tsx: `mm:ss`, zero-padded; NaN reads as 00:00.
pub fn format_time(time: f64) -> String {
    if time.is_nan() {
        return "00:00".to_string();
    }
    let minutes = (time / 60.0).floor() as u64;
    let seconds = (time % 60.0).floor() as u64;
    format!("{minutes:02}:{seconds:02}")
}

/// The seek/tap disambiguation outcome, from the FloatingPlayerControls slop rules:
/// movement beyond the slop is a drag (usually a seek), not a capsule tap.
pub fn is_click_not_drag(movement_px: f64) -> bool {
    movement_px.abs() <= timing::CLICK_DRAG_SLOP_PX
}

#[cfg(test)]
mod fill_step_tests {
    use super::*;

    #[test]
    fn fill_step_snaps_to_quarter_device_pixels() {
        // A 400px-wide track: steps are 0.25px each, 1600 steps over the full length.
        assert_eq!(get_progress_fill_step(0.0, 400.0), Some(0));
        assert_eq!(get_progress_fill_step(1.0, 400.0), Some(1600));
        // Half-way is step 800; a quarter of the way is step 400.
        assert_eq!(get_progress_fill_step(0.5, 400.0), Some(800));
        // Unknown width paints every value.
        assert_eq!(get_progress_fill_step(0.5, 0.0), None);
        // Out-of-range input clamps first.
        assert_eq!(get_progress_fill_step(1.5, 400.0), Some(1600));
        assert_eq!(get_progress_fill_step(-0.5, 400.0), Some(0));
    }

    #[test]
    fn step_fraction_is_stable_within_a_step() {
        // Step 800 of 1600 stands for exactly 0.5 — every frame on that step paints it.
        assert_eq!(get_progress_fill_step_fraction(800, 400.0), 0.5);
        // The last step clamps at 1.
        assert_eq!(get_progress_fill_step_fraction(9999, 400.0), 1.0);
    }

    #[test]
    fn format_time_matches_upstream() {
        assert_eq!(format_time(0.0), "00:00");
        assert_eq!(format_time(61.0), "01:01");
        assert_eq!(format_time(3599.9), "59:59");
        assert_eq!(format_time(f64::NAN), "00:00");
    }
}

// ---------------------------------------------------------------------------
// Chorus marker, ported from Electron `progressChorusMarker.ts`: the tick marks
// only a chorus the lyric data itself marked (platform chorus ranges, TTML
// songPart) — never one guessed from repeated lines.
// ---------------------------------------------------------------------------

/// `EDGE_MARGIN`: a tick this close to either end says nothing the ends do not say.
pub const CHORUS_EDGE_MARGIN: f64 = 0.01;

/// `getChorusMarkerFraction`: the chorus start as a fraction of the bar, or None for
/// no tick. Lyric time runs `offset_ms` behind the audio (lyric = audio - offset),
/// so the audio position of a lyric time adds the offset back.
pub fn get_chorus_marker_fraction(chorus_start_sec: Option<f64>, offset_ms: f64, duration_sec: f64) -> Option<f64> {
    let start = chorus_start_sec?;
    if !(duration_sec > 0.0) {
        return None;
    }
    let fraction = (start + offset_ms / 1000.0) / duration_sec;
    if !fraction.is_finite() || fraction <= CHORUS_EDGE_MARGIN || fraction >= 1.0 - CHORUS_EDGE_MARGIN {
        return None;
    }
    Some(fraction)
}

// ---------------------------------------------------------------------------
// Capsule glass, from Electron `capsuleGlass.ts`: the shared glass surface of the
// things floating over the lyrics around the capsule. Shape is each component's;
// this is the surface only.
// ---------------------------------------------------------------------------

/// `capsuleGlassClass`: backdrop-blur-xl with white/60 by day, black/40 at night.
pub const CAPSULE_GLASS_DAY: (u8, u8, u8, f64) = (255, 255, 255, 0.6);
pub const CAPSULE_GLASS_NIGHT: (u8, u8, u8, f64) = (0, 0, 0, 0.4);

/// `capsuleGlassStyle` shadow: `0 25px 50px -12px rgba(0,0,0,0.25)` plus a 1px ring
/// in the panel edge colour, drawn in the shadow so it takes no layout.
pub const CAPSULE_GLASS_SHADOW: (f64, f64, f64, f64) = (0.0, 25.0, 50.0, -12.0);
pub const CAPSULE_GLASS_SHADOW_ALPHA: f64 = 0.25;

#[cfg(test)]
mod chorus_tests {
    use super::*;

    #[test]
    fn chorus_fraction_offsets_and_margins() {
        // Chorus at lyric-time 60s in a 240s song, lyrics running 500ms behind:
        // audio position is 60.5 → fraction 0.252.
        let f = get_chorus_marker_fraction(Some(60.0), 500.0, 240.0).expect("tick");
        assert!((f - 60.5 / 240.0).abs() < 1e-12);
        // No chorus, no tick.
        assert_eq!(get_chorus_marker_fraction(None, 0.0, 240.0), None);
        // No duration, no tick.
        assert_eq!(get_chorus_marker_fraction(Some(60.0), 0.0, 0.0), None);
        // Within 1% of either end, no tick.
        assert_eq!(get_chorus_marker_fraction(Some(1.0), 0.0, 240.0), None);
        assert_eq!(get_chorus_marker_fraction(Some(239.0), 0.0, 240.0), None);
    }
}

// --- Positioning mode: `usePlayerBottomBarLayoutStore` + the drag handlers in
// FloatingPlayerControls.tsx (l480-512). The machine is the discrete state;
// the live offset during a drag is the host's pointer-move-frequency value.

/// The positioning mode's discrete state — upstream's zustand store slice.
/// `start_offset` is the rollback point for cancel (`positioningStartOffset`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarPositioning {
    pub start_offset: f64,
}

impl BarPositioning {
    /// `startPositioning`: entering records the live offset as the rollback point.
    pub fn begin(current_offset: f64) -> Self {
        Self { start_offset: current_offset }
    }

    /// The drag's offset for one pointer position, exact port of
    /// `handlePositionDragMove`: the pointer moving up (clientY shrinking) raises
    /// the offset, so it's `origin.offset + (origin.pointerY - clientY)`, clamped
    /// live against the viewport (l495-500).
    pub fn drag_offset(origin_offset: f64, origin_pointer_y: f64, pointer_y: f64, viewport_height: f64) -> f64 {
        clamp_player_bottom_bar_offset(origin_offset + (origin_pointer_y - pointer_y), viewport_height)
    }

    /// `commitPositioning`: the persisted value is the live offset re-clamped
    /// (the viewport may have changed mid-drag); the rollback point moves with it.
    pub fn commit(self, live_offset: f64, viewport_height: f64) -> f64 {
        clamp_player_bottom_bar_offset(live_offset, viewport_height)
    }

    /// `cancelPositioning`: the live offset snaps back to the rollback point.
    pub fn cancel(self) -> f64 {
        self.start_offset
    }
}

#[cfg(test)]
mod positioning_tests {
    use super::*;

    #[test]
    fn drag_up_raises_the_offset() {
        // Pointer starts at y=500 with offset 32, moves to y=400 (100px up).
        assert_eq!(BarPositioning::drag_offset(32.0, 500.0, 400.0, 900.0), 132.0);
    }

    #[test]
    fn drag_never_goes_below_base() {
        assert_eq!(BarPositioning::drag_offset(32.0, 500.0, 900.0, 900.0), 32.0);
    }

    #[test]
    fn drag_clamps_at_the_half_viewport_cap() {
        // 900/2 - 132 = 318 max.
        assert_eq!(BarPositioning::drag_offset(32.0, 500.0, -1000.0, 900.0), 318.0);
    }

    #[test]
    fn cancel_restores_the_start_offset() {
        let p = BarPositioning::begin(120.0);
        assert_eq!(p.cancel(), 120.0);
    }

    #[test]
    fn commit_reclamps_against_the_current_viewport() {
        let p = BarPositioning::begin(32.0);
        // Live 300 was valid at 900px tall; the window shrank to 700 (max 218).
        assert_eq!(p.commit(300.0, 700.0), 218.0);
    }
}

// --- The chorus-start tick (progressChorusMarker.ts): where the progress bar
// marks the chorus. Source-marked choruses only — a chorus guessed from repeated
// lines never earns the tick (upstream reads `chorusOrigin === 'source'`).

/// `EDGE_MARGIN` — a tick this close to either end says nothing the ends don't.
pub const CHORUS_TICK_EDGE_MARGIN: f64 = 0.01;

/// `getChorusMarkerFraction`: lyric time runs `offset_ms` behind the audio
/// (lyric = audio - offset), so the audio position of a lyric time adds the
/// offset back. Null without a chorus, without a positive duration, or inside
/// either edge margin.
pub fn chorus_marker_fraction(chorus_start_sec: Option<f64>, offset_ms: f64, duration_sec: f64) -> Option<f64> {
    let start = chorus_start_sec?;
    if !(duration_sec > 0.0) {
        return None;
    }
    let fraction = (start + offset_ms / 1000.0) / duration_sec;
    if !fraction.is_finite() || fraction <= CHORUS_TICK_EDGE_MARGIN || fraction >= 1.0 - CHORUS_TICK_EDGE_MARGIN {
        return None;
    }
    Some(fraction)
}

/// The line shape `findSourceChorusStart` reads: a source-marked chorus line
/// plus the time range the source gave, where kept. `chorus_origin_source`
/// is upstream's `chorusOrigin === 'source'` — text-guessed choruses are false.
pub struct ChorusLine {
    pub start_time: f64,
    pub end_time: f64,
    pub chorus_origin_source: bool,
}

/// `findSourceChorusStart`: the first source-marked line's start — or the
/// later, truer range start when the lyrics kept a source range overlapping
/// the line (`Math.max(line.startTime, range.startTime)`). Ranges are
/// (startTime, endTime) pairs in lyric-clock seconds.
pub fn find_source_chorus_start(lines: &[ChorusLine], source_ranges: &[(f64, f64)]) -> Option<f64> {
    let line = lines.iter().find(|l| l.chorus_origin_source && l.start_time.is_finite())?;
    let range = source_ranges
        .iter()
        .find(|(rs, re)| line.start_time < *re && line.end_time > *rs);
    match range {
        Some((rs, _)) if rs.is_finite() => Some(line.start_time.max(*rs)),
        _ => Some(line.start_time),
    }
}

#[cfg(test)]
mod chorus_tick_tests {
    use super::*;

    #[test]
    fn fraction_adds_the_offset_back() {
        // Lyric time 60s, offset 500ms, duration 200s → (60 + 0.5) / 200.
        let f = chorus_marker_fraction(Some(60.0), 500.0, 200.0).unwrap();
        assert!((f - 0.3025).abs() < 1e-9);
    }

    #[test]
    fn edge_margins_drop_the_tick() {
        assert_eq!(chorus_marker_fraction(Some(0.5), 0.0, 200.0), None); // 0.0025 < 0.01
        assert_eq!(chorus_marker_fraction(Some(198.5), 0.0, 200.0), None); // 0.9925 > 0.99
        assert!(chorus_marker_fraction(Some(2.5), 0.0, 200.0).is_some());
    }

    #[test]
    fn no_chorus_or_no_duration_is_null() {
        assert_eq!(chorus_marker_fraction(None, 0.0, 200.0), None);
        assert_eq!(chorus_marker_fraction(Some(60.0), 0.0, 0.0), None);
        assert_eq!(chorus_marker_fraction(Some(60.0), 0.0, -3.0), None);
    }

    #[test]
    fn source_start_prefers_the_overlapping_range_start_when_later() {
        let lines = [
            ChorusLine { start_time: 10.0, end_time: 14.0, chorus_origin_source: false },
            ChorusLine { start_time: 58.0, end_time: 66.0, chorus_origin_source: true },
        ];
        // No ranges: the line's own start.
        assert_eq!(find_source_chorus_start(&lines, &[]), Some(58.0));
        // A range overlapping the line with a later start wins.
        assert_eq!(find_source_chorus_start(&lines, &[(60.0, 90.0)]), Some(60.0));
        // A range starting earlier keeps the line start (max).
        assert_eq!(find_source_chorus_start(&lines, &[(50.0, 90.0)]), Some(58.0));
        // A range not overlapping is ignored.
        assert_eq!(find_source_chorus_start(&lines, &[(100.0, 120.0)]), Some(58.0));
    }

    #[test]
    fn text_guessed_choruses_never_mark() {
        let lines = [ChorusLine { start_time: 58.0, end_time: 66.0, chorus_origin_source: false }];
        assert_eq!(find_source_chorus_start(&lines, &[]), None);
    }

    #[test]
    fn hitbox_buffer_shrinks_as_bar_rises() {
        assert_eq!(hover_hitbox_buffer_px(false, 32.0), 32.0);
        assert_eq!(hover_hitbox_buffer_px(false, 48.0), 16.0);
        assert_eq!(hover_hitbox_buffer_px(false, 64.0), 0.0);
        assert_eq!(hover_hitbox_buffer_px(true, 32.0), 16.0, "compact rest is bottom-4 = 16");
        assert_eq!(hover_hitbox_buffer_px(true, 200.0), 0.0);
    }
}
