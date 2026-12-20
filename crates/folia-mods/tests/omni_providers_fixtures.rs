use folia_mods::{folium_legacy_provider_capabilities, folium_legacy_to_unified_song, normalize_folium_legacy_provider_song, project_folium_legacy_audio_source, project_folium_legacy_search_page, resolve_folium_legacy_lyrics_answer, validate_folium_omni_provider_definition};
use serde_json::{Value, json};

fn normalize_numbers(value:&Value)->Value{
 match value{Value::Number(n)=>n.as_f64().and_then(|n|(n.fract()==0.0).then(||Value::from(n as i64))).unwrap_or_else(||value.clone()),Value::Array(a)=>Value::Array(a.iter().map(normalize_numbers).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),normalize_numbers(v))).collect()),_=>value.clone()}
}

#[test]
fn omni_providers_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/omni-providers-fixture.json")).expect("fixture");
 assert_eq!(json!(validate_folium_omni_provider_definition(&json!({"id":"none","displayName":"None"})).unwrap_err()),fixture["invalid"]);
 assert_eq!(folium_legacy_provider_capabilities(true,true,true,true),fixture["capabilities"]);
 let provider="folium.fixturemod.test";
 let song=json!({"id":"s","title":"Song","artists":["A","B"],"album":"Album","coverUrl":"cover","durationMs":123});
 assert_eq!(normalize_numbers(&folium_legacy_to_unified_song(provider,&song)),fixture["normalizeDto"]);
 let already=json!({"id":"s","sourceRef":{"kind":"online","providerId":provider,"mediaId":"s"}});
 assert_eq!(normalize_folium_legacy_provider_song(provider,&already).unwrap(),fixture["normalizeAlready"]);
 assert_eq!(normalize_numbers(&normalize_folium_legacy_provider_song(provider,&song).unwrap()),fixture["normalizeDto"]);
 assert_eq!(normalize_numbers(&normalize_folium_legacy_provider_song(provider,&json!({"id":"","title":"bad"})).unwrap()),fixture["search"]["items"][1]);
 let page=json!({"items":[song,{"id":"","title":"bad"},null,{"id":"x","title":"X"}],"hasMore":true,"total":9});
 assert_eq!(normalize_numbers(&project_folium_legacy_search_page(provider,&page,20.0)),fixture["search"]);
 assert_eq!(normalize_numbers(&folium_legacy_to_unified_song(provider,&song)),fixture["detail"]);
 assert_eq!(normalize_numbers(&project_folium_legacy_audio_source(&json!({"url":"https://x/high","expiresAt":5}),"ultra",1700000000000.0).unwrap()),fixture["audioUltra"]);
 assert_eq!(resolve_folium_legacy_lyrics_answer(&Value::Null),fixture["lyrics"]);
}
