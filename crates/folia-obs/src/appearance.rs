use folia_appearance::{
    builtin_visualizer_modes, decompress_config, normalize_card_position, normalize_lyric_render_quality,
};
use serde_json::{Map, Value, json};

use crate::ObsThemeMode;

#[derive(Debug, Clone, Default)]
pub struct ObsAppearanceOptions {
    pub is_daylight: bool,
    pub transparent: bool,
    pub visualizer_override: Option<String>,
    pub theme_mode: Option<ObsThemeMode>,
}

fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.as_object().and_then(|object| object.get(key))
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0 && !number.is_nan()),
        Value::String(value) => !value.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn put_if_present(out: &mut Map<String, Value>, key: &str, value: Option<&Value>) {
    if let Some(value) = value {
        out.insert(key.to_owned(), value.clone());
    }
}

fn valid_subtitle_layout(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    let body = text.strip_suffix("|only").unwrap_or(text);
    let rows: Vec<&str> = body.split('+').collect();
    if rows.len() > 3 || !matches!(rows.first().copied(), Some("current" | "translation" | "romanization")) {
        return None;
    }
    if rows.iter().skip(1).all(|row| matches!(*row, "next" | "translation" | "romanization")) {
        Some(text.to_owned())
    } else {
        None
    }
}

fn card_position_json(position: folia_appearance::CardPosition) -> Value {
    json!({ "x": position.x, "y": position.y })
}

/// `resolveObsNowPlayingCard`: null unless enabled for OBS and mode is auto/always.
pub fn resolve_obs_now_playing_card(input: &Value) -> Value {
    if get(input, "inObs") != Some(&Value::Bool(true)) {
        return Value::Null;
    }
    let mode = get(input, "mode").and_then(Value::as_str);
    if !matches!(mode, Some("auto" | "always")) {
        return Value::Null;
    }
    let timeout = get(input, "timeoutSec")
        .and_then(Value::as_f64)
        .filter(|seconds| seconds.is_finite())
        .map_or(10_i64, |seconds| seconds.round().clamp(3.0, 60.0) as i64);
    json!({
        "mode": mode.unwrap_or_default(),
        "timeoutSec": timeout,
        "position": get(input, "position").and_then(normalize_card_position).map_or(Value::Null, card_position_json),
    })
}

fn is_builtin_mode(value: &Value) -> bool {
    value.as_str().is_some_and(|mode| builtin_visualizer_modes().contains(&mode))
}

fn normalized_lyric_quality(decoded: &Value) -> Option<Value> {
    let raw = get(decoded, "lyricRenderQuality")?;
    truthy(raw).then(|| normalize_lyric_render_quality(raw))
}

/// `buildObsAppearanceFromShortcode` as a JSON-shaped appearance object.
///
/// Properties absent upstream (`undefined`) are absent here; null values survive as null.
pub fn build_obs_appearance_from_shortcode(cfg: Option<&str>, options: &ObsAppearanceOptions) -> Value {
    let decoded = cfg.filter(|cfg| !cfg.is_empty()).and_then(|cfg| decompress_config(cfg).ok()).unwrap_or(Value::Null);

    let override_mode = options
        .visualizer_override
        .as_deref()
        .filter(|mode| !mode.is_empty() && builtin_visualizer_modes().contains(mode));
    let decoded_mode = get(&decoded, "visualizerMode").filter(|mode| is_builtin_mode(mode)).and_then(Value::as_str);
    let mode = override_mode.or(decoded_mode).unwrap_or("classic");

    let dynamic = matches!(options.theme_mode, Some(ObsThemeMode::Builtin | ObsThemeMode::Ai));
    // Upstream writes null when there is no usable theme payload, but a truthy theme object whose
    // selected side is absent yields undefined (omitted from the JSON-shaped object), not null.
    let theme_missing_side = !dynamic
        && get(&decoded, "theme").is_some_and(truthy)
        && get(get(&decoded, "theme").unwrap_or(&Value::Null), if options.is_daylight { "light" } else { "dark" })
            .is_none();
    let theme = if !dynamic {
        get(&decoded, "theme")
            .filter(|theme| truthy(theme))
            .and_then(|theme| get(theme, if options.is_daylight { "light" } else { "dark" }))
            .cloned()
            .unwrap_or(Value::Null)
    } else {
        Value::Null
    };

    let mut common = Map::new();
    put_if_present(&mut common, "opacity", get(&decoded, "backgroundOpacity"));
    put_if_present(&mut common, "useCoverColorBg", get(&decoded, "useCoverColorBg"));
    put_if_present(&mut common, "disableGeometricBackground", get(&decoded, "disableVisualizerGeometricBackground"));
    put_if_present(&mut common, "disableVignette", get(&decoded, "disableVisualizerVignette"));

    let url_items = get(&decoded, "urlBackgroundList").filter(|value| value.is_array());
    let mut background = Map::new();
    if let Some(mode) = get(&decoded, "visualizerBackgroundMode").filter(|value| !value.is_null()) {
        background.insert("mode".to_owned(), mode.clone());
    }
    background.insert("transparent".to_owned(), json!(options.transparent));
    background.insert("common".to_owned(), Value::Object(common));
    for (decoded_key, background_key) in [
        ("monetBackgroundTuning", "monet"),
        ("nomandBackgroundTuning", "nomand"),
        ("latentBackgroundTuning", "latent"),
        ("soraBackgroundTuning", "sora"),
    ] {
        if let Some(tuning) = get(&decoded, decoded_key).filter(|value| truthy(value)) {
            background.insert(background_key.to_owned(), json!({ "tuning": tuning }));
        }
    }
    if url_items.is_some() || get(&decoded, "urlBackgroundSelectedId").is_some_and(truthy) {
        let mut url = Map::new();
        if let Some(items) = url_items {
            url.insert("items".to_owned(), items.clone());
        }
        put_if_present(&mut url, "selectedId", get(&decoded, "urlBackgroundSelectedId"));
        background.insert("url".to_owned(), Value::Object(url));
    }

    let mut out = Map::new();
    out.insert("mode".to_owned(), json!(mode));
    out.insert("isDaylight".to_owned(), json!(options.is_daylight));
    out.insert("transparent".to_owned(), json!(options.transparent));
    if !theme_missing_side {
        out.insert("theme".to_owned(), theme);
    }
    put_if_present(&mut out, "visualizerTunings", get(&decoded, "visualizerTunings"));
    for (decoded_key, output_key) in [
        ("visualizerOpacity", "visualizerOpacity"),
        ("lyricsFontScale", "lyricsFontScale"),
        ("subtitleFontScale", "subtitleFontScale"),
        ("lyricsFontWeight", "lyricsFontWeight"),
        ("staticMode", "staticMode"),
        ("hidePlayerTranslationSubtitle", "hideTranslationSubtitle"),
        ("showSubtitleTranslation", "showSubtitleTranslation"),
        ("subtitleContentMode", "subtitleContentMode"),
        ("subtitleOverlayBackground", "subtitleOverlayBackground"),
        ("subtitleUpcomingLyricsBlur", "subtitleUpcomingLyricsBlur"),
        ("subtitleOverlayOpacity", "subtitleOverlayOpacity"),
        ("showHarmonySubtitle", "showHarmonySubtitle"),
        ("harmonySubtitleBackground", "harmonySubtitleBackground"),
        ("lyricsFontStyle", "lyricsFontStyle"),
        ("lyricsCustomFontFamily", "lyricsCustomFontFamily"),
        ("subtitleFontInheritsLyrics", "subtitleFontInheritsLyrics"),
        ("subtitleFontStyle", "subtitleFontStyle"),
        ("subtitleFontWeight", "subtitleFontWeight"),
        ("subtitleFontFamily", "subtitleFontFamily"),
    ] {
        put_if_present(&mut out, output_key, get(&decoded, decoded_key));
    }
    if let Some(layout) = get(&decoded, "subtitleOverlayLayout").and_then(valid_subtitle_layout) {
        out.insert("subtitleOverlayLayout".to_owned(), json!(layout));
    }
    if let Some(quality) = normalized_lyric_quality(&decoded) {
        out.insert("lyricRenderQuality".to_owned(), quality);
    }
    if let Some(items) = get(&decoded, "lyricsFontFallbackFamilies").filter(|value| value.is_array()) {
        out.insert("lyricsFontFallbackFamilies".to_owned(), items.clone());
    }
    if let Some(items) = get(&decoded, "subtitleFontFallbackFamilies").filter(|value| value.is_array()) {
        out.insert("subtitleFontFallbackFamilies".to_owned(), items.clone());
    }
    out.insert("background".to_owned(), Value::Object(background));
    out.insert(
        "nowPlayingCard".to_owned(),
        resolve_obs_now_playing_card(&json!({
            "inObs": get(&decoded, "stageTrackPillInObs").cloned().unwrap_or(Value::Null),
            "mode": get(&decoded, "stageTrackPillMode").cloned().unwrap_or(Value::Null),
            "timeoutSec": get(&decoded, "stageTrackPillTimeoutSec").cloned().unwrap_or(Value::Null),
            "position": get(&decoded, "stageTrackPillPosition").cloned().unwrap_or(Value::Null),
        })),
    );
    Value::Object(out)
}
