use folia_omni::{accepts_automatic_metadata_candidate,local_song_metadata_search_target_json,metadata_search_query};
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
fn canon(v:&Value)->Value{match v{Value::Number(n)=>{let x=n.as_f64().unwrap();if x.fract()==0.0{json!(x as i64)}else{v.clone()}},Value::Array(a)=>Value::Array(a.iter().map(canon).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),canon(v))).collect()),_=>v.clone()}}
#[test]
fn online_metadata_target_query_and_acceptance_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/online-metadata-fixture.json")).unwrap();let song=json!({"title":"","fileName":"01 Song.Name.FLAC","importedMetadata":{"artistNames":["A","B"],"albumName":"Album X"},"duration":123.4});
 let target=local_song_metadata_search_target_json(&song,None);assert_eq!(canon(&target),canon(&row(&f,"target")["out"]));
 let shown=json!({"artists":["Shown"],"album":"Shown Album"});let shown_target=local_song_metadata_search_target_json(&song,Some(&shown));assert_eq!(canon(&shown_target),canon(&row(&f,"shownTarget")["out"]));
 assert_eq!(metadata_search_query(target["title"].as_str().unwrap(),target["artist"].as_str().unwrap(),target["album"].as_str().unwrap()),row(&f,"query")["out"].as_str().unwrap());
 assert_eq!(metadata_search_query(shown_target["title"].as_str().unwrap(),shown_target["artist"].as_str().unwrap(),shown_target["album"].as_str().unwrap()),row(&f,"shownQuery")["out"].as_str().unwrap());
 for(label,t,c)in [
  ("fullAccept",target.clone(),(100,true,true,Some(true))),("lowScore",target.clone(),(79,true,true,Some(true))),("titleNo",target.clone(),(100,false,true,Some(true))),("artistNo",target.clone(),(100,true,false,Some(true))),("durationNo",target.clone(),(100,true,true,Some(false))),
  ("sparseUnknownDuration",json!({"title":"T","artist":"","album":"","durationMs":1}),(100,true,false,None)),("sparseDuration",json!({"title":"T","artist":"","album":"","durationMs":1}),(100,true,false,Some(true))),
 ]{let key=format!("accept:{label}");assert_eq!(accepts_automatic_metadata_candidate(&t,c.0,c.1,c.2,c.3),row(&f,&key)["out"].as_bool().unwrap(),"{key}")}
}
