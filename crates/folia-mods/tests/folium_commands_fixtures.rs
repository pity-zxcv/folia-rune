use folia_mods::{
    FoliumCommandRunState, FoliumCommandStateStore, FoliumRegistryEntry, merge_folium_param_values,
    run_folium_command, summarize_folium_command_result, validate_folium_command,
};
use serde_json::{json, Value};

#[test]
fn folium_commands_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/folium-commands-fixture.json")).expect("fixture");
    let summaries: Vec<Value> = [Value::Null,Value::Null,json!("txt"),json!({"outputPath":"out","warnings":["a",2,"b"]}),json!({"message":"msg","warnings":"bad"}),json!({"x":1}),json!({"long":"x".repeat(300)})].iter().map(summarize_folium_command_result).collect();
    assert_eq!(json!(summaries), fixture["summaries"]);
    let schema = vec![json!({"key":"n","type":"number","min":1,"max":3}),json!({"key":"t","type":"text"})];
    assert_eq!(merge_folium_param_values(&schema,Some(&json!({"n":9,"t":"x"}))), fixture["merged"]);

    let validation: Value = serde_json::from_str(include_str!("fixtures/folium-commandval-fixture.json")).expect("validation fixture");
    let mut warnings = Vec::new();
    let valid = validate_folium_command(&json!({"id":"one","params":[{"key":"n","type":"number","min":9,"max":1}],"globalShortcut":true}), "tm", "tm:one", true, |warning| warnings.push(warning)).expect("valid");
    assert_eq!(valid, validation[0][2]);
    let second = validate_folium_command(&json!({"id":"two","params":[{"key":"n","type":"number"}],"globalShortcut":true}), "tm", "tm:two", true, |warning| warnings.push(warning)).expect("valid");
    assert_eq!(second, validation[1][2]);
    assert_eq!(validate_folium_command(&json!({"id":"three"}), "tm", "tm:three", false, |_| {}).expect_err("no run"), validation[2][2]);
    assert_eq!(json!(warnings), validation[4][1]);
}

#[test]
fn folium_command_state_transitions() {
    let entry = FoliumRegistryEntry {
        id: "m:c".to_owned(), mod_id: "m".to_owned(), name: "c".to_owned(),
        def: json!({"def":{"id":"c","params":[{"key":"n","type":"number","min":1,"max":3}]},"params":[{"key":"n","type":"number","label":{},"min":1,"max":3}],"globalShortcut":false}),
    };
    let mut store = FoliumCommandStateStore::default();
    let result = run_folium_command(&entry, &json!({"n":9}), &mut store, |args| Ok(json!({"message":"done","input":args["values"]["n"]})));
    assert_eq!(result["ok"], true);
    assert_eq!(result["result"]["input"], 3);
    assert_eq!(store.by_id["m:c"], FoliumCommandRunState { running:false,last_error:None,last_result:Some(json!({"summary":"done","warnings":[]})) });
    let failed = run_folium_command(&entry, &json!({}), &mut store, |_| Err("boom".to_owned()));
    assert_eq!(failed, json!({"ok":false,"error":"boom"}));
    assert_eq!(store.by_id["m:c"].last_error.as_deref(), Some("boom"));
}
