//! App presentation builders, ported from Electron `components/app/presentation/`:
//! `buildPlayerViewFlags`, `buildHomeSurfacePresentation`, `playerVisualizerBackdrop`,
//! `playerVisualizerMount`, `buildAppStyle`'s text-on-accent pick, and
//! `buildVisualizerTheme`'s theme derivation. (`wallHandoffPresentation` is already
//! ported in `wall_handoff.rs` — not duplicated.)

use crate::thememath::contrast_ratio;

/// `buildPlayerViewFlags` verbatim: top-level player-view booleans for the
/// shell, overlays and floating controls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerViewFlags {
    pub is_player_view: bool,
    pub should_pause_visualizer_background: bool,
    pub should_hide_player_progress_bar: bool,
    pub should_hide_player_translation_subtitle: bool,
    pub should_hide_player_right_panel_button: bool,
    pub can_toggle_current_playback: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn build_player_view_flags(
    current_view: &str,
    disable_home_dynamic_background: bool,
    hide_player_progress_bar: bool,
    hide_player_translation_subtitle: bool,
    hide_player_right_panel_button: bool,
    is_now_playing_control_disabled: bool,
    active_playback_context_is_stage: bool,
    stage_active_entry_kind_is_lyrics: bool,
    has_audio_src: bool,
    duration: f64,
    playback_route_is_hifi: bool,
    has_hifi_track: bool,
    has_external_song: bool,
) -> PlayerViewFlags {
    let is_player_view = current_view == "player";
    PlayerViewFlags {
        is_player_view,
        should_pause_visualizer_background: current_view != "player" && disable_home_dynamic_background,
        should_hide_player_progress_bar: is_player_view && hide_player_progress_bar,
        should_hide_player_translation_subtitle: is_player_view && hide_player_translation_subtitle,
        should_hide_player_right_panel_button: is_player_view && hide_player_right_panel_button,
        can_toggle_current_playback: !is_now_playing_control_disabled
            && (has_audio_src
                || (playback_route_is_hifi && has_hifi_track)
                // Not gated on the route: a song restored paused has no route of
                // its own yet, and the transport starts the provider's player.
                || has_external_song
                || (active_playback_context_is_stage && stage_active_entry_kind_is_lyrics && duration > 0.0)),
    }
}

/// `buildHomeSurfacePresentation` verbatim: 三个值各管一件事 — mount/reveal/interactive.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HomeSurfacePresentation {
    pub should_keep_home_mounted: bool,
    pub should_show_home_surface: bool,
    pub should_reveal_home_surface: bool,
}

pub fn build_home_surface_presentation(
    current_view: &str,
    is_settings_modal_open: bool,
    is_panel_open: bool,
    keeps_home_for_handoff: bool,
) -> HomeSurfacePresentation {
    HomeSurfacePresentation {
        // Overlays may hide Home while it is active, but must not remount it from the player view.
        should_keep_home_mounted: current_view == "home" || keeps_home_for_handoff,
        should_show_home_surface: current_view == "home" && !is_settings_modal_open && !is_panel_open,
        // 显示比可交互多两种情况：设置弹窗盖着首页、交接进 Lattice——两者都不接输入。
        should_reveal_home_surface: (current_view == "home" && !is_panel_open) || keeps_home_for_handoff,
    }
}

/// 模糊半径。够大（≥ 20px）时合成器的模糊会先降采样，开销基本不随半径涨。
pub const LIBRARY_BACKDROP_BLUR_PX: f64 = 24.0;

/// `resolveVisualizerShowText` verbatim: 播放页照旧（设置弹窗盖住时不画）；
/// 首页显示着（设置弹窗盖着也算）且 stage 报了 lyrics 时也画。
pub fn resolve_visualizer_show_text(
    current_view: &str,
    is_settings_modal_open: bool,
    is_panel_open: bool,
    backdrop_lyrics: bool,
) -> bool {
    (current_view == "player" && !is_settings_modal_open)
        || (current_view == "home" && !is_panel_open && backdrop_lyrics)
}

/// `resolveVisualizerBackdropBlur` verbatim.
pub fn resolve_visualizer_backdrop_blur(should_reveal_home_surface: bool, backdrop_blur: bool) -> bool {
    should_reveal_home_surface && backdrop_blur
}

/// `visualizerBackdropStyle` verbatim: the two reference-stable styles.
pub fn visualizer_backdrop_style(blurred: bool) -> String {
    if blurred {
        format!("filter: blur({LIBRARY_BACKDROP_BLUR_PX}px); transition: filter 300ms ease")
    } else {
        "transition: filter 300ms ease".to_owned()
    }
}

/// `shouldMountPlayerVisualizer` verbatim: 三项遮挡条件缺一不可，任何一项失效
/// 都立即恢复挂载；交接要求挂着时一定挂着。
pub fn should_mount_player_visualizer(
    current_view: &str,
    has_lattice_exited: bool,
    should_reveal_home_surface: bool,
    library_occludes_player: bool,
    has_library_occlusion_settled: bool,
    handoff_keeps_visualizer: bool,
) -> bool {
    handoff_keeps_visualizer
        || (current_view != "lattice"
            && has_lattice_exited
            && !(should_reveal_home_surface && library_occludes_player && has_library_occlusion_settled))
}

/// `resolveTextOnAccent` verbatim: 从底色与正文色里挑与强调色对比度更高的那个；
/// 相同时取底色（the primary-wins comparison is strict `>`）。
pub fn resolve_text_on_accent(accent_color: &str, background_color: &str, primary_color: &str) -> String {
    if contrast_ratio(primary_color, accent_color) > contrast_ratio(background_color, accent_color) {
        primary_color.to_owned()
    } else {
        background_color.to_owned()
    }
}

/// `buildAppStyle` 的底色选择：default 档按日光/暗色取默认主题，否则用主题色。
pub fn app_style_background_color<'a>(
    bg_mode_is_default: bool,
    is_daylight: bool,
    theme_bg: &'a str,
    daylight_theme_bg: &'a str,
    default_theme_bg: &'a str,
) -> &'a str {
    if bg_mode_is_default {
        if is_daylight { daylight_theme_bg } else { default_theme_bg }
    } else {
        theme_bg
    }
}

/// `buildVisualizerTheme` 的主题推导：visualizer 主题用歌词字体设置与背景色；
/// 副标题默认继承歌词（subtitleFontInheritsLyrics 缺省 true），否则用副标题自己的
/// （fontStyle 缺省 'sans'）。geometry seed 是歌 id 或 `geometry-<mode>`。
#[derive(Debug, Clone, PartialEq)]
pub struct VisualizerThemeSpec {
    pub font_style: String,
    pub font_weight: Option<f64>,
    pub font_family: Option<String>,
    pub font_family_stack: Option<Vec<String>>,
    pub background_color: String,
}

#[allow(clippy::too_many_arguments)]
pub fn build_visualizer_theme(
    app_style_bg_color: Option<&str>,
    theme_background_color: &str,
    lyrics_font_style: &str,
    lyrics_font_weight: Option<f64>,
    lyrics_custom_font_family: Option<String>,
    lyrics_font_fallback_families: Option<Vec<String>>,
    subtitle_font_inherits_lyrics: Option<bool>,
    subtitle_font_style: Option<&str>,
    subtitle_font_weight: Option<f64>,
    subtitle_font_family: Option<String>,
    subtitle_font_fallback_families: Option<Vec<String>>,
) -> (VisualizerThemeSpec, VisualizerThemeSpec) {
    let background_color = app_style_bg_color.unwrap_or(theme_background_color).to_owned();
    let visualizer = VisualizerThemeSpec {
        font_style: lyrics_font_style.to_owned(),
        font_weight: lyrics_font_weight,
        font_family: lyrics_custom_font_family,
        font_family_stack: lyrics_font_fallback_families,
        background_color: background_color.clone(),
    };
    let subtitle = if subtitle_font_inherits_lyrics.unwrap_or(true) {
        visualizer.clone()
    } else {
        VisualizerThemeSpec {
            font_style: subtitle_font_style.unwrap_or("sans").to_owned(),
            font_weight: subtitle_font_weight,
            font_family: subtitle_font_family,
            font_family_stack: subtitle_font_fallback_families,
            background_color,
        }
    };
    (visualizer, subtitle)
}

/// visualizer geometry seed: the song id, or `geometry-<mode>` without one.
pub fn visualizer_geometry_seed(current_song_id: Option<&str>, visualizer_mode: &str) -> String {
    current_song_id.map(str::to_owned).unwrap_or_else(|| format!("geometry-{visualizer_mode}"))
}
