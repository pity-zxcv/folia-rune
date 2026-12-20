use folia_mods::{FoliumQueueReplaceLimiter,FoliumQueueVersions,FoliumSongRefPool,to_folium_song};
use serde_json::{Value,json};

fn song(id:&str,stage:bool)->Value{json!({"id":id,"name":format!("n{id}"),"artists":[],"album":null,"duration":1,"sourceRef":if stage{json!({"kind":"stage","mediaId":id})}else{json!({"kind":"online","providerId":"qq","mediaId":id})}})}
fn base(queue:Vec<Value>)->Value{json!({"playQueue":queue,"currentSong":song("a",false),"isFmMode":false,"activePlaybackContext":"main","transitionDisplay":null})}
fn over(mut state:Value,extra:Value)->Value{if let(Some(dst),Some(src))=(state.as_object_mut(),extra.as_object()){for(k,v)in src{dst.insert(k.clone(),v.clone());}}state}
fn run(limiter:&mut FoliumQueueReplaceLimiter,versions:&mut FoliumQueueVersions,state:Value,refs:Vec<String>,expected:&str,now:i64,pool:&FoliumSongRefPool)->folia_mods::FoliumQueueReplaceDecision{
 let queue=state["playQueue"].as_array().unwrap().clone();
 let version=if expected.is_empty(){versions.read(&queue,1,if state["isFmMode"].as_bool().unwrap_or(false){"fm"}else{"queue"})}else{expected.to_owned()};
 limiter.decide(&state,1,2,&refs,&version,"m",now,pool,versions)
}
fn assert_row(fixture:&Value,label:&str,out:&folia_mods::FoliumQueueReplaceDecision){
 let row=fixture["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap();
 assert_eq!(out.result["status"],row["result"]["status"],"{label}");
 assert_eq!(out.result["reason"],row["result"]["reason"],"{label}");
 assert_eq!(out.result["index"],row["result"]["index"],"{label}");
 assert_eq!(out.result["retryAfterMs"],row["result"]["retryAfterMs"],"{label}");
}

#[test]
fn folium_queue_replace_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/folium-queue-replace-fixture.json")).unwrap();
 let a=song("a",false);let b=song("b",false);let c=song("c",false);let st=song("st",true);
 let mut pool=FoliumSongRefPool::default();
 let ra=to_folium_song(Some(&a),&mut pool)["ref"].as_str().unwrap().to_owned();
 let rb=to_folium_song(Some(&b),&mut pool)["ref"].as_str().unwrap().to_owned();
 let rc=to_folium_song(Some(&c),&mut pool)["ref"].as_str().unwrap().to_owned();
 let rst=to_folium_song(Some(&st),&mut pool)["ref"].as_str().unwrap().to_owned();
 let ab=vec![a.clone(),b.clone()];
 let cases=[
  ("stage",over(base(ab.clone()),json!({"activePlaybackContext":"stage"})),vec![ra.clone()],""),
  ("transition",over(base(ab.clone()),json!({"transitionDisplay":{"song":a.clone(),"lyrics":null,"coverUrl":null}})),vec![ra.clone()],""),
  ("staleVersion",base(ab.clone()),vec![ra.clone()],"bad-version"),
  ("staleRef",base(ab.clone()),vec!["missing-ref".into()],""),
  ("notQueueable",base(ab.clone()),vec![rst.clone()],""),
  ("sameQueue",base(ab.clone()),vec![ra.clone(),rb.clone()],""),
 ];
 for(label,state,refs,expected)in cases{
  let mut versions=FoliumQueueVersions::new("fixture");let mut lim=FoliumQueueReplaceLimiter::default();
  let out=run(&mut lim,&mut versions,state,refs,expected,100000,&pool);
  assert_row(&fixture,label,&out);assert!(out.write.is_none(),"{label}");
 }
 let mut versions=FoliumQueueVersions::new("fixture");let mut lim=FoliumQueueReplaceLimiter::default();
 let success=run(&mut lim,&mut versions,base(ab.clone()),vec![rc.clone(),ra.clone()],"",100000,&pool);
 assert_row(&fixture,"success",&success);assert_eq!(success.write.as_ref().unwrap().len(),2);
 let ca=base(vec![c.clone(),a.clone()]);
 let rl=run(&mut lim,&mut versions,ca.clone(),vec![rc.clone()],"",100010,&pool);
 assert_row(&fixture,"rateLimited",&rl);assert!(rl.write.is_none());
 let ai=run(&mut lim,&mut versions,ca,vec![rc.clone()],"",102010,&pool);
 assert_row(&fixture,"afterInterval",&ai);assert!(ai.write.is_some());
 let mut versions=FoliumQueueVersions::new("fixture");let mut lim=FoliumQueueReplaceLimiter::default();
 let fm=run(&mut lim,&mut versions,over(base(ab),json!({"isFmMode":true})),vec![rc.clone()],"",100000,&pool);
 assert_row(&fixture,"fmSuccess",&fm);assert!(fm.write.is_some());assert!(fm.ends_fm);
}
