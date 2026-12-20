use folia_core::{
    MediaPositionState, MediaSessionSink, MediaSessionTrackMetadata, create_media_session_position_state,
    get_supported_media_session_artwork_url, is_media_session_source_ready, publish_media_session_track,
};
use serde_json::{Value, json};

fn normalized(value: &Value) -> Value {
    match value {
        Value::Number(number) => Value::Number(serde_json::Number::from_f64(number.as_f64().unwrap()).unwrap()),
        Value::Array(items) => Value::Array(items.iter().map(normalized).collect()),
        Value::Object(object) => {
            Value::Object(object.iter().map(|(key, value)| (key.clone(), normalized(value))).collect())
        }
        _ => value.clone(),
    }
}

fn finite_or_nan(value: &Value) -> f64 {
    value.as_f64().unwrap_or(f64::NAN)
}

#[derive(Default)]
struct Sink {
    events: Vec<Value>,
    metadata: Value,
}

impl MediaSessionSink for Sink {
    fn set_position_state(&mut self, state: MediaPositionState) {
        self.events.push(json!(["position", state]));
    }
    fn set_metadata(&mut self, metadata: Value) {
        self.events.push(json!(["metadata", metadata]));
        self.metadata = metadata;
    }
}

#[test]
fn media_session_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/media-session-fixture.json")).unwrap();
    for row in fixture["artworkCases"].as_array().unwrap() {
        assert_eq!(
            get_supported_media_session_artwork_url(row["source"].as_str().unwrap(), row["base"].as_str()),
            row["result"].as_str().unwrap(),
            "artwork {row}"
        );
    }
    for row in fixture["readyCases"].as_array().unwrap() {
        assert_eq!(
            is_media_session_source_ready(
                row["audio"]["currentSrc"].as_str().unwrap(),
                row["audio"]["readyState"].as_u64().unwrap() as u32,
                finite_or_nan(&row["audio"]["duration"]),
                row["expected"].as_str().unwrap(),
                row["base"].as_str(),
            ),
            row["result"].as_bool().unwrap(),
            "ready {row}"
        );
    }
    for row in fixture["positionCases"].as_array().unwrap() {
        let actual = create_media_session_position_state(
            finite_or_nan(&row["audio"]["currentTime"]),
            finite_or_nan(&row["audio"]["duration"]),
            finite_or_nan(&row["audio"]["playbackRate"]),
        );
        assert_eq!(normalized(&serde_json::to_value(actual).unwrap()), normalized(&row["result"]), "position {row}");
    }
    for row in fixture["publishCases"].as_array().unwrap() {
        let mut sink = Sink::default();
        let valid = row["valid"].as_bool().unwrap();
        let (time, duration, rate) = if valid { (5.0, 10.0, 1.25) } else { (5.0, 0.0, 1.0) };
        let track = MediaSessionTrackMetadata {
            title: "T".into(),
            artist: "A".into(),
            album: "B".into(),
            artwork_url: "cover.png".into(),
        };
        let result = publish_media_session_track(&mut sink, time, duration, rate, &track, |init| serde_json::to_value(init).unwrap());
        assert_eq!(result, row["result"].as_bool().unwrap());
        assert_eq!(normalized(&json!(sink.events)), normalized(&row["events"]));
        assert_eq!(normalized(&sink.metadata), normalized(&row["metadata"]));
    }
}
