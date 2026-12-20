use folia_mods::{to_fallback_song,to_host_fallback_song,to_provider_result};
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
#[test]
fn fallback_conversion_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/fallback-convert-fixture.json")).unwrap();
 let source=json!({"id":"m1","title":"Song","artists":[{"id":"ar","name":"Artist"}],"album":{"id":"al","name":"Album","coverUrl":"cover"},"durationMs":1234,"pureMusic":false,"video":false,"kind":"song","lyricIds":{"qq":"qid"},"data":{"x":1},"publicId":"pub"});
 let host=to_host_fallback_song("qq",&source);assert_eq!(host,row(&f,"hostSong")["out"]);
 assert_eq!(to_fallback_song(&host),row(&f,"fallbackSong")["out"]);
 assert_eq!(to_provider_result(&Value::Null),row(&f,"nullLyrics")["out"]);
 assert_eq!(to_provider_result(&json!({"isPureMusic":true})),row(&f,"pureMusic")["out"]);
}
