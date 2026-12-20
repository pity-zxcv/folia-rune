use folia_omni::describe_system_check;
use serde_json::{Value, json};

fn translate(key: &str, params: Value) -> String {
    let mut object = serde_json::Map::new();
    object.insert("key".to_owned(), json!(key));
    if !params.as_object().is_some_and(|params| params.is_empty()) {
        object.insert("params".to_owned(), params);
    }
    serde_json::to_string(&Value::Object(object)).unwrap()
}

#[test]
fn describe_system_check_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/hifi-systemcheck-fixture.json")).unwrap();
    for (index, row) in fixture["cases"].as_array().unwrap().iter().enumerate() {
        assert_eq!(
            describe_system_check(&row["check"], &row["path"], &translate),
            row["out"].as_str().unwrap(),
            "case {index}"
        );
    }
}
