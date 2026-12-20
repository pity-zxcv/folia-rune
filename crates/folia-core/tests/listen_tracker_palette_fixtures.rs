use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/listen-tracker-palette-fixture.json")).unwrap()
}

fn progress_json(progress: folia_core::PlaybackListenProgress) -> Value {
    json!({"restarted": progress.restarted})
}

#[test]
fn playback_listen_tracker_matches_upstream_fixture() {
    let fixture = fixture();

    let mut skipped = folia_core::PlaybackListenTracker::new();
    skipped.start("skip", "m-skip", 100.0, 1000.0);
    let progress = [
        skipped.handle_progress(10.0, 1100.0),
        skipped.handle_progress(12.0, 1300.0),
        skipped.handle_progress(14.5, 1500.0),
        skipped.handle_progress(20.0, 1700.0),
        skipped.handle_progress(21.0, 1900.0),
    ]
    .into_iter()
    .map(progress_json)
    .collect::<Vec<_>>();
    assert_eq!(Value::Array(progress), fixture["skipped"]["progress"]);
    assert_eq!(skipped.listened_seconds(), fixture["skipped"]["listened"].as_f64().unwrap());
    assert!(skipped.settle(2000.0).is_none());

    let mut earned = folia_core::PlaybackListenTracker::new();
    earned.start("song", "m1", 31.4, 0.0);
    earned.handle_progress(0.0, 0.0);
    for index in 1..=31 {
        earned.handle_progress(index as f64, index as f64 * 1000.0);
    }
    assert_eq!(earned.listened_seconds(), fixture["earned"]["listened"].as_f64().unwrap());
    assert_eq!(serde_json::to_value(earned.settle(31000.0)).unwrap(), fixture["earned"]["settle"]);
    assert!(earned.settle(31000.0).is_none());

    let mut fraud = folia_core::PlaybackListenTracker::new();
    fraud.start("fraud", "m-fraud", 500.0, 0.0);
    fraud.handle_progress(0.0, 0.0);
    for index in 1..=20 {
        fraud.handle_progress(index as f64 * 1.9, index as f64);
    }
    assert_eq!(fraud.listened_seconds(), fixture["fraud"]["listened"].as_f64().unwrap());
    assert!(fraud.settle(1000.0).is_none());

    let mut restart = folia_core::PlaybackListenTracker::new();
    restart.start("restart", "m-restart", 100.0, 0.0);
    restart.handle_progress(0.0, 0.0);
    for index in 1..=31 {
        restart.handle_progress(index as f64, index as f64 * 1000.0);
    }
    assert_eq!(progress_json(restart.handle_progress(50.0, 32000.0)), fixture["restart"]["jump"]);
    assert_eq!(progress_json(restart.handle_progress(1.0, 33000.0)), fixture["restart"]["rewind"]);
    assert_eq!(serde_json::to_value(restart.settle(33000.0)).unwrap(), fixture["restart"]["settle"]);
}

#[test]
fn theme_editor_palette_matches_upstream_fixture() {
    let fixture = &fixture()["palette"];
    for row in fixture["normalized"].as_array().unwrap() {
        let expected = row["output"].as_str().map(str::to_owned);
        assert_eq!(folia_core::normalize_palette_color(row["input"].as_str().unwrap()), expected);
    }

    let light = ["#ABC", "#112233", "bad", "#abcdef"];
    let dark = ["#000000", "#112233", "#456", "#ffffff"];
    let theme_colors = folia_core::collect_theme_colors(light, dark);
    let expected_theme = fixture["themeColors"].as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(theme_colors, expected_theme);

    let cover = ["#abc", "#999999", "#112233", "#zzzzzz", "#010203", "#010203", "#111111", "#222222", "#333333", "#444444", "#555555", "#666666", "#777777", "#888888"]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let recommended = folia_core::build_recommended_colors(&theme_colors, &cover);
    let expected = fixture["recommended"].as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(recommended, expected);
}
