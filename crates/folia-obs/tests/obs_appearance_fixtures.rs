use folia_obs::{
    ObsAppearanceOptions, ObsThemeMode, build_obs_appearance_from_shortcode, parse_obs_ai_params,
    resolve_obs_now_playing_card,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/obs-appearance-fixtures.json")).unwrap_or(Value::Null)
}

fn semantic(value: &Value) -> Value {
    match value {
        Value::Number(number) => number.as_f64().map_or(Value::Null, |number| json!(number)),
        Value::Array(values) => Value::Array(values.iter().map(semantic).collect()),
        Value::Object(values) => {
            Value::Object(values.iter().map(|(key, value)| (key.clone(), semantic(value))).collect())
        }
        _ => value.clone(),
    }
}

fn theme_mode(value: Option<&Value>) -> Option<ObsThemeMode> {
    match value.and_then(Value::as_str) {
        Some("static") => Some(ObsThemeMode::Static),
        Some("builtin") => Some(ObsThemeMode::Builtin),
        Some("ai") => Some(ObsThemeMode::Ai),
        _ => None,
    }
}

#[test]
fn obs_appearance_matches_upstream() {
    let fixture = fixture();
    for row in fixture.get("appearanceCases").and_then(Value::as_array).unwrap_or(&Vec::new()) {
        let options_value = row.get("options").cloned().unwrap_or(Value::Null);
        let options = ObsAppearanceOptions {
            is_daylight: options_value.get("isDaylight").and_then(Value::as_bool).unwrap_or_default(),
            transparent: options_value.get("transparent").and_then(Value::as_bool).unwrap_or_default(),
            visualizer_override: options_value.get("visualizerOverride").and_then(Value::as_str).map(str::to_owned),
            theme_mode: theme_mode(options_value.get("themeMode")),
        };
        let actual = build_obs_appearance_from_shortcode(row.get("cfg").and_then(Value::as_str), &options);
        assert_eq!(
            semantic(&actual),
            semantic(&row.get("output").cloned().unwrap_or(Value::Null)),
            "{}",
            row.get("name").and_then(Value::as_str).unwrap_or_default()
        );
    }
}

#[test]
fn ai_params_match_upstream_default_provider() {
    let fixture = fixture();
    for row in fixture.get("aiCases").and_then(Value::as_array).unwrap_or(&Vec::new()) {
        let actual = parse_obs_ai_params(row.get("search").and_then(Value::as_str).unwrap_or_default(), None, None);
        let expected = row.get("output").and_then(|output| output.get("provider")).and_then(Value::as_str);
        assert_eq!(actual, expected, "{row}");
    }
}

#[test]
fn now_playing_card_resolution_matches_upstream() {
    let fixture = fixture();
    for row in fixture.get("cardCases").and_then(Value::as_array).unwrap_or(&Vec::new()) {
        let actual = resolve_obs_now_playing_card(row.get("input").unwrap_or(&Value::Null));
        assert_eq!(semantic(&actual), semantic(&row.get("output").cloned().unwrap_or(Value::Null)), "{row}");
    }
}
