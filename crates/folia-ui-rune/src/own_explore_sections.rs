use folia_core::get_playback_song_key;
use serde_json::{Value,json};
use std::collections::HashMap;

pub const RECENT_SECTION_ID:&str="folia-recent-plays";
pub const AGAIN_SECTION_ID:&str="folia-play-again";
pub const MAX_LISTENED:usize=30;
pub const OWN_SECTION_IDS:[&str;2]=[RECENT_SECTION_ID,AGAIN_SECTION_ID];

fn section_of(id:&str,title:String,songs:&[Value])->Value{
    json!({"id":id,"title":title,"items":songs.iter().map(|song|json!({"kind":"song","song":song})).collect::<Vec<_>>()})
}
/// The app's own sections that hold something, in the order they stand in.
pub fn own_explore_sections(recent:&[Value],replayed:&[Value],translate:impl Fn(&str)->String)->Vec<Value>{
    [section_of(RECENT_SECTION_ID,translate("home.exploreRecent"),recent),section_of(AGAIN_SECTION_ID,translate("home.exploreAgain"),replayed)]
        .into_iter().filter(|section|section.get("items").and_then(Value::as_array).is_some_and(|items|!items.is_empty())).collect()
}
/// Replayed songs first, then recent plays, each playback key once, capped as handed to a provider.
pub fn listened_songs_of_lists(replayed:&[Value],recent:&[Value])->Vec<Value>{
    let mut seen=HashMap::new();let mut order=Vec::new();
    for song in replayed.iter().chain(recent){
        let key=get_playback_song_key(song);
        if !seen.contains_key(&key){seen.insert(key,true);order.push(song.clone())}
    }
    order.truncate(MAX_LISTENED);order
}
