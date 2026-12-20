use folia_omni::{omni_is_song_liked,omni_provider_label,omni_provider_naming,omni_provider_search_kinds,omni_provider_summary,omni_sources_not_shown};
use serde_json::{Value,json};
fn norm(value:&Value)->Value{match value{Value::Number(n)=>json!(n.as_f64().unwrap()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),v=>v.clone()}}
#[test]
fn omni_projection_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/omni-projection-fixture.json")).unwrap();
 let p=json!({"id":"op-p","displayName":"D-op-p","shortName":"","shortNameKey":"key.p","capabilities":{"auth":true,"albums":true,"playlists":true,"search":true},"availability":{"configured":false,"reason":"no"},"search":{"searchSongs":true,"searchAlbums":true,"searchPlaylists":true}});
 let account=json!({"status":"signed-in","user":{"id":"u"},"collections":[{"id":"c"}],"likedSongIds":["1",2],"wantedLikes":{"2":false,"3":true},"hydration":"ready","freshness":"fresh","lastUpdatedAt":7,"error":"e"});
 assert_eq!(norm(&omni_provider_summary(&p,Some(&account))),norm(&fixture["summaries"].as_array().unwrap().iter().find(|row|row["providerId"]=="op-p").unwrap()));
 let q=json!({"id":"op-q","displayName":"D-op-q","shortName":"ShortQ","capabilities":{"auth":false,"search":false},"search":{"searchSongs":true}});
 let signed_out=json!({"status":"anonymous","user":null,"collections":[],"likedSongIds":[],"wantedLikes":{},"hydration":"ready","freshness":"fresh"});
 assert_eq!(omni_provider_summary(&q,Some(&signed_out)),fixture["matching"].as_array().unwrap().iter().find(|row|row["providerId"]=="op-q").unwrap().clone());
 assert_eq!(json!(omni_sources_not_shown(&["op-p".into(),"op-q".into(),"op-r".into()],&json!({"op-p":"enabled","op-q":"matching","op-r":"disabled"}))),fixture["notShown"]);
 assert_eq!(omni_provider_naming(Some(&p)),fixture["naming"]["p"]);
 assert_eq!(omni_provider_naming(Some(&q)),fixture["naming"]["q"]);
 assert_eq!(omni_provider_naming(None),fixture["naming"]["missing"]);
 assert_eq!(omni_provider_label(Some(&p),"op-p"),fixture["labels"]["p"]);
 assert_eq!(omni_provider_label(Some(&q),"op-q"),fixture["labels"]["q"]);
 assert_eq!(omni_provider_label(None,"missing"),fixture["labels"]["missing"]);
 assert_eq!(json!(omni_provider_search_kinds(Some(&p))),fixture["searchKinds"]["p"]);
 assert_eq!(json!(omni_provider_search_kinds(Some(&q))),fixture["searchKinds"]["q"]);
 assert!(omni_provider_search_kinds(None).is_empty());
 for (media,key) in [(json!("1"),"one"),(json!("2"),"twoWantedFalse"),(json!(2),"twoNumeric"),(json!("3"),"threeWanted"),(json!("4"),"none")]{assert_eq!(omni_is_song_liked("online","op-p",&media,true,Some(&account)),fixture["likes"][key].as_bool().unwrap(),"{}",key)}
 assert_eq!(omni_is_song_liked("online","op-q",&json!("1"),false,Some(&json!({"likedSongIds":["1"]}))),fixture["likes"]["matching"].as_bool().unwrap());
}
