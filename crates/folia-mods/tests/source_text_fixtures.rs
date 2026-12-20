use folia_mods::{FoliumSourceTextBook, folium_mod_text_namespace, is_folium_text};
use serde_json::{json, Value};
use std::collections::HashMap;

fn translate(key: &str, book_resources: &HashMap<String, String>) -> String {
    if key == "folium-mod/demo:plain" { return "Plain".to_owned(); }
    if let Some((ns, name)) = key.split_once(':') {
        if ns == "folium-source/src" {
            let text = book_resources.get(name).cloned().unwrap_or_default();
            if text == "$t(folium-mod/demo:hello, {\"name\":\"世界\"})" { return "Hello 世界".to_owned(); }
            return text;
        }
    }
    key.to_owned()
}

#[test]
fn source_text_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/source-text-fixture.json")).expect("fixture");
    assert_eq!(folium_mod_text_namespace("demo"), fixture["modNs"]);
    let label = json!({"zh-CN":"标签","en":"Label"});
    let keyed = json!({"i18nKey":"hello","params":{"name":"世界"}});
    let predicates: Vec<Value> = vec![json!("x"),Value::Null,json!(""),json!({}),label.clone(),keyed.clone(),json!([]),json!(2)];
    for (actual, expected) in predicates.iter().zip(fixture["predicates"].as_array().expect("predicates")) {
        assert_eq!(is_folium_text(actual), expected[1]);
    }
    let mut book = FoliumSourceTextBook::new("demo", "src", &["en","zh-CN","zh-TW","in","vi","cimode"]);
    assert_eq!(book.namespace, fixture["namespace"]);
    let string = book.key(&json!("hello"), "f", 0).expect("key");
    let repeat = book.key(&json!("hello"), "f", 0).expect("key");
    let other = book.key(&json!("other"), "f", 0).expect("key");
    let label_key = book.key(&label, "f", 10).expect("key");
    let label_repeat = book.key(&label, "f", 10).expect("key");
    let keyed_key = book.key(&keyed, "f", 11).expect("key");
    let keyed_repeat = book.key(&keyed, "f", 11).expect("key");
    let plain_key = book.key(&json!({"i18nKey":"plain"}), "f", 12).expect("key");
    let keys = json!({
        "none":[book.key(&Value::Null,"f",0).expect("key"),book.key(&json!(""),"f",0).expect("key"),book.key(&Value::Null,"f",0).expect("key")],
        "string":string,"repeat":repeat,"other":other,"label":label_key,"labelRepeat":label_repeat,"keyed":keyed_key,"keyedRepeat":keyed_repeat,"plainKey":plain_key,
    });
    for key in ["none","string","repeat","other","label","labelRepeat","keyed","keyedRepeat","plainKey"] {
        assert_eq!(keys[key], fixture["keys"][key], "{key}");
    }
    let resources = book.resources_for_language("en");
    let expected_resources: HashMap<String,String> = serde_json::from_value(fixture["resources"].clone()).expect("resources");
    assert_eq!(resources, expected_resources);
    let now_string = book.now_with(&json!("hello"), "f", 0, |key| translate(key, &resources)).expect("now");
    let now_label = book.now_with(&label, "f", 10, |key| translate(key, &resources)).expect("now");
    let now_keyed = book.now_with(&keyed, "f", 11, |key| translate(key, &resources)).expect("now");
    let now_none = book.now_with(&Value::Null, "f", 0, |key| translate(key, &resources)).expect("now");
    assert_eq!(now_string, fixture["keys"]["nowString"]);
    assert_eq!(now_label, fixture["keys"]["nowLabel"]);
    assert_eq!(now_keyed, fixture["keys"]["nowKeyed"]);
    assert_eq!(now_none, fixture["keys"]["nowNone"]);
    assert_eq!(book.key(&json!(2), "fieldX", 0).expect_err("error"), fixture["errors"][0]["error"]);
    assert_eq!(book.key(&json!({"bad":1}), "fieldX", 13).expect_err("error"), fixture["errors"][1]["error"]);
}
