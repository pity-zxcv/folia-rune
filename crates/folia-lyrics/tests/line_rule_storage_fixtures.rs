use folia_lyrics::{
    create_lyric_line_rule_id_at, get_lyric_line_preset_words, is_legacy_example_pattern, legacy_lyric_filter_setting,
    lyric_line_as_rule_sees, lyric_line_rule_words, lyric_line_rules_key, narrower_lyric_line_rule,
    read_lyric_line_rules, stored_lyric_line_rules, suggest_lyric_line_rules, with_lyric_line_rule_word,
};
use serde_json::{Value, json};

#[test]
fn lyric_line_rule_storage_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/linerules-fixture.json")).unwrap();
    let mut seed = 0u64;
    let ids: Vec<String> = (0..3).map(|_| create_lyric_line_rule_id_at(1730000000000, &mut seed)).collect();
    assert_eq!(
        ids,
        fixture["ids"].as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_owned()).collect::<Vec<_>>()
    );
    for row in fixture["presetWords"].as_array().unwrap() {
        let got = get_lyric_line_preset_words(row["id"].as_str().unwrap()).map(|words| json!(words));
        assert_eq!(got.unwrap_or(Value::Null), row["out"], "preset");
    }
    for row in fixture["sees"].as_array().unwrap() {
        assert_eq!(
            lyric_line_as_rule_sees(row["shape"].as_str().unwrap(), row["text"].as_str().unwrap()),
            row["out"].as_str().unwrap()
        );
    }
    for row in fixture["words"].as_array().unwrap() {
        assert_eq!(
            lyric_line_rule_words(row["input"].as_str().unwrap()),
            row["out"].as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_owned()).collect::<Vec<_>>()
        );
    }
    for row in fixture["withWord"].as_array().unwrap() {
        assert_eq!(
            with_lyric_line_rule_word(row["text"].as_str().unwrap(), row["word"].as_str().unwrap()),
            row["out"].as_str().unwrap()
        );
    }
    for row in fixture["suggests"].as_array().unwrap() {
        assert_eq!(suggest_lyric_line_rules(row["input"].as_str().unwrap()), row["out"], "suggest {}", row["input"]);
    }
    for row in fixture["narrower"].as_array().unwrap() {
        assert_eq!(narrower_lyric_line_rule(&row["input"]), row["out"], "narrower");
    }
    for row in fixture["legacyExample"].as_array().unwrap() {
        assert_eq!(is_legacy_example_pattern(row["input"].as_str().unwrap()), row["out"].as_bool().unwrap());
    }
    for row in fixture["read"].as_array().unwrap() {
        assert_eq!(read_lyric_line_rules(&row["input"]), row["out"], "read");
    }
    for row in fixture["stored"].as_array().unwrap() {
        let rules = row["rules"].as_array().unwrap();
        assert_eq!(stored_lyric_line_rules(rules, row["input"].get("rules")), row["out"].as_str().unwrap(), "stored");
    }
    for row in fixture["keys"].as_array().unwrap() {
        assert_eq!(lyric_line_rules_key(row["input"].as_array().unwrap()), row["out"].as_str().unwrap(), "key");
    }
    for row in fixture["legacySettings"].as_array().unwrap() {
        assert_eq!(legacy_lyric_filter_setting(row["input"].as_array().unwrap()), row["out"], "legacy setting");
    }
}
