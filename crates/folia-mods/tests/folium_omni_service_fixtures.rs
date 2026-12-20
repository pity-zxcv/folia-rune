use folia_mods::{LIST_PAGE_FALLBACK, LIST_PAGE_MOST, SEARCH_PAGE_FALLBACK, SEARCH_PAGE_MOST, folium_collection_ref, folium_limit, folium_omni_error, folium_page, folium_song_ref, omni_unavailable, validate_folium_collection_key, validate_folium_options, validate_folium_query, validate_folium_song_keys};
use serde_json::{Value,json};

#[test]
fn folium_omni_validation_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/folium-omni-fixture.json")).unwrap();
 assert_eq!(validate_folium_query("  abc  "),Ok("abc".into()));
 assert_eq!(validate_folium_query("x".repeat(201).as_str()).unwrap_err(),fixture["searchLong"]["error"]);
 assert_eq!(validate_folium_query("   ").unwrap_err(),fixture["searchBlank"]["error"]);
 assert_eq!(folium_limit(Some(12.9),SEARCH_PAGE_FALLBACK,SEARCH_PAGE_MOST),Ok(12));
 assert_eq!(folium_limit(None,SEARCH_PAGE_FALLBACK,SEARCH_PAGE_MOST),Ok(30));
 assert_eq!(folium_limit(Some(0.0),SEARCH_PAGE_FALLBACK,SEARCH_PAGE_MOST),Ok(1));
 assert_eq!(folium_limit(Some(999.0),SEARCH_PAGE_FALLBACK,SEARCH_PAGE_MOST),Ok(50));
 assert_eq!(folium_limit(Some(f64::NAN),SEARCH_PAGE_FALLBACK,SEARCH_PAGE_MOST).unwrap_err(),fixture["limitBad"]["error"]);
 assert_eq!(folium_limit(Some(101.0),LIST_PAGE_FALLBACK,LIST_PAGE_MOST),Ok(100));
 assert_eq!(folium_page(&json!({"cursor":"c","limit":12.9}),SEARCH_PAGE_FALLBACK,SEARCH_PAGE_MOST).unwrap(),fixture["calls"][0][3]);
 assert_eq!(folium_page(&json!({}),SEARCH_PAGE_FALLBACK,SEARCH_PAGE_MOST).unwrap(),fixture["calls"][1][3]);
 assert_eq!(folium_page(&json!({"limit":0}),SEARCH_PAGE_FALLBACK,SEARCH_PAGE_MOST).unwrap(),fixture["calls"][2][3]);
 assert_eq!(folium_page(&json!({"limit":999}),SEARCH_PAGE_FALLBACK,SEARCH_PAGE_MOST).unwrap(),fixture["calls"][3][3]);
 assert_eq!(folium_page(&json!({"cursor":""}),SEARCH_PAGE_FALLBACK,SEARCH_PAGE_MOST).unwrap_err(),fixture["cursorEmpty"]["error"]);
 assert_eq!(validate_folium_options(&json!(1)).unwrap_err(),fixture["optionsBad"]["error"]);
 assert_eq!(validate_folium_song_keys(&json!([{"source":"p","id":"1"}])).unwrap(),vec![json!({"source":"p","id":"1"})]);
 assert_eq!(validate_folium_song_keys(&json!([])).unwrap_err(),fixture["resolveEmpty"]["error"]);
 assert_eq!(validate_folium_song_keys(&json!([{"source":"","id":"1"}])).unwrap_err(),fixture["resolveBad"]["error"]);
 let many=(0..51).map(|index|json!({"source":"p","id":index.to_string()})).collect::<Vec<_>>();
 assert_eq!(validate_folium_song_keys(&json!(many)).unwrap_err(),fixture["resolveMany"]["error"]);
 assert_eq!(folium_song_ref(&json!({"ref":"song-1"})),Ok("song-1".into()));
 assert_eq!(folium_song_ref(&json!({"ref":"collection-1"})).unwrap_err(),fixture["describeBad"]["error"]);
 assert_eq!(validate_folium_collection_key(&json!({"source":"p","kind":"album","id":"a"})).unwrap(),fixture["calls"][6][1]);
 assert_eq!(validate_folium_collection_key(&json!({"source":"p","kind":"playlist","id":"a"})).unwrap_err(),fixture["collectionBadKind"]["error"]);
 assert_eq!(folium_collection_ref(&json!({"ref":"collection-c"})),Ok("collection-c".into()));
 assert_eq!(folium_collection_ref(&json!({"ref":"song-c"})).unwrap_err(),fixture["tracksBad"]["error"]);
 assert_eq!(omni_unavailable("export"),fixture["exportUnavailable"]["error"]);
 assert_eq!(folium_omni_error("aborted"),fixture["stopped"]["error"]);
}
