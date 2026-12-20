use folia_hifi::hifi_gapless_next_song;
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
fn songs()->(Value,Value,Value,Value){
 (json!({"id":"l1","isLocal":true,"localRef":{"songId":"l1"}}),json!({"id":"l2","isLocal":true,"localRef":{"songId":"l2"}}),json!({"id":"n","isNavidrome":true,"navidromeData":{"id":"n"}}),json!({"id":"o","sourceRef":{"kind":"online","providerId":"qq","mediaId":"o"}}))
}
#[allow(clippy::too_many_arguments)]
fn decide(route:&str,current:Option<(&str,&str,bool)>,load:&str,engine_key:Option<&str>,engine_status:Option<&str>,queue:&[Value],song:Option<&Value>,loop_mode:&str,fm:bool,hifi_route:bool)->Option<Value>{
 let (track,key,promoted)=current.map(|x|(Some(x.0),Some(x.1),x.2)).unwrap_or((None,None,false));
 hifi_gapless_next_song(route,track,key,promoted,load,engine_key,engine_status,queue,song,loop_mode,fm,move |_kind,_key|hifi_route)
}
#[test]
fn hifi_gapless_next_song_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-gaplessnext-fixture.json")).unwrap();let(l1,l2,navi,online)=songs();
 let current=Some(("tk","local:l1",false));
 let cases=[
  ("happy","hifi",current,"ready",Some("tk"),Some("playing"),vec![l1.clone(),l2.clone()],Some(l1.clone()),"all",false,true),
  ("webRoute","web",current,"ready",Some("tk"),Some("playing"),vec![l1.clone(),l2.clone()],Some(l1.clone()),"all",false,true),
  ("noCurrent","hifi",None,"ready",Some("tk"),Some("playing"),vec![l1.clone(),l2.clone()],Some(l1.clone()),"all",false,true),
  ("promoted","hifi",Some(("tk","local:l1",true)),"ready",Some("tk"),Some("playing"),vec![l1.clone(),l2.clone()],Some(l1.clone()),"all",false,true),
  ("loading","hifi",current,"loading",Some("tk"),Some("playing"),vec![l1.clone(),l2.clone()],Some(l1.clone()),"all",false,true),
  ("engineWrong","hifi",current,"ready",Some("other"),Some("playing"),vec![l1.clone(),l2.clone()],Some(l1.clone()),"all",false,true),
  ("engineError","hifi",current,"ready",Some("tk"),Some("error"),vec![l1.clone(),l2.clone()],Some(l1.clone()),"all",false,true),
  ("loopOne","hifi",current,"ready",Some("tk"),Some("playing"),vec![l1.clone(),l2.clone()],Some(l1.clone()),"one",false,true),
  ("playerNotThere","hifi",current,"ready",Some("tk"),Some("playing"),vec![l1.clone(),l2.clone()],Some(l2.clone()),"all",false,true),
  ("sameSongNext","hifi",current,"ready",Some("tk"),Some("playing"),vec![l1.clone(),l1.clone()],Some(l1.clone()),"all",false,true),
  ("noNext","hifi",current,"ready",Some("tk"),Some("playing"),vec![l1.clone()],Some(l1.clone()),"all",false,true),
  ("loopAround","hifi",current,"ready",Some("tk"),Some("playing"),vec![l2.clone(),l1.clone()],Some(l1.clone()),"all",false,true),
  ("navidromeNext","hifi",current,"ready",Some("tk"),Some("playing"),vec![l1.clone(),navi.clone()],Some(l1.clone()),"all",false,true),
  ("onlineNext","hifi",current,"ready",Some("tk"),Some("playing"),vec![l1.clone(),online.clone()],Some(l1.clone()),"all",false,true),
  ("routeWeb","hifi",current,"ready",Some("tk"),Some("playing"),vec![l1.clone(),l2.clone()],Some(l1.clone()),"all",false,false),
 ];
 for(label,route,cur,load,ek,es,q,song,lp,fm,hr)in cases{
  let got=decide(route,cur,load,ek,es,&q,song.as_ref(),lp,fm,hr);let want=&row(&f,label)["out"];
  if want.is_null(){assert!(got.is_none(),"{label}")}else{assert_eq!(folia_core::get_playback_song_key(got.as_ref().unwrap()),want.as_str().unwrap(),"{label}")}
 }
}
