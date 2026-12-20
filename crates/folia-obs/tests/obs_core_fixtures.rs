use folia_obs::{
    WebObsSource, build_obs_source_url, extract_cfg_from_input, parse_obs_web_params, read_cfg_param,
    select_web_obs_source,
};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/obs-core-fixtures.json")).unwrap_or(Value::Null)
}

#[test]
fn read_cfg_param_matches_upstream() {
    let fixture = fixture();
    for row in fixture.get("cfgCases").and_then(Value::as_array).unwrap_or(&Vec::new()) {
        let actual = read_cfg_param(
            row.get("search").and_then(Value::as_str).unwrap_or_default(),
            row.get("hash").and_then(Value::as_str).unwrap_or_default(),
        );
        let expected = row.get("output").cloned().unwrap_or(Value::Null);
        assert_eq!(serde_json::to_value(actual).unwrap_or(Value::Null), expected, "{row}");
    }
}

#[test]
fn extract_cfg_matches_upstream() {
    let fixture = fixture();
    for row in fixture.get("extractCases").and_then(Value::as_array).unwrap_or(&Vec::new()) {
        assert_eq!(
            extract_cfg_from_input(row.get("input").and_then(Value::as_str).unwrap_or_default()),
            row.get("output").and_then(Value::as_str).unwrap_or_default(),
            "{row}"
        );
    }
}

fn extra(row: &Value) -> Vec<(String, String)> {
    row.get("extraEntries")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|pair| {
                    (
                        pair.get(0).and_then(Value::as_str).unwrap_or_default().to_owned(),
                        pair.get(1).and_then(Value::as_str).unwrap_or_default().to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn build_obs_source_url_matches_upstream_encoding() {
    let fixture = fixture();
    for row in fixture.get("buildCases").and_then(Value::as_array).unwrap_or(&Vec::new()) {
        let actual = build_obs_source_url(
            "",
            "/",
            row.get("source").and_then(Value::as_str).unwrap_or_default(),
            row.get("cfg").and_then(Value::as_str).unwrap_or_default(),
            row.get("host").and_then(Value::as_str).unwrap_or_default(),
            &extra(row),
        );
        assert_eq!(actual, row.get("output").and_then(Value::as_str).unwrap_or_default(), "{row}");
    }
}

#[test]
fn obs_web_params_match_upstream() {
    let fixture = fixture();
    for row in fixture.get("paramsCases").and_then(Value::as_array).unwrap_or(&Vec::new()) {
        let actual = parse_obs_web_params(
            row.get("search").and_then(Value::as_str).unwrap_or_default(),
            row.get("hash").and_then(Value::as_str).unwrap_or_default(),
        );
        assert_eq!(
            serde_json::to_value(actual).unwrap_or(Value::Null),
            row.get("output").cloned().unwrap_or(Value::Null),
            "{row}"
        );
    }
}

#[test]
fn web_obs_source_priority_matches_upstream() {
    let fixture = fixture();
    for row in fixture.get("webSourceCases").and_then(Value::as_array).unwrap_or(&Vec::new()) {
        let input = row.get(0).unwrap_or(&Value::Null);
        let actual = select_web_obs_source(
            input.get("enableNowPlayingStage").and_then(Value::as_bool).unwrap_or_default(),
            input.get("enablePlayerCapStage").and_then(Value::as_bool).unwrap_or_default(),
        );
        let expected = match row.get(1).and_then(Value::as_str) {
            Some("now-playing") => Some(WebObsSource::NowPlaying),
            Some("playercap") => Some(WebObsSource::PlayerCap),
            _ => None,
        };
        assert_eq!(actual, expected, "{row}");
    }
}
