use folia_obs::{NamedImageAsset, parse_obs_css_data_url, parse_obs_css_image_list};
use serde_json::Value;

#[test]
fn css_data_url_parser_matches_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/obs-css-fixtures.json")).unwrap();
    for row in fixture.get("dataUrls").and_then(Value::as_array).unwrap() {
        let input = row.get("input").and_then(Value::as_str);
        assert_eq!(
            parse_obs_css_data_url(input),
            row.get("output").and_then(Value::as_str).map(str::to_owned),
            "{row}"
        );
    }
}

#[test]
fn css_image_list_parser_matches_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/obs-css-fixtures.json")).unwrap();
    for row in fixture.get("imageLists").and_then(Value::as_array).unwrap() {
        let input = row.get("input").and_then(Value::as_str);
        let expected: Vec<NamedImageAsset> = serde_json::from_value(row.get("output").cloned().unwrap()).unwrap();
        assert_eq!(parse_obs_css_image_list(input), expected, "{row}");
    }
}
