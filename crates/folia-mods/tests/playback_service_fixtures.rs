use folia_mods::{QueuePage, permission_error, queue_replace_refs_of, require_service_action, resolve_queue_page, unavailable_error, validate_loop_mode, validate_muted, validate_queue_index, validate_seek_seconds, validate_volume};
use serde_json::{Value,json};

#[test]
fn playback_service_validation_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/playback-service-fixture.json")).unwrap();
 assert_eq!(validate_seek_seconds(-2.0),Ok(0.0));
 assert_eq!(validate_seek_seconds(f64::NAN).unwrap_err(),fixture["seekNan"]["error"]);
 assert_eq!(validate_volume(2.0),Ok(1.0));
 assert_eq!(validate_volume(-2.0),Ok(0.0));
 assert_eq!(validate_volume(f64::NAN).unwrap_err(),fixture["volumeNan"]["error"]);
 assert_eq!(validate_muted(&json!(true)),Ok(true));
 assert_eq!(validate_muted(&json!("true")).unwrap_err(),fixture["mutedString"]["error"]);
 assert!(validate_loop_mode("one").is_ok());
 assert_eq!(validate_loop_mode("bad").unwrap_err(),fixture["loopBad"]["error"]);
 assert_eq!(resolve_queue_page(None,None),Ok(QueuePage{offset:None,limit:500}));
 assert_eq!(resolve_queue_page(Some(2.9),Some(7.9)),Ok(QueuePage{offset:Some(2),limit:7}));
 assert_eq!(resolve_queue_page(None,Some(0.0)),Ok(QueuePage{offset:None,limit:1}));
 assert_eq!(resolve_queue_page(None,Some(999.0)),Ok(QueuePage{offset:None,limit:500}));
 assert_eq!(resolve_queue_page(Some(-1.2),Some(5.0)),Ok(QueuePage{offset:Some(-2),limit:5}));
 assert_eq!(resolve_queue_page(Some(f64::NAN),None).unwrap_err(),fixture["queueBadOffset"]["error"]);
 assert_eq!(resolve_queue_page(None,Some(f64::INFINITY)).unwrap_err(),fixture["queueBadLimit"]["error"]);
 assert_eq!(validate_queue_index(1.2).unwrap_err(),fixture["playIndexFraction"]["error"]);
 assert_eq!(validate_queue_index(2.0),Ok(2));
 assert_eq!(fixture["calls"][0],json!(["seek",0]));
 assert_eq!(fixture["calls"][1],json!(["setVolume",1]));
 assert_eq!(fixture["calls"][5],json!(["getQueue",null,500]));
 assert_eq!(fixture["calls"][9],json!(["getQueue",-2,5]));
 let good=json!({"ref":"song-abc"});
 assert_eq!(queue_replace_refs_of(&json!([good]),&json!({"expectedVersion":"v1"})),Ok((vec!["song-abc".into()],"v1".into())));
 assert_eq!(queue_replace_refs_of(&json!("x"),&json!({"expectedVersion":"v1"})).unwrap_err(),fixture["replaceBadSongs"]["error"]);
 assert_eq!(queue_replace_refs_of(&json!([{"ref":"bad"}]),&json!({"expectedVersion":"v1"})).unwrap_err(),fixture["replaceBadRef"]["error"]);
 assert_eq!(queue_replace_refs_of(&json!([{"ref":"song-abc"}]),&json!({"expectedVersion":""})).unwrap_err(),fixture["replaceBadVersion"]["error"]);
 assert_eq!(fixture["replaceCalls"][0],json!(["replaceQueue","pm",["song-abc"],"v1"]));
 assert_eq!(permission_error("playback.control"),fixture["noPermission"]["error"]);
 assert_eq!(permission_error("playback.queue"),fixture["replaceNoPermission"]["error"]);
 assert_eq!(unavailable_error("playback","export"),fixture["exportContext"]["error"]);
 assert_eq!(require_service_action(Some("playback.control"),&[],"playback","main",true).unwrap_err(),fixture["noPermission"]["error"]);
 assert_eq!(require_service_action(Some("playback.control"),&["playback.control".into()],"playback","export",true).unwrap_err(),fixture["exportContext"]["error"]);
 assert!(require_service_action(Some("playback.control"),&["playback.control".into()],"playback","main",true).is_ok());
 assert!(fixture["replaceGood"]["error"].is_null());
}
