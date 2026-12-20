use folia_lyrics::{has_han_kana_lyrics, pick_auto_segmentation_lines};
use serde_json::Value;

#[test]
fn auto_lyric_segmentation_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/autoseg-fixture.json")).unwrap();
    for (index, row) in fixture["hanCases"].as_array().unwrap().iter().enumerate() {
        let lines: Vec<Value> = row["input"].as_array().unwrap().clone();
        assert_eq!(has_han_kana_lyrics(&lines), row["out"].as_bool().unwrap(), "han case {index}");
    }
    for (index, row) in fixture["states"].as_array().unwrap().iter().enumerate() {
        assert_eq!(pick_auto_segmentation_lines(&row["input"]), row["out"], "state {index}");
    }
}
