use folia_omni::add_songs_to_playlist_with;
use serde_json::{Value,json};
use std::cell::RefCell;
fn scenario(len:usize)->Vec<(String,bool)>{(1..=len).map(|_|("pa-p".to_owned(),true)).collect()}
fn run(
    sources:&[(String,bool)],
    accepts:bool,
    playlist_type:&str,
    fail_at:Option<usize>,
    refresh_fails:bool,
    calls:&RefCell<Vec<Vec<String>>>,
    refreshes:&RefCell<usize>,
)->Result<(),Value>{
    add_songs_to_playlist_with(sources,"pa-p",playlist_type,accepts,|batch|{
        calls.borrow_mut().push(batch.iter().map(|index|((*index)+1).to_string()).collect());
        if fail_at==Some(calls.borrow().len()){return Err(json!({"name":"Error","message":"batch bad"}))}
        Ok(())
    },||{
        *refreshes.borrow_mut()+=1;
        if refresh_fails{return Err(json!({"name":"Error","message":"refresh bad"}))}
        Ok(())
    })
}
#[test]
fn playlist_add_matches_upstream_fixture(){
    let fixture:Value=serde_json::from_str(include_str!("fixtures/playlist-add-fixture.json")).unwrap();
    let sources=scenario(101);let calls=RefCell::new(Vec::new());let refreshes=RefCell::new(0);
    assert!(run(&sources,true,"playlist",None,false,&calls,&refreshes).is_ok());
    assert_eq!(json!(calls.borrow().clone()),fixture["success"]["calls"]);
    assert_eq!(json!(*refreshes.borrow()),fixture["success"]["refreshes"]);
    calls.borrow_mut().clear();*refreshes.borrow_mut()=0;
    let error=run(&sources,true,"playlist",Some(2),false,&calls,&refreshes).unwrap_err();
    assert_eq!(error,fixture["partialFailure"]["error"]);
    assert_eq!(json!(calls.borrow().clone()),fixture["partialFailure"]["calls"]);
    assert_eq!(json!(*refreshes.borrow()),fixture["partialFailure"]["refreshes"]);
    calls.borrow_mut().clear();*refreshes.borrow_mut()=0;
    assert!(run(&sources[..1],true,"playlist",None,true,&calls,&refreshes).is_ok());
    assert_eq!(json!(calls.borrow().clone()),fixture["refreshFailure"]["calls"]);
    assert_eq!(json!(*refreshes.borrow()),fixture["refreshFailure"]["refreshes"]);
    calls.borrow_mut().clear();*refreshes.borrow_mut()=0;
    assert_eq!(run(&sources[..1],false,"playlist",None,false,&calls,&refreshes).unwrap_err(),fixture["refusedPlaylist"]["error"]);
    assert!(calls.borrow().is_empty());assert_eq!(*refreshes.borrow(),0);
    let local=vec![("<local>".to_owned(),true)];
    assert_eq!(run(&local,true,"playlist",None,false,&calls,&refreshes).unwrap_err(),fixture["localSong"]["error"]);
    assert_eq!(run(&sources[..1],true,"album",None,false,&calls,&refreshes).unwrap_err(),fixture["wrongType"]["error"]);
    assert!(run(&[],true,"playlist",None,false,&calls,&refreshes).is_ok());
}
