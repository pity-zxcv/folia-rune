use folia_mods::FoliumHostEventsModel;
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
fn song(id:&str)->Value{json!({"id":id,"name":format!("n{id}"),"sourceRef":{"kind":"online","providerId":"qq","mediaId":id}})}
fn state(song:Value,queue:Vec<Value>)->Value{json!({"currentSong":song,"transitionDisplay":null,"playerState":"IDLE","isLoadingToPlay":false,"lyrics":null,"playQueue":queue,"isFmMode":false,"activePlaybackContext":null})}
fn canon(v:&Value)->Value{match v{Value::Number(n)=>{let x=n.as_f64().unwrap();if x.fract()==0.0{json!(x as i64)}else{v.clone()}},Value::Array(a)=>Value::Array(a.iter().map(canon).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),canon(v))).collect()),_=>v.clone()}}
fn assert_events(model:&FoliumHostEventsModel,f:&Value,label:&str){assert_eq!(canon(&Value::Array(model.events.clone())),canon(&row(f,label)["events"]),"{label}")}
#[test]
fn folium_host_events_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/folium-host-events-fixture.json")).unwrap();
 let a=song("a");let b=song("b");let empty=state(Value::Null,vec![]);let mut m=FoliumHostEventsModel::new("s1z3xb");
 // First object: song notification, then the settled queue microtask.
 let s1=state(a.clone(),vec![]);m.playback_store_changed(&s1,&empty,Some(1),None,None,None,0,0,true);m.flush_queue_changed(&s1,0);assert_events(&m,&f,"songFirst");m.events.clear();
 // Same object identity emits nothing.
 m.playback_store_changed(&s1,&s1,Some(1),Some(1),None,None,0,0,true);m.flush_queue_changed(&s1,0);assert_events(&m,&f,"songSame");m.events.clear();
 // A structurally identical copy is a different upstream object: songChanged fires, but same playback key does not count as queue movement.
 m.playback_store_changed(&s1,&s1,Some(2),Some(1),None,None,0,0,true);m.flush_queue_changed(&s1,0);assert_events(&m,&f,"songCopySameKey");m.events.clear();
 // A different key moves the queue outline as well.
 let s2=state(b.clone(),vec![]);m.playback_store_changed(&s2,&s1,Some(3),Some(2),None,None,0,0,true);m.flush_queue_changed(&s2,0);assert_events(&m,&f,"songOther");m.events.clear();
 // Transport, lyrics, queue, volume and loop notifications.
 let mut playing=s2.clone();playing["playerState"]=json!("PLAYING");m.playback_store_changed(&playing,&s2,Some(3),Some(3),None,None,0,0,true);assert_events(&m,&f,"statePlaying");m.events.clear();
 let line=json!({"words":[{"text":"x","startTime":0,"endTime":1}],"startTime":0,"endTime":1,"fullText":"x"});let mut lyr=playing.clone();lyr["lyrics"]=json!({"lines":[line]});m.playback_store_changed(&lyr,&playing,Some(3),Some(3),Some(10),None,0,0,true);assert_events(&m,&f,"lyrics");m.events.clear();
 let mut queued=state(b.clone(),vec![a.clone(),b.clone()]);queued["playerState"]=json!("PLAYING");m.playback_store_changed(&queued,&lyr,Some(3),Some(3),Some(10),Some(10),1,0,true);m.flush_queue_changed(&queued,1);assert_events(&m,&f,"queue");m.events.clear();
 m.audio_settings_changed(&json!({"volume":0.4,"isMuted":true,"loopMode":"all"}),&json!({"volume":1.0,"isMuted":false,"loopMode":"all"}));assert_events(&m,&f,"volume");m.events.clear();
 m.audio_settings_changed(&json!({"volume":0.4,"isMuted":true,"loopMode":"one"}),&json!({"volume":0.4,"isMuted":true,"loopMode":"all"}));assert_events(&m,&f,"loop");
}
