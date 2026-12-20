use folia_store::{CardPosition, PlayerCapTimeBasis, StageSettings, TrackPillMode, WebObsThemeMode};
use serde_json::{Value, json};

fn snapshot(settings: &StageSettings) -> Value {
    json!({
        "enableNowPlayingStage": settings.enable_now_playing_stage,
        "enablePlayerCapStage": settings.enable_playercap_stage,
        "playerCapHost": settings.player_cap_host,
        "playerCapPlayer": settings.player_cap_player,
        "playerCapTimeBasis": match settings.player_cap_time_basis { PlayerCapTimeBasis::Timestamp => "timestamp", PlayerCapTimeBasis::PlayTime => "play_time" },
        "playerCapSticky": settings.player_cap_sticky,
        "webObsThemeMode": match settings.web_obs_theme_mode { WebObsThemeMode::Static => "static", WebObsThemeMode::Builtin => "builtin", WebObsThemeMode::Ai => "ai" },
        "stageTrackPillMode": match settings.track_pill_mode { TrackPillMode::Auto => "auto", TrackPillMode::Always => "always", TrackPillMode::Never => "never" },
        "stageTrackPillTimeoutSec": settings.track_pill_timeout_sec,
        "stageTrackPillOnHome": settings.track_pill_on_home,
        "stageTrackPillInObs": settings.track_pill_in_obs,
        "stageTrackPillPosition": settings.track_pill_position.map(|pos| {
            let number = |value: f64| if value.fract() == 0.0 { json!(value as i64) } else { json!(value) };
            json!({"x":number(pos.x),"y":number(pos.y)})
        }),
        "obsKeepMainWindowAnimation": settings.obs_keep_main_window_animation,
    })
}

#[test]
fn stage_settings_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/stage-settings-fixture.json")).unwrap();
    let mut settings = StageSettings::default();
    assert_eq!(snapshot(&settings), fixture["initial"]);
    for row in fixture["cases"].as_array().unwrap() {
        match row["label"].as_str().unwrap() {
            "source-now" => settings.set_web_stage_source(Some("now-playing")),
            "source-cap" => settings.set_web_stage_source(Some("playercap")),
            "source-null" => settings.set_web_stage_source(None),
            "playercap-fields" => {
                settings.set_player_cap_host("host:1");
                settings.set_player_cap_player("mpv");
                settings.set_player_cap_time_basis(PlayerCapTimeBasis::Timestamp);
                settings.set_player_cap_sticky(false);
            }
            "webobs-ai" => settings.set_web_obs_theme_mode(WebObsThemeMode::Ai),
            "pill-mode-never" => settings.set_track_pill_mode(TrackPillMode::Never),
            "pill-timeout-low" => settings.set_track_pill_timeout_sec(1.6),
            "pill-timeout-high" => settings.set_track_pill_timeout_sec(88.0),
            "pill-toggles" => {
                settings.set_track_pill_on_home(true);
                settings.set_track_pill_in_obs(true);
                settings.set_obs_keep_main_window_animation(true);
            }
            "pill-pos" => settings.set_track_pill_position(Some(CardPosition { x: 1.4, y: -0.2 })),
            label => panic!("unknown fixture action {label}"),
        }
        assert_eq!(snapshot(&settings), row["state"], "{}", row["label"]);
    }
}
