use folia_mods::{pick_onboarding_external_sources,pick_onboarding_sources,resolve_sources_onboarding_choices};
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
fn source_rows()->Vec<Value>{vec![
 json!({"sourceId":"host1","tier":"host","name":"Host One","keepForMatching":false,"enableNotice":null,"takeover":false}),
 json!({"sourceId":"builtin1","tier":"builtin","name":{"en":"Built"},"keepForMatching":true,"enableNotice":{"en":"notice"},"takeover":false}),
 json!({"sourceId":"override1","tier":"override","name":null,"keepForMatching":false,"enableNotice":null,"takeover":false}),
 json!({"sourceId":"takeover1","tier":"override","name":"Take","keepForMatching":true,"enableNotice":null,"takeover":true}),
 json!({"sourceId":"external1","tier":"mod","name":"Mod","keepForMatching":false,"enableNotice":null,"takeover":false}),
]}
#[test]
fn onboarding_pure_decisions_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/onboarding-anchor-fixture.json")).unwrap();let rows=source_rows();
 let picked=pick_onboarding_sources(&rows);assert_eq!(picked,row(&f,"pickSources")["out"].as_array().unwrap().clone());
 let mut external_rows=rows.clone();external_rows.push(json!({"sourceId":"held"}));
 let externals=pick_onboarding_external_sources(&json!({"gone1":{"awesome":"aw1"},"gone2":{"awesome":"aw2"},"held":{"awesome":"aw3"},"noawesome":{}}),&external_rows);assert_eq!(externals,row(&f,"pickExternals")["out"].as_array().unwrap().clone());
 assert_eq!(resolve_sources_onboarding_choices(&picked,&[]),row(&f,"choicesNone")["out"]);
 assert_eq!(resolve_sources_onboarding_choices(&picked,&["builtin1".to_owned(),"override1".to_owned(),"missing".to_owned()]),row(&f,"choicesSome")["out"]);
}
