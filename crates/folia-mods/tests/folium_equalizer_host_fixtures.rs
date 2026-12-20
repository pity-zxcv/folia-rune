use folia_mods::{folium_equalizer_host_has_mode,folium_host_plays_audio_now};
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
#[test]
fn folium_equalizer_host_decisions_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/equalizer-hostdecisions-fixture.json")).unwrap();
 for(kind,id)in [("preset","flat"),("preset","lofi"),("preset","nope"),("custom","custom1"),("custom","custom2"),("custom","custom3"),("mod","flat"),("preset","custom1")]{let label=format!("hasMode:{kind}:{id}");assert_eq!(folium_equalizer_host_has_mode(kind,id),row(&f,&label)["out"].as_bool().unwrap(),"{label}")}
 for(label,state)in [
  ("ordinary",json!({"activePlaybackContext":"main","audioSrc":"x","playbackRoute":"web"})),
  ("stageNoAudio",json!({"activePlaybackContext":"stage","audioSrc":null,"playbackRoute":"web"})),
  ("stageWithAudio",json!({"activePlaybackContext":"stage","audioSrc":"x","playbackRoute":"web"})),
  ("externalRoute",json!({"activePlaybackContext":"main","audioSrc":"x","playbackRoute":"external"})),
 ]{let key=format!("hostAudio:{label}");assert_eq!(folium_host_plays_audio_now(&state),row(&f,&key)["out"].as_bool().unwrap(),"{key}")}
}
