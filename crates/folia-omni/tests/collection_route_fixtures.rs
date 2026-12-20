use folia_omni::{CollectionTracksRoute, clamp_artist_page, collection_detail_of, collection_tracks_route, empty_page, subscription_status_read_only, subscription_status_type};
use serde_json::{Value,json};

#[test]
fn collection_routes_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/collection-route-fixture.json")).unwrap();
 assert_eq!(collection_tracks_route("album",false,0,true),CollectionTracksRoute::Album);
 assert_eq!(collection_tracks_route("cloud",false,0,true),CollectionTracksRoute::Cloud);
 assert_eq!(collection_tracks_route("listening_rank",true,0,true),CollectionTracksRoute::ListeningRank);
 assert_eq!(fixture["rankMissing"]["value"],empty_page(0));
 assert_eq!(fixture["rankMissing"]["calls"],json!([]));
 assert_eq!(collection_tracks_route("playlist",false,0,true),CollectionTracksRoute::Playlist);
 assert_eq!(fixture["artistCap"]["value"],empty_page(10_000));
 assert_eq!(fixture["artistCap"]["calls"],json!([]));
 assert_eq!(collection_tracks_route("artist_songs",false,9_999,true),CollectionTracksRoute::ArtistSongs);
 assert_eq!(collection_tracks_route("artist_songs",false,10_000,true),CollectionTracksRoute::Empty);
 assert_eq!(clamp_artist_page(json!({"items":[],"hasMore":true,"nextOffset":9999,"total":12000})),json!({"items":[],"hasMore":true,"nextOffset":9999,"total":10000}));
 assert_eq!(clamp_artist_page(json!({"items":[],"hasMore":true,"nextOffset":10000,"total":12000})),json!({"items":[],"hasMore":false,"nextOffset":10000,"total":10000}));
 let cloud=json!({"providerId":"cr-p","type":"cloud","id":"cid","name":"c"});
 assert_eq!(collection_detail_of(&cloud,None,None),fixture["details"]["cloud"]);
 let album=json!({"providerId":"cr-p","type":"album","id":"cid","name":"c"});
 assert_eq!(collection_detail_of(&album,Some(json!({"detail":"album"})),None),fixture["details"]["album"]);
 let playlist=json!({"providerId":"cr-p","type":"playlist","id":"cid","name":"c"});
 assert_eq!(collection_detail_of(&playlist,None,Some(json!({"detail":"playlist"}))),fixture["details"]["playlist"]);
 assert!(!subscription_status_read_only("cloud"));
 assert!(!subscription_status_read_only("playlist"));
 assert!(subscription_status_read_only("listening_rank"));
 assert!(subscription_status_read_only("artist_songs"));
 assert_eq!(subscription_status_type("playlist"),"playlist");
 assert_eq!(subscription_status_type("album"),"album");
 assert_eq!(subscription_status_type("cloud"),"playlist");
}
