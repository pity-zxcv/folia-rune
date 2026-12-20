use folia_mods::{FoliumPageStoreCache, resolve_source_host_id, validate_source_page_host_id, validate_sources_access};
use serde_json::{Value,json};

#[test]
fn sources_service_access_and_page_store_cache_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/sources-service-fixture.json")).unwrap();
 let sources=json!([{"localId":"local","id":"folium:sm:local"},{"id":"direct"}]);
 assert_eq!(validate_sources_access(true,"main","sources.register"),Ok(()));
 assert_eq!(validate_sources_access(false,"main","sources.register").unwrap_err(),fixture["notSource"]["register"]["error"]);
 assert_eq!(validate_sources_access(false,"main","sources.pageStore").unwrap_err(),fixture["notSource"]["pageStore"]["error"]);
 assert_eq!(validate_sources_access(true,"export","sources.register").unwrap_err(),fixture["exportContext"]["register"]["error"]);
 assert_eq!(validate_sources_access(true,"export","sources.pageStore").unwrap_err(),fixture["exportContext"]["pageStore"]["error"]);
 assert_eq!(resolve_source_host_id(&sources,"local"),Some("folium:sm:local".into()));
 assert_eq!(resolve_source_host_id(&sources,"folium:sm:local"),Some("folium:sm:local".into()));
 let host=validate_source_page_host_id(Some("folium:sm:local"),"local").unwrap();
 let mut cache=FoliumPageStoreCache::default();let mut makes=0;
 let first=cache.get_or_insert_with(&host,|id|{makes+=1;json!({"id":id,"key":format!("store:{id}")})});
 let second=cache.get_or_insert_with(&host,|id|{makes+=1;json!({"id":id,"key":format!("store:{id}")})});
 assert_eq!(first,fixture["pageLocal"]["value"]);
 assert_eq!(second,fixture["pageHost"]["value"]);
 assert_eq!(makes,fixture["calls"].as_array().unwrap().len() as u64);
 assert!(fixture["sameStore"].as_bool().unwrap());
 assert_eq!(validate_source_page_host_id(None,"none").unwrap_err(),fixture["pageUnknown"]["error"]);
}
