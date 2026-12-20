use folia_omni::{can_report_playback, lyrics_provider_user_id, preview_clip_start_ms, preview_notice_key, song_availability_or_unknown};
use serde_json::{Value,json};

#[test]
fn omni_misc_rules_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/omni-misc-fixture.json")).unwrap();
 assert_eq!(lyrics_provider_user_id(true,Some(&json!("acct")),Some(&json!("ctx"))),fixture["lyricsShown"]);
 assert_eq!(lyrics_provider_user_id(true,Some(&Value::Null),Some(&json!("ctx"))),fixture["lyricsNullAccount"]);
 assert_eq!(lyrics_provider_user_id(false,Some(&json!("acct")),Some(&json!("ctx"))),fixture["lyricsMatching"]);
 assert_eq!(preview_notice_key(None),fixture["previewNotice"]);
 assert_eq!(preview_clip_start_ms(None),fixture["clipUnknown"].as_f64().unwrap());
 assert_eq!(fixture["levelUnknown"],Value::Null);
 assert_eq!(song_availability_or_unknown(Some(json!({"state":"available"}))),fixture["availability"]["song"]);
 assert_eq!(song_availability_or_unknown(Some(json!({"state":"unavailable","reason":"kind"}))),fixture["availability"]["narration"]);
 assert_eq!(song_availability_or_unknown(None),json!({"state":"unknown"}));
 assert_eq!(can_report_playback(true,true,true,true,None),fixture["report"]["song"]);
 assert_eq!(can_report_playback(true,true,true,true,None),fixture["report"]["narration"]);
 assert_eq!(can_report_playback(true,true,false,true,None),fixture["reportMatching"]);
 assert!(!can_report_playback(true,true,true,false,None));
 assert!(!can_report_playback(true,true,true,true,Some(false)));
}
