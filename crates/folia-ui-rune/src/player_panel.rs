//! The player panel (KeyP surface) pure model, ported from Electron
//! `components/UnifiedPanel.tsx`, `components/panelTab/shell/PanelShell.tsx`,
//! `panelTheme.ts`, `SongHeader.tsx`, `hooks/usePlayerPanelTabShortcut.ts` and
//! `utils/playerLikeAvailability.ts` / `utils/foliaHeart.ts`.
//!
//! Everything here is host-independent: song-kind classification, tab assembly
//! and keyboard cycling, queue-tab body selection, shell geometry composition
//! and panel tokens. The host owns rendering, scrolling measurement, motion
//! clocks, obstacle registration and all store/service wiring.

use serde_json::Value;

use folia_core::{get_playback_source_ref, is_navidrome_playback_song, property_value};

fn strict_true(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Bool(true)))
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

// ---- UnifiedPanel song-kind classification ----

/// How the panel classifies the playing song, ported from UnifiedPanel.tsx
/// l242-246. `is_stage` also covers the explicit stage-context flag the host
/// passes when the panel serves the stage playback context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelSongKind {
    pub is_stage: bool,
    pub is_navidrome: bool,
    pub is_local: bool,
    pub is_online: bool,
}

pub fn classify_panel_song(current_song: Option<&Value>, is_stage_context: bool) -> PanelSongKind {
    let is_stage = is_stage_context
        || current_song.is_some_and(|song| strict_true(property_value(Some(song), "isStage")));
    let is_navidrome = current_song.is_some_and(is_navidrome_playback_song);
    let is_local = current_song.is_some_and(|song| {
        !is_navidrome_playback_song(song)
            && (strict_true(property_value(Some(song), "isLocal"))
                || truthy(property_value(property_value(Some(song), "localRef"), "songId")))
    });
    let is_online = current_song
        .map(get_playback_source_ref)
        .and_then(|source_ref| property_value(Some(&source_ref), "kind").cloned())
        .and_then(|kind| kind.as_str().map(str::to_owned))
        .as_deref()
        == Some("online");
    PanelSongKind { is_stage, is_navidrome, is_local, is_online }
}

// ---- Tab assembly ----

/// The panel's built-in tabs in assembly order. Source-specific tabs
/// (`local`/`navi`/`onlineLyrics`) splice in at index 1; folium mod tabs append.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelTabEntry {
    pub id: String,
    /// i18n key or literal label (`'Navidrome'` is a literal upstream).
    pub label_key: &'static str,
    /// lucide icon name, for the host's icon mapping.
    pub icon: &'static str,
}

pub const FOLIUM_PANEL_TAB_PREFIX: &str = "folium:";

/// `assemble_panel_tabs` ports the UnifiedPanel tab list verbatim:
/// cover/controls/queue/account, with the queue tab relabelled `home.radio` in
/// FM mode; exactly one source tab splices at index 1 by song kind (local
/// wins over navidrome wins over online — upstream's if/else-if chain);
/// folium tabs append in registration order.
pub fn assemble_panel_tabs(
    is_fm_mode: bool,
    kind: PanelSongKind,
    folium_tabs: &[PanelTabEntry],
) -> Vec<PanelTabEntry> {
    let queue = if is_fm_mode {
        PanelTabEntry { id: "queue".to_owned(), label_key: "home.radio", icon: "Radio" }
    } else {
        PanelTabEntry { id: "queue".to_owned(), label_key: "panel.playlist", icon: "ListMusic" }
    };
    let mut tabs = vec![
        PanelTabEntry { id: "cover".to_owned(), label_key: "panel.cover", icon: "Disc" },
        PanelTabEntry { id: "controls".to_owned(), label_key: "panel.controls", icon: "SlidersHorizontal" },
        queue,
        PanelTabEntry { id: "account".to_owned(), label_key: "panel.account", icon: "AudioLines" },
    ];
    let source_tab = if kind.is_local {
        Some(PanelTabEntry { id: "local".to_owned(), label_key: "localMusic.folder", icon: "FileAudio" })
    } else if kind.is_navidrome {
        Some(PanelTabEntry { id: "navi".to_owned(), label_key: "Navidrome", icon: "Cloud" })
    } else if kind.is_online {
        Some(PanelTabEntry { id: "onlineLyrics".to_owned(), label_key: "localMusic.lyrics", icon: "FileText" })
    } else {
        None
    };
    if let Some(tab) = source_tab {
        tabs.insert(1, tab);
    }
    tabs.extend(folium_tabs.iter().cloned());
    tabs
}

/// A mod tab can vanish while open (mod disabled or reloaded): the panel falls
/// back to the cover tab — but only for folium tabs; a stale built-in is left
/// to the cycle recovery. Ports the UnifiedPanel effect verbatim.
pub fn panel_tab_fallback<'a>(current_tab: &'a str, tabs: &[PanelTabEntry]) -> Option<&'static str> {
    let exists = tabs.iter().any(|tab| tab.id == current_tab);
    if !exists && current_tab.starts_with(FOLIUM_PANEL_TAB_PREFIX) {
        Some("cover")
    } else {
        None
    }
}

/// `resolveCycledPanelTab` verbatim (usePlayerPanelTabShortcut.ts): cycle the
/// available tabs; a current tab no longer available recovers to the first
/// (forward) or last (backward); empty availability yields nothing.
pub fn resolve_cycled_panel_tab(current_tab: &str, available_tabs: &[String], direction: i32) -> Option<String> {
    if available_tabs.is_empty() {
        return None;
    }
    let Some(current_index) = available_tabs.iter().position(|tab| tab == current_tab) else {
        return Some(if direction == 1 {
            available_tabs[0].clone()
        } else {
            available_tabs[available_tabs.len() - 1].clone()
        });
    };
    let len = available_tabs.len() as i64;
    let next = ((current_index as i64 + direction as i64) + len).rem_euclid(len);
    Some(available_tabs[next as usize].clone())
}

// ---- Queue tab body selection ----

/// Which body the queue tab shows, ported from UnifiedPanel.tsx l405-449.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueTabBody {
    /// FM mode: the radio body (FmTab).
    Fm,
    /// Stage playback, controls disabled: the now-playing description.
    StageEmptyNowPlaying,
    /// Stage playback with local input: the stage input description.
    StageEmptyLocalInput,
    /// The real queue.
    Queue,
}

pub fn resolve_queue_tab_body(is_fm_mode: bool, is_stage: bool, playback_controls_disabled: bool) -> QueueTabBody {
    if is_fm_mode {
        return QueueTabBody::Fm;
    }
    if is_stage {
        return if playback_controls_disabled {
            QueueTabBody::StageEmptyNowPlaying
        } else {
            QueueTabBody::StageEmptyLocalInput
        };
    }
    QueueTabBody::Queue
}

// ---- PanelShell geometry (verbatim constants) ----

/// The handle's height and the gap above it: how far the surface's bottom edge
/// is above the handle's.
pub const PANEL_HANDLE_ROOM_PX: f64 = 60.0;
/// Under the surface when no handle is drawn below it.
pub const PANEL_BARE_GAP_PX: f64 = 8.0;
/// What stays free between the surface and the top of the window.
pub const PANEL_TOP_MARGIN_PX: f64 = 56.0;
pub const PANEL_PADDING_PX: f64 = 12.0;
pub const PANEL_DOCK_HEIGHT_PX: f64 = 36.0;
pub const PANEL_DOCK_GAP_PX: f64 = 12.0;
/// Above the open tab: the gap, the hairline, and the gap under it.
pub const PANEL_BODY_TOP_GAP_PX: f64 = 12.0;
pub const PANEL_BODY_TOP_LINE_PX: f64 = 1.0;
pub const PANEL_BODY_TOP_UNDER_PX: f64 = 8.0;
/// The surface width (tailwind w-[360px]).
pub const PANEL_WIDTH_PX: f64 = 360.0;
/// SongHeader's folded height — the song row when a non-cover tab is open.
pub const SONG_HEADER_FOLDED_PX: f64 = 48.0;
/// Gap under the large cover before its credits (SongHeader COVER_GAP_PX).
pub const SONG_HEADER_COVER_GAP_PX: f64 = 14.0;
/// The least height the large cover keeps (SongHeader MIN_COVER_PX).
pub const SONG_HEADER_MIN_COVER_PX: f64 = 96.0;

/// What is under the surface: the handle, or a small gap. Docked on the
/// compact capsule the surface always clears the capsule, handle or not.
pub fn panel_under_px(has_handle: bool, is_docked: bool) -> f64 {
    if has_handle || is_docked { PANEL_HANDLE_ROOM_PX } else { PANEL_BARE_GAP_PX }
}

/// The surface may never be taller than the window allows, wherever the bottom
/// bar's baseline has been lifted to: `100dvh - under - (bottom_bar_bottom + TOP_MARGIN)`.
pub fn panel_max_height_px(viewport_height_px: f64, bottom_bar_bottom_px: f64, under_px: f64) -> f64 {
    viewport_height_px - under_px - (bottom_bar_bottom_px + PANEL_TOP_MARGIN_PX)
}

/// `--pn-room`: the height the cover tab's header can take —
/// max height minus padding, dock gap and dock height.
pub fn panel_header_room_px(viewport_height_px: f64, bottom_bar_bottom_px: f64, under_px: f64) -> f64 {
    panel_max_height_px(viewport_height_px, bottom_bar_bottom_px, under_px)
        - (2.0 * PANEL_PADDING_PX + PANEL_DOCK_GAP_PX + PANEL_DOCK_HEIGHT_PX)
}

/// `--pn-tab-room`: what is left of the room under the song's one folded line
/// and the hairline block — a tab with a list of its own ends the list there.
pub fn panel_tab_room_px(header_room_px: f64) -> f64 {
    header_room_px - (SONG_HEADER_FOLDED_PX + PANEL_BODY_TOP_GAP_PX + PANEL_BODY_TOP_LINE_PX + PANEL_BODY_TOP_UNDER_PX)
}

/// The tab body's pixel height inside the surface: cover tab has none, others
/// are gap + hairline + under-gap + measured content height.
pub fn panel_body_height_px(is_cover: bool, content_height_px: f64) -> f64 {
    if is_cover {
        0.0
    } else {
        PANEL_BODY_TOP_GAP_PX + PANEL_BODY_TOP_LINE_PX + PANEL_BODY_TOP_UNDER_PX + content_height_px
    }
}

/// Where the surface comes from and goes back to: a little smaller (0.92),
/// toward the handle. Returns the transform-origin offsets from the surface's
/// bottom-right corner as (x_inset_from_right, y_below_bottom). Docked on the
/// compact capsule the 40px handle sits 8px in from the capsule's right edge,
/// its centre 38px under the surface; otherwise the handle centre is 24px in
/// and `under - 24` below.
pub fn panel_transform_origin(is_docked: bool, under_px: f64) -> (f64, f64) {
    if is_docked { (28.0, 38.0) } else { (24.0, under_px - 24.0) }
}

/// The large cover's height rule on the cover tab:
/// `clamp(MIN_COVER, room - under, inner_width)` — a square as wide as the
/// panel's inside, lower where the window leaves less.
pub fn panel_cover_height_px(header_room_px: f64, credits_height_px: f64, inner_width_px: f64) -> f64 {
    let under_px = SONG_HEADER_COVER_GAP_PX + credits_height_px;
    (header_room_px - under_px).min(inner_width_px).max(SONG_HEADER_MIN_COVER_PX)
}

/// The surface's away pose (enter/exit): opacity 0, scale 0.92.
pub const PANEL_AWAY_SCALE: f64 = 0.92;

// ---- panelTheme tokens ----

/// `panelEdgeColor`: the 1px edge the glass carries inside its shadow.
pub fn panel_edge_color(is_daylight: bool) -> &'static str {
    if is_daylight { "rgba(0, 0, 0, 0.06)" } else { "rgba(255, 255, 255, 0.09)" }
}

/// The glass surface colour.
pub fn panel_glass_color(is_daylight: bool) -> &'static str {
    if is_daylight { "rgba(244, 244, 245, 0.8)" } else { "rgba(28, 28, 31, 0.8)" }
}

/// The panel shadow including its inner edge line.
pub fn panel_shadow(is_daylight: bool) -> String {
    if is_daylight {
        format!("0 30px 80px rgba(0, 0, 0, 0.24), 0 0 0 1px {}", panel_edge_color(true))
    } else {
        format!("0 30px 80px rgba(0, 0, 0, 0.55), 0 0 0 1px {}", panel_edge_color(false))
    }
}

/// The liked heart colour.
pub fn panel_like_color(is_daylight: bool) -> &'static str {
    if is_daylight { "#e0354f" } else { "#f2607a" }
}

/// The dark-glass raised colour override: under a bright page the kit's fixed
/// grey is no lighter than what it lies on, so dark glass uses a white veil.
pub const PANEL_DARK_RAISE_COLOR: &str = "rgba(255, 255, 255, 0.18)";

// ---- Like availability (playerLikeAvailability.ts + foliaHeart.ts) ----

/// Deps the host must answer from omni/provider state, mirroring the upstream
/// service queries exactly. `likes_go_to_folia` is the foliaHeart rule; the
/// host computes it from provider naming + capabilities, or uses
/// `resolve_likes_go_to_folia` below with its own provider answers.
pub struct LikeAvailabilityInput<'a> {
    pub current_song: Option<&'a Value>,
    /// 播放控制整体不可用（混音过渡中、无音源等）.
    pub playback_controls_disabled: bool,
    /// 当前由外部 Stage 播放，喜爱状态不归本机管.
    pub is_stage: bool,
    /// `likesGoToFolia(currentSong)` answered by the host.
    pub likes_go_to_folia: bool,
    /// `omni.canLikeSong(currentSong)` answered by the host.
    pub can_like_song: bool,
    /// `omni.getProviderLabel(providerId)` for the disabled reason.
    pub provider_label: String,
}

pub struct LikeAvailability {
    pub disabled: bool,
    /// i18n key of the disabled reason; None when available.
    pub reason_key: Option<&'static str>,
    /// Whether the reason carries the provider label param.
    pub reason_has_provider_param: bool,
}

/// `resolveLikeAvailability` verbatim. The panel's heart and the capsule's
/// like slot must give the same answer — this is the single rule.
pub fn resolve_like_availability(input: &LikeAvailabilityInput) -> LikeAvailability {
    let Some(song) = input.current_song else {
        return LikeAvailability { disabled: true, reason_key: None, reason_has_provider_param: false };
    };
    if input.playback_controls_disabled || input.is_stage {
        return LikeAvailability {
            disabled: true,
            reason_key: Some("status.stageLikeUnavailable"),
            reason_has_provider_param: false,
        };
    }
    let source_ref = get_playback_source_ref(song);
    let is_online = property_value(Some(&source_ref), "kind").and_then(Value::as_str) == Some("online");
    if is_online && !input.likes_go_to_folia && !input.can_like_song {
        return LikeAvailability {
            disabled: true,
            reason_key: Some("status.providerLikeUnavailable"),
            reason_has_provider_param: true,
        };
    }
    let _ = &input.provider_label;
    LikeAvailability { disabled: false, reason_key: None, reason_has_provider_param: false }
}

/// `canDislikeCurrentSong` verbatim: only when the provider truly has
/// `dislikeSong` — otherwise the FM trash is grey instead of pretending.
pub fn can_dislike_current_song(current_song: Option<&Value>, can_dislike_song: bool) -> bool {
    let Some(song) = current_song else { return false };
    property_value(Some(&get_playback_source_ref(song)), "kind").and_then(Value::as_str) == Some("online")
        && can_dislike_song
}

/// `likesGoToFolia` verbatim with the omni queries injected:
/// - local songs always heart into Folia;
/// - online songs heart into Folia only when the provider is registered
///   (`provider_naming` present) AND declares no account likes capability;
/// - an unregistered source can not say — the heart stays grey instead of
///   recording to Folia what belongs to the platform account.
pub fn resolve_likes_go_to_folia(current_song: Option<&Value>, provider_registered: bool, source_has_likes: bool) -> bool {
    let Some(song) = current_song else { return false };
    let source_ref = get_playback_source_ref(song);
    let kind = property_value(Some(&source_ref), "kind").and_then(Value::as_str);
    if kind == Some("local") {
        return true;
    }
    kind == Some("online") && provider_registered && !source_has_likes
}


// ---- PanelHandle slide gesture (panelSlideGesture.ts + PanelHandle.tsx) ----

/// 按住往左拖的夹紧上限，px。超过这个距离按钮不再跟手。
pub const PANEL_SLIDE_CLAMP_PX: f64 = 44.0;
/// 触发阈值，px。拖够这么远（拖到就直接触发）即打开命令面板。
pub const PANEL_SLIDE_TRIGGER_PX: f64 = 36.0;
/// 滑轨常态宽度，px。等于按钮自身宽度。
pub const PANEL_SLIDE_TRACK_BASE_PX: f64 = 48.0;
/// 滑轨完全展开后的宽度，px。
pub const PANEL_SLIDE_TRACK_FULL_PX: f64 = 96.0;
/// Touch-guide display duration after a touch beside the button, ms.
pub const PANEL_TOUCH_GUIDE_DISPLAY_MS: u64 = 1400;

/// `canSlideOpenCommandPalette`: the slide-left gesture exists only while the
/// panel is closed, a palette handler exists, and the button is not docked on
/// the compact capsule (docked, the track would lie across the capsule).
pub fn panel_can_slide_open_command_palette(is_open: bool, has_palette_handler: bool, is_docked: bool) -> bool {
    !is_open && has_palette_handler && !is_docked
}

/// `isButtonShown` verbatim: taken away when hidden, when the open panel has
/// no close button, or while the command palette itself is open.
pub fn panel_button_shown(hide_toggle_button: bool, is_open: bool, show_open_panel_close_button: bool, is_command_palette_open: bool) -> bool {
    !hide_toggle_button && (!is_open || show_open_panel_close_button) && !is_command_palette_open
}

/// `isGuideLineVisible` verbatim.
pub fn panel_guide_line_visible(can_slide: bool, show_guide_line: bool, is_panel_guide_hotspot_active: bool) -> bool {
    can_slide && (show_guide_line || is_panel_guide_hotspot_active)
}

/// The drag clamp: leftward only, never past the clamp.
pub fn panel_slide_drag_x(delta_x: f64) -> f64 {
    delta_x.min(0.0).max(-PANEL_SLIDE_CLAMP_PX)
}

/// Gesture progress 0..1 over the trigger distance.
pub fn panel_slide_progress(drag_x: f64) -> f64 {
    (drag_x.abs() / PANEL_SLIDE_TRIGGER_PX).min(1.0)
}

/// The trigger decision, verbatim from the pointer-move handler: far enough
/// left AND dominantly horizontal (|dx| > |dy| * 1.2). Once triggered the
/// gesture is latched host-side and the click is suppressed.
pub fn panel_slide_triggered(delta_x: f64, delta_y: f64) -> bool {
    delta_x <= -PANEL_SLIDE_TRIGGER_PX && delta_x.abs() > delta_y.abs() * 1.2
}

/// Drag feedback values, verbatim from `setToggleButtonDragFeedback` /
/// `setCommandDestinationFeedback`. All host-applied styles derive from these.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelSlideFeedback {
    pub drag_x: f64,
    pub progress: f64,
    /// Button brightness filter.
    pub brightness: f64,
    /// Button icon rotation degrees.
    pub icon_rotate_deg: f64,
    /// Button icon scale.
    pub icon_scale: f64,
    /// Button box-shadow black alpha.
    pub shadow_alpha: f64,
    /// Whether the button takes the accent treatment (progress reached 1).
    pub accent: bool,
    /// osu!-style track fill width.
    pub track_width_px: f64,
    /// Destination (command) icon opacity/scale/rotation.
    pub dest_opacity: f64,
    pub dest_scale: f64,
    pub dest_rotate_deg: f64,
}

pub fn panel_slide_feedback(delta_x: f64) -> PanelSlideFeedback {
    let drag_x = panel_slide_drag_x(delta_x);
    let progress = panel_slide_progress(drag_x);
    PanelSlideFeedback {
        drag_x,
        progress,
        brightness: 1.0 + progress * 0.18,
        icon_rotate_deg: progress * -180.0,
        icon_scale: 1.0 - progress * 0.1,
        shadow_alpha: 0.24 + progress * 0.16,
        accent: progress >= 1.0,
        track_width_px: PANEL_SLIDE_TRACK_BASE_PX + drag_x.abs(),
        dest_opacity: 0.35 + progress * 0.65,
        dest_scale: 1.0 + progress * 0.15,
        dest_rotate_deg: progress * 45.0,
    }
}

/// The trigger animation constants (resetToggleButtonDragFeedback 'trigger'):
/// 250ms cubic-bezier(0.16, 1, 0.3, 1), button flies to translateX(-80)
/// scale(0.8) fading out; the release-path transitions run 160ms ease-out.
pub const PANEL_SLIDE_TRIGGER_ANIMATION_MS: u64 = 250;
pub const PANEL_SLIDE_RELEASE_TRANSITION_MS: u64 = 160;
pub const PANEL_SLIDE_TRIGGER_FLY_X_PX: f64 = -80.0;
pub const PANEL_SLIDE_TRIGGER_SCALE: f64 = 0.8;
pub const PANEL_SLIDE_TRIGGER_BEZIER: (f64, f64, f64, f64) = (0.16, 1.0, 0.3, 1.0);


// ---- QueueTab scroll rules (QueueTab.tsx) ----

/// The auto-scroll target row: the row BEFORE the playing one goes to the top,
/// so the rows line up with the list's top edge and what was just played stays
/// in view. Clamped at 0.
pub fn queue_scroll_target_row(current_index: i64) -> i64 {
    (current_index - 1).max(0)
}

/// Scroll behavior for the auto-scroll: instant on the initial open, when the
/// index did not actually change songs, or under reduced motion; the smooth
/// scroll only marks a real song change. Ports the effect verbatim.
pub fn queue_scroll_behavior(is_initial_mount: bool, song_changed: bool, reduced_motion: bool) -> &'static str {
    if is_initial_mount || !song_changed || reduced_motion { "instant" } else { "smooth" }
}

/// The delayed scroll fires 50ms in except on the initial mount (0ms).
pub fn queue_scroll_delay_ms(is_initial_mount: bool) -> u64 {
    if is_initial_mount { 0 } else { 50 }
}

/// `hasMoreBelow`: rows follow under what the list shows when the hidden
/// remainder exceeds 4px.
pub fn queue_has_more_below(scroll_height: f64, scroll_top: f64, client_height: f64) -> bool {
    scroll_height - scroll_top - client_height > 4.0
}


// ---- Tab body portable rules (ReplayGainControl / LyricTimelineOffsetControl) ----

/// The lyric timeline offset step, ms (LyricTimelineOffsetControl STEP_MS).
pub const LYRIC_OFFSET_STEP_MS: f64 = 250.0;

/// The stepper commits whole milliseconds.
pub fn lyric_offset_round(offset_ms: f64) -> f64 {
    offset_ms.round()
}

/// `formatGain` verbatim: signed, one decimal, dB suffix.
pub fn format_gain_db(gain: f64) -> String {
    format!("{}{:.1} dB", if gain > 0.0 { "+" } else { "" }, gain)
}

/// Which hint the replay gain row shows, ported from ReplayGainControl.tsx.
/// Ordering matters: route bypass beats everything; then off says nothing;
/// then a tagged mode without tags is unavailable; else the applied gain with
/// the estimated suffix in auto. Labels are i18n KEYS — the host formats with
/// its own t(), exactly as upstream's labels record does.
#[derive(Debug, Clone, PartialEq)]
pub enum ReplayGainHint {
    /// mpv plays on the HiFi route and applies no gain. The measured tags still
    /// follow the bypassed line, each as (mode i18n key, formatted gain).
    HifiBypassed { measured: Vec<(&'static str, String)> },
    /// An external player sounds the song; no gain reaches it either.
    ExternalBypassed,
    /// Mode off: no hint.
    None,
    /// Track/album read the song's tags; without either there is nothing to apply.
    Unavailable,
    /// `t(labelKey) + formatGain(appliedDb)`, plus ` · t(estimated)` in auto.
    Applied { label_key: &'static str, gain_text: String, estimated_suffix: bool },
}

/// The mode-label i18n keys verbatim from ReplayGainControl's labels record.
pub fn replay_gain_mode_label_key(mode: &str) -> &'static str {
    match mode {
        "off" => "localMusic.replayGainOff",
        "auto" => "localMusic.replayGainAuto",
        "track" => "localMusic.replayGainTrack",
        "album" => "localMusic.replayGainAlbum",
        _ => "localMusic.replayGainOff",
    }
}

pub fn resolve_replay_gain_hint(
    is_hifi_route: bool,
    is_external_route: bool,
    mode: &str,
    track_gain: Option<f64>,
    album_gain: Option<f64>,
    applied_db: f64,
    estimated: bool,
) -> ReplayGainHint {
    let mut measured: Vec<(&'static str, String)> = Vec::new();
    if let Some(gain) = track_gain {
        measured.push(("localMusic.replayGainTrack", format_gain_db(gain)));
    }
    if let Some(gain) = album_gain {
        measured.push(("localMusic.replayGainAlbum", format_gain_db(gain)));
    }
    if is_hifi_route {
        return ReplayGainHint::HifiBypassed { measured };
    }
    if is_external_route {
        return ReplayGainHint::ExternalBypassed;
    }
    if mode == "off" {
        return ReplayGainHint::None;
    }
    let has_tags = track_gain.is_some() || album_gain.is_some();
    if mode != "auto" && !has_tags {
        return ReplayGainHint::Unavailable;
    }
    ReplayGainHint::Applied {
        label_key: replay_gain_mode_label_key(mode),
        gain_text: format_gain_db(applied_db),
        estimated_suffix: mode == "auto" && estimated,
    }
}

/// The hint's i18n keys in order of use: bypassed lines and the unavailable line.
pub const REPLAY_GAIN_HIFI_BYPASSED_KEY: &str = "hifi.player.replayGainBypassed";
pub const REPLAY_GAIN_EXTERNAL_BYPASSED_KEY: &str = "status.externalReplayGainBypassed";
pub const REPLAY_GAIN_UNAVAILABLE_KEY: &str = "localMusic.replayGainUnavailable";
pub const REPLAY_GAIN_ESTIMATED_KEY: &str = "localMusic.replayGainEstimated";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn local_song() -> Value {
        json!({"id": 1, "name": "L", "isLocal": true, "localRef": {"songId": "local-1"}})
    }

    fn navidrome_song() -> Value {
        json!({"id": "n1", "name": "N", "isNavidrome": true, "navidromeData": {"isNavidrome": true, "navidromeData": {"id": "n1"}}})
    }

    fn online_song() -> Value {
        json!({"id": "o1", "name": "O", "sourceRef": {"kind": "online", "providerId": "netease", "mediaId": "o1"}})
    }

    #[test]
    fn classify_song_kinds() {
        let local = classify_panel_song(Some(&local_song()), false);
        assert!(local.is_local && !local.is_navidrome && !local.is_online && !local.is_stage);
        let navi = classify_panel_song(Some(&navidrome_song()), false);
        assert!(navi.is_navidrome && !navi.is_local && !navi.is_online);
        let online = classify_panel_song(Some(&online_song()), false);
        assert!(online.is_online && !online.is_local && !online.is_navidrome);
        let none = classify_panel_song(None, false);
        assert!(!none.is_local && !none.is_online && !none.is_stage);
        // Explicit stage context flag even without a song.
        assert!(classify_panel_song(None, true).is_stage);
        // isStage song property.
        let stage_song = json!({"id": 1, "isStage": true, "sourceRef": {"kind": "stage", "mediaId": "1"}});
        assert!(classify_panel_song(Some(&stage_song), false).is_stage);
    }

    fn ids(tabs: &[PanelTabEntry]) -> Vec<&str> {
        tabs.iter().map(|tab| tab.id.as_str()).collect()
    }

    #[test]
    fn tab_assembly_base_and_source_insert() {
        let kind = PanelSongKind { is_stage: false, is_navidrome: false, is_local: false, is_online: false };
        assert_eq!(ids(&assemble_panel_tabs(false, kind, &[])), ["cover", "controls", "queue", "account"]);

        let local = PanelSongKind { is_local: true, ..kind };
        assert_eq!(
            ids(&assemble_panel_tabs(false, local, &[])),
            ["cover", "local", "controls", "queue", "account"],
            "source tab splices at index 1"
        );
        let navi = PanelSongKind { is_navidrome: true, ..kind };
        assert_eq!(ids(&assemble_panel_tabs(false, navi, &[]))[1], "navi");
        let online = PanelSongKind { is_online: true, ..kind };
        assert_eq!(ids(&assemble_panel_tabs(false, online, &[]))[1], "onlineLyrics");
        // local wins over the others in upstream's if/else-if chain.
        let both = PanelSongKind { is_local: true, is_online: true, ..kind };
        assert_eq!(ids(&assemble_panel_tabs(false, both, &[]))[1], "local");
    }

    #[test]
    fn tab_assembly_fm_label_and_folium_append() {
        let kind = PanelSongKind { is_stage: false, is_navidrome: false, is_local: false, is_online: false };
        let tabs = assemble_panel_tabs(true, kind, &[]);
        let queue = tabs.iter().find(|tab| tab.id == "queue").unwrap();
        assert_eq!(queue.label_key, "home.radio");
        assert_eq!(queue.icon, "Radio");
        let normal = assemble_panel_tabs(false, kind, &[]);
        assert_eq!(normal.iter().find(|tab| tab.id == "queue").unwrap().label_key, "panel.playlist");

        let folium = vec![PanelTabEntry { id: "folium:x".to_owned(), label_key: "X", icon: "Puzzle" }];
        let with_mod = assemble_panel_tabs(false, kind, &folium);
        assert_eq!(ids(&with_mod).last().copied(), Some("folium:x"));
    }

    #[test]
    fn mod_tab_vanish_falls_back_to_cover() {
        let kind = PanelSongKind { is_stage: false, is_navidrome: false, is_local: false, is_online: false };
        let tabs = assemble_panel_tabs(false, kind, &[]);
        assert_eq!(panel_tab_fallback("folium:gone", &tabs), Some("cover"));
        assert_eq!(panel_tab_fallback("cover", &tabs), None);
        // A stale built-in (not folium) does not fall back through this rule.
        assert_eq!(panel_tab_fallback("local", &tabs), None);
    }

    // Replicates upstream panelTabShortcut.test.ts exactly.
    #[test]
    fn cycled_tab_forward_backward_wraparound() {
        let tabs: Vec<String> = ["cover", "controls", "queue", "account"].iter().map(|s| s.to_string()).collect();
        assert_eq!(resolve_cycled_panel_tab("controls", &tabs, 1).as_deref(), Some("queue"));
        assert_eq!(resolve_cycled_panel_tab("account", &tabs, 1).as_deref(), Some("cover"));
        assert_eq!(resolve_cycled_panel_tab("queue", &tabs, -1).as_deref(), Some("controls"));
        assert_eq!(resolve_cycled_panel_tab("cover", &tabs, -1).as_deref(), Some("account"));
    }

    #[test]
    fn cycled_tab_stale_recovery_and_empty() {
        let tabs: Vec<String> = ["cover", "controls", "queue", "account"].iter().map(|s| s.to_string()).collect();
        assert_eq!(resolve_cycled_panel_tab("local", &tabs, 1).as_deref(), Some("cover"));
        assert_eq!(resolve_cycled_panel_tab("local", &tabs, -1).as_deref(), Some("account"));
        assert_eq!(resolve_cycled_panel_tab("cover", &[], 1), None);
    }

    #[test]
    fn queue_tab_body_selection() {
        assert_eq!(resolve_queue_tab_body(true, false, false), QueueTabBody::Fm);
        assert_eq!(resolve_queue_tab_body(true, true, false), QueueTabBody::Fm, "fm wins over stage");
        assert_eq!(resolve_queue_tab_body(false, true, true), QueueTabBody::StageEmptyNowPlaying);
        assert_eq!(resolve_queue_tab_body(false, true, false), QueueTabBody::StageEmptyLocalInput);
        assert_eq!(resolve_queue_tab_body(false, false, false), QueueTabBody::Queue);
    }

    #[test]
    fn shell_geometry_composition() {
        // under: handle or bare gap; docked always clears the capsule.
        assert_eq!(panel_under_px(true, false), 60.0);
        assert_eq!(panel_under_px(false, false), 8.0);
        assert_eq!(panel_under_px(false, true), 60.0);

        // 800px window, baseline at rest (32): max height 800 - 60 - (32+56) = 652.
        let max = panel_max_height_px(800.0, 32.0, 60.0);
        assert_eq!(max, 652.0);
        // header room subtracts 2*12 padding + 12 dock gap + 36 dock = 72.
        assert_eq!(panel_header_room_px(800.0, 32.0, 60.0), 580.0);
        // tab room subtracts folded 48 + gap 12 + line 1 + under 8 = 69.
        assert_eq!(panel_tab_room_px(580.0), 511.0);

        // body height: none on cover, else 21 + content.
        assert_eq!(panel_body_height_px(true, 400.0), 0.0);
        assert_eq!(panel_body_height_px(false, 400.0), 421.0);

        // transform origin.
        assert_eq!(panel_transform_origin(true, 60.0), (28.0, 38.0));
        assert_eq!(panel_transform_origin(false, 60.0), (24.0, 36.0));
        assert_eq!(panel_transform_origin(false, 8.0), (24.0, -16.0));
    }

    #[test]
    fn cover_height_clamp() {
        // room 580, credits 60 -> under 74 -> room - under = 506; inner width 336 (360 - 2*12 padding).
        assert_eq!(panel_cover_height_px(580.0, 60.0, 336.0), 336.0, "capped at inner width");
        // short window: room 400 -> 400 - 74 = 326 < 336.
        assert_eq!(panel_cover_height_px(400.0, 60.0, 336.0), 326.0);
        // very short: clamps to MIN_COVER 96.
        assert_eq!(panel_cover_height_px(120.0, 60.0, 336.0), 96.0);
    }

    #[test]
    fn panel_tokens() {
        assert_eq!(panel_edge_color(true), "rgba(0, 0, 0, 0.06)");
        assert_eq!(panel_edge_color(false), "rgba(255, 255, 255, 0.09)");
        assert_eq!(panel_glass_color(true), "rgba(244, 244, 245, 0.8)");
        assert_eq!(panel_glass_color(false), "rgba(28, 28, 31, 0.8)");
        assert!(panel_shadow(true).contains("0.24"));
        assert!(panel_shadow(false).contains("0.55"));
        assert!(panel_shadow(false).ends_with("rgba(255, 255, 255, 0.09)"));
        assert_eq!(panel_like_color(true), "#e0354f");
        assert_eq!(panel_like_color(false), "#f2607a");
    }

    fn like_input<'a>(song: Option<&'a Value>) -> LikeAvailabilityInput<'a> {
        LikeAvailabilityInput {
            current_song: song,
            playback_controls_disabled: false,
            is_stage: false,
            likes_go_to_folia: false,
            can_like_song: true,
            provider_label: "NetEase".to_owned(),
        }
    }

    #[test]
    fn like_availability_chain() {
        // No song: disabled, no reason.
        let result = resolve_like_availability(&like_input(None));
        assert!(result.disabled && result.reason_key.is_none());

        // Stage/disabled gate.
        let song = online_song();
        let mut input = like_input(Some(&song));
        input.playback_controls_disabled = true;
        let result = resolve_like_availability(&input);
        assert!(result.disabled);
        assert_eq!(result.reason_key, Some("status.stageLikeUnavailable"));

        // Online provider without like capability and not folia-hearted: provider reason.
        let mut input = like_input(Some(&song));
        input.can_like_song = false;
        let result = resolve_like_availability(&input);
        assert!(result.disabled);
        assert_eq!(result.reason_key, Some("status.providerLikeUnavailable"));
        assert!(result.reason_has_provider_param);

        // Folia-hearted online song: available even without provider capability.
        let mut input = like_input(Some(&song));
        input.can_like_song = false;
        input.likes_go_to_folia = true;
        assert!(!resolve_like_availability(&input).disabled);

        // Normal online song: available.
        assert!(!resolve_like_availability(&like_input(Some(&song))).disabled);
    }

    #[test]
    fn dislike_only_with_real_provider_capability() {
        assert!(can_dislike_current_song(Some(&online_song()), true));
        assert!(!can_dislike_current_song(Some(&online_song()), false));
        assert!(!can_dislike_current_song(Some(&local_song()), true));
        assert!(!can_dislike_current_song(None, true));
    }

    #[test]
    fn likes_go_to_folia_rules() {
        assert!(resolve_likes_go_to_folia(Some(&local_song()), false, false), "local always");
        // online: only when registered and no likes capability.
        assert!(resolve_likes_go_to_folia(Some(&online_song()), true, false));
        assert!(!resolve_likes_go_to_folia(Some(&online_song()), true, true));
        assert!(!resolve_likes_go_to_folia(Some(&online_song()), false, false), "unregistered cannot say");
        assert!(!resolve_likes_go_to_folia(None, true, false));
        // navidrome never (star).
        assert!(!resolve_likes_go_to_folia(Some(&navidrome_song()), true, false));
    }

    #[test]
    fn slide_gesture_decisions() {
        assert!(panel_can_slide_open_command_palette(false, true, false));
        assert!(!panel_can_slide_open_command_palette(true, true, false), "panel open");
        assert!(!panel_can_slide_open_command_palette(false, false, false), "no handler");
        assert!(!panel_can_slide_open_command_palette(false, true, true), "docked");

        assert!(panel_button_shown(false, false, false, false));
        assert!(!panel_button_shown(false, true, false, false), "open without close button");
        assert!(panel_button_shown(false, true, true, false));
        assert!(!panel_button_shown(false, false, false, true), "palette open");
        assert!(!panel_button_shown(true, false, false, false));

        assert!(panel_guide_line_visible(true, true, false));
        assert!(panel_guide_line_visible(true, false, true));
        assert!(!panel_guide_line_visible(false, true, true));
    }

    #[test]
    fn slide_trigger_geometry() {
        // Beyond threshold, dominantly horizontal.
        assert!(panel_slide_triggered(-36.0, 0.0));
        assert!(panel_slide_triggered(-50.0, 10.0));
        // Not far enough.
        assert!(!panel_slide_triggered(-35.9, 0.0));
        // Too diagonal: |dx| must exceed |dy| * 1.2.
        assert!(!panel_slide_triggered(-36.0, 31.0));
        assert!(panel_slide_triggered(-36.0, 29.0));
        // Rightward never triggers.
        assert!(!panel_slide_triggered(10.0, 0.0));

        assert_eq!(panel_slide_drag_x(-100.0), -44.0, "clamped");
        assert_eq!(panel_slide_drag_x(5.0), 0.0, "rightward clamped to zero");
        assert_eq!(panel_slide_progress(-18.0), 0.5);
        assert_eq!(panel_slide_progress(-44.0), 1.0);
    }

    #[test]
    fn slide_feedback_math() {
        let rest = panel_slide_feedback(0.0);
        assert_eq!(rest.progress, 0.0);
        assert_eq!(rest.brightness, 1.0);
        assert_eq!(rest.track_width_px, 48.0);
        assert_eq!(rest.dest_opacity, 0.35);
        assert!(!rest.accent);

        let half = panel_slide_feedback(-18.0);
        assert!((half.brightness - 1.09).abs() < 1e-9);
        assert!((half.icon_rotate_deg - -90.0).abs() < 1e-9);
        assert!((half.icon_scale - 0.95).abs() < 1e-9);
        assert!((half.shadow_alpha - 0.32).abs() < 1e-9);
        assert_eq!(half.track_width_px, 66.0);
        assert!((half.dest_rotate_deg - 22.5).abs() < 1e-9);

        let full = panel_slide_feedback(-44.0);
        assert!(full.accent);
        assert_eq!(full.track_width_px, 92.0);
        assert!((full.dest_opacity - 1.0).abs() < 1e-9);
        assert!((full.dest_rotate_deg - 45.0).abs() < 1e-9);
    }


    #[test]
    fn queue_scroll_rules() {
        assert_eq!(queue_scroll_target_row(5), 4, "row before the playing one");
        assert_eq!(queue_scroll_target_row(0), 0, "clamped");
        assert_eq!(queue_scroll_behavior(true, true, false), "instant");
        assert_eq!(queue_scroll_behavior(false, false, false), "instant");
        assert_eq!(queue_scroll_behavior(false, true, true), "instant");
        assert_eq!(queue_scroll_behavior(false, true, false), "smooth");
        assert_eq!(queue_scroll_delay_ms(true), 0);
        assert_eq!(queue_scroll_delay_ms(false), 50);
        assert!(queue_has_more_below(500.0, 0.0, 300.0));
        assert!(!queue_has_more_below(304.0, 0.0, 300.0), "within the 4px tolerance");
        assert!(queue_has_more_below(304.1, 0.0, 300.0));
    }


    #[test]
    fn replay_gain_hint_chain() {
        // HiFi bypass wins and still lists measured tags with their i18n keys.
        let hint = resolve_replay_gain_hint(true, false, "track", Some(-6.24), None, 0.0, false);
        assert_eq!(
            hint,
            ReplayGainHint::HifiBypassed { measured: vec![("localMusic.replayGainTrack", "-6.2 dB".to_owned())] }
        );
        assert_eq!(
            resolve_replay_gain_hint(false, true, "off", None, None, 0.0, false),
            ReplayGainHint::ExternalBypassed
        );
        assert_eq!(resolve_replay_gain_hint(false, false, "off", None, None, 0.0, false), ReplayGainHint::None);
        assert_eq!(resolve_replay_gain_hint(false, false, "track", None, None, 0.0, false), ReplayGainHint::Unavailable);
        assert_eq!(
            resolve_replay_gain_hint(false, false, "auto", None, None, -3.0, true),
            ReplayGainHint::Applied { label_key: "localMusic.replayGainAuto", gain_text: "-3.0 dB".to_owned(), estimated_suffix: true }
        );
        assert_eq!(
            resolve_replay_gain_hint(false, false, "album", Some(-2.0), Some(-4.0), -4.0, false),
            ReplayGainHint::Applied { label_key: "localMusic.replayGainAlbum", gain_text: "-4.0 dB".to_owned(), estimated_suffix: false }
        );
        // formatGain sign rules.
        assert_eq!(format_gain_db(1.24), "+1.2 dB");
        assert_eq!(format_gain_db(0.0), "0.0 dB");
        assert_eq!(format_gain_db(-2.5), "-2.5 dB");
        assert_eq!(LYRIC_OFFSET_STEP_MS, 250.0);
        assert_eq!(lyric_offset_round(125.4), 125.0);
    }

}

// ---- The slide drag session (commandSlideRef in PanelHandle.tsx) ----

/// The in-flight pointer-capture slide session. Pointer capture itself is the
/// shell's concern; this is the host-agnostic state the capture feeds.
/// Verbatim semantics:
/// - pointer-down starts the session only when `canSlideOpenCommandPalette`;
/// - pointer-move before the trigger updates the feedback; the trigger is a
///   one-way latch that also suppresses the click the pointer-up would cause;
/// - pointer-up/cancel ends the session; a later click is swallowed exactly
///   once when suppressed (the browser always fires click after capture).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlideDragSession {
    pub start_x: f64,
    pub start_y: f64,
    pub triggered: bool,
    /// Raw deltaX of the last move, for `panel_slide_feedback`; resets to 0 on
    /// trigger and release (upstream resetToggleButtonDragFeedback).
    pub feedback_delta_x: f64,
}

/// What a move/up step decided, so the host knows what to fire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlideDragOutcome {
    /// Nothing actionable: feedback update only (or not even that).
    None,
    /// The trigger latched this move: open the command palette now.
    OpenCommandPalette,
}

impl SlideDragSession {
    /// pointer-down: the session exists only when the gesture is enabled.
    pub fn down(can_slide: bool, x: f64, y: f64) -> Option<Self> {
        can_slide.then_some(SlideDragSession { start_x: x, start_y: y, triggered: false, feedback_delta_x: 0.0 })
    }

    /// pointer-move, verbatim: no session or already triggered is a no-op;
    /// feedback follows raw deltaX; the trigger decision latches one-way and
    /// resets the visual feedback to 0 (the trigger fly-out animates instead).
    pub fn pointer_move(&mut self, x: f64, y: f64) -> SlideDragOutcome {
        if self.triggered {
            return SlideDragOutcome::None;
        }
        let delta_x = x - self.start_x;
        let delta_y = y - self.start_y;
        self.feedback_delta_x = delta_x;
        if panel_slide_triggered(delta_x, delta_y) {
            self.triggered = true;
            self.feedback_delta_x = 0.0;
            return SlideDragOutcome::OpenCommandPalette;
        }
        SlideDragOutcome::None
    }
}

/// The suppress-click latch beside the session (`suppressToggleClickRef`):
/// set when the trigger fires, consumed exactly once by the next click.
/// Returns whether the click should run its normal toggle action.
pub fn panel_slide_click_allowed(suppress: &mut bool) -> bool {
    let suppressed = *suppress;
    *suppress = false;
    !suppressed
}
