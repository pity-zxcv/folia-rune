use folia_mods::{transform_omni_audio_source, transformed_lyrics_lines_accepted, validate_omni_hook_type};
use serde_json::{Value,json};

#[test]
fn omni_audio_hook_transform_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/omni-hooks-fixture.json")).unwrap();
 let source=json!({"url":"https://old.test/x","quality":"high","preview":true,"fetchedAt":1,"extra":"x"});
 assert_eq!(transform_omni_audio_source(Some(&source),&json!("https://old.test/x"),123456789),fixture["unchanged"]["out"]);
 assert_eq!(transform_omni_audio_source(Some(&source),&json!("https://new.test/y"),123456789),fixture["replaced"]["out"]);
 let plain=json!({"url":"https://old.test/x","fetchedAt":1});
 assert_eq!(transform_omni_audio_source(Some(&plain),&json!("http://new.test/y"),123456789),fixture["replacedHttp"]["out"]);
 assert_eq!(transform_omni_audio_source(Some(&source),&json!("ftp://new.test/y"),123456789),fixture["badScheme"]["out"]);
 assert_eq!(transform_omni_audio_source(Some(&source),&Value::Null,123456789),fixture["nullReplacement"]["out"]);
 assert_eq!(transform_omni_audio_source(None,&json!("https://new.test/y"),123456789),fixture["nullSource"]["out"]);
 assert_eq!(transform_omni_audio_source(Some(&source),&json!("https://new.test/y"),123456789)["quality"],"high","upstream spread order preserves provider quality");
 assert!(!transformed_lyrics_lines_accepted(&json!([]),false));
 assert!(!transformed_lyrics_lines_accepted(&json!({}),true));
 assert!(transformed_lyrics_lines_accepted(&json!([]),true));
 assert_eq!(validate_omni_hook_type("bad").unwrap_err(),fixture["badType"]);
 assert_eq!(validate_omni_hook_type("lyricsResolved"),Ok("omni.lyricsResolved"));
 assert_eq!(validate_omni_hook_type("audioSourceResolved"),Ok("omni.audioSourceResolved"));
}
