use serde_json::{Value,json};

pub const PLAYLIST_ADD_BATCH:usize=50;

fn unsupported(message:&str,provider_id:Option<&str>)->Value{let mut error=json!({"name":"OnlineProviderError","code":"unsupported","message":message});if let Some(provider_id)=provider_id{error["providerId"]=json!(provider_id)}error}

/// Validation and batch ordering of `omni.addSongsToPlaylist`; provider mutation and account refresh are injected host calls.
pub fn add_songs_to_playlist_with(
    song_sources:&[(String,bool)],
    playlist_provider_id:&str,
    playlist_type:&str,
    playlist_accepts:bool,
    mut update:impl FnMut(&[usize])->Result<(),Value>,
    mut refresh:impl FnMut()->Result<(),Value>,
 )->Result<(),Value>{
if song_sources.is_empty(){return Ok(())}
    for (provider_id,can_add) in song_sources{
        if provider_id=="<local>"{return Err(unsupported("Only online songs can be added to online playlists",None))}
        if playlist_provider_id!=provider_id||playlist_type!="playlist"{return Err(unsupported("Playlist does not belong to the song provider",Some(provider_id)))}
        if !can_add{return Err(unsupported("Song provider does not support playlist track mutations",Some(provider_id)))}
    }
    if !playlist_accepts{return Err(unsupported("Playlist does not accept track mutations",Some(playlist_provider_id)))}
    let mut sent=0;
    while sent<song_sources.len(){
        let end=(sent+PLAYLIST_ADD_BATCH).min(song_sources.len());
        if let Err(error)=update(&(sent..end).collect::<Vec<_>>()){
            if sent>0{let _=refresh();}
            return Err(error);
        }
        sent=end;
    }
    let _=refresh();
    Ok(())
}
