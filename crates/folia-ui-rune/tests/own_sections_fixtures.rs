use folia_ui_rune::{listened_songs_of_lists, own_explore_sections, OWN_SECTION_IDS};
use serde_json::{Value,json};
fn t(key:&str)->String{format!("<{key}>")}
fn song(id:&str)->Value{json!({"source":{"kind":"online","providerId":"netease"},"mediaId":id,"id":id,"name":format!("Song {id}"),"artists":[],"album":{}})}
#[test]
fn own_explore_sections_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/own-sections-fixture.json")).unwrap();
 assert_eq!(OWN_SECTION_IDS,["folia-recent-plays","folia-play-again"]);
 let recent=vec![song("r1"),song("r2")];let replayed=vec![song("x1"),song("r1")];
 assert_eq!(json!(own_explore_sections(&recent,&replayed,t)),fixture["sections"]);
 assert_eq!(json!(own_explore_sections(&[],&[],t)),fixture["afterEmpty"]);
 let listened=listened_songs_of_lists(&replayed,&recent);
 assert_eq!(listened.iter().map(|song|song["id"].as_str().unwrap()).collect::<Vec<_>>(),vec!["x1","r1","r2"]);
}
