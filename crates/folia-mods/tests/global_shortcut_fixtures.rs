use folia_mods::{FoliumRegistryEntry,describe_missing_folium_global_shortcut,folium_global_shortcut_ids,parse_folium_command_id,project_folium_global_shortcut_commands};
use serde_json::{Value,json};
fn entry(mod_id:&str,name:&str,shortcut:bool)->FoliumRegistryEntry{FoliumRegistryEntry{id:format!("{}:{}",mod_id,name),mod_id:mod_id.into(),name:name.into(),def:json!({"globalShortcut":shortcut,"def":{"label":{"en":if name=="zed"{"Zed"}else if name=="one"{"One"}else{"Plain"}}}})}}
#[test]
fn global_shortcuts_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/global-shortcut-fixture.json")).unwrap();
 let entries=vec![entry("zz","zed",true),entry("zz","plain",false),entry("aa","one",true)];
 assert_eq!(json!(folium_global_shortcut_ids(&entries)),fixture["ids"]);
 let names=|id:&str|match id{"zz"=>"Zulu".into(),"aa"=>"Alpha".into(),_=>id.into()};
 let commands=project_folium_global_shortcut_commands(&entries,"en",names);
 assert_eq!(json!(commands),fixture["commands"]);
 assert_eq!(describe_missing_folium_global_shortcut("folium:zz:zed",&commands,names,None),fixture["missingInactive"]);
 assert_eq!(describe_missing_folium_global_shortcut("folium:aa:gone",&commands,names,Some("started")),fixture["missingRunning"]);
 for (id,index) in [("x",0),("folium:",1),("folium:Bad:ok",2),("folium:ok:Bad",3),("folium:ok:a:b",4)]{assert_eq!(describe_missing_folium_global_shortcut(id,&commands,names,None),fixture["malformed"][index])}
 assert_eq!(describe_missing_folium_global_shortcut("folium:aa:one",&commands,names,None),fixture["offeredMissing"]);
 assert_eq!(parse_folium_command_id("folium:aa:gone"),Some(("aa".into(),"gone".into())));
 assert_eq!(describe_missing_folium_global_shortcut("folium:zz:gone",&commands,names,None)["reason"],json!("mod-inactive"));
}
