use folia_mods::{MissingSelectionsCache, RestoreAction, missing_selections, owner_of_mode, read_saved_mode, restore_saved_selection_actions};
use serde_json::{Value,json};

fn actions(vis_saved:Option<&str>,bg_saved:Option<&str>,vis:&str,bg:&str,registered:bool)->Vec<RestoreAction>{
 restore_saved_selection_actions(vis_saved,bg_saved,vis,bg,|mode|registered&&mode=="mod:mm:viz",|mode|registered&&mode=="mod:mm:bg")
}
#[test]
fn missing_entries_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/missing-entries-fixture.json")).unwrap();
 assert_eq!(actions(Some("mod:mm:viz"),Some("mod:mm:bg"),"classic","particles",false),Vec::new());
 assert_eq!(fixture["afterUnregistered"]["visualizerMode"],json!("classic"));
 assert_eq!(actions(Some("mod:mm:viz"),Some("mod:mm:bg"),"classic","particles",true),vec![RestoreAction::Visualizer("mod:mm:viz".into()),RestoreAction::Background("mod:mm:bg".into())]);
 assert_eq!(fixture["afterRegistered"]["visualizerMode"],json!("mod:mm:viz"));
 assert_eq!(fixture["afterRegistered"]["random"],json!(true));
 assert_eq!(actions(Some("plain"),Some("mod:mm:bg"),"mod:mm:viz","mod:mm:bg",true),Vec::new());
 assert_eq!(fixture["nonModSaved"]["visualizerMode"],json!("mod:mm:viz"));
 assert_eq!(read_saved_mode(Some("mod:a:x")),Some("mod:a:x"));
 assert_eq!(read_saved_mode(Some("plain")),None);
 assert_eq!(owner_of_mode("mod:owner:name"),"owner");
 assert_eq!(owner_of_mode("mod:"),"");
 assert_eq!(owner_of_mode("plain"),"plain");
 let missing=missing_selections(Some("mod:mm:viz"),Some("mod:zz:bg"),|_|false,|_|false);
 assert_eq!(missing,vec![json!({"kind":"visualizer","mode":"mod:mm:viz","modId":"mm"}),json!({"kind":"background","mode":"mod:zz:bg","modId":"zz"})]);
 let mut cache=MissingSelectionsCache::default();
 let first=cache.snapshot(&missing);
 let second=cache.snapshot(&missing);
 assert_eq!(first.0,second.0);
 assert_eq!(first.1,second.1);
 let empty=cache.snapshot(&[]);
 assert!(empty.1>first.1);
}
