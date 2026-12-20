use folia_stage::{
    PlayerCapEvent, PlayerCapReduceOptions, build_lyric_lines, current_position, initial_player_cap_session,
    map_all_lyrics_to_lyric_data, map_song_info_to_track, map_status_to_playback_state, reduce_playercap_event,
    to_cover_src,
};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/playercap-session-fixture.json")).unwrap()
}


fn canonical_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => {
            if let Some(float) = number.as_f64() {
                if float.is_finite() && float.fract() == 0.0 && float.abs() <= 9_007_199_254_740_992.0 {
                    return Value::from(float as i64);
                }
            }
            value.clone()
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical_numbers).collect()),
        Value::Object(items) => Value::Object(items.iter().map(|(key, value)| (key.clone(), canonical_numbers(value))).collect()),
        _ => value.clone(),
    }
}

fn canonical(value: &Value) -> Value {
    canonical_numbers(value)
}

fn event(value: &Value) -> PlayerCapEvent {
    PlayerCapEvent {
        kind: value["type"].as_str().unwrap().to_owned(),
        player: value["player"].as_str().unwrap().to_owned(),
        data: value["data"].clone(),
    }
}

#[test]
fn playercap_mapping_matches_upstream_fixture() {
    let fixture = fixture();
    for row in fixture["cover"].as_array().unwrap() {
        assert_eq!(
            to_cover_src(row["input"][0].as_str().unwrap(), row["input"][1].as_str().unwrap()),
            row["output"].as_str().unwrap()
        );
    }
    for row in fixture["status"].as_array().unwrap() {
        assert_eq!(map_status_to_playback_state(row["input"].as_str().unwrap()), row["output"].as_str().unwrap());
    }
    for row in fixture["track"].as_array().unwrap() {
        assert_eq!(map_song_info_to_track(&row["input"]), row["output"]);
    }

    let inputs = &fixture["inputs"];
    let lines = &fixture["lines"];
    assert_eq!(serde_json::to_value(build_lyric_lines(&inputs["wesingLrc"], "play_time")).unwrap(), lines["wesingPlay"]);
    assert_eq!(serde_json::to_value(build_lyric_lines(&inputs["wesingLrc"], "timestamp")).unwrap(), lines["wesingTimestamp"]);
    assert_eq!(serde_json::to_value(build_lyric_lines(&inputs["cloudmusicYrc"], "play_time")).unwrap(), lines["cloudPlay"]);
    assert_eq!(serde_json::to_value(build_lyric_lines(&inputs["cloudmusicYrc"], "timestamp")).unwrap(), lines["cloudTimestamp"]);
    assert_eq!(serde_json::to_value(build_lyric_lines(&inputs["overlap"], "play_time")).unwrap(), lines["overlapPlay"]);

    let lyrics = &fixture["lyrics"];
    assert_eq!(map_all_lyrics_to_lyric_data(&inputs["wesingLrc"], "play_time"), lyrics["wesing"]);
    assert_eq!(map_all_lyrics_to_lyric_data(&inputs["cloudmusicYrc"], "timestamp"), lyrics["cloudTimestamp"]);
    assert_eq!(map_all_lyrics_to_lyric_data(&inputs["instrumental"], "play_time"), lyrics["instrumental"]);
}

#[test]
fn playercap_session_replay_matches_upstream_fixture() {
    let fixture = fixture();
    let sequence = fixture["inputs"]["sequence"].as_array().unwrap();
    let mut state = initial_player_cap_session();
    assert_eq!(canonical(&serde_json::to_value(&state).unwrap()), canonical(&fixture["initial"]));
    for (index, (input, expected)) in sequence.iter().zip(fixture["replay"].as_array().unwrap()).enumerate() {
        state = reduce_playercap_event(
            &state,
            &event(input),
            PlayerCapReduceOptions { time_basis: "play_time", now_ms: 1000.0 + index as f64 * 100.0, sticky: false },
        );
        assert_eq!(canonical(&serde_json::to_value(&state).unwrap()), canonical(expected), "replay step {index}");
    }
}

#[test]
fn playercap_sticky_replay_and_positions_match_upstream_fixture() {
    let fixture = fixture();
    let sticky_events = [
        &fixture["inputs"]["sequence"][0],
        &fixture["inputs"]["sequence"][1],
        &fixture["inputs"]["sequence"][2],
        &fixture["inputs"]["sequence"][3],
        &serde_json::json!({"type":"player_clear","player":"","data":{}}),
        &serde_json::json!({"type":"player_switch","player":"","data":{"from":"wesing","to":""}}),
        &serde_json::json!({"type":"lyric_idle","player":"wesing","data":{}}),
        &serde_json::json!({"type":"player_switch","player":"cloudmusicv3","data":{"from":"wesing","to":"cloudmusicv3"}}),
    ];
    let mut state = initial_player_cap_session();
    for (index, (input, expected)) in sticky_events.iter().zip(fixture["stickyReplay"].as_array().unwrap()).enumerate() {
        state = reduce_playercap_event(
            &state,
            &event(input),
            PlayerCapReduceOptions { time_basis: "play_time", now_ms: 1000.0 + index as f64 * 100.0, sticky: true },
        );
        assert_eq!(canonical(&serde_json::to_value(&state).unwrap()), canonical(expected), "sticky step {index}");
    }
    for row in fixture["positions"].as_array().unwrap() {
        let clock = serde_json::from_value(row["clock"].clone()).unwrap();
        assert_eq!(current_position(&clock, row["nowMs"].as_f64().unwrap()), row["output"].as_f64().unwrap());
    }
}
