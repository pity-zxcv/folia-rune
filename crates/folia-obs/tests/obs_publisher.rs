use folia_obs::{
    ObsBrowserSourceAudioBands, ObsBrowserSourceConfigParts, ObsBrowserSourcePublisher, ObsServerConfig,
    ObsServerHandle, build_obs_browser_source_audio, build_obs_browser_source_config, should_publish_obs_clock_jump,
};
use serde_json::{Value, json};

fn parts() -> ObsBrowserSourceConfigParts {
    ObsBrowserSourceConfigParts {
        active_playback_context: json!("main"),
        stage_source: json!(null),
        current_song: Some(json!({"id":1,"name":"Song","ignored":"omitted"})),
        song_artist: Some("Artist".to_owned()),
        song_album: Some("Album".to_owned()),
        cover_url: Some("data:cover".to_owned()),
        lyrics: Some(json!({"lines":[]})),
        theme: json!({"primaryColor":"#fff"}),
        subtitle_theme: Some(json!({"primaryColor":"#000"})),
        is_daylight: false,
        visualizer_mode: json!("monet"),
        visualizer_tunings: Some(json!({"monet":{"density":2}})),
        background: json!({
            "mode":"monet",
            "transparent":false,
            "customImage":{"url":"stale"},
            "common":{"opacity":0.4,"useCoverColorBg":true,"disableGeometricBackground":false,"disableVignette":true},
            "monet":{"tuning":{"density":2}},
            "url":{"items":[{"id":"u","url":"https://x"}],"selectedId":"u"}
        }),
        resolved_monet_background_image: None,
        lyrics_font_scale: json!(1.1),
        subtitle_font_scale: json!(0.9),
        visualizer_opacity: json!(0.8),
        subtitle_overlay_opacity: json!(0.7),
        subtitle_overlay_background: json!(true),
        subtitle_upcoming_lyrics_blur: json!(false),
        show_harmony_subtitle: json!(true),
        harmony_subtitle_background: json!(false),
        static_mode: true,
        hide_translation_subtitle: false,
        show_subtitle_translation: json!(true),
        subtitle_content_mode: json!("both"),
        subtitle_overlay_layout: json!("bottom"),
        seed: json!("seed"),
        cappella_custom_emoji_images: vec![json!({"id":"e","url":"data:e"})],
        cappella_custom_avatar_images: vec![json!({"id":"a","url":"data:a"})],
        monet_portrait_image: None,
        tempera_layer_image_assets: vec![json!({"id":"t","url":"data:t"})],
        now_playing_card: json!({"mode":"pill"}),
        language: "xx".to_owned(),
        updated_at_ms: 1234.0,
    }
}

#[test]
fn config_construction_preserves_upstream_shape_truthiness_and_key_order() {
    let config = build_obs_browser_source_config(&parts());
    let keys: Vec<&str> = config.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "activePlaybackContext",
            "stageSource",
            "hasTrack",
            "song",
            "songArtist",
            "songAlbum",
            "coverUrl",
            "lyrics",
            "theme",
            "subtitleTheme",
            "isDaylight",
            "visualizerMode",
            "visualizerTunings",
            "background",
            "visualizerBackgroundMode",
            "backgroundOpacity",
            "transparentBackground",
            "useCoverColorBg",
            "disableGeometricBackground",
            "disableVignette",
            "monetBackgroundTuning",
            "monetBackgroundImage",
            "urlBackgroundList",
            "urlBackgroundSelectedId",
            "lyricsFontScale",
            "subtitleFontScale",
            "visualizerOpacity",
            "subtitleOverlayOpacity",
            "subtitleOverlayBackground",
            "subtitleUpcomingLyricsBlur",
            "showHarmonySubtitle",
            "harmonySubtitleBackground",
            "staticMode",
            "hideTranslationSubtitle",
            "showSubtitleTranslation",
            "subtitleContentMode",
            "subtitleOverlayLayout",
            "seed",
            "cappellaCustomEmojiImages",
            "cappellaCustomAvatarImages",
            "monetPortraitImage",
            "temperaLayerImageAssets",
            "nowPlayingCard",
            "language",
            "updatedAt",
        ]
    );
    assert_eq!(config["song"], json!({"id":1,"name":"Song"}));
    assert!(config["song"].get("ignored").is_none());
    assert_eq!(config["hasTrack"], true);
    assert_eq!(config["background"]["customImage"], Value::Null);
    assert_eq!(config["monetBackgroundImage"], Value::Null);
    assert_eq!(config["monetPortraitImage"], Value::Null);
    assert_eq!(config["updatedAt"], 1234);

    let mut empty_lyrics = parts();
    empty_lyrics.current_song = None;
    empty_lyrics.lyrics = Some(json!([]));
    assert_eq!(build_obs_browser_source_config(&empty_lyrics)["hasTrack"], true);
    empty_lyrics.lyrics = Some(Value::Null);
    assert_eq!(build_obs_browser_source_config(&empty_lyrics)["hasTrack"], false);

    let mut undefined_optional = parts();
    undefined_optional.subtitle_theme = None;
    undefined_optional.visualizer_tunings = None;
    let config = build_obs_browser_source_config(&undefined_optional);
    assert!(!config.as_object().unwrap().contains_key("subtitleTheme"));
    assert!(!config.as_object().unwrap().contains_key("visualizerTunings"));
}

#[test]
fn audio_payload_and_seek_jump_predicate_match_upstream_contract() {
    let audio = build_obs_browser_source_audio(
        0.5,
        &ObsBrowserSourceAudioBands { bass: 0.1, low_mid: 0.2, mid: 0.3, vocal: 0.4, treble: 0.5 },
        Some(&[0, 10, 20, 30]),
        2000.0,
    );
    assert_eq!(
        serde_json::to_string(&audio).unwrap(),
        "{\"audioPower\":0.5,\"bands\":{\"bass\":0.1,\"lowMid\":0.2,\"mid\":0.3,\"vocal\":0.4,\"treble\":0.5},\"spectrum\":[0,10,20,30],\"sentAtMs\":2000}"
    );

    let last_clock = json!({
        "currentTime":10,
        "duration":60,
        "playerState":"PLAYING",
        "sentAtMs":1000,
        "playbackRate":1,
        "lyricOffsetMs":250
    });
    assert!(!should_publish_obs_clock_jump(None, 20.0, 2000.0, 1000));
    assert!(!should_publish_obs_clock_jump(Some(&last_clock), 20.0, 1040.0, 1000));
    assert!(should_publish_obs_clock_jump(Some(&last_clock), 20.0, 1080.0, 1000));
    assert!(!should_publish_obs_clock_jump(Some(&last_clock), 11.2, 2000.0, 1000));
    assert!(should_publish_obs_clock_jump(Some(&last_clock), 11.4, 2000.0, 1000));
}

#[test]
fn direct_publisher_deduplicates_and_republishes_after_disable() {
    let root = std::env::temp_dir().join(format!("folia-obs-publisher-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("index.html"), "obs").unwrap();
    let server = ObsServerHandle::start(ObsServerConfig {
        enabled: true,
        port: 0,
        token: Some("tok".to_owned()),
        static_root: root.clone(),
    })
    .unwrap();
    let mut publisher = ObsBrowserSourcePublisher::new(&server);
    let config = json!({"alpha":1,"updatedAt":1});
    assert!(publisher.publish_config_if_changed(true, config.clone()));
    assert!(!publisher.publish_config_if_changed(true, json!({"alpha":1,"updatedAt":2})));
    assert!(publisher.publish_config_if_changed(true, json!({"alpha":2,"updatedAt":3})));
    assert!(!publisher.publish_config_if_changed(false, config.clone()));
    assert!(publisher.publish_config_if_changed(true, config));
    drop(server);
    let _ = std::fs::remove_dir_all(root);
}
