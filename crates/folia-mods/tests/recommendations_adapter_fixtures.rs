use folia_mods::{project_folium_daily_style_groups, project_folium_daily_style_songs, project_folium_dislike_answer, project_folium_fm_catalog, project_folium_history_dates, project_folium_history_entries, project_folium_recommendation_preferences, project_folium_save_preferences_answer};
use serde_json::{Value, json};

fn key(value: &Value, _: &str) -> Option<String> { value.as_str().filter(|value| !value.is_empty()).map(|value| format!("key:{value}")) }
fn now(value: &Value, _: &str) -> String { value.as_str().map(|value| format!("now:{value}")).unwrap_or_default() }
fn normalize_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => number.as_f64().and_then(|number| (number.fract() == 0.0).then(|| Value::from(number as i64))).unwrap_or_else(|| value.clone()),
        Value::Array(items) => Value::Array(items.iter().map(normalize_numbers).collect()),
        Value::Object(object) => Value::Object(object.iter().map(|(key, value)| (key.clone(), normalize_numbers(value))).collect()),
        _ => value.clone(),
    }
}

#[test]
fn recommendations_adapter_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/recommendations-adapter-fixture.json")).expect("fixture");
    let song = json!({"id":"s","title":"Song"});
    let fm = json!({"name":"Catalog","modes":[{"id":"DEFAULT","label":"Default","keywords":["a",2,""]},{"id":"BAD","label":"Bad"},null],"scenes":[{"id":"drive","category":"cat","label":"Drive","keywords":["road"]},null],"categories":[{"id":"cat","label":"Category"},null]});
    assert_eq!(project_folium_fm_catalog(&fm,key,now),fixture["fmCatalog"]);
    let entries=json!([{"id":"h","label":"History","data":{"x":1}},{"id":2,"label":3},null]);
    assert_eq!(json!(project_folium_history_entries(&entries)),fixture["historyEntries"]);
    assert_eq!(json!(project_folium_history_dates(&json!(["2024-01-01",2,"",null]))),fixture["historyDates"]);
    assert_eq!(normalize_numbers(&project_folium_dislike_answer("host",&json!({"replacement":song,"limitReached":true,"removed":false,"extra":1}))),fixture["dislike"]);
    let groups=json!([{"id":"g","name":"Group","tags":[{"id":"t","name":"Tag"},null,{"id":2}]},null]);
    assert_eq!(json!(project_folium_daily_style_groups(&groups)),fixture["dailyGroups"]);
    let daily=json!({"songs":[song,null],"selection":{"groupId":"g","tagIds":["a",2,null]}});
    assert_eq!(normalize_numbers(&project_folium_daily_style_songs("host",&daily)),fixture["dailySongs"]);
    let prefs=json!({"items":[
        {"kind":"choice","key":"c","label":"Choice","options":[{"value":"a","label":"A"},null],"value":"a","defaultValue":"b"},
        {"kind":"ratio","key":"r","label":"Ratio","min":0,"max":10,"defaultValue":5,"snapWithin":0.5,"value":7},
        {"kind":"ratio","key":"bad","label":"Bad","min":0,"max":10,"defaultValue":5},
        {"kind":"bad"},null
    ],"note":"Note"});
    assert_eq!(normalize_numbers(&project_folium_recommendation_preferences(&prefs,key,now)),fixture["preferences"]);
    assert_eq!(project_folium_save_preferences_answer(&json!({"confirmed":true})),fixture["saved"]);
}
