use folia_obs::{WebObsSource, WebObsTarget, WebObsTargetInput, resolve_web_obs_target};
use serde_json::Value;

#[test]
fn web_obs_target_matches_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/obs-target-fixtures.json")).unwrap();
    for row in fixture.as_array().unwrap() {
        let input_value = row.get("input").unwrap();
        let input = WebObsTargetInput {
            enable_now_playing_stage: input_value.get("enableNowPlayingStage").and_then(Value::as_bool).unwrap(),
            enable_player_cap_stage: input_value.get("enablePlayerCapStage").and_then(Value::as_bool).unwrap(),
            player_cap_host: input_value.get("playerCapHost").and_then(Value::as_str).unwrap_or_default().to_owned(),
            player_cap_player: input_value
                .get("playerCapPlayer")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            player_cap_time_basis: input_value
                .get("playerCapTimeBasis")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            player_cap_sticky: input_value.get("playerCapSticky").and_then(Value::as_bool).unwrap(),
        };
        let expected = row.get("output").and_then(|output| {
            if output.is_null() {
                return None;
            }
            let source = match output.get("source").and_then(Value::as_str) {
                Some("now-playing") => WebObsSource::NowPlaying,
                Some("playercap") => WebObsSource::PlayerCap,
                _ => panic!("unknown fixture source in {row}"),
            };
            let extra = output
                .get("extra")
                .and_then(Value::as_object)
                .map(|entries| {
                    entries
                        .iter()
                        .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_owned()))
                        .collect()
                })
                .unwrap_or_default();
            Some(WebObsTarget {
                source,
                host: output.get("host").and_then(Value::as_str).unwrap_or_default().to_owned(),
                extra,
            })
        });
        assert_eq!(resolve_web_obs_target(&input), expected, "{row}");
    }
}
