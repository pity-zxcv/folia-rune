use folia_mods::FoliumQueueUndo;
use serde_json::{Value,json};
fn song(id:&str)->Value{json!({"id":id,"sourceRef":{"kind":"online","providerId":"qq","mediaId":id}})}
fn state(queue:Vec<Value>,fm:bool,current:&str)->Value{json!({"playQueue":queue,"isFmMode":fm,"currentSong":song(current),"activePlaybackContext":"main","transitionDisplay":null})}
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
#[test]
fn folium_queue_undo_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/folium-queue-undo-fixture.json")).unwrap();
 let ab=vec![song("a"),song("b")];let cvec=vec![song("c")];
 let mut undo=FoliumQueueUndo::default();let st=state(ab.clone(),false,"a");
 assert_eq!(undo.hold(&st,"v1","v2","mod-a",100000),row(&f,"firstHold")["result"].as_bool().unwrap());
 assert_eq!(undo.hold(&st,"v2","v3","mod-a",100000),row(&f,"sameModAgain")["result"].as_bool().unwrap());
 assert_eq!(undo.hold(&st,"v3","v4","mod-b",100000),row(&f,"otherModSoon")["result"].as_bool().unwrap());
 assert_eq!(undo.hold(&st,"v4","v5","mod-b",130000),row(&f,"otherModAfter")["result"].as_bool().unwrap());
 let mut undo=FoliumQueueUndo::default();let st=state(ab.clone(),false,"a");assert!(undo.hold(&st,"v1","v2","mod-a",100000));
 let now=state(cvec.clone(),false,"a");let out=undo.undo(&now,"v2");assert_eq!(out.undone,row(&f,"undoSuccess")["result"].as_bool().unwrap());assert_eq!(out.write,Some((ab.clone(),false)));
 let out=undo.undo(&now,"v2");assert_eq!(out.undone,row(&f,"undoAgain")["result"].as_bool().unwrap());assert!(out.write.is_none());
 let mut undo=FoliumQueueUndo::default();let st=state(ab.clone(),true,"a");assert!(undo.hold(&st,"v1","v2","mod-a",100000));let out=undo.undo(&state(cvec.clone(),false,"a"),"v2");assert_eq!(out.undone,row(&f,"undoRestoresFm")["result"].as_bool().unwrap());assert_eq!(out.write,Some((ab.clone(),true)));
 let mut undo=FoliumQueueUndo::default();let st=state(ab.clone(),true,"a");assert!(undo.hold(&st,"v1","v2","mod-a",100000));let out=undo.undo(&state(cvec.clone(),false,"b"),"v2");assert_eq!(out.undone,row(&f,"undoFmSongChanged")["result"].as_bool().unwrap());assert_eq!(out.write,Some((ab.clone(),false)));
 let mut undo=FoliumQueueUndo::default();let st=state(ab.clone(),false,"a");assert!(undo.hold(&st,"v1","v2","mod-a",100000));let changed=state(vec![song("c"),song("b")],false,"a");let out=undo.undo(&changed,"other-version");assert_eq!(out.undone,row(&f,"undoChangedQueue")["result"].as_bool().unwrap());assert!(out.write.is_none());
}
