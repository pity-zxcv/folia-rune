use folia_mods::{source_adapter_collections, source_adapter_key, source_adapter_label_of, source_adapter_now, source_adapter_songs, source_finite, source_last_of_with_identity, source_list, source_optional_text, source_record, source_text_value};
use serde_json::{Value, json};

fn normalize_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => number.as_f64().and_then(|number| (number.fract() == 0.0).then(|| Value::from(number as i64))).unwrap_or_else(|| value.clone()),
        Value::Array(items) => Value::Array(items.iter().map(normalize_numbers).collect()),
        Value::Object(object) => Value::Object(object.iter().map(|(key, value)| (key.clone(), normalize_numbers(value))).collect()),
        _ => value.clone(),
    }
}

#[test]
fn source_kit_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/source-kit-fixture.json")).expect("fixture");
    let record_values = [json!({}), json!([]), Value::Null, json!("x"), json!(1), json!({"a":1})];
    assert_eq!(json!(record_values.iter().map(source_record).collect::<Vec<_>>()), fixture["record"]);
    let text_values = [json!("x"),json!(""),json!(0),json!(-1.5),Value::Null,Value::Null,Value::Null,json!(true),json!({})];
    assert_eq!(json!(text_values.iter().map(source_text_value).collect::<Vec<_>>()), fixture["text"]);
    let optional_values = [json!("x"),json!(""),json!(0),Value::Null];
    assert_eq!(json!(optional_values.iter().map(|v|source_optional_text(v)).collect::<Vec<_>>()), fixture["optionalText"]);
    let finite_values = [json!(0),json!(-1.5),Value::Null,Value::Null,json!("1"),Value::Null];
    let finite_out = finite_values.iter().map(|v| source_finite(v).map(|n| if n.fract()==0.0 { json!(n as i64) } else { json!(n) })).collect::<Vec<_>>();
    assert_eq!(json!(finite_out), fixture["finite"]);
    let list_values = [json!([1,"x"]),Value::Null,json!({}),json!("ab")];
    assert_eq!(json!(list_values.iter().map(|v|source_list(v)).collect::<Vec<_>>()), fixture["list"]);

    let mut calls = 0u64;
    let mut memo = source_last_of_with_identity(move |value| { calls += 1; json!({"copy":value,"n":calls}) });
    let original = json!({"a":1});
    let ns: Vec<u64> = [memo(1,&original),memo(1,&original),memo(2,&json!({"a":1})),memo(1,&original)].iter().map(|v|v["n"].as_u64().unwrap()).collect();
    assert_eq!(json!(ns), fixture["lastOf"]);

    let song = json!({"id":"s","title":"Title"});
    let songs = json!([song,{"id":"","title":"Bad"},null,{"id":"x"},song]);
    assert_eq!(normalize_numbers(&json!(source_adapter_songs("host", &songs))), fixture["songs"]);
    let collection = json!({"id":"c","type":"playlist","name":"Collection","songs":[]});
    let collections = json!([collection,{"name":"No id"},null,collection]);
    assert_eq!(json!(source_adapter_collections("host", &collections)), fixture["collections"]);

    let key = |value: &Value, _: &str| value.as_str().filter(|value| !value.is_empty()).map(|value| format!("key:{value}"));
    let now = |value: &Value, _: &str| value.as_str().map(|value| format!("now:{value}")).unwrap_or_default();
    let keys = [json!("Hello"),json!(""),json!({})].iter().map(|v|source_adapter_key(v,"f",v.is_string(),key)).collect::<Vec<_>>();
    assert_eq!(json!(keys), fixture["key"]);
    let labels = [json!("Hello"),json!(""),json!({})].iter().map(|v|source_adapter_label_of(v,"f",v.is_string(),key,now)).collect::<Vec<_>>();
    assert_eq!(json!(labels), fixture["labelOf"]);
    let nows = [json!("Hello"),json!(""),json!({})].iter().map(|v|source_adapter_now(v,"f",v.is_string(),now)).collect::<Vec<_>>();
    assert_eq!(json!(nows), fixture["now"]);
}
