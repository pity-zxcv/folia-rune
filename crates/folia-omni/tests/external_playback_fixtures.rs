use folia_omni::{can_play_externally, can_play_song, external_answer_flag, unsupported_external_playback};
use serde_json::Value;

#[test]
fn external_playback_gates_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/external-playback-fixture.json")).unwrap();
 assert_eq!(can_play_song(true,false,false,true,true,None,Some(true)),fixture["enabled"]["canPlaySong"]);
 assert_eq!(can_play_externally(true,true,true,None),fixture["enabled"]["canPlayExternally"]);
 assert_eq!(external_answer_flag(None),fixture["enabled"]["prepared"]);
 assert_eq!(can_play_song(false,false,false,true,true,None,Some(true)),fixture["matching"]["canPlaySong"]);
 assert_eq!(can_play_externally(false,true,true,None),fixture["matching"]["canPlayExternally"]);
 assert_eq!(can_play_song(true,false,false,true,true,None,Some(false)),fixture["providerRefuses"]["canPlaySong"]);
 assert_eq!(can_play_externally(true,true,true,None),fixture["providerRefuses"]["canPlayExternally"]);
 assert_eq!(can_play_song(true,false,false,true,true,None,Some(true)),fixture["flags"]["canPlaySong"]);
 assert_eq!(external_answer_flag(Some(true)),fixture["flags"]["prepared"]);
 assert_eq!(external_answer_flag(Some(true)),fixture["flags"]["statusFor"]);
 assert_eq!(can_play_song(true,false,false,true,false,None,None),fixture["noImplementation"]["canPlaySong"]);
 assert_eq!(can_play_externally(true,true,false,None),fixture["noImplementation"]["canPlayExternally"]);
 assert_eq!(unsupported_external_playback("ep-p"),fixture["pauseMissing"]["error"]);
 assert_eq!(fixture["enabled"]["statusFor"]["thrown"].as_str().unwrap().contains("isStatusForSong is not a function"),true);
}
