use serde_json::{Value,json};

pub const MPRIS_ARTWORK_MIME_TYPES:[&str;5]=["image/jpeg","image/png","image/webp","image/gif","image/bmp"];

pub fn mpris_status_of(player_state:&str,is_now_playing_stage_active:bool)->&'static str{
    if is_now_playing_stage_active{return "Stopped"}
    if player_state=="PLAYING"{"Playing"}else{"Paused"}
}

/// Artwork decision once the host's fetch/blob read has finished. `body` is `(bytes, mimeType)`; `Err` is any read failure.
pub fn read_mpris_artwork_decision(url:&str,body:Result<Option<(Vec<u8>,String)>,()>)->Value{
    if let Ok(Some((bytes,mime)))=body{
        if !bytes.is_empty()&&MPRIS_ARTWORK_MIME_TYPES.contains(&mime.as_str()){
            return json!({"kind":"bytes","bytes":bytes,"mimeType":mime})
        }
    }
    if url.to_ascii_lowercase().starts_with("http://")||url.to_ascii_lowercase().starts_with("https://"){
        json!({"kind":"url","url":url})
    }else{Value::Null}
}

/// System command routing of the MPRIS callback. `player_state` uses upstream PlayerState's string values.
pub fn mpris_command_action(command:&str,player_state:&str)->&'static str{
    match command{
        "play"=>"play",
        "pause"|"stop"=>"pause",
        "playpause"=>if player_state=="PLAYING"{"pause"}else{"play"},
        "next"=>"next",
        "previous"=>"previous",
        _=>"none",
    }
}

pub fn mpris_command_enabled(is_hifi_route:bool,controls_disabled:bool)->bool{is_hifi_route&&!controls_disabled}
