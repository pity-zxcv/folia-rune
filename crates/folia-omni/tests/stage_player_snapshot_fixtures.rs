use folia_omni::{
    OnlineMusicProviderRegistry, StagePlayerPositionInput, StagePlayerSnapshotInput, build_stage_player_queue_item_id,
    build_stage_player_snapshot, resolve_stage_player_position_sec, resolve_stage_player_queue_item_index,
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

fn songs() -> (Value, Value, Value) {
    (
        json!({"id":42,"name":"Online Song","sourceType":"online","providerId":"netease","artists":[{"name":"A1"},{"name":""},{"name":"A2"}],"album":{"id":8,"name":"Album","coverUrl":"cover"},"durationMs":123456.7}),
        json!({"id":"l1","name":"Local","isLocal":true,"localRef":{"songId":"ls1"},"artists":[],"album":{"name":""},"durationMs":5000}),
        json!({"id":"st1","name":"Stage","isStage":true,"artists":[{"name":"Singer"}],"durationMs":7000}),
    )
}

#[test]
fn stage_player_snapshot_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/stage-snapshot-fixture.json")).unwrap();
    let registry = OnlineMusicProviderRegistry::default();
    let (online, local, stage) = songs();
    let positions = [
        StagePlayerPositionInput {
            active_playback_context: "main",
            is_external_playback_source_active: false,
            audio_current_time_sec: Some(12.3),
            motion_current_time_sec: 9.9,
            synthetic_stage_lyrics_time_sec: None,
        },
        StagePlayerPositionInput {
            active_playback_context: "main",
            is_external_playback_source_active: false,
            audio_current_time_sec: Some(-2.0),
            motion_current_time_sec: 9.9,
            synthetic_stage_lyrics_time_sec: None,
        },
        StagePlayerPositionInput {
            active_playback_context: "main",
            is_external_playback_source_active: false,
            audio_current_time_sec: None,
            motion_current_time_sec: 9.9,
            synthetic_stage_lyrics_time_sec: None,
        },
        StagePlayerPositionInput {
            active_playback_context: "stage",
            is_external_playback_source_active: false,
            audio_current_time_sec: None,
            motion_current_time_sec: 8.1,
            synthetic_stage_lyrics_time_sec: Some(5.4),
        },
        StagePlayerPositionInput {
            active_playback_context: "stage",
            is_external_playback_source_active: true,
            audio_current_time_sec: None,
            motion_current_time_sec: 8.1,
            synthetic_stage_lyrics_time_sec: Some(5.4),
        },
        StagePlayerPositionInput {
            active_playback_context: "stage",
            is_external_playback_source_active: false,
            audio_current_time_sec: None,
            motion_current_time_sec: -1.0,
            synthetic_stage_lyrics_time_sec: Some(f64::NAN),
        },
        StagePlayerPositionInput {
            active_playback_context: "stage",
            is_external_playback_source_active: false,
            audio_current_time_sec: None,
            motion_current_time_sec: f64::NAN,
            synthetic_stage_lyrics_time_sec: None,
        },
    ]
    .into_iter()
    .map(resolve_stage_player_position_sec)
    .collect::<Vec<_>>();
    assert_eq!(normalize(&json!(positions)), normalize(&fixture["positions"]));

    let queue = vec![online.clone(), local.clone(), stage.clone()];
    let args = StagePlayerSnapshotInput {
        active_playback_context: "main",
        is_external_playback_source_active: false,
        current_song: Some(&online),
        play_queue: &queue,
        player_state: "PLAYING",
        position_ms: 1234.9,
        duration_ms: 0.0,
        can_go_previous: true,
        can_go_next: true,
        cover_url: Some("fallback-cover"),
        now_ms: 123456.0,
    };
    let snapshot = build_stage_player_snapshot(&registry, args);
    assert_eq!(normalize(&snapshot), normalize(&fixture["snapshot"]));
    let external = build_stage_player_snapshot(
        &registry,
        StagePlayerSnapshotInput {
            active_playback_context: "main",
            is_external_playback_source_active: true,
            current_song: None,
            play_queue: &queue,
            player_state: "PLAYING",
            position_ms: 1234.9,
            duration_ms: 0.0,
            can_go_previous: true,
            can_go_next: true,
            cover_url: Some("fallback-cover"),
            now_ms: 123456.0,
        },
    );
    assert_eq!(normalize(&external), normalize(&fixture["externalSnapshot"]));

    let ids = [&online, &local, &stage]
        .into_iter()
        .enumerate()
        .map(|(index, song)| build_stage_player_queue_item_id(&registry, song, index))
        .collect::<Vec<_>>();
    assert_eq!(json!(ids), fixture["ids"]);
    let resolution_inputs = [
        None,
        Some(""),
        Some(ids[0].as_str()),
        Some(ids[1].as_str()),
        Some(ids[2].as_str()),
        Some("local:l1:2"),
        Some("wrong:l1:1"),
        Some("bad"),
        Some("a:b:0"),
        Some(":b:0"),
        Some("a::0"),
    ];
    let resolutions = resolution_inputs
        .into_iter()
        .map(|id| resolve_stage_player_queue_item_index(&registry, &queue, id))
        .collect::<Vec<_>>();
    assert_eq!(json!(resolutions), fixture["queueResolutions"]);
}
