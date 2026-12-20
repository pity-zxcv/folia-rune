use folia_stage::{
    build_now_playing_content_load_key, clamp_now_playing_time_sec, parse_now_playing_progress_response_ms,
    resolve_now_playing_anchor_time, should_apply_now_playing_progress_correction,
};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/now-playing-clock-fixture.json")).unwrap()
}

#[test]
fn now_playing_clock_helpers_match_upstream_fixture() {
    let fixture = fixture();
    for (index, row) in fixture["clamp"].as_array().unwrap().iter().enumerate() {
        // NaN/Infinity cannot round-trip through JSON; rows 4 and 5 both serialize as null input.
        if index == 4 || index == 5 {
            continue;
        }
        let input = row["input"].as_array().unwrap();
        assert_eq!(
            clamp_now_playing_time_sec(input[0].as_f64().unwrap(), input[1].as_f64().unwrap()),
            row["output"].as_f64().unwrap(),
            "clamp row {index}"
        );
    }
    assert!(clamp_now_playing_time_sec(f64::NAN, 10.0).is_nan());
    assert_eq!(clamp_now_playing_time_sec(f64::INFINITY, 10.0), 10.0);

    for (index, row) in fixture["anchors"].as_array().unwrap().iter().enumerate() {
        let input = &row["input"];
        assert_eq!(
            resolve_now_playing_anchor_time(
                input["progressMs"].as_f64().unwrap(),
                input["rttMs"].as_f64().unwrap(),
                input["paused"].as_bool().unwrap(),
                input["durationSec"].as_f64().unwrap(),
            ),
            row["output"].as_f64().unwrap(),
            "anchor row {index}"
        );
    }

    let rows = fixture["progress"].as_array().unwrap();
    for index in [0_usize, 1, 2, 3, 6] {
        let row = &rows[index];
        let expected = row["output"].as_u64();
        assert_eq!(parse_now_playing_progress_response_ms(&row["input"]), expected, "progress row {index}");
    }
    assert_eq!(parse_now_playing_progress_response_ms(&Value::Null), Some(0));
    assert_eq!(parse_now_playing_progress_response_ms(&serde_json::json!("bad")), None);
    assert_eq!(parse_now_playing_progress_response_ms(&serde_json::json!({"undefined":true})), None);

    for (index, row) in fixture["corrections"].as_array().unwrap().iter().enumerate() {
        let input = row["input"].as_array().unwrap();
        assert_eq!(
            should_apply_now_playing_progress_correction(input[0].as_f64().unwrap(), input[1].as_f64().unwrap()),
            row["output"].as_bool().unwrap(),
            "correction row {index}"
        );
    }
}

#[test]
fn now_playing_content_key_matches_upstream_fixture() {
    let fixture = fixture();
    for (index, row) in fixture["keys"].as_array().unwrap().iter().enumerate() {
        let input = row["input"].as_array().unwrap();
        let track = if input[0].is_null() {
            None
        } else {
            Some(serde_json::from_value::<folia_stage::NowPlayingTrackSnapshot>(input[0].clone()).unwrap())
        };
        let lyric = if input[1].is_null() {
            None
        } else {
            Some(serde_json::from_value::<folia_stage::NowPlayingLyricPayload>(input[1].clone()).unwrap())
        };
        let expected = row["output"].as_str().map(str::to_owned);
        assert_eq!(build_now_playing_content_load_key(track.as_ref(), lyric.as_ref()), expected, "key row {index}");
    }
}
