//! The capsule's host wiring: `CapsuleHost` over `AppState`, connecting the
//! pure widget (`folia-ui-rune::capsule`) to playback state, the expansion
//! machine and the bottom-baseline geometry.
//!
//! Skeleton scope notes:
//!
//! - The playback surface is the mock-driven `PlaybackView`: toggle/seek write
//!   its status directly. Stage 6's real-engine adapter rewires the same two
//!   methods; the widget never knows.
//! - `capsule_tap` is a no-op until the command palette lands (upstream opens
//!   it from the capsule body).
//! - The primary color is white until cover-palette wiring lands — upstream's
//!   fallback when no artwork colors resolve, so the skeleton is exact for
//!   the no-cover case.

use std::time::Duration;

use folia_player::PlayerState;
use folia_ui_rune::capsule::{CapsuleHost, CapsuleExpansionMachine};
use folia_ui_rune::playerbar::{self, BottomLayout};
use rune::{Color, Tx};

use crate::state::AppState;

impl AppState {
    pub fn capsule_now_ms(&self) -> u64 {
        self.capsule_epoch.elapsed().as_millis() as u64
    }

    /// Step the chrome auto-hide machine and read visibility — the wake-fired frame
    /// must observe the flip in the same pass (same pattern as capsule_step_now).
    pub fn chrome_hidden_now(&self) -> bool {
        let now = self.capsule_now_ms();
        let mut machine = self.chrome_hide.borrow_mut();
        machine.step(now);
        machine.hidden()
    }

    /// Step the expansion machine against the wall clock. Interior mutability:
    /// the view builder reads state immutably, and the frame that a scheduled
    /// wake produces must observe the fired timer in the same pass.
    pub fn capsule_step_now(&self) {
        let now = self.capsule_now_ms();
        self.capsule.borrow_mut().step(now);
    }

    /// Schedule a wake for the machine's next pending deadline, if any — the
    /// hover timers must fire even while playback is paused (no per-frame
    /// redraw otherwise).
    fn capsule_schedule_wake(machine: &CapsuleExpansionMachine, now: u64, tx: &mut Tx) {
        if let Some(deadline) = machine.next_deadline() {
            tx.wake_after(Duration::from_millis(deadline.saturating_sub(now)));
        }
    }
}

/// Downscale cover pixels to the 50×50 probe grid. Upstream uses the canvas
/// high-quality filter — browser-specific; the port area-averages, the honest
/// approximation at this single step (everything after the pixels is exact).
pub fn downscale_probe(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    const OUT: usize = 50;
    let mut out = vec![0u8; OUT * OUT * 4];
    if width == 0 || height == 0 {
        return out;
    }
    for oy in 0..OUT {
        for ox in 0..OUT {
            let x0 = ox * width as usize / OUT;
            let x1 = ((ox + 1) * width as usize / OUT).max(x0 + 1).min(width as usize);
            let y0 = oy * height as usize / OUT;
            let y1 = ((oy + 1) * height as usize / OUT).max(y0 + 1).min(height as usize);
            let (mut r, mut g, mut b, mut a, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * width as usize + x) * 4;
                    if i + 3 < rgba.len() {
                        r += rgba[i] as u64;
                        g += rgba[i + 1] as u64;
                        b += rgba[i + 2] as u64;
                        a += rgba[i + 3] as u64;
                        n += 1;
                    }
                }
            }
            if n > 0 {
                let o = (oy * OUT + ox) * 4;
                out[o] = (r / n) as u8;
                out[o + 1] = (g / n) as u8;
                out[o + 2] = (b / n) as u8;
                out[o + 3] = (a / n) as u8;
            }
        }
    }
    out
}

/// The active track's cover-derived theme, generating once per song and
/// caching — upstream's `dual_theme_<songKey>` flow. Randomness is drawn per
/// generation exactly as upstream's Math.random; the cache is what makes a
/// song's theme stable, here keyed by track id.
/// The track's extracted cover swatches, extracted once per track and cached.
/// Empty without artwork — the theme engine and the background color resolver
/// both read that as the upstream no-cover fallback.
pub fn cover_swatches(s: &AppState, key: u64) -> Vec<String> {
    if let Some(colors) = s.cover_colors_cache.borrow().get(&key) {
        return colors.clone();
    }
    let colors: Vec<String> = match s.playback.portrait() {
        Some(p) => {
            let probe = downscale_probe(p.width, p.height, &p.rgba);
            folia_ui_rune::covercolors::extract_theme_colors_from_pixels(&probe, 5)
        }
        None => Vec::new(),
    };
    s.cover_colors_cache.borrow_mut().insert(key, colors.clone());
    colors
}

/// The representative (population-weighted median-cut) swatches upstream's
/// backgrounds consume — `extractRepresentativeColors(coverUrl, 6)`.
pub fn representative_swatches(s: &AppState, key: u64) -> Vec<String> {
    if let Some(colors) = s.representative_colors_cache.borrow().get(&key) {
        return colors.clone();
    }
    let colors: Vec<String> = match s.playback.portrait() {
        Some(p) => {
            let probe = downscale_probe(p.width, p.height, &p.rgba);
            folia_ui_rune::covercolors::extract_representative_colors_from_pixels(&probe, 6)
        }
        None => Vec::new(),
    };
    s.representative_colors_cache.borrow_mut().insert(key, colors.clone());
    colors
}

/// The song-theme resolution step (upstream useThemeController's song-change
/// effect): with auto-switch on, a track change restores the song's cached
/// theme; a miss either generates one (auto-generate, cover-derived offline —
/// the AI provider is the online-service remainder) or preserves the current
/// one (`preserveCurrentOnMiss` — themes are stateful across songs, they do
/// NOT regenerate per track).
pub fn step_song_theme(s: &AppState) {
    let Some(track) = s.playback.current() else { return };
    let key = track.id;
    if s.theme_resolved_key.borrow().is_some_and(|done| done == key) {
        return;
    }
    *s.theme_resolved_key.borrow_mut() = Some(key);
    if !s.song_theme.auto_switch || s.song_theme.prefer_custom {
        return;
    }
    let cache_key = key as u64;
    if let Some(cached) = s.theme_cache.borrow().get(&cache_key) {
        *s.theme_applied_ai.borrow_mut() = Some(cached.clone());
        return;
    }
    if !s.song_theme.auto_generate {
        return;
    }
    let generated = generate_cover_theme(s, cache_key);
    s.theme_cache.borrow_mut().insert(cache_key, generated.clone());
    *s.theme_applied_ai.borrow_mut() = Some(generated);
}

/// Cover-derived generation (upstream applyCoverDerivedTheme — the no-AI
/// path and the 'cover' generation source): extract the cover palette and
/// run buildBuiltinDualTheme with fresh entropy.
pub fn generate_cover_theme(s: &AppState, key: u64) -> folia_ui_rune::theme::DualTheme {
    let colors = cover_swatches(s, key);
    // entropy: nanos XOR the track id — upstream uses Math.random, any
    // per-generation entropy matches semantics.
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as u64).unwrap_or(0);
    let mut seed = nanos ^ key.wrapping_mul(0x9E3779B97F4A7C15);
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % 1_000_000_000) as f64 / 1_000_000_000.0
    };
    folia_ui_rune::theme::generate_builtin_dual_theme(&colors, &mut random)
}

/// The manual "generate a theme for this song" action (upstream generateAITheme
/// with the cover source — the wall tools theme cell).
pub fn generate_theme_for_current(s: &AppState) {
    let Some(track) = s.playback.current() else { return };
    let key = track.id as u64;
    let generated = generate_cover_theme(s, key);
    s.theme_cache.borrow_mut().insert(key, generated.clone());
    *s.theme_applied_ai.borrow_mut() = Some(generated);
}

fn stored_mode_theme(theme: &folia_store::StoredTheme) -> folia_ui_rune::theme::ModeTheme {
    let hex = |rgb: folia_core::Rgb| format!("#{:02x}{:02x}{:02x}", rgb.r, rgb.g, rgb.b);
    folia_ui_rune::theme::ModeTheme {
        background_color: hex(theme.background),
        primary_color: hex(theme.primary),
        accent_color: hex(theme.accent),
        secondary_color: hex(theme.secondary),
        word_colors: theme.word_colors.clone(),
        lyrics_icons: theme.lyrics_icons.clone(),
        description: theme.description.clone().unwrap_or_default(),
    }
}

pub(crate) fn stored_dual_theme(theme: &folia_store::DualTheme) -> folia_ui_rune::theme::DualTheme {
    folia_ui_rune::theme::DualTheme {
        light: stored_mode_theme(&theme.light),
        dark: stored_mode_theme(&theme.dark),
    }
}

/// The display theme resolution — upstream useThemeController's theme memo:
/// custom preference wins outright; the default source is the built-in preset
/// and never cover-derived; the ai source takes the applied per-song theme,
/// falling back to the FALLBACK_AI preset while none has ever applied.
pub fn current_theme(s: &AppState) -> Option<folia_ui_rune::theme::DualTheme> {
    s.playback.current()?;
    step_song_theme(s);
    let custom = s.settings.theme.custom_dual_theme.as_ref().map(stored_dual_theme);
    // Custom preference (custom_theme_preferred) ends the song-theme machine
    // entirely — upstream disables auto-switch/auto-generate under it.
    if s.song_theme.prefer_custom {
        if let Some(custom) = custom {
            return Some(custom);
        }
    }
    if let Some(override_) = s.mod_theme_override.as_ref() {
        return Some(stored_dual_theme(&override_.theme));
    }
    match s.settings.theme.source {
        folia_store::ThemeSource::Custom => Some(custom.unwrap_or_else(folia_ui_rune::theme::base_dual_theme)),
        folia_store::ThemeSource::Default => Some(folia_ui_rune::theme::base_dual_theme()),
        folia_store::ThemeSource::Ai => Some(
            s.theme_applied_ai
                .borrow()
                .clone()
                .unwrap_or_else(folia_ui_rune::theme::fallback_ai_dual_theme),
        ),
    }
}

/// The theme primary color as a rune linear color — the capsule text/icons.
pub fn current_theme_primary(s: &AppState) -> Option<Color> {
    let theme = current_theme(s)?;
    let side = if s.config.daylight { &theme.light } else { &theme.dark };
    let rgb = folia_ui_rune::thememath::parse_theme_color(&side.primary_color)?;
    let decode = |v: f64| rune::color::srgb_decode((v / 255.0) as f32);
    Some(Color { r: decode(rgb.r), g: decode(rgb.g), b: decode(rgb.b), a: 1.0 })
}

pub fn current_theme_accent(s: &AppState) -> Option<Color> {
    let theme = current_theme(s)?;
    let side = if s.config.daylight { &theme.light } else { &theme.dark };
    let rgb = folia_ui_rune::thememath::parse_theme_color(&side.accent_color)?;
    let decode = |v: f64| rune::color::srgb_decode((v / 255.0) as f32);
    Some(Color { r: decode(rgb.r), g: decode(rgb.g), b: decode(rgb.b), a: 1.0 })
}

pub fn current_theme_background(s: &AppState) -> Option<Color> {
    let theme = current_theme(s)?;
    let side = if s.config.daylight { &theme.light } else { &theme.dark };
    let rgb = folia_ui_rune::thememath::parse_theme_color(&side.background_color)?;
    let decode = |v: f64| rune::color::srgb_decode((v / 255.0) as f32);
    Some(Color { r: decode(rgb.r), g: decode(rgb.g), b: decode(rgb.b), a: 1.0 })
}

fn hifi_json_translate(s: &AppState, key: &str, args: serde_json::Value) -> String {
    let mut text = s.i18n.lookup(key).unwrap_or(key).to_owned();
    if let Some(object) = args.as_object() {
        for (name, value) in object {
            let replacement = match value {
                serde_json::Value::String(value) => value.clone(),
                serde_json::Value::Number(value) => value.to_string(),
                serde_json::Value::Bool(value) => value.to_string(),
                _ => String::new(),
            };
            text = text.replace(&format!("{{{{{name}}}}}"), &replacement);
        }
    }
    text
}

impl CapsuleHost for AppState {
    fn capsule_now_ms(&self) -> u64 {
        AppState::capsule_now_ms(self)
    }

    fn capsule_step(&mut self) {
        // Sync the user's sidecar format preference into playback (upstream
        // localLyricFormatOrder) so track changes resolve lyrics in the
        // configured order.
        let order: Vec<&'static str> = self.settings.lyrics.local_format_order.iter().map(|format| format.extension()).collect();
        if self.playback.lyric_format_order != order {
            self.playback.lyric_format_order = order;
        }
        if self.playback.lyric_filter_rules_json != self.settings.lyrics.filter_rules_json {
            self.playback.lyric_filter_rules_json = self.settings.lyrics.filter_rules_json.clone();
        }
        if self.playback.lyric_staff_policy != self.settings.lyrics.staff_policy {
            self.playback.lyric_staff_policy = self.settings.lyrics.staff_policy.clone();
        }
        if self.playback.lyric_staff_absorb_mode != self.settings.lyrics.staff_absorb_mode {
            self.playback.lyric_staff_absorb_mode = self.settings.lyrics.staff_absorb_mode.clone();
        }
        if (self.playback.lyric_staff_min_dwell_seconds - self.settings.lyrics.staff_min_dwell_seconds).abs() > f64::EPSILON {
            self.playback.lyric_staff_min_dwell_seconds = self.settings.lyrics.staff_min_dwell_seconds;
        }
        let now = AppState::capsule_now_ms(self);
        self.capsule.borrow_mut().step(now);
        // Drive the compact phase machine off the dock-capsule state: rest /
        // expanded / quick from expansion + quick-action visibility, matching
        // upstream's dockCapsuleState input.
        let compact = self.bottom_layout == BottomLayout::Compact;
        let state = if !compact {
            folia_ui_rune::capsule::DockCapsuleState::None
        } else {
            let expanded = self.capsule.borrow().expanded();
            if !expanded {
                folia_ui_rune::capsule::DockCapsuleState::Rest
            } else if CapsuleHost::capsule_quick_actions_visible(self) {
                folia_ui_rune::capsule::DockCapsuleState::Quick
            } else {
                folia_ui_rune::capsule::DockCapsuleState::Expanded
            }
        };
        self.compact_phase.transition(state, compact);
        // Real wall-clock dt — upstream's close timer is a wall-clock
        // setTimeout, not a frame count.
        let dt = self.compact_phase_last_ms.map(|last| now.saturating_sub(last)).unwrap_or(0);
        self.compact_phase_last_ms = Some(now);
        self.compact_phase.step(dt);
    }

    fn capsule_expanded(&self) -> bool {
        // Stepping here is what makes the deadline wake visible: the frame the
        // wake triggers re-reads expansion state after firing due timers.
        self.capsule_step_now();
        let expanded = self.capsule.borrow().expanded();
        // renderCompactExpanded: collapsing compact capsules keep painting the
        // expanded content through the close animation.
        if self.bottom_layout == BottomLayout::Compact {
            self.compact_phase.render_expanded(expanded)
        } else {
            expanded
        }
    }

    fn capsule_compact(&self) -> bool {
        self.bottom_layout == BottomLayout::Compact
    }

    fn capsule_chorus_fraction(&self) -> Option<f64> {
        if !self.settings.player.chorus_marker {
            return None;
        }
        let lyrics = self.playback.lyrics();
        let duration = self.playback.status().duration;
        if duration <= 0.0 {
            return None;
        }
        // Every is_chorus line in ingested lyrics is source-origin (songPart or
        // platform ranges): the text-guessing pass is not chained into parse,
        // so no origin tracking is needed yet — documented where the model
        // differs from upstream's chorusOrigin.
        let lines: Vec<folia_ui_rune::playerbar::ChorusLine> = lyrics
            .lines
            .iter()
            .map(|line| folia_ui_rune::playerbar::ChorusLine {
                start_time: line.start,
                end_time: line.end,
                chorus_origin_source: line.is_chorus,
            })
            .collect();
        let ranges: Vec<(f64, f64)> = folia_lyrics::chorus_ranges_of(lyrics).iter().map(|r| (r.start, r.end)).collect();
        let offset_ms = self.playback.lyric_offset * 1000.0;
        let start = folia_ui_rune::playerbar::find_source_chorus_start(&lines, &ranges);
        folia_ui_rune::playerbar::chorus_marker_fraction(start, offset_ms, duration)
    }

    fn capsule_hifi_badge(&self) -> Option<folia_ui_rune::capsule::CapsuleHifiBadge> {
        if !self.hifi_route_current() {
            return None;
        }
        let host = self.hifi.as_ref()?;
        let signal = host.signal_path();
        let path = serde_json::to_value(&signal).ok()?;
        let tr = |key: &str, args: serde_json::Value| hifi_json_translate(self, key, args);
        let formatted = folia_omni::format_hifi_badge(&path, &tr, false);
        let verdict = path.get("verdict").and_then(serde_json::Value::as_str).unwrap_or("unknown");
        let icon = if folia_omni::is_value_preserving_path(&path) || verdict == "rate-passthrough" {
            'i'
        } else {
            match verdict {
                "bit-perfect" | "dop" => '✓',
                "converted" => '!',
                "shared-mixer" => '⇄',
                _ => '?',
            }
        };
        Some(folia_ui_rune::capsule::CapsuleHifiBadge {
            text: formatted.get("text").and_then(serde_json::Value::as_str).unwrap_or("HiFi").to_owned(),
            short_text: formatted.get("shortText").and_then(serde_json::Value::as_str).unwrap_or("HiFi").to_owned(),
            chip_text: formatted.get("chipText").and_then(serde_json::Value::as_str).unwrap_or("HiFi").to_owned(),
            icon,
            accent: folia_omni::signal_path_tone(&path) == "accent",
        })
    }

    fn capsule_open_hifi_signal(&mut self, _tx: &mut Tx) {
        if self.hifi_route_current() {
            self.hifi_signal_panel_open = true;
        }
    }

    fn capsule_hitbox_buffer(&self) -> f32 {
        folia_ui_rune::playerbar::hover_hitbox_buffer_px(
            self.bottom_layout == BottomLayout::Compact,
            self.settings.player.bottom_bar_offset as f64,
        ) as f32
    }

    fn capsule_hover(&mut self, inside: bool, tx: &mut Tx) {
        let now = AppState::capsule_now_ms(self);
        let compact = self.bottom_layout == BottomLayout::Compact;
        let mut machine = self.capsule.borrow_mut();
        if inside {
            machine.mouse_enter(now, compact);
        } else {
            machine.mouse_leave(now, compact);
        }
        Self::capsule_schedule_wake(&machine, now, tx);
    }

    fn capsule_playing(&self) -> bool {
        self.playback.is_playing()
    }

    fn capsule_auto_expand_allowed(&self) -> bool {
        // FloatingPlayerControls keeps the capsule mounted on the home view but
        // excludes that view from paused-playback auto-expansion. Collection
        // surfaces are Rune's home-view hierarchy (root and pushed layers).
        !matches!(self.nav, crate::state::NavSurface::Collection)
    }

    fn capsule_title(&self) -> String {
        self.playback.current().map(|t| t.title.clone()).unwrap_or_default()
    }

    fn capsule_can_toggle(&self) -> bool {
        self.playback.current().is_some()
    }

    fn capsule_position(&self) -> f64 {
        // During a progress-bar drag the host pauses clock ownership
        // (upstream onSeekStart): the bar and time labels follow the pointer's
        // preview position until the pointer-up commit lands.
        if let Some(fraction) = self.capsule_seek_drag.get() {
            return fraction * self.playback.status().duration;
        }
        self.playback.status().position
    }

    fn capsule_duration(&self) -> f64 {
        self.playback.status().duration
    }

    fn capsule_toggle_play(&mut self, _tx: &mut Tx) {
        if self.engine.is_some() {
            match self.playback.status().state {
                PlayerState::Playing => self.pause_playback(),
                _ => self.resume_playback(),
            }
            return;
        }
        let mut status = *self.playback.status();
        status.state = match status.state {
            PlayerState::Playing => PlayerState::Paused,
            _ => PlayerState::Playing,
        };
        self.playback.apply_status(status);
    }

    fn capsule_seek_fraction(&mut self, fraction: f64, _tx: &mut Tx) {
        let status = *self.playback.status();
        let position = (fraction * status.duration).clamp(0.0, status.duration);
        self.seek_to_time(position, true);
    }

    fn capsule_seek_start(&mut self, _tx: &mut Tx) {
        let status = *self.playback.status();
        let fraction = if status.duration > 0.0 { status.position / status.duration } else { 0.0 };
        self.capsule_seek_drag.set(Some(fraction));
    }

    fn capsule_seek_preview_fraction(&mut self, fraction: f64, _tx: &mut Tx) {
        self.capsule_seek_drag.set(Some(fraction));
    }

    fn capsule_seek_end(&mut self, _tx: &mut Tx) {
        self.capsule_seek_drag.set(None);
    }

    fn capsule_note_marks(&self) -> Vec<(f64, f64)> {
        crate::song_notes_host::progress_marks(self)
            .into_iter()
            .map(|mark| (mark.ratio, mark.at))
            .collect()
    }

    fn capsule_tap(&mut self, _tx: &mut Tx) {
        // Upstream handleClick: on the player view the tap opens the command
        // palette; anywhere else it navigates to the player view. The
        // lattice-focus branch has no lattice in the port yet (documented).
        if matches!(self.nav, crate::state::NavSurface::Player) {
            self.toggle_palette();
        } else {
            self.close_collection();
        }
    }

    fn capsule_slot_layout(&mut self, primary: bool, rect: [f32; 4]) {
        self.slot_rects[primary as usize] = Some(rect);
    }

    fn capsule_slot_customize(&mut self, primary: bool, _tx: &mut Tx) {
        self.slot_picker = Some(primary);
    }

    fn capsule_slot_picker_open(&self) -> Option<bool> {
        self.slot_picker
    }

    fn capsule_slot_pick(&mut self, action: folia_ui_rune::slots::SlotAction, _tx: &mut Tx) {
        let Some(primary) = self.slot_picker else { return };
        let layout = self.control_layout();
        if let Some(next) = folia_ui_rune::slots::place_player_control(&layout, action, folia_ui_rune::slots::ControlPlacement::Slot(primary)) {
            self.set_control_layout(next);
        }
        // Upstream closes the picker on select and re-expands the capsule a
        // moment so the result is visible (isShowingChange) — the expansion
        // machine's dwell already covers the visual confirmation in the port.
        self.slot_picker = None;
    }

    fn capsule_slot_picker_close(&mut self) {
        self.slot_picker = None;
    }

    fn capsule_prev_title(&self) -> Option<String> {
        self.queue_neighbor_title(false)
    }

    fn capsule_next_title(&self) -> Option<String> {
        self.queue_neighbor_title(true)
    }

    fn capsule_cover_pixels(&self) -> Option<(u32, u32, std::sync::Arc<[u8]>)> {
        self.playback.portrait().map(|p| (p.width, p.height, p.rgba.clone()))
    }

    fn capsule_slot_primary(&self) -> folia_ui_rune::slots::SlotAction {
        self.control_layout().primary
    }

    fn capsule_slot_secondary(&self) -> folia_ui_rune::slots::SlotAction {
        self.control_layout().secondary
    }

    fn capsule_island_actions(&self) -> Vec<folia_ui_rune::slots::SlotAction> {
        self.control_layout().island
    }

    fn capsule_slot_context(&self) -> folia_ui_rune::slots::SlotContext {
        // The queue-adjacent capabilities (prev/next/shuffle/like) don't exist in
        // the mock playback surface yet — they resolve disabled, exactly as upstream
        // renders them with an empty queue. `has_lyrics` is real.
        let queue_live = self.queue_index.is_some() && self.queue.len() > 1;
        folia_ui_rune::slots::SlotContext {
            loop_mode: self.loop_mode,
            can_prev: queue_live,
            can_next: queue_live,
            can_shuffle: self.queue.len() > 1,
            is_liked: self.current_liked.unwrap_or(false),
            like_disabled: self.current_liked.is_none(),
            has_lyrics: !self.playback.lyrics().lines.is_empty(),
            surfaces_available: false,
            has_song: self.playback.current().is_some(),
        }
    }

    fn capsule_slot_activate(&mut self, action: folia_ui_rune::slots::SlotAction, _tx: &mut Tx) {
        use folia_ui_rune::slots::SlotAction;
        match action {
            // The loop slot is the one action the mock surface can perform exactly:
            // it cycles the three-state mode.
            SlotAction::Loop => {
                self.cycle_loop_mode();
            }
            // Upstream shuffleQueue: a one-shot queue rewrite, current pinned first.
            SlotAction::Shuffle => {
                self.shuffle_queue();
            }
            SlotAction::Like => {
                self.toggle_liked();
            }
            // 记下这个时刻 — the pin popup opens over the slot (upstream
            // openSongNotePin with the button's anchor).
            SlotAction::MarkMoment => {
                crate::song_notes_host::open_song_note_pin(self);
            }
            // The rest wait on the queue engine / command palette — resolution
            // already disables them, so activation is unreachable in practice.
            _ => {}
        }
    }

    fn capsule_open_command_palette(&mut self, _tx: &mut Tx) {
        // The command palette is a later workstream; the fixed island button is
        // inert until then (upstream opens the palette morph).
    }

    fn capsule_quick_actions_visible(&self) -> bool {
        // `showQuickActions` upstream: hover dwell on fine pointers, or the touch
        // reveal window. The machine owns both clocks.
        self.capsule_step_now();
        let machine = self.capsule.borrow();
        machine.has_dwelled() || machine.touch_revealed(AppState::capsule_now_ms(self))
    }

    fn capsule_title_zone_hover(&mut self, side: Option<folia_ui_rune::titlenav::NavSide>, _tx: &mut Tx) {
        self.capsule_title_hovered = side.is_some();
        let mut machine = self.title_preview.borrow_mut();
        match side {
            Some(side) => machine.enter_zone(side),
            None => machine.leave_zone(),
        }
    }

    fn capsule_title_arrows_visible(&self) -> bool {
        // Upstream `alwaysShowArrows = alwaysShowTrackSwitchButtons ||
        // !supportsFinePointer`; rune has no touch modality flag, so the
        // setting or hovering the title zone decides.
        self.settings.player.always_show_track_switch_buttons || self.capsule_title_hovered
    }

    fn capsule_nav_switch(&mut self, side: folia_ui_rune::titlenav::NavSide, tx: &mut Tx) {
        let now = AppState::capsule_now_ms(self);
        let (prev, next) = (self.capsule_prev_title(), self.capsule_next_title());
        self.title_preview.borrow_mut().begin_switch(side, prev.as_deref(), next.as_deref(), now);
        // The confirm window's end re-enables the preview while paused — wake for it.
        tx.wake_after(std::time::Duration::from_millis(folia_ui_rune::titlenav::SWITCH_CONFIRM_MS));
        // The skip itself: the optimistic title adoption already ran, exactly
        // as upstream does before playSong resolves — the queue then makes it
        // real (or the prediction is wrong and the next frame corrects, the
        // same race upstream accepts).
        self.advance_queue(matches!(side, folia_ui_rune::titlenav::NavSide::Next));
    }

    fn capsule_title_display(&self) -> (String, Option<String>, String) {
        let now = AppState::capsule_now_ms(self);
        let real_title = self.capsule_title();
        let track_key = self.playback.current().map(|t| t.id.to_string()).unwrap_or_default();
        let (prev, next) = (self.capsule_prev_title(), self.capsule_next_title());
        let mut machine = self.title_preview.borrow_mut();
        machine.step(now);
        machine.track_changed(&track_key, &real_title, now);
        let display = machine.display_title(&real_title).to_string();
        let preview = machine
            .preview_title(prev.as_deref(), next.as_deref(), false, now)
            .map(str::to_string);
        let shown = machine.shown_preview().to_string();
        (display, preview, shown)
    }

    fn capsule_is_daylight(&self) -> bool {
        self.config.daylight
    }

    fn capsule_primary(&self) -> Color {
        // The theme's primaryColor (upstream `--text-primary` on the capsule);
        // white before the theme resolves, matching the pre-cover fallback.
        match current_theme_primary(self) {
            Some(color) => color,
            None => Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
        }
    }

    fn capsule_on_primary(&self) -> Color {
        match current_theme_background(self) {
            Some(color) => color,
            None => Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 },
        }
    }
}

/// Horizontal placement and bottom rest offset: `(left, width, bottom)` in DIP.
/// Height is content-natural (bottom-pinned) — upstream measures content too.
/// Width classes upstream: `w-[min(100%,calc(80%+extra*0.2))] md:w-[60%]` — the
/// compact capsule is exactly the sub-md case, so it takes the 80% class; desktop
/// collapsed 60%, expanded min(32rem, 100vw-2rem) with px-4 margins.
/// `bottom` derivation: `resolvePlayerBottomComponentBottomPx` — the capsule's own
/// base (16 compact / 32 desktop) plus the user's delta above the 32px baseline.
pub fn capsule_horizontal(viewport_w: f32, expanded: bool, compact: bool, offset: f64, home: bool) -> (f32, f32, f32) {
    let width = if compact {
        viewport_w * 0.8
    } else if expanded {
        512.0_f32.min(viewport_w - 32.0).max(0.0)
    } else {
        let lane_cap = if home { (viewport_w - 120.0).max(0.0) } else { viewport_w };
        let lane = 512.0_f32.min(lane_cap);
        let content_lane = if home { lane } else { (lane - 32.0).max(0.0) };
        content_lane * 0.6
    };
    let base = if compact {
        playerbar::COMPACT_CAPSULE_BASE_BOTTOM_PX
    } else {
        playerbar::PLAYER_BOTTOM_BAR_BASE_OFFSET_PX
    };
    let bottom = playerbar::resolve_player_bottom_component_bottom_px(offset, base) as f32;
    let left = ((viewport_w - width) / 2.0).max(0.0);
    (left, width, bottom)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_collapsed_sixty_percent_centered() {
        let (left, width, bottom) = capsule_horizontal(1000.0, false, false, 32.0, false);
        assert_eq!(width, 288.0);
        assert_eq!(left, 356.0);
        assert_eq!(bottom, 32.0);
    }

    #[test]
    fn desktop_expanded_caps_at_512() {
        let (_, width, _) = capsule_horizontal(1000.0, true, false, 32.0, false);
        assert_eq!(width, 512.0);
    }

    #[test]
    fn compact_takes_eighty_percent() {
        // `w-[min(100%,calc(80%+extra*0.2))]` — the sub-md class.
        let (_, width, bottom) = capsule_horizontal(800.0, false, true, 32.0, false);
        assert_eq!(width, 640.0);
        assert_eq!(bottom, playerbar::COMPACT_CAPSULE_BASE_BOTTOM_PX as f32);
    }

    #[test]
    fn narrow_expanded_leaves_16px_margins() {
        let (left, width, _) = capsule_horizontal(400.0, true, false, 32.0, false);
        assert_eq!(width, 400.0 - 32.0);
        assert_eq!(left, 16.0);
    }
}

/// Convert a ui-rune ModeTheme (hex strings) into the folia_core::Theme the
/// Scene consumes — the ai-source branch of upstream theme_for, where the
/// applied song theme is the per-song cache entry. Word colors, icons and
/// the description carry through; RGB channels parse from the hexes.
pub fn mode_theme_to_core(
    mode_theme: &folia_ui_rune::theme::ModeTheme,
    intensity: folia_core::AnimationIntensity,
) -> folia_core::Theme {
    let rgb = |hex: &str| folia_core::parse_color(hex).unwrap_or(folia_core::Rgb { r: 0, g: 0, b: 0 });
    folia_core::Theme {
        name: String::new().into(),
        background: rgb(&mode_theme.background_color),
        primary: rgb(&mode_theme.primary_color),
        accent: rgb(&mode_theme.accent_color),
        secondary: rgb(&mode_theme.secondary_color),
        intensity,
        word_colors: mode_theme.word_colors.clone(),
        lyrics_icons: mode_theme.lyrics_icons.clone(),
        description: if mode_theme.description.is_empty() { None } else { Some(mode_theme.description.clone()) },
        font_style: folia_core::ThemeFontStyle::Sans,
        font_family: None,
        font_family_stack: Vec::new(),
        font_weight: None,
    }
}
