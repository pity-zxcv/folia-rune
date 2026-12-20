use folia_lyrics::{
    apply_sticky_punctuation_layout_units_json, build_cjk_semantic_layout_units_json,
    build_display_words_from_layout_units_json, build_post_lyric_layout_units_json,
    create_single_word_layout_units_json, has_word_segmentation_override_json, is_valid_word_segmentation,
    segment_lyric_words_json, segment_text_words, segments_from_boundaries, word_segmentation_key_json,
};
use serde_json::Value;

fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_owned()).collect()
}
fn values<T: serde::Serialize>(items: &[T]) -> Vec<Value> {
    items.iter().map(|item| serde_json::to_value(item).unwrap()).collect()
}

#[test]
fn post_parser_layout_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/layout-fixture.json")).unwrap();
    let segmentation = &fixture["segmentation"];
    for row in segmentation["boundaries"].as_array().unwrap() {
        assert_eq!(
            values(&segments_from_boundaries(&strings(&row["input"]))),
            row["out"].as_array().unwrap().clone(),
            "boundaries"
        );
    }
    for row in segmentation["text"].as_array().unwrap() {
        assert_eq!(
            values(&segment_text_words(row["input"].as_str().unwrap())),
            row["out"].as_array().unwrap().clone(),
            "segment text {}",
            row["input"]
        );
    }
    for row in segmentation["valid"].as_array().unwrap() {
        let boundaries = row["input"].get("b").filter(|value| value.is_array()).map(strings);
        assert_eq!(
            is_valid_word_segmentation(row["input"]["text"].as_str().unwrap(), boundaries.as_deref()),
            row["out"].as_bool().unwrap(),
            "valid"
        );
    }
    for row in segmentation["line"].as_array().unwrap() {
        assert_eq!(
            values(&segment_lyric_words_json(&row["input"])),
            row["out"].as_array().unwrap().clone(),
            "line segments"
        );
        assert_eq!(word_segmentation_key_json(&row["input"]), row["key"].as_str().unwrap(), "key");
        assert_eq!(has_word_segmentation_override_json(&row["input"]), row["override"].as_bool().unwrap(), "override");
    }
    for row in fixture["single"].as_array().unwrap() {
        assert_eq!(
            create_single_word_layout_units_json(row["input"]["words"].as_array().unwrap()),
            row["out"].as_array().unwrap().clone(),
            "single"
        );
    }
    for row in fixture["cjk"].as_array().unwrap() {
        assert_eq!(build_cjk_semantic_layout_units_json(&row["input"]), row["out"].as_array().unwrap().clone(), "cjk");
    }
    for row in fixture["sticky"].as_array().unwrap() {
        let raw = create_single_word_layout_units_json(row["input"]["words"].as_array().unwrap());
        assert_eq!(apply_sticky_punctuation_layout_units_json(&raw), row["out"].as_array().unwrap().clone(), "sticky");
    }
    for row in fixture["post"].as_array().unwrap() {
        assert_eq!(
            build_post_lyric_layout_units_json(
                &row["input"],
                row["options"]["semantic"].as_bool().unwrap(),
                row["options"]["sticky"].as_bool().unwrap()
            ),
            row["out"].as_array().unwrap().clone(),
            "post"
        );
    }
    for row in fixture["display"].as_array().unwrap() {
        assert_eq!(
            build_display_words_from_layout_units_json(row["units"].as_array().unwrap()),
            row["out"].as_array().unwrap().clone(),
            "display"
        );
    }
}
