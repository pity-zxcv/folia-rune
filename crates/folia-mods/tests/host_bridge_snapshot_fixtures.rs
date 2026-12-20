use folia_mods::{FoliumSongRefPool,build_folium_runtime_snapshot};
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
fn song()->Value{json!({"id":7,"name":"Shown Song","artists":[{"id":1,"name":"Artist A"},{"id":2,"name":"Artist B"}],"album":{"name":"Album"},"duration":42,"sourceRef":{"kind":"online","providerId":"netease","mediaId":"7"}})}
fn incoming()->Value{json!({"id":8,"name":"Incoming","artists":[{"name":"Next"}],"duration":50,"sourceRef":{"kind":"online","providerId":"qq","mediaId":"8"}})}
fn lyrics()->Value{json!({"lines":[{"time":1,"duration":2,"fullText":"line one","words":[]}]})}
fn theme()->Value{json!({"name":"Theme","backgroundColor":"#101010","foregroundColor":"#eeeeee","accentColor":"#ff00aa","animationIntensity":"normal"})}
fn snap(f:&Value,label:&str,song:&Value,identity:u64,state:&str,pos:f64,dur:Value,pool:&mut FoliumSongRefPool)->Value{
 let expected=row(f,label)["snapshot"].clone();
 build_folium_runtime_snapshot(expected["capturedAt"].as_i64().unwrap(),Some(song),identity,state,pos,&dur,Some(&lyrics()),Some(&theme()),true,Some("sonnet"),1.2,true,"one",&expected["internal"]["visualizerTunings"],&expected["internal"]["foliumParams"],pool)
}
fn canon(v:&Value)->Value{match v{Value::Number(n)=>{let x=n.as_f64().unwrap();if x.fract()==0.0{json!(x as i64)}else{v.clone()}},Value::Array(a)=>Value::Array(a.iter().map(canon).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),canon(v))).collect()),_=>v.clone()}}
#[test]
fn host_bridge_runtime_snapshot_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hostbridge-snapshot-fixture.json")).unwrap();let mut pool=FoliumSongRefPool::default();
 let shown=song();let next=incoming();
 assert_eq!(canon(&snap(&f,"initial",&shown,1,"PLAYING",12.5,json!(42.0),&mut pool)),canon(&row(&f,"initial")["snapshot"]));
 assert_eq!(canon(&snap(&f,"displayWins",&shown,1,"PLAYING",12.5,json!(42.0),&mut pool)),canon(&row(&f,"displayWins")["snapshot"]));
 assert_eq!(canon(&snap(&f,"nanPaused",&next,2,"PAUSED",9.25,json!(f64::NAN),&mut pool)),canon(&row(&f,"nanPaused")["snapshot"]));
}
