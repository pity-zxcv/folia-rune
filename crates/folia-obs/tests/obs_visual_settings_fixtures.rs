use folia_obs::{
    ObsCopyHintType, VisualSettingsStores, build_visual_settings_config, compute_has_uploaded_obs_asset,
    has_custom_obs_font, resolve_obs_copy_hint_key,
};
use serde_json::{Map, Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/obs-visual-config-fixture.json")).unwrap()
}

fn pick(config: &Value, keys: &[&str]) -> Value {
    let mut out = Map::new();
    for key in keys {
        if let Some(value) = config.get(*key) {
            out.insert((*key).to_owned(), value.clone());
        }
    }
    out.into()
}

fn visualizer_store(config: &Value) -> Value {
    let mut store = pick(
        config,
        &[
            "visualizerMode",
            "randomVisualizerModePerSong",
            "randomVisualizerModes",
            "visualizerBackgroundMode",
            "backgroundOpacity",
            "disableVisualizerGeometricBackground",
            "disableVisualizerVignette",
            "visualizerOpacity",
            "lyricRenderQuality",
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
            "smartBeat",
            "temperaTuning",
            "lumiereTuning",
            "hanabiTuning",
            "machiTuning",
            "metaphorTuning",
            "nebbiaTuning",
            "tuneTuning",
            "urlBackgroundList",
            "urlBackgroundSelectedId",
        ],
    );
    if let Some(bundle) = config.get("visualizerTunings").and_then(Value::as_object) {
        for (mode, tuning) in bundle {
            store.as_object_mut().unwrap().insert(format!("{mode}Tuning"), tuning.clone());
        }
    }
    store
}

fn typography_store(config: &Value) -> Value {
    let mut typography = pick(
        config,
        &[
            "hidePlayerTranslationSubtitle",
            "showSubtitleTranslation",
            "subtitleContentMode",
            "subtitleOverlayLayout",
            "subtitleOverlayBackground",
            "subtitleUpcomingLyricsBlur",
            "subtitleOverlayOpacity",
            "showHarmonySubtitle",
            "harmonySubtitleBackground",
            "lyricsFontStyle",
            "lyricsFontScale",
            "lyricsFontWeight",
            "lyricsFontFallbackFamilies",
            "subtitleFontInheritsLyrics",
            "subtitleFontScale",
            "subtitleFontStyle",
            "subtitleFontWeight",
            "subtitleFontFamily",
            "subtitleFontFallbackFamilies",
        ],
    );
    typography.as_object_mut().unwrap().insert(
        "lyricsCustomFont".to_owned(),
        json!({"source":"system","family":config["lyricsCustomFontFamily"].as_str().unwrap()}),
    );
    typography
}

#[test]
fn visual_settings_config_matches_upstream_exact_wire_order() {
    let fixture = fixture();
    let config = &fixture["config"];
    let theme = pick(config, &["followSystemTheme", "useCoverColorBg", "staticMode"]);
    let visualizer = visualizer_store(config);
    let typography = typography_store(config);
    let stage = pick(
        config,
        &[
            "stageTrackPillMode",
            "stageTrackPillTimeoutSec",
            "stageTrackPillOnHome",
            "stageTrackPillPosition",
            "stageTrackPillInObs",
        ],
    );
    let wall = json!({
        "collectionStackEdges": config["libraryWallStackEdges"],
        "seamClear": config["libraryWallSeamClear"],
        "seamStyle": config["libraryWallSeamStyle"],
        "backdropLyrics": config["libraryWallBackdropLyrics"],
        "backdropBlur": config["libraryWallBackdropBlur"],
        "seamDirection": config["libraryWallSeamDirection"],
    });
    let lattice = json!({"latticeBadgeCurrentOnly": config["latticeBadgeCurrentOnly"]});
    let chrome = json!({"playerHeaderBlur": config["playerHeaderBlur"]});
    let scratchpad = json!({"handleStyle": config["scratchpadHandleStyle"]});
    let built = build_visual_settings_config(&VisualSettingsStores {
        stage: &stage,
        theme: &theme,
        typography: &typography,
        visualizer: &visualizer,
        library_wall: &wall,
        lattice: &lattice,
        player_chrome: &chrome,
        scratchpad: &scratchpad,
        theme_auto_switch_enabled: true,
        theme_auto_generate_enabled: true,
        theme_generation_source: "ai",
    });
    assert_eq!(serde_json::to_string(&built).unwrap(), serde_json::to_string(config).unwrap());
}

#[test]
fn predicates_and_hints_match_upstream_fixture() {
    let fixture = fixture();
    assert!(!fixture["autoGenerateWithoutSwitch"].as_bool().unwrap());

    let uploaded_typography = json!({"lyricsCustomFont":{"source":"uploaded","family":"Uploaded Font"}});
    assert!(has_custom_obs_font(&uploaded_typography));
    assert_eq!(fixture["hasCustomFontUploaded"], true);
    let plain_typography = json!({
        "lyricsCustomFont":null,
        "lyricsFontFallbackFamilies":[],
        "subtitleFontFamily":null,
        "subtitleFontFallbackFamilies":[]
    });
    assert!(!has_custom_obs_font(&plain_typography));
    assert_eq!(fixture["hasCustomFontPlain"], false);

    let base = json!({
        "monetBackgroundTuning":{"backgroundSource":"cover"},
        "nomandBackgroundTuning":{"imageSource":"cover"},
        "monetTuning":{"portraitSource":"none"},
        "monetBackgroundImage":null,
        "monetPortraitImage":null,
        "cappellaTuning":{"emojiPackSource":"builtin","avatarSource":"builtin"},
        "cappellaCustomEmojiImages":[],
        "cappellaCustomAvatarImages":[]
    });
    assert_eq!(compute_has_uploaded_obs_asset(&base), fixture["assetNone"].as_bool().unwrap());
    let mut no_image = base.as_object().unwrap().clone();
    no_image.insert("monetBackgroundTuning".to_owned(), json!({"backgroundSource":"uploaded-global"}));
    let no_image = Value::Object(no_image);
    assert_eq!(compute_has_uploaded_obs_asset(&no_image), fixture["assetBackgroundWithoutImage"].as_bool().unwrap());
    let mut with_image = no_image.as_object().unwrap().clone();
    with_image.insert("monetBackgroundImage".to_owned(), json!({"blob":true}));
    let with_image = Value::Object(with_image);
    assert_eq!(compute_has_uploaded_obs_asset(&with_image), fixture["assetBackgroundWithImage"].as_bool().unwrap());

    let asset_hint = resolve_obs_copy_hint_key(true, true);
    assert_eq!(asset_hint.kind, ObsCopyHintType::Info);
    assert_eq!(asset_hint.key, fixture["copyHintWithAsset"]["key"].as_str().unwrap());
    let font_hint = resolve_obs_copy_hint_key(false, true);
    assert_eq!(font_hint.kind, ObsCopyHintType::Info);
    assert_eq!(font_hint.key, fixture["copyHintWithFont"]["key"].as_str().unwrap());
    let plain_hint = resolve_obs_copy_hint_key(false, false);
    assert_eq!(plain_hint.kind, ObsCopyHintType::Success);
    assert_eq!(plain_hint.key, fixture["copyHintPlain"]["key"].as_str().unwrap());
}
