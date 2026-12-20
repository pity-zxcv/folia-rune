use serde_json::{Map, Value};

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
    }
}

fn insert(out: &mut Map<String, Value>, key: &str, source: &Value, source_key: &str) {
    if let Some(value) = source.get(source_key) {
        out.insert(key.to_owned(), value.clone());
    }
}

fn object(entries: impl IntoIterator<Item = (String, Value)>) -> Value {
    entries.into_iter().collect::<Map<String, Value>>().into()
}

fn stored_smart_beat(value: &Value) -> Value {
    let mode = value.get("mode").cloned().unwrap_or(Value::Null);
    let enabled = mode.as_str() == Some("on");
    let effects = value.get("effects").cloned().unwrap_or(Value::Null);
    object([("mode".to_owned(), mode), ("enabled".to_owned(), Value::Bool(enabled)), ("effects".to_owned(), effects)])
}

/// JSON-shaped snapshots of the upstream stores read by `buildVisualSettingsConfig`.
pub struct VisualSettingsStores<'a> {
    pub stage: &'a Value,
    pub theme: &'a Value,
    pub typography: &'a Value,
    pub visualizer: &'a Value,
    pub library_wall: &'a Value,
    pub lattice: &'a Value,
    pub player_chrome: &'a Value,
    pub scratchpad: &'a Value,
    pub theme_auto_switch_enabled: bool,
    pub theme_auto_generate_enabled: bool,
    pub theme_generation_source: &'a str,
}

/// `buildVisualSettingsConfig`: field list and insertion order are wire-visible because the result is
/// compressed into copied OBS/config URLs.
pub fn build_visual_settings_config(stores: &VisualSettingsStores<'_>) -> Value {
    let mut out = Map::new();
    let auto_switch = stores.theme_auto_switch_enabled;
    out.insert("songThemeAutoSwitchEnabled".to_owned(), Value::Bool(auto_switch));
    out.insert(
        "songThemeAutoGenerateEnabled".to_owned(),
        Value::Bool(auto_switch && stores.theme_auto_generate_enabled),
    );
    out.insert("themeGenerationSource".to_owned(), Value::String(stores.theme_generation_source.to_owned()));

    insert(&mut out, "followSystemTheme", stores.theme, "followSystemTheme");
    insert(&mut out, "visualizerMode", stores.visualizer, "visualizerMode");
    insert(&mut out, "randomVisualizerModePerSong", stores.visualizer, "randomVisualizerModePerSong");
    insert(&mut out, "randomVisualizerModes", stores.visualizer, "randomVisualizerModes");
    insert(&mut out, "visualizerBackgroundMode", stores.visualizer, "visualizerBackgroundMode");
    insert(&mut out, "backgroundOpacity", stores.visualizer, "backgroundOpacity");
    insert(&mut out, "useCoverColorBg", stores.theme, "useCoverColorBg");
    insert(&mut out, "disableVisualizerGeometricBackground", stores.visualizer, "disableVisualizerGeometricBackground");
    insert(&mut out, "disableVisualizerVignette", stores.visualizer, "disableVisualizerVignette");
    insert(&mut out, "staticMode", stores.theme, "staticMode");
    insert(&mut out, "visualizerOpacity", stores.visualizer, "visualizerOpacity");
    insert(&mut out, "lyricRenderQuality", stores.visualizer, "lyricRenderQuality");

    insert(&mut out, "hidePlayerTranslationSubtitle", stores.typography, "hidePlayerTranslationSubtitle");
    insert(&mut out, "showSubtitleTranslation", stores.typography, "showSubtitleTranslation");
    insert(&mut out, "subtitleContentMode", stores.typography, "subtitleContentMode");
    insert(&mut out, "subtitleOverlayLayout", stores.typography, "subtitleOverlayLayout");
    insert(&mut out, "subtitleOverlayBackground", stores.typography, "subtitleOverlayBackground");
    insert(&mut out, "subtitleUpcomingLyricsBlur", stores.typography, "subtitleUpcomingLyricsBlur");
    insert(&mut out, "subtitleOverlayOpacity", stores.typography, "subtitleOverlayOpacity");
    insert(&mut out, "showHarmonySubtitle", stores.typography, "showHarmonySubtitle");
    insert(&mut out, "harmonySubtitleBackground", stores.typography, "harmonySubtitleBackground");
    insert(&mut out, "lyricsFontStyle", stores.typography, "lyricsFontStyle");
    insert(&mut out, "lyricsFontScale", stores.typography, "lyricsFontScale");
    insert(&mut out, "lyricsFontWeight", stores.typography, "lyricsFontWeight");
    insert(&mut out, "lyricsFontFallbackFamilies", stores.typography, "lyricsFontFallbackFamilies");
    insert(&mut out, "subtitleFontInheritsLyrics", stores.typography, "subtitleFontInheritsLyrics");
    insert(&mut out, "subtitleFontScale", stores.typography, "subtitleFontScale");
    insert(&mut out, "subtitleFontStyle", stores.typography, "subtitleFontStyle");
    insert(&mut out, "subtitleFontWeight", stores.typography, "subtitleFontWeight");
    insert(&mut out, "subtitleFontFamily", stores.typography, "subtitleFontFamily");
    insert(&mut out, "subtitleFontFallbackFamilies", stores.typography, "subtitleFontFallbackFamilies");

    let custom_family = stores
        .typography
        .get("lyricsCustomFont")
        .filter(|font| font.get("source").and_then(Value::as_str) == Some("system"))
        .and_then(|font| font.get("family"))
        .cloned()
        .unwrap_or(Value::Null);
    out.insert("lyricsCustomFontFamily".to_owned(), custom_family);
    out.insert("visualizerTunings".to_owned(), folia_appearance::collect_visualizer_tunings(stores.visualizer));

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
    ] {
        insert(&mut out, key, stores.visualizer, key);
    }
    if let Some(smart_beat) = stores.visualizer.get("smartBeat") {
        out.insert("smartBeat".to_owned(), stored_smart_beat(smart_beat));
    }
    for key in ["temperaTuning", "lumiereTuning", "urlBackgroundList", "urlBackgroundSelectedId"] {
        insert(&mut out, key, stores.visualizer, key);
    }

    insert(&mut out, "stageTrackPillMode", stores.stage, "stageTrackPillMode");
    insert(&mut out, "stageTrackPillTimeoutSec", stores.stage, "stageTrackPillTimeoutSec");
    insert(&mut out, "stageTrackPillOnHome", stores.stage, "stageTrackPillOnHome");
    insert(&mut out, "stageTrackPillPosition", stores.stage, "stageTrackPillPosition");
    insert(&mut out, "stageTrackPillInObs", stores.stage, "stageTrackPillInObs");
    insert(&mut out, "libraryWallStackEdges", stores.library_wall, "collectionStackEdges");
    insert(&mut out, "libraryWallSeamClear", stores.library_wall, "seamClear");
    insert(&mut out, "libraryWallSeamStyle", stores.library_wall, "seamStyle");
    insert(&mut out, "libraryWallBackdropLyrics", stores.library_wall, "backdropLyrics");
    insert(&mut out, "libraryWallBackdropBlur", stores.library_wall, "backdropBlur");
    insert(&mut out, "libraryWallSeamDirection", stores.library_wall, "seamDirection");
    insert(&mut out, "latticeBadgeCurrentOnly", stores.lattice, "latticeBadgeCurrentOnly");
    insert(&mut out, "playerHeaderBlur", stores.player_chrome, "playerHeaderBlur");
    insert(&mut out, "scratchpadHandleStyle", stores.scratchpad, "handleStyle");
    out.into()
}

/// `hasCustomObsFont` over the typography store fields it reads upstream.
pub fn has_custom_obs_font(typography: &Value) -> bool {
    truthy(typography.get("lyricsCustomFont"))
        || typography.get("lyricsFontFallbackFamilies").and_then(Value::as_array).is_some_and(|items| !items.is_empty())
        || truthy(typography.get("subtitleFontFamily"))
        || typography
            .get("subtitleFontFallbackFamilies")
            .and_then(Value::as_array)
            .is_some_and(|items| !items.is_empty())
}

/// `computeHasUploadedObsAsset` over the structural input object upstream documents.
pub fn compute_has_uploaded_obs_asset(inputs: &Value) -> bool {
    let tuning = |key| inputs.get(key).unwrap_or(&Value::Null);
    let uses_uploaded_background = tuning("monetBackgroundTuning").get("backgroundSource").and_then(Value::as_str)
        == Some("uploaded-global")
        || tuning("nomandBackgroundTuning").get("imageSource").and_then(Value::as_str) == Some("uploaded-global");
    let uses_custom_portrait = tuning("monetTuning").get("portraitSource").and_then(Value::as_str) == Some("custom");
    let uses_custom_emojis = tuning("cappellaTuning").get("emojiPackSource").and_then(Value::as_str) == Some("custom")
        && inputs.get("cappellaCustomEmojiImages").and_then(Value::as_array).is_some_and(|items| !items.is_empty());
    let uses_custom_avatars = tuning("cappellaTuning").get("avatarSource").and_then(Value::as_str) == Some("custom")
        && inputs.get("cappellaCustomAvatarImages").and_then(Value::as_array).is_some_and(|items| !items.is_empty());
    (uses_uploaded_background && truthy(inputs.get("monetBackgroundImage")))
        || (uses_custom_portrait && truthy(inputs.get("monetPortraitImage")))
        || uses_custom_emojis
        || uses_custom_avatars
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObsCopyHintType {
    Info,
    Success,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObsCopyHint {
    pub kind: ObsCopyHintType,
    pub key: &'static str,
}

/// `resolveObsCopyHintKey`: uploaded-asset warning precedes font warning, then plain success.
pub fn resolve_obs_copy_hint_key(has_uploaded_asset: bool, has_custom_font: bool) -> ObsCopyHint {
    if has_uploaded_asset {
        ObsCopyHint { kind: ObsCopyHintType::Info, key: "options.obsUrlUploadedAssetHint" }
    } else if has_custom_font {
        ObsCopyHint { kind: ObsCopyHintType::Info, key: "options.obsUrlCustomFontHint" }
    } else {
        ObsCopyHint { kind: ObsCopyHintType::Success, key: "status.copied" }
    }
}
