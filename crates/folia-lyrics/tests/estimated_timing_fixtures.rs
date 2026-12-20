use folia_lyrics::{build_timed_words, estimate_lrc_line_end_time};
use serde_json::Value;

#[test]
fn estimated_line_timing_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/estimatedtiming-fixture.json")).unwrap();
    for row in fixture["words"].as_array().unwrap() {
        let got = build_timed_words(row["text"].as_str().unwrap(), row["start"].as_f64().unwrap(), row["end"].as_f64().unwrap());
        let expected = row["out"].as_array().unwrap();
        assert_eq!(got.len(), expected.len(), "len {}", row["text"]);
        for (word, expected) in got.iter().zip(expected) {
            assert_eq!(word.text, expected["text"].as_str().unwrap(), "text {}", row["text"]);
            assert!((word.start - expected["startTime"].as_f64().unwrap()).abs() < 1e-9, "start {} {:?} vs {}", row["text"], word, expected);
            assert!((word.end - expected["endTime"].as_f64().unwrap()).abs() < 1e-9, "end {} {:?} vs {}", row["text"], word, expected);
        }
    }
    for row in fixture["ends"].as_array().unwrap() {
        let next = row.get("next").and_then(Value::as_f64);
        assert_eq!(estimate_lrc_line_end_time(row["text"].as_str().unwrap(), row["start"].as_f64().unwrap(), next), row["out"].as_f64().unwrap(), "end {:?}", row);
    }
}
