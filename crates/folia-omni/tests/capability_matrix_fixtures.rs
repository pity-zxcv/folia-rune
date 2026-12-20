use folia_omni::{can_add_song_to_playlist,can_dislike_collection_songs,can_dislike_song,can_edit_collection_tracks,can_like_song,can_subscribe_collection,source_has_likes};
use serde_json::Value;
fn yes(fixture:&Value,section:&str,key:&str,got:bool){assert_eq!(got,fixture[section][key].as_bool().unwrap(),"{section}.{key}")}
#[test]
fn capability_matrix_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/capability-matrix-fixture.json")).unwrap();
 yes(&fixture,"canAdd","full",can_add_song_to_playlist(true,true,true,true));
 yes(&fixture,"canAdd","hidden",can_add_song_to_playlist(false,true,true,true));
 yes(&fixture,"canAdd","none",can_add_song_to_playlist(true,false,false,false));
 yes(&fixture,"canAdd","missing",can_add_song_to_playlist(true,false,false,false));
 yes(&fixture,"likes","sourceFull",source_has_likes(true,true,true));
 yes(&fixture,"likes","sourcePartial",source_has_likes(true,true,false));
 yes(&fixture,"likes","sourceNone",source_has_likes(false,false,false));
 yes(&fixture,"likes","full",can_like_song(true,source_has_likes(true,true,true),true));
 yes(&fixture,"likes","kindNo",can_like_song(true,source_has_likes(true,true,true),false));
 yes(&fixture,"likes","hidden",can_like_song(false,source_has_likes(true,true,true),true));
 yes(&fixture,"likes","none",can_like_song(true,source_has_likes(false,false,false),true));
 yes(&fixture,"dislike","songFull",can_dislike_song(true,true,true));
 yes(&fixture,"dislike","songPartial",can_dislike_song(false,true,false));
 yes(&fixture,"dislike","songNone",can_dislike_song(true,false,false));
 yes(&fixture,"dislike","collectionFull",can_dislike_collection_songs(true,true));
 yes(&fixture,"dislike","collectionNone",can_dislike_collection_songs(false,false));
 yes(&fixture,"edit","playlist",can_edit_collection_tracks("playlist",false,true,true,true,true,true,Some(true)));
 yes(&fixture,"edit","liked",can_edit_collection_tracks("playlist",true,true,true,true,true,true,Some(true)));
 yes(&fixture,"edit","rank",can_edit_collection_tracks("listening_rank",false,true,true,true,true,true,Some(true)));
 yes(&fixture,"edit","artist",can_edit_collection_tracks("artist_songs",false,true,true,true,true,true,Some(true)));
 yes(&fixture,"edit","noedit",can_edit_collection_tracks("playlist",false,true,true,true,true,true,Some(false)));
 yes(&fixture,"edit","none",can_edit_collection_tracks("playlist",false,false,false,false,false,false,None));
 yes(&fixture,"subscribe","playlist",can_subscribe_collection("playlist",false,false,true,true,None,true,true));
 yes(&fixture,"subscribe","album",can_subscribe_collection("album",false,false,true,true,None,true,true));
 yes(&fixture,"subscribe","owned",can_subscribe_collection("playlist",true,false,true,true,None,true,true));
 yes(&fixture,"subscribe","liked",can_subscribe_collection("playlist",false,true,true,true,None,true,true));
 yes(&fixture,"subscribe","rank",can_subscribe_collection("listening_rank",false,false,true,true,None,true,true));
 yes(&fixture,"subscribe","nosub",can_subscribe_collection("playlist",false,false,true,true,Some(false),true,true));
 yes(&fixture,"subscribe","partial",can_subscribe_collection("playlist",false,false,true,true,None,false,false));
 yes(&fixture,"subscribe","none",can_subscribe_collection("playlist",false,false,false,false,None,false,false));
}
