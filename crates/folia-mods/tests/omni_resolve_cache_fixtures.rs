use folia_mods::FoliumResolveCache;
use serde_json::{Value,json};
fn norm(value:&Value)->Value{match value{Value::Number(n)=>json!(n.as_f64().unwrap()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),v=>v.clone()}}
#[test]
fn resolve_cache_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/resolve-cache-fixture.json")).unwrap();
 let mut cache=FoliumResolveCache::new();
 cache.keep("p","a",json!({"id":"a"}),1000.0);
 assert_eq!(norm(&cache.read("p","a",1000.0).unwrap()),norm(&fixture["hit"]["read"]));
 assert_eq!(norm(&cache.read("p","a",600999.0).unwrap()),norm(&fixture["beforeExpiry"]["read"]));
 assert!(cache.read("p","a",601000.0).is_none());
 assert!(cache.read("p","a",601001.0).is_none());
 cache.keep("p","none",Value::Null,2000.0);
 assert_eq!(norm(&cache.read("p","none",2000.0).unwrap()),norm(&fixture["nullHit"]));
 assert!(cache.read("p","missing",2000.0).is_none());
 cache.keep("p","a",json!({"id":"new"}),3000.0);
 assert_eq!(norm(&cache.read("p","a",3000.0).unwrap()),norm(&fixture["replaced"]));
 cache.forget_where(|provider|provider=="p");
 assert!(cache.read("p","a",3000.0).is_none());
 assert!(cache.read("p","none",3000.0).is_none());
}
