use folia_mods::{FoliumAccountKeys,project_folium_account};
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
fn summary(over:Value)->Value{let mut s=json!({"providerId":"qq","status":"ready","requiresAccount":true,"user":null});for(k,v)in over.as_object().unwrap(){s[k.clone()]=v.clone()}s}
#[test]
fn folium_account_projection_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/folium-account-fixture.json")).unwrap();
 let mut keys=FoliumAccountKeys::new("00112233445566778899aabbccddeeff");
 assert_eq!(keys.key_of("qq",&json!("user-1")),row(&f,"key")["out"]);
 assert_eq!(keys.key_of("qq",&json!(123)),row(&f,"keyNumber")["out"]);
 let cases=[
  ("none",summary(json!({"status":"anonymous"}))),
  ("unknown",summary(json!({"status":"error"}))),
  ("noacct",summary(json!({"requiresAccount":false,"user":{"id":"x","nickname":"n"}}))),
  ("user",summary(json!({"user":{"id":"user-1","nickname":"Nick","avatarUrl":"avatar"}}))),
  ("emptyAvatar",summary(json!({"user":{"id":"user-1","nickname":7,"avatarUrl":""}}))),
 ];
 for(label,input)in cases{assert_eq!(project_folium_account(&input,&mut keys),row(&f,label)["out"],"{label}")}
}
