//! Mapping of the Electron renderer `localStorage` keys into Rust config domains.

use std::collections::BTreeMap;

use folia_core::{
    AnimationIntensity, AudioEffects, AudioQuality, EqualizerModCurve, EqualizerSettings, EqualizerSlot, LanguagePreference,
    LyricRenderQuality, RoomOutput, SceneId, SceneQuality, SubtitleContentMode, WordColor,
};
use folia_store::{
    ChromeVisibilityMode, CommandUse, FontSettings, FontStyle, HifiDsdMode, LibrarySuite, LocalLyricFormat, LocalLyricsPriority,
    MotionSettings, PlaybackEntryView, PonderHintVisibility, RecentPlayEntry, RemoteBackground, RemoteSource,
    ScratchpadEntry, ScratchpadHandleStyle, SubtitleLayout, TitlebarSide, TrackPillMode, TransitionMode, WallForm,
    WebObsThemeMode,
};
use serde_json::Value;

use crate::mapping::*;
use crate::report::ImportReport;
use crate::sessions::{navidrome_session_payload, ImportedSession};
use crate::settings::ImportedSettings;
use crate::storage::json_to_toml;
use crate::deferred::{DeferredInput, PendingLyricOffset, PendingRecentPlay, PendingScratchpadEntry, SongMeta};

const AREA: &str = "localStorage";

fn take_bool(values: &mut BTreeMap<String, String>, key: &str, report: &mut ImportReport, target: &str) -> Option<bool> {
    values.remove(key).map(|raw| {
        let flag = stored_bool(&raw);
        report.imported(AREA, key, target);
        flag
    })
}

fn map_bool(values: &mut BTreeMap<String, String>, key: &str, dest: &mut bool, report: &mut ImportReport, target: &str) {
    if let Some(flag) = take_bool(values, key, report, target) {
        *dest = flag;
    }
}

fn map_string(values: &mut BTreeMap<String, String>, key: &str, dest: &mut String, report: &mut ImportReport, target: &str) {
    if let Some(raw) = values.remove(key) {
        *dest = raw;
        report.imported(AREA, key, target);
    }
}

fn map_number_f32(
    values: &mut BTreeMap<String, String>,
    key: &str,
    dest: &mut f32,
    report: &mut ImportReport,
    target: &str,
    clamp: Option<(f32, f32)>,
) {
    if let Some(raw) = values.remove(key) {
        match parse_stored_f64(&raw) {
            Some(number) => {
                let mut value = number as f32;
                if let Some((min, max)) = clamp {
                    value = value.clamp(min, max);
                }
                *dest = value;
                report.imported(AREA, key, target);
            }
            None => report.skipped(AREA, key, "invalid number value"),
        }
    }
}

fn map_number_f64(
    values: &mut BTreeMap<String, String>,
    key: &str,
    dest: &mut f64,
    report: &mut ImportReport,
    target: &str,
    clamp: Option<(f64, f64)>,
) {
    if let Some(raw) = values.remove(key) {
        match parse_stored_f64(&raw) {
            Some(number) => {
                *dest = match clamp {
                    Some((min, max)) => number.clamp(min, max),
                    None => number,
                };
                report.imported(AREA, key, target);
            }
            None => report.skipped(AREA, key, "invalid number value"),
        }
    }
}

fn skip_key(values: &mut BTreeMap<String, String>, key: &str, report: &mut ImportReport, reason: &str) {
    if values.remove(key).is_some() {
        report.skipped(AREA, key, reason);
    }
}

fn skip_prefix(values: &mut BTreeMap<String, String>, prefix: &str, report: &mut ImportReport, reason: &str) {
    let keys: Vec<String> = values.keys().filter(|key| key.starts_with(prefix)).cloned().collect();
    for key in keys {
        values.remove(&key);
        report.skipped(AREA, key, reason);
    }
}

fn parse_language_string(raw: &str) -> Option<LanguagePreference> {
    parse_language_preference(raw)
}

fn parse_animation_intensity(raw: &str) -> Option<AnimationIntensity> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "calm" => Some(AnimationIntensity::Calm),
        "normal" => Some(AnimationIntensity::Normal),
        "chaotic" => Some(AnimationIntensity::Chaotic),
        _ => None,
    }
}

fn parse_color_theme(value: &Value, fallback_name: &str) -> Option<folia_store::StoredTheme> {
    let object = value.as_object()?;
    let name = object
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(fallback_name)
        .to_owned();
    let background = object.get("backgroundColor").or_else(|| object.get("background")).and_then(Value::as_str).and_then(parse_hex_color)?;
    let primary = object.get("primaryColor").or_else(|| object.get("primary")).and_then(Value::as_str).and_then(parse_hex_color)?;
    let accent = object.get("accentColor").or_else(|| object.get("accent")).and_then(Value::as_str).and_then(parse_hex_color)?;
    let secondary = object.get("secondaryColor").or_else(|| object.get("secondary")).and_then(Value::as_str).and_then(parse_hex_color)?;
    let word_colors = object
        .get("wordColors")
        .and_then(|raw| serde_json::from_value::<Vec<WordColor>>(raw.clone()).ok())
        .unwrap_or_default();
    let lyrics_icons = object
        .get("lyricsIcons")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    let description = object
        .get("description")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|description| !description.is_empty())
        .map(str::to_owned);
    Some(folia_store::StoredTheme { name, background, primary, accent, secondary, word_colors, lyrics_icons, description })
}

fn parse_dual_theme(raw: &str) -> Option<folia_store::DualTheme> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let object = value.as_object()?;
    let light = parse_color_theme(object.get("light")?, "Theme Park Light")?;
    let dark = parse_color_theme(object.get("dark")?, "Theme Park Dark")?;
    Some(folia_store::DualTheme { light, dark })
}

fn parse_font_style(raw: &str) -> Option<FontStyle> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "sans" => Some(FontStyle::Sans),
        "serif" => Some(FontStyle::Serif),
        "mono" => Some(FontStyle::Mono),
        "custom" => Some(FontStyle::Custom),
        _ => None,
    }
}

fn parse_subtitle_content_mode(raw: &str) -> Option<SubtitleContentMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "translation" => Some(SubtitleContentMode::Translation),
        "romanization" => Some(SubtitleContentMode::Romanization),
        "both" => Some(SubtitleContentMode::Both),
        "none" => Some(SubtitleContentMode::None),
        _ => None,
    }
}

fn map_font_fields(raw: &str) -> FontSettings {
    let mut font = FontSettings::default();
    let value: Value = match serde_json::from_str(raw) {
        Ok(value) => value,
        Err(_) => return font,
    };
    let Some(object) = value.as_object() else { return font };
    if object.get("source").and_then(Value::as_str) == Some("uploaded") {
        // Uploaded font files are not copied; keeping the stored base style is safer than naming
        // a family that is not installed on this machine.
        return font;
    }
    if let Some(family) = object.get("family").and_then(Value::as_str).map(str::trim).filter(|family| !family.is_empty()) {
        font.style = FontStyle::Custom;
        font.family = Some(family.to_owned());
    }
    font
}

fn map_effects(value: Option<&Value>) -> AudioEffects {
    let mut effects = AudioEffects::default();
    let Some(object) = value.and_then(Value::as_object) else { return effects };
    for (key, slot) in [
        ("highpass", &mut effects.highpass),
        ("lowpass", &mut effects.lowpass),
        ("drive", &mut effects.drive),
        ("crush", &mut effects.crush),
        ("wow", &mut effects.wow),
        ("noise", &mut effects.noise),
        ("width", &mut effects.width),
        ("space", &mut effects.space),
        ("punch", &mut effects.punch),
    ] {
        if let Some(number) = object.get(key).and_then(json_f64) {
            *slot = number as f32;
        }
    }
    effects.clamped()
}

fn map_gains(value: Option<&Value>) -> [f32; 10] {
    let items: Vec<f32> = value
        .and_then(Value::as_array)
        .map(|items| items.iter().map(|item| json_f64(item).unwrap_or(0.0) as f32).collect())
        .unwrap_or_default();
    EqualizerSettings::normalized_gains(&items)
}

fn parse_external_equalizer(raw: &str) -> Option<EqualizerSettings> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let object = value.as_object()?;
    let mut settings = EqualizerSettings::default();
    settings.enabled = object.get("enabled").and_then(json_bool).unwrap_or(false);
    settings.gains = map_gains(object.get("gains"));
    if let Some(preset) = object.get("preset").and_then(Value::as_str).map(str::trim).filter(|preset| !preset.is_empty()) {
        settings.preset = preset.to_owned();
    }
    if let Some(effects) = object.get("effects") {
        settings.effects = map_effects(Some(effects));
    }
    if let Some(slots) = object.get("customSlots").and_then(Value::as_array) {
        for (index, slot) in slots.iter().take(2).enumerate() {
            if let Some(slot_object) = slot.as_object() {
                settings.custom_slots[index] = EqualizerSlot {
                    gains: map_gains(slot_object.get("gains")),
                    effects: map_effects(slot_object.get("effects")),
                };
            }
        }
    }
    Some(settings)
}

fn parse_equalizer_mod_curve(raw: &str) -> Option<EqualizerModCurve> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let object = value.as_object()?;
    if object.get("v").and_then(json_i64) != Some(1) {
        return None;
    }
    let mod_id = object.get("modId").and_then(Value::as_str).map(str::trim).filter(|id| !id.is_empty())?.to_owned();
    let mod_name = object
        .get("modName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(&mod_id)
        .to_owned();
    let base = object.get("base")?.as_object()?;
    let base_preset = base
        .get("preset")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|preset| !preset.is_empty())
        .unwrap_or("flat")
        .to_owned();
    let curve = EqualizerModCurve {
        mod_id,
        mod_name,
        gains: EqualizerSettings::normalized_mod_curve_gains(&map_gains(object.get("gains"))),
        base_preset,
        base_gains: map_gains(base.get("gains")),
        base_effects: map_effects(base.get("effects")),
    };
    Some(curve)
}

fn parse_remote_layout(raw: &str) -> Option<(u8, [RemoteSource; 4])> {
    let parts: Vec<&str> = raw.split('|').collect();
    if parts.len() != 3 {
        return None;
    }
    let pairs: u8 = match parts[0].trim() {
        "1" => 1,
        "2" => 2,
        _ => return None,
    };
    let main_source = |value: &str| match value {
        "original" => Some(RemoteSource::Original),
        "translation" => Some(RemoteSource::Translation),
        "romanization" => Some(RemoteSource::Romanization),
        _ => None,
    };
    let sub_source = |value: &str| match value {
        "auto" => Some(RemoteSource::Auto),
        "translation" => Some(RemoteSource::Translation),
        "romanization" => Some(RemoteSource::Romanization),
        "original" => Some(RemoteSource::Original),
        "none" => Some(RemoteSource::None),
        _ => None,
    };
    let mut rows = [RemoteSource::Original; 4];
    for (pair_index, part) in parts.iter().skip(1).enumerate() {
        let pieces: Vec<&str> = part.split('+').collect();
        if pieces.len() != 2 {
            return None;
        }
        rows[pair_index * 2] = main_source(pieces[0].trim())?;
        rows[pair_index * 2 + 1] = sub_source(pieces[1].trim())?;
    }
    Some((pairs, rows))
}

fn parse_language_quality(raw: &str) -> Option<AudioQuality> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "standard" | "low" => Some(AudioQuality::Standard),
        "high" | "exhigh" => Some(AudioQuality::High),
        "ultra" => Some(AudioQuality::Ultra),
        "lossless" => Some(AudioQuality::Lossless),
        "hires" => Some(AudioQuality::Hires),
        _ => None,
    }
}

fn parse_replay_gain(raw: &str) -> Option<folia_store::ReplayGainMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "off" => Some(folia_store::ReplayGainMode::Off),
        "auto" => Some(folia_store::ReplayGainMode::Auto),
        "track" => Some(folia_store::ReplayGainMode::Track),
        "album" => Some(folia_store::ReplayGainMode::Album),
        _ => None,
    }
}

fn parse_transition_mode(raw: &str) -> Option<TransitionMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "crossfade" => Some(TransitionMode::Crossfade),
        "automix" => Some(TransitionMode::Automix),
        _ => None,
    }
}

fn parse_entry_view(raw: &str) -> Option<PlaybackEntryView> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "player" => Some(PlaybackEntryView::Player),
        "lattice" => Some(PlaybackEntryView::Lattice),
        "stay" => Some(PlaybackEntryView::Stay),
        _ => None,
    }
}

fn parse_chrome_visibility(raw: &str) -> Option<ChromeVisibilityMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "auto-hide" => Some(ChromeVisibilityMode::AutoHide),
        "always-visible" => Some(ChromeVisibilityMode::AlwaysVisible),
        "always-hidden" => Some(ChromeVisibilityMode::AlwaysHidden),
        _ => None,
    }
}

fn parse_dsd_mode(raw: &str) -> Option<HifiDsdMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "pcm" => Some(HifiDsdMode::Pcm),
        "dop" => Some(HifiDsdMode::Dop),
        _ => None,
    }
}

fn parse_stage_mode(raw: &str) -> Option<TrackPillMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "auto" => Some(TrackPillMode::Auto),
        "always" => Some(TrackPillMode::Always),
        "never" => Some(TrackPillMode::Never),
        _ => None,
    }
}

fn parse_player_cap_time_basis(raw: &str) -> Option<folia_store::PlayerCapTimeBasis> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "timestamp" => Some(folia_store::PlayerCapTimeBasis::Timestamp),
        "play_time" => Some(folia_store::PlayerCapTimeBasis::PlayTime),
        _ => None,
    }
}

fn parse_web_obs_theme(raw: &str) -> Option<WebObsThemeMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "static" => Some(WebObsThemeMode::Static),
        "builtin" => Some(WebObsThemeMode::Builtin),
        "ai" => Some(WebObsThemeMode::Ai),
        _ => None,
    }
}

fn parse_local_lyric_format(raw: &str) -> Option<LocalLyricFormat> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "lrc" => Some(LocalLyricFormat::Lrc),
        "vtt" => Some(LocalLyricFormat::Vtt),
        "ttml" => Some(LocalLyricFormat::Ttml),
        "qrc" => Some(LocalLyricFormat::Qrc),
        "yrc" => Some(LocalLyricFormat::Yrc),
        "krc" => Some(LocalLyricFormat::Krc),
        _ => None,
    }
}

fn parse_scratchpad_handle_style(raw: &str) -> Option<ScratchpadHandleStyle> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "strip" => Some(ScratchpadHandleStyle::Strip),
        "line" => Some(ScratchpadHandleStyle::Line),
        "dot" => Some(ScratchpadHandleStyle::Dot),
        "shapes" => Some(ScratchpadHandleStyle::Shapes),
        _ => None,
    }
}

fn parse_ponder_visibility(raw: &str) -> Option<PonderHintVisibility> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "always" => Some(PonderHintVisibility::Always),
        "unseen" => Some(PonderHintVisibility::Unseen),
        "off" => Some(PonderHintVisibility::Off),
        _ => None,
    }
}

fn parse_titlebar_side(raw: &str) -> Option<TitlebarSide> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "left" => Some(TitlebarSide::Left),
        "right" => Some(TitlebarSide::Right),
        _ => None,
    }
}

fn parse_remote_background(raw: &str) -> Option<RemoteBackground> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "default" => Some(RemoteBackground::Default),
        "cover" => Some(RemoteBackground::Cover),
        "transparent" => Some(RemoteBackground::Transparent),
        _ => None,
    }
}

fn parse_pinyin_key(raw: &str) -> Option<String> {
    let key = raw.trim().to_ascii_lowercase();
    if let Some(letter) = key.strip_prefix("key") {
        if letter.len() == 1 && letter.as_bytes()[0].is_ascii_alphabetic() {
            return Some(format!("Key{}", letter.to_ascii_uppercase()));
        }
    }
    if let Some(digit) = key.strip_prefix("digit") {
        if digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit() {
            return Some(format!("Digit{digit}"));
        }
    }
    if let Some(number) = key.strip_prefix('f') {
        if let Ok(value) = number.parse::<u8>() {
            if (1..=24).contains(&value) && number == value.to_string() {
                return Some(format!("F{value}"));
            }
        }
    }
    None
}

fn shortcut_key_code(key: &str) -> Option<String> {
    let key = key.trim();
    if key.len() == 1 {
        let byte = key.as_bytes()[0];
        if byte.is_ascii_alphabetic() {
            return Some(format!("Key{}", key.to_ascii_uppercase()));
        }
        if byte.is_ascii_digit() {
            return Some(format!("Digit{key}"));
        }
    }
    let lowered = key.to_ascii_lowercase();
    if let Some(code) = parse_pinyin_key(&lowered) {
        return Some(code);
    }
    match lowered.as_str() {
        "space" => Some("Space".to_owned()),
        "tab" => Some("Tab".to_owned()),
        "enter" => Some("Enter".to_owned()),
        "backspace" => Some("Backspace".to_owned()),
        "delete" => Some("Delete".to_owned()),
        "insert" => Some("Insert".to_owned()),
        "up" => Some("ArrowUp".to_owned()),
        "down" => Some("ArrowDown".to_owned()),
        "left" => Some("ArrowLeft".to_owned()),
        "right" => Some("ArrowRight".to_owned()),
        "home" => Some("Home".to_owned()),
        "end" => Some("End".to_owned()),
        "pageup" => Some("PageUp".to_owned()),
        "pagedown" => Some("PageDown".to_owned()),
        _ => None,
    }
}

fn shortcut_accelerator(key: &str, modifiers: &[String]) -> Option<String> {
    let code = shortcut_key_code(key)?;
    let has = |name: &str| modifiers.iter().any(|modifier| modifier == name);
    let mut parts: Vec<&str> = Vec::new();
    if has("shift") {
        parts.push("shift");
    }
    if has("control") || has("ctrl") {
        parts.push("ctrl");
    }
    if has("alt") {
        parts.push("alt");
    }
    if has("meta") {
        parts.push("meta");
    }
    if parts.is_empty() {
        return Some(code);
    }
    Some(format!("{}+{code}", parts.join("+")))
}

fn map_hotkeys(values: &mut BTreeMap<String, String>, settings: &mut ImportedSettings, report: &mut ImportReport) {
    let Some(raw) = values.remove("global_shortcut_bindings") else { return };
    let value: Value = match serde_json::from_str(&raw) {
        Ok(value) => value,
        Err(_) => {
            report.skipped(AREA, "global_shortcut_bindings", "invalid JSON value");
            return;
        }
    };
    let Some(items) = value.as_array() else {
        report.skipped(AREA, "global_shortcut_bindings", "value is not an array");
        return;
    };
    for (slot, item) in items.iter().enumerate().take(5) {
        let Some(binding) = item.as_object() else { continue };
        let command_id = binding.get("commandId").and_then(Value::as_str).filter(|id| !id.is_empty());
        let Some(command_id) = command_id else { continue };
        let field = match command_id {
            "playback-toggle" | "playback-pause" => "play_pause",
            "playback-next" => "next",
            "playback-prev" => "previous",
            "playback-volume-up" => "volume_up",
            "playback-volume-down" => "volume_down",
            _ => {
                report.skipped(
                    AREA,
                    format!("global_shortcut_bindings[{slot}]"),
                    "command has no Rust HotkeyBindings slot",
                );
                continue;
            }
        };
        let key = binding.get("key").and_then(Value::as_str).filter(|key| !key.trim().is_empty());
        let modifiers: Vec<String> = match binding.get("modifiers") {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(Value::as_str)
                .filter(|modifier| matches!(*modifier, "control" | "alt" | "shift" | "meta" | "ctrl"))
                .map(str::to_owned)
                .collect(),
            _ => vec!["control".to_owned(), "alt".to_owned(), "shift".to_owned()],
        };
        let accelerator = match key {
            Some(key) => match shortcut_accelerator(key, &modifiers) {
                Some(accelerator) => accelerator,
                None => {
                    report.skipped(
                        AREA,
                        format!("global_shortcut_bindings[{slot}]"),
                        "unsupported shortcut key",
                    );
                    continue;
                }
            },
            None => String::new(),
        };
        let target = match field {
            "play_pause" => &mut settings.desktop.hotkeys.play_pause,
            "next" => &mut settings.desktop.hotkeys.next,
            "previous" => &mut settings.desktop.hotkeys.previous,
            "volume_up" => &mut settings.desktop.hotkeys.volume_up,
            "volume_down" => &mut settings.desktop.hotkeys.volume_down,
            _ => continue,
        };
        *target = accelerator;
        report.imported(AREA, format!("global_shortcut_bindings[{slot}]"), format!("desktop.hotkeys.{field}"));
    }
}

fn song_meta(song: &Value) -> Option<SongMeta> {
    let title = song
        .get("name")
        .or_else(|| song.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|title| !title.is_empty())?
        .to_owned();
    let artists = song
        .get("artists")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    item.as_str().map(str::to_owned).or_else(|| item.get("name").and_then(Value::as_str).map(str::to_owned))
                })
                .filter(|name| !name.trim().is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let album = song
        .get("album")
        .and_then(|album| album.get("name").or_else(|| album.get("title")))
        .and_then(Value::as_str)
        .or_else(|| song.get("albumname").and_then(Value::as_str))
        .map(str::trim)
        .filter(|album| !album.is_empty())
        .map(str::to_owned);
    let duration_ms = song
        .get("durationMs")
        .or_else(|| song.get("duration"))
        .and_then(json_f64)
        .unwrap_or(0.0);
    Some(SongMeta { title, artists, album, duration_ms })
}

fn local_song_id(song: &Value) -> Option<String> {
    song.get("localRef")
        .and_then(|local| local.get("songId"))
        .and_then(json_id_string)
        .or_else(|| {
            (song.get("isLocal").and_then(json_bool) == Some(true)
                || song.get("sourceRef").and_then(|source| source.get("kind")).and_then(Value::as_str) == Some("local"))
                .then(|| song.get("id").and_then(json_id_string))
                .flatten()
        })
}

fn map_recent_plays(raw: &str, settings: &mut ImportedSettings, deferred: &mut DeferredInput, report: &mut ImportReport) {
    let value: Value = match serde_json::from_str(raw) {
        Ok(value) => value,
        Err(_) => {
            report.skipped(AREA, "folia_recent_plays", "invalid JSON value");
            return;
        }
    };
    let Some(scopes) = value.as_object() else {
        report.skipped(AREA, "folia_recent_plays", "value is not an object");
        return;
    };
    let mut imported_scopes = 0usize;
    let mut imported_entries = 0usize;
    let mut skipped_local = 0usize;
    let mut queued_local = 0usize;
    let mut out = folia_store::RecentPlays::default();
    for (scope, list) in scopes {
        let Some(entries) = list.as_array() else { continue };
        let mut plays = Vec::new();
        for play in entries {
            let Some(song) = play.get("song") else { continue };
            let Some(key) = online_playback_key(song) else {
                if let Some(meta) = song_meta(song) {
                    let days = play
                        .get("days")
                        .and_then(Value::as_array)
                        .map(|days| {
                            days.iter()
                                .filter_map(|day| {
                                    let pair = day.as_array()?;
                                    Some((pair.first().and_then(json_i64)?, pair.get(1).and_then(json_i64)?))
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    deferred.recent_plays.push(PendingRecentPlay {
                        scope: scope.clone(),
                        electron_song_id: local_song_id(song),
                        metadata: meta,
                        at: play.get("at").and_then(json_i64).unwrap_or(0),
                        heard_at: play.get("heardAt").and_then(json_i64).unwrap_or(0),
                        days,
                        checked: play.get("checked").and_then(json_bool).unwrap_or(false),
                    });
                    queued_local += 1;
                } else {
                    skipped_local += 1;
                }
                continue;
            };
            if let Some(track) = online_track_from_song(song, None) {
                if let Some(online) = &track.online {
                    deferred.record_online_provider(song, &online.provider);
                }
            }
            let title = song
                .get("name")
                .or_else(|| song.get("title"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|title| !title.is_empty())
                .unwrap_or("Unknown Song")
                .to_owned();
            let artist = song
                .get("artists")
                .and_then(Value::as_array)
                .map(|artists| {
                    artists
                        .iter()
                        .filter_map(|artist| artist.get("name").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .filter(|artist| !artist.is_empty());
            let album = song
                .get("album")
                .and_then(|album| album.get("name"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let at = play.get("at").and_then(json_i64).unwrap_or(0);
            let heard_at = play.get("heardAt").and_then(json_i64).unwrap_or(0);
            let days = play
                .get("days")
                .and_then(Value::as_array)
                .map(|days| {
                    days.iter()
                        .filter_map(|day| {
                            let pair = day.as_array()?;
                            Some((pair.first().and_then(json_i64)?, pair.get(1).and_then(json_i64)?))
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let checked = play.get("checked").and_then(json_bool).unwrap_or(false);
            plays.push(RecentPlayEntry { key, title, artist, album, at, heard_at, days, checked });
            imported_entries += 1;
        }
        if !plays.is_empty() {
            imported_scopes += 1;
            out.scopes.insert(scope.clone(), plays);
        }
    }
    settings.recent_plays = out;
    if imported_scopes > 0 {
        report.imported(
            AREA,
            "folia_recent_plays",
            format!("recent_plays.scopes ({imported_scopes} scope(s), {imported_entries} entry(ies))"),
        );
    } else if skipped_local == 0 {
        report.skipped(AREA, "folia_recent_plays", "no usable recent-play entries");
    }
    if skipped_local > 0 {
        report.skipped(
            AREA,
            "folia_recent_plays/entries",
            format!(
                "{skipped_local} recent play(s) skipped: no usable local song id or metadata"
            ),
        );
    }
    if queued_local > 0 {
        report.skipped(
            AREA,
            "folia_recent_plays/entries",
            format!("{queued_local} local recent play(s) queued in the import marker for post-scan matching"),
        );
    }
}

fn map_scratchpad(raw: &str, settings: &mut ImportedSettings, deferred: &mut DeferredInput, report: &mut ImportReport) {
    let value: Value = match serde_json::from_str(raw) {
        Ok(value) => value,
        Err(_) => {
            report.skipped(AREA, "folia_scratchpad_entries", "invalid JSON value");
            return;
        }
    };
    let Some(object) = value.as_object() else {
        report.skipped(AREA, "folia_scratchpad_entries", "value is not an object");
        return;
    };
    if object.get("version").and_then(json_i64) != Some(1) {
        report.skipped(AREA, "folia_scratchpad_entries", "unknown scratchpad storage version");
        return;
    }
    let Some(items) = object.get("entries").and_then(Value::as_array) else {
        report.skipped(AREA, "folia_scratchpad_entries", "entries is not an array");
        return;
    };
    let mut entries = Vec::new();
    let mut skipped = 0usize;
    let mut queued_local = 0usize;
    for (order, item) in items.iter().enumerate() {
        let Some(entry) = item.as_object() else {
            skipped += 1;
            continue;
        };
        let Some(song) = entry.get("song") else {
            skipped += 1;
            continue;
        };
        let key_hint = entry.get("key").and_then(Value::as_str);
        let key_is_local = key_hint.is_some_and(|key| key.starts_with("local:"))
            || song.get("isLocal").and_then(json_bool) == Some(true)
            || song.get("localRef").is_some();
        if key_is_local {
            if let Some(meta) = song_meta(song) {
                let electron_song_id = local_song_id(song)
                    .or_else(|| key_hint.and_then(|key| key.strip_prefix("local:").map(str::to_owned)));
                deferred.scratchpad.push(PendingScratchpadEntry {
                    electron_key: key_hint.map(str::to_owned).unwrap_or_else(|| format!("local:{}", electron_song_id.clone().unwrap_or_default())),
                    electron_song_id,
                    metadata: meta,
                    added_at_ms: entry.get("addedAt").and_then(json_i64).unwrap_or(0),
                    origin_label: entry
                        .get("origin")
                        .and_then(|origin| origin.get("label"))
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    order,
                });
                queued_local += 1;
            } else {
                skipped += 1;
            }
            continue;
        }
        let Some(track) = online_track_from_song(song, key_hint) else {
            skipped += 1;
            continue;
        };
        if let Some(online) = &track.online {
            deferred.record_online_provider(song, &online.provider);
        }
        let key = entry
            .get("key")
            .and_then(Value::as_str)
            .filter(|key| !key.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| folia_store::track_key(&track));
        entries.push(ScratchpadEntry {
            key,
            song: track,
            added_at_ms: entry.get("addedAt").and_then(json_i64).unwrap_or(0),
            origin_label: entry
                .get("origin")
                .and_then(|origin| origin.get("label"))
                .and_then(Value::as_str)
                .map(str::to_owned),
        });
    }
    settings.scratchpad = folia_store::ScratchpadEntries { entries };
    if !settings.scratchpad.entries.is_empty() {
        report.imported(
            AREA,
            "folia_scratchpad_entries",
            format!("scratchpad.entries ({} online entr(ies))", settings.scratchpad.entries.len()),
        );
    } else if skipped == 0 {
        report.skipped(AREA, "folia_scratchpad_entries", "scratchpad is empty");
    }
    if skipped > 0 {
        report.skipped(
            AREA,
            "folia_scratchpad_entries/entries",
            format!("{skipped} scratchpad entry(ies) skipped: no usable local song metadata or online snapshot"),
        );
    }
    if queued_local > 0 {
        report.skipped(
            AREA,
            "folia_scratchpad_entries/entries",
            format!("{queued_local} local scratchpad entry(ies) queued in the import marker for post-scan matching"),
        );
    }
}

pub(crate) fn map_local_storage(
    values: &mut BTreeMap<String, String>,
    settings: &mut ImportedSettings,
    sessions: &mut Vec<ImportedSession>,
    deferred: &mut DeferredInput,
    report: &mut ImportReport,
) {
    // --- theme and appearance -----------------------------------------------------------------
    let custom_theme_preferred = take_bool(values, "custom_theme_preferred", report, "song_theme.prefer_custom");
    let mut custom_dual_theme = None;
    if let Some(raw) = values.remove("custom_dual_theme") {
        match parse_dual_theme(&raw) {
            Some(theme) => {
                custom_dual_theme = Some(theme.clone());
                settings.theme.custom_dual_theme = Some(theme);
                report.imported(AREA, "custom_dual_theme", "theme.custom_dual_theme");
            }
            None => report.skipped(AREA, "custom_dual_theme", "custom theme JSON is not a valid DualTheme"),
        }
    }
    let pointer = values.remove("last_applied_theme_pointer").map(|raw| raw.trim().to_ascii_lowercase());
    if let Some(pointer) = &pointer {
        if !matches!(pointer.as_str(), "default" | "ai" | "custom") {
            report.skipped(AREA, "last_applied_theme_pointer", "unknown theme pointer value");
        }
    }

    let mut auto_switch = None;
    if let Some(raw) = values.remove("theme_auto_switch_enabled") {
        auto_switch = Some(raw.trim() != "false");
        report.imported(AREA, "theme_auto_switch_enabled", "song_theme.auto_switch");
    }
    let mut auto_generate = None;
    if let Some(raw) = values.remove("theme_auto_generate_enabled") {
        auto_generate = Some(stored_bool(&raw));
        report.imported(AREA, "theme_auto_generate_enabled", "song_theme.auto_generate");
    }
    let mut generation_source = None;
    if let Some(raw) = values.remove("theme_generation_source") {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ai" => {
                generation_source = Some(folia_store::ThemeGenerationSource::Ai);
                report.imported(AREA, "theme_generation_source", "song_theme.generation_source");
            }
            "cover" => {
                generation_source = Some(folia_store::ThemeGenerationSource::Cover);
                report.imported(AREA, "theme_generation_source", "song_theme.generation_source");
            }
            _ => report.skipped(AREA, "theme_generation_source", "unknown theme generation source"),
        }
    }
    {
        let mut song_theme = settings.song_theme.clone();
        let prefer_custom = custom_theme_preferred.unwrap_or(false);
        let mut auto_switch = auto_switch.unwrap_or(song_theme.auto_switch);
        let mut auto_generate = auto_generate.unwrap_or(song_theme.auto_generate);
        if prefer_custom {
            auto_switch = false;
            auto_generate = false;
        }
        if !auto_switch {
            auto_generate = false;
        }
        song_theme.auto_switch = auto_switch;
        song_theme.auto_generate = auto_generate;
        song_theme.prefer_custom = prefer_custom;
        if let Some(source) = generation_source {
            song_theme.generation_source = source;
        }
        settings.song_theme = song_theme;
    }
    let source = if custom_theme_preferred == Some(true) && custom_dual_theme.is_some() {
        folia_store::ThemeSource::Custom
    } else {
        match pointer.as_deref() {
            Some("ai") => folia_store::ThemeSource::Ai,
            Some("custom") if custom_dual_theme.is_some() => folia_store::ThemeSource::Custom,
            _ => folia_store::ThemeSource::Default,
        }
    };
    settings.theme.source = source;
    if pointer.is_some() {
        report.imported(AREA, "last_applied_theme_pointer", "theme.source");
    }

    if let Some(raw) = values.remove("theme_animation_intensity") {
        match parse_animation_intensity(&raw) {
            Some(intensity) => {
                settings.appearance.animation_intensity = intensity;
                report.imported(AREA, "theme_animation_intensity", "appearance.animation_intensity");
            }
            None => report.skipped(AREA, "theme_animation_intensity", "unknown animation intensity"),
        }
    }
    map_bool(values, "follow_system_theme", &mut settings.appearance.follow_system_theme, report, "appearance.follow_system_theme");
    map_bool(values, "use_cover_color_bg", &mut settings.appearance.use_cover_color_bg, report, "appearance.use_cover_color_bg");
    if let Some(raw) = values.remove("default_theme_daylight") {
        settings.appearance.theme = if stored_bool(&raw) {
            folia_store::ThemeMode::Light
        } else {
            folia_store::ThemeMode::Dark
        };
        report.imported(AREA, "default_theme_daylight", "appearance.theme");
    }
    map_bool(values, "static_mode", &mut settings.graphics.static_mode, report, "graphics.static_mode");
    if let Some(raw) = values.remove("disable_home_dynamic_background") {
        settings.graphics.disable_home_dynamic_background = stored_bool(&raw);
        report.imported(AREA, "disable_home_dynamic_background", "graphics.disable_home_dynamic_background");
        if values.remove("enable_home_dynamic_background").is_some() {
            report.skipped(AREA, "enable_home_dynamic_background", "legacy fallback shadowed by disable_home_dynamic_background");
        }
    } else if let Some(raw) = values.remove("enable_home_dynamic_background") {
        settings.graphics.disable_home_dynamic_background = !stored_bool(&raw);
        report.imported(AREA, "enable_home_dynamic_background", "graphics.disable_home_dynamic_background (legacy fallback)");
    }
    map_bool(values, "enable_player_page_native_blur", &mut settings.graphics.enable_player_page_native_blur, report, "graphics.enable_player_page_native_blur");
    map_bool(values, "background_throttling", &mut settings.graphics.background_throttling, report, "graphics.background_throttling");
    if let Some(raw) = values.remove("gpu_preference") {
        match parse_gpu_preference(&raw) {
            Some(preference) => {
                settings.graphics.gpu_preference = preference;
                report.imported(AREA, "gpu_preference", "graphics.gpu_preference");
            }
            None => report.skipped(AREA, "gpu_preference", "unknown GPU preference value"),
        }
    }

    if let Some(raw) = values.remove("visualizer_mode") {
        let mode = raw.trim();
        settings.appearance.visualizer = if mode == "cadenze" || mode == "cadenza" { "cadenza".to_owned() } else { mode.to_owned() };
        report.imported(AREA, "visualizer_mode", "appearance.visualizer");
    }
    map_bool(values, "random_visualizer_mode_per_song", &mut settings.appearance.visualizer_random_per_song, report, "appearance.visualizer_random_per_song");
    if let Some(raw) = values.remove("random_visualizer_modes") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Array(items)) => {
                settings.appearance.visualizer_random_modes = items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|mode| !mode.is_empty())
                    .map(str::to_owned)
                    .collect();
                report.imported(AREA, "random_visualizer_modes", "appearance.visualizer_random_modes");
            }
            _ => report.skipped(AREA, "random_visualizer_modes", "value is not a JSON string array"),
        }
    }
    if let Some(raw) = values.remove("visualizer_background_mode") {
        let mode = raw.trim();
        settings.appearance.visualizer_background_mode = (!mode.is_empty()).then(|| mode.to_owned());
        report.imported(AREA, "visualizer_background_mode", "appearance.visualizer_background_mode");
    }
    map_bool(values, "disable_visualizer_vignette", &mut settings.appearance.disable_visualizer_vignette, report, "appearance.disable_visualizer_vignette");
    map_bool(values, "disable_visualizer_geometric_background", &mut settings.appearance.disable_visualizer_geometric_background, report, "appearance.disable_visualizer_geometric_background");
    map_number_f32(values, "background_opacity", &mut settings.appearance.cover_background_opacity, report, "appearance.cover_background_opacity", None);
    map_number_f32(values, "visualizer_opacity", &mut settings.appearance.visualizer_opacity, report, "appearance.visualizer_opacity", Some((0.2, 1.0)));
    if let Some(raw) = values.remove("visualizer_frame_rate") {
        match parse_frame_rate(&raw) {
            Some(rate) => {
                settings.appearance.frame_rate = rate;
                report.imported(AREA, "visualizer_frame_rate", "appearance.frame_rate");
            }
            None => report.skipped(AREA, "visualizer_frame_rate", "unknown frame rate value"),
        }
    }
    if let Some(raw) = values.remove("visualizer_glow_blur_quantize") {
        settings.graphics.glow_blur_quantize = stored_bool(&raw);
        report.imported(AREA, "visualizer_glow_blur_quantize", "graphics.glow_blur_quantize");
    }
    if let Some(raw) = values.remove("lyric_render_quality") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(value) => {
                if let Some(object) = value.as_object() {
                    let mut quality = LyricRenderQuality::default();
                    if let Some(scale) = object.get("scale").and_then(json_f64).map(|scale| scale as f32) {
                        quality.scale = scale;
                    }
                    if let Some(mode) = object.get("antialias").and_then(Value::as_str) {
                        quality.antialias = match mode {
                            "on" => folia_core::LyricAntialias::On,
                            "off" => folia_core::LyricAntialias::Off,
                            _ => folia_core::LyricAntialias::Auto,
                        };
                    }
                    settings.graphics.lyric_render_quality = quality.normalized();
                    report.imported(AREA, "lyric_render_quality", "graphics.lyric_render_quality");
                } else {
                    report.skipped(AREA, "lyric_render_quality", "value is not a JSON object");
                }
            }
            Err(_) => report.skipped(AREA, "lyric_render_quality", "invalid JSON value"),
        }
    }
    for (key, field) in [
        ("reduce_motion_follow_system", "follow_system"),
        ("reduce_motion_lattice", "lattice"),
        ("reduce_motion_transitionOverlay", "transition_overlay"),
        ("reduce_motion_collectionMorph", "collection_morph"),
        ("reduce_motion_monetBackground", "monet_background"),
        ("reduce_motion_uiMicroMotion", "ui_micro_motion"),
        ("reduce_motion_settingsScroll", "settings_scroll"),
    ] {
        if let Some(raw) = values.remove(key) {
            let flag = stored_bool(&raw);
            let motion: &mut MotionSettings = &mut settings.graphics.motion;
            match field {
                "follow_system" => motion.follow_system = flag,
                "lattice" => motion.lattice = flag,
                "transition_overlay" => motion.transition_overlay = flag,
                "collection_morph" => motion.collection_morph = flag,
                "monet_background" => motion.monet_background = flag,
                "ui_micro_motion" => motion.ui_micro_motion = flag,
                "settings_scroll" => motion.settings_scroll = flag,
                _ => {}
            }
            report.imported(AREA, key, format!("graphics.motion.{field}"));
        }
    }

    // Lyric and subtitle typography.
    if let Some(raw) = values.remove("lyrics_font_scale") {
        match parse_stored_f64(&raw) {
            Some(scale) => {
                settings.appearance.lyrics_font_scale = (scale as f32).clamp(0.85, 1.4);
                report.imported(AREA, "lyrics_font_scale", "appearance.lyrics_font_scale");
            }
            None => report.skipped(AREA, "lyrics_font_scale", "invalid number value"),
        }
    }
    let mut lyrics_font_style = None;
    if let Some(raw) = values.remove("lyrics_font_style") {
        match parse_font_style(&raw) {
            Some(style) => {
                lyrics_font_style = Some(style);
                settings.appearance.lyrics_font.style = style;
                report.imported(AREA, "lyrics_font_style", "appearance.lyrics_font.style");
            }
            None => report.skipped(AREA, "lyrics_font_style", "unknown font style"),
        }
    }
    if let Some(raw) = values.remove("lyrics_custom_font") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(value) => {
                let uploaded = value.get("source").and_then(Value::as_str) == Some("uploaded");
                if uploaded {
                    report.skipped(AREA, "lyrics_custom_font", "uploaded font file is not available to Rust; base font style kept");
                } else {
                    let font = map_font_fields(&raw);
                    if font.style == FontStyle::Custom {
                        settings.appearance.lyrics_font.style = FontStyle::Custom;
                        settings.appearance.lyrics_font.family = font.family;
                        report.imported(AREA, "lyrics_custom_font", "appearance.lyrics_font.family");
                    } else if lyrics_font_style == Some(FontStyle::Custom) {
                        settings.appearance.lyrics_font.style = FontStyle::Sans;
                        report.skipped(AREA, "lyrics_custom_font", "custom font object has no system family");
                    } else {
                        report.skipped(AREA, "lyrics_custom_font", "custom font object has no system family");
                    }
                }
            }
            Err(_) => report.skipped(AREA, "lyrics_custom_font", "invalid JSON value"),
        }
    }
    if let Some(raw) = values.remove("lyrics_font_fallback_families") {
        settings.appearance.lyrics_font.fallback = parse_font_stack(&raw);
        report.imported(AREA, "lyrics_font_fallback_families", "appearance.lyrics_font.fallback");
    }
    if let Some(raw) = values.remove("lyrics_font_weight") {
        settings.appearance.lyrics_font.weight = parse_font_weight(&raw);
        report.imported(AREA, "lyrics_font_weight", "appearance.lyrics_font.weight");
    }

    let mut content_mode = None;
    let mut show_translation = None;
    if let Some(raw) = values.remove("subtitle_content_mode") {
        match parse_subtitle_content_mode(&raw) {
            Some(mode) => {
                content_mode = Some(mode);
                settings.appearance.subtitle.content_mode = mode;
                report.imported(AREA, "subtitle_content_mode", "appearance.subtitle.content_mode");
            }
            None => report.skipped(AREA, "subtitle_content_mode", "unknown subtitle content mode"),
        }
    }
    if let Some(raw) = values.remove("show_subtitle_translation") {
        show_translation = Some(stored_bool(&raw));
        if content_mode.is_none() {
            let mode = if stored_bool(&raw) { SubtitleContentMode::Translation } else { SubtitleContentMode::None };
            settings.appearance.subtitle.content_mode = mode;
            report.imported(AREA, "show_subtitle_translation", "appearance.subtitle.content_mode (legacy fallback)");
        } else {
            report.skipped(AREA, "show_subtitle_translation", "shadowed by subtitle_content_mode");
        }
    }
    let _ = show_translation;
    map_bool(values, "hide_player_translation_subtitle", &mut settings.appearance.subtitle.hide_translation, report, "appearance.subtitle.hide_translation");
    if let Some(raw) = values.remove("subtitle_overlay_layout") {
        match SubtitleLayout::parse(&raw) {
            Some(layout) => {
                settings.appearance.subtitle.layout = layout;
                report.imported(AREA, "subtitle_overlay_layout", "appearance.subtitle.layout");
            }
            None => report.skipped(AREA, "subtitle_overlay_layout", "invalid subtitle overlay layout"),
        }
    }
    map_number_f32(values, "subtitle_overlay_opacity", &mut settings.appearance.subtitle.opacity, report, "appearance.subtitle.opacity", Some((0.2, 1.0)));
    map_bool(values, "subtitle_overlay_background", &mut settings.appearance.subtitle.background, report, "appearance.subtitle.background");
    map_bool(values, "subtitle_upcoming_lyrics_blur", &mut settings.appearance.subtitle.upcoming_blur, report, "appearance.subtitle.upcoming_blur");
    map_bool(values, "show_harmony_subtitle", &mut settings.appearance.subtitle.show_harmony, report, "appearance.subtitle.show_harmony");
    map_bool(values, "harmony_subtitle_background", &mut settings.appearance.subtitle.harmony_background, report, "appearance.subtitle.harmony_background");
    map_bool(values, "subtitle_font_inherits_lyrics", &mut settings.appearance.subtitle.font_inherits_lyrics, report, "appearance.subtitle.font_inherits_lyrics");
    if let Some(raw) = values.remove("subtitle_font_scale") {
        match parse_stored_f64(&raw) {
            Some(scale) => {
                settings.appearance.subtitle.font_scale = (scale as f32).clamp(0.85, 1.4);
                report.imported(AREA, "subtitle_font_scale", "appearance.subtitle.font_scale");
            }
            None => report.skipped(AREA, "subtitle_font_scale", "invalid number value"),
        }
    }
    if let Some(raw) = values.remove("subtitle_font_style") {
        match parse_font_style(&raw) {
            Some(style) => {
                settings.appearance.subtitle.font.style = style;
                report.imported(AREA, "subtitle_font_style", "appearance.subtitle.font.style");
            }
            None => report.skipped(AREA, "subtitle_font_style", "unknown font style"),
        }
    }
    if let Some(raw) = values.remove("subtitle_font_family") {
        settings.appearance.subtitle.font.family = (!raw.trim().is_empty()).then(|| raw.trim().to_owned());
        report.imported(AREA, "subtitle_font_family", "appearance.subtitle.font.family");
    }
    if let Some(raw) = values.remove("subtitle_font_fallback_families") {
        settings.appearance.subtitle.font.fallback = parse_font_stack(&raw);
        report.imported(AREA, "subtitle_font_fallback_families", "appearance.subtitle.font.fallback");
    }
    if let Some(raw) = values.remove("subtitle_font_weight") {
        settings.appearance.subtitle.font.weight = parse_font_weight(&raw);
        report.imported(AREA, "subtitle_font_weight", "appearance.subtitle.font.weight");
    }

    // Adaptive home tab visibility is stored as six booleans.
    map_bool(values, "show_home_tab_folia", &mut settings.general.home_tabs_visibility.folia, report, "general.home_tabs_visibility.folia");
    map_bool(values, "show_home_tab_playlist", &mut settings.general.home_tabs_visibility.playlist, report, "general.home_tabs_visibility.playlist");
    map_bool(values, "show_home_tab_radio", &mut settings.general.home_tabs_visibility.radio, report, "general.home_tabs_visibility.radio");
    map_bool(values, "show_home_tab_albums", &mut settings.general.home_tabs_visibility.albums, report, "general.home_tabs_visibility.albums");
    map_bool(values, "show_home_tab_local", &mut settings.general.home_tabs_visibility.local, report, "general.home_tabs_visibility.local");
    map_bool(values, "show_home_tab_explore", &mut settings.general.home_tabs_visibility.explore, report, "general.home_tabs_visibility.explore");
    if let Some(raw) = values.remove("last_home_view_tab") {
        match parse_home_tab(&raw) {
            Some(tab) => {
                settings.general.home_tab = tab;
                report.imported(AREA, "last_home_view_tab", "general.home_tab");
            }
            None => report.skipped(AREA, "last_home_view_tab", "unknown home tab value"),
        }
    }
    if let Some(raw) = values.remove("active_online_provider_id") {
        settings.general.online_provider = (!raw.trim().is_empty()).then(|| raw.trim().to_owned());
        report.imported(AREA, "active_online_provider_id", "general.online_provider");
    }
    if let Some(raw) = values.remove("folia_app_language") {
        match parse_language_string(&raw) {
            Some(language) => {
                settings.general.language = language;
                report.imported(AREA, "folia_app_language", "general.language");
            }
            None => report.skipped(AREA, "folia_app_language", "unsupported locale value"),
        }
    }
    if let Some(raw) = values.remove("wall_tools_queue_island_open") {
        let flag = stored_bool(&raw);
        settings.general.wall_tools_queue_island_open = flag;
        settings.lattice.queue_island_open = flag;
        report.imported(AREA, "wall_tools_queue_island_open", "general.wall_tools_queue_island_open, lattice.queue_island_open");
    }
    if let Some(raw) = values.remove("wall_randomize_on_entry") {
        settings.general.wall_randomize_on_entry = stored_bool(&raw);
        report.imported(AREA, "wall_randomize_on_entry", "general.wall_randomize_on_entry");
    }

    // --- lyrics ---------------------------------------------------------------------------------
    map_bool(values, "auto_use_best_lyric", &mut settings.lyrics.auto_use_best_lyric, report, "lyrics.auto_use_best_lyric");
    map_bool(values, "lyrics_keep_provider_word_timing", &mut settings.lyrics.keep_provider_word_timing, report, "lyrics.keep_provider_word_timing");
    map_bool(values, "lyrics_auto_ai_segmentation", &mut settings.lyrics.auto_ai_segmentation, report, "lyrics.auto_ai_segmentation");
    if let Some(raw) = values.remove("local_lyrics_priority") {
        settings.lyrics.local_priority = if raw.trim() == "online" { LocalLyricsPriority::Online } else { LocalLyricsPriority::Local };
        report.imported(AREA, "local_lyrics_priority", "lyrics.local_priority");
    }
    if let Some(raw) = values.remove("local_lyric_format_order") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Array(items)) => {
                let mut order = Vec::new();
                for item in items {
                    if let Some(format) = item.as_str().and_then(parse_local_lyric_format) {
                        if !order.contains(&format) {
                            order.push(format);
                        }
                    }
                }
                settings.lyrics.local_format_order = order;
                report.imported(AREA, "local_lyric_format_order", "lyrics.local_format_order");
            }
            _ => report.skipped(AREA, "local_lyric_format_order", "value is not a JSON string array"),
        }
    }
    if let Some(raw) = values.remove("global_lyric_timeline_offset_ms") {
        match parse_stored_f64(&raw) {
            Some(offset) => {
                settings.lyrics.global_timeline_offset_ms = offset.round().clamp(-2000.0, 2000.0) as i32;
                report.imported(AREA, "global_lyric_timeline_offset_ms", "lyrics.global_timeline_offset_ms");
            }
            None => report.skipped(AREA, "global_lyric_timeline_offset_ms", "invalid number value"),
        }
    }
    if let Some(raw) = values.remove("preferred_alternative_lyric_source_v2") {
        let source = raw.trim().to_ascii_lowercase();
        if matches!(source.as_str(), "amll" | "qq" | "kugou") {
            settings.lyrics.preferred_alternative_source = source;
            report.imported(AREA, "preferred_alternative_lyric_source_v2", "lyrics.preferred_alternative_source");
        } else {
            report.skipped(AREA, "preferred_alternative_lyric_source_v2", "unknown lyric source value");
        }
        if values.remove("preferred_alternative_lyric_source").is_some() {
            report.skipped(AREA, "preferred_alternative_lyric_source", "shadowed by preferred_alternative_lyric_source_v2");
        }
    } else if let Some(raw) = values.remove("preferred_alternative_lyric_source") {
        let source = raw.trim().to_ascii_lowercase();
        if matches!(source.as_str(), "amll" | "qq" | "kugou") {
            settings.lyrics.preferred_alternative_source = source;
            report.imported(AREA, "preferred_alternative_lyric_source", "lyrics.preferred_alternative_source (legacy fallback)");
        } else {
            report.skipped(AREA, "preferred_alternative_lyric_source", "unknown lyric source value");
        }
    }
    map_string(values, "lyrics_staff_policy", &mut settings.lyrics.staff_policy, report, "lyrics.staff_policy");
    map_string(values, "lyrics_staff_absorb_mode", &mut settings.lyrics.staff_absorb_mode, report, "lyrics.staff_absorb_mode");
    map_number_f64(values, "lyrics_staff_min_dwell", &mut settings.lyrics.staff_min_dwell_seconds, report, "lyrics.staff_min_dwell_seconds", Some((0.6, 4.0)));
    skip_key(values, "lyrics_staff_pattern", report, "staff pattern editor is not represented in Rust config");
    skip_key(values, "lyric_fallback_enabled", report, "no Rust config field for the fallback switch");
    // Lyric line filter rules: the versioned JSON rule array, or the legacy expression fallback.
    {
        let rules = values.remove("lyrics_filter_rules");
        let pattern = values.remove("lyrics_filter_pattern");
        let enabled = values.remove("lyrics_filter_enabled");
        let mut stored = false;
        if let Some(raw) = rules {
            match serde_json::from_str::<Value>(&raw) {
                Ok(Value::Array(_)) => {
                    settings.lyrics.filter_rules_json = raw.trim().to_owned();
                    report.imported(AREA, "lyrics_filter_rules", "lyrics.filter_rules_json");
                    stored = true;
                }
                _ => {
                    report.skipped(AREA, "lyrics_filter_rules", "value is not a JSON rule array; legacy expression fallback used");
                }
            }
        }
        if !stored {
            if let Some(pattern) = pattern {
                let pattern = pattern.trim().to_owned();
                if !pattern.is_empty() {
                    let on = enabled.as_deref().map(|value| value != "false").unwrap_or(true);
                    let rules = serde_json::json!([{ "id": "legacy", "on": on, "shape": "written", "text": pattern }]);
                    settings.lyrics.filter_rules_json = serde_json::to_string(&rules).unwrap_or_default();
                    report.imported(AREA, "lyrics_filter_pattern", "lyrics.filter_rules_json (legacy written rule)");
                    if enabled.is_some() {
                        report.imported(AREA, "lyrics_filter_enabled", "lyrics.filter_rules_json (legacy rule switch)");
                    }
                } else if enabled.is_some() {
                    report.skipped(AREA, "lyrics_filter_enabled", "no legacy pattern to form a rule");
                }
            } else if enabled.is_some() {
                report.skipped(AREA, "lyrics_filter_enabled", "no lyric rule or legacy pattern present");
            }
        } else {
            if pattern.is_some() {
                report.skipped(AREA, "lyrics_filter_pattern", "shadowed by lyrics_filter_rules");
            }
            if enabled.is_some() {
                report.skipped(AREA, "lyrics_filter_enabled", "shadowed by lyrics_filter_rules");
            }
        }
    }
    settings.lyrics = settings.lyrics.clone().normalized();

    if let Some(raw) = values.remove("lyric_timeline_offsets") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(map)) => {
                let mut queued = 0usize;
                let mut skipped = 0usize;
                for (key, value) in map {
                    let Some(ms) = json_f64(&value) else {
                        skipped += 1;
                        continue;
                    };
                    let seconds = ms / 1000.0;
                    if seconds.is_finite() && seconds != 0.0 && seconds.abs() <= 30.0 && !key.trim().is_empty() {
                        deferred.lyric_offsets.push(PendingLyricOffset { electron_key: key, seconds });
                        queued += 1;
                    } else if ms != 0.0 {
                        skipped += 1;
                    }
                }
                if queued > 0 {
                    report.imported(
                        AREA,
                        "lyric_timeline_offsets",
                        format!("lyric_offsets.tracks ({queued} offset(s) queued for post-scan matching)"),
                    );
                } else {
                    report.skipped(AREA, "lyric_timeline_offsets", "no usable nonzero offset in range");
                }
                if skipped > 0 {
                    report.skipped(
                        AREA,
                        "lyric_timeline_offsets/entries",
                        format!("{skipped} offset(s) skipped: malformed or outside the Rust ±30s bound"),
                    );
                }
            }
            _ => report.skipped(AREA, "lyric_timeline_offsets", "value is not a JSON object"),
        }
    }

    // --- playback / audio / HiFi ---------------------------------------------------------------
    if let Some(raw) = values.remove("local_replaygain_mode") {
        match parse_replay_gain(&raw) {
            Some(mode) => {
                settings.audio.replay_gain_mode = mode;
                report.imported(AREA, "local_replaygain_mode", "audio.replay_gain_mode");
            }
            None => report.skipped(AREA, "local_replaygain_mode", "unknown ReplayGain mode"),
        }
    }
    if let Some(raw) = values.remove("audio_equalizer_settings") {
        match parse_external_equalizer(&raw) {
            Some(equalizer) => {
                settings.audio.equalizer = equalizer;
                report.imported(AREA, "audio_equalizer_settings", "audio.audio_equalizer_settings");
            }
            None => report.skipped(AREA, "audio_equalizer_settings", "value is not an equalizer JSON object"),
        }
    }
    if let Some(raw) = values.remove("folia_audio_equalizer_mod_curve") {
        match parse_equalizer_mod_curve(&raw) {
            Some(curve) => {
                settings.audio.equalizer.mod_curve = Some(curve);
                report.imported(AREA, "folia_audio_equalizer_mod_curve", "audio.audio_equalizer_settings.mod_curve");
            }
            None => report.skipped(AREA, "folia_audio_equalizer_mod_curve", "invalid or unsupported equalizer mod-curve record"),
        }
    }
    settings.audio.equalizer = settings.audio.equalizer.clone().clamped();
    map_bool(values, "folia_automix_enabled", &mut settings.audio.automix.enabled, report, "audio.automix.enabled");
    if let Some(raw) = values.remove("folia_crossfade_max_sec") {
        match parse_stored_f64(&raw) {
            Some(seconds) => {
                settings.audio.automix.duration_seconds = (seconds as f32).clamp(1.0, 12.0);
                report.imported(AREA, "folia_crossfade_max_sec", "audio.automix.duration_seconds");
            }
            None => report.skipped(AREA, "folia_crossfade_max_sec", "invalid number value"),
        }
    }
    if let Some(raw) = values.remove("folia_transition_mode") {
        match parse_transition_mode(&raw) {
            Some(mode) => {
                settings.audio.transition_mode = mode;
                report.imported(AREA, "folia_transition_mode", "audio.transition_mode");
            }
            None => report.skipped(AREA, "folia_transition_mode", "unknown transition mode"),
        }
    }
    map_bool(values, "folia_transition_performance", &mut settings.audio.transition_performance, report, "audio.transition_performance");
    let mut animation_ring = None;
    if let Some(raw) = values.remove("folia_transition_animation") {
        let flag = stored_bool(&raw);
        animation_ring = Some(flag);
        settings.audio.transition_animation_ring = flag;
        settings.audio.transition_animation_card = flag;
        report.imported(AREA, "folia_transition_animation", "audio.transition_animation_ring (and card fallback)");
    }
    if let Some(raw) = values.remove("folia_transition_animation_card") {
        let flag = stored_bool(&raw);
        settings.audio.transition_animation_card = flag;
        report.imported(AREA, "folia_transition_animation_card", "audio.transition_animation_card");
    }
    let _ = animation_ring;
    map_bool(values, "folia_stem_mixer_enabled", &mut settings.audio.stem_mixer.enabled, report, "audio.stem_mixer.enabled");
    if let Some(raw) = values.remove("folia_stem_mixer_gains") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Array(items)) if items.len() == 4 => {
                let mut gains = [1.0f32; 4];
                let mut valid = true;
                for (index, item) in items.iter().enumerate() {
                    match json_f64(item) {
                        Some(gain) => gains[index] = gain as f32,
                        None => valid = false,
                    }
                }
                if valid {
                    settings.audio.stem_mixer.gains = gains;
                    settings.audio.stem_mixer = settings.audio.stem_mixer.normalized();
                    report.imported(AREA, "folia_stem_mixer_gains", "audio.stem_mixer.gains");
                } else {
                    report.skipped(AREA, "folia_stem_mixer_gains", "invalid gain number");
                }
            }
            _ => report.skipped(AREA, "folia_stem_mixer_gains", "value is not a JSON array of four gains"),
        }
    }
    skip_key(values, "folia_track_click_filtered_queue", report, "no Rust playback setting for filtered-queue track clicks");

    if let Some(raw) = values.remove("default_audio_quality") {
        match parse_language_quality(&raw) {
            Some(quality) => {
                settings.playback.audio_quality = quality;
                report.imported(AREA, "default_audio_quality", "playback.audio_quality");
            }
            None => report.skipped(AREA, "default_audio_quality", "unknown audio quality"),
        }
    }
    if let Some(raw) = values.remove("queue_add_behavior") {
        settings.playback.queue_add_behavior = if raw.trim() == "next" {
            folia_store::QueueAddBehavior::Next
        } else {
            folia_store::QueueAddBehavior::Append
        };
        report.imported(AREA, "queue_add_behavior", "playback.queue_add_behavior");
    }
    map_bool(values, "folia_auto_skip_unplayable", &mut settings.playback.auto_skip_unplayable, report, "playback.auto_skip_unplayable");
    map_bool(values, "folia_auto_play_on_launch", &mut settings.playback.auto_play_on_launch, report, "playback.auto_play_on_launch");
    map_bool(values, "folia_enable_transcode_fallback", &mut settings.playback.transcode_fallback, report, "playback.transcode_fallback");
    map_bool(values, "folia_playback_fade_enabled", &mut settings.playback.playback_fade_enabled, report, "playback.playback_fade_enabled");
    map_bool(values, "folia_shuffle_round_no_repeat", &mut settings.playback.shuffle_round_no_repeat, report, "playback.shuffle_round_no_repeat");
    if let Some(raw) = values.remove("player_loop_mode") {
        match parse_repeat(&raw) {
            Some(repeat) => {
                settings.playback.repeat = repeat;
                report.imported(AREA, "player_loop_mode", "playback.repeat");
            }
            None => report.skipped(AREA, "player_loop_mode", "unknown loop mode"),
        }
    }
    if let Some(raw) = values.remove("player_volume") {
        match parse_stored_f64(&raw) {
            Some(volume) => {
                settings.playback.volume = volume as f32;
                report.imported(AREA, "player_volume", "playback.volume");
            }
            None => report.skipped(AREA, "player_volume", "invalid number value"),
        }
    }
    map_bool(values, "player_is_muted", &mut settings.playback.muted, report, "playback.muted");
    if let Some(raw) = values.remove("sleep_timer_hours") {
        match parse_stored_u64(&raw) {
            Some(hours) => {
                settings.playback.sleep_timer_hours = hours.min(999) as u32;
                report.imported(AREA, "sleep_timer_hours", "playback.sleep_timer_hours");
            }
            None => report.skipped(AREA, "sleep_timer_hours", "invalid hour value"),
        }
    }
    if let Some(raw) = values.remove("sleep_timer_minutes") {
        match parse_stored_u64(&raw) {
            Some(minutes) => {
                settings.playback.sleep_timer_minutes = minutes.min(59) as u32;
                report.imported(AREA, "sleep_timer_minutes", "playback.sleep_timer_minutes");
            }
            None => report.skipped(AREA, "sleep_timer_minutes", "invalid minute value"),
        }
    }
    if let Some(raw) = values.remove("playback_entry_view") {
        match parse_entry_view(&raw) {
            Some(view) => {
                settings.playback.entry_view = view;
                report.imported(AREA, "playback_entry_view", "playback.entry_view");
            }
            None => report.skipped(AREA, "playback_entry_view", "unknown playback entry view"),
        }
    }
    skip_key(values, "playback_entry_view_chosen", report, "runtime choice marker; Rust stores only playback.entry_view");

    // Playback reporting: the legacy NetEase key first, then the per-provider prefix map.
    let mut report_map = settings.playback.playback_report_enabled.clone();
    if let Some(raw) = values.remove("folia_netease_scrobble") {
        let flag = stored_bool(&raw);
        settings.playback.netease_scrobble_enabled = flag;
        report_map.insert("netease".to_owned(), flag);
        report.imported(AREA, "folia_netease_scrobble", "playback.netease_scrobble_enabled, playback.playback_report_enabled.netease");
    }
    let prefix = "folia_playback_report:";
    let keys: Vec<String> = values.keys().filter(|key| key.starts_with(prefix)).cloned().collect();
    for key in keys {
        if let Some(raw) = values.remove(&key) {
            let provider = key[prefix.len()..].to_owned();
            if provider.is_empty() {
                report.skipped(AREA, key, "empty provider id");
                continue;
            }
            let flag = stored_bool(&raw);
            report_map.insert(provider.clone(), flag);
            report.imported(AREA, key, format!("playback.playback_report_enabled.{provider}"));
        }
    }
    settings.playback.playback_report_enabled = report_map;

    // HiFi engine preferences.
    map_bool(values, "folia_hifi_enabled", &mut settings.hifi.enabled, report, "hifi.enabled");
    map_bool(values, "folia_hifi_exclusive", &mut settings.hifi.exclusive, report, "hifi.exclusive");
    map_bool(values, "folia_hifi_software_volume", &mut settings.hifi.software_volume, report, "hifi.software_volume");
    map_bool(values, "folia_hifi_navidrome", &mut settings.hifi.navidrome, report, "hifi.navidrome");
    map_bool(values, "folia_hifi_volume_confirmed", &mut settings.hifi.volume_confirmed, report, "hifi.volume_confirmed");
    map_string(values, "folia_hifi_mpv_path", &mut settings.hifi.mpv_path, report, "hifi.mpv_path");
    map_string(values, "folia_hifi_audio_device", &mut settings.hifi.audio_device, report, "hifi.audio_device");
    map_string(values, "folia_hifi_audio_device_label", &mut settings.hifi.audio_device_label, report, "hifi.audio_device_label");
    if let Some(raw) = values.remove("folia_hifi_dsd_mode") {
        match parse_dsd_mode(&raw) {
            Some(mode) => {
                settings.hifi.dsd_mode = mode;
                report.imported(AREA, "folia_hifi_dsd_mode", "hifi.dsd_mode");
            }
            None => report.skipped(AREA, "folia_hifi_dsd_mode", "unknown DSD mode"),
        }
    }
    if values.remove("audio_output_device_id").is_some() {
        report.skipped(AREA, "audio_output_device_id", "Chromium sink id has no CPAL device equivalent; device label is used instead");
    }
    if let Some(raw) = values.remove("audio_output_device_label") {
        let label = raw.trim();
        if label.is_empty() {
            report.skipped(AREA, "audio_output_device_label", "empty output device label");
        } else {
            settings.audio.output_device = label.to_owned();
            report.imported(AREA, "audio_output_device_label", "audio.output_device (best-effort CPAL display name)");
        }
    }

    // --- player chrome and now-playing stage ---------------------------------------------------
    let auto_hide_present = values.contains_key("auto_hide_player_chrome");
    let mut auto_hide_value = None;
    if let Some(raw) = values.remove("auto_hide_player_chrome") {
        let flag = stored_bool(&raw);
        auto_hide_value = Some(flag);
        settings.player.auto_hide_chrome = flag;
        report.imported(AREA, "auto_hide_player_chrome", "player.auto_hide_chrome");
    }
    let mut visibility_mode_present = false;
    if let Some(raw) = values.remove("player_chrome_visibility_mode") {
        match parse_chrome_visibility(&raw) {
            Some(mode) => {
                visibility_mode_present = true;
                settings.player.chrome_visibility_mode = Some(mode);
                report.imported(AREA, "player_chrome_visibility_mode", "player.chrome_visibility_mode");
            }
            None => report.skipped(AREA, "player_chrome_visibility_mode", "unknown chrome visibility mode"),
        }
    }
    if let Some(raw) = values.remove("player_chrome_hidden") {
        let hidden = stored_bool(&raw);
        if !visibility_mode_present && auto_hide_value != Some(true) && hidden {
            settings.player.chrome_visibility_mode = Some(ChromeVisibilityMode::AlwaysHidden);
            report.imported(AREA, "player_chrome_hidden", "player.chrome_visibility_mode (legacy always-hidden state)");
        } else {
            let _ = auto_hide_present;
            report.skipped(AREA, "player_chrome_hidden", "legacy runtime last-hidden flag superseded by visibility mode/auto-hide");
        }
    }
    map_number_f32(values, "player_bottom_bar_offset", &mut settings.player.bottom_bar_offset, report, "player.bottom_bar_offset", None);
    if let Some(raw) = values.remove("player_control_slot_primary") {
        settings.player.slot_primary = (!raw.trim().is_empty()).then(|| raw.trim().to_owned());
        report.imported(AREA, "player_control_slot_primary", "player.slot_primary");
    }
    if let Some(raw) = values.remove("player_control_slot_secondary") {
        settings.player.slot_secondary = (!raw.trim().is_empty()).then(|| raw.trim().to_owned());
        report.imported(AREA, "player_control_slot_secondary", "player.slot_secondary");
    }
    if let Some(raw) = values.remove("player_capsule_island") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Array(items)) => {
                settings.player.capsule_island = Some(
                    items.iter().filter_map(Value::as_str).map(str::trim).filter(|item| !item.is_empty()).map(str::to_owned).collect(),
                );
                report.imported(AREA, "player_capsule_island", "player.capsule_island");
            }
            _ => report.skipped(AREA, "player_capsule_island", "value is not a JSON string array"),
        }
    }
    map_bool(values, "progress_bar_chorus_marker", &mut settings.player.chorus_marker, report, "player.chorus_marker");
    map_bool(values, "hide_player_progress_bar", &mut settings.player.hide_progress_bar, report, "player.hide_progress_bar");
    map_bool(values, "auto_hide_cursor_with_player_chrome", &mut settings.player.auto_hide_cursor_with_chrome, report, "player.auto_hide_cursor_with_chrome");
    map_bool(values, "hide_cursor_when_idle", &mut settings.player.hide_cursor_when_idle, report, "player.hide_cursor_when_idle");
    map_bool(values, "always_show_player_back_button", &mut settings.player.always_show_back_button, report, "player.always_show_back_button");
    map_bool(values, "always_show_track_switch_buttons", &mut settings.player.always_show_track_switch_buttons, report, "player.always_show_track_switch_buttons");
    map_bool(values, "always_show_main_window_titlebar", &mut settings.player.always_show_main_window_titlebar, report, "player.always_show_main_window_titlebar");
    map_bool(values, "player_header_blur", &mut settings.player.header_blur, report, "player.header_blur");
    map_bool(values, "transparent_player_background", &mut settings.theme.transparent_player_background, report, "theme.transparent_player_background");
    map_bool(values, "hide_fullscreen_button", &mut settings.desktop.hide_fullscreen_button, report, "desktop.hide_fullscreen_button");
    map_bool(values, "use_native_mac_fullscreen_button", &mut settings.desktop.use_native_mac_fullscreen_button, report, "desktop.use_native_mac_fullscreen_button");
    map_bool(values, "use_native_mac_traffic_lights", &mut settings.desktop.use_native_mac_traffic_lights, report, "desktop.use_native_mac_traffic_lights");
    if let Some(raw) = values.remove("window_titlebar_side") {
        match parse_titlebar_side(&raw) {
            Some(side) => {
                settings.desktop.titlebar_side = side;
                report.imported(AREA, "window_titlebar_side", "desktop.titlebar_side");
            }
            None => report.skipped(AREA, "window_titlebar_side", "unknown titlebar side"),
        }
    }
    skip_key(values, "hide_player_right_panel_button", report, "no Rust player setting for the right-panel button");
    skip_key(values, "show_open_panel_close_button", report, "no Rust player setting for the open-panel close button");
    skip_prefix(values, "video_layer_", report, "video layer is not represented in Rust config");

    // Now-playing / OBS stage.
    map_bool(values, "enable_now_playing_stage", &mut settings.stage.enable_now_playing_stage, report, "stage.enable_now_playing_stage");
    map_bool(values, "enable_playercap_stage", &mut settings.stage.enable_playercap_stage, report, "stage.enable_playercap_stage");
    map_string(values, "playercap_host", &mut settings.stage.player_cap_host, report, "stage.player_cap_host");
    map_string(values, "playercap_player", &mut settings.stage.player_cap_player, report, "stage.player_cap_player");
    if let Some(raw) = values.remove("playercap_time_basis") {
        match parse_player_cap_time_basis(&raw) {
            Some(basis) => {
                settings.stage.player_cap_time_basis = basis;
                report.imported(AREA, "playercap_time_basis", "stage.player_cap_time_basis");
            }
            None => report.skipped(AREA, "playercap_time_basis", "unknown PlayerCap time basis"),
        }
    }
    map_bool(values, "playercap_sticky", &mut settings.stage.player_cap_sticky, report, "stage.player_cap_sticky");
    if let Some(raw) = values.remove("web_obs_theme_mode") {
        match parse_web_obs_theme(&raw) {
            Some(mode) => {
                settings.stage.web_obs_theme_mode = mode;
                report.imported(AREA, "web_obs_theme_mode", "stage.web_obs_theme_mode");
            }
            None => report.skipped(AREA, "web_obs_theme_mode", "unknown web OBS theme mode"),
        }
    }
    if let Some(raw) = values.remove("stage_track_pill_mode") {
        match parse_stage_mode(&raw) {
            Some(mode) => {
                settings.stage.track_pill_mode = mode;
                report.imported(AREA, "stage_track_pill_mode", "stage.track_pill_mode");
            }
            None => report.skipped(AREA, "stage_track_pill_mode", "unknown track pill mode"),
        }
    }
    if let Some(raw) = values.remove("stage_track_pill_timeout_sec") {
        match parse_stored_f64(&raw) {
            Some(seconds) => {
                settings.stage.track_pill_timeout_sec = seconds.round().clamp(3.0, 60.0) as u32;
                report.imported(AREA, "stage_track_pill_timeout_sec", "stage.track_pill_timeout_sec");
            }
            None => report.skipped(AREA, "stage_track_pill_timeout_sec", "invalid number value"),
        }
    }
    map_bool(values, "stage_track_pill_on_home", &mut settings.stage.track_pill_on_home, report, "stage.track_pill_on_home");
    map_bool(values, "stage_track_pill_in_obs", &mut settings.stage.track_pill_in_obs, report, "stage.track_pill_in_obs");
    if let Some(raw) = values.remove("stage_track_pill_position") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Null) => {
                settings.stage.track_pill_position = None;
                report.imported(AREA, "stage_track_pill_position", "stage.track_pill_position");
            }
            Ok(Value::Object(object)) => {
                if let (Some(x), Some(y)) = (object.get("x").and_then(json_f64), object.get("y").and_then(json_f64)) {
                    settings.stage.track_pill_position = Some(folia_store::CardPosition { x, y });
                    report.imported(AREA, "stage_track_pill_position", "stage.track_pill_position");
                } else {
                    report.skipped(AREA, "stage_track_pill_position", "position object lacks x/y numbers");
                }
            }
            _ => report.skipped(AREA, "stage_track_pill_position", "invalid position JSON"),
        }
    }
    map_bool(values, "obs_keep_main_window_animation", &mut settings.stage.obs_keep_main_window_animation, report, "stage.obs_keep_main_window_animation");
    settings.stage = settings.stage.clone().normalized();

    // --- home, grid, wall, lattice, scratchpad, scene ------------------------------------------
    skip_key(values, "home_layout_style", report, "upstream always resolves the grid layout; no Rust field");
    if let Some(raw) = values.remove("grid3d_card_style") {
        match parse_grid_card_style(&raw) {
            Some(style) => {
                settings.home.grid3d_card_style = style;
                report.imported(AREA, "grid3d_card_style", "home.grid3d_card_style");
            }
            None => report.skipped(AREA, "grid3d_card_style", "unknown card style"),
        }
    }
    map_bool(values, "remember_home_card_position", &mut settings.home.remember_home_card_position, report, "home.remember_home_card_position");
    map_bool(values, "gridview_full_bleed_cover", &mut settings.home.grid_view.full_bleed_cover, report, "home.grid_view.full_bleed_cover");
    map_bool(values, "gridview_square_cards", &mut settings.home.grid_view.square_cards, report, "home.grid_view.square_cards");
    if let Some(raw) = values.remove("gridview_min_card_opacity") {
        if let Some(value) = parse_stored_f64(&raw) {
            settings.home.grid_view.min_card_opacity = folia_store::clamp_grid_view_min_card_opacity(value as f32);
            report.imported(AREA, "gridview_min_card_opacity", "home.grid_view.min_card_opacity");
        } else {
            report.skipped(AREA, "gridview_min_card_opacity", "invalid number value");
        }
    }
    if let Some(raw) = values.remove("gridview_min_card_scale") {
        if let Some(value) = parse_stored_f64(&raw) {
            settings.home.grid_view.min_card_scale = folia_store::clamp_grid_view_min_card_scale(value as f32);
            report.imported(AREA, "gridview_min_card_scale", "home.grid_view.min_card_scale");
        } else {
            report.skipped(AREA, "gridview_min_card_scale", "invalid number value");
        }
    }
    if let Some(raw) = values.remove("library_wall_look") {
        match parse_wall_look(&raw) {
            Some(look) => {
                settings.appearance.wall.look = look;
                report.imported(AREA, "library_wall_look", "appearance.wall.look");
            }
            None => report.skipped(AREA, "library_wall_look", "unknown wall look"),
        }
    }
    if let Some(raw) = values.remove("library_wall_windows_per_block") {
        if let Some(value) = parse_stored_f64(&raw) {
            settings.appearance.wall.windows_per_block = value.round().clamp(1.0, 6.0) as u8;
            report.imported(AREA, "library_wall_windows_per_block", "appearance.wall.windows_per_block");
        } else {
            report.skipped(AREA, "library_wall_windows_per_block", "invalid number value");
        }
    }
    map_bool(values, "library_wall_home_finite", &mut settings.home.library_wall_home_finite, report, "home.library_wall_home_finite");
    map_bool(values, "library_wall_stack_edges", &mut settings.home.library_wall_stack_edges, report, "home.library_wall_stack_edges");
    map_bool(values, "library_wall_collection_tilt", &mut settings.home.library_wall_collection_tilt, report, "home.library_wall_collection_tilt");
    map_bool(values, "library_wall_backdrop_blur", &mut settings.appearance.wall.backdrop_blur, report, "appearance.wall.backdrop_blur");
    map_bool(values, "library_wall_backdrop_lyrics", &mut settings.appearance.wall.backdrop_lyrics, report, "appearance.wall.backdrop_lyrics");
    map_bool(values, "library_wall_seam_clear", &mut settings.appearance.wall.seam_clear, report, "appearance.wall.seam_clear");
    skip_key(values, "library_wall_seam_direction", report, "no Rust wall seam-direction field");
    skip_key(values, "library_wall_seam_style", report, "no Rust wall seam-style field");
    skip_key(values, "library_wall_home_wide_seam", report, "no Rust wall wide-seam field");
    if let Some(raw) = values.remove("library_suite") {
        match parse_library_suite(&raw) {
            Some(suite) => {
                settings.home.library_suite = match suite {
                    LibrarySuite::Bravais => "bravais".to_owned(),
                    LibrarySuite::Grid => "grid".to_owned(),
                };
                report.imported(AREA, "library_suite", "home.library_suite");
            }
            None => report.skipped(AREA, "library_suite", "unknown library suite"),
        }
    }
    skip_key(values, "library_suite_prompt_seen", report, "one-time onboarding state; no Rust field");
    skip_key(values, "folia.dailyRecommendations.mode", report, "no Rust daily-recommendation mode field");
    skip_key(values, "local_track_sort_field", report, "no Rust persisted local track sort field");
    skip_key(values, "local_track_sort_direction", report, "no Rust persisted local track sort direction");

    // Lattice keys: the wall appearance is canonical for the rune app, with the lattice-only
    // fields kept in lattice.toml as well.
    for (key, field) in [
        ("lattice_vignette", "vignette"),
        ("lattice_auto_focus_on_song_change", "auto_focus"),
        ("lattice_lights_on", "lights_on"),
        ("lattice_poster_tint_enabled", "tint"),
        ("lattice_poster_tint_use_custom_color", "custom_tint"),
        ("lattice_badge_current_only", "badge_current_only"),
        ("lattice_radio_hide_upcoming", "hide_upcoming"),
    ] {
        if let Some(raw) = values.remove(key) {
            let flag = stored_bool(&raw);
            match field {
                "vignette" => {
                    settings.appearance.wall.vignette = flag;
                    settings.lattice.vignette = flag;
                }
                "auto_focus" => {
                    settings.appearance.wall.auto_focus = flag;
                    settings.lattice.auto_focus_on_song_change = flag;
                }
                "lights_on" => {
                    settings.appearance.wall.lights_on = flag;
                    settings.lattice.lights_on = flag;
                }
                "tint" => {
                    settings.appearance.wall.tint = flag;
                    settings.lattice.poster_tint_enabled = flag;
                }
                "custom_tint" => {
                    settings.appearance.wall.custom_tint = flag;
                    settings.lattice.poster_tint_use_custom_color = flag;
                }
                "badge_current_only" => {
                    settings.appearance.wall.badge_current_only = flag;
                    settings.lattice.badge_current_only = flag;
                }
                "hide_upcoming" => {
                    settings.appearance.wall.hide_upcoming = flag;
                    settings.lattice.radio_hide_upcoming = flag;
                }
                _ => {}
            }
            report.imported(AREA, key, format!("appearance.wall.{field}, lattice.{key}"));
        }
    }
    if let Some(raw) = values.remove("lattice_poster_tint_color") {
        match parse_hex_color(&raw) {
            Some(color) => {
                settings.appearance.wall.tint_color = color;
                settings.lattice.poster_tint_color = format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b);
                report.imported(AREA, "lattice_poster_tint_color", "appearance.wall.tint_color, lattice.poster_tint_color");
            }
            None => report.skipped(AREA, "lattice_poster_tint_color", "invalid hex colour"),
        }
    }
    if let Some(raw) = values.remove("lattice_poster_tint_intensity") {
        if let Some(value) = parse_stored_f64(&raw) {
            settings.appearance.wall.intensity = value.clamp(0.0, 1.0) as f32;
            settings.lattice.poster_tint_intensity = value.clamp(0.0, 1.0);
            report.imported(AREA, "lattice_poster_tint_intensity", "appearance.wall.intensity, lattice.poster_tint_intensity");
        } else {
            report.skipped(AREA, "lattice_poster_tint_intensity", "invalid number value");
        }
    }
    if let Some(raw) = values.remove("lattice_wall_form") {
        match raw.trim().to_ascii_lowercase().as_str() {
            "poster" => {
                settings.lattice.wall_form = WallForm::Poster;
                report.imported(AREA, "lattice_wall_form", "lattice.wall_form");
            }
            "radio" => {
                settings.lattice.wall_form = WallForm::Radio;
                report.imported(AREA, "lattice_wall_form", "lattice.wall_form");
            }
            _ => report.skipped(AREA, "lattice_wall_form", "unknown wall form"),
        }
    }
    map_bool(values, "scratchpad_show_handle", &mut settings.home.scratchpad.show_handle, report, "home.scratchpad.show_handle");
    if let Some(raw) = values.remove("scratchpad_handle_position") {
        if let Some(position) = parse_stored_f64(&raw) {
            settings.home.scratchpad.handle_position = position.clamp(0.0, 1.0) as f32;
            report.imported(AREA, "scratchpad_handle_position", "home.scratchpad.handle_position");
        } else {
            report.skipped(AREA, "scratchpad_handle_position", "invalid number value");
        }
    }
    if let Some(raw) = values.remove("scratchpad_handle_style") {
        match parse_scratchpad_handle_style(&raw) {
            Some(style) => {
                settings.home.scratchpad.handle_style = style;
                report.imported(AREA, "scratchpad_handle_style", "home.scratchpad.handle_style");
            }
            None => report.skipped(AREA, "scratchpad_handle_style", "unknown scratchpad handle style"),
        }
    }

    if let Some(raw) = values.remove("scene_id") {
        let raw = raw.trim();
        if raw.is_empty() {
            settings.scene.scene_id = None;
            report.imported(AREA, "scene_id", "scene.scene_id");
        } else if raw == "cinema" {
            settings.scene.scene_id = Some(SceneId::Cinema);
            report.imported(AREA, "scene_id", "scene.scene_id");
        } else {
            report.skipped(AREA, "scene_id", "only the built-in cinema scene is represented in Rust SceneId");
        }
    }
    if let Some(raw) = values.remove("scene_options") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(scopes)) => {
                if let Some(cinema) = scopes.get("cinema").and_then(Value::as_object) {
                    if let Some(quality) = cinema.get("quality").and_then(Value::as_str) {
                        let parsed = match quality {
                            "low" => Some(SceneQuality::Low),
                            "medium" => Some(SceneQuality::Medium),
                            "high" => Some(SceneQuality::High),
                            _ => None,
                        };
                        if let Some(parsed) = parsed {
                            settings.scene.scene_options.cinema.quality = parsed;
                        }
                    }
                    if let Some(viewpoint) = cinema.get("viewpoint").and_then(Value::as_str).map(str::trim).filter(|value| !value.is_empty()) {
                        settings.scene.scene_options.cinema.viewpoint = Some(viewpoint.to_owned());
                    }
                    if let Some(values_map) = cinema.get("values").and_then(Value::as_object) {
                        if let Some(flag) = values_map.get("houseLights").and_then(json_bool) {
                            settings.scene.scene_options.cinema.house_lights = flag;
                        }
                        if let Some(flag) = values_map.get("curtainsOnPause").and_then(json_bool) {
                            settings.scene.scene_options.cinema.curtains_on_pause = flag;
                        }
                    }
                    report.imported(AREA, "scene_options", "scene.scene_options.cinema");
                } else {
                    report.skipped(AREA, "scene_options", "no cinema scene options found");
                }
                if scopes.keys().any(|key| key != "cinema") {
                    report.skipped(AREA, "scene_options/mod-or-package", "only the built-in cinema scene is represented in Rust");
                }
            }
            _ => report.skipped(AREA, "scene_options", "value is not a JSON object"),
        }
    }
    map_bool(values, "scene_room_sound", &mut settings.scene.scene_room_sound, report, "scene.scene_room_sound");
    if let Some(raw) = values.remove("scene_room_output") {
        settings.scene.scene_room_output = if raw.trim().eq_ignore_ascii_case("speakers") { RoomOutput::Speakers } else { RoomOutput::Headphones };
        report.imported(AREA, "scene_room_output", "scene.scene_room_output");
    }

    // --- hidden collections, search, recent plays, scratchpad, palette, ponder ----------------
    if let Some(raw) = values.remove("hidden_grid_playlists") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(map)) => {
                let mut scopes = BTreeMap::new();
                for (scope, ids) in map {
                    if let Some(ids) = ids.as_array() {
                        let list: Vec<String> = ids.iter().filter_map(Value::as_str).map(str::to_owned).collect();
                        if !list.is_empty() {
                            scopes.insert(scope, list);
                        }
                    }
                }
                let count: usize = scopes.values().map(Vec::len).sum();
                settings.hidden.scopes = scopes;
                report.imported(AREA, "hidden_grid_playlists", format!("hidden.scopes ({count} hidden id(s))"));
            }
            _ => report.skipped(AREA, "hidden_grid_playlists", "value is not a JSON object"),
        }
    }
    if let Some(raw) = values.remove("folia_search_history_v1") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Array(items)) => {
                let history: Vec<String> = items.iter().filter_map(Value::as_str).map(str::to_owned).collect();
                settings.search.history = folia_store::sanitize_history(&history);
                report.imported(AREA, "folia_search_history_v1", "search.history");
            }
            _ => report.skipped(AREA, "folia_search_history_v1", "value is not a JSON string array"),
        }
    }
    if let Some(raw) = values.remove("folia_recent_plays") {
        map_recent_plays(&raw, settings, deferred, report);
    }
    if let Some(raw) = values.remove("folia_scratchpad_entries") {
        map_scratchpad(&raw, settings, deferred, report);
    }
    if let Some(raw) = values.remove("command_palette_frequency_v1") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(object)) if object.get("v").and_then(json_i64) == Some(1) => {
                let mut commands = BTreeMap::new();
                if let Some(counts) = object.get("counts").and_then(Value::as_object) {
                    for (id, count) in counts {
                        if let Some(count) = json_f64(count).filter(|count| *count > 0.0) {
                            commands.insert(id.clone(), CommandUse { count: count.min(32.0), last_used: 0 });
                        }
                    }
                }
                let anchor = object
                    .get("anchor")
                    .and_then(json_f64)
                    .filter(|anchor| anchor.is_finite())
                    .map(|anchor| (anchor / 1000.0) as i64)
                    .unwrap_or(0);
                settings.palette.commands = commands;
                settings.palette.frequency_anchor = anchor;
                report.imported(AREA, "command_palette_frequency_v1", "palette.commands, palette.frequency_anchor");
            }
            _ => report.skipped(AREA, "command_palette_frequency_v1", "invalid or unsupported frequency JSON"),
        }
    }
    if let Some(raw) = values.remove("command_palette_recent_functional_v1") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Array(items)) => {
                settings.palette.recent = items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .take(10)
                    .collect();
                report.imported(AREA, "command_palette_recent_functional_v1", "palette.recent");
            }
            _ => report.skipped(AREA, "command_palette_recent_functional_v1", "value is not a JSON string array"),
        }
    }
    if let Some(raw) = values.remove("command_palette_pinned_commands_v1") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Array(items)) => {
                let mut pinned = [None, None, None];
                for (index, item) in items.iter().take(3).enumerate() {
                    if let Some(text) = item.as_str().filter(|text| !text.is_empty()) {
                        pinned[index] = Some(text.to_owned());
                    }
                }
                settings.interaction.pinned_commands = pinned;
                report.imported(AREA, "command_palette_pinned_commands_v1", "interaction.pinned_commands");
            }
            _ => report.skipped(AREA, "command_palette_pinned_commands_v1", "value is not a JSON array"),
        }
    }
    if let Some(raw) = values.remove("folia_ponder_seen") {
        let seen: Vec<String> = raw.split(',').map(str::trim).filter(|entry| !entry.is_empty()).map(str::to_owned).collect();
        settings.ponder.seen = seen;
        report.imported(AREA, "folia_ponder_seen", "ponder.seen");
    }
    if let Some(raw) = values.remove("folia_last_seen_ponder_onboarding_version") {
        settings.ponder.last_seen_onboarding_version = (!raw.trim().is_empty()).then(|| raw.trim().to_owned());
        report.imported(AREA, "folia_last_seen_ponder_onboarding_version", "ponder.last_seen_onboarding_version");
    }
    if let Some(raw) = values.remove("ponder_hint_visibility") {
        match parse_ponder_visibility(&raw) {
            Some(visibility) => {
                settings.ponder.hint_visibility = visibility;
                report.imported(AREA, "ponder_hint_visibility", "ponder.hint_visibility");
            }
            None => report.skipped(AREA, "ponder_hint_visibility", "unknown ponder hint visibility"),
        }
    }
    if let Some(raw) = values.remove("ponder_touch_button") {
        // Upstream stores 'on' / 'off', not a boolean.
        settings.ponder.touch_button = raw.trim() != "off";
        report.imported(AREA, "ponder_touch_button", "ponder.touch_button");
    }
    settings.ponder = settings.ponder.clone().normalized();

    // --- interaction, keyboard shortcuts ------------------------------------------------------
    if let Some(raw) = values.remove("custom_shortcut_command") {
        settings.interaction.custom_shortcut_command = raw.trim().to_owned();
        report.imported(AREA, "custom_shortcut_command", "interaction.custom_shortcut_command");
    }
    if let Some(raw) = values.remove("custom_shortcut_letter") {
        settings.interaction.custom_shortcut_letter = raw.trim().to_ascii_lowercase();
        report.imported(AREA, "custom_shortcut_letter", "interaction.custom_shortcut_letter");
    }
    if let Some(raw) = values.remove("grid_action_button_slide_target") {
        match parse_grid_slide_target(&raw) {
            Some(target) => {
                settings.interaction.grid_slide_target = target;
                report.imported(AREA, "grid_action_button_slide_target", "interaction.grid_slide_target");
            }
            None => report.skipped(AREA, "grid_action_button_slide_target", "unknown grid slide target"),
        }
    }
    map_bool(values, "grid_command_palette_hotkey", &mut settings.interaction.grid_palette_hotkey, report, "interaction.grid_palette_hotkey");
    map_bool(values, "queue_palette_keep_open", &mut settings.interaction.queue_palette_keep_open, report, "interaction.queue_palette_keep_open");
    map_bool(values, "visualizer_picker_keep_open", &mut settings.interaction.visualizer_picker_keep_open, report, "interaction.visualizer_picker_keep_open");
    skip_key(values, "global_shortcut_portal_enabled", report, "native Wayland shortcut portal setting has no Rust field");
    map_hotkeys(values, settings, report);
    settings.interaction = settings.interaction.clone().normalized();

    // --- desktop mirrors, remote window, scaling ----------------------------------------------
    map_bool(values, "minimize_to_tray", &mut settings.desktop.minimize_to_tray, report, "desktop.minimize_to_tray");
    map_bool(values, "close_to_tray", &mut settings.desktop.close_to_tray, report, "desktop.close_to_tray");
    map_bool(values, "hide_taskbar_icon", &mut settings.desktop.hide_taskbar_icon, report, "desktop.hide_taskbar_icon");
    map_bool(values, "prevent_display_sleep_during_playback", &mut settings.desktop.keep_screen_awake, report, "desktop.keep_screen_awake");
    map_bool(values, "voice_input_pause_enabled", &mut settings.desktop.voice_input_pause, report, "desktop.voice_input_pause");
    map_bool(values, "background_throttling", &mut settings.graphics.background_throttling, report, "graphics.background_throttling");
    map_bool(values, "wallpaper_mac_autohide_dock", &mut settings.desktop.wallpaper_mac_autohide_dock, report, "desktop.wallpaper_mac_autohide_dock");
    map_bool(values, "wallpaper_entry_confirmed", &mut settings.desktop.wallpaper_entry_confirmed, report, "desktop.wallpaper_entry_confirmed");
    map_bool(values, "wallpaper_mode", &mut settings.desktop.wallpaper_mode, report, "desktop.wallpaper_mode");
    map_bool(values, "mod_system_enabled", &mut settings.desktop.mod_system_enabled, report, "desktop.mod_system_enabled");
    map_bool(values, "open_player_on_launch", &mut settings.desktop.open_player_on_launch, report, "desktop.open_player_on_launch");
    map_bool(values, "ui_zoom_enabled", &mut settings.desktop.ui_zoom_enabled, report, "desktop.ui_zoom_enabled");
    if let Some(raw) = values.remove("ui_zoom_step") {
        let parsed = parse_stored_i64(&raw).map(|value| value as u16);
        if parsed.is_some_and(|step| matches!(step, 50 | 67 | 75 | 80 | 90 | 100 | 110 | 125 | 150)) {
            settings.desktop.ui_zoom_step = parsed.unwrap_or(80);
            report.imported(AREA, "ui_zoom_step", "desktop.ui_zoom_step");
        } else {
            report.skipped(AREA, "ui_zoom_step", "unknown UI zoom step");
        }
    }
    map_bool(values, "remote_control_skip_taskbar", &mut settings.remote.hide_taskbar_icon, report, "remote.hide_taskbar_icon");
    map_bool(values, "remote_control_hide_titlebar", &mut settings.remote.appearance.hide_titlebar, report, "remote.appearance.hide_titlebar");
    map_bool(values, "remote_control_click_through", &mut settings.remote.click_through, report, "remote.click_through");
    map_bool(values, "remote_control_expand_cover", &mut settings.remote.appearance.expand_cover, report, "remote.appearance.expand_cover");
    map_bool(values, "remote_control_text_shade", &mut settings.remote.appearance.text_shade, report, "remote.appearance.text_shade");
    if let Some(raw) = values.remove("remote_background_mode") {
        match parse_remote_background(&raw) {
            Some(background) => {
                settings.remote.appearance.background = background;
                report.imported(AREA, "remote_background_mode", "remote.appearance.background");
            }
            None => report.skipped(AREA, "remote_background_mode", "unknown remote background mode"),
        }
    }
    if let Some(raw) = values.remove("remote_control_lyric_layout") {
        match parse_remote_layout(&raw) {
            Some((pairs, rows)) => {
                settings.remote.appearance.lyric_pairs = pairs;
                settings.remote.appearance.lyric_rows = rows;
                report.imported(AREA, "remote_control_lyric_layout", "remote.appearance.lyric_pairs, remote.appearance.lyric_rows");
            }
            None => report.skipped(AREA, "remote_control_lyric_layout", "invalid remote lyric layout string"),
        }
    }
    skip_key(values, "remote_video_export_preset_values", report, "local screen preset values; no Rust config field");
    settings.remote.normalize();

    // --- sources, Navidrome, storage, local-library behaviour ----------------------------------
    if let Some(raw) = values.remove("folia.sources.matchOnly") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(map)) => {
                let mut out = BTreeMap::new();
                for (source, declaration) in map {
                    if let Some(flag) = json_bool(&declaration) {
                        out.insert(source, flag);
                    }
                }
                settings.sources.match_only = out;
                report.imported(AREA, "folia.sources.matchOnly", "sources.match_only");
            }
            _ => report.skipped(AREA, "folia.sources.matchOnly", "value is not a JSON object"),
        }
    }
    // Navidrome connection metadata plus its keyring session.
    let mut navidrome_config_value = None;
    if let Some(raw) = values.remove("navidrome_config") {
        match serde_json::from_str::<Value>(&raw) {
            Ok(value) if value.is_object() => {
                let object = value.as_object().cloned().unwrap_or_default();
                if let Some(server_url) = object.get("serverUrl").and_then(Value::as_str) {
                    settings.navidrome.server_url = server_url.trim().to_owned();
                }
                if let Some(username) = object.get("username").and_then(Value::as_str) {
                    settings.navidrome.username = username.trim().to_owned();
                }
                report.imported(AREA, "navidrome_config", "navidrome.server_url, navidrome.username");
                navidrome_config_value = Some(value);
            }
            _ => report.skipped(AREA, "navidrome_config", "value is not a JSON object"),
        }
    }
    map_bool(values, "navidrome_enabled", &mut settings.navidrome.enabled, report, "navidrome.enabled");
    let navidrome_origin = values
        .remove("navidrome_config_origin")
        .map(|raw| {
            let origin = if raw.trim() == "server" { "server" } else { "manual" };
            settings.navidrome.config_origin = origin.to_owned();
            report.imported(AREA, "navidrome_config_origin", "navidrome.config_origin");
            origin.to_owned()
        })
        .unwrap_or_else(|| "manual".to_owned());
    if let Some(raw) = values.remove("navidrome_server_preset_dismissed") {
        settings.navidrome.preset_dismissed = stored_bool(&raw);
        report.imported(AREA, "navidrome_server_preset_dismissed", "navidrome.preset_dismissed");
    }
    if let Some(raw) = values.remove("folia_navidrome_last_section") {
        settings.navidrome.home_section = raw.trim().to_owned();
        report.imported(AREA, "folia_navidrome_last_section", "navidrome.home_section");
    }
    skip_key(values, "navidrome_server_profile", report, "server profile cache is not a Rust config field");
    if let Some(config) = &navidrome_config_value {
        match navidrome_session_payload(config, &navidrome_origin) {
            Some(payload) => {
                sessions.push(ImportedSession::new("navidrome", "navidrome_config", payload));
                report.imported(AREA, "navidrome_config/session", "keyring:navidrome-session");
            }
            None => report.skipped(AREA, "navidrome_config/session", "incomplete Navidrome sign-in; session not copied"),
        }
    }

    skip_key(values, "enable_media_cache", report, "Rust StorageSettings has no media-cache enable switch");
    skip_key(values, "folia_enable_media_cache", report, "Rust StorageSettings has no media-cache enable switch");
    skip_key(values, "folia_cache_size", report, "legacy cache-size key; folia_media_cache_limit_gb is the current setting");
    if let Some(raw) = values.remove("folia_media_cache_limit_gb") {
        if let Some(gb) = parse_stored_f64(&raw).filter(|value| *value >= 0.0) {
            let bytes = (gb * 1024.0 * 1024.0 * 1024.0).round();
            if bytes.is_finite() && bytes >= 0.0 && bytes <= u64::MAX as f64 {
                settings.storage.media_cache_limit_bytes = Some(bytes as u64);
                report.imported(AREA, "folia_media_cache_limit_gb", "storage.media_cache_limit_bytes");
            } else {
                report.skipped(AREA, "folia_media_cache_limit_gb", "value out of range");
            }
        } else {
            report.skipped(AREA, "folia_media_cache_limit_gb", "invalid number value");
        }
    }
    map_bool(values, "local_library_auto_scan", &mut settings.home.local_library_auto_scan, report, "home.local_library_auto_scan");
    for key in [
        "local_library_auto_match_lyrics",
        "local_library_auto_match_title",
        "local_library_auto_match_artists",
        "local_library_auto_match_album",
        "local_library_auto_match_cover",
    ] {
        skip_key(values, key, report, "Rust has no local-library auto-match setting");
    }
    skip_prefix(values, "folia.personalFm.", report, "Personal FM station selection has no Rust config field");
    skip_key(values, "folia_mod_update_check", report, "no Rust mod update-check setting");
    skip_key(values, "folia_folium_params_v1", report, "mod parameter values are not represented in Rust config");

    // --- per-style visualizer tunings and URL backgrounds -------------------------------------
    for key in ["cadenze_tuning"] {
        if let Some(raw) = values.remove(key) {
            match serde_json::from_str::<Value>(&raw).ok().and_then(|value| json_to_toml(&value)) {
                Some(table) if !settings.visualizer.tables.contains_key("cadenza_tuning") => {
                    settings.visualizer.tables.insert("cadenza_tuning".to_owned(), table);
                    report.imported(AREA, key, "visualizer.tables.cadenza_tuning (older key)");
                }
                Some(_) => report.skipped(AREA, key, "shadowed by cadenza_tuning"),
                None => report.skipped(AREA, key, "invalid tuning JSON"),
            }
        }
    }
    let tuning_keys: Vec<String> = values.keys().filter(|key| key.ends_with("_tuning")).cloned().collect();
    for key in tuning_keys {
        if let Some(raw) = values.remove(&key) {
            let value = serde_json::from_str::<Value>(&raw).ok();
            match value.as_ref().and_then(json_to_toml) {
                Some(table) => {
                    settings.visualizer.tables.insert(key.clone(), table);
                    report.imported(AREA, key.clone(), format!("visualizer.tables.{key}"));
                }
                None => report.skipped(AREA, key.clone(), "invalid tuning JSON"),
            }
        }
    }
    if let Some(raw) = values.remove("visualizer_smart_beat") {
        match serde_json::from_str::<Value>(&raw).ok().and_then(|value| json_to_toml(&value)) {
            Some(value) => {
                let parsed = folia_store::SmartBeatSettings::read(Some(&value));
                settings.visualizer.tables.insert(folia_store::SMART_BEAT_KEY.to_owned(), toml::Value::Table(parsed.table()));
                report.imported(AREA, "visualizer_smart_beat", "visualizer.tables.visualizer_smart_beat");
            }
            None => report.skipped(AREA, "visualizer_smart_beat", "invalid smart-beat JSON"),
        }
    }
    if let Some(raw) = values.remove("url_background_list") {
        match serde_json::from_str::<Value>(&raw).ok().and_then(|value| json_to_toml(&value)) {
            Some(value @ toml::Value::Array(_)) => {
                settings.visualizer.tables.insert("url_background_list".to_owned(), value);
                report.imported(AREA, "url_background_list", "visualizer.tables.url_background_list");
            }
            _ => report.skipped(AREA, "url_background_list", "invalid URL background list JSON"),
        }
    }
    if let Some(raw) = values.remove("url_background_selected_id") {
        settings.visualizer.tables.insert("url_background_selected_id".to_owned(), toml::Value::String(raw.trim().to_owned()));
        report.imported(AREA, "url_background_selected_id", "visualizer.tables.url_background_selected_id");
    }

    // --- explicit skips for safety/credentials and device-local runtime data ------------------
    for (key, reason) in [
        ("netease_cookie", "credential cookie; not copied (external source page store)"),
        ("netease_anonymous_cookie", "anonymous credential cookie; not copied"),
        ("folia_ytm_account", "account display cache; not a Rust config field"),
        ("folia_folium_account_salt_v1", "per-install account salt; not migrated"),
        ("folia_sync_config_v1", "sync server sign-in/config; sync has no Rust config field and credentials are not copied"),
        ("folia_sync_status_v1", "sync runtime state; no Rust field"),
        ("folia_sync_local_settings_updated_at_v1", "sync runtime state; no Rust field"),
        ("folia_sync_theme_registry_v1", "sync theme registry state; no Rust field"),
        ("folia_sync_theme_watermark_v1", "sync theme watermark state; no Rust field"),
        ("native_smtc", "no Rust persisted native-SMTC setting"),
        ("native_smtc_cover_size", "belongs to the unsupported native-SMTC switch"),
        ("console_log_capture", "diagnostic capture switch; mapped only via main-process debug_console_capture_enabled"),
        ("console_log_filters", "diagnostic log filter; no Rust field"),
        ("folia.dev.beatFxDebug", "developer switch; no Rust field"),
        ("i18nextLng", "legacy language cache deleted by the app; folia_app_language is the preference"),
        ("folia_last_seen_guide_version", "onboarding progress; no Rust field"),
        ("folia:gridPanelToggleHintSeen", "one-time hint state; no Rust field"),
        ("folia_loop_shuffle_hint_count", "one-time hint state; no Rust field"),
        ("song_notes_music_notes_hint", "one-time hint state; no Rust field"),
        ("player_control_slot_suggestions_offered_v1", "one-time suggestion state; no Rust field"),
        ("folia_perf_check_offered", "one-time suggestion state; no Rust field"),
        ("folia_local_folder_access_checked", "one-time local folder permission check; no Rust field"),
        ("folia_folium_fault_notice_muted_v1", "notice muting state; no Rust field"),
        ("folia_explore_memory", "explore feed memory; no Rust config field"),
        ("folia_shuffle_round", "runtime shuffle round; no Rust config field"),
        ("folia_bravais_playing_card:v1", "runtime wall playback card state; no Rust field"),
        ("folia_local_music_last_row", "last selected local row; no Rust config field"),
        ("folia_settings_last_section", "last settings page; no Rust field"),
        ("last_app_view", "last open app view; no Rust field"),
        ("folia_playback_source", "currently playing source runtime state; no Rust field"),
        ("last_home_online_tab", "last online home tab; Rust general.home_tab stores the selected home tab"),
        ("add_to_playlist_last_pane", "picker UI state; no Rust field"),
        ("add_to_playlist_last_folia_playlist", "last used playlist id; no Rust field"),
        ("folia_mod_update_checked_at", "background update check timestamp; no Rust field"),
        ("folia_track_click_filtered_queue", "no Rust playback setting for filtered-queue track clicks"),
        ("folia_playback_report:", "per-source report key without a provider id; not used"),
        ("folia_playback_report:*", "per-source report key template entry; concrete keys handled above"),
    ] {
        skip_key(values, key, report, reason);
    }
    skip_prefix(values, "online_provider:", report, "provider page-store value; provider-specific and not copied into config");
    skip_prefix(values, "folia_bravais_layout:v1:", report, "session layout memory; no Rust config field");
    skip_prefix(values, "debug_window_pos_", report, "debug window position; no Rust field");

    // Anything left is not mapped: report the key name and reason only, never its value.
    let remaining: Vec<String> = values.keys().cloned().collect();
    for key in remaining {
        let reason = if key.starts_with("folia") || key.starts_with("online_provider") {
            "device-local runtime/onboarding/usage state or unmapped renderer key"
        } else {
            "unmapped renderer key"
        };
        report.skipped(AREA, key, reason);
    }
    values.clear();
}
