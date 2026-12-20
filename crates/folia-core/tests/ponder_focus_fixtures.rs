use folia_core::{PonderCaptionEntry, PonderRect, caption_windows, focus_beats, focus_frame_box};
use serde_json::Value;

fn cap(id: &str, at_ms: f64, duration_ms: f64, anchor: Option<&str>) -> PonderCaptionEntry {
    PonderCaptionEntry { id: id.into(), at_ms, duration_ms, anchor: anchor.map(str::to_owned) }
}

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

#[test]
fn ponder_focus_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/ponder-focus-fixture.json")).unwrap();
    let entries = vec![
        cap("c1", 1000.0, 1500.0, Some("a")),
        cap("c2", 2400.0, 1000.0, Some("b")),
        cap("c3", 4000.0, 500.0, None),
        cap("c4", 5000.0, 800.0, Some("missing")),
        cap("c5", 6000.0, 1000.0, Some("a")),
    ];
    let windows = caption_windows(&entries);
    assert_eq!(normalized(&serde_json::to_value(&windows).unwrap()), normalized(&fixture["windows"]));
    let beats = focus_beats(&windows, |anchor| anchor == "a" || anchor == "b", 150.0);
    assert_eq!(normalized(&serde_json::to_value(beats).unwrap()), normalized(&fixture["beats"]));
    let rects = [
        PonderRect { left: 10.0, top: 20.0, width: 100.0, height: 50.0, radius: None },
        PonderRect { left: 10.0, top: 20.0, width: 100.0, height: 50.0, radius: Some("4px".into()) },
        PonderRect { left: 10.0, top: 20.0, width: 100.0, height: 50.0, radius: Some("50%".into()) },
        PonderRect { left: 10.0, top: 20.0, width: 10.0, height: 8.0, radius: Some("20px".into()) },
    ];
    let frames: Vec<_> = rects.iter().map(focus_frame_box).collect();
    let expected = fixture["frames"].as_array().unwrap();
    for (actual, expected) in frames.iter().zip(expected) {
        let actual = serde_json::to_value(actual).unwrap();
        for key in ["left", "top", "width", "height", "radius"] {
            assert_eq!(actual[key].as_f64().unwrap(), expected[key].as_f64().unwrap());
        }
    }
}
