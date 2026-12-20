use folia_core::{Repeat, next_loop_mode, shown_loop_mode};
use serde_json::Value;

fn mode_name(mode: Repeat) -> &'static str {
    match mode {
        Repeat::Off => "off",
        Repeat::All => "all",
        Repeat::One => "one",
    }
}

fn mode(name: &str) -> Repeat {
    match name {
        "off" => Repeat::Off,
        "all" => Repeat::All,
        "one" => Repeat::One,
        _ => panic!("unknown mode"),
    }
}

#[test]
fn loop_mode_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/loop-mode-fixture.json")).unwrap();
    for fm in [false, true] {
        for row in fixture[if fm { "true" } else { "false" }].as_array().unwrap() {
            let input = mode(row["mode"].as_str().unwrap());
            assert_eq!(mode_name(shown_loop_mode(input, fm)), row["shown"].as_str().unwrap());
            assert_eq!(mode_name(next_loop_mode(input, fm)), row["next"].as_str().unwrap());
        }
    }
}
