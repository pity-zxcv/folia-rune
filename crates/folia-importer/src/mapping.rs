//! Shared value conversion helpers for the Electron -> Rust settings mapping.

use std::path::PathBuf;

use folia_core::{ArtistRef, Language, LanguagePreference, OnlineId, OnlineTrackInfo, Repeat, Rgb, Track};
use folia_store::{FrameRate, GpuPreference, GridCardStyle, GridSlideTarget, HomeTab, LibrarySuite, LogMode, WallLook, WallpaperDisplayBounds, WallpaperDisplayChoice};
use serde_json::Value;

/// Broad key-family test used only to pick the Folia localStorage origin when a Chromium profile
/// contains several origins (for example DevTools). Exact mapping happens in `renderer.rs`.
pub(crate) fn is_folia_renderer_key(key: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "folia",
        "online_provider:",
        "online_provider_",
        "navidrome_",
        "player_",
        "local_",
        "lyrics_",
        "lyric_",
        "subtitle_",
        "visualizer_",
        "stage_",
        "queue_",
        "gridview_",
        "grid_",
        "random_visualizer",
        "reduce_motion_",
        "custom_",
        "library_wall",
        "library_suite",
        "lattice_",
        "scene_",
        "show_home_tab",
        "follow_system_theme",
        "default_theme_daylight",
        "disable_",
        "enable_",
        "background_",
        "global_",
        "sleep_timer",
        "remote_",
        "command_palette_",
        "global_shortcut",
        "ponder_",
        "auto_use_best_lyric",
        "playercap_",
        "web_obs_theme_mode",
        "theme_",
        "transparent_player_background",
        "wall_tools",
        "wallpaper_",
        "minimize_to_tray",
        "close_to_tray",
        "hide_taskbar_icon",
        "prevent_display_sleep",
        "voice_input_pause",
        "mod_system_enabled",
        "gpu_preference",
        "mod_system",
        "audio_",
        "console_",
        "hidden_grid_playlists",
        "ponder_hint_visibility",
        "read",
        "use_",
    ];
    PREFIXES.iter().any(|prefix| key.starts_with(prefix)) || key.ends_with("_tuning")
}

pub(crate) fn json_string(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

pub(crate) fn json_id_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

pub(crate) fn json_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(flag) => Some(*flag),
        Value::String(text) => match text.trim() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn json_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|number| number.is_finite())
}

pub(crate) fn json_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64().or_else(|| number.as_f64().filter(|v| v.fract() == 0.0).map(|v| v as i64)),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
}

pub(crate) fn json_u64(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.trim().parse::<u64>().ok(),
        _ => None,
    }
}

pub(crate) fn stored_bool(raw: &str) -> bool {
    raw.trim() == "true"
}

pub(crate) fn parse_stored_f64(raw: &str) -> Option<f64> {
    raw.trim().parse::<f64>().ok().filter(|value| value.is_finite())
}

pub(crate) fn parse_stored_i64(raw: &str) -> Option<i64> {
    parse_stored_f64(raw).filter(|value| value.fract() == 0.0).map(|value| value as i64)
}

pub(crate) fn parse_stored_u64(raw: &str) -> Option<u64> {
    parse_stored_f64(raw).filter(|value| *value >= 0.0 && value.fract() == 0.0).map(|value| value as u64)
}

pub(crate) fn parse_bool_value(value: &Value) -> Option<bool> {
    json_bool(value)
}

pub(crate) fn parse_string_value(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        _ => None,
    }
}

pub(crate) fn parse_number_value(value: &Value) -> Option<f64> {
    json_f64(value)
}

/// Parse an Electron colour string (`#rrggbb`, `rrggbb`, or `#rgb`) into the Rust `Rgb`.
pub(crate) fn parse_hex_color(input: &str) -> Option<Rgb> {
    let trimmed = input.trim();
    let body = trimmed.strip_prefix('#').unwrap_or(trimmed);
    let expanded = if body.len() == 3 {
        body.chars().flat_map(|ch| [ch, ch]).collect::<String>()
    } else {
        body.to_owned()
    };
    if expanded.len() != 6 || !expanded.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&expanded[0..2], 16).ok()?;
    let g = u8::from_str_radix(&expanded[2..4], 16).ok()?;
    let b = u8::from_str_radix(&expanded[4..6], 16).ok()?;
    Some(Rgb { r, g, b })
}

/// `normalizeFontFamilyStack` from upstream: trim, strip surrounding quotes, drop empty and
/// case-insensitively duplicate family names.
pub(crate) fn normalize_font_stack(values: impl IntoIterator<Item = impl Into<String>>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for raw in values {
        let raw: String = raw.into();
        let normalized = raw.trim().trim_matches(['\'', '"']).trim().to_owned();
        if normalized.is_empty() {
            continue;
        }
        if seen.insert(normalized.to_lowercase()) {
            out.push(normalized);
        }
    }
    out
}

/// Upstream stores the fallback stack either as a JSON string array, as a JSON string, or as a
/// comma-separated string (older builds).
pub(crate) fn parse_font_stack(raw: &str) -> Vec<String> {
    if raw.trim().is_empty() {
        return Vec::new();
    }
    match serde_json::from_str::<Value>(raw) {
        Ok(Value::Array(items)) => normalize_font_stack(
            items.into_iter().map(|item| item.as_str().map(str::to_owned).unwrap_or_default()),
        ),
        Ok(Value::String(text)) => normalize_font_stack(text.split(',')),
        _ => normalize_font_stack(raw.split(',')),
    }
}

/// `normalizeFontWeight` from upstream: clamp 100..=900 and round to the nearest 10.
pub(crate) fn parse_font_weight(raw: &str) -> Option<u16> {
    if raw.trim().is_empty() {
        return None;
    }
    let parsed = parse_stored_f64(raw)?;
    let clamped = parsed.clamp(100.0, 900.0);
    Some(((clamped / 10.0).round() * 10.0) as u16)
}

pub(crate) fn parse_language_preference(raw: &str) -> Option<LanguagePreference> {
    let trimmed = raw.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "system" => Some(LanguagePreference::System),
        "en" | "en-us" => Some(LanguagePreference::Fixed(Language::En)),
        "zh-cn" => Some(LanguagePreference::Fixed(Language::ZhCn)),
        "zh-tw" => Some(LanguagePreference::Fixed(Language::ZhTw)),
        "in" | "id" | "id-id" => Some(LanguagePreference::Fixed(Language::In)),
        "vi" | "vi-vn" => Some(LanguagePreference::Fixed(Language::Vi)),
        "ja" | "ja-jp" => Some(LanguagePreference::Fixed(Language::Ja)),
        _ => None,
    }
}

pub(crate) fn parse_home_tab(raw: &str) -> Option<HomeTab> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "folia" => Some(HomeTab::Folia),
        "playlist" => Some(HomeTab::Playlist),
        "radio" => Some(HomeTab::Radio),
        "explore" => Some(HomeTab::Explore),
        "albums" => Some(HomeTab::Albums),
        "local" => Some(HomeTab::Local),
        "navidrome" => Some(HomeTab::Navidrome),
        _ => None,
    }
}

pub(crate) fn parse_gpu_preference(raw: &str) -> Option<GpuPreference> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "auto" => Some(GpuPreference::Auto),
        "high-performance" | "high_performance" => Some(GpuPreference::HighPerformance),
        "low-power" | "low_power" => Some(GpuPreference::LowPower),
        _ => None,
    }
}

pub(crate) fn parse_log_mode(raw: &str) -> Option<LogMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "append" => Some(LogMode::Append),
        "overwrite" => Some(LogMode::Overwrite),
        _ => None,
    }
}

pub(crate) fn parse_frame_rate(raw: &str) -> Option<FrameRate> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" | "auto" | "display" => Some(FrameRate::Display),
        "30" => Some(FrameRate::Fps30),
        "45" => Some(FrameRate::Fps45),
        "60" => Some(FrameRate::Fps60),
        "90" => Some(FrameRate::Fps90),
        "120" => Some(FrameRate::Fps120),
        _ => None,
    }
}

pub(crate) fn parse_grid_card_style(raw: &str) -> Option<GridCardStyle> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "image" => Some(GridCardStyle::Image),
        "card" => Some(GridCardStyle::Card),
        _ => None,
    }
}

pub(crate) fn parse_wall_look(raw: &str) -> Option<WallLook> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "solid" => Some(WallLook::Solid),
        "partial" => Some(WallLook::Partial),
        "clear" => Some(WallLook::Clear),
        _ => None,
    }
}

pub(crate) fn parse_grid_slide_target(raw: &str) -> Option<GridSlideTarget> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "filter" => Some(GridSlideTarget::Filter),
        "command-palette" => Some(GridSlideTarget::CommandPalette),
        _ => None,
    }
}

pub(crate) fn parse_library_suite(raw: &str) -> Option<LibrarySuite> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "bravais" => Some(LibrarySuite::Bravais),
        "grid" => Some(LibrarySuite::Grid),
        _ => None,
    }
}

pub(crate) fn parse_repeat(raw: &str) -> Option<Repeat> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" => Some(Repeat::Off),
        "all" => Some(Repeat::All),
        "one" => Some(Repeat::One),
        _ => None,
    }
}

pub(crate) fn wallpaper_display_choice(value: &Value) -> Option<WallpaperDisplayChoice> {
    let object = value.as_object()?;
    let bounds = object.get("bounds")?.as_object()?;
    let x = bounds.get("x").and_then(json_i64)? as i32;
    let y = bounds.get("y").and_then(json_i64)? as i32;
    let width = bounds.get("width").and_then(json_i64)? as i32;
    let height = bounds.get("height").and_then(json_i64)? as i32;
    let id = object.get("id").and_then(json_i64)?;
    let label = object.get("label").and_then(Value::as_str).unwrap_or_default().to_owned();
    Some(WallpaperDisplayChoice { id, bounds: WallpaperDisplayBounds { x, y, width, height }, label })
}

pub(crate) fn window_placement(value: &Value, maximized: bool) -> Option<folia_store::SavedWindowPlacement> {
    let object = value.as_object()?;
    let x = object.get("x").and_then(json_i64)? as i32;
    let y = object.get("y").and_then(json_i64)? as i32;
    let width = object.get("width").and_then(json_i64)?;
    let height = object.get("height").and_then(json_i64)?;
    if width <= 0 || height <= 0 {
        return None;
    }
    Some(folia_store::SavedWindowPlacement {
        x,
        y,
        width: width as u32,
        height: height as u32,
        scale: 1.0,
        maximized,
        full_screen: false,
        restore: None,
    })
}

pub(crate) fn artwork_cover_url(song: &Value) -> Option<String> {
    song.get("coverUrl")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| song.get("album").and_then(|album| album.get("coverUrl")).and_then(Value::as_str).map(str::to_owned))
        .filter(|url| !url.is_empty())
}

/// Convert one Electron `SongResult` (the Folia playlist / scratchpad / recent-plays snapshot
/// shape) into the Rust `Track`. Online entries come from `key` when given (`online:<provider>:<id>`
/// or `navidrome:<id>`), otherwise from `sourceRef`.
pub(crate) fn online_track_from_song(song: &Value, key_hint: Option<&str>) -> Option<Track> {
    let object = song.as_object()?;
    let (provider, online_id) = online_identity(object, key_hint)?;
    let title = object
        .get("name")
        .or_else(|| object.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())?
        .to_owned();
    let artists: Vec<ArtistRef> = object
        .get("artists")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    if let Some(name) = item.as_str() {
                        return (!name.trim().is_empty()).then(|| ArtistRef { id: String::new(), name: name.to_owned() });
                    }
                    let name = item.get("name").and_then(Value::as_str)?.to_owned();
                    if name.trim().is_empty() {
                        return None;
                    }
                    Some(ArtistRef {
                        id: item.get("id").and_then(json_id_string).unwrap_or_default(),
                        name,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let album = object.get("album");
    let album_name = album
        .and_then(|album| album.get("name").or_else(|| album.get("title")))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| object.get("albumname").and_then(Value::as_str).map(str::to_owned));
    let album_id = album.and_then(|album| album.get("id")).and_then(json_id_string).unwrap_or_default();
    let duration = object
        .get("durationMs")
        .and_then(json_f64)
        .map(|ms| ms / 1000.0)
        .or_else(|| object.get("duration").and_then(json_f64))
        .unwrap_or(0.0);
    let online = OnlineId { provider, id: online_id };
    Some(Track {
        id: online.track_id(),
        path: PathBuf::new(),
        title,
        artist: (!artists.is_empty()).then(|| artists.iter().map(|artist| artist.name.as_str()).collect::<Vec<_>>().join(", ")),
        album: album_name,
        album_artist: None,
        track_no: object.get("trackNumber").and_then(json_u64).map(|value| value as u32),
        disc_no: object.get("discNumber").and_then(json_u64).map(|value| value as u32),
        duration,
        online: Some(online),
        online_info: Some(OnlineTrackInfo {
            album_id,
            artists,
            audio_id: String::new(),
            isrc: None,
            original_name: None,
            quality_hashes: Default::default(),
        }),
        cover_url: artwork_cover_url(song),
        replay_gain: None,
        bpm: None,
        explicit: object.get("explicit").and_then(json_bool).unwrap_or(false),
        mtime: 0,
        has_embedded_lyrics: false,
    })
}

fn online_identity(object: &serde_json::Map<String, Value>, key_hint: Option<&str>) -> Option<(String, String)> {
    if let Some(key) = key_hint {
        if let Some(rest) = key.strip_prefix("online:") {
            let (provider, id) = rest.split_once(':')?;
            if !provider.is_empty() && !id.is_empty() {
                return Some((provider.to_owned(), id.to_owned()));
            }
        }
        if let Some(id) = key.strip_prefix("navidrome:") {
            if !id.is_empty() {
                return Some(("navidrome".to_owned(), id.to_owned()));
            }
        }
        if key.starts_with("local:") || key.starts_with("file:") {
            return None;
        }
    }
    let source_ref = object.get("sourceRef")?.as_object()?;
    let kind = source_ref.get("kind").and_then(Value::as_str)?;
    match kind {
        "online" => {
            let provider = source_ref
                .get("providerId")
                .or_else(|| source_ref.get("provider"))
                .and_then(Value::as_str)?
                .to_owned();
            let id = object.get("id").and_then(json_id_string)?;
            (!provider.is_empty() && !id.is_empty()).then_some((provider, id))
        }
        "navidrome" => {
            let id = object.get("id").and_then(json_id_string)?;
            (!id.is_empty()).then_some(("navidrome".to_owned(), id))
        }
        _ => None,
    }
}

/// The playback key an upstream song snapshot belongs to, when it is an online track.
pub(crate) fn online_playback_key(song: &Value) -> Option<String> {
    let object = song.as_object()?;
    let (provider, id) = online_identity(object, None)?;
    let key = if provider == "navidrome" { format!("navidrome:{id}") } else { format!("online:{provider}:{id}") };
    Some(key)
}
