use serde_json::{Value,json};

pub const ARTIST_SONGS_CAP:u64=10_000;

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum CollectionTracksRoute{Album,Cloud,ListeningRank,ArtistSongs,Playlist,Empty}

/// Collection-type dispatch of `omni.getCollectionTracks`; provider calls and aligned paging are host integrations.
pub fn collection_tracks_route(collection_type:&str,listening_rank_present:bool,offset:u64,artist_songs_present:bool)->CollectionTracksRoute{
    match collection_type{
        "album"=>CollectionTracksRoute::Album,
        "cloud"=>CollectionTracksRoute::Cloud,
        "listening_rank"=>if listening_rank_present{CollectionTracksRoute::ListeningRank}else{CollectionTracksRoute::Empty},
        "artist_songs"=>if artist_songs_present&&offset<ARTIST_SONGS_CAP{CollectionTracksRoute::ArtistSongs}else{CollectionTracksRoute::Empty},
        _=>CollectionTracksRoute::Playlist,
    }
}

pub fn empty_page(offset:u64)->Value{json!({"items":[],"hasMore":false,"nextOffset":offset})}

pub fn artist_page_limits(limit:u64,offset:u64)->(u64,u64){(limit.min(ARTIST_SONGS_CAP.saturating_sub(offset)),offset)}

pub fn clamp_artist_page(mut page:Value)->Value{
    if let Some(total)=page.get("total").and_then(Value::as_u64){page["total"]=json!(total.min(ARTIST_SONGS_CAP))}
    let has_more=page.get("hasMore").and_then(Value::as_bool)==Some(true);
    let next=page.get("nextOffset").and_then(Value::as_u64).unwrap_or(0);
    page["hasMore"]=json!(has_more&&next<ARTIST_SONGS_CAP);
    page
}

/// `getCollectionDetail`: album and playlist asks may answer a fresher object; every other collection is itself.
pub fn collection_detail_of(collection:&Value,album_detail:Option<Value>,playlist_detail:Option<Value>)->Value{
    match collection.get("type").and_then(Value::as_str){
        Some("album")=>album_detail.unwrap_or_else(||collection.clone()),
        Some("playlist")=>playlist_detail.unwrap_or_else(||collection.clone()),
        _=>collection.clone(),
    }
}

pub fn subscription_status_read_only(collection_type:&str)->bool{matches!(collection_type,"listening_rank"|"artist_songs")}
pub fn subscription_status_type(collection_type:&str)->&'static str{if collection_type=="album"{"album"}else{"playlist"}}
