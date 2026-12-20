use folia_lyrics::{AutoMatchScenario, run_auto_match_scenario};
use serde_json::Value;

fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<_> = map.keys().collect();
            keys.sort();
            let mut out = serde_json::Map::new();
            for key in keys { out.insert(key.clone(), sorted(&map[key])); }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

#[test]
fn auto_match_scenarios_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/automatch-fixture.json")).unwrap();
    let mut failures = Vec::new();
    for row in fixture.as_array().unwrap() {
        let name = row["input"]["name"].as_str().unwrap().to_string();
        let scenario: AutoMatchScenario = serde_json::from_value(row["input"].clone()).unwrap_or_else(|error| panic!("{name}: scenario parse {error}"));
        let got = run_auto_match_scenario(scenario);
        if sorted(&serde_json::to_value(&got.result).unwrap()) != sorted(&row["result"])
            || got.outcome != row["outcome"].as_str().unwrap_or("")
            || sorted(&serde_json::to_value(&got.calls).unwrap()) != sorted(&row["calls"])
        {
            failures.push(format!(
                "{name}\n  result got {}\n  result upstream {}\n  outcome got {} upstream {}\n  calls got {}\n  calls upstream {}",
                serde_json::to_string_pretty(&got.result).unwrap(),
                serde_json::to_string_pretty(&row["result"]).unwrap(),
                got.outcome,
                row["outcome"],
                serde_json::to_string_pretty(&got.calls).unwrap(),
                serde_json::to_string_pretty(&row["calls"]).unwrap(),
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
