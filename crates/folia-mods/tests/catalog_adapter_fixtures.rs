use folia_mods::{project_folium_explore_feed, project_folium_explore_section_page, project_folium_songs_shown_as};
use serde_json::{Value, json};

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
fn catalog_adapter_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/catalog-adapter-fixture.json")).expect("fixture");
    let song = json!({"id":"s","title":"Song"});
    let collection = json!({"id":"c","type":"playlist","name":"Collection"});
    let feed = json!({
        "sections":[
            {"id":"sec","title":"Section","items":[
                {"kind":"song","song":song,"wideCoverUrl":"wide","subtitle":"sub"},
                {"kind":"collection","collection":collection,"isMix":true,"wideCoverUrl":"w2"},
                {"kind":"song","song":{"id":"","title":"bad"}},{"kind":"bad"},null
            ],"moreCursor":"more","changesWithRead":true},
            null,
            {"id":7,"title":"","items":[]}
        ],
        "nextCursor":"next","refreshReadsAnew":true
    });
    assert_eq!(normalize_numbers(&project_folium_explore_feed("host",&feed,now)), fixture["feed"]);
    let section = json!({"items":[{"kind":"song","song":song},null],"moreCursor":"m2"});
    assert_eq!(normalize_numbers(&project_folium_explore_section_page("host",&section)), fixture["section"]);
    let shown = json!({"a":song,"gone":null,"bad":{"id":"","title":"bad"},"none":null});
    assert_eq!(normalize_numbers(&project_folium_songs_shown_as("host",&shown)), fixture["shown"]);
}
