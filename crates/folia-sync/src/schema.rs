use serde_json::Value;

use crate::date::is_iso_date_string;
use crate::theme::sanitize_dual_theme;
use crate::types::{
    SYNC_SCHEMA_VERSION, SyncLibraryExportBundle, SyncRemoteState, SyncThemeBucketSummary, SyncThemeManifest,
    SyncedSettingsRecord, SyncedThemeRecord, SyncedThemeSource, SyncedVisualSettings,
};

const BUILTIN_VISUALIZER_MODES: [&str; 19] = [
    "cadenza", "cappella", "claddagh", "classic", "diorama", "nebbia", "fume", "hanabi", "lumiere", "machi",
    "metaphor", "monet", "partita", "pendolo", "sonnet", "still", "tempera", "tilt", "tune",
];

const BUILTIN_BACKGROUND_MODES: [&str; 6] = ["common", "latent", "monet", "nomand", "sora", "url"];

fn finite_number(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|number| number.is_finite())
}

fn string_array(value: Option<&Value>) -> Option<Vec<String>> {
    let array = value?.as_array()?;
    if array.iter().all(|item| item.is_string()) {
        Some(array.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect())
    } else {
        None
    }
}

fn font_style(value: Option<&Value>) -> Option<String> {
    match value?.as_str()? {
        "sans" => Some("sans".to_owned()),
        "serif" => Some("serif".to_owned()),
        "mono" => Some("mono".to_owned()),
        _ => None,
    }
}

fn normalize_random_visualizer_modes(value: &Value) -> Vec<String> {
    let selected: Vec<&str> =
        value.as_array().map_or_else(Vec::new, |items| items.iter().filter_map(Value::as_str).collect());
    let modes: Vec<String> =
        BUILTIN_VISUALIZER_MODES.iter().copied().filter(|mode| selected.contains(mode)).map(str::to_owned).collect();
    if modes.is_empty() { BUILTIN_VISUALIZER_MODES.iter().map(|mode| (*mode).to_owned()).collect() } else { modes }
}

fn is_builtin_background_mode(value: &Value) -> bool {
    value.as_str().is_some_and(|mode| BUILTIN_BACKGROUND_MODES.contains(&mode))
}

fn parse_subtitle_overlay_layout(value: &Value) -> Option<String> {
    let original = value.as_str()?;
    const SUFFIX: &str = "|only";
    let rows_only = original.ends_with(SUFFIX);
    let rows_text = if rows_only { original.strip_suffix(SUFFIX)? } else { original };
    let rows: Vec<&str> = rows_text.split('+').collect();
    if rows.len() > 3 {
        return None;
    }
    let first_valid = matches!(rows.first().copied().unwrap_or_default(), "current" | "translation" | "romanization");
    let follow_valid = rows.iter().skip(1).all(|row| matches!(*row, "next" | "translation" | "romanization"));
    (first_valid && follow_valid).then(|| original.to_owned())
}

fn copy_tuning(settings: &mut SyncedVisualSettings, source: &serde_json::Map<String, Value>, key: &str) {
    if let Some(value) = source.get(key) {
        match key {
            "classicTuning" => settings.classic_tuning = Some(value.clone()),
            "cadenzaTuning" => settings.cadenza_tuning = Some(value.clone()),
            "partitaTuning" => settings.partita_tuning = Some(value.clone()),
            "fumeTuning" => settings.fume_tuning = Some(value.clone()),
            "claddaghTuning" => settings.claddagh_tuning = Some(value.clone()),
            "cappellaTuning" => settings.cappella_tuning = Some(value.clone()),
            "tiltTuning" => settings.tilt_tuning = Some(value.clone()),
            "dioramaTuning" => settings.diorama_tuning = Some(value.clone()),
            "monetBackgroundTuning" => settings.monet_background_tuning = Some(value.clone()),
            "nomandBackgroundTuning" => settings.nomand_background_tuning = Some(value.clone()),
            "latentBackgroundTuning" => settings.latent_background_tuning = Some(value.clone()),
            "soraBackgroundTuning" => settings.sora_background_tuning = Some(value.clone()),
            "monetTuning" => settings.monet_tuning = Some(value.clone()),
            "pendoloTuning" => settings.pendolo_tuning = Some(value.clone()),
            "sonnetTuning" => settings.sonnet_tuning = Some(value.clone()),
            "temperaTuning" => settings.tempera_tuning = Some(value.clone()),
            "lumiereTuning" => settings.lumiere_tuning = Some(value.clone()),
            _ => {}
        }
    }
}

fn parse_synced_visual_settings(value: &serde_json::Map<String, Value>) -> SyncedVisualSettings {
    let mut settings = SyncedVisualSettings::default();
    let get = |key: &str| value.get(key);

    if let Some(v) = get("followSystemTheme").and_then(Value::as_bool) {
        settings.follow_system_theme = Some(v);
    }
    if let Some(v) = get("visualizerMode").and_then(Value::as_str).filter(|v| !v.trim().is_empty()) {
        settings.visualizer_mode = Some(v.to_owned());
    }
    if let Some(v) = get("randomVisualizerModePerSong").and_then(Value::as_bool) {
        settings.random_visualizer_mode_per_song = Some(v);
    }
    if let Some(v) = get("randomVisualizerModes").filter(|v| v.is_array()) {
        settings.random_visualizer_modes = Some(normalize_random_visualizer_modes(v));
    }
    if get("visualizerBackgroundMode") == Some(&Value::Null) {
        settings.visualizer_background_mode = Some(None);
    } else if get("visualizerBackgroundMode").is_some_and(is_builtin_background_mode) {
        settings.visualizer_background_mode =
            Some(get("visualizerBackgroundMode").and_then(Value::as_str).map(str::to_owned));
    }
    if let Some(v) = finite_number(get("backgroundOpacity")) {
        settings.background_opacity = Some(v);
    }
    if let Some(v) = finite_number(get("visualizerOpacity")) {
        settings.visualizer_opacity = Some(v);
    }
    if let Some(v) = get("hidePlayerTranslationSubtitle").and_then(Value::as_bool) {
        settings.hide_player_translation_subtitle = Some(v);
    }
    if let Some(v) = get("showSubtitleTranslation").and_then(Value::as_bool) {
        settings.show_subtitle_translation = Some(v);
    }
    if let Some(v) = get("subtitleContentMode")
        .and_then(Value::as_str)
        .filter(|v| matches!(*v, "translation" | "romanization" | "both" | "none"))
    {
        settings.subtitle_content_mode = Some(v.to_owned());
    }
    if let Some(v) = get("subtitleOverlayLayout").and_then(parse_subtitle_overlay_layout) {
        settings.subtitle_overlay_layout = Some(v);
    }
    if let Some(v) = get("subtitleOverlayBackground").and_then(Value::as_bool) {
        settings.subtitle_overlay_background = Some(v);
    }
    if let Some(v) = get("subtitleUpcomingLyricsBlur").and_then(Value::as_bool) {
        settings.subtitle_upcoming_lyrics_blur = Some(v);
    }
    if let Some(v) = font_style(get("lyricsFontStyle")) {
        settings.lyrics_font_style = Some(v);
    }
    if let Some(v) = finite_number(get("lyricsFontScale")) {
        settings.lyrics_font_scale = Some(v);
    }
    if get("lyricsFontWeight") == Some(&Value::Null) {
        settings.lyrics_font_weight = Some(None);
    } else if let Some(v) = finite_number(get("lyricsFontWeight")).filter(|v| (100.0..=900.0).contains(v)) {
        settings.lyrics_font_weight = Some(Some(v));
    }
    if let Some(v) = string_array(get("lyricsFontFallbackFamilies")) {
        settings.lyrics_font_fallback_families = Some(v);
    }
    if let Some(v) = get("subtitleFontInheritsLyrics").and_then(Value::as_bool) {
        settings.subtitle_font_inherits_lyrics = Some(v);
    }
    if let Some(v) = font_style(get("subtitleFontStyle")) {
        settings.subtitle_font_style = Some(v);
    }
    if get("subtitleFontWeight") == Some(&Value::Null) {
        settings.subtitle_font_weight = Some(None);
    } else if let Some(v) = finite_number(get("subtitleFontWeight")).filter(|v| (100.0..=900.0).contains(v)) {
        settings.subtitle_font_weight = Some(Some(v));
    }
    if get("subtitleFontFamily") == Some(&Value::Null) {
        settings.subtitle_font_family = Some(None);
    } else if let Some(v) = get("subtitleFontFamily").and_then(Value::as_str) {
        settings.subtitle_font_family = Some(Some(v.to_owned()));
    }
    if let Some(v) = string_array(get("subtitleFontFallbackFamilies")) {
        settings.subtitle_font_fallback_families = Some(v);
    }
    if get("visualizerTunings").is_some_and(Value::is_object) {
        settings.visualizer_tunings = get("visualizerTunings").cloned();
    }

    for key in [
        "classicTuning",
        "cadenzaTuning",
        "partitaTuning",
        "fumeTuning",
        "claddaghTuning",
        "cappellaTuning",
        "tiltTuning",
        "dioramaTuning",
        "monetBackgroundTuning",
        "nomandBackgroundTuning",
        "latentBackgroundTuning",
        "soraBackgroundTuning",
        "monetTuning",
        "pendoloTuning",
        "sonnetTuning",
        "temperaTuning",
        "lumiereTuning",
    ] {
        copy_tuning(&mut settings, value, key);
    }
    // Upstream defines `smartBeat` in the type but never copies it in this parser; the dropped
    // field is canonical dead behavior and is deliberately preserved.
    if let Some(v) = get("urlBackgroundList").and_then(Value::as_array) {
        settings.url_background_list = Some(v.clone());
    }
    if get("urlBackgroundSelectedId") == Some(&Value::Null) {
        settings.url_background_selected_id = Some(None);
    } else if let Some(v) = get("urlBackgroundSelectedId").and_then(Value::as_str) {
        settings.url_background_selected_id = Some(Some(v.to_owned()));
    }
    if get("homeLayoutStyle").and_then(Value::as_str).is_some_and(|v| matches!(v, "carousel" | "grid")) {
        // Upstream assigns the literal 'grid' for either valid input. This is a canonical bug, not a typo here.
        settings.home_layout_style = Some("grid".to_owned());
    }
    if let Some(v) = get("grid3dCardStyle").and_then(Value::as_str).filter(|v| matches!(*v, "image" | "card")) {
        settings.grid3d_card_style = Some(v.to_owned());
    }
    settings
}

pub fn parse_synced_settings_record(value: &Value) -> Option<SyncedSettingsRecord> {
    let object = value.as_object()?;
    if object.get("schemaVersion").and_then(Value::as_u64) != Some(u64::from(SYNC_SCHEMA_VERSION))
        || !object.get("updatedAt").is_some_and(is_iso_date_string)
    {
        return None;
    }
    let data = object.get("data")?.as_object()?;
    Some(SyncedSettingsRecord {
        schema_version: SYNC_SCHEMA_VERSION,
        updated_at: object.get("updatedAt")?.as_str()?.to_owned(),
        data: parse_synced_visual_settings(data),
    })
}

pub fn parse_synced_theme_record(value: &Value) -> Option<SyncedThemeRecord> {
    let object = value.as_object()?;
    let fingerprint = object.get("fingerprint")?.as_str()?.to_owned();
    if fingerprint.is_empty()
        || !object.get("updatedAt").is_some_and(is_iso_date_string)
        || !object.get("theme").is_some_and(Value::is_object)
    {
        return None;
    }
    let source = match object.get("source").and_then(Value::as_str) {
        Some("auto") => SyncedThemeSource::Auto,
        Some("fallback") => SyncedThemeSource::Fallback,
        Some("edited") => SyncedThemeSource::Edited,
        _ => SyncedThemeSource::Manual,
    };
    Some(SyncedThemeRecord {
        fingerprint,
        theme: sanitize_dual_theme(object.get("theme").unwrap_or(&Value::Null)),
        updated_at: object.get("updatedAt")?.as_str()?.to_owned(),
        source,
    })
}

pub fn parse_synced_theme_records(value: &Value) -> Vec<SyncedThemeRecord> {
    value.as_array().map_or_else(Vec::new, |items| items.iter().filter_map(parse_synced_theme_record).collect())
}

pub fn parse_sync_library_export_bundle(value: &Value) -> Option<SyncLibraryExportBundle> {
    let object = value.as_object()?;
    if object.get("kind").and_then(Value::as_str) != Some("folia-sync-export")
        || object.get("schemaVersion").and_then(Value::as_u64) != Some(u64::from(SYNC_SCHEMA_VERSION))
        || !object.get("exportedAt").is_some_and(is_iso_date_string)
    {
        return None;
    }
    let theme_values = object.get("themes")?.as_array()?;
    let mut themes = Vec::with_capacity(theme_values.len());
    for theme in theme_values {
        themes.push(parse_synced_theme_record(theme)?);
    }
    let settings = if object.get("settings") == Some(&Value::Null) {
        None
    } else {
        Some(parse_synced_settings_record(object.get("settings")?)?)
    };
    Some(SyncLibraryExportBundle {
        kind: "folia-sync-export".to_owned(),
        schema_version: SYNC_SCHEMA_VERSION,
        exported_at: object.get("exportedAt")?.as_str()?.to_owned(),
        settings,
        themes,
    })
}

fn optional_date_field(object: &serde_json::Map<String, Value>, key: &str) -> Option<Option<String>> {
    match object.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) if is_iso_date_string(value) => value.as_str().map(|text| Some(text.to_owned())),
        Some(_) => None,
    }
}

pub fn parse_sync_remote_state(value: &Value) -> Option<SyncRemoteState> {
    let object = value.as_object()?;
    if object.get("schemaVersion").and_then(Value::as_u64) != Some(u64::from(SYNC_SCHEMA_VERSION)) {
        return None;
    }
    let settings_updated_at = optional_date_field(object, "settingsUpdatedAt")?;
    let themes_updated_at = optional_date_field(object, "themesUpdatedAt")?;
    let theme_count = finite_number(object.get("themeCount"))?;
    Some(SyncRemoteState {
        schema_version: SYNC_SCHEMA_VERSION,
        settings_updated_at,
        themes_updated_at,
        theme_count: u32::try_from(theme_count.trunc().max(0.0) as u64).unwrap_or(u32::MAX),
    })
}

fn parse_theme_bucket_summary(value: &Value) -> Option<SyncThemeBucketSummary> {
    let object = value.as_object()?;
    let bucket_id = object.get("bucketId")?.as_u64()?;
    if object.get("bucketId")?.as_f64()?.fract() != 0.0 {
        return None;
    }
    let count = finite_number(object.get("count"))?;
    let hash = object.get("hash")?.as_str()?.to_owned();
    let updated_at = optional_date_field(object, "updatedAt")?;
    Some(SyncThemeBucketSummary {
        bucket_id: u32::try_from(bucket_id).ok()?,
        count: u32::try_from(count.trunc().max(0.0) as u64).unwrap_or(u32::MAX),
        hash,
        updated_at,
    })
}

pub fn parse_sync_theme_manifest(value: &Value) -> Option<SyncThemeManifest> {
    let object = value.as_object()?;
    if object.get("schemaVersion").and_then(Value::as_u64) != Some(u64::from(SYNC_SCHEMA_VERSION)) {
        return None;
    }
    let bucket_count_value = object.get("bucketCount")?.as_i64()?;
    if object.get("bucketCount")?.as_f64()?.fract() != 0.0 {
        return None;
    }
    let bucket_values = object.get("buckets")?.as_array()?;
    let mut buckets = Vec::with_capacity(bucket_values.len());
    for bucket in bucket_values {
        buckets.push(parse_theme_bucket_summary(bucket)?);
    }
    Some(SyncThemeManifest { schema_version: SYNC_SCHEMA_VERSION, bucket_count: bucket_count_value, buckets })
}
