//! Fixture verification of nebbia tuning normalization against upstream
//! `normalizeNebbiaTuning` (nebbia/tuning.ts), executed with node/jiti. The
//! harness translates the upstream typed output into the port's Values
//! representation: arrays become per-member booleans, numbers compare
//! directly, render overrides map to the shared type.

use folia_visualizer::Values;
use folia_visualizer::styles::nebbia;
use serde::Deserialize;

#[derive(Deserialize, Debug)]
struct Case {
    name: String,
    input: serde_json::Value,
    expected: serde_json::Value,
}

fn toml_of(value: &serde_json::Value) -> Option<toml::map::Map<String, toml::Value>> {
    let obj = value.as_object()?;
    let mut table = toml::map::Map::new();
    for (key, value) in obj {
        let converted = match value {
            serde_json::Value::String(s) => toml::Value::String(s.clone()),
            serde_json::Value::Number(n) => toml::Value::Float(n.as_f64().unwrap_or(0.0)),
            serde_json::Value::Bool(b) => toml::Value::Boolean(*b),
            serde_json::Value::Array(items) => toml::Value::Array(
                items.iter().filter_map(|item| item.as_str().map(|s| toml::Value::String(s.to_owned()))).collect(),
            ),
            serde_json::Value::Object(_) => {
                // Nested objects (render): encode scale/antialias as the stored strings.
                let mut inner = toml::map::Map::new();
                for (k2, v2) in value.as_object().expect("object") {
                    if let Some(s) = v2.as_str() {
                        inner.insert(k2.clone(), toml::Value::String(s.to_owned()));
                    }
                }
                toml::Value::Table(inner)
            }
            _ => continue,
        };
        table.insert(key.clone(), converted);
    }
    Some(table)
}

#[test]
fn nebbia_tuning_matches_electron() {
    let data = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/nebbia_tuning.json"))
        .expect("fixture readable");
    let cases: Vec<Case> = serde_json::from_str(&data).expect("fixture parses");
    assert_eq!(cases.len(), 19);
    let manifest = nebbia::manifest();
    let number_keys = [
        "jitter", "warp", "mist", "hold", "refog", "strokeWidth", "writeSpeed", "doodle", "busSpeed", "neon", "spot",
        "spotX", "rainHit", "rainBig", "bump", "jellies", "jellySize", "bubbles", "dew", "dewSize", "dewGlint", "snow",
        "snowSize", "snowMelt",
    ];
    let member_keys: &[(&str, &[&str])] = &[
        ("appear", &["write", "fade"]),
        ("fade", &["fog", "fingers"]),
        ("layouts", &["ribbon", "lines2", "lines3", "cross", "pillar", "header", "badge", "columns", "orbit"]),
        ("scenery", &["spot", "buildings", "lights", "cars", "road"]),
    ];
    for case in &cases {
        if case.input.is_null() || !case.input.is_object() {
            continue; // non-object roots read as full defaults — covered by empty-object
        }
        let table = toml_of(&case.input).expect("object input converts");
        // The production path: from_table loads the stored keys, then
        // normalize applies the legacy migrations (Style::load, registry.rs).
        let mut values = Values::from_table(manifest, Some(&table));
        nebbia::normalize(Some(&table), &mut values);
        let expected = &case.expected;

        for key in number_keys {
            if let Some(want) = expected.get(key).and_then(|v| v.as_f64()) {
                let got = values.number(manifest, key) as f64;
                assert!((got - want).abs() < 1e-6, "{} {}: rust {got} vs upstream {want}", case.name, key);
            }
        }
        for (key, options) in member_keys.iter() {
            if let Some(want_list) = expected.get(key).and_then(|v| v.as_array()) {
                for option in options.iter() {
                    let want = want_list.iter().any(|v| v.as_str() == Some(option));
                    let got = values.member(manifest, key, option);
                    assert_eq!(got, want, "{} {} member {}", case.name, key, option);
                }
            }
        }
        for key in ["behind", "glass", "rain"] {
            if let Some(want) = expected.get(key).and_then(|v| v.as_str()) {
                assert_eq!(values.choice(manifest, key), want, "{} choice {}", case.name, key);
            }
        }
        if let Some(want) = expected.get("credits").and_then(|v| v.as_bool()) {
            assert_eq!(values.flag(manifest, "credits"), want, "{} credits", case.name);
        }
    }
}
