use folia_mods::{FoliumSourceRegistry, check_folium_source_definition, folium_source_host_id};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

fn normalize_numbers(value:&Value)->Value{
 match value{Value::Number(n)=>n.as_f64().and_then(|n|(n.fract()==0.0).then(||Value::from(n as i64))).unwrap_or_else(||value.clone()),Value::Array(a)=>Value::Array(a.iter().map(normalize_numbers).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),normalize_numbers(v))).collect()),_=>value.clone()}
}

#[test]
fn source_registry_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/source-registry-fixture.json")).expect("fixture");
 let no_sources=json!({"id":"mod"});
 let declared=json!({"id":"mod","sources":[{"localId":"local","id":"resolved"}]});
 let empty_decl=json!({"id":"mod","sources":[]});
 assert_eq!(json!([folium_source_host_id(&no_sources,"local"),folium_source_host_id(&declared,"local"),folium_source_host_id(&empty_decl,"local")]),fixture["hostIds"]);
 let valid=json!({"id":"local","displayName":"Display","capabilities":{}});
 let mut registry=FoliumSourceRegistry::default();
 assert_eq!(registry.register(&no_sources,&valid,true).unwrap().id,fixture["registeredStopped"]);
 let invalids=[Value::Null,json!({}),json!({"id":"","displayName":"D","capabilities":{}}),json!({"id":"x","displayName":null,"capabilities":{}}),json!({"id":"x","displayName":"D","shortName":1,"capabilities":{}}),json!({"id":"x","displayName":"D","capabilities":null})];
 assert_eq!(json!(invalids.iter().map(|value|check_folium_source_definition(value).err()).collect::<Vec<_>>()),fixture["definitionErrors"]);
 let err=registry.register(&empty_decl,&valid,true).unwrap_err();
 assert_eq!(json!(err),fixture["undeclaredError"]);
 let disabled_mod=json!({"id":"mod","sources":[{"localId":"local","id":"disabled-id","state":"disabled"}]});
 assert_eq!(registry.register(&disabled_mod,&valid,false).unwrap().id,fixture["disabled"]);

 let mod_info=json!({"id":"notice-mod","sources":[{"localId":"local","id":"notice-host"}]});
 let handle=registry.register(&mod_info,&valid,false).unwrap();
 assert_eq!(json!(handle.id),fixture["activeId"]);
 assert_eq!(json!(registry.list_source_ids_of("notice-mod")),fixture["listed"]);
 assert_eq!(registry.get_snapshot("notice-host").unwrap(),fixture["registryEntry"]);
 let notices=Rc::new(RefCell::new(Vec::new()));
 let target=notices.clone();
 registry.add_notice_tell("notice-host",move |notice|target.borrow_mut().push(notice.clone()));
 for notice in [
  json!({"text":"Hello","type":"error","nonce":1,"durationMs":50}),
  json!({"text":"Bad type","type":"bad"}),
  json!({"text":""}),
  Value::Null,
  json!({"text":"Numbers","nonce":null,"durationMs":null}),
 ] { registry.notify(&handle,&notice); }
 assert_eq!(normalize_numbers(&json!(notices.borrow().clone())),fixture["notices"]);
 assert!(registry.unregister(&handle));
 assert_eq!(json!(registry.get_snapshot("notice-host")),fixture["afterUnregister"]["get"]);
 assert_eq!(json!(registry.list_source_ids_of("notice-mod")),fixture["afterUnregister"]["ids"]);
}
