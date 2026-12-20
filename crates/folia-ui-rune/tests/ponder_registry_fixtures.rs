use folia_ui_rune::{choose_ponder_hover_target,PonderTargetRegistry,PONDER_TARGET_CATEGORIES};
use serde_json::{Value,json};
#[test]
fn ponder_registry_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/ponder-registry-fixture.json")).unwrap();
 assert_eq!(PONDER_TARGET_CATEGORIES.iter().map(|x|json!(x)).collect::<Vec<_>>(),serde_json::from_value::<Vec<Value>>(f["before"]["categories"].clone()).unwrap());
 assert_eq!(f["before"]["count"].as_u64().unwrap(),56);
 let target=|id:&str,category:&str|json!({"id":id,"category":category,"title":format!("t-{id}"),"description":format!("d-{id}")});
 let mut registry=PonderTargetRegistry::default();
 assert!(registry.register(target("zz-mod:test","playback")));
 assert!(registry.register(target("aa-mod:test","appearance")));
 assert!(!registry.register(target("zz-mod:test","playback")));
 assert_eq!(registry.find("zz-mod:test")["title"],f["after"]["find"]);
 assert!(registry.find("not-there").is_null());
 assert_eq!(registry.list().iter().map(|x|x["id"].as_str().unwrap().to_string()).collect::<Vec<_>>(),vec!["aa-mod:test","zz-mod:test"]);
 assert_eq!(registry.by_category()[0]["category"],"playback");
 assert!(registry.unregister("zz-mod:test"));assert!(!registry.unregister("zz-mod:test"));assert!(registry.unregister("aa-mod:test"));
 let matches=vec![json!({"id":"low","depth":2,"priority":9}),json!({"id":"deep","depth":4,"priority":0}),json!({"id":"tie-first","depth":4,"priority":1}),json!({"id":"tie-second","depth":4,"priority":1})];
 assert_eq!(choose_ponder_hover_target(&matches).unwrap()["id"],"tie-first");
}
