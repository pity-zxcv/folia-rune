use folia_mods::{folium_alternate_artist_name, folium_artist_aliases, folium_chorus_ranges, folium_prefers_own_word_by_word, folium_search_alias};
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
fn lyrics_adapter_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/lyrics-adapter-fixture.json")).expect("fixture");
    let chorus_input = json!([
        {"startTime":1,"endTime":2},{"startTime":0,"endTime":0},{"startTime":3,"endTime":2},
        {"startTime":-1,"endTime":2},{"startTime":"1","endTime":2},null,{"startTime":4,"endTime":9,"extra":true}
    ]);
    assert_eq!(normalize_numbers(&json!(folium_chorus_ranges(&chorus_input))), fixture["chorus"]);
    let song = json!({"id":"s"});
    assert_eq!(folium_search_alias(&song,&json!({"title":"T","artist":"A","album":"Al","extra":1})).unwrap(), fixture["searchAlias"]);
    assert_eq!(json!(folium_search_alias(&song,&Value::Null)), fixture["searchAliasNull"]);
    assert_eq!(json!(folium_alternate_artist_name(&json!("Alt"))), fixture["alternate"]);
    assert_eq!(json!(folium_alternate_artist_name(&json!(""))), fixture["alternateEmpty"]);
    let long = "x".repeat(101);
    let answer = json!({"a1":[" One ","Two","One","",null,long,"3","4","5","6","7","8","9"],"2":["num"],"unknown":["drop"],"bad":"x","empty":[]});
    let songs = vec![
        json!({"artists":[{"id":"a1"},{"id":2},{"id":""},{"id":"a1"}]}),
        json!({"artists":[{"id":"missing"}]}),
    ];
    assert_eq!(folium_artist_aliases(&answer,&songs), fixture["artistAliases"]);
    assert_eq!(folium_artist_aliases(&Value::Null,&songs), fixture["artistAliasesEmpty"]);
    assert_eq!(json!(folium_prefers_own_word_by_word(&json!({}))), fixture["prefersOwnWordByWord"]);
    assert_eq!(json!(folium_prefers_own_word_by_word(&json!({"prefersOwnWordByWord":true}))), fixture["prefersTrue"]);
}
