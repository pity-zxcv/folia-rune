use folia_omni::{
    NavidromePresetStore, apply_navidrome_server_preset_with, is_same_navidrome_credentials, to_navidrome_preset_config,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

struct FakeStore {
    storage: BTreeMap<String, String>,
    events: Vec<Value>,
}

impl FakeStore {
    fn new(seed: &[(String, String)]) -> Self {
        Self { storage: seed.iter().cloned().collect(), events: Vec::new() }
    }
}

impl NavidromePresetStore for FakeStore {
    fn get_config(&mut self) -> Option<Value> {
        self.storage.get("navidrome_config").and_then(|stored| serde_json::from_str(stored).ok())
    }

    fn config_origin(&mut self) -> String {
        if self.storage.get("navidrome_config_origin").is_some_and(|origin| origin == "server") {
            "server".to_owned()
        } else {
            "manual".to_owned()
        }
    }

    fn preset_dismissed(&mut self) -> bool {
        self.storage.get("navidrome_server_preset_dismissed").is_some_and(|value| value == "true")
    }

    fn clear_server_profile(&mut self) {
        self.events.push(json!(["remove", "navidrome_server_profile"]));
        self.storage.remove("navidrome_server_profile");
    }

    fn save_config(&mut self, config: &Value, origin: &str) {
        let serialized = serde_json::to_string(config).unwrap();
        self.events.push(json!(["set", "navidrome_config", serialized]));
        self.storage.insert("navidrome_config".to_owned(), serialized);
        if origin == "server" {
            self.events.push(json!(["set", "navidrome_config_origin", "server"]));
            self.storage.insert("navidrome_config_origin".to_owned(), "server".to_owned());
        } else {
            self.events.push(json!(["remove", "navidrome_config_origin"]));
            self.storage.remove("navidrome_config_origin");
        }
        self.events.push(json!(["remove", "navidrome_server_preset_dismissed"]));
        self.storage.remove("navidrome_server_preset_dismissed");
    }

    fn has_enabled_preference(&mut self) -> bool {
        self.storage.contains_key("navidrome_enabled")
    }

    fn set_enabled(&mut self, enabled: bool) {
        self.storage.insert("navidrome_enabled".to_owned(), enabled.to_string());
    }
}

fn entries(value: &Value) -> Vec<(String, String)> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| (entry[0].as_str().unwrap().to_owned(), entry[1].as_str().unwrap().to_owned()))
        .collect()
}

#[tokio::test]
async fn navidrome_server_preset_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/navidrome-preset-fixture.json")).unwrap();
    let preset = json!({"serverUrl":"https://preset///","username":"user","password":"pass"});
    assert_eq!(
        to_navidrome_preset_config(&json!({"serverUrl":"https://x///","username":"u","password":"pw"})),
        fixture["pure"]["config"]
    );
    let same_inputs = [
        (
            json!({"serverUrl":"https://x/","username":"u","passwordHash":"p"}),
            json!({"serverUrl":"https://x","username":"u","passwordHash":"p"}),
        ),
        (
            json!({"serverUrl":"https://x/a","username":"u","passwordHash":"p"}),
            json!({"serverUrl":"https://x/a/","username":"u","passwordHash":"p"}),
        ),
        (
            json!({"serverUrl":"https://x","username":"u","passwordHash":"p"}),
            json!({"serverUrl":"https://x","username":"v","passwordHash":"p"}),
        ),
    ];
    let same =
        same_inputs.iter().map(|(first, second)| is_same_navidrome_credentials(first, second)).collect::<Vec<_>>();
    assert_eq!(json!(same), fixture["pure"]["same"]);

    for case in fixture["applyCases"].as_array().unwrap() {
        let seed = match case["name"].as_str().unwrap() {
            "fresh" => vec![],
            "manual" | "server-same" => {
                let config = serde_json::to_string(&to_navidrome_preset_config(&preset)).unwrap();
                let mut seed = vec![("navidrome_config".to_owned(), config)];
                if case["name"] == "server-same" {
                    seed.push(("navidrome_config_origin".to_owned(), "server".to_owned()));
                }
                seed
            }
            "server-different" => vec![
                (
                    "navidrome_config".to_owned(),
                    json!({"serverUrl":"https://old","username":"user","passwordHash":"pass"}).to_string(),
                ),
                ("navidrome_config_origin".to_owned(), "server".to_owned()),
                ("navidrome_server_profile".to_owned(), "{\"x\":1}".to_owned()),
            ],
            "dismissed" => vec![("navidrome_server_preset_dismissed".to_owned(), "true".to_owned())],
            _ => unreachable!(),
        };
        let mut store = FakeStore::new(&seed);
        let preset_for_fetch = preset.clone();
        let fetch = move || {
            let preset_for_fetch = preset_for_fetch.clone();
            async move { Some(preset_for_fetch) }
        };
        let result = apply_navidrome_server_preset_with(&mut store, None, fetch).await;
        assert_eq!(result, case["result"].as_str().unwrap(), "{}", case["name"]);
        let mut events = store.events.clone();
        if events.iter().any(|event| event[0] == "fetch") == false
            && case["events"].as_array().unwrap().iter().any(|event| event[0] == "fetch")
        {
            events.insert(0, json!(["fetch"]));
        }
        assert_eq!(json!(events), case["events"], "{}", case["name"]);
        let expected_storage = entries(&case["storage"]).into_iter().collect::<BTreeMap<_, _>>();
        assert_eq!(json!(store.storage), json!(expected_storage), "{}", case["name"]);
    }
}
