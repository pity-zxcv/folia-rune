use folia_omni::{AudioSourceMetadata,audio_quality_levels_of,handed_out_audio_source,resolve_audio_quality};
use serde_json::{Value,json};
fn strings(values:&[&str])->Vec<String>{values.iter().map(|value|value.to_string()).collect()}
fn norm(value:&Value)->Value{match value{Value::Number(n)=>json!(n.as_f64().unwrap()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),v=>v.clone()}}
#[test]
fn audio_quality_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/audio-quality-fixture.json")).unwrap();
 assert_eq!(json!(audio_quality_levels_of(None)),fixture["unlisted"]["levels"]);
 assert_eq!(resolve_audio_quality(&audio_quality_levels_of(None),"ultra"),fixture["unlisted"]["ultra"]);
 assert_eq!(resolve_audio_quality(&audio_quality_levels_of(None),"lossless"),fixture["unlisted"]["lossless"]);
 assert_eq!(resolve_audio_quality(&audio_quality_levels_of(None),"standard"),fixture["unlisted"]["standard"]);
 let listed_input=strings(&["standard","hires"]);let levels=audio_quality_levels_of(Some(&listed_input));
 assert_eq!(json!(levels),fixture["listed"]["levels"]);
 assert_eq!(resolve_audio_quality(&levels,"ultra"),fixture["listed"]["ultra"]);
 assert_eq!(resolve_audio_quality(&levels,"lossless"),fixture["listed"]["lossless"]);
 assert_eq!(resolve_audio_quality(&levels,"hires"),fixture["listed"]["hires"]);
 let mut metadata=AudioSourceMetadata::new();
 let first=json!({"url":"https://aq-listed/x?q=standard","fetchedAt":1,"quality":"standard","preview":true,"clipStartMs":123});
 let handed=handed_out_audio_source(Some(&listed_input),"standard",&first).unwrap();
 metadata.note(first["url"].as_str().unwrap(),handed);
 assert_eq!(metadata.level_of(first["url"].as_str().unwrap()).map(Value::from).unwrap_or(Value::Null),fixture["first"]["level"]);
 assert_eq!(metadata.is_preview(first["url"].as_str().unwrap()),fixture["first"]["preview"].as_bool().unwrap());
 assert_eq!(norm(&json!(metadata.clip_start_ms(first["url"].as_str().unwrap()))),norm(&fixture["first"]["clip"]));
 assert_eq!(json!(metadata.version()),fixture["first"]["version"]);
 let second=json!({"url":"https://aq-listed/x?q=hires","fetchedAt":1,"quality":"hires","preview":false,"clipStartMs":0});
 let handed=handed_out_audio_source(Some(&listed_input),"hires",&second).unwrap();
 metadata.note(second["url"].as_str().unwrap(),handed);
 assert_eq!(metadata.level_of(second["url"].as_str().unwrap()).map(Value::from).unwrap_or(Value::Null),fixture["second"]["level"]);
 assert_eq!(metadata.is_preview(second["url"].as_str().unwrap()),fixture["second"]["preview"].as_bool().unwrap());
 assert_eq!(norm(&json!(metadata.clip_start_ms(second["url"].as_str().unwrap()))),norm(&fixture["second"]["clip"]));
 assert_eq!(json!(metadata.version()),fixture["second"]["version"]);
 let unlisted_source=json!({"url":"https://aq-unlisted/x?q=high","fetchedAt":1,"quality":"standard"});
 let handed=handed_out_audio_source(None,"high",&unlisted_source).unwrap();
 metadata.note(unlisted_source["url"].as_str().unwrap(),handed);
 assert_eq!(metadata.level_of(unlisted_source["url"].as_str().unwrap()).map(Value::from).unwrap_or(Value::Null),fixture["unlistedMeta"]["level"]);
 assert_eq!(metadata.is_preview(unlisted_source["url"].as_str().unwrap()),fixture["unlistedMeta"]["preview"].as_bool().unwrap());
 assert_eq!(metadata.clip_start_ms("https://unknown/x"),fixture["unknown"]["clip"].as_f64().unwrap());
 assert!(!metadata.is_preview("https://unknown/x"));
 assert!(metadata.level_of("https://unknown/x").is_none());
}
