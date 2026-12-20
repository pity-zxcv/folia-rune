use serde_json::Value;

use crate::types::{SyncDualTheme, SyncTheme, SyncThemeWordColor};

fn fallback_light_theme() -> SyncTheme {
    SyncTheme {
        name: "AI Light".to_owned(),
        background_color: "#ffffff".to_owned(),
        primary_color: "#111827".to_owned(),
        accent_color: "#2563eb".to_owned(),
        secondary_color: "#475569".to_owned(),
        font_style: "sans".to_owned(),
        animation_intensity: "normal".to_owned(),
        word_colors: Some(Vec::new()),
        lyrics_icons: Some(Vec::new()),
        provider: Some("AI".to_owned()),
        description: None,
    }
}

fn fallback_dark_theme() -> SyncTheme {
    SyncTheme {
        name: "AI Dark".to_owned(),
        background_color: "#0f172a".to_owned(),
        primary_color: "#f8fafc".to_owned(),
        accent_color: "#7dd3fc".to_owned(),
        secondary_color: "#cbd5e1".to_owned(),
        font_style: "sans".to_owned(),
        animation_intensity: "normal".to_owned(),
        word_colors: Some(Vec::new()),
        lyrics_icons: Some(Vec::new()),
        provider: Some("AI".to_owned()),
        description: None,
    }
}

pub fn fallback_ai_dual_theme() -> SyncDualTheme {
    SyncDualTheme { light: fallback_light_theme(), dark: fallback_dark_theme() }
}

fn normalize_hex_color_candidate(value: &Value) -> Option<String> {
    let trimmed = value.as_str()?.trim();
    let hex = trimmed.strip_prefix('#')?;
    if !matches!(hex.len(), 3 | 6) || !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }
    let lower = hex.to_ascii_lowercase();
    if lower.len() == 3 {
        let mut expanded = String::with_capacity(7);
        expanded.push('#');
        for ch in lower.chars() {
            expanded.push(ch);
            expanded.push(ch);
        }
        Some(expanded)
    } else {
        Some(format!("#{lower}"))
    }
}

pub fn is_theme_hex_color(value: &Value) -> bool {
    normalize_hex_color_candidate(value).is_some()
}

pub fn normalize_theme_hex_color(value: &Value, fallback: &str, hard_fallback: &str) -> String {
    normalize_hex_color_candidate(value)
        .or_else(|| normalize_hex_color_candidate(&Value::String(fallback.to_owned())))
        .unwrap_or_else(|| hard_fallback.to_owned())
}

fn normalize_font_style(value: Option<&Value>, fallback: &str) -> String {
    match value.and_then(Value::as_str) {
        Some("serif") => "serif".to_owned(),
        Some("mono") => "mono".to_owned(),
        Some("sans") => "sans".to_owned(),
        _ => fallback.to_owned(),
    }
}

fn normalize_animation_intensity(value: Option<&Value>, fallback: &str) -> String {
    match value.and_then(Value::as_str) {
        Some("calm") => "calm".to_owned(),
        Some("chaotic") => "chaotic".to_owned(),
        Some("normal") => "normal".to_owned(),
        _ => fallback.to_owned(),
    }
}

fn normalize_word_colors(value: &Value, fallback_color: &str) -> Vec<SyncThemeWordColor> {
    let Some(entries) = value.as_array() else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries {
        let Some(object) = entry.as_object() else { continue };
        let word = object.get("word").and_then(Value::as_str).unwrap_or_default().trim();
        if word.is_empty() {
            continue;
        }
        let color = normalize_theme_hex_color(object.get("color").unwrap_or(&Value::Null), fallback_color, "#ffffff");
        out.push(SyncThemeWordColor { word: word.to_owned(), color });
    }
    out
}

fn normalize_lyrics_icons(value: &Value) -> Vec<String> {
    let Some(entries) = value.as_array() else { return Vec::new() };
    entries
        .iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|icon| !icon.is_empty())
        .take(12)
        .map(str::to_owned)
        .collect()
}

pub fn sanitize_theme(value: &Value, fallback_theme: &SyncTheme) -> SyncTheme {
    let empty = serde_json::Map::new();
    let source = value.as_object().unwrap_or(&empty);
    let accent_source = source.get("accentColor").unwrap_or(&Value::Null);
    let accent_color = normalize_theme_hex_color(accent_source, &fallback_theme.accent_color, "#ffffff");
    let get = |key: &str| source.get(key);

    let name = get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(&fallback_theme.name)
        .to_owned();
    let description = match get("description").and_then(Value::as_str) {
        Some(description) => Some(description.trim().to_owned()),
        None => fallback_theme.description.clone(),
    };
    let word_colors = if source.contains_key("wordColors") {
        Some(normalize_word_colors(get("wordColors").unwrap_or(&Value::Null), &accent_color))
    } else {
        fallback_theme.word_colors.clone()
    };
    let lyrics_icons = if source.contains_key("lyricsIcons") {
        Some(normalize_lyrics_icons(get("lyricsIcons").unwrap_or(&Value::Null)))
    } else {
        fallback_theme.lyrics_icons.clone()
    };
    let provider = get("provider")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|provider| !provider.is_empty())
        .map(str::to_owned)
        .or_else(|| fallback_theme.provider.clone());

    SyncTheme {
        name,
        background_color: normalize_theme_hex_color(
            get("backgroundColor").unwrap_or(&Value::Null),
            &fallback_theme.background_color,
            "#ffffff",
        ),
        primary_color: normalize_theme_hex_color(
            get("primaryColor").unwrap_or(&Value::Null),
            &fallback_theme.primary_color,
            "#ffffff",
        ),
        accent_color,
        secondary_color: normalize_theme_hex_color(
            get("secondaryColor").unwrap_or(&Value::Null),
            &fallback_theme.secondary_color,
            "#ffffff",
        ),
        font_style: normalize_font_style(get("fontStyle"), &fallback_theme.font_style),
        animation_intensity: normalize_animation_intensity(
            get("animationIntensity"),
            &fallback_theme.animation_intensity,
        ),
        word_colors,
        lyrics_icons,
        provider,
        description,
    }
}

pub fn sanitize_dual_theme(value: &Value) -> SyncDualTheme {
    sanitize_dual_theme_with_fallback(value, &fallback_ai_dual_theme())
}

pub fn sanitize_dual_theme_with_fallback(value: &Value, fallback_theme: &SyncDualTheme) -> SyncDualTheme {
    let empty = serde_json::Map::new();
    let source = value.as_object().unwrap_or(&empty);
    SyncDualTheme {
        light: sanitize_theme(source.get("light").unwrap_or(&Value::Null), &fallback_theme.light),
        dark: sanitize_theme(source.get("dark").unwrap_or(&Value::Null), &fallback_theme.dark),
    }
}
