use folia_analysis::stem_mixer_decisions::{
    stem_mixer_block, stem_mixer_device_block, stem_mixer_failure_final, stem_mixer_failure_of,
};
use serde_json::{Value, json};

#[test]
fn stem_mixer_decisions_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/stem-availability-fixture.json")).unwrap();

    let failures = fixture["failures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let input = &row[0];
            json!([
                input,
                stem_mixer_failure_of(
                    input["reached"].as_u64(),
                    input.get("missing").and_then(Value::as_str),
                    input["undecodable"].as_bool().unwrap(),
                    input["refused"].as_bool().unwrap(),
                ),
            ])
        })
        .collect::<Vec<_>>();
    assert_eq!(json!(failures), fixture["failures"]);

    let final_rows = fixture["final"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let failure = row[0].as_str().unwrap();
            json!([failure, stem_mixer_failure_final(failure)])
        })
        .collect::<Vec<_>>();
    assert_eq!(json!(final_rows), fixture["final"]);

    let blocks = fixture["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let (device_capable, on_screen) = match row[0].as_str().unwrap() {
                "usable" => (true, true),
                "too-slow" => (true, false),
                _ => (false, true),
            };
            json!([
                row[0].clone(),
                stem_mixer_device_block(device_capable, on_screen),
                stem_mixer_block(device_capable, on_screen, false, false, false),
            ])
        })
        .collect::<Vec<_>>();
    assert_eq!(json!(blocks), fixture["blocks"]);

    let route_rows = fixture["routeBlocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let input = &row[0];
            json!([
                input,
                stem_mixer_block(
                    true,
                    true,
                    input["automix"].as_bool().unwrap(),
                    input["hifi"].as_bool().unwrap(),
                    input["external"].as_bool().unwrap(),
                ),
            ])
        })
        .collect::<Vec<_>>();
    assert_eq!(json!(route_rows), fixture["routeBlocks"]);
}
