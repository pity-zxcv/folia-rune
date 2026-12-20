use folia_visualizer::url_background::{
    merge_url_background_list, normalize_url, sanitize_item, sanitize_list, UrlBackgroundItem,
};

fn json_to_toml(value: &serde_json::Value) -> toml::Value {
    match value {
        serde_json::Value::Null => toml::Value::String(String::new()),
        serde_json::Value::Bool(value) => toml::Value::Boolean(*value),
        serde_json::Value::Number(value) => {
            if let Some(value) = value.as_i64() {
                toml::Value::Integer(value)
            } else {
                toml::Value::Float(value.as_f64().unwrap())
            }
        }
        serde_json::Value::String(value) => toml::Value::String(value.clone()),
        serde_json::Value::Array(values) => toml::Value::Array(values.iter().map(json_to_toml).collect()),
        serde_json::Value::Object(values) => toml::Value::Table(
            values.iter().map(|(key, value)| (key.clone(), json_to_toml(value))).collect(),
        ),
    }
}

fn item_json(item: &UrlBackgroundItem) -> serde_json::Value {
    serde_json::json!({"id": item.id, "url": item.url, "note": item.note})
}

fn items_json(items: &[UrlBackgroundItem]) -> serde_json::Value {
    serde_json::Value::Array(items.iter().map(item_json).collect())
}

fn item_out(value: Option<UrlBackgroundItem>) -> serde_json::Value {
    value.as_ref().map_or(serde_json::Value::Null, item_json)
}

#[test]
fn url_background_rules_match_upstream_fixture() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!("fixtures/url-background-fixture.json")).unwrap();

    for case in fixture["normalized"].as_array().unwrap() {
        assert_eq!(
            normalize_url(case["input"].as_str().unwrap()),
            case["output"].as_str().map(str::to_owned),
            "normalize {}",
            case["input"]
        );
    }

    for case in fixture["items"].as_array().unwrap() {
        let input = json_to_toml(&case["input"]);
        assert_eq!(item_out(sanitize_item(&input)), case["output"], "sanitize {}", case["input"]);
    }

    let list_input = fixture["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| json_to_toml(&case["input"]))
        .chain([
            json_to_toml(&serde_json::json!({"id":"one","url":"duplicate.example"})),
            json_to_toml(&serde_json::json!({"id":" one ","url":"spaces-are-a-different-id.example"})),
        ])
        .map(|value| sanitize_item(&value))
        .flatten()
        .collect();
    assert_eq!(items_json(&sanitize_list(list_input)), fixture["list"]);

    let current = vec![
        UrlBackgroundItem { id: "keep".into(), url: "https://keep.example/".into(), note: "Keep".into() },
        UrlBackgroundItem { id: "replace".into(), url: "https://old.example/".into(), note: "Old".into() },
    ];
    let incoming = json_to_toml(&serde_json::json!([
        {"id":"replace","url":"new.example/path","note":" New "},
        {"id":"new","url":"example.com/new"},
        {"id":"invalid","url":"ftp://example.com"},
    ]));
    assert_eq!(items_json(&merge_url_background_list(&current, Some(&incoming))), fixture["merge"]);
    assert_eq!(items_json(&merge_url_background_list(&current, Some(&toml::Value::String("bad".into())))), fixture["mergeNonArray"]);
}
