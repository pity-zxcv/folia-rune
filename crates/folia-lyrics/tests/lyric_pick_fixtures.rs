use folia_lyrics::{local_song_match_failure_key,pick_navidrome_result,pick_online_result};
use serde_json::{Value,json};
#[test]
fn lyric_match_pickers_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/lyric-pick-fixture.json")).unwrap();
 let results=vec![json!({"id":1,"name":"Alpha"}),json!({"id":2,"name":"beta"}),json!({"id":3,"name":"Beta"})];
 for((i,name),want)in ["beta","BETA","missing","alpha"].iter().enumerate().zip(f["navidrome"].as_array().unwrap()){assert_eq!(pick_navidrome_result(&results,name).and_then(|x|x.get("id")).cloned().unwrap_or(Value::Null),*want,"{i}")}
 assert!(pick_navidrome_result(&[],"x").is_none());
 assert_eq!(pick_online_result(&results).and_then(|x|x.get("id")).cloned().unwrap_or(Value::Null),f["online"]);
 assert!(pick_online_result(&[]).is_none());
 let cases=vec![json!({"partialLyricsFailure":true,"coverAttempted":true,"coverCached":false}),json!({"partialLyricsFailure":false,"coverAttempted":true,"coverCached":false}),json!({"partialLyricsFailure":false,"coverAttempted":false,"coverCached":false}),json!({"partialLyricsFailure":false,"coverAttempted":true,"coverCached":true}),json!({})];
 for(input,want)in cases.iter().zip(f["failureKeys"].as_array().unwrap()){assert_eq!(local_song_match_failure_key(input).map(Value::from).unwrap_or(Value::Null),*want)}
}
