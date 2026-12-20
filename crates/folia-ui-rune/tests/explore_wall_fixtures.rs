use folia_ui_rune::{build_explore_tiles, explore_face_of, further_reads_asked, further_reads_of, handed_entries_projection, has_explore_wall_entries, mark_playing_tile, page_entry_count_of, sections_of_tiles, summary_of_section, with_one_more_read, ENOUGH_ENTRIES, MAX_FURTHER_READS};
use serde_json::{Value,json};
use std::collections::HashSet;
fn norm(value:&Value)->Value{match value{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||value.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),_=>value.clone()}}
fn eq(a:&Value,b:&Value)->bool{norm(a)==norm(b)}
fn t(key:&str)->String{format!("<{key}>")}
fn fixture_items()->Vec<Value>{
 let song=|id:&str|json!({"source":{"kind":"online","providerId":"p"},"mediaId":id,"id":id,"name":"Song","durationMs":1000,"artists":[{"name":" A "},{"name":""},{"name":"B"}],"album":{"coverUrl":format!("cover-{id}")}});
 let coll=|kind:&str,id:&str,extra:Value|{let mut c=json!({"type":kind,"id":id,"name":format!("{kind} {id}"),"coverUrl":format!("cover-{id}"),"artists":[{"name":"  Artist X  "}],"creator":{"nickname":"Creator"}});if let Some(obj)=extra.as_object(){for(k,v)in obj{c[k]=v.clone()}}c};
 vec![
  json!({"kind":"song","song":song("s1"),"subtitle":"Own sub","wideCoverUrl":"wide1"}),
  json!({"kind":"collection","collection":coll("album","a1",json!({})),"wideCoverUrl":"widea"}),
  json!({"kind":"collection","collection":coll("artist","ar1",json!({})),"wideCoverUrl":"wideart"}),
  json!({"kind":"collection","collection":coll("playlist","p1",json!({})),"isMix":true}),
  json!({"kind":"song","song":song("s1")}),
 ]
}
#[test]
fn explore_wall_model_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/explore-wall-fixture.json")).unwrap();
 assert_eq!(ENOUGH_ENTRIES,fixture["enough"]);assert_eq!(MAX_FURTHER_READS,fixture["max"]);
 let items=fixture_items();
 for (item,want) in items.iter().zip(fixture["face"].as_array().unwrap()){assert!(eq(&explore_face_of(item,t),want))}
 let sections=json!([{"id":"own","title":"Own","items":[items[0].clone()]},{"id":"feed","title":"Feed","items":items},{"id":"empty","title":"Empty","items":[]}]);
 let sections=sections.as_array().unwrap();
 assert_eq!(has_explore_wall_entries(None),fixture["hasEntries"][0]);
 assert_eq!(has_explore_wall_entries(Some(&json!({"sections":[]}))),fixture["hasEntries"][1]);
 assert_eq!(has_explore_wall_entries(Some(&json!({"sections":sections}))),fixture["hasEntries"][2]);
 let own=HashSet::from(["own".to_string()]);
 let tiles=build_explore_tiles(sections,t,&own);
 assert!(eq(&json!(tiles),&fixture["tiles"]));
 assert!(eq(&json!(sections_of_tiles(&tiles)),&fixture["sections"]));
 assert_eq!(json!(sections_of_tiles(&tiles).iter().map(|section|summary_of_section(section,t)).collect::<Vec<_>>()),fixture["summary"]);
 let current=items[0]["song"].clone();
 let marked=mark_playing_tile(&tiles,Some(&current)).iter().map(|tile|json!({"id":tile["id"],"section":tile["section"]})).collect::<Vec<_>>();
 assert_eq!(json!(marked),fixture["marked"]);
 assert_eq!(further_reads_asked(None,1)as u64,fixture["reads"]["asked"][0]);assert_eq!(further_reads_asked(Some(&json!({"read":1,"count":2})),1)as u64,fixture["reads"]["asked"][1]);assert_eq!(further_reads_asked(Some(&json!({"read":1,"count":2})),2)as u64,fixture["reads"]["asked"][2]);
 assert_eq!(with_one_more_read(None,2),fixture["reads"]["one"][0]);assert_eq!(with_one_more_read(Some(&json!({"read":2,"count":3})),2),fixture["reads"]["one"][1]);assert_eq!(with_one_more_read(Some(&json!({"read":1,"count":3})),2),fixture["reads"]["one"][2]);
 assert_eq!(json!(page_entry_count_of(&tiles,&own)),fixture["reads"]["count"]);
 let feeds=[
  (None,"over"),(Some(json!({"status":"loading"})),"over"),(Some(json!({"status":"ready","refreshing":true})),"wait"),(Some(json!({"status":"ready","loadingMore":true})),"wait"),
  (Some(json!({"status":"ready","nextCursor":"x","moreFailed":false})),"ask"),(Some(json!({"status":"ready","nextCursor":"x","moreFailed":false})),"over"),(Some(json!({"status":"ready","nextCursor":"x","moreFailed":false})),"over"),
  (Some(json!({"status":"ready","nextCursor":"x","moreFailed":true})),"over"),(Some(json!({"status":"ready","nextCursor":null})),"over")];
 let counts=[0,0,0,0,20,96,20,20,20];let asked=[0,0,0,0,0,0,4,0,0];
 for (i,((feed,want),(entry_count,ask))) in feeds.iter().zip(counts.iter().zip(asked.iter())).enumerate(){assert_eq!(further_reads_of(feed.as_ref(),*entry_count,*ask),*want,"state {i}");assert_eq!(json!(want),fixture["reads"]["states"][i]);}
 assert_eq!(handed_entries_projection(1,1,1,tiles.len(),"ask"),(1,1));
 assert_eq!(handed_entries_projection(1,1,1,tiles.len(),"wait"),(1,1));
 assert_eq!(handed_entries_projection(1,1,1,tiles.len(),"over"),(1,tiles.len()));
 assert_eq!(handed_entries_projection(1,1,2,tiles.len(),"wait"),(2,tiles.len()));
}
