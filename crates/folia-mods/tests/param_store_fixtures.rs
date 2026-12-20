use folia_mods::{FoliumParamStore,normalize_folium_params_payload};
use serde_json::{Value,json};
#[test]
fn param_store_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/param-store-fixture.json")).unwrap();
 assert_eq!(normalize_folium_params_payload(&json!({"a":{"x":1},"bad":null,"arr":[1],"num":2,"nested":{"ok":true}})),fixture["normalize"]);
 let mut store=FoliumParamStore::new();
 store.replace_all(&json!({"s1":{"a":1}}));
 assert_eq!(*store.snapshot(),fixture["initial"]);
 store.set_values("s1",&json!({"b":2}));
 assert_eq!(*store.snapshot(),fixture["merged"]);
 store.set_values("sec",&json!({"keep":1,"secret":2}));
 store.exclude_secret_keys("sec",&["secret".into()]);
 assert_eq!(*store.snapshot(),fixture["afterExclude"]);
 store.set_values("sec",&json!({"secret":3,"other":4}));
 assert_eq!(*store.snapshot(),fixture["afterSecretWrite"]);
 store.replace_all(&json!({"sec":{"secret":5,"other":6},"bad":[1]}));
 assert_eq!(*store.snapshot(),fixture["afterImport"]);
 store.reset_scope("sec");
 assert_eq!(*store.snapshot(),fixture["afterReset"]);
 let schema=vec![json!({"type":"text","key":"name","label":"Name","default":"d"}),json!({"type":"secret","key":"token","label":"Token"})];
 assert_eq!(store.access_get("access",&schema),fixture["accessInitial"]);
 store.access_set("access",&schema,&json!({"name":"n","token":"x","unknown":"u"}));
 assert_eq!(store.access_get("access",&schema),fixture["accessAfterSet"]["get"]);
 assert_eq!(store.snapshot().get("access").cloned().unwrap_or(Value::Null),fixture["accessAfterSet"]["stored"]);
}
