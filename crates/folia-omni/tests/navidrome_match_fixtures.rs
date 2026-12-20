use folia_omni::{navidrome_lyric_match_fingerprint,navidrome_lyric_match_key,navidrome_search_inputs,navidrome_song_may_auto_match,OnlineMusicProviderRegistry};
use serde_json::{Value,json};
#[test]
fn navidrome_match_pure_rules_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/navidrome-match-fixture.json")).unwrap();
 let registry=OnlineMusicProviderRegistry::default();
 let song=json!({"isNavidrome":true,"name":"  Song Title  ","artist":"ignored outer","album":"ignored outer","duration":99,"artists":[{"name":"A"},{"name":""},{"name":"B"}],"albumName":"Album X","durationMs":123456,"navidromeData":{"id":"nav1"}});
 assert_eq!(navidrome_search_inputs(&registry,&song),f["fingerprint"][0]);
 assert_eq!(navidrome_lyric_match_key(&song),"navidrome:nav1");
 let got=navidrome_lyric_match_fingerprint(&registry,&song,f["settings"]["autoUseBestLyric"].as_bool().unwrap(),f["settings"]["preferredAlternativeLyricSource"].as_str().unwrap(),&["amll"]);
 assert_eq!(serde_json::from_str::<Value>(&got).unwrap(),f["fingerprint"]);
 let cases:Vec<Option<Value>>=vec![None,None,Some(json!({})),Some(json!({"noAutoMatch":true})),Some(json!({"matchedIsPureMusic":true})),Some(json!({"noAutoMatch":false,"matchedIsPureMusic":false}))];
 for ((i,input),want) in cases.iter().enumerate().zip(f["may"].as_array().unwrap()){assert_eq!(navidrome_song_may_auto_match(input.as_ref()),want.as_bool().unwrap(),"{i}")}
}
