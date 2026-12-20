pub fn is_read_only_list_type(kind:&str)->bool{kind=="listening_rank"||kind=="artist_songs"}

pub fn source_has_likes(mutations_capability:bool,likes_capability:bool,like_song_present:bool)->bool{mutations_capability&&likes_capability&&like_song_present}

pub fn can_like_song(source_shown:bool,source_has_likes:bool,item_likable:bool)->bool{source_shown&&source_has_likes&&item_likable}

pub fn can_add_song_to_playlist(source_shown:bool,mutations_capability:bool,playlist_track_mutations_capability:bool,update_playlist_tracks_present:bool)->bool{
    source_shown&&mutations_capability&&playlist_track_mutations_capability&&update_playlist_tracks_present
}

pub fn can_edit_collection_tracks(collection_type:&str,is_liked:bool,mutations_capability:bool,likes_capability:bool,like_song_present:bool,playlist_track_mutations_capability:bool,update_playlist_tracks_present:bool,can_edit_playlist_tracks:Option<bool>)->bool{
    if is_read_only_list_type(collection_type)||!mutations_capability{return false}
    if is_liked{return likes_capability&&like_song_present}
    playlist_track_mutations_capability&&update_playlist_tracks_present&&can_edit_playlist_tracks.unwrap_or(true)
}

pub fn can_dislike_song(source_shown:bool,recommendations_capability:bool,dislike_song_present:bool)->bool{source_shown&&recommendations_capability&&dislike_song_present}

pub fn can_dislike_collection_songs(recommendations_capability:bool,dislike_song_present:bool)->bool{recommendations_capability&&dislike_song_present}

pub fn can_subscribe_collection(
    collection_type:&str,
    is_owned:bool,
    is_liked:bool,
    mutations_capability:bool,
    playlist_subscription_capability:bool,
    can_subscribe:Option<bool>,
    subscribe_album_present:bool,
    subscribe_playlist_present:bool,
)->bool{
    if is_read_only_list_type(collection_type)||!mutations_capability||!playlist_subscription_capability||can_subscribe==Some(false){return false}
    if collection_type=="album"{return subscribe_album_present}
    if is_owned||is_liked{return false}
    subscribe_playlist_present
}
