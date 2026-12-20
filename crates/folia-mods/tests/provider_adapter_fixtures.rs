use folia_mods::{folium_provider_mark, folium_provider_names, normalize_folium_provider_song, plan_folium_provider_presence, project_folium_provider_availability, FoliumSourceParts};
use serde_json::{Map, Value, json};

fn key(value:&Value,_:&str)->Option<String>{value.as_str().filter(|v|!v.is_empty()).map(|v|format!("key:{v}"))}
fn now(value:&Value,_:&str)->String{value.as_str().map(|v|format!("now:{v}")).unwrap_or_default()}
fn normalize_numbers(value:&Value)->Value{
 match value{Value::Number(n)=>n.as_f64().and_then(|n|(n.fract()==0.0).then(||Value::from(n as i64))).unwrap_or_else(||value.clone()),Value::Array(a)=>Value::Array(a.iter().map(normalize_numbers).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),normalize_numbers(v))).collect()),_=>value.clone()}
}

#[test]
fn provider_adapter_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/provider-adapter-fixture.json")).expect("fixture");
 let mut parts_map=Map::new();
 for key in ["search","songs","external","surface"] { parts_map.insert(key.into(),json!({})); }
 let parts=FoliumSourceParts{parts:parts_map,custom:vec![],routes:vec!["external".into(),"surface".into()]};
 let def=json!({"id":"local","displayName":"Display","shortName":"Short","mark":{"letter":"D","color":"#fff"}});
 assert_eq!(json!(plan_folium_provider_presence(&parts,&def,true,true,false,false)),fixture["presence"]);
 assert_eq!(folium_provider_names("host",&def,now),json!({"displayName":"now:Display","shortName":"now:Short"}));
 assert_eq!(folium_provider_mark(&def).unwrap(),fixture["mark"]);
 assert_eq!(project_folium_provider_availability(&json!({"configured":true,"message":"Message"}),key),fixture["availability"]);
 let already=json!({"id":"hostsong","sourceRef":{"kind":"online","providerId":"host","mediaId":"m"}});
 assert_eq!(normalize_folium_provider_song("host",&already).unwrap(),fixture["normalizedAlready"]);
 assert_eq!(normalize_numbers(&normalize_folium_provider_song("host",&json!({"id":"s","title":"Song"})).unwrap()),fixture["normalizedDto"]);
 assert_eq!(json!(normalize_folium_provider_song("host",&json!({"id":"","title":"bad"})).unwrap_err()),fixture["normalizeError"]);

 let empty_parts=FoliumSourceParts{parts:Map::new(),custom:vec![],routes:vec![]};
 let plain_def=json!({"id":"local","displayName":"","mark":{"letter":"X"}});
 assert_eq!(json!(plan_folium_provider_presence(&empty_parts,&plain_def,false,false,false,false)),fixture["plain"]["presence"]);
 assert_eq!(json!(folium_provider_mark(&plain_def)),fixture["plain"]["mark"]);
 assert_eq!(folium_provider_names("host",&plain_def,now),json!({"displayName":"now:","shortName":"now:"}));
}
