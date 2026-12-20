use folia_hifi::hifi_blocks_automix;
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->bool{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()["out"].as_bool().unwrap()}
fn songs()->(Value,Value,Value,Value){
 (json!({"id":"l1","isLocal":true,"localRef":{"songId":"l1"}}),json!({"id":"l2","isLocal":true,"localRef":{"songId":"l2"}}),json!({"id":"n","isNavidrome":true,"navidromeData":{"id":"n"}}),json!({"id":"o","sourceRef":{"kind":"online","providerId":"qq","mediaId":"o"}}))
}
#[test]
fn hifi_automix_gate_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-automix-fixture.json")).unwrap();let(l1,l2,navi,online)=songs();
 let case=|route:&str,queue:Vec<Value>,song:Option<Value>,lp:&str,fm:bool,hifi:bool|hifi_blocks_automix(route,&queue,song.as_ref(),lp,fm,move |_k,_s|hifi);
 assert_eq!(case("web",vec![l1.clone(),l2.clone()],Some(l1.clone()),"all",false,true),row(&f,"currentLocal"));
 assert_eq!(case("hifi",vec![l1.clone(),l2.clone()],Some(l1.clone()),"all",false,false),row(&f,"alreadyHifi"));
 assert_eq!(case("web",vec![l1.clone(),l2.clone()],Some(l1.clone()),"all",false,false),row(&f,"currentWebRoute"));
 assert_eq!(case("web",vec![online.clone(),l1.clone()],Some(online.clone()),"all",false,true),row(&f,"currentOnline"));
 assert_eq!(case("web",vec![l1.clone(),l2.clone()],Some(l1.clone()),"all",false,true),row(&f,"nextLocal"));
 assert_eq!(case("web",vec![l1.clone(),l2.clone()],Some(l1.clone()),"all",false,false),row(&f,"nextWebRoute"));
 assert_eq!(case("web",vec![l1.clone(),navi.clone()],Some(l1.clone()),"all",false,true),row(&f,"navidromeNext"));
 assert_eq!(case("web",vec![l1.clone()],Some(online.clone()),"all",false,true),row(&f,"noNext"));
 assert_eq!(case("web",vec![l1.clone(),l2.clone()],Some(l2.clone()),"all",false,true),row(&f,"loopWrap"));
 assert_eq!(case("web",vec![l1.clone(),l2.clone()],Some(l2.clone()),"off",false,true),row(&f,"noWrap"));
 assert_eq!(case("web",vec![l1.clone(),l2.clone()],Some(l2.clone()),"all",true,true),row(&f,"fmNoWrap"));
}
