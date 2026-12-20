use folia_lyrics::{
    LYRIC_FILTER_REGEX_EXAMPLE, build_lyric_filter_preview, compile_lyric_filter_pattern, get_lyric_filter_error,
    has_lyric_filter_pattern, resolve_lyric_processing_options,
};
use serde_json::Value;

#[test]
fn lyric_filtering_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/filtering-fixture.json")).unwrap();
    assert_eq!(LYRIC_FILTER_REGEX_EXAMPLE, fixture["example"].as_str().unwrap());
    for row in fixture["patterns"].as_array().unwrap() {
        let input = row.get("input");
        let expected_error =
            row.get("error").filter(|value| !value.is_null()).and_then(Value::as_str).map(str::to_owned);
        assert_eq!(get_lyric_filter_error(input), expected_error, "error {:?}", row);
        assert_eq!(has_lyric_filter_pattern(input), row["has"].as_bool().unwrap(), "has {:?}", row);
        assert_eq!(
            compile_lyric_filter_pattern(input).is_some(),
            row["compiles"].as_bool().unwrap(),
            "compile {:?}",
            row
        );
    }
    for row in fixture["options"].as_array().unwrap() {
        assert_eq!(resolve_lyric_processing_options(row.get("input")), row["out"], "options {:?}", row);
    }
    for row in fixture["previews"].as_array().unwrap() {
        assert_eq!(build_lyric_filter_preview(row.get("input"), row.get("pattern")), row["out"], "preview {:?}", row);
    }
}
