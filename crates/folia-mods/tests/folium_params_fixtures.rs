use folia_mods::{
    coerce_folium_param_value, filter_folium_param_patch, format_folium_param_number, is_folium_secret_param,
    merge_folium_param_values, resolve_folium_label, resolve_folium_param_default, resolve_folium_param_step,
    resolve_folium_select_display_value, sanitize_folium_params,
};
use serde_json::{json, Value};

fn schema_input() -> Value {
    json!([
        {"key":"n","type":"number","defaultValue":5,"min":10,"max":2,"step":0.5,"label":{"en":"N"},"description":["x"],"group":{"en":"G"},"placeholder":"p"},
        {"key":"b","type":"boolean"},
        {"key":"t","type":"text","defaultValue":"x"},
        {"key":"c","type":"color","defaultValue":"#A1B2C3"},
        {"key":"s","type":"select","defaultValue":"two","options":[{"value":"one","label":{"en":"One"}},{"value":"two"},{"value":3},null]},
        {"key":"secret","type":"secret","defaultValue":"x"},
        {"key":"secret","type":"secret"},
        null,
        {"type":"number"},
        {"key":"n","type":"number"},
        {"key":"bad","type":"bad"},
        {"key":"nd","type":"number","defaultValue":null},
        {"key":"bd","type":"boolean","defaultValue":1},
        {"key":"cd","type":"color","defaultValue":"red"},
        {"key":"empty","type":"select","options":[]}
    ])
}

fn as_nullable(value: Option<Value>) -> Value { value.unwrap_or(Value::Null) }

#[test]
fn folium_params_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/folium-params-fixture.json")).expect("fixture");
    let mut reports = Vec::new();
    let sanitized = sanitize_folium_params(&schema_input(), false, |where_, reason| reports.push(json!(["mod",where_,reason])));
    let secret_san = sanitize_folium_params(&schema_input(), true, |where_, reason| reports.push(json!(["mod",where_,reason])));
    assert_eq!(json!(reports), fixture["reports"]);
    assert_eq!(json!(sanitized), fixture["sanitized"]);
    assert_eq!(json!(secret_san), fixture["secretSan"]);

    let schema = sanitize_folium_params(&schema_input(), false, |_, _| {});
    let defaults: Vec<Value> = schema.iter().map(|param| json!([param["key"],resolve_folium_param_default(param)])).collect();
    assert_eq!(json!(defaults), fixture["defaults"]);
    let mut coerced = Vec::new();
    for param in &schema {
        let type_ = param["type"].as_str().expect("type");
        let valid = match type_ {
            "number" => json!(99), "boolean" => json!(true), "select" => json!("one"), "color" => json!("#FFAA00"), _ => json!("text"),
        };
        let invalid = match type_ {
            "number" => Value::Null, "boolean" => json!(1), "select" => json!("bad"), "color" => json!("red"), _ => json!(2),
        };
        coerced.push(json!([param["key"],"valid",as_nullable(coerce_folium_param_value(param,&valid))]));
        coerced.push(json!([param["key"],"invalid",as_nullable(coerce_folium_param_value(param,&invalid))]));
    }
    assert_eq!(json!(coerced), fixture["coerce"]);
    assert_eq!(filter_folium_param_patch(&schema,&json!({"n":-99,"b":true,"t":"ok","c":"#FF00AA","s":"one","secret":"x","extra":"x"})), fixture["filtered"]);
    assert_eq!(merge_folium_param_values(&schema,Some(&json!({"n":-99,"b":true,"t":"ok","c":"#FF00AA","s":"bad","secret":"x","extra":"x"}))), fixture["merged"]);
    let steps: Vec<Value> = [json!({}),json!({"step":2,"min":0,"max":99.9}),json!({"min":0,"max":100}),json!({"min":0.5,"max":3}),json!({"min":0,"max":99.9}),json!({"min":0.5})].iter().map(resolve_folium_param_step).map(|step| if step.fract()==0.0 { json!(step as i64) } else { json!(step) }).collect();
    assert_eq!(json!(steps), fixture["steps"]);
    let formats: Vec<String> = [-101.5,-10.25,-1.234,0.0,1.234,10.25,99.99,100.4].into_iter().map(format_folium_param_number).collect();
    assert_eq!(json!(formats), fixture["formats"]);
    let select = schema.iter().find(|param| param["key"] == "s").expect("select");
    let selects = vec![
        resolve_folium_select_display_value(select,&json!("one")),
        resolve_folium_select_display_value(select,&json!("bad")),
        resolve_folium_select_display_value(&json!({"defaultValue":"two","options":[{"value":"two"}]}),&json!(2)),
        resolve_folium_select_display_value(&json!({"options":[]}),&json!("x")),
    ];
    assert_eq!(json!(selects), fixture["selects"]);
    let label = vec![
        resolve_folium_label(Some(&json!({"zh-CN":"中","en":"E"})),"en","F"),
        resolve_folium_label(Some(&json!({"zh-CN":"中","en":"E"})),"in","F"),
        resolve_folium_label(Some(&json!({"vi":"V"})),"in","F"),
        resolve_folium_label(None,"en","F"),
    ];
    assert_eq!(json!(label), fixture["label"]);
    assert_eq!(json!([is_folium_secret_param(&json!({"type":"secret"})),is_folium_secret_param(&json!({"type":"text"}))]), fixture["secret"]);
}
