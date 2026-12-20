use folia_omni::{ExternalClock, ExternalClockSync, HifiClock, HifiClockSync};
use serde_json::{Value, json};

fn canonical_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => number.as_f64().map_or_else(|| value.clone(), |number| json!(number)),
        Value::Array(items) => items.iter().map(canonical_numbers).collect(),
        Value::Object(object) => object.iter().map(|(key, value)| (key.clone(), canonical_numbers(value))).collect(),
        _ => value.clone(),
    }
}

#[test]
fn hifi_and_external_clocks_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/clock-fixture.json")).unwrap();
    let mut hifi = HifiClock::new();
    let mut hifi_trace = Vec::new();
    macro_rules! hsnap {
        ($label:literal, $now:expr) => {{
            hifi_trace.push(json!({"label": $label, "read": hifi.read($now), "state": hifi.state().to_json()}));
        }};
    }
    hsnap!("initial", 0.0);
    hifi.sync(HifiClockSync {
        position_sec: 10.0,
        paused: false,
        duration_sec: Some(Some(30.0)),
        now_ms: 1000.0,
        hold_backward: false,
    });
    hsnap!("playStart", 1000.0);
    hsnap!("halfSecond", 1500.0);
    hsnap!("oneSecondCap", 2100.0);
    hsnap!("earlierNow", 500.0);
    hifi.sync(HifiClockSync {
        position_sec: 8.0,
        paused: false,
        duration_sec: None,
        now_ms: 2100.0,
        hold_backward: true,
    });
    hsnap!("heldBackward", 2100.0);
    hsnap!("heldBackwardLater", 2600.0);
    hifi.sync(HifiClockSync {
        position_sec: 1.0,
        paused: false,
        duration_sec: None,
        now_ms: 2600.0,
        hold_backward: true,
    });
    hsnap!("realBackwardJump", 2600.0);
    hifi.sync(HifiClockSync {
        position_sec: 2.0,
        paused: true,
        duration_sec: Some(None),
        now_ms: 3000.0,
        hold_backward: false,
    });
    hsnap!("pausedNoDuration", 4000.0);
    hifi.set_duration(Some(5.0));
    hsnap!("durationSet", 5000.0);
    hifi.set_duration(Some(0.0));
    hsnap!("durationZeroUnknown", 5000.0);
    hifi.sync(HifiClockSync {
        position_sec: f64::NAN,
        paused: false,
        duration_sec: Some(Some(-2.0)),
        now_ms: 5000.0,
        hold_backward: false,
    });
    hsnap!("invalidSync", 5500.0);
    hifi.sync(HifiClockSync {
        position_sec: -4.0,
        paused: false,
        duration_sec: Some(Some(6.0)),
        now_ms: 6000.0,
        hold_backward: false,
    });
    hsnap!("negativePosition", 6000.0);
    hifi.sync(HifiClockSync {
        position_sec: 100.0,
        paused: false,
        duration_sec: Some(Some(6.0)),
        now_ms: 7000.0,
        hold_backward: false,
    });
    hsnap!("overDuration", 7000.0);
    assert_eq!(canonical_numbers(&json!(hifi_trace)), canonical_numbers(&fixture["hifiTrace"]));

    let mut external = ExternalClock::new();
    let mut external_trace = Vec::new();
    macro_rules! esnap {
        ($label:literal, $now:expr) => {{
            external_trace.push(json!({"label": $label, "read": external.read($now)}));
        }};
    }
    let sync = |position_sec, sample_position_sec, paused, duration_sec, now_ms, hold_backward| ExternalClockSync {
        position_sec,
        sample_position_sec,
        paused,
        duration_sec,
        now_ms,
        hold_backward,
    };
    esnap!("initial", 0.0);
    external.sync(sync(10.0, None, false, Some(Some(30.0)), 1000.0, false));
    esnap!("playingStart", 1000.0);
    esnap!("playingLater", 1500.0);
    external.sync(sync(10.1, Some(10.1), false, Some(Some(30.0)), 1500.0, true));
    esnap!("lateSampleHeld", 1500.0);
    esnap!("lateSampleLater", 2000.0);
    external.sync(sync(10.1, Some(10.1), false, Some(Some(30.0)), 2000.0, true));
    esnap!("repeatedSampleIgnored", 2000.0);
    external.sync(sync(10.2, Some(10.2), false, Some(Some(30.0)), 2000.0, true));
    esnap!("newSample", 2000.0);
    external.set_duration(Some(10.5));
    esnap!("durationClampsFloor", 2500.0);
    external.set_duration(None);
    external.sync(sync(2.0, None, false, Some(Some(30.0)), 2500.0, true));
    esnap!("largeBackwardJump", 2500.0);
    external.sync(sync(2.0, None, true, Some(Some(30.0)), 3000.0, false));
    esnap!("paused", 4000.0);
    assert_eq!(canonical_numbers(&json!(external_trace)), canonical_numbers(&fixture["externalTrace"]));
}
