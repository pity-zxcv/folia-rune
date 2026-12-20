use folia_mods::{folium_beat_patch_reaches_store,folium_mode_write_changes,folium_set_background_outcome,folium_set_mode_changed,folium_signature_changed,folium_tuning_write_reaches_store};
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
fn out(f:&Value,label:&str)->bool{row(f,label)["out"].as_bool().unwrap()}
#[test]
fn host_visualizer_write_decisions_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/visualizer-write-fixture.json")).unwrap();
 assert_eq!(folium_mode_write_changes("sonnet","sonnet",false),out(&f,"modeChanges:sameNoRandom"));
 assert_eq!(folium_mode_write_changes("sonnet","tempera",false),out(&f,"modeChanges:different"));
 assert_eq!(folium_mode_write_changes("sonnet","sonnet",true),out(&f,"modeChanges:sameRandom"));
 assert_eq!(folium_set_mode_changed("sonnet",false,"sonnet",false),out(&f,"setMode:sameNoRandom"));
 assert_eq!(folium_set_mode_changed("sonnet",true,"sonnet",false),out(&f,"setMode:sameRandom"));
 assert_eq!(folium_set_mode_changed("sonnet",false,"tempera",false),out(&f,"setMode:different"));
 assert_eq!(folium_set_background_outcome(false,"latent","latent"),out(&f,"background:unknown"));
 assert_eq!(folium_set_background_outcome(true,"latent","latent"),out(&f,"background:same"));
 assert_eq!(folium_set_background_outcome(true,"latent","sora"),out(&f,"background:different"));
 assert_eq!(folium_tuning_write_reaches_store(true,true,&json!({})),out(&f,"tuning:empty"));
 assert_eq!(folium_tuning_write_reaches_store(false,false,&json!({"mgDensity":0.7})),out(&f,"tuning:unknownMode"));
 assert!(folium_tuning_write_reaches_store(true,true,&json!({"mgDensity":0.7})));
 assert_eq!(folium_signature_changed(&json!({"mgDensity":1}),&json!({"mgDensity":0.7})),out(&f,"tuning:write"));
 assert_eq!(folium_signature_changed(&json!({"mgDensity":0.7}),&json!({"mgDensity":0.7})),out(&f,"tuning:same"));
 assert_eq!(folium_beat_patch_reaches_store(&json!({})),out(&f,"beat:empty"));
 assert_eq!(folium_signature_changed(&json!({"scale":1,"antialias":"auto"}),&json!({"scale":1,"antialias":"off"})),out(&f,"quality:write"));
 assert_eq!(folium_signature_changed(&json!({"scale":1,"antialias":"off"}),&json!({"scale":1,"antialias":"off"})),out(&f,"quality:same"));
}
