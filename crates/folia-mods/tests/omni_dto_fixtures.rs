use folia_mods::{FoliumCollectionRefs,folium_can_resolve_songs,folium_collection_kind_of,to_folium_collection_with,to_folium_omni_lyrics,to_folium_omni_provider_info,to_folium_song_details};
use serde_json::{Value,json};

fn norm(value:&Value)->Value{match value{Value::Number(n)=>json!(n.as_f64().unwrap()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),v=>v.clone()}}
#[test]
fn omni_dto_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/omni-dto-fixture.json")).unwrap();
 let mut refs=FoliumCollectionRefs::new();
 let album=json!({"type":"album","providerId":"p","id":123,"name":"  Album  ","artists":[{"name":" A "},{"name":""},null,{"name":"B"}],"coverUrl":" cover ","description":" desc ","trackCount":12,"publishedAt":99});
 assert_eq!(norm(&to_folium_collection_with(&album,Some(&json!(7)),1,&mut refs)),norm(&fixture["album"]));
 assert_eq!(norm(&to_folium_collection_with(&album,Some(&json!(7)),1,&mut refs)),norm(&fixture["albumRepeat"]));
 assert_eq!(refs.resolve("collection-1"),Some(1));
 assert_eq!(folium_collection_kind_of(&album),Some("album"));
 let artist=json!({"type":"artist","providerId":"p","id":"artist","name":"Artist","coverUrl":"","description":null,"albumCount":4,"trackCount":99,"publishedAt":1});
 assert_eq!(norm(&to_folium_collection_with(&artist,None,2,&mut refs)),norm(&fixture["artist"]));
 assert_eq!(to_folium_collection_with(&json!({"type":"playlist","providerId":"p","id":"x","name":"X"}),None,3,&mut refs),Value::Null);
 assert_eq!(to_folium_collection_with(&json!({"type":"album","providerId":"p","id":"x","name":"  "}),None,4,&mut refs),Value::Null);
 assert_eq!(norm(&to_folium_collection_with(&json!({"type":"album","providerId":"p","id":"x","name":"X","trackCount":-1}),None,5,&mut refs)),norm(&fixture["counts"]));
 assert!(folium_can_resolve_songs(&json!({"playback":true,"songDetail":true})));
 assert!(!folium_can_resolve_songs(&json!({"playback":true,"songDetail":false})));
 assert!(!folium_can_resolve_songs(&json!({"songDetail":true})));
 assert_eq!(to_folium_omni_provider_info(&json!({"providerId":"folium.x","displayName":"Display","shortName":"Short","availability":{"configured":true}}),&json!({"search":true,"playback":true,"songDetail":true,"lyrics":false,"albums":true,"artists":1}),true,true),fixture["provider"]);
 assert_eq!(to_folium_omni_provider_info(&json!({"providerId":"host","displayName":"D","shortName":"S","availability":{"configured":false}}),&json!({}),false,false),fixture["providerHost"]);
 let details=[
  (json!({"durationMs":100,"album":{"coverUrl":" c "}}),Some(json!({"state":"playable"})),Some(json!(" page ")),"playable"),
  (json!({"durationMs":0,"album":{"coverUrl":""}}),Some(json!({"state":"unavailable"})),Some(json!("")),"unavailable"),
  (json!({"durationMs":-1,"album":{"coverUrl":null}}),Some(json!({"reason":"restricted"})),None,"restricted"),
  (json!({"durationMs":0,"album":{"coverUrl":""}}),None,None,"unknown"),
 ];
 for (song,availability,page,key) in details{assert_eq!(norm(&to_folium_song_details(&song,availability.as_ref(),page.as_ref())),norm(&fixture["details"][key]),"{}",key)}
 let line=json!({"words":[{"text":"la","startTime":0,"endTime":1}],"startTime":0,"endTime":1,"isChorus":true});
 assert_eq!(norm(&to_folium_omni_lyrics(&json!({"lyrics":{"lines":[line],"isWordByWord":true},"isPureMusic":true}))),norm(&fixture["lyrics"]));
 assert_eq!(norm(&to_folium_omni_lyrics(&json!({"lyrics":{"lines":[],"isWordByWord":true},"isPureMusic":false}))),norm(&fixture["lyricsEmpty"]));
}
