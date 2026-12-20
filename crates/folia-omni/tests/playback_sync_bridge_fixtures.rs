use folia_omni::{
    OnlineMusicProviderRegistry, PlaybackSyncBridgeInput, RemoteControlSnapshotOptions,
    build_discord_presence_snapshot_from_playback_sync_bridge, build_playback_sync_bridge_model,
    build_remote_control_snapshot_from_playback_sync_bridge, build_stage_player_snapshot_from_playback_sync_bridge,
    build_taskbar_controls_from_playback_sync_bridge, playback_sync_bridge_model_value,
};
use serde_json::{Value, json};

fn normalize(value: &Value) -> Value {
    match value {
        Value::Array(values) => Value::Array(values.iter().map(normalize).collect()),
        Value::Object(object) => {
            Value::Object(object.iter().map(|(key, value)| (key.clone(), normalize(value))).collect())
        }
        Value::Number(number) => number
            .as_f64()
            .filter(|number| number.fract() == 0.0 && *number >= 0.0 && *number <= u64::MAX as f64)
            .map(|number| json!(number as u64))
            .unwrap_or_else(|| value.clone()),
        _ => value.clone(),
    }
}

fn songs() -> (Value, Value) {
    (
        json!({"id":42,"name":"Online Song","sourceType":"online","providerId":"netease","artists":[{"name":"A1"},{"name":"A2"}],"album":{"name":"Album","coverUrl":"cover"},"durationMs":123000}),
        json!({"id":43,"name":"Next Song","sourceType":"online","providerId":"netease","artists":[{"name":"N1"}],"album":{"name":"Next Album","coverUrl":"next-cover"},"durationMs":1000}),
    )
}

fn input<'a>(current: &'a Value, queue: &'a [Value], stage_active: bool) -> PlaybackSyncBridgeInput<'a> {
    PlaybackSyncBridgeInput {
        active_playback_context: "main",
        current_song: Some(current),
        play_queue: queue,
        current_time_sec: f64::NAN,
        stage_position_sec: None,
        duration_sec: -1.0,
        stage_duration_sec: None,
        player_state: "PLAYING",
        cover_url: Some(""),
        cached_cover_url: Some("cached"),
        effective_loop_mode: "all",
        is_fm_mode: false,
        is_stage_active: stage_active,
        controls_disabled: false,
        transparent_mode_enabled: true,
        main_window_click_through_enabled: false,
        main_window_always_on_top: false,
        main_window_border_visible: true,
        player_chrome_hidden: false,
        export_state: json!({"phase":"idle"}),
        is_daylight: true,
        is_liked: false,
        main_window_width: 1000.0,
        main_window_height: 700.0,
        lyric_offset_ms: Some(20.0),
        sampled_at: 123456.0,
    }
}

#[test]
fn playback_sync_bridge_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/playback-sync-fixture.json")).unwrap();
    let registry = OnlineMusicProviderRegistry::default();
    let (online, next) = songs();
    let queue = vec![online.clone(), next];
    let model = build_playback_sync_bridge_model(&registry, input(&online, &queue, false));
    assert_eq!(normalize(&playback_sync_bridge_model_value(&model)), normalize(&fixture["model"]));

    let lyrics = json!({"lines":[{"time":0,"text":"la"}]});
    let transition = json!({"kind":"next"});
    let remote = build_remote_control_snapshot_from_playback_sync_bridge(
        &registry,
        &model,
        RemoteControlSnapshotOptions {
            lyrics: Some(&lyrics),
            include_lyrics: true,
            player_chrome_visibility_mode: "auto",
            subtitle_content_mode: "translated",
            track_transition: Some(&transition),
        },
    );
    assert_eq!(normalize(&remote), normalize(&fixture["remote"]));
    let no_lyrics_remote = build_remote_control_snapshot_from_playback_sync_bridge(
        &registry,
        &model,
        RemoteControlSnapshotOptions {
            lyrics: None,
            include_lyrics: false,
            player_chrome_visibility_mode: "shown",
            subtitle_content_mode: "original",
            track_transition: None,
        },
    );
    assert_eq!(normalize(&no_lyrics_remote), normalize(&fixture["noLyricsRemote"]));
    assert_eq!(
        normalize(&build_stage_player_snapshot_from_playback_sync_bridge(&registry, &model)),
        normalize(&fixture["stage"])
    );
    assert_eq!(
        normalize(&build_discord_presence_snapshot_from_playback_sync_bridge(&model)),
        normalize(&fixture["discord"])
    );
    assert_eq!(normalize(&build_taskbar_controls_from_playback_sync_bridge(&model)), normalize(&fixture["taskbar"]));
    let stage_model = build_playback_sync_bridge_model(&registry, input(&online, &queue, true));
    assert_eq!(normalize(&playback_sync_bridge_model_value(&stage_model)), normalize(&fixture["stageModel"]));
}
