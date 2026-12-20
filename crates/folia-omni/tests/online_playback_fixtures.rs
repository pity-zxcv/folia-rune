use folia_omni::apply_online_audio_source_metadata;
use serde_json::{Value,json};
#[test]
fn online_audio_source_metadata_merge_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/onlineplayback-fixture.json")).unwrap();
 let row=|label:&str|f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap();
 let song=json!({"id":1,"name":"Song","replayGain":{"trackGain":-3,"albumGain":-5,"peak":0.8}});
 assert_eq!(apply_online_audio_source_metadata(&song,Some(&json!({"trackGain":-7,"trackPeak":0.9}))),row("merge")["out"]);
 assert_eq!(apply_online_audio_source_metadata(&song,None),row("undefined")["out"]);
}
