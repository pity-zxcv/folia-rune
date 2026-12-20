use folia_omni::{OnlineRecoveryBegin,OnlineRecoveryGate,online_recovery_key, should_refresh_online_audio_source};
use serde_json::{Value,json};
#[test]
fn online_recovery_keys_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/recovery-key-fixture.json")).unwrap();
 for row in fixture.as_array().unwrap(){
  let src=row.get("src").and_then(Value::as_str);
  assert_eq!(online_recovery_key(src).map(Value::from).unwrap_or(Value::Null),row.get("key").cloned().unwrap_or(Value::Null),"{}",src.unwrap_or("<none>"));
 }
 let online=json!({"sourceRef":{"kind":"online","providerId":"netease","mediaId":"x"}});
 assert!(should_refresh_online_audio_source(Some(&online),Some("https://x/a"),Some(100),60_100,60_000,1_000));
 assert!(!should_refresh_online_audio_source(Some(&online),Some("blob:x"),Some(100),60_100,60_000,1_000));
 assert!(!should_refresh_online_audio_source(Some(&json!({"isLocal":true})),Some("https://x/a"),Some(100),60_100,60_000,1_000));
 assert!(!should_refresh_online_audio_source(Some(&online),Some("https://x/a"),None,60_100,60_000,1_000));
 assert!(!should_refresh_online_audio_source(Some(&online),Some("https://x/a"),Some(100),59_099,60_000,1_000));
}

#[test]
fn online_recovery_gate_matches_upstream_dedupe_and_repeat_protocol(){
 let song=json!({"sourceRef":{"kind":"online","providerId":"netease","mediaId":"x"}});
 let mut gate=OnlineRecoveryGate::new();
 assert_eq!(gate.begin(Some(&song),false,None,None,None,7,false),OnlineRecoveryBegin::NotRecoverable);

 let first=gate.begin(Some(&song),true,Some("https://music.example/file.flac?vkey=one"),None,None,7,false);
 let OnlineRecoveryBegin::Start{recovery_key,normalized_source}=first.clone()else{panic!("expected start, got {first:?}")};
 assert_eq!(recovery_key,"online:netease:x#7");
 assert_eq!(normalized_source.as_deref(),Some("https://music.example/file.flac"));
 assert_eq!(gate.last_source(),Some("https://music.example/file.flac"));

 assert_eq!(gate.begin(Some(&song),true,Some("https://music.example/file.flac?vkey=two"),None,None,7,false),OnlineRecoveryBegin::AlreadyAttempted,"the same normalized media file is refused before the in-flight promise is consulted");
 assert_eq!(gate.begin(Some(&song),true,Some("https://music.example/other.flac?vkey=two"),None,None,7,false),OnlineRecoveryBegin::InFlight{recovery_key:recovery_key.clone()});
 gate.finish(&recovery_key);
 assert!(!gate.in_flight(&recovery_key));
 assert_eq!(gate.begin(Some(&song),true,Some("https://music.example/file.flac?vkey=two"),None,None,7,false),OnlineRecoveryBegin::AlreadyAttempted);

 let forced=gate.begin(Some(&song),true,Some("https://music.example/file.flac?vkey=two"),None,None,7,true);
 assert!(matches!(forced,OnlineRecoveryBegin::Start{..}));
 if let OnlineRecoveryBegin::Start{recovery_key,..}=forced{gate.finish(&recovery_key)}

 gate.clear_last_source();
 assert_eq!(gate.last_source(),None);
 let fallback=gate.begin(Some(&song),true,Some(""),Some("https://music.example/current?vkey=x"),None,8,false);
 assert!(matches!(fallback,OnlineRecoveryBegin::Start{normalized_source:Some(source),..}if source=="https://music.example/current"));

 let local=json!({"isLocal":true,"id":"local"});
 assert_eq!(gate.begin(Some(&local),true,None,None,None,9,false),OnlineRecoveryBegin::NotRecoverable);
}
