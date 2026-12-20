//! Mapping of the Electron main-process JSON stores (`config.json` and `mod-system.json`).

use std::collections::BTreeMap;

use folia_store::AiProtocol;
use serde_json::{Map, Value};

use crate::mapping::*;
use crate::report::ImportReport;
use crate::safestorage::SafeStorage;
use crate::sessions::{prepared_session_payload, ImportedSession};
use crate::settings::ImportedSettings;

const AREA_CONFIG: &str = "config.json";
const AREA_MOD_SYSTEM: &str = "mod-system.json";

fn map_bool(config: &mut Map<String, Value>, key: &str, dest: &mut bool, report: &mut ImportReport, target: &str) {
    if let Some(value) = config.remove(key) {
        match parse_bool_value(&value) {
            Some(flag) => {
                *dest = flag;
                report.imported(AREA_CONFIG, key, target);
            }
            None => report.skipped(AREA_CONFIG, key, "invalid boolean value"),
        }
    }
}

fn map_string(config: &mut Map<String, Value>, key: &str, dest: &mut String, report: &mut ImportReport, target: &str) {
    if let Some(value) = config.remove(key) {
        match parse_string_value(&value) {
            Some(text) => {
                *dest = text;
                report.imported(AREA_CONFIG, key, target);
            }
            None => report.skipped(AREA_CONFIG, key, "invalid string value"),
        }
    }
}

fn map_u32(config: &mut Map<String, Value>, key: &str, dest: &mut u32, report: &mut ImportReport, target: &str, max: u32) {
    if let Some(value) = config.remove(key) {
        match json_i64(&value).filter(|number| *number >= 0 && *number <= i64::from(max)) {
            Some(number) => {
                *dest = number as u32;
                report.imported(AREA_CONFIG, key, target);
            }
            None => report.skipped(AREA_CONFIG, key, "invalid or out-of-range number"),
        }
    }
}

fn map_u16(config: &mut Map<String, Value>, key: &str, dest: &mut u16, report: &mut ImportReport, target: &str) {
    if let Some(value) = config.remove(key) {
        match json_i64(&value).filter(|number| (1..=i64::from(u16::MAX)).contains(number)) {
            Some(number) => {
                *dest = number as u16;
                report.imported(AREA_CONFIG, key, target);
            }
            None => report.skipped(AREA_CONFIG, key, "invalid port number"),
        }
    }
}

pub(crate) fn map_main_config(
    value: &Value,
    safe_storage: &SafeStorage,
    settings: &mut ImportedSettings,
    sessions: &mut Vec<ImportedSession>,
    report: &mut ImportReport,
) {
    let Some(object) = value.as_object() else {
        report.skipped(AREA_CONFIG, "config.json", "root is not a JSON object");
        return;
    };
    let mut config = object.clone();

    // --- locale, update, language-adjacent settings -----------------------------------------
    if let Some(raw) = config.remove("APP_LOCALE") {
        match raw.as_str().and_then(parse_language_preference) {
            Some(language) => {
                settings.general.language = language;
                report.imported(AREA_CONFIG, "APP_LOCALE", "general.language");
            }
            None => report.skipped(AREA_CONFIG, "APP_LOCALE", "unsupported or invalid locale value"),
        }
    }
    map_string(&mut config, "UPDATE_CHANNEL", &mut settings.general.update_channel, report, "general.update_channel");
    map_bool(&mut config, "ENABLE_UPDATE_CHECK", &mut settings.general.auto_check_update, report, "general.auto_check_update");
    if config.remove("ENABLE_AUTO_UPDATE").is_some() {
        report.skipped(AREA_CONFIG, "ENABLE_AUTO_UPDATE", "no Rust auto-install switch; automatic checking is ENABLE_UPDATE_CHECK");
    }

    // --- main-window / tray / desktop switches ----------------------------------------------
    map_bool(&mut config, "BACKGROUND_THROTTLING", &mut settings.graphics.background_throttling, report, "graphics.background_throttling");
    map_bool(&mut config, "CLOSE_TO_TRAY", &mut settings.desktop.close_to_tray, report, "desktop.close_to_tray");
    map_bool(&mut config, "MINIMIZE_TO_TRAY", &mut settings.desktop.minimize_to_tray, report, "desktop.minimize_to_tray");
    map_bool(&mut config, "HIDE_TASKBAR_ICON", &mut settings.desktop.hide_taskbar_icon, report, "desktop.hide_taskbar_icon");
    map_bool(&mut config, "MAIN_WINDOW_ALWAYS_ON_TOP", &mut settings.desktop.main_always_on_top, report, "desktop.main_always_on_top");
    map_bool(&mut config, "TRANSPARENT_PLAYER_BACKGROUND", &mut settings.theme.transparent_player_background, report, "theme.transparent_player_background");
    map_bool(&mut config, "USE_NATIVE_MAC_TRAFFIC_LIGHTS", &mut settings.desktop.use_native_mac_traffic_lights, report, "desktop.use_native_mac_traffic_lights");
    map_bool(&mut config, "VOICE_INPUT_PAUSE_ENABLED", &mut settings.desktop.voice_input_pause, report, "desktop.voice_input_pause");
    map_bool(&mut config, "PREVENT_DISPLAY_SLEEP_DURING_PLAYBACK", &mut settings.desktop.keep_screen_awake, report, "desktop.keep_screen_awake");
    map_bool(&mut config, "MOD_SYSTEM_ENABLED", &mut settings.desktop.mod_system_enabled, report, "desktop.mod_system_enabled");
    map_bool(&mut config, "MOD_COMMUNITY_ENABLED", &mut settings.desktop.mod_community_enabled, report, "desktop.mod_community_enabled");
    if config.remove("DISCORD_RICH_PRESENCE_ENABLED").is_some() {
        report.skipped(AREA_CONFIG, "DISCORD_RICH_PRESENCE_ENABLED", "Rust has no Discord rich-presence setting");
    }
    if let Some(raw) = config.remove("GPU_PREFERENCE") {
        match parse_string_value(&raw).as_deref().and_then(parse_gpu_preference) {
            Some(preference) => {
                settings.graphics.gpu_preference = preference;
                report.imported(AREA_CONFIG, "GPU_PREFERENCE", "graphics.gpu_preference");
            }
            None => report.skipped(AREA_CONFIG, "GPU_PREFERENCE", "unknown GPU preference value"),
        }
    }
    if let Some(raw) = config.remove("CACHE_DIRECTORY") {
        match parse_string_value(&raw) {
            Some(text) if text.trim().is_empty() => {
                settings.storage.cache_directory = None;
                report.imported(AREA_CONFIG, "CACHE_DIRECTORY", "storage.cache_directory");
            }
            Some(text) => {
                let path = std::path::PathBuf::from(text.trim());
                if path.is_absolute() {
                    settings.storage.cache_directory = Some(path);
                    report.imported(AREA_CONFIG, "CACHE_DIRECTORY", "storage.cache_directory");
                } else {
                    report.skipped(AREA_CONFIG, "CACHE_DIRECTORY", "cache directory is not an absolute path");
                }
            }
            None => report.skipped(AREA_CONFIG, "CACHE_DIRECTORY", "invalid path value"),
        }
    }
    if config.remove("MODELS_DIRECTORY").is_some() {
        report.skipped(AREA_CONFIG, "MODELS_DIRECTORY", "legacy models directory has no Rust config field");
    }
    if config.remove("NATIVE_SMTC").is_some() {
        report.skipped(AREA_CONFIG, "NATIVE_SMTC", "Rust has no persisted native-SMTC setting");
    }

    // --- OBS browser source, stage API, lyric API -------------------------------------------
    map_bool(&mut config, "OBS_BROWSER_SOURCE_ENABLED", &mut settings.obs.browser_source_enabled, report, "obs.browser_source_enabled");
    map_u16(&mut config, "OBS_BROWSER_SOURCE_PORT", &mut settings.obs.browser_source_port, report, "obs.browser_source_port");
    if let Some(raw) = config.remove("OBS_BROWSER_SOURCE_TOKEN") {
        match raw {
            Value::Null => {
                settings.obs.browser_source_token = None;
                report.imported(AREA_CONFIG, "OBS_BROWSER_SOURCE_TOKEN", "obs.browser_source_token");
            }
            Value::String(text) => {
                settings.obs.browser_source_token = (!text.trim().is_empty()).then_some(text);
                report.imported(AREA_CONFIG, "OBS_BROWSER_SOURCE_TOKEN", "obs.browser_source_token");
            }
            _ => report.skipped(AREA_CONFIG, "OBS_BROWSER_SOURCE_TOKEN", "invalid token value"),
        }
    }
    map_bool(&mut config, "STAGE_MODE_ENABLED", &mut settings.stage.mode_enabled, report, "stage.mode_enabled");
    if let Some(raw) = config.remove("STAGE_MODE_SOURCE") {
        match raw {
            Value::Null => {
                settings.stage.mode_source = None;
                report.imported(AREA_CONFIG, "STAGE_MODE_SOURCE", "stage.mode_source");
            }
            Value::String(text) => {
                let text = text.trim().to_owned();
                if text.is_empty() {
                    settings.stage.mode_source = None;
                    report.imported(AREA_CONFIG, "STAGE_MODE_SOURCE", "stage.mode_source");
                } else if matches!(text.as_str(), "now-playing" | "playercap" | "stage-api") {
                    settings.stage.mode_source = Some(text);
                    report.imported(AREA_CONFIG, "STAGE_MODE_SOURCE", "stage.mode_source");
                } else {
                    report.skipped(AREA_CONFIG, "STAGE_MODE_SOURCE", "unknown stage source value");
                }
            }
            _ => report.skipped(AREA_CONFIG, "STAGE_MODE_SOURCE", "invalid stage source value"),
        }
    }
    if let Some(raw) = config.remove("STAGE_API_TOKEN") {
        match raw {
            Value::Null => {
                settings.stage.api_token = None;
                report.imported(AREA_CONFIG, "STAGE_API_TOKEN", "stage.api_token");
            }
            Value::String(text) => {
                settings.stage.api_token = (!text.trim().is_empty()).then_some(text);
                report.imported(AREA_CONFIG, "STAGE_API_TOKEN", "stage.api_token");
            }
            _ => report.skipped(AREA_CONFIG, "STAGE_API_TOKEN", "invalid token value"),
        }
    }
    map_u16(&mut config, "STAGE_API_PORT", &mut settings.stage.api_port, report, "stage.api_port");
    map_bool(&mut config, "LYRIC_API_ENABLED", &mut settings.lyrics.lyric_api_enabled, report, "lyrics.lyric_api_enabled");
    map_bool(&mut config, "enable_player_page_native_blur", &mut settings.graphics.enable_player_page_native_blur, report, "graphics.enable_player_page_native_blur");

    // --- wallpaper and remote-control window ------------------------------------------------
    map_bool(&mut config, "wallpaper_mode", &mut settings.desktop.wallpaper_mode, report, "desktop.wallpaper_mode");
    map_bool(&mut config, "wallpaper_entry_confirmed", &mut settings.desktop.wallpaper_entry_confirmed, report, "desktop.wallpaper_entry_confirmed");
    map_bool(&mut config, "wallpaper_forward_mouse", &mut settings.desktop.wallpaper_forward_mouse, report, "desktop.wallpaper_forward_mouse");
    map_bool(&mut config, "wallpaper_mac_autohide_dock", &mut settings.desktop.wallpaper_mac_autohide_dock, report, "desktop.wallpaper_mac_autohide_dock");
    map_u32(&mut config, "wallpaper_windows_failure_count", &mut settings.desktop.wallpaper_windows_failure_count, report, "desktop.wallpaper_windows_failure_count", u32::MAX);
    map_string(&mut config, "wallpaper_windows_attach_mode", &mut settings.desktop.wallpaper_windows_attach_mode, report, "desktop.wallpaper_windows_attach_mode");
    if let Some(raw) = config.remove("wallpaper_display") {
        match raw {
            Value::Null => {
                settings.desktop.wallpaper_display = None;
                report.imported(AREA_CONFIG, "wallpaper_display", "desktop.wallpaper_display");
            }
            value => match wallpaper_display_choice(&value) {
                Some(choice) => {
                    settings.desktop.wallpaper_display = Some(choice);
                    report.imported(AREA_CONFIG, "wallpaper_display", "desktop.wallpaper_display");
                }
                None => report.skipped(AREA_CONFIG, "wallpaper_display", "invalid display choice object"),
            },
        }
    }
    if config.remove("wallpaper_mac_accessibility_asked").is_some() {
        report.skipped(AREA_CONFIG, "wallpaper_mac_accessibility_asked", "one-time OS prompt state; no Rust field");
    }
    if config.remove("wallpaper_zguard").is_some() {
        report.skipped(AREA_CONFIG, "wallpaper_zguard", "window helper runtime state; no Rust field");
    }
    if config.remove("wallpaper_wrapped_crash_count").is_some() {
        report.skipped(AREA_CONFIG, "wallpaper_wrapped_crash_count", "window helper runtime state; no Rust field");
    }

    // WINDOW_BOUNDS + WINDOW_IS_MAXIMIZED feed one placement struct.
    let bounds = config.remove("WINDOW_BOUNDS");
    let is_maximized = config.remove("WINDOW_IS_MAXIMIZED");
    if let Some(bounds_value) = bounds {
        let maximized = is_maximized.as_ref().and_then(parse_bool_value).unwrap_or(false);
        match window_placement(&bounds_value, maximized) {
            Some(placement) => {
                settings.desktop.window_placement = Some(placement);
                report.imported(AREA_CONFIG, "WINDOW_BOUNDS", "desktop.window_placement");
                if is_maximized.is_some() {
                    report.imported(AREA_CONFIG, "WINDOW_IS_MAXIMIZED", "desktop.window_placement.maximized");
                }
            }
            None => {
                report.skipped(AREA_CONFIG, "WINDOW_BOUNDS", "invalid bounds object");
                if is_maximized.is_some() {
                    report.skipped(AREA_CONFIG, "WINDOW_IS_MAXIMIZED", "requires valid WINDOW_BOUNDS");
                }
            }
        }
    } else if is_maximized.is_some() {
        report.skipped(AREA_CONFIG, "WINDOW_IS_MAXIMIZED", "requires WINDOW_BOUNDS to build a placement");
    }

    map_bool(&mut config, "REMOTE_CONTROL_ALWAYS_ON_TOP", &mut settings.remote.always_on_top, report, "remote.always_on_top");
    map_bool(&mut config, "REMOTE_CONTROL_CLICK_THROUGH", &mut settings.remote.click_through, report, "remote.click_through");
    map_bool(&mut config, "REMOTE_CONTROL_EXPAND_COVER", &mut settings.remote.appearance.expand_cover, report, "remote.appearance.expand_cover");
    map_bool(&mut config, "REMOTE_CONTROL_HIDE_TITLEBAR", &mut settings.remote.appearance.hide_titlebar, report, "remote.appearance.hide_titlebar");
    map_bool(&mut config, "REMOTE_CONTROL_SKIP_TASKBAR", &mut settings.remote.hide_taskbar_icon, report, "remote.hide_taskbar_icon");
    map_bool(&mut config, "REMOTE_CONTROL_TEXT_SHADE", &mut settings.remote.appearance.text_shade, report, "remote.appearance.text_shade");
    if let Some(raw) = config.remove("REMOTE_CONTROL_WINDOW_POSITION") {
        let position = match raw {
            Value::Null => Some(None),
            Value::Object(map) => map
                .get("x")
                .and_then(json_i64)
                .zip(map.get("y").and_then(json_i64))
                .map(|(x, y)| Some([x as i32, y as i32])),
            _ => None,
        };
        match position {
            Some(position) => {
                settings.remote.position = position;
                report.imported(AREA_CONFIG, "REMOTE_CONTROL_WINDOW_POSITION", "remote.position");
            }
            None => report.skipped(AREA_CONFIG, "REMOTE_CONTROL_WINDOW_POSITION", "invalid position object"),
        }
    }

    // --- AI connection ----------------------------------------------------------------------
    map_ai(&mut config, settings, report);

    // --- developer diagnostics --------------------------------------------------------------
    map_bool(&mut config, "debug_runtime_log_enabled", &mut settings.developer.runtime_log_enabled, report, "developer.debug_runtime_log_enabled");
    if let Some(raw) = config.remove("debug_runtime_log_mode") {
        match raw.as_str().and_then(parse_log_mode) {
            Some(mode) => {
                settings.developer.runtime_log_mode = mode;
                report.imported(AREA_CONFIG, "debug_runtime_log_mode", "developer.debug_runtime_log_mode");
            }
            None => report.skipped(AREA_CONFIG, "debug_runtime_log_mode", "invalid log mode"),
        }
    }
    map_bool(&mut config, "debug_console_capture_enabled", &mut settings.developer.console_capture_enabled, report, "developer.debug_console_capture_enabled");
    map_bool(&mut config, "debug_memory_monitor_enabled", &mut settings.developer.memory_monitor_enabled, report, "developer.debug_memory_monitor_enabled");
    map_bool(&mut config, "debug_memory_log_enabled", &mut settings.developer.memory_log_enabled, report, "developer.debug_memory_log_enabled");
    if let Some(raw) = config.remove("debug_memory_log_mode") {
        match raw.as_str().and_then(parse_log_mode) {
            Some(mode) => {
                settings.developer.memory_log_mode = mode;
                report.imported(AREA_CONFIG, "debug_memory_log_mode", "developer.debug_memory_log_mode");
            }
            None => report.skipped(AREA_CONFIG, "debug_memory_log_mode", "invalid log mode"),
        }
    }
    if let Some(raw) = config.remove("debug_memory_interval_ms") {
        match json_u64(&raw) {
            Some(interval) => {
                settings.developer.memory_interval_ms = folia_store::clamp_interval_ms(interval);
                report.imported(AREA_CONFIG, "debug_memory_interval_ms", "developer.debug_memory_interval_ms");
            }
            None => report.skipped(AREA_CONFIG, "debug_memory_interval_ms", "invalid interval"),
        }
    }

    // --- provider accounts / tokens ---------------------------------------------------------
    // Session keys are validated against the exact Rust provider session schema and offered to
    // the keyring sink only; they are never written to TOML or included in the report.
    const SESSION_KEYS: &[(&str, &str)] = &[
        ("SPOTIFY_SESSION_V1", "spotify"),
        ("YTM_WEB_SESSION_V1", "ytm"),
        ("YTM_SESSION_V1", "ytm"),
        ("KUGOU_API_SESSION_V2", "kugou"),
        ("KUGOU_API_SESSION_V1", "kugou"),
        ("QQ_API_AUTH_SESSION_V1", "qq"),
        ("BODIAN_SESSION_V2", "bodian"),
        ("QISHUI_SESSION_V1", "qishui"),
    ];
    let mut imported_providers = std::collections::BTreeSet::new();
    let bodian_device_id = match config.remove("BODIAN_DEVICE_ID") {
        Some(value) => match value.as_str().map(str::trim).filter(|text| !text.is_empty()) {
            Some(device_id) => Some(device_id.to_owned()),
            None => {
                report.skipped(AREA_CONFIG, "BODIAN_DEVICE_ID", "invalid Bodian device id");
                None
            }
        },
        None => None,
    };
    for &(key, provider) in SESSION_KEYS {
        if let Some(raw) = config.remove(key) {
            if imported_providers.contains(provider) {
                report.skipped(AREA_CONFIG, key, "lower-priority session key; a newer session for this provider was imported");
                continue;
            }
            let raw = match safe_storage.decrypt_if_sealed(&raw) {
                Ok(Some(decrypted)) => decrypted,
                Ok(None) => raw,
                Err(reason) => {
                    report.skipped(AREA_CONFIG, key, reason);
                    continue;
                }
            };
            match prepared_session_payload(provider, &raw, bodian_device_id.as_deref()) {
                Some(payload) => {
                    sessions.push(ImportedSession::new(provider, key, payload));
                    imported_providers.insert(provider);
                    report.imported(AREA_CONFIG, key, format!("keyring:{provider}-session"));
                }
                None => {
                    let sealed = raw
                        .as_str()
                        .is_some_and(|text| !text.trim().is_empty() && !text.trim_start().starts_with('{'));
                    report.skipped(
                        AREA_CONFIG,
                        key,
                        if sealed {
                            "session value is sealed or base64 text (current Electron sources use safeStorage); sealed credentials are not decrypted or copied"
                        } else {
                            "session payload is not plaintext JSON matching the Rust provider session schema"
                        },
                    );
                }
            }
        }
    }
    if bodian_device_id.is_some() {
        if imported_providers.contains("bodian") {
            report.imported(
                AREA_CONFIG,
                "BODIAN_DEVICE_ID",
                "keyring:bodian-session (device_id component)",
            );
        } else {
            report.skipped(AREA_CONFIG, "BODIAN_DEVICE_ID", "unused: no unsealed Bodian session was imported");
        }
    }
    // Keys with no validated Rust session migration or no safe home.
    for (key, reason) in [
        ("GEMINI_API_KEY", "AI secret: Electron may seal it with safeStorage; not copied to TOML (enter it in Rust)"),
        ("OPENAI_API_KEY", "AI secret: Electron may seal it with safeStorage; not copied to TOML (enter it in Rust)"),
        ("OPENAI_API_KEY_ENDPOINT", "AI credential binding: only accompanies an Electron-sealed key"),
        ("QISHUI_DEVICE_ID", "device id belongs to the session payload; standalone key not migrated"),
        ("SPOTIFY_PLAYBACK_V1", "Electron playback-only token; not part of the Rust provider session"),
        ("SPOTIFY_SOLOIST_V1", "Electron playback-only token; not part of the Rust provider session"),
        ("SPOTIFY_DEVICE_ID", "Electron Spotify device id; not part of the Rust provider session"),
        ("QISHUI_RETIRED_NOTICE_SHOWN", "retired-source notice state; no Rust field"),
        ("LAST_SEEN_UPDATE_VERSION", "last-seen update notice; no Rust field"),
        ("video_export_ffmpeg_path", "no Rust video-export ffmpeg path field"),
        ("fnmusic-config", "fnmusic is a source mod with its own store; no Rust built-in session schema"),
        ("fnmusic-device-id", "fnmusic is a source mod with its own store; no Rust built-in session schema"),
        ("provider:kugou:cookie", "legacy per-field KuGou cookie; KUGOU_API_SESSION_V2 is the session schema"),
        ("provider:kugou:dfid", "legacy per-field KuGou device id; KUGOU_API_SESSION_V2 is the session schema"),
        ("provider:kugou:token", "legacy per-field KuGou token; KUGOU_API_SESSION_V2 is the session schema"),
        ("provider:kugou:userid", "legacy per-field KuGou user id; KUGOU_API_SESSION_V2 is the session schema"),
    ] {
        if config.remove(key).is_some() {
            report.skipped(AREA_CONFIG, key, reason);
        }
    }

    let mut remaining: Vec<String> = config.keys().cloned().collect();
    remaining.sort();
    for key in remaining {
        report.skipped(AREA_CONFIG, key, "unmapped main-process settings key");
    }
}

fn map_ai(config: &mut Map<String, Value>, settings: &mut ImportedSettings, report: &mut ImportReport) {
    let mut openai_provider = false;
    if let Some(raw) = config.remove("AI_PROVIDER") {
        match raw.as_str() {
            Some("openai") => {
                openai_provider = true;
                settings.ai.protocol = AiProtocol::Openai;
                report.imported(AREA_CONFIG, "AI_PROVIDER", "ai.protocol");
            }
            Some("gemini") => {
                settings.ai.protocol = AiProtocol::Gemini;
                report.imported(AREA_CONFIG, "AI_PROVIDER", "ai.protocol");
            }
            Some(_) => {
                // Upstream treats any stored provider other than 'openai' as Gemini.
                settings.ai.protocol = AiProtocol::Gemini;
                report.imported(AREA_CONFIG, "AI_PROVIDER", "ai.protocol");
            }
            None => report.skipped(AREA_CONFIG, "AI_PROVIDER", "invalid provider value"),
        }
    }
    if let Some(raw) = config.remove("AI_PROVIDER_PRESET") {
        let _ = raw;
        report.skipped(AREA_CONFIG, "AI_PROVIDER_PRESET", "no Rust provider-preset field; the endpoint host selects the adapter");
    }
    if let Some(raw) = config.remove("OPENAI_API_STREAM") {
        let _ = raw;
        report.skipped(AREA_CONFIG, "OPENAI_API_STREAM", "no Rust AI streaming setting");
    }
    if let Some(raw) = config.remove("USE_SYSTEM_PROXY_FOR_AI") {
        match parse_bool_value(&raw) {
            Some(flag) => {
                settings.ai.use_system_proxy = flag;
                report.imported(AREA_CONFIG, "USE_SYSTEM_PROXY_FOR_AI", "ai.use_system_proxy");
            }
            None => report.skipped(AREA_CONFIG, "USE_SYSTEM_PROXY_FOR_AI", "invalid boolean value"),
        }
    }
    if let Some(raw) = config.remove("OPENAI_API_TEMPERATURE") {
        match parse_number_value(&raw).filter(|value| (0.0..=2.0).contains(value)) {
            Some(temperature) => {
                settings.ai.temperature = temperature as f32;
                report.imported(AREA_CONFIG, "OPENAI_API_TEMPERATURE", "ai.temperature");
            }
            None => report.skipped(AREA_CONFIG, "OPENAI_API_TEMPERATURE", "temperature outside 0..=2"),
        }
    }

    if !openai_provider {
        if let Some(raw) = config.remove("GEMINI_API_MODEL") {
            match parse_string_value(&raw) {
                Some(text) if !text.trim().is_empty() => {
                    settings.ai.model = text.trim().trim_start_matches("models/").to_owned();
                    settings.ai.endpoint = "https://generativelanguage.googleapis.com/v1beta".to_owned();
                    report.imported(AREA_CONFIG, "GEMINI_API_MODEL", "ai.model");
                }
                Some(_) => report.skipped(AREA_CONFIG, "GEMINI_API_MODEL", "blank model value; Rust default kept"),
                None => report.skipped(AREA_CONFIG, "GEMINI_API_MODEL", "invalid model value"),
            }
        }
        for key in ["OPENAI_API_URL", "OPENAI_API_MODEL"] {
            if config.remove(key).is_some() {
                report.skipped(
                    AREA_CONFIG,
                    key,
                    "OpenAI-compatible setting is inactive while AI_PROVIDER is Gemini",
                );
            }
        }
        return;
    }

    let raw_url = config.remove("OPENAI_API_URL");
    let url = raw_url
        .as_ref()
        .and_then(parse_string_value)
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    if raw_url.is_some() {
        match &url {
            Some(text) if text.starts_with("http://") || text.starts_with("https://") => {
                report.imported(AREA_CONFIG, "OPENAI_API_URL", "ai.endpoint");
            }
            _ => report.skipped(AREA_CONFIG, "OPENAI_API_URL", "invalid endpoint URL; OpenAI default used"),
        }
    }
    let host = url
        .as_deref()
        .and_then(|text| text.split("://").nth(1))
        .and_then(|rest| rest.split('/').next())
        .and_then(|host| host.split(':').next())
        .map(str::to_ascii_lowercase);
    let host = host.as_deref().unwrap_or("api.openai.com");
    let protocol = if host == "api.anthropic.com" { AiProtocol::Anthropic } else { AiProtocol::Openai };
    settings.ai.protocol = protocol;
    settings.ai.endpoint = url.unwrap_or_else(|| match protocol {
        AiProtocol::Anthropic => "https://api.anthropic.com/v1".to_owned(),
        _ => "https://api.openai.com/v1".to_owned(),
    });

    let default_model = match host {
        "api.anthropic.com" => "",
        "api.openai.com" => "gpt-5.6-luna",
        "api.deepseek.com" => "deepseek-flash",
        "api.moonshot.cn" | "api.moonshot.ai" => "kimi-k2.6",
        "api.xiaomimimo.com" => "mimo-v2.6-flash",
        "open.bigmodel.cn" | "api.z.ai" => "glm-5.2",
        "tokenhub.tencentmaas.com" | "tokenhub-intl.tencentcloudmaas.com" => "deepseek-v4-flash",
        other if other.contains("dashscope") => "qwen3.8-flash",
        _ => "gpt-5.6-luna",
    };
    if let Some(raw) = config.remove("OPENAI_API_MODEL") {
        match parse_string_value(&raw) {
            Some(text) if !text.trim().is_empty() => {
                settings.ai.model = text.trim().to_owned();
                report.imported(AREA_CONFIG, "OPENAI_API_MODEL", "ai.model");
            }
            Some(_) => {
                settings.ai.model = default_model.to_owned();
                if default_model.is_empty() {
                    report.skipped(AREA_CONFIG, "OPENAI_API_MODEL", "blank model; choose a model in Rust");
                } else {
                    report.imported(AREA_CONFIG, "OPENAI_API_MODEL", "ai.model (adapter default)");
                }
            }
            None => report.skipped(AREA_CONFIG, "OPENAI_API_MODEL", "invalid model value"),
        }
    } else {
        settings.ai.model = default_model.to_owned();
        if default_model.is_empty() {
            report.skipped(AREA_CONFIG, "OPENAI_API_MODEL", "no model stored and the Anthropic adapter has no default; choose one in Rust");
        }
    }
    if let Some(raw) = config.remove("GEMINI_API_MODEL") {
        let _ = raw;
        report.skipped(AREA_CONFIG, "GEMINI_API_MODEL", "Gemini model is inactive while AI_PROVIDER is openai");
    }
}

pub(crate) fn map_mod_system(value: &Value, settings: &mut ImportedSettings, report: &mut ImportReport) {
    let Some(root) = value.as_object() else {
        report.skipped(AREA_MOD_SYSTEM, "mod-system.json", "root is not a JSON object");
        return;
    };
    let mut mods: Map<String, Value> = match root.get("mods") {
        Some(Value::Object(map)) => map.clone(),
        Some(_) => {
            report.skipped(AREA_MOD_SYSTEM, "mods", "mods value is not an object");
            Map::new()
        }
        None => root.clone(),
    };
    let _ = &mut mods;
    let target = &mut settings.mods;

    if let Some(raw) = mods.remove("sourceStates") {
        match raw {
            Value::Object(map) => {
                let mut count = 0usize;
                for (source, state) in map {
                    let Some(state) = state.as_str() else {
                        report.skipped(
                            AREA_MOD_SYSTEM,
                            format!("mods.sourceStates.{source}"),
                            "state is not a string",
                        );
                        continue;
                    };
                    if matches!(state, "enabled" | "matching" | "disabled") {
                        target.source_states.insert(source, state.to_owned());
                        count += 1;
                    } else {
                        report.skipped(
                            AREA_MOD_SYSTEM,
                            format!("mods.sourceStates.{source}"),
                            "unknown source state",
                        );
                    }
                }
                report.imported(AREA_MOD_SYSTEM, "mods.sourceStates", format!("mods.source_states ({count} source(s))"));
            }
            _ => report.skipped(AREA_MOD_SYSTEM, "mods.sourceStates", "value is not an object"),
        }
    }
    if let Some(raw) = mods.remove("sourceClaims") {
        if map_string_map(&raw, &mut target.source_claims, report, AREA_MOD_SYSTEM, "mods.sourceClaims", "mods.source_claims") {
            // helper reports
        }
    }
    if let Some(raw) = mods.remove("overriddenBuiltins") {
        map_string_map(&raw, &mut target.overridden_builtins, report, AREA_MOD_SYSTEM, "mods.overriddenBuiltins", "mods.overridden_builtins");
    }
    if let Some(raw) = mods.remove("sourcesOnboarding") {
        match raw {
            Value::Null => {
                target.sources_onboarding = None;
                report.imported(AREA_MOD_SYSTEM, "mods.sourcesOnboarding", "mods.sources_onboarding");
            }
            Value::String(text) => {
                target.sources_onboarding = (!text.trim().is_empty()).then_some(text);
                report.imported(AREA_MOD_SYSTEM, "mods.sourcesOnboarding", "mods.sources_onboarding");
            }
            _ => report.skipped(AREA_MOD_SYSTEM, "mods.sourcesOnboarding", "invalid onboarding value"),
        }
    }
    if mods.remove("sourcePartitions").is_some() {
        report.skipped(AREA_MOD_SYSTEM, "mods.sourcePartitions", "mod partition history has no Rust field");
    }
    if let Some(raw) = mods.remove("builtin") {
        if let Value::Object(map) = raw {
            for (id, record) in map {
                if let Some(record_obj) = record.as_object() {
                    let enabled = record_obj.get("enabled").and_then(json_bool).unwrap_or(true);
                    let changed_at = record_obj.get("changedAt").and_then(Value::as_str).map(str::to_owned);
                    target.builtin.insert(id, folia_store::ModSwitchRecord { enabled, changed_at });
                }
            }
            report.imported(AREA_MOD_SYSTEM, "mods.builtin", "mods.builtin");
        }
    }
    if let Some(raw) = mods.remove("enabled") {
        if let Value::Object(map) = raw {
            for (id, record) in map {
                if let Some(record_obj) = record.as_object() {
                    let enabled = record_obj.get("enabled").and_then(json_bool).unwrap_or(false);
                    let digest = record_obj.get("digest").and_then(Value::as_str).map(str::to_owned);
                    let confirmed_at = record_obj.get("confirmedAt").and_then(Value::as_str).map(str::to_owned);
                    target.enabled.insert(id, folia_store::ModTrustRecord { enabled, digest, confirmed_at });
                }
            }
            report.imported(AREA_MOD_SYSTEM, "mods.enabled", "mods.enabled");
        }
    }
    let mut remaining: Vec<String> = mods.keys().cloned().collect();
    remaining.sort();
    for key in remaining {
        report.skipped(AREA_MOD_SYSTEM, format!("mods.{key}"), "unmapped mod-system key");
    }
    for key in root.keys() {
        if key != "mods" {
            report.skipped(AREA_MOD_SYSTEM, key.clone(), "unmapped mod-system key");
        }
    }
}

fn map_string_map(
    raw: &Value,
    dest: &mut BTreeMap<String, String>,
    report: &mut ImportReport,
    area: &str,
    key: &str,
    target: &str,
) -> bool {
    let Some(map) = raw.as_object() else {
        report.skipped(area, key, "value is not an object");
        return false;
    };
    let mut count = 0usize;
    for (name, value) in map {
        match value.as_str() {
            Some(text) if !text.is_empty() => {
                dest.insert(name.clone(), text.to_owned());
                count += 1;
            }
            _ => report.skipped(area, format!("{key}.{name}"), "value is not a non-empty string"),
        }
    }
    report.imported(area, key, format!("{target} ({count} entr(ies))"));
    true
}
