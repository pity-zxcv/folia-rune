use folia_lyrics::{
    apply_chorus_ranges_by_time_json, apply_detected_chorus_effects_json, apply_line_text_chorus_json,
    find_source_chorus_start_json,
};
use serde_json::Value;

fn randomer(values: &[Value]) -> impl FnMut() -> f64 {
    let values: Vec<f64> = values.iter().filter_map(Value::as_f64).collect();
    let mut index = 0usize;
    move || {
        let value = values[index % values.len()];
        index += 1;
        value
    }
}

#[test]
fn chorus_effects_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/chorusfx-fixture.json")).unwrap();
    for row in fixture["detected"].as_array().unwrap() {
        let got = apply_detected_chorus_effects_json(
            &row["lyrics"],
            row["mainLrc"].as_str().unwrap(),
            randomer(row["randoms"].as_array().unwrap()),
        );
        assert_eq!(got, row["out"], "detected {}", row["name"]);
    }
    for row in fixture["ranges"].as_array().unwrap() {
        let origin = row.get("origin").and_then(Value::as_str).unwrap_or("source");
        let got = apply_chorus_ranges_by_time_json(
            &row["lyrics"],
            row["ranges"].as_array().unwrap(),
            randomer(row["randoms"].as_array().unwrap()),
            origin,
        );
        assert_eq!(got, row["out"], "ranges {}", row["name"]);
    }
    for row in fixture["lineText"].as_array().unwrap() {
        let got = apply_line_text_chorus_json(
            &row["input"],
            randomer(&serde_json::json!([0.2, 0.7, 0.99, 1.0]).as_array().unwrap().clone()),
        );
        assert_eq!(got, row["out"], "lineText");
    }
    for row in fixture["sourceStart"].as_array().unwrap() {
        assert_eq!(find_source_chorus_start_json(row.get("input")), row["out"], "source start");
    }
}
