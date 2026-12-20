#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![recursion_limit = "512"]

mod support;

use std::fs;
use std::path::Path;

use folia_core::{AnimationIntensity, AudioQuality, Repeat, RoomOutput, SceneId, SceneQuality};
use folia_store::{
    ChromeVisibilityMode, FontStyle, FrameRate, GridCardStyle, GridSlideTarget, HifiDsdMode, HomeTab, PlaybackEntryView,
    LocalLyricFormat, LocalLyricsPriority, PonderHintVisibility, RemoteBackground, RemoteSource, ScratchpadHandleStyle,
    SubtitleContentMode, SubtitleLayout, TitlebarSide, TrackPillMode, TransitionMode, WallForm, WallLook, WebObsThemeMode,
};
use folia_importer::report::{ImportReport, ImportStatus};
use folia_importer::sessions::MemorySessionSink;
use folia_importer::{apply_import, import_profile, read_profile, ApplyMode, ImportOptions, MARKER_FILE};
use serde_json::json;
use support::{write_local_storage_values, write_local_storage, LsOp};

fn write_config(profile: &Path, value: serde_json::Value) {
    fs::write(profile.join("config.json"), serde_json::to_string_pretty(&value).unwrap()).unwrap();
}

fn write_mod_system(profile: &Path, value: serde_json::Value) {
    fs::write(profile.join("mod-system.json"), serde_json::to_string_pretty(&value).unwrap()).unwrap();
}

fn find<'a>(report: &'a ImportReport, area: &str, key: &str) -> Option<&'a folia_importer::report::ReportEntry> {
    report.entries.iter().find(|entry| entry.area == area && entry.key == key)
}

fn assert_imported(report: &ImportReport, area: &str, key: &str, target_contains: &str) {
    let entry = find(report, area, key).unwrap_or_else(|| panic!("missing report entry {area}/{key}"));
    assert_eq!(entry.status, ImportStatus::Imported, "expected imported {area}/{key}");
    assert!(
        entry.target.as_deref().is_some_and(|target| target.contains(target_contains)),
        "unexpected target for {area}/{key}: {:?}",
        entry.target
    );
}

fn assert_skipped(report: &ImportReport, area: &str, key: &str) {
    let entry = find(report, area, key).unwrap_or_else(|| panic!("missing report entry {area}/{key}"));
    assert_eq!(entry.status, ImportStatus::Skipped, "expected skipped {area}/{key}");
}

#[test]
fn main_config_maps_settings_and_never_reports_values() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path();
    let cache = dir.path().join("cache-dir");
    let config = json!({
        "APP_LOCALE": "zh-CN",
        "UPDATE_CHANNEL": "beta",
        "ENABLE_UPDATE_CHECK": false,
        "ENABLE_AUTO_UPDATE": true,
        "BACKGROUND_THROTTLING": true,
        "CLOSE_TO_TRAY": true,
        "MINIMIZE_TO_TRAY": true,
        "HIDE_TASKBAR_ICON": true,
        "MAIN_WINDOW_ALWAYS_ON_TOP": true,
        "TRANSPARENT_PLAYER_BACKGROUND": true,
        "USE_NATIVE_MAC_TRAFFIC_LIGHTS": true,
        "VOICE_INPUT_PAUSE_ENABLED": true,
        "PREVENT_DISPLAY_SLEEP_DURING_PLAYBACK": true,
        "MOD_SYSTEM_ENABLED": false,
        "MOD_COMMUNITY_ENABLED": true,
        "DISCORD_RICH_PRESENCE_ENABLED": true,
        "GPU_PREFERENCE": "low-power",
        "CACHE_DIRECTORY": cache.to_string_lossy(),
        "MODELS_DIRECTORY": "C:/models",
        "NATIVE_SMTC": true,
        "OBS_BROWSER_SOURCE_ENABLED": true,
        "OBS_BROWSER_SOURCE_PORT": 32108,
        "OBS_BROWSER_SOURCE_TOKEN": "synthetic-obs-token",
        "STAGE_MODE_ENABLED": true,
        "STAGE_MODE_SOURCE": "playercap",
        "STAGE_API_TOKEN": "synthetic-stage-token",
        "STAGE_API_PORT": 32107,
        "LYRIC_API_ENABLED": true,
        "enable_player_page_native_blur": true,
        "wallpaper_mode": true,
        "wallpaper_entry_confirmed": true,
        "wallpaper_forward_mouse": false,
        "wallpaper_mac_autohide_dock": false,
        "wallpaper_windows_failure_count": 2,
        "wallpaper_windows_attach_mode": "raised",
        "wallpaper_display": {
            "id": 7,
            "bounds": {"x": 0, "y": 0, "width": 1920, "height": 1080},
            "label": "Display 7"
        },
        "wallpaper_mac_accessibility_asked": true,
        "wallpaper_zguard": "x",
        "WINDOW_BOUNDS": {"x": 10, "y": 20, "width": 1280, "height": 800},
        "WINDOW_IS_MAXIMIZED": true,
        "REMOTE_CONTROL_ALWAYS_ON_TOP": false,
        "REMOTE_CONTROL_CLICK_THROUGH": true,
        "REMOTE_CONTROL_EXPAND_COVER": false,
        "REMOTE_CONTROL_HIDE_TITLEBAR": true,
        "REMOTE_CONTROL_SKIP_TASKBAR": true,
        "REMOTE_CONTROL_TEXT_SHADE": true,
        "REMOTE_CONTROL_WINDOW_POSITION": {"x": 11, "y": 22},
        "AI_PROVIDER": "gemini",
        "AI_PROVIDER_PRESET": "gemini",
        "GEMINI_API_MODEL": "models/gemini-test",
        "GEMINI_API_KEY": "synthetic-gemini-secret",
        "OPENAI_API_KEY": "synthetic-openai-secret",
        "OPENAI_API_KEY_ENDPOINT": "synthetic-endpoint-secret",
        "OPENAI_API_STREAM": true,
        "OPENAI_API_TEMPERATURE": 0.4,
        "USE_SYSTEM_PROXY_FOR_AI": true,
        "SPOTIFY_SESSION_V1": "not-a-json-object",
        "debug_runtime_log_enabled": true,
        "debug_runtime_log_mode": "overwrite",
        "debug_console_capture_enabled": false,
        "debug_memory_monitor_enabled": true,
        "debug_memory_log_enabled": true,
        "debug_memory_log_mode": "append",
        "debug_memory_interval_ms": 5000
    });
    write_config(profile, config);
    // A mirrored renderer value must lose to the main-process value.
    write_local_storage_values(profile, "http://localhost:3000", &[("gpu_preference", "auto"), ("close_to_tray", "false")]).unwrap();

    let import = read_profile(profile, &ImportOptions::default()).unwrap();
    let s = &import.settings;
    assert_eq!(s.general.language.resolve(None), folia_core::Language::ZhCn);
    assert_eq!(s.general.update_channel, "beta");
    assert!(!s.general.auto_check_update);
    assert!(s.graphics.background_throttling);
    assert_eq!(s.graphics.gpu_preference, folia_store::GpuPreference::LowPower);
    assert!(s.graphics.enable_player_page_native_blur);
    assert!(s.desktop.close_to_tray);
    assert!(s.desktop.minimize_to_tray);
    assert!(s.desktop.hide_taskbar_icon);
    assert!(s.desktop.main_always_on_top);
    assert!(s.desktop.use_native_mac_traffic_lights);
    assert!(s.desktop.voice_input_pause);
    assert!(s.desktop.keep_screen_awake);
    assert!(!s.desktop.mod_system_enabled);
    assert!(s.desktop.mod_community_enabled);
    assert_eq!(s.storage.cache_directory.as_deref(), Some(cache.as_path()));
    assert!(s.obs.browser_source_enabled);
    assert_eq!(s.obs.browser_source_port, 32108);
    assert_eq!(s.obs.browser_source_token.as_deref(), Some("synthetic-obs-token"));
    assert!(s.stage.mode_enabled);
    assert_eq!(s.stage.mode_source.as_deref(), Some("playercap"));
    assert_eq!(s.stage.api_token.as_deref(), Some("synthetic-stage-token"));
    assert_eq!(s.stage.api_port, 32107);
    assert!(s.lyrics.lyric_api_enabled);
    assert!(s.theme.transparent_player_background);
    assert!(s.desktop.wallpaper_mode);
    assert!(s.desktop.wallpaper_entry_confirmed);
    assert!(!s.desktop.wallpaper_forward_mouse);
    assert!(!s.desktop.wallpaper_mac_autohide_dock);
    assert_eq!(s.desktop.wallpaper_windows_failure_count, 2);
    assert_eq!(s.desktop.wallpaper_windows_attach_mode, "raised");
    let display = s.desktop.wallpaper_display.as_ref().unwrap();
    assert_eq!(display.id, 7);
    assert_eq!(display.label, "Display 7");
    assert_eq!(display.bounds.width, 1920);
    let placement = s.desktop.window_placement.unwrap();
    assert_eq!((placement.x, placement.y, placement.width, placement.height), (10, 20, 1280, 800));
    assert!(placement.maximized);
    assert!(!s.remote.always_on_top);
    assert!(s.remote.click_through);
    assert!(!s.remote.appearance.expand_cover);
    assert!(s.remote.appearance.hide_titlebar);
    assert!(s.remote.hide_taskbar_icon);
    assert!(s.remote.appearance.text_shade);
    assert_eq!(s.remote.position, Some([11, 22]));
    assert_eq!(s.ai.protocol, folia_store::AiProtocol::Gemini);
    assert_eq!(s.ai.model, "gemini-test");
    assert_eq!(s.ai.endpoint, "https://generativelanguage.googleapis.com/v1beta");
    assert!((s.ai.temperature - 0.4).abs() < 0.0001);
    assert!(s.ai.use_system_proxy);
    assert!(s.developer.runtime_log_enabled);
    assert_eq!(s.developer.runtime_log_mode, folia_store::LogMode::Overwrite);
    assert!(!s.developer.console_capture_enabled);
    assert!(s.developer.memory_monitor_enabled);
    assert!(s.developer.memory_log_enabled);
    assert_eq!(s.developer.memory_log_mode, folia_store::LogMode::Append);
    assert_eq!(s.developer.memory_interval_ms, 5000);

    assert_imported(&import.report, "config.json", "APP_LOCALE", "general.language");
    assert_imported(&import.report, "config.json", "WINDOW_BOUNDS", "desktop.window_placement");
    assert_imported(&import.report, "config.json", "WINDOW_IS_MAXIMIZED", "desktop.window_placement.maximized");
    assert_imported(&import.report, "config.json", "STAGE_API_TOKEN", "stage.api_token");
    assert_imported(&import.report, "config.json", "AI_PROVIDER", "ai.protocol");
    assert_skipped(&import.report, "config.json", "GEMINI_API_KEY");
    assert_skipped(&import.report, "config.json", "OPENAI_API_KEY");
    assert_skipped(&import.report, "config.json", "ENABLE_AUTO_UPDATE");
    assert_skipped(&import.report, "config.json", "MODELS_DIRECTORY");
    assert_skipped(&import.report, "config.json", "DISCORD_RICH_PRESENCE_ENABLED");
    assert_imported(&import.report, "localStorage", "gpu_preference", "graphics.gpu_preference");
    // The renderer mirror says auto but the main-process value wins in the final struct.
    assert_eq!(s.graphics.gpu_preference, folia_store::GpuPreference::LowPower);
    assert!(s.desktop.close_to_tray);

    let serialized_report = serde_json::to_string(&import.report).unwrap();
    for secret in [
        "synthetic-obs-token",
        "synthetic-stage-token",
        "synthetic-gemini-secret",
        "synthetic-openai-secret",
        "synthetic-endpoint-secret",
    ] {
        assert!(!serialized_report.contains(secret), "report leaked a secret value");
    }
}

#[test]
fn ai_openai_protocol_inferred_from_url_and_model_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path();
    write_config(
        profile,
        json!({
            "AI_PROVIDER": "openai",
            "AI_PROVIDER_PRESET": "deepseek",
            "OPENAI_API_URL": "https://api.deepseek.com/v1/chat/completions",
            "OPENAI_API_MODEL": "",
            "OPENAI_API_TEMPERATURE": 0.9,
            "GEMINI_API_MODEL": "models/gemini-other"
        }),
    );
    let import = read_profile(profile, &ImportOptions::default()).unwrap();
    assert_eq!(import.settings.ai.protocol, folia_store::AiProtocol::Openai);
    assert_eq!(import.settings.ai.endpoint, "https://api.deepseek.com/v1/chat/completions");
    assert_eq!(import.settings.ai.model, "deepseek-flash");
    assert!((import.settings.ai.temperature - 0.9).abs() < 0.0001);

    let dir2 = tempfile::tempdir().unwrap();
    write_config(
        dir2.path(),
        json!({
            "AI_PROVIDER": "openai",
            "OPENAI_API_URL": "https://api.anthropic.com/v1",
            "OPENAI_API_MODEL": ""
        }),
    );
    let import2 = read_profile(dir2.path(), &ImportOptions::default()).unwrap();
    assert_eq!(import2.settings.ai.protocol, folia_store::AiProtocol::Anthropic);
    assert_eq!(import2.settings.ai.model, "");
    assert_skipped(&import2.report, "config.json", "OPENAI_API_MODEL");
}

#[test]
fn mod_system_maps_states_claims_overrides_and_onboarding() {
    let dir = tempfile::tempdir().unwrap();
    write_mod_system(
        dir.path(),
        json!({
            "mods": {
                "sourceStates": {"qq": "enabled", "kugou": "matching", "spotify": "disabled", "bad": "other", "num": 1},
                "sourceClaims": {"netease": "folium.netease"},
                "overriddenBuiltins": {"qq": "user.qq"},
                "sourcesOnboarding": "done",
                "sourcePartitions": ["persist:x"],
                "unknownKey": true
            }
        }),
    );
    let import = read_profile(dir.path(), &ImportOptions::default()).unwrap();
    let mods = &import.settings.mods;
    assert_eq!(mods.source_states.get("qq").map(String::as_str), Some("enabled"));
    assert_eq!(mods.source_states.get("kugou").map(String::as_str), Some("matching"));
    assert_eq!(mods.source_states.get("spotify").map(String::as_str), Some("disabled"));
    assert!(!mods.source_states.contains_key("bad"));
    assert_eq!(mods.source_claims.get("netease").map(String::as_str), Some("folium.netease"));
    assert_eq!(mods.overridden_builtins.get("qq").map(String::as_str), Some("user.qq"));
    assert_eq!(mods.sources_onboarding.as_deref(), Some("done"));
    assert_imported(&import.report, "mod-system.json", "mods.sourceStates", "mods.source_states");
    assert_skipped(&import.report, "mod-system.json", "mods.sourceStates.bad");
    assert_skipped(&import.report, "mod-system.json", "mods.sourcePartitions");
    assert_skipped(&import.report, "mod-system.json", "mods.unknownKey");
}

#[test]
fn local_storage_theme_and_typography_mapping() {
    let dir = tempfile::tempdir().unwrap();
    let dual = json!({
        "light": {
            "name": "Light Custom",
            "backgroundColor": "#f5f5f4",
            "primaryColor": "#1c1917",
            "accentColor": "#ea580c",
            "secondaryColor": "#44403c",
            "wordColors": [{"word": "hello", "color": "#ff0000"}],
            "lyricsIcons": ["heart"],
            "description": "light side"
        },
        "dark": {
            "name": "Dark Custom",
            "backgroundColor": "#09090b",
            "primaryColor": "#f4f4f5",
            "accentColor": "#f4f4f5",
            "secondaryColor": "#71717a",
            "wordColors": [],
            "lyricsIcons": [],
            "description": "dark side"
        }
    });
    let dual_text = dual.to_string();
    let values = vec![
        ("custom_dual_theme", dual_text.as_str()),
        ("custom_theme_preferred", "true"),
        ("last_applied_theme_pointer", "custom"),
        ("theme_animation_intensity", "chaotic"),
        ("follow_system_theme", "true"),
        ("default_theme_daylight", "false"),
        ("use_cover_color_bg", "true"),
        ("static_mode", "true"),
        ("disable_home_dynamic_background", "true"),
        ("enable_home_dynamic_background", "false"),
        ("enable_player_page_native_blur", "true"),
        ("visualizer_mode", "cadenza"),
        ("random_visualizer_mode_per_song", "true"),
        ("random_visualizer_modes", r#"["classic","fume"]"#),
        ("visualizer_background_mode", "fume"),
        ("disable_visualizer_vignette", "true"),
        ("disable_visualizer_geometric_background", "true"),
        ("background_opacity", "0.65"),
        ("visualizer_opacity", "0.5"),
        ("visualizer_frame_rate", "90"),
        ("visualizer_glow_blur_quantize", "true"),
        ("lyric_render_quality", r#"{"scale":1.5,"antialias":"on"}"#),
        ("reduce_motion_follow_system", "true"),
        ("reduce_motion_lattice", "true"),
        ("reduce_motion_transitionOverlay", "true"),
        ("reduce_motion_collectionMorph", "true"),
        ("reduce_motion_monetBackground", "true"),
        ("reduce_motion_uiMicroMotion", "true"),
        ("reduce_motion_settingsScroll", "true"),
        ("lyrics_font_scale", "1.2"),
        ("lyrics_font_style", "serif"),
        ("lyrics_custom_font", r#"{"source":"system","family":"Test Serif"}"#),
        ("lyrics_font_fallback_families", r#"["Inter","Noto Sans"]"#),
        ("lyrics_font_weight", "750"),
        ("subtitle_content_mode", "both"),
        ("show_subtitle_translation", "true"),
        ("hide_player_translation_subtitle", "true"),
        ("subtitle_overlay_layout", "translation+romanization"),
        ("subtitle_overlay_opacity", "0.75"),
        ("subtitle_overlay_background", "false"),
        ("subtitle_upcoming_lyrics_blur", "false"),
        ("show_harmony_subtitle", "false"),
        ("harmony_subtitle_background", "false"),
        ("subtitle_font_inherits_lyrics", "false"),
        ("subtitle_font_scale", "1.1"),
        ("subtitle_font_style", "mono"),
        ("subtitle_font_family", "Test Subtitle"),
        ("subtitle_font_fallback_families", "Fallback A, Fallback B"),
        ("subtitle_font_weight", "600"),
    ];
    write_local_storage_values(dir.path(), "http://localhost:3000", &values).unwrap();
    let import = read_profile(dir.path(), &ImportOptions::default()).unwrap();
    let appearance = &import.settings.appearance;
    assert_eq!(import.settings.theme.source, folia_store::ThemeSource::Custom);
    let dual_theme = import.settings.theme.custom_dual_theme.as_ref().unwrap();
    assert_eq!(dual_theme.light.name, "Light Custom");
    assert_eq!(dual_theme.light.background, folia_core::Rgb { r: 0xf5, g: 0xf5, b: 0xf4 });
    assert_eq!(dual_theme.dark.accent, folia_core::Rgb { r: 0xf4, g: 0xf4, b: 0xf5 });
    assert_eq!(dual_theme.light.word_colors, vec![folia_core::WordColor { word: "hello".into(), color: "#ff0000".into() }]);
    assert_eq!(dual_theme.light.lyrics_icons, vec!["heart".to_string()]);
    assert_eq!(dual_theme.light.description.as_deref(), Some("light side"));
    assert!(import.settings.song_theme.prefer_custom);
    assert!(!import.settings.song_theme.auto_switch);
    assert!(!import.settings.song_theme.auto_generate);
    assert_eq!(appearance.animation_intensity, AnimationIntensity::Chaotic);
    assert!(appearance.follow_system_theme);
    assert_eq!(appearance.theme, folia_store::ThemeMode::Dark);
    assert!(appearance.use_cover_color_bg);
    assert!(import.settings.graphics.static_mode);
    assert!(import.settings.graphics.disable_home_dynamic_background);
    assert!(import.settings.graphics.enable_player_page_native_blur);
    assert_eq!(appearance.visualizer, "cadenza");
    assert!(appearance.visualizer_random_per_song);
    assert_eq!(appearance.visualizer_random_modes, vec!["classic".to_string(), "fume".to_string()]);
    assert_eq!(appearance.visualizer_background_mode.as_deref(), Some("fume"));
    assert!(appearance.disable_visualizer_vignette);
    assert!(appearance.disable_visualizer_geometric_background);
    assert!((appearance.cover_background_opacity - 0.65).abs() < 0.001);
    assert!((appearance.visualizer_opacity - 0.5).abs() < 0.001);
    assert_eq!(appearance.frame_rate, FrameRate::Fps90);
    assert!(import.settings.graphics.glow_blur_quantize);
    assert_eq!(import.settings.graphics.lyric_render_quality.scale, 1.5);
    assert_eq!(import.settings.graphics.lyric_render_quality.antialias, folia_core::LyricAntialias::On);
    let motion = import.settings.graphics.motion;
    assert!(motion.follow_system && motion.lattice && motion.transition_overlay && motion.collection_morph && motion.monet_background && motion.ui_micro_motion && motion.settings_scroll);
    assert!((appearance.lyrics_font_scale - 1.2).abs() < 0.001);
    assert_eq!(appearance.lyrics_font.style, FontStyle::Custom);
    assert_eq!(appearance.lyrics_font.family.as_deref(), Some("Test Serif"));
    assert_eq!(appearance.lyrics_font.fallback, vec!["Inter".to_string(), "Noto Sans".to_string()]);
    assert_eq!(appearance.lyrics_font.weight, Some(750));
    let subtitle = &appearance.subtitle;
    assert_eq!(subtitle.content_mode, SubtitleContentMode::Both);
    assert!(subtitle.hide_translation);
    assert_eq!(subtitle.layout, SubtitleLayout::parse("translation+romanization").unwrap());
    assert!((subtitle.opacity - 0.75).abs() < 0.001);
    assert!(!subtitle.background);
    assert!(!subtitle.upcoming_blur);
    assert!(!subtitle.show_harmony);
    assert!(!subtitle.harmony_background);
    assert!(!subtitle.font_inherits_lyrics);
    assert!((subtitle.font_scale - 1.1).abs() < 0.001);
    assert_eq!(subtitle.font.style, FontStyle::Mono);
    assert_eq!(subtitle.font.family.as_deref(), Some("Test Subtitle"));
    assert_eq!(subtitle.font.fallback, vec!["Fallback A".to_string(), "Fallback B".to_string()]);
    assert_eq!(subtitle.font.weight, Some(600));

    assert_imported(&import.report, "localStorage", "custom_dual_theme", "theme.custom_dual_theme");
    assert_imported(&import.report, "localStorage", "lyrics_custom_font", "appearance.lyrics_font.family");
    assert_imported(&import.report, "localStorage", "subtitle_overlay_layout", "appearance.subtitle.layout");
    assert_imported(&import.report, "localStorage", "lyric_render_quality", "graphics.lyric_render_quality");
    assert_skipped(&import.report, "localStorage", "enable_home_dynamic_background");
    assert_skipped(&import.report, "localStorage", "show_subtitle_translation");
}

#[test]
fn local_storage_lyrics_and_offsets_mapping() {
    let dir = tempfile::tempdir().unwrap();
    let rules = r#"[{"id":"rule-1","on":true,"shape":"written","text":"foo"}]"#;
    let offsets = r#"{"local:5":250,"netease:abc":-500,"zero":0,"huge":40000}"#;
    let values = vec![
        ("auto_use_best_lyric", "false"),
        ("lyrics_keep_provider_word_timing", "false"),
        ("lyrics_auto_ai_segmentation", "true"),
        ("local_lyrics_priority", "online"),
        ("local_lyric_format_order", r#"["vtt","lrc","bogus"]"#),
        ("global_lyric_timeline_offset_ms", "3000"),
        ("preferred_alternative_lyric_source_v2", "amll"),
        ("lyrics_staff_policy", "hide"),
        ("lyrics_staff_absorb_mode", "both"),
        ("lyrics_staff_min_dwell", "2.5"),
        ("lyrics_staff_pattern", "ignored"),
        ("lyric_fallback_enabled", "true"),
        ("lyrics_filter_rules", rules),
        ("lyrics_filter_pattern", "shadowed"),
        ("lyrics_filter_enabled", "false"),
        ("lyric_timeline_offsets", offsets),
    ];
    write_local_storage_values(dir.path(), "http://localhost:3000", &values).unwrap();
    let import = read_profile(dir.path(), &ImportOptions::default()).unwrap();
    let lyrics = &import.settings.lyrics;
    assert!(!lyrics.auto_use_best_lyric);
    assert!(!lyrics.keep_provider_word_timing);
    assert!(lyrics.auto_ai_segmentation);
    assert_eq!(lyrics.local_priority, LocalLyricsPriority::Online);
    assert_eq!(
        lyrics.local_format_order,
        vec![
            LocalLyricFormat::Vtt,
            LocalLyricFormat::Lrc,
            LocalLyricFormat::Ttml,
            LocalLyricFormat::Qrc,
            LocalLyricFormat::Yrc,
            LocalLyricFormat::Krc,
        ]
    );
    assert_eq!(lyrics.global_timeline_offset_ms, 2000);
    assert_eq!(lyrics.preferred_alternative_source, "amll");
    assert_eq!(lyrics.staff_policy, "hide");
    assert_eq!(lyrics.staff_absorb_mode, "both");
    assert!((lyrics.staff_min_dwell_seconds - 2.5).abs() < 0.001);
    assert_eq!(lyrics.filter_rules_json, rules);
    assert!(import.settings.lyric_offsets.tracks.is_empty());
    let queued = &import.deferred.lyric_offsets;
    assert_eq!(queued.len(), 2);
    assert_eq!(queued.iter().find(|offset| offset.electron_key == "local:5").map(|offset| offset.seconds), Some(0.25));
    assert_eq!(queued.iter().find(|offset| offset.electron_key == "netease:abc").map(|offset| offset.seconds), Some(-0.5));
    assert!(!queued.iter().any(|offset| offset.electron_key == "zero" || offset.electron_key == "huge"));
    assert_imported(&import.report, "localStorage", "lyric_timeline_offsets", "lyric_offsets.tracks");
    assert_imported(&import.report, "localStorage", "lyrics_filter_rules", "lyrics.filter_rules_json");
    assert_skipped(&import.report, "localStorage", "lyrics_staff_pattern");
    assert_skipped(&import.report, "localStorage", "lyric_fallback_enabled");
    assert_skipped(&import.report, "localStorage", "lyrics_filter_pattern");
    assert_skipped(&import.report, "localStorage", "lyrics_filter_enabled");

    // Legacy lyric filter expression becomes a written rule.
    let dir2 = tempfile::tempdir().unwrap();
    write_local_storage_values(
        dir2.path(),
        "http://localhost:3000",
        &[("lyrics_filter_pattern", "copyright"), ("lyrics_filter_enabled", "false"), ("preferred_alternative_lyric_source", "kugou")],
    )
    .unwrap();
    let import2 = read_profile(dir2.path(), &ImportOptions::default()).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&import2.settings.lyrics.filter_rules_json).unwrap();
    assert_eq!(parsed[0]["id"], "legacy");
    assert_eq!(parsed[0]["on"], false);
    assert_eq!(parsed[0]["shape"], "written");
    assert_eq!(parsed[0]["text"], "copyright");
    assert_eq!(import2.settings.lyrics.preferred_alternative_source, "kugou");
    assert_imported(&import2.report, "localStorage", "lyrics_filter_pattern", "lyrics.filter_rules_json");
}

#[test]
fn local_storage_playback_audio_and_hifi_mapping() {
    let dir = tempfile::tempdir().unwrap();
    let effects = r#"{"highpass":100,"lowpass":8000,"drive":0.5,"crush":0.1,"wow":0.2,"noise":0.3,"width":1.2,"space":0.4,"punch":0.6}"#;
    let gains = r#"[1,2,3,4,5,6,7,8,9,10]"#;
    let eq = format!(
        r#"{{"enabled":true,"gains":{gains},"preset":"custom1","effects":{effects},"customSlots":[{{"gains":{gains},"effects":{effects}}},{{"gains":{gains},"effects":{effects}}}]}}"#
    );
    let curve = format!(
        r#"{{"v":1,"modId":"mod.eq","modName":"EQ Mod","gains":{gains},"base":{{"preset":"custom1","gains":{gains},"effects":{effects}}}}}"#
    );
    let values = vec![
        ("local_replaygain_mode", "album"),
        ("audio_equalizer_settings", eq.as_str()),
        ("folia_audio_equalizer_mod_curve", curve.as_str()),
        ("folia_automix_enabled", "true"),
        ("folia_crossfade_max_sec", "20"),
        ("folia_transition_mode", "automix"),
        ("folia_transition_performance", "true"),
        ("folia_transition_animation", "true"),
        ("folia_transition_animation_card", "false"),
        ("folia_stem_mixer_enabled", "true"),
        ("folia_stem_mixer_gains", "[0.5,1,1.5,2.5]"),
        ("default_audio_quality", "exhigh"),
        ("queue_add_behavior", "next"),
        ("folia_auto_skip_unplayable", "true"),
        ("folia_auto_play_on_launch", "true"),
        ("folia_enable_transcode_fallback", "true"),
        ("folia_playback_fade_enabled", "false"),
        ("folia_shuffle_round_no_repeat", "true"),
        ("folia_netease_scrobble", "true"),
        ("folia_playback_report:kugou", "true"),
        ("folia_playback_report:qq", "false"),
        ("folia_hifi_enabled", "true"),
        ("folia_hifi_exclusive", "false"),
        ("folia_hifi_software_volume", "true"),
        ("folia_hifi_navidrome", "false"),
        ("folia_hifi_volume_confirmed", "true"),
        ("folia_hifi_mpv_path", "C:/mpv/mpv.exe"),
        ("folia_hifi_audio_device", "wasapi/test"),
        ("folia_hifi_audio_device_label", "Speakers (Test)"),
        ("folia_hifi_dsd_mode", "dop"),
        ("player_loop_mode", "all"),
        ("player_volume", "0.6"),
        ("player_is_muted", "true"),
        ("sleep_timer_hours", "2"),
        ("sleep_timer_minutes", "15"),
        ("playback_entry_view", "lattice"),
        ("playback_entry_view_chosen", "lattice"),
        ("audio_output_device_label", "Speakers (CPAL)"),
        ("audio_output_device_id", "chromium-sink-id"),
        ("folia_track_click_filtered_queue", "true"),
    ];
    write_local_storage_values(dir.path(), "http://localhost:3000", &values).unwrap();
    let import = read_profile(dir.path(), &ImportOptions::default()).unwrap();
    let audio = &import.settings.audio;
    assert_eq!(audio.replay_gain_mode, folia_store::ReplayGainMode::Album);
    assert!(audio.equalizer.enabled);
    assert_eq!(audio.equalizer.preset, "custom1");
    assert_eq!(audio.equalizer.gains, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0]);
    assert!((audio.equalizer.effects.drive - 0.5).abs() < 0.001);
    let curve = audio.equalizer.mod_curve.as_ref().unwrap();
    assert_eq!(curve.mod_id, "mod.eq");
    assert_eq!(curve.mod_name, "EQ Mod");
    assert_eq!(curve.gains, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0]);
    assert!(audio.automix.enabled);
    assert_eq!(audio.automix.duration_seconds, 12.0);
    assert_eq!(audio.transition_mode, TransitionMode::Automix);
    assert!(audio.transition_performance);
    assert!(audio.transition_animation_ring);
    assert!(!audio.transition_animation_card);
    assert!(audio.stem_mixer.enabled);
    assert_eq!(audio.stem_mixer.gains, [0.5, 1.0, 1.5, 2.0]);
    assert_eq!(audio.output_device, "Speakers (CPAL)");
    let playback = &import.settings.playback;
    assert_eq!(playback.audio_quality, AudioQuality::High);
    assert_eq!(playback.queue_add_behavior, folia_store::QueueAddBehavior::Next);
    assert!(playback.auto_skip_unplayable);
    assert!(playback.auto_play_on_launch);
    assert!(playback.transcode_fallback);
    assert!(!playback.playback_fade_enabled);
    assert!(playback.shuffle_round_no_repeat);
    assert!(playback.netease_scrobble_enabled);
    assert_eq!(playback.playback_report_enabled.get("netease"), Some(&true));
    assert_eq!(playback.playback_report_enabled.get("kugou"), Some(&true));
    assert_eq!(playback.playback_report_enabled.get("qq"), Some(&false));
    assert_eq!(playback.repeat, Repeat::All);
    assert!((playback.volume - 0.6).abs() < 0.001);
    assert!(playback.muted);
    assert_eq!(playback.sleep_timer_hours, 2);
    assert_eq!(playback.sleep_timer_minutes, 15);
    assert_eq!(playback.entry_view, PlaybackEntryView::Lattice);
    let hifi = &import.settings.hifi;
    assert!(hifi.enabled);
    assert!(!hifi.exclusive);
    assert!(hifi.software_volume);
    assert!(!hifi.navidrome);
    assert!(hifi.volume_confirmed);
    assert_eq!(hifi.mpv_path, "C:/mpv/mpv.exe");
    assert_eq!(hifi.audio_device, "wasapi/test");
    assert_eq!(hifi.audio_device_label, "Speakers (Test)");
    assert_eq!(hifi.dsd_mode, HifiDsdMode::Dop);
    assert_imported(&import.report, "localStorage", "folia_audio_equalizer_mod_curve", "audio.audio_equalizer_settings.mod_curve");
    assert_imported(&import.report, "localStorage", "folia_stem_mixer_gains", "audio.stem_mixer.gains");
    assert_imported(&import.report, "localStorage", "folia_netease_scrobble", "playback.netease_scrobble_enabled");
    assert_skipped(&import.report, "localStorage", "audio_output_device_id");
    assert_skipped(&import.report, "localStorage", "playback_entry_view_chosen");
    assert_skipped(&import.report, "localStorage", "folia_track_click_filtered_queue");
}

#[test]
fn local_storage_player_and_stage_mapping() {
    let dir = tempfile::tempdir().unwrap();
    let values = vec![
        ("auto_hide_player_chrome", "false"),
        ("player_chrome_visibility_mode", "auto-hide"),
        ("player_chrome_hidden", "true"),
        ("player_bottom_bar_offset", "48.5"),
        ("player_control_slot_primary", "slot-a"),
        ("player_control_slot_secondary", "slot-b"),
        ("player_capsule_island", r#"["a","b"]"#),
        ("progress_bar_chorus_marker", "false"),
        ("hide_player_progress_bar", "true"),
        ("auto_hide_cursor_with_player_chrome", "false"),
        ("hide_cursor_when_idle", "true"),
        ("always_show_player_back_button", "true"),
        ("always_show_track_switch_buttons", "true"),
        ("always_show_main_window_titlebar", "true"),
        ("player_header_blur", "true"),
        ("transparent_player_background", "true"),
        ("hide_fullscreen_button", "true"),
        ("use_native_mac_fullscreen_button", "true"),
        ("use_native_mac_traffic_lights", "true"),
        ("window_titlebar_side", "left"),
        ("hide_player_right_panel_button", "true"),
        ("show_open_panel_close_button", "true"),
        ("video_layer_enabled", "true"),
        ("enable_now_playing_stage", "true"),
        ("enable_playercap_stage", "true"),
        ("playercap_host", "host:1234"),
        ("playercap_player", "player"),
        ("playercap_time_basis", "timestamp"),
        ("playercap_sticky", "false"),
        ("web_obs_theme_mode", "ai"),
        ("stage_track_pill_mode", "always"),
        ("stage_track_pill_timeout_sec", "100"),
        ("stage_track_pill_on_home", "true"),
        ("stage_track_pill_in_obs", "true"),
        ("stage_track_pill_position", r#"{"x":0.2,"y":0.8}"#),
        ("obs_keep_main_window_animation", "true"),
    ];
    write_local_storage_values(dir.path(), "http://localhost:3000", &values).unwrap();
    let import = read_profile(dir.path(), &ImportOptions::default()).unwrap();
    let player = &import.settings.player;
    assert!(!player.auto_hide_chrome);
    assert_eq!(player.chrome_visibility_mode, Some(ChromeVisibilityMode::AutoHide));
    assert!((player.bottom_bar_offset - 48.5).abs() < 0.001);
    assert_eq!(player.slot_primary.as_deref(), Some("slot-a"));
    assert_eq!(player.slot_secondary.as_deref(), Some("slot-b"));
    assert_eq!(player.capsule_island, Some(vec!["a".to_string(), "b".to_string()]));
    assert!(!player.chorus_marker);
    assert!(player.hide_progress_bar);
    assert!(!player.auto_hide_cursor_with_chrome);
    assert!(player.hide_cursor_when_idle);
    assert!(player.always_show_back_button);
    assert!(player.always_show_track_switch_buttons);
    assert!(player.always_show_main_window_titlebar);
    assert!(player.header_blur);
    assert!(import.settings.theme.transparent_player_background);
    assert!(import.settings.desktop.hide_fullscreen_button);
    assert!(import.settings.desktop.use_native_mac_fullscreen_button);
    assert!(import.settings.desktop.use_native_mac_traffic_lights);
    assert_eq!(import.settings.desktop.titlebar_side, TitlebarSide::Left);
    let stage = &import.settings.stage;
    assert!(stage.enable_now_playing_stage);
    assert!(stage.enable_playercap_stage);
    assert_eq!(stage.player_cap_host, "host:1234");
    assert_eq!(stage.player_cap_player, "player");
    assert_eq!(stage.player_cap_time_basis, folia_store::PlayerCapTimeBasis::Timestamp);
    assert!(!stage.player_cap_sticky);
    assert_eq!(stage.web_obs_theme_mode, WebObsThemeMode::Ai);
    assert_eq!(stage.track_pill_mode, TrackPillMode::Always);
    assert_eq!(stage.track_pill_timeout_sec, 60);
    assert!(stage.track_pill_on_home);
    assert!(stage.track_pill_in_obs);
    assert_eq!(stage.track_pill_position, Some(folia_store::CardPosition { x: 0.2, y: 0.8 }));
    assert!(stage.obs_keep_main_window_animation);
    assert_skipped(&import.report, "localStorage", "player_chrome_hidden");
    assert_skipped(&import.report, "localStorage", "hide_player_right_panel_button");
    assert_skipped(&import.report, "localStorage", "show_open_panel_close_button");
    assert_skipped(&import.report, "localStorage", "video_layer_enabled");
    assert_imported(&import.report, "localStorage", "stage_track_pill_position", "stage.track_pill_position");
}

#[test]
fn local_storage_home_lattice_and_scene_mapping() {
    let dir = tempfile::tempdir().unwrap();
    let scene_options = r#"{"cinema":{"quality":"high","viewpoint":"seat-a","values":{"houseLights":true,"curtainsOnPause":false}},"mod:x":{"quality":"low"}}"#;
    let values = vec![
        ("home_layout_style", "grid"),
        ("grid3d_card_style", "image"),
        ("remember_home_card_position", "false"),
        ("show_home_tab_folia", "false"),
        ("show_home_tab_playlist", "false"),
        ("show_home_tab_radio", "false"),
        ("show_home_tab_albums", "false"),
        ("show_home_tab_local", "false"),
        ("show_home_tab_explore", "false"),
        ("last_home_view_tab", "explore"),
        ("active_online_provider_id", "kugou"),
        ("wall_tools_queue_island_open", "true"),
        ("wall_randomize_on_entry", "true"),
        ("gridview_full_bleed_cover", "true"),
        ("gridview_square_cards", "true"),
        ("gridview_min_card_opacity", "0.5"),
        ("gridview_min_card_scale", "0.8"),
        ("library_wall_look", "partial"),
        ("library_wall_windows_per_block", "9"),
        ("library_wall_home_finite", "true"),
        ("library_wall_stack_edges", "false"),
        ("library_wall_collection_tilt", "false"),
        ("library_wall_backdrop_blur", "true"),
        ("library_wall_backdrop_lyrics", "true"),
        ("library_wall_seam_clear", "false"),
        ("library_wall_seam_direction", "x"),
        ("library_wall_seam_style", "x"),
        ("library_wall_home_wide_seam", "true"),
        ("library_suite", "grid"),
        ("library_suite_prompt_seen", "true"),
        ("folia.dailyRecommendations.mode", "x"),
        ("local_track_sort_field", "x"),
        ("local_track_sort_direction", "x"),
        ("lattice_vignette", "false"),
        ("lattice_auto_focus_on_song_change", "false"),
        ("lattice_lights_on", "false"),
        ("lattice_poster_tint_enabled", "true"),
        ("lattice_poster_tint_use_custom_color", "true"),
        ("lattice_poster_tint_color", "#A1B2C3"),
        ("lattice_poster_tint_intensity", "0.7"),
        ("lattice_badge_current_only", "true"),
        ("lattice_radio_hide_upcoming", "true"),
        ("lattice_wall_form", "radio"),
        ("scratchpad_show_handle", "false"),
        ("scratchpad_handle_position", "0.25"),
        ("scratchpad_handle_style", "dot"),
        ("scene_id", "cinema"),
        ("scene_options", scene_options),
        ("scene_room_sound", "true"),
        ("scene_room_output", "speakers"),
    ];
    write_local_storage_values(dir.path(), "http://localhost:3000", &values).unwrap();
    let import = read_profile(dir.path(), &ImportOptions::default()).unwrap();
    let s = &import.settings;
    assert_eq!(s.home.grid3d_card_style, GridCardStyle::Image);
    assert!(!s.home.remember_home_card_position);
    let tabs = &s.general.home_tabs_visibility;
    assert!(tabs.folia == false && tabs.playlist == false && tabs.radio == false && tabs.albums == false && tabs.local == false && tabs.explore == false);
    assert_eq!(s.general.home_tab, HomeTab::Explore);
    assert_eq!(s.general.online_provider.as_deref(), Some("kugou"));
    assert!(s.general.wall_tools_queue_island_open);
    assert!(s.lattice.queue_island_open);
    assert!(s.general.wall_randomize_on_entry);
    assert!(s.home.grid_view.full_bleed_cover);
    assert!(s.home.grid_view.square_cards);
    assert!((s.home.grid_view.min_card_opacity - 0.5).abs() < 0.001);
    assert!((s.home.grid_view.min_card_scale - 0.8).abs() < 0.001);
    assert_eq!(s.appearance.wall.look, WallLook::Partial);
    assert_eq!(s.appearance.wall.windows_per_block, 6);
    assert!(s.home.library_wall_home_finite);
    assert!(!s.home.library_wall_stack_edges);
    assert!(!s.home.library_wall_collection_tilt);
    assert!(s.appearance.wall.backdrop_blur);
    assert!(s.appearance.wall.backdrop_lyrics);
    assert!(!s.appearance.wall.seam_clear);
    assert_eq!(s.home.library_suite, "grid");
    assert!(!s.appearance.wall.vignette && !s.lattice.vignette);
    assert!(!s.appearance.wall.auto_focus && !s.lattice.auto_focus_on_song_change);
    assert!(!s.appearance.wall.lights_on && !s.lattice.lights_on);
    assert!(s.appearance.wall.tint && s.lattice.poster_tint_enabled);
    assert!(s.appearance.wall.custom_tint && s.lattice.poster_tint_use_custom_color);
    assert_eq!(s.appearance.wall.tint_color, folia_core::Rgb { r: 161, g: 178, b: 195 });
    assert_eq!(s.lattice.poster_tint_color, "#a1b2c3");
    assert!((s.appearance.wall.intensity - 0.7).abs() < 0.001);
    assert!((s.lattice.poster_tint_intensity - 0.7).abs() < 0.001);
    assert!(s.appearance.wall.badge_current_only && s.lattice.badge_current_only);
    assert!(s.appearance.wall.hide_upcoming && s.lattice.radio_hide_upcoming);
    assert_eq!(s.lattice.wall_form, WallForm::Radio);
    assert!(!s.home.scratchpad.show_handle);
    assert!((s.home.scratchpad.handle_position - 0.25).abs() < 0.001);
    assert_eq!(s.home.scratchpad.handle_style, ScratchpadHandleStyle::Dot);
    assert_eq!(s.scene.scene_id, Some(SceneId::Cinema));
    assert_eq!(s.scene.scene_options.cinema.quality, SceneQuality::High);
    assert_eq!(s.scene.scene_options.cinema.viewpoint.as_deref(), Some("seat-a"));
    assert!(s.scene.scene_options.cinema.house_lights);
    assert!(!s.scene.scene_options.cinema.curtains_on_pause);
    assert!(s.scene.scene_room_sound);
    assert_eq!(s.scene.scene_room_output, RoomOutput::Speakers);
    for skipped in [
        "home_layout_style",
        "library_wall_seam_direction",
        "library_wall_seam_style",
        "library_wall_home_wide_seam",
        "library_suite_prompt_seen",
        "folia.dailyRecommendations.mode",
        "local_track_sort_field",
        "local_track_sort_direction",
    ] {
        assert_skipped(&import.report, "localStorage", skipped);
    }
}

#[test]
fn local_storage_data_interaction_desktop_remote_and_tunings_mapping() {
    let dir = tempfile::tempdir().unwrap();
    let recent = json!({
        "qq:acct": [{
            "song": {
                "id": "song-1", "name": "Recent Online",
                "artists": [{"name": "Artist"}],
                "album": {"name": "Album"},
                "sourceRef": {"kind": "online", "providerId": "qq"}
            },
            "at": 1000, "heardAt": 2000, "days": [[10, 2]], "checked": true
        }, {
            "song": {"id": "uuid", "name": "Recent Local", "isLocal": true, "localRef": {"songId": "uuid"}},
            "at": 1500, "heardAt": 0, "days": []
        }],
        "kugou:acct": [{
            "song": {"id": "k1", "name": "Kugou Song", "sourceRef": {"kind": "online", "providerId": "kugou"}},
            "at": 3000, "heardAt": 0, "days": []
        }]
    });
    let scratchpad = json!({
        "version": 1,
        "entries": [{
            "key": "online:qq:scratch-1",
            "song": {"id": "scratch-1", "name": "Scratch Online", "artists": [{"name": "S"}], "album": {"name": "A"}, "sourceRef": {"kind": "online", "providerId": "qq"}},
            "addedAt": 500, "origin": {"label": "Album"}
        }, {
            "key": "local:uuid",
            "song": {"id": "uuid", "name": "Scratch Local", "isLocal": true, "localRef": {"songId": "uuid"}},
            "addedAt": 600
        }]
    });
    let bindings = json!([
        {"key": "p", "modifiers": ["shift", "alt"], "commandId": "playback-toggle"},
        {"key": "f5", "modifiers": ["control", "alt"], "commandId": "playback-prev"},
        {"key": null, "modifiers": [], "commandId": "playback-next"},
        {"key": "u", "modifiers": ["shift", "control", "alt"], "commandId": "playback-volume-up"},
        {"key": "m", "modifiers": ["control", "alt"], "commandId": "playback-mute"}
    ]);
    let hidden = json!({"local": ["a", "b"], "online:qq": ["x"]});
    let frequency = json!({"v": 1, "anchor": 1000000, "counts": {"cmd": 3.5, "zero": 0, "bounded": 50}});
    let remote_layout = "2|original+translation|translation+none";
    let hidden_text = hidden.to_string();
    let recent_text = recent.to_string();
    let scratchpad_text = scratchpad.to_string();
    let frequency_text = frequency.to_string();
    let bindings_text = bindings.to_string();
    let values = vec![
        ("hidden_grid_playlists", hidden_text.as_str()),
        ("folia_search_history_v1", r#"["one","two","One",""]"#),
        ("folia_recent_plays", recent_text.as_str()),
        ("folia_scratchpad_entries", scratchpad_text.as_str()),
        ("command_palette_frequency_v1", frequency_text.as_str()),
        ("command_palette_recent_functional_v1", r#"["a","b"]"#),
        ("command_palette_pinned_commands_v1", r#"["p1",null,"p3"]"#),
        ("ponder_hint_visibility", "always"),
        ("ponder_touch_button", "off"),
        ("folia_ponder_seen", "target1, target2"),
        ("folia_last_seen_ponder_onboarding_version", "2"),
        ("custom_shortcut_command", "cmd"),
        ("custom_shortcut_letter", "K"),
        ("grid_action_button_slide_target", "command-palette"),
        ("grid_command_palette_hotkey", "true"),
        ("queue_palette_keep_open", "true"),
        ("visualizer_picker_keep_open", "true"),
        ("global_shortcut_portal_enabled", "true"),
        ("global_shortcut_bindings", bindings_text.as_str()),
        ("minimize_to_tray", "true"),
        ("close_to_tray", "true"),
        ("hide_taskbar_icon", "true"),
        ("prevent_display_sleep_during_playback", "true"),
        ("voice_input_pause_enabled", "true"),
        ("background_throttling", "true"),
        ("wallpaper_mac_autohide_dock", "false"),
        ("wallpaper_entry_confirmed", "true"),
        ("wallpaper_mode", "true"),
        ("mod_system_enabled", "false"),
        ("open_player_on_launch", "true"),
        ("ui_zoom_enabled", "true"),
        ("ui_zoom_step", "125"),
        ("remote_control_skip_taskbar", "true"),
        ("remote_control_hide_titlebar", "true"),
        ("remote_control_click_through", "true"),
        ("remote_control_expand_cover", "false"),
        ("remote_control_text_shade", "true"),
        ("remote_background_mode", "transparent"),
        ("remote_control_lyric_layout", remote_layout),
        ("native_smtc", "true"),
        ("console_log_capture", "true"),
        ("folia.sources.matchOnly", r#"{"qq":true,"kugou":false}"#),
        ("folia_media_cache_limit_gb", "2.5"),
        ("enable_media_cache", "true"),
        ("folia_enable_media_cache", "true"),
        ("folia_cache_size", "4"),
        ("local_library_auto_scan", "false"),
        ("local_library_auto_match_lyrics", "false"),
        ("folia.personalFm.selection", "{}"),
        ("folia_folium_params_v1", "{}"),
        ("folia_mod_update_check", "1"),
        ("classic_tuning", r#"{"a":1,"b":true,"c":"x"}"#),
        ("cadenze_tuning", r#"{"old":1}"#),
        ("visualizer_smart_beat", r#"{"mode":"on","effects":{"nebbia.aquaBeat":{"on":false,"strength":1.5,"parts":{"x":0.5}}}}"#),
        ("url_background_list", r#"[{"id":"bg1","url":"https://example.com","note":"n"}]"#),
        ("url_background_selected_id", "bg1"),
        ("some_unknown_key", "x"),
    ];
    write_local_storage_values(dir.path(), "http://localhost:3000", &values).unwrap();
    let import = read_profile(dir.path(), &ImportOptions::default()).unwrap();
    let s = &import.settings;
    assert_eq!(s.hidden.scopes.get("local"), Some(&vec!["a".to_string(), "b".to_string()]));
    assert_eq!(s.hidden.scopes.get("online:qq"), Some(&vec!["x".to_string()]));
    assert_eq!(s.search.history, vec!["one".to_string(), "two".to_string()]);
    let scope = s.recent_plays.scopes.get("qq:acct").unwrap();
    assert_eq!(scope.len(), 1);
    assert_eq!(scope[0].key, "online:qq:song-1");
    assert_eq!(scope[0].title, "Recent Online");
    assert_eq!(scope[0].artist.as_deref(), Some("Artist"));
    assert_eq!(scope[0].album.as_deref(), Some("Album"));
    assert_eq!(scope[0].days, vec![(10, 2)]);
    assert!(scope[0].checked);
    assert_eq!(s.recent_plays.scopes.get("kugou:acct").unwrap()[0].key, "online:kugou:k1");
    assert_eq!(s.scratchpad.entries.len(), 1);
    assert_eq!(s.scratchpad.entries[0].key, "online:qq:scratch-1");
    assert_eq!(s.scratchpad.entries[0].song.title, "Scratch Online");
    assert_eq!(s.scratchpad.entries[0].added_at_ms, 500);
    assert_eq!(s.scratchpad.entries[0].origin_label.as_deref(), Some("Album"));
    assert_eq!(s.palette.commands.get("cmd").map(|entry| entry.count), Some(3.5));
    assert_eq!(s.palette.commands.get("bounded").map(|entry| entry.count), Some(32.0));
    assert_eq!(s.palette.frequency_anchor, 1000);
    assert_eq!(s.palette.recent, vec!["a".to_string(), "b".to_string()]);
    assert_eq!(s.interaction.pinned_commands, [Some("p1".into()), None, Some("p3".into())]);
    assert_eq!(s.ponder.hint_visibility, PonderHintVisibility::Always);
    assert!(!s.ponder.touch_button);
    assert_eq!(s.ponder.seen, vec!["target1".to_string(), "target2".to_string()]);
    assert_eq!(s.ponder.last_seen_onboarding_version.as_deref(), Some("2"));
    assert_eq!(s.interaction.custom_shortcut_command, "cmd");
    assert_eq!(s.interaction.custom_shortcut_letter, "k");
    assert_eq!(s.interaction.grid_slide_target, GridSlideTarget::CommandPalette);
    assert!(s.interaction.grid_palette_hotkey);
    assert!(s.interaction.queue_palette_keep_open);
    assert!(s.interaction.visualizer_picker_keep_open);
    assert_eq!(s.desktop.hotkeys.play_pause, "shift+alt+KeyP");
    assert_eq!(s.desktop.hotkeys.previous, "ctrl+alt+F5");
    assert_eq!(s.desktop.hotkeys.next, "");
    assert_eq!(s.desktop.hotkeys.volume_up, "shift+ctrl+alt+KeyU");
    assert_eq!(s.desktop.hotkeys.volume_down, "shift+alt+Minus");
    assert!(s.desktop.minimize_to_tray && s.desktop.close_to_tray && s.desktop.hide_taskbar_icon);
    assert!(s.desktop.keep_screen_awake && s.desktop.voice_input_pause);
    assert!(s.graphics.background_throttling);
    assert!(!s.desktop.wallpaper_mac_autohide_dock);
    assert!(s.desktop.wallpaper_entry_confirmed && s.desktop.wallpaper_mode);
    assert!(!s.desktop.mod_system_enabled);
    assert!(s.desktop.open_player_on_launch);
    assert!(s.desktop.ui_zoom_enabled);
    assert_eq!(s.desktop.ui_zoom_step, 125);
    assert!(s.remote.hide_taskbar_icon && s.remote.click_through);
    assert!(s.remote.appearance.hide_titlebar && !s.remote.appearance.expand_cover && s.remote.appearance.text_shade);
    assert_eq!(s.remote.appearance.background, RemoteBackground::Transparent);
    assert_eq!(s.remote.appearance.lyric_pairs, 2);
    assert_eq!(
        s.remote.appearance.lyric_rows,
        [RemoteSource::Original, RemoteSource::Translation, RemoteSource::Translation, RemoteSource::None]
    );
    assert_eq!(s.sources.match_only.get("qq"), Some(&true));
    assert_eq!(s.sources.match_only.get("kugou"), Some(&false));
    assert_eq!(s.storage.media_cache_limit_bytes, Some((2.5 * 1024.0 * 1024.0 * 1024.0) as u64));
    assert!(!s.home.local_library_auto_scan);
    let classic = s.visualizer.tables.get("classic_tuning").unwrap().as_table().unwrap();
    assert_eq!(classic.get("a").and_then(toml::Value::as_integer), Some(1));
    assert!(classic.get("b").and_then(toml::Value::as_bool).unwrap());
    assert!(s.visualizer.tables.contains_key("cadenza_tuning"));
    let smart_beat = s.visualizer.tables.get(folia_store::SMART_BEAT_KEY).unwrap().as_table().unwrap();
    assert_eq!(smart_beat.get("mode").and_then(toml::Value::as_str), Some("on"));
    assert_eq!(smart_beat.get("effects").and_then(toml::Value::as_table).and_then(|table| table.get("nebbia.aquaBeat")).and_then(toml::Value::as_table).and_then(|table| table.get("on")).and_then(toml::Value::as_bool), Some(false));
    assert!(s.visualizer.tables.get("url_background_list").unwrap().is_array());
    assert_eq!(s.visualizer.tables.get("url_background_selected_id").and_then(toml::Value::as_str), Some("bg1"));
    for skipped in [
        "folia_recent_plays/entries",
        "folia_scratchpad_entries/entries",
        "global_shortcut_portal_enabled",
        "global_shortcut_bindings[4]",
        "native_smtc",
        "console_log_capture",
        "enable_media_cache",
        "folia_enable_media_cache",
        "folia_cache_size",
        "local_library_auto_match_lyrics",
        "folia.personalFm.selection",
        "folia_folium_params_v1",
        "folia_mod_update_check",
        "some_unknown_key",
    ] {
        assert_skipped(&import.report, "localStorage", skipped);
    }
    assert_imported(&import.report, "localStorage", "folia_recent_plays", "recent_plays.scopes");
    assert_imported(&import.report, "localStorage", "folia_scratchpad_entries", "scratchpad.entries");
    assert_imported(&import.report, "localStorage", "command_palette_frequency_v1", "palette.commands");
    assert_imported(&import.report, "localStorage", "global_shortcut_bindings[0]", "desktop.hotkeys.play_pause");
    assert_imported(&import.report, "localStorage", "classic_tuning", "visualizer.tables.classic_tuning");
    assert_imported(&import.report, "localStorage", "visualizer_smart_beat", "visualizer.tables.visualizer_smart_beat");
    assert_imported(&import.report, "localStorage", "url_background_list", "visualizer.tables.url_background_list");
}

#[test]
fn local_storage_superseded_values_and_tombstones_use_current_state() {
    let dir = tempfile::tempdir().unwrap();
    let ops = [
        LsOp::Put("visualizer_opacity", "0.3"),
        LsOp::Put("visualizer_opacity", "0.8"),
        LsOp::Put("folia_ponder_seen", "old"),
        LsOp::Delete("folia_ponder_seen"),
    ];
    write_local_storage(dir.path(), "http://localhost:3000", &ops).unwrap();
    let import = read_profile(dir.path(), &ImportOptions::default()).unwrap();
    assert!((import.settings.appearance.visualizer_opacity - 0.8).abs() < 0.001);
    assert!(import.settings.ponder.seen.is_empty());
    assert!(find(&import.report, "localStorage", "folia_ponder_seen").is_none());
    assert_imported(&import.report, "localStorage", "visualizer_opacity", "appearance.visualizer_opacity");
}

#[test]
fn navidrome_and_provider_sessions_are_validated_and_secrets_stay_out_of_reports() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path();
    write_config(
        profile,
        json!({
            "SPOTIFY_SESSION_V1": r#"{"tokens":{"access_token":"synthetic-spotify-access","refresh_token":"synthetic-spotify-refresh","expires_at":1700000000000},"user":{"id":"user-1","nickname":"Listener","avatar_url":null,"premium":true}}"#,
            "YTM_WEB_SESSION_V1": r#"{"version":1,"cookie":"synthetic-cookie","sapisid":"synthetic-sapisid","userAgent":"synthetic-ua","user":{"name":"YT"},"storedAt":123}"#,
            "YTM_SESSION_V1": r#"{"version":2}"#,
            "KUGOU_API_SESSION_V2": r#"{"guid":"guid-1","mid":"mid-1","token":"synthetic-kugou-token","userid":"42","dfid":"dfid-1"}"#,
            "BODIAN_SESSION_V2": r#"{"device_id":"device-bodian","uid":"uid-1","token":"synthetic-bodian-token"}"#,
            "QISHUI_SESSION_V1": r#"{"device_id":"device-qishui","credential":{"ticket":"synthetic-ticket","guard_key":"key","guard_cert":"cert","guard_ts_sign":"sign","access_code":"code","open_id":"open","expires_at":1700000000000}}"#,
            "QQ_API_AUTH_SESSION_V1": r#"{}"#,
            "PROVIDER::legacy": "ignored",
            "provider:kugou:cookie": "synthetic-legacy-kugou-cookie",
            "fnmusic-config": "synthetic-fnmusic"
        }),
    );
    write_local_storage_values(
        profile,
        "http://localhost:3000",
        &[
            ("navidrome_config", r#"{"serverUrl":"https://nav.example","username":"navuser","passwordHash":"synthetic-nav-password"}"#),
            ("navidrome_enabled", "true"),
            ("navidrome_config_origin", "server"),
            ("navidrome_server_preset_dismissed", "true"),
            ("folia_navidrome_last_section", "artists"),
            ("navidrome_server_profile", r#"{"name":"cache"}"#),
        ],
    )
    .unwrap();
    let import = read_profile(profile, &ImportOptions::default()).unwrap();
    let nav = &import.settings.navidrome;
    assert!(nav.enabled);
    assert_eq!(nav.server_url, "https://nav.example");
    assert_eq!(nav.username, "navuser");
    assert_eq!(nav.config_origin, "server");
    assert!(nav.preset_dismissed);
    assert_eq!(nav.home_section, "artists");
    let providers: Vec<&str> = import.sessions.iter().map(|session| session.provider()).collect();
    assert!(providers.contains(&"spotify"));
    assert!(providers.contains(&"ytm"));
    assert!(providers.contains(&"kugou"));
    assert!(providers.contains(&"bodian"));
    assert!(providers.contains(&"qishui"));
    assert!(providers.contains(&"navidrome"));
    assert!(!providers.contains(&"qq"));
    // YTM_SESSION_V1 was lower priority than YTM_WEB_SESSION_V1.
    assert!(import.report.entries.iter().any(|entry| entry.area == "config.json" && entry.key == "YTM_SESSION_V1" && entry.status == ImportStatus::Skipped));
    assert_skipped(&import.report, "config.json", "QQ_API_AUTH_SESSION_V1");
    assert_skipped(&import.report, "config.json", "provider:kugou:cookie");
    assert_skipped(&import.report, "localStorage", "navidrome_server_profile");
    assert_imported(&import.report, "localStorage", "navidrome_config/session", "keyring:navidrome-session");

    let sink = MemorySessionSink::new();
    let config_dir = dir.path().join("rust-config");
    let data_dir = dir.path().join("rust-data");
    let outcome = apply_import(import.clone(), &config_dir, &data_dir, &config_dir.join(MARKER_FILE), &sink, ApplyMode::Cli).unwrap();
    assert!(outcome.marker_written);
    let stored = sink.entries();
    assert_eq!(stored.len(), 6);
    for provider in ["spotify", "ytm", "kugou", "bodian", "qishui", "navidrome"] {
        let payload: serde_json::Value = serde_json::from_str(stored.get(provider).unwrap()).unwrap();
        assert!(payload.is_object());
    }
    let ytm_payload: serde_json::Value = serde_json::from_str(stored.get("ytm").unwrap()).unwrap();
    assert_eq!(ytm_payload["user_agent"], "synthetic-ua");
    assert_eq!(ytm_payload["sapisid"], "synthetic-sapisid");
    assert_eq!(ytm_payload["stored_at"], 123);
    let report_json = serde_json::to_string(&outcome.report).unwrap();
    let marker_text = fs::read_to_string(config_dir.join(MARKER_FILE)).unwrap();
    for secret in [
        "synthetic-spotify-access",
        "synthetic-spotify-refresh",
        "synthetic-cookie",
        "synthetic-sapisid",
        "synthetic-kugou-token",
        "synthetic-bodian-token",
        "synthetic-ticket",
        "synthetic-nav-password",
        "synthetic-legacy-kugou-cookie",
        "synthetic-fnmusic",
    ] {
        assert!(!report_json.contains(secret), "report leaked secret value");
        assert!(!marker_text.contains(secret), "marker leaked secret value");
        for entry in &outcome.report.entries {
            assert!(!format!("{entry:?}").contains(secret), "report entry leaked secret value");
        }
    }
    // Never wrote session payloads into TOML files.
    let ai_toml = fs::read_to_string(config_dir.join("navidrome.toml")).unwrap();
    assert!(!ai_toml.contains("synthetic-nav-password"));
    // Second apply is once-only through the marker.
    let second = apply_import(import, &config_dir, &data_dir, &config_dir.join(MARKER_FILE), &sink, ApplyMode::Cli).unwrap();
    assert!(second.skipped_by_marker);
    assert!(!second.marker_written);
    assert_eq!(sink.entries().len(), 6);

    // Existing Rust sessions are kept rather than overwritten.
    let dir2 = tempfile::tempdir().unwrap();
    write_config(dir2.path(), json!({"SPOTIFY_SESSION_V1": r#"{"tokens":{"access_token":"new","refresh_token":"r","expires_at":1},"user":{"id":"u","nickname":"n"}}"#}));
    let import2 = read_profile(dir2.path(), &ImportOptions::default()).unwrap();
    let sink2 = MemorySessionSink::new();
    // Pre-existing session is written through the sink first, then the import must keep it.
    use folia_importer::sessions::{SessionSink, SessionStoreOutcome};
    assert_eq!(sink2.store("spotify", r#"{"existing":true}"#).unwrap(), SessionStoreOutcome::Stored);
    let config2 = dir2.path().join("config");
    let data2 = dir2.path().join("data");
    let outcome2 = apply_import(import2, &config2, &data2, &config2.join(MARKER_FILE), &sink2, ApplyMode::Cli).unwrap();
    assert_eq!(sink2.entries().get("spotify").map(String::as_str), Some(r#"{"existing":true}"#));
    assert!(outcome2.report.entries.iter().any(|entry| entry.area == "keyring" && entry.key == "SPOTIFY_SESSION_V1" && entry.status == ImportStatus::Skipped));

    // Invalid session shape is skipped without echoing its value.
    let dir3 = tempfile::tempdir().unwrap();
    write_config(dir3.path(), json!({"SPOTIFY_SESSION_V1": r#"{"tokens":{"access_token":"secret-should-not-leak"}}"#}));
    let import3 = read_profile(dir3.path(), &ImportOptions::default()).unwrap();
    assert!(import3.sessions.is_empty());
    assert_skipped(&import3.report, "config.json", "SPOTIFY_SESSION_V1");
    assert!(!serde_json::to_string(&import3.report).unwrap().contains("secret-should-not-leak"));
}

#[test]
fn electron_session_shapes_are_transformed_and_sealed_sessions_are_not_guessed() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path();
    write_config(
        profile,
        json!({
            "SPOTIFY_SESSION_V1": r#"{"version":1,"credentials":{"access_token":"electron-spotify-access","refresh_token":"electron-spotify-refresh","expires_at":1700000000123},"user":{"id":"spot-user","nickname":"Spot User","avatar_url":null,"premium":true}}"#,
            "YTM_WEB_SESSION_V1": r#"{"version":1,"cookie":"VISITOR=1; SAPISID=electron-sapisid; SSID=hidden","userAgent":"Electron Chrome","user":{"id":"yt-user","nickname":"YT User"},"storedAt":42}"#,
            "BODIAN_SESSION_V2": r#"{"version":2,"uid":"98765","token":"electron-bodian-token","user":{"id":"98765","nickname":"Bodian User","avatar_url":"https://avatar.example/b"}}"#,
            "BODIAN_DEVICE_ID": "0123456789abcdef0123456789abcdef",
            "KUGOU_API_SESSION_V2": "c2VhbGVkLWt1Z291LXNlc3Npb24=",
            "KUGOU_API_SESSION_V1": r#"{"KUGOU_API_GUID":"guid-cookie","KUGOU_API_MID":123456789,"KUGOU_API_DFID":"dfid-cookie","token":"electron-kugou-token","userid":42}"#,
            "QQ_API_AUTH_SESSION_V1": "c2VhbGVkLXFxLXNlc3Npb24=",
            "QISHUI_SESSION_V1": "c2VhbGVkLXFpc2h1aS1zZXNzaW9u"
        }),
    );
    let import = read_profile(profile, &ImportOptions::default()).unwrap();
    let providers: Vec<&str> = import.sessions.iter().map(|session| session.provider()).collect();
    for provider in ["spotify", "ytm", "bodian", "kugou"] {
        assert!(providers.contains(&provider), "missing transformed provider {provider}");
    }
    assert!(!providers.contains(&"qq"));
    assert!(!providers.contains(&"qishui"));
    for key in ["KUGOU_API_SESSION_V2", "QQ_API_AUTH_SESSION_V1", "QISHUI_SESSION_V1"] {
        let entry = find(&import.report, "config.json", key).unwrap();
        assert_eq!(entry.status, ImportStatus::Skipped);
        assert!(entry.reason.as_deref().unwrap_or_default().contains("sealed"), "unexpected reason for {key}: {:?}", entry.reason);
    }
    assert_imported(&import.report, "config.json", "BODIAN_DEVICE_ID", "keyring:bodian-session");

    let sink = MemorySessionSink::new();
    let config_dir = dir.path().join("config");
    let data_dir = dir.path().join("data");
    let outcome = apply_import(import, &config_dir, &data_dir, &config_dir.join(MARKER_FILE), &sink, ApplyMode::Cli).unwrap();
    let stored = sink.entries();
    let spotify: serde_json::Value = serde_json::from_str(stored.get("spotify").unwrap()).unwrap();
    assert_eq!(spotify["tokens"]["access_token"], "electron-spotify-access");
    assert_eq!(spotify["tokens"]["expires_at"], 1700000000123u64);
    assert!(spotify.get("credentials").is_none());
    let ytm: serde_json::Value = serde_json::from_str(stored.get("ytm").unwrap()).unwrap();
    assert_eq!(ytm["cookie"], "VISITOR=1; SAPISID=electron-sapisid; SSID=hidden");
    assert_eq!(ytm["sapisid"], "electron-sapisid");
    assert_eq!(ytm["user_agent"], "Electron Chrome");
    assert_eq!(ytm["stored_at"], 42);
    assert!(ytm.get("userAgent").is_none());
    let bodian: serde_json::Value = serde_json::from_str(stored.get("bodian").unwrap()).unwrap();
    assert_eq!(bodian["device_id"], "0123456789abcdef0123456789abcdef");
    assert_eq!(bodian["uid"], "98765");
    assert_eq!(bodian["nickname"], "Bodian User");
    let kugou: serde_json::Value = serde_json::from_str(stored.get("kugou").unwrap()).unwrap();
    assert_eq!(kugou["guid"], "guid-cookie");
    assert_eq!(kugou["mid"], "123456789");
    assert_eq!(kugou["dfid"], "dfid-cookie");
    assert_eq!(kugou["userid"], "42");
    let report_json = serde_json::to_string(&outcome.report).unwrap();
    let marker_text = fs::read_to_string(config_dir.join(MARKER_FILE)).unwrap();
    for secret in [
        "electron-spotify-access",
        "electron-spotify-refresh",
        "electron-sapisid",
        "SSID=hidden",
        "electron-bodian-token",
        "electron-kugou-token",
        "c2VhbGVkLWt1Z291LXNlc3Npb24=",
        "c2VhbGVkLXFxLXNlc3Npb24=",
    ] {
        assert!(!report_json.contains(secret), "report leaked secret value");
        assert!(!marker_text.contains(secret), "marker leaked secret value");
    }
}

#[cfg(windows)]
#[test]
fn windows_safestorage_v10_sessions_decrypt_with_synthetic_dpapi_local_state() {
    use aes_gcm::{Aes256Gcm, Nonce, aead::{Aead, KeyInit}};
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path();
    let key = [0x5au8; 32];
    let protected = folia_os_seal::OsSeal.seal(&key).unwrap();
    let mut prefixed = b"DPAPI".to_vec();
    prefixed.extend_from_slice(&protected);
    let local_state = json!({
        "os_crypt": {
            "audit_enabled": false,
            "encrypted_key": STANDARD.encode(prefixed),
        }
    });
    fs::write(profile.join("Local State"), local_state.to_string()).unwrap();

    let plaintext = json!({
        "version": 1,
        "credentials": {
            "access_token": "sealed-test-access",
            "refresh_token": "sealed-test-refresh",
            "expires_at": 1800000000123i64
        },
        "user": {"id": "sealed-user", "nickname": "Sealed Listener", "premium": true}
    });
    let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
    let nonce = [7u8; 12];
    let ciphertext = cipher.encrypt(Nonce::from_slice(&nonce), plaintext.to_string().as_bytes()).unwrap();
    let mut blob = b"v10".to_vec();
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ciphertext);
    let sealed = STANDARD.encode(blob);
    write_config(profile, json!({"SPOTIFY_SESSION_V1": sealed}));

    let import = read_profile(profile, &ImportOptions::default()).unwrap();
    assert!(import.sessions.iter().any(|session| session.provider() == "spotify"));
    assert_imported(&import.report, "config.json", "SPOTIFY_SESSION_V1", "keyring:spotify-session");
    let sink = MemorySessionSink::new();
    let config_dir = dir.path().join("config");
    let data_dir = dir.path().join("data");
    let outcome = apply_import(import, &config_dir, &data_dir, &config_dir.join(MARKER_FILE), &sink, ApplyMode::Cli).unwrap();
    let payload: serde_json::Value = serde_json::from_str(sink.entries().get("spotify").unwrap()).unwrap();
    assert_eq!(payload["tokens"]["access_token"], "sealed-test-access");
    assert_eq!(payload["tokens"]["refresh_token"], "sealed-test-refresh");
    assert_eq!(payload["tokens"]["expires_at"], 1800000000123i64);
    assert_eq!(payload["user"]["id"], "sealed-user");
    let report_json = serde_json::to_string(&outcome.report).unwrap();
    let marker_text = fs::read_to_string(config_dir.join(MARKER_FILE)).unwrap();
    for secret in ["sealed-test-access", "sealed-test-refresh", &sealed] {
        assert!(!report_json.contains(secret), "report leaked a safeStorage secret");
        assert!(!marker_text.contains(secret), "marker leaked a safeStorage secret");
    }

    // A profile without the matching DPAPI key reports a value-free skip instead of failing.
    let dir2 = tempfile::tempdir().unwrap();
    write_config(dir2.path(), json!({"SPOTIFY_SESSION_V1": sealed}));
    let import2 = read_profile(dir2.path(), &ImportOptions::default()).unwrap();
    assert!(import2.sessions.is_empty());
    let entry = find(&import2.report, "config.json", "SPOTIFY_SESSION_V1").unwrap();
    assert_eq!(entry.status, ImportStatus::Skipped);
    assert!(entry.reason.as_deref().unwrap_or_default().contains("Local State"));
    assert!(!serde_json::to_string(&import2.report).unwrap().contains("sealed-test-access"));
}

#[test]
fn marker_first_launch_and_cli_modes_are_idempotent_and_read_only_on_source() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join("electron-profile");
    fs::create_dir_all(&profile).unwrap();
    let config_text = serde_json::to_string_pretty(&json!({"APP_LOCALE": "ja", "WINDOW_BOUNDS": {"x": 1, "y": 2, "width": 900, "height": 600}})).unwrap();
    fs::write(profile.join("config.json"), &config_text).unwrap();
    write_local_storage_values(&profile, "http://localhost:3000", &[("theme_animation_intensity", "calm")]).unwrap();
    let ls_path = profile.join("Local Storage").join("leveldb").join("000003.log");
    let ls_before = fs::read(&ls_path).unwrap();

    let config_dir = dir.path().join("fresh-config");
    let data_dir = dir.path().join("fresh-data");
    // read_profile must not create or modify the target directories or the source.
    let import = read_profile(&profile, &ImportOptions::default()).unwrap();
    assert!(!config_dir.exists());
    assert!(!data_dir.exists());
    assert_eq!(fs::read_to_string(profile.join("config.json")).unwrap(), config_text);
    assert_eq!(fs::read(&ls_path).unwrap(), ls_before);

    let sink = MemorySessionSink::new();
    let marker = config_dir.join(MARKER_FILE);
    let outcome = apply_import(import.clone(), &config_dir, &data_dir, &marker, &sink, ApplyMode::FirstLaunch).unwrap();
    assert!(outcome.marker_written);
    assert!(marker.exists());
    let general = fs::read_to_string(config_dir.join("general.toml")).unwrap();
    assert!(general.contains("ja") || general.contains("ja"));
    assert!(config_dir.join("theme.toml").exists());
    assert!(config_dir.join("appearance.toml").exists());

    // Applying the same import again is a marker no-op.
    let second = apply_import(import.clone(), &config_dir, &data_dir, &marker, &sink, ApplyMode::FirstLaunch).unwrap();
    assert!(second.skipped_by_marker);
    assert!(!second.marker_written);
    let second_import = import_profile(&profile, &config_dir, &data_dir, ImportOptions::default(), &sink, ApplyMode::FirstLaunch).unwrap();
    assert!(second_import.skipped_by_marker);

    // First-launch mode refuses to clobber an existing Rust config and does not write a marker.
    let existing_config = dir.path().join("existing-config");
    fs::create_dir_all(&existing_config).unwrap();
    fs::write(existing_config.join("general.toml"), "schema_version = 3\n").unwrap();
    let marker2 = existing_config.join(MARKER_FILE);
    let skipped = apply_import(import.clone(), &existing_config, &data_dir, &marker2, &sink, ApplyMode::FirstLaunch).unwrap();
    assert!(skipped.skipped_by_existing_config);
    assert!(!marker2.exists());

    // CLI mode is allowed to write into an existing config, still once-only by marker.
    let cli = apply_import(import, &existing_config, &data_dir, &marker2, &sink, ApplyMode::Cli).unwrap();
    assert!(cli.marker_written);
    assert!(marker2.exists());

    // Source profile stayed untouched through the whole apply.
    assert_eq!(fs::read_to_string(profile.join("config.json")).unwrap(), config_text);
    assert_eq!(fs::read(&ls_path).unwrap(), ls_before);
}

#[test]
fn theme_auto_switch_generation_and_transition_fallback_mapping() {
    let dir = tempfile::tempdir().unwrap();
    write_local_storage_values(
        dir.path(),
        "http://localhost:3000",
        &[
            ("theme_auto_switch_enabled", "true"),
            ("theme_auto_generate_enabled", "true"),
            ("theme_generation_source", "cover"),
            ("custom_theme_preferred", "false"),
            ("folia_transition_animation", "true"),
        ],
    )
    .unwrap();
    let import = read_profile(dir.path(), &ImportOptions::default()).unwrap();
    assert!(import.settings.song_theme.auto_switch);
    assert!(import.settings.song_theme.auto_generate);
    assert!(!import.settings.song_theme.prefer_custom);
    assert_eq!(import.settings.song_theme.generation_source, folia_store::ThemeGenerationSource::Cover);
    assert!(import.settings.audio.transition_animation_ring);
    assert!(import.settings.audio.transition_animation_card);
    assert_imported(&import.report, "localStorage", "theme_auto_switch_enabled", "song_theme.auto_switch");
    assert_imported(&import.report, "localStorage", "theme_generation_source", "song_theme.generation_source");
    assert_imported(&import.report, "localStorage", "folia_transition_animation", "audio.transition_animation_ring");

    // Prefer-custom suppresses auto switch/generate; auto-generate requires auto-switch.
    let dir2 = tempfile::tempdir().unwrap();
    write_local_storage_values(
        dir2.path(),
        "http://localhost:3000",
        &[
            ("theme_auto_switch_enabled", "false"),
            ("theme_auto_generate_enabled", "true"),
            ("custom_theme_preferred", "true"),
        ],
    )
    .unwrap();
    let import2 = read_profile(dir2.path(), &ImportOptions::default()).unwrap();
    assert!(!import2.settings.song_theme.auto_switch);
    assert!(!import2.settings.song_theme.auto_generate);
    assert!(import2.settings.song_theme.prefer_custom);
}

#[test]
fn qq_session_schema_accepts_a_valid_payload() {
    let dir = tempfile::tempdir().unwrap();
    let qq_session = json!({
        "device": {
            "display": "QMAPI.123456.001",
            "fingerprint": "xiaomi/iarim/sagit:10/eomam.200122.001/1234567:user/release-keys",
            "proc_version": "Linux 5.4.0-54-generic-12345678 (android-build@google.com)",
            "imei": "123456789012345",
            "android_id": "0123456789abcdef",
            "open_udid": "0123456789abcdef0123456789abcdef",
            "qimei": "qimei",
            "session_uid": "uid",
            "session_sid": "sid"
        },
        "credential": {"musicid": "music-id", "musickey": "synthetic-music-key", "login_type": 1, "encrypt_uin": "enc"}
    });
    write_config(dir.path(), json!({"QQ_API_AUTH_SESSION_V1": qq_session.to_string()}));
    let import = read_profile(dir.path(), &ImportOptions::default()).unwrap();
    assert!(import.sessions.iter().any(|session| session.provider() == "qq"));
    let sink = MemorySessionSink::new();
    let config_dir = dir.path().join("config");
    let data_dir = dir.path().join("data");
    let outcome = apply_import(import, &config_dir, &data_dir, &config_dir.join(MARKER_FILE), &sink, ApplyMode::Cli).unwrap();
    assert!(outcome.marker_written);
    let stored = sink.entries();
    let payload: serde_json::Value = serde_json::from_str(stored.get("qq").unwrap()).unwrap();
    assert_eq!(payload["credential"]["musicid"], "music-id");
    assert!(!serde_json::to_string(&outcome.report).unwrap().contains("synthetic-music-key"));
}
