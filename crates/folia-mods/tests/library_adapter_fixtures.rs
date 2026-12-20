use folia_mods::{folium_create_playlist_result, project_folium_are_songs_liked, project_folium_cloud_collection, project_folium_liked_song_count, project_folium_liked_song_ids, project_folium_rank_collections, source_adapter_collection, to_host_page};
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
fn library_adapter_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/library-adapter-fixture.json")).expect("fixture");
    let collection = json!({"id":"c","type":"playlist","name":"Collection"});
    let page = json!({"items":[collection],"total":1});
    assert_eq!(normalize_numbers(&to_host_page(&page,0.0,|value|source_adapter_collection("host",value))),fixture["playlists"]);
    assert_eq!(normalize_numbers(&to_host_page(&page,0.0,|value|source_adapter_collection("host",value))),fixture["albums"]);
    assert_eq!(project_folium_liked_song_ids(&json!({"ids":["a",2,"",null],"whole":true})),fixture["likedIds"]);
    assert_eq!(normalize_numbers(&project_folium_liked_song_count(&json!(7))),fixture["likedCount"]);
    assert_eq!(project_folium_are_songs_liked(&json!({"a":true,"b":false,"c":"yes","d":1})),fixture["areLiked"]);
    assert_eq!(project_folium_cloud_collection("host",&collection),fixture["cloud"]);
    assert_eq!(json!(project_folium_rank_collections("host",&json!([collection,null,{"name":"bad"}]))),fixture["rankCollections"]);
    assert_eq!(project_folium_liked_song_ids(&Value::Null),fixture["sparseLikedIds"]);
    assert_eq!(project_folium_liked_song_count(&json!("x")),fixture["sparseCount"]);
    assert_eq!(project_folium_are_songs_liked(&Value::Null),fixture["sparseAreLiked"]);
    assert_eq!(folium_create_playlist_result("host",&Value::Null).unwrap_err(),fixture["createInvalid"]);
    assert_eq!(folium_create_playlist_result("host",&collection).unwrap(),fixture["createValid"]);
}
