use folia_appearance::{RandomVisualizerModeController, random_visualizer_mode_write_options};
use serde_json::{Value, json};

fn song(id: &str) -> Option<&str> {
    Some(id)
}

fn modes(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

#[test]
fn random_visualizer_controller_matches_upstream_hook_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/random-visualizer-hook-fixture.json")).unwrap();
    let mut random_values = [0.0, 0.99, 0.99].into_iter();
    let mut random = || random_values.next().unwrap_or(0.99);
    let mut controller = RandomVisualizerModeController::default();
    let pool = modes(&["classic", "cadenza", "fume"]);
    let narrowed = modes(&["classic", "fume"]);
    let steps = [
        ("initial", song("online:netease:a"), true, "classic", pool.clone()),
        ("same-song", song("online:netease:a"), true, "classic", pool.clone()),
        ("song-b", song("online:netease:b"), true, "classic", pool.clone()),
        ("accept-fume", song("online:netease:b"), true, "fume", pool.clone()),
        ("song-c", song("online:netease:c"), true, "fume", pool.clone()),
        ("accept-cadenza", song("online:netease:c"), true, "cadenza", pool.clone()),
        ("disabled-song-d", song("online:netease:d"), false, "cadenza", pool.clone()),
        ("re-enabled-same-song", song("online:netease:d"), true, "cadenza", pool),
        ("mode-outside-pool", song("online:netease:d"), true, "cadenza", narrowed),
    ];
    let events = steps
        .into_iter()
        .map(|(label, song_id, enabled, mode, pool)| {
            let result = controller.apply_effect(
                song_id,
                enabled,
                mode,
                &pool,
                if label == "mode-outside-pool" { 2 } else { 1 },
                &mut random,
            );
            let calls =
                result.map_or_else(Vec::new, |mode| vec![json!([mode, random_visualizer_mode_write_options()])]);
            json!([label, calls])
        })
        .collect::<Vec<_>>();
    assert_eq!(json!(events), fixture["events"]);
}
