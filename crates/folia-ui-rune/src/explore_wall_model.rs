use folia_core::get_playback_song_key;
use serde_json::{Value,json};
use std::collections::HashSet;

pub const ENOUGH_ENTRIES:usize=96;
pub const MAX_FURTHER_READS:usize=4;

fn string(value:Option<&Value>)->String{value.and_then(Value::as_str).unwrap_or_default().to_string()}
fn nonempty(value:Option<&Value>)->Option<String>{let text=string(value);if text.is_empty(){None}else{Some(text)}}
fn artist_label(collection:&Value)->String{
    let artists=collection.get("artists").and_then(Value::as_array).map(|artists|artists.iter().filter_map(|artist|artist.get("name").and_then(Value::as_str)).map(str::trim).filter(|name|!name.is_empty()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    if !artists.is_empty(){artists}else{string(collection.pointer("/creator/nickname"))}
}

/// `faceOf`: a card's title, subtitle, picture choice, cover and shape.
pub fn explore_face_of(item:&Value,translate:impl Fn(&str)->String)->Value{
    if item.get("kind").and_then(Value::as_str)==Some("song"){
        let song=item.get("song").unwrap_or(&Value::Null);
        let cover=string(song.pointer("/album/coverUrl"));
        let artists=song.get("artists").and_then(Value::as_array).map(|artists|artists.iter().filter_map(|artist|artist.get("name").and_then(Value::as_str)).filter(|name|!name.is_empty()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        let wide=nonempty(item.get("wideCoverUrl"));
        return json!({
            "kind":"song","title":string(song.get("name")),"subtitle":nonempty(item.get("subtitle")).unwrap_or(artists),
            "pictureUrl":wide.clone().unwrap_or_else(||cover.clone()),"coverUrl":cover,"shape":if wide.is_some(){"wide"}else{"square"},
            "durationMs":song.get("durationMs").and_then(Value::as_f64).filter(|duration|*duration!=0.0).unwrap_or(0.0)
        })
    }
    let collection=item.get("collection").unwrap_or(&Value::Null);let collection_type=string(collection.get("type"));let artist=collection_type=="artist";
    let key=if artist{"home.exploreArtist"}else if collection_type=="album"{"home.exploreAlbum"}else if item.get("isMix").and_then(Value::as_bool)==Some(true){"home.exploreMix"}else{"home.explorePlaylist"};
    let cover=string(collection.get("coverUrl"));let wide=if artist{None}else{nonempty(item.get("wideCoverUrl"))};
    json!({
        "kind":collection_type,"title":string(collection.get("name")),"subtitle":nonempty(item.get("subtitle")).unwrap_or_else(||{let label=if artist{String::new()}else{artist_label(collection)};if label.is_empty(){translate(key)}else{label}}),
        "pictureUrl":wide.clone().unwrap_or_else(||cover.clone()),"coverUrl":cover,"shape":if artist{"round"}else if wide.is_some(){"wide"}else{"square"},"durationMs":0
    })
}
fn wall_entry_kind(item:&Value)->&'static str{
    if item.get("kind").and_then(Value::as_str)==Some("song"){return "song"}
    match item.pointer("/collection/type").and_then(Value::as_str){Some("artist")=>"artist",Some("album")=>"album",_=>if item.get("isMix").and_then(Value::as_bool)==Some(true){"mix"}else{"playlist"}}
}
pub fn explore_kind_label_key(kind:&str)->&'static str{
    match kind{"album"=>"home.exploreAlbum","playlist"=>"home.explorePlaylist","mix"=>"home.exploreMix","artist"=>"home.exploreArtist",_=>"home.exploreSong"}
}

pub fn build_explore_tiles(sections:&[Value],translate:impl Fn(&str)->String,own_section_ids:&HashSet<String>)->Vec<Value>{
    let mut tiles=Vec::new();let mut seen=HashSet::new();
    for section in sections{
        let items=section.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        let queue=items.iter().filter(|item|item.get("kind").and_then(Value::as_str)==Some("song")).filter_map(|item|item.get("song").cloned()).collect::<Vec<_>>();
        let section_id=string(section.get("id"));let own=own_section_ids.contains(&section_id);
        for item in &items{
            let entry_key=if item.get("kind").and_then(Value::as_str)==Some("song"){item.get("song").map(get_playback_song_key).unwrap_or_default()}else{format!("collection:{}:{}",string(item.pointer("/collection/type")),string(item.pointer("/collection/id")))};
            let id=if own{format!("{section_id}:{entry_key}")}else{entry_key};
            if !seen.insert(id.clone()){continue}
            let face=explore_face_of(item,&translate);let kind=wall_entry_kind(item);
            let cover=nonempty(face.get("coverUrl")).or_else(||nonempty(face.get("pictureUrl")));
            let mut tile=serde_json::Map::new();
            tile.insert("id".into(),json!(id));tile.insert("queueIndex".into(),json!(tiles.len()));
            tile.insert("title".into(),face.get("title").cloned().unwrap_or(Value::Null));tile.insert("artist".into(),face.get("subtitle").cloned().unwrap_or(Value::Null));
            if let Some(cover)=cover{tile.insert("coverUrl".into(),json!(cover));}
            tile.insert("section".into(),json!("upcoming"));tile.insert("label".into(),json!(translate(explore_kind_label_key(kind))));
            tile.insert("heading".into(),section.get("title").cloned().unwrap_or(Value::Null));tile.insert("sectionKey".into(),json!(section_id));tile.insert("entryKind".into(),json!(kind));
            if item.get("kind").and_then(Value::as_str)==Some("song"){
                tile.insert("kind".into(),json!("song"));tile.insert("song".into(),item.get("song").cloned().unwrap_or(Value::Null));tile.insert("queue".into(),json!(queue));
            }else{
                tile.insert("kind".into(),json!("collection"));tile.insert("collection".into(),item.get("collection").cloned().unwrap_or(Value::Null));
            }
            tiles.push(Value::Object(tile));
        }
    }
    tiles
}

pub fn sections_of_tiles(tiles:&[Value])->Vec<Value>{
    let mut sections:Vec<Value>=Vec::new();
    for (index,tile) in tiles.iter().enumerate(){
        let key=string(tile.get("sectionKey"));let need_new=sections.last().and_then(|section|section.get("key").and_then(Value::as_str))!=Some(key.as_str());
        if need_new{sections.push(json!({"key":key,"heading":tile.get("heading").cloned().unwrap_or(Value::Null),"entries":[]}))}
        if let Some(entries)=sections.last_mut().and_then(|section|section.get_mut("entries")).and_then(Value::as_array_mut){entries.push(json!({"index":index,"kind":tile.get("entryKind").and_then(Value::as_str).unwrap_or("song")}))}
    }
    sections
}
pub fn summary_of_section(section:&Value,translate:impl Fn(&str)->String)->String{
    let entries=section.get("entries").and_then(Value::as_array).cloned().unwrap_or_default();let mut parts=vec![entries.len().to_string()];
    for kind in ["album","playlist","mix","artist","song"]{if entries.iter().any(|entry|entry.get("kind").and_then(Value::as_str)==Some(kind)){parts.push(translate(explore_kind_label_key(kind)))}}
    parts.join(" · ")
}
pub fn mark_playing_tile(tiles:&[Value],current_song:Option<&Value>)->Vec<Value>{
    let Some(key)=current_song.map(get_playback_song_key)else{return tiles.to_vec()};
    if !tiles.iter().any(|tile|tile.get("id").and_then(Value::as_str)==Some(key.as_str())){return tiles.to_vec()}
    tiles.iter().map(|tile|if tile.get("id").and_then(Value::as_str)==Some(key.as_str()){let mut next=tile.clone();next["section"]=json!("now");next}else{tile.clone()}).collect()
}
pub fn further_reads_asked(counted:Option<&Value>,read:i64)->usize{if counted.and_then(|value|value.get("read")).and_then(Value::as_i64)==Some(read){counted.and_then(|value|value.get("count")).and_then(Value::as_u64).unwrap_or(0)as usize}else{0}}
pub fn with_one_more_read(counted:Option<&Value>,read:i64)->Value{json!({"read":read,"count":further_reads_asked(counted,read)+1})}
pub fn page_entry_count_of(tiles:&[Value],own_section_ids:&HashSet<String>)->usize{tiles.iter().filter(|tile|!own_section_ids.contains(&string(tile.get("sectionKey")))).count()}
pub fn further_reads_of(feed:Option<&Value>,entry_count:usize,asked:usize)->&'static str{
    let Some(feed)=feed else{return "over"};
    if feed.get("status").and_then(Value::as_str)!=Some("ready"){return "over"}
    if feed.get("refreshing").and_then(Value::as_bool)==Some(true)||feed.get("loadingMore").and_then(Value::as_bool)==Some(true){return "wait"}
    if nonempty(feed.get("nextCursor")).is_some()&&feed.get("moreFailed").and_then(Value::as_bool)!=Some(true)&&entry_count<ENOUGH_ENTRIES&&asked<MAX_FURTHER_READS{"ask"}else{"over"}
}
pub fn handed_entries_projection(before_read:i64,before_len:usize,read:i64,entries_len:usize,further:&str)->(i64,usize){
    let keep=further!="over"&&before_read==read&&before_len>0;
    if keep{(before_read,before_len)}else{(read,entries_len)}
}
pub fn has_explore_wall_entries(feed:Option<&Value>)->bool{feed.and_then(|feed|feed.get("sections")).and_then(Value::as_array).is_some_and(|sections|sections.iter().any(|section|section.get("items").and_then(Value::as_array).is_some_and(|items|!items.is_empty())))}
