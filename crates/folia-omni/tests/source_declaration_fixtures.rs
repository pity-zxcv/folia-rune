use folia_mods_runtime::{SourceRegistration, SourceRuntimeState};
use folia_omni::derive_source_declaration;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn capability_id(part: &str) -> String {
    format!("{part}@1")
}

fn registration(input: &Value) -> SourceRegistration {
    let supported = input["supported"].as_array().unwrap().iter().filter_map(Value::as_str).map(capability_id).collect::<BTreeSet<_>>();
    let mut capabilities = serde_json::Map::new();
    for part in input["supported"].as_array().unwrap().iter().filter_map(Value::as_str) {
        let id = capability_id(part);
        let mut item = serde_json::Map::new();
        if let Some(access) = input["access"].get(part).and_then(Value::as_str) {
            item.insert("access".to_owned(), json!(access));
        }
        if part == "songs" {
            item.insert("metadataMatch".to_owned(), input["metadataMatch"].clone());
        }
        if part == "lyrics" && !input["crossSource"].is_null() {
            item.insert("crossSource".to_owned(), input["crossSource"].clone());
        }
        capabilities.insert(id, Value::Object(item));
    }
    SourceRegistration {
        token: "fixture".to_owned(),
        generation: 1,
        mod_id: "fixture-mod".to_owned(),
        local_id: "fixture".to_owned(),
        host_id: "fixture-source".to_owned(),
        display_name: "Fixture".to_owned(),
        short_name: "Fixture".to_owned(),
        capabilities: BTreeMap::new(),
        supported_capabilities: supported,
        state: SourceRuntimeState::Enabled,
        definition: json!({
            "declarationMeta": {
                "checksAvailability": input["checksAvailability"],
                "capabilities": capabilities,
            }
        }),
    }
}

#[test]
fn folium_source_declaration_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/source-declaration-fixture.json")).unwrap();
    for case in fixture.as_array().unwrap() {
        assert_eq!(
            derive_source_declaration(&registration(&case["input"])),
            case["declaration"],
            "{}",
            case["name"].as_str().unwrap()
        );
    }
}
