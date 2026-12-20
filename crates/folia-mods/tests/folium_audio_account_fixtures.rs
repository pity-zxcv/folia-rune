use folia_mods::{
    folium_account_get_state, folium_audio_bands, folium_audio_power, folium_audio_spectrum, read_folium_account_state,
};
use serde_json::{Value, json};

fn normalize_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => number
            .as_f64()
            .and_then(|number| (number.fract() == 0.0).then(|| Value::from(number as i64)))
            .unwrap_or_else(|| value.clone()),
        Value::Array(items) => Value::Array(items.iter().map(normalize_numbers).collect()),
        Value::Object(object) => Value::Object(object.iter().map(|(key, value)| (key.clone(), normalize_numbers(value))).collect()),
        _ => value.clone(),
    }
}

fn audio_read(source: Value) -> Value {
    json!({"power":folium_audio_power(&source),"bands":folium_audio_bands(&source),"spectrum":folium_audio_spectrum(&source)})
}

fn account_call(
    context: &str,
    source: Option<&dyn Fn(Option<&str>) -> Option<Value>>,
    provider_id: Option<Value>,
) -> Value {
    match folium_account_get_state(context, source, provider_id.as_ref()) {
        Ok(value) => json!({"value":value}),
        Err(message) => json!({"thrown":message}),
    }
}

#[test]
fn folium_audio_and_account_match_upstream_fixture() {
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/folium-audio-account-fixture.json")).expect("fixture");
    let audio = vec![
        audio_read(json!({})),
        audio_read(
            json!({"audioPower":0,"audioBands":{"bass":0,"lowMid":1,"mid":127.5,"vocal":255,"treble":999,"spectrum":[1,2]}}),
        ),
        audio_read(
            json!({"audioPower":0.5,"audioBands":{"bass":0.4,"lowMid":-1,"mid":null,"vocal":null,"treble":2,"spectrum":[]}}),
        ),
        audio_read(
            json!({"audioPower":"x","audioBands":{"bass":"x","lowMid":null,"mid":null,"vocal":1,"treble":1.0001,"spectrum":null}}),
        ),
    ];
    assert_eq!(normalize_numbers(&json!(audio)), normalize_numbers(&fixture["audio"]));

    let source_impl = |provider_id: Option<&str>| {
        if provider_id == Some("bad") {
            None
        } else {
            Some(json!({"signedIn":true,"user":{"id":"u"},"providerId":provider_id.unwrap_or("active")}))
        }
    };
    let no_source: Option<&dyn Fn(Option<&str>) -> Option<Value>> = None;
    let source: Option<&dyn Fn(Option<&str>) -> Option<Value>> = Some(&source_impl);
    let account = json!([
        [
            "no-source-read",
            read_folium_account_state(no_source, Some("netease")),
            account_call("main", no_source, Some(json!("netease")))
        ],
        [
            "main",
            read_folium_account_state(source, None),
            read_folium_account_state(source, Some("bad")),
            account_call("main", source, None),
            account_call("main", source, Some(json!(3)))
        ],
        ["export", account_call("export", source, None), account_call("settingsPanel", source, None)],
        ["removed", read_folium_account_state(no_source, None), account_call("main", no_source, None)],
    ]);
    assert_eq!(normalize_numbers(&account), normalize_numbers(&fixture["account"]));
}
