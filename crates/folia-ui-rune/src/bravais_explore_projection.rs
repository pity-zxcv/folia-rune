use serde_json::{Value,json};
use folia_core::get_playback_song_key;
use crate::summary_of_section;

pub fn bravais_format_duration(duration_ms:f64)->String{
    if !duration_ms.is_finite()||duration_ms<=0.0{return String::new()}
    let total=(duration_ms/1000.0).floor()as u64;format!("{}:{:02}",total/60,total%60)
}
pub fn project_explore_items(tiles:&[Value])->Vec<Value>{
    tiles.iter().map(|tile|{
        let kind=if tile.get("kind").and_then(Value::as_str)==Some("song"){"track"}else{match tile.get("entryKind").and_then(Value::as_str).unwrap_or("playlist"){"album"=>"album","artist"=>"artist","song"=>"track",_=>"playlist"}};
        let mut item=json!({"key":tile.get("id").cloned().unwrap_or(Value::Null),"kind":kind,"title":tile.get("title").cloned().unwrap_or(Value::Null),"badge":tile.get("label").cloned().unwrap_or_else(||json!(""))});
        if let Some(subtitle)=tile.get("artist"){item["subtitle"]=subtitle.clone()}
        if let Some(cover)=tile.get("coverUrl"){item["coverUrl"]=cover.clone()}
        if tile.get("kind").and_then(Value::as_str)==Some("song"){
            let song=tile.get("song").cloned().unwrap_or(Value::Null);
            item["playbackKey"]=json!(get_playback_song_key(&song));
            item["album"]=song.pointer("/album/name").cloned().unwrap_or(Value::Null);
            item["artists"]=json!(song.get("artists").and_then(Value::as_array).map(|artists|artists.iter().map(|artist|artist.get("name").cloned().unwrap_or(Value::Null)).collect::<Vec<_>>()).unwrap_or_default());
            item["durationLabel"]=json!(bravais_format_duration(song.get("durationMs").and_then(Value::as_f64).unwrap_or(f64::NAN)));
        }
        item
    }).collect()
}
fn two_digits(value:usize)->String{format!("{value:02}")}
pub fn project_explore_headings(sections:&[Value],translate:impl Fn(&str)->String)->Vec<Value>{
    sections.iter().enumerate().map(|(index,section)|json!({"key":format!("heading:{}",section.get("key").and_then(Value::as_str).unwrap_or("")),"kind":"feed","title":section.get("heading").cloned().unwrap_or(Value::Null),"subtitle":summary_of_section(section,&translate),"badge":format!("{} / {}",two_digits(index+1),two_digits(sections.len()))})).collect()
}
