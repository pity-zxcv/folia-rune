use folia_store::SettingsAnchorRegistry;
use serde_json::Value;
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
#[test]
fn settings_anchor_registry_matches_upstream_fixture_semantics(){
 let f:Value=serde_json::from_str(include_str!("fixtures/onboarding-anchor-fixture.json")).unwrap();
 let compare=|a:usize,b:usize|{let rank=|x|match x{1=>1,2=>2,_=>3};if rank(a)<rank(b){4}else{0}};
 let mut store=SettingsAnchorRegistry::new(compare);store.subscribe();
 let b=store.register("b","B",2);assert_eq!(store.ids(),row(&f,"anchors")["afterB"].as_array().unwrap().iter().map(|x|x.as_str().unwrap().to_owned()).collect::<Vec<_>>());
 let a1=store.register("a","A",1);assert_eq!(store.ids(),row(&f,"anchors")["sorted"].as_array().unwrap().iter().map(|x|x.as_str().unwrap().to_owned()).collect::<Vec<_>>());
 let version=store.snapshot_version();let c=store.register("c","C",3);store.unregister(c);assert_eq!(store.ids(),vec!["a","b"]);assert!(store.snapshot_version()>version);
 store.unregister(b);assert_eq!(store.ids(),row(&f,"anchors")["afterRemove"].as_array().unwrap().iter().map(|x|x.as_str().unwrap().to_owned()).collect::<Vec<_>>());
 let a2=store.register("a","A",1);store.unregister(a1);assert_eq!(store.ids(),row(&f,"anchors")["afterStrict"].as_array().unwrap().iter().map(|x|x.as_str().unwrap().to_owned()).collect::<Vec<_>>());
 assert!(store.snapshot()[0]["token"].as_u64().unwrap()==a2 as u64);store.unregister(a2);
}
