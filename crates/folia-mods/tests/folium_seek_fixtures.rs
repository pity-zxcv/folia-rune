use folia_mods::{FoliumSeekDetectionModel,FoliumSeekPending};
use serde_json::{Value,json};
fn song(id:i64)->Value{json!({"id":id,"name":format!("s{id}"),"artists":[],"album":{"name":""}})}
fn base()->Value{json!({"currentSong":song(1),"transitionDisplay":null,"playerState":"PLAYING","isLoadingToPlay":false})}
fn canon(v:&Value)->Value{match v{Value::Number(n)=>{let x=n.as_f64().unwrap();if x.fract()==0.0{json!(x as i64)}else{v.clone()}},Value::Array(a)=>Value::Array(a.iter().map(canon).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),canon(v))).collect()),_=>v.clone()}}
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
fn write(m:&mut FoliumSeekDetectionModel,state:&Value,pending:&mut Vec<(f64,Option<String>)>,now:f64,value:f64){if let Some(p)=m.time_changed(value,now,state){pending.push((p.position,p.song_key_before))}}
fn flush(m:&mut FoliumSeekDetectionModel,state:&Value,pending:&mut Vec<(f64,Option<String>)>,events:&mut Vec<Value>){for(position,before)in pending.drain(..){if m.flush_seek_microtask(state,&FoliumSeekPending{position,song_key_before:before}){events.push(json!({"position":position}))}}if true{m.flush_settle_microtask(state)}}
#[test]
fn folium_seek_detection_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/folium-seek-fixture.json")).unwrap();
 // Jump.
 let st=base();let mut m=FoliumSeekDetectionModel::new(10.0,1000.0,&st);let mut p=vec![];let mut ev=vec![];write(&mut m,&st,&mut p,1100.0,60.0);flush(&mut m,&st,&mut p,&mut ev);assert_eq!(canon(&Value::Array(ev)),canon(&row(&f,"jump")["events"]),"jump");
 // Pause/resume rebases on transport changes; neither a long pause nor resumed advance is a seek.
 let st=base();let mut paused=st.clone();paused["playerState"]=json!("PAUSED");let mut m=FoliumSeekDetectionModel::new(10.0,1000.0,&st);let mut p=vec![];let mut ev=vec![];m.playback_store_changed(&paused,&st,10.0,1000.0,false,false);let mut resumed=paused.clone();resumed["playerState"]=json!("PLAYING");m.playback_store_changed(&resumed,&paused,10.0,11000.0,false,false);write(&mut m,&resumed,&mut p,11250.0,10.25);flush(&mut m,&resumed,&mut p,&mut ev);assert_eq!(canon(&Value::Array(ev)),canon(&row(&f,"resume")["events"]),"resume");
 // New track reset in either order is invalidated by the net displayed-song key change.
 for(label,time_first)in [("trackResetTimeFirst",true),("trackResetSongFirst",false)]{
  let before=base();let mut after=before.clone();after["currentSong"]=song(2);let mut m=FoliumSeekDetectionModel::new(10.0,1000.0,&before);let mut p=vec![];let mut ev=vec![];
  if time_first{write(&mut m,&before,&mut p,1100.0,0.0);m.playback_store_changed(&after,&before,0.0,1100.0,true,false)}else{m.playback_store_changed(&after,&before,10.0,1100.0,true,false);write(&mut m,&after,&mut p,1100.0,0.0)}
  flush(&mut m,&after,&mut p,&mut ev);assert_eq!(canon(&Value::Array(ev)),canon(&row(&f,label)["events"]),"{label}");
 }
 // A blend-cancel seek flips away and back to the same key inside one tick, so it survives.
 let before=base();let mut held=before.clone();held["currentSong"]=song(2);held["transitionDisplay"]=json!({"song":song(1),"lyrics":null,"coverUrl":null,"duration":200});
 let mut m=FoliumSeekDetectionModel::new(10.0,1000.0,&before);let mut p=vec![];let mut ev=vec![];
 m.playback_store_changed(&held,&before,10.0,1000.0,true,true);m.flush_settle_microtask(&held);write(&mut m,&held,&mut p,1100.0,180.0);assert!(p.is_empty());
 let mut unheld=held.clone();unheld["transitionDisplay"]=Value::Null;let mut back=unheld.clone();back["currentSong"]=song(1);
 m.playback_store_changed(&unheld,&held,180.0,1200.0,false,true);m.playback_store_changed(&back,&unheld,180.0,1200.0,true,false);write(&mut m,&back,&mut p,1200.0,120.0);flush(&mut m,&back,&mut p,&mut ev);assert_eq!(canon(&Value::Array(ev)),canon(&row(&f,"seekCancelsBlend")["events"]),"seekCancelsBlend");
 // Blend-edge clock corrections are suppressed and the next real seek reports.
 let before=base();let mut m=FoliumSeekDetectionModel::new(10.0,1000.0,&before);let mut p=vec![];let mut edge=vec![];write(&mut m,&before,&mut p,1100.0,190.0);flush(&mut m,&before,&mut p,&mut edge);edge.clear();
 let mut held=before.clone();held["currentSong"]=song(2);held["transitionDisplay"]=json!({"song":song(1),"lyrics":null,"coverUrl":null,"duration":200});
 m.playback_store_changed(&held,&before,190.0,1200.0,true,true);write(&mut m,&held,&mut p,1200.0,0.0);flush(&mut m,&held,&mut p,&mut edge);write(&mut m,&held,&mut p,1250.0,190.2);flush(&mut m,&held,&mut p,&mut edge);
 let mut arrived=held.clone();arrived["transitionDisplay"]=Value::Null;m.playback_store_changed(&arrived,&held,190.2,9250.0,false,true);m.flush_settle_microtask(&arrived);write(&mut m,&arrived,&mut p,9300.0,8.05);flush(&mut m,&arrived,&mut p,&mut edge);write(&mut m,&arrived,&mut p,9550.0,8.3);flush(&mut m,&arrived,&mut p,&mut edge);assert_eq!(canon(&Value::Array(edge.clone())),canon(&row(&f,"blendEdges")["events"]),"blendEdges");
 write(&mut m,&arrived,&mut p,9800.0,100.0);flush(&mut m,&arrived,&mut p,&mut edge);assert_eq!(canon(&Value::Array(vec![json!({"position":100})])),canon(&row(&f,"afterBlendRealSeek")["events"]),"afterBlendRealSeek");
}
