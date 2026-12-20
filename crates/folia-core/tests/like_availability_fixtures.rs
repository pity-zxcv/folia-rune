use folia_core::{OnlineLikeCapabilities,can_dislike_current_song,likes_go_to_folia,resolve_like_availability};
use serde_json::{Value,json};
fn caps(provider:&str)->OnlineLikeCapabilities{OnlineLikeCapabilities{registered:provider!="not-registered",source_has_likes:provider=="with-likes",can_like_song:false,can_dislike_song:false,provider_label:provider.into()}}
fn caps_like(provider:&str)->OnlineLikeCapabilities{OnlineLikeCapabilities{can_like_song:true,provider_label:format!("label-{provider}"),..caps(provider)}}
fn caps_dislike(provider:&str)->OnlineLikeCapabilities{OnlineLikeCapabilities{can_dislike_song:true,provider_label:format!("label-{provider}"),..caps(provider)}}
fn online(provider:&str)->Value{json!({"id":7,"name":"O","sourceRef":{"kind":"online","providerId":provider,"mediaId":"7"}})}
fn local()->Value{json!({"id":1,"name":"L","isLocal":true,"localRef":{"songId":"l1"},"sourceRef":{"kind":"local","mediaId":"l1"}})}
fn navidrome()->Value{json!({"id":"n1","name":"N","isNavidrome":true,"navidromeData":{"id":"n1"},"sourceRef":{"kind":"navidrome","mediaId":"n1"}})}
#[test]
fn like_availability_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/like-availability-fixture.json")).unwrap();
 for row in f["rows"].as_array().unwrap(){
  let label=row["label"].as_str().unwrap();
  if label=="dislikeCan"{assert_eq!(can_dislike_current_song(Some(&online("with-likes")),caps_dislike),row["dislike"].as_bool().unwrap());continue}
  if label=="dislikeLocal"{assert_eq!(can_dislike_current_song(Some(&local()),caps_dislike),row["dislike"].as_bool().unwrap());continue}
  let provider=row["provider"].as_str();
  let song=match row["songKind"].as_str(){Some("local")=>Some(local()),Some("navidrome")=>Some(navidrome()),Some("online")=>Some(online(provider.unwrap())),_=>None};
  let labelled=|id:&str|{let mut c=caps(id);c.provider_label=format!("label-{id}");c};
  let like_caps=if label=="withLikesCan"||label=="withLikesControls"||label=="withLikesStage"{caps_like}else{labelled};
  assert_eq!(likes_go_to_folia(song.as_ref(),labelled),row["goes"].as_bool().unwrap(),"{label} goes");
  assert_eq!(resolve_like_availability(song.as_ref(),row["controls"].as_bool().unwrap(),row["stage"].as_bool().unwrap(),like_caps),row["availability"],"{label} availability");
  assert_eq!(can_dislike_current_song(song.as_ref(),labelled),row["dislike"].as_bool().unwrap(),"{label} dislike");
 }
}
