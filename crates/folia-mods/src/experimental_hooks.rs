use serde_json::{Map,Value,json};

pub fn validate_omni_hook_type(hook_type:&str)->Result<&'static str,Value>{
    match hook_type{
        "lyricsResolved"=>Ok("omni.lyricsResolved"),
        "audioSourceResolved"=>Ok("omni.audioSourceResolved"),
        _=>Err(json!({"name":"Error","message":format!("omni.hooks.on: unknown hook \"{hook_type}\"")})),
    }
}

fn source_url(source:&Value)->Value{source.get("url").cloned().unwrap_or(Value::Null)}

/// `omni.hooks` audio transformation after the asynchronous mod handlers have run. The object-spread
/// order is upstream's: a provider's own `quality` survives the initial `'standard'`, while `url`,
/// `fetchedAt` and `preview:false` are written afterwards.
pub fn transform_omni_audio_source(source:Option<&Value>,event_url:&Value,now_ms:u64)->Value{
    let base=source.cloned().unwrap_or(Value::Null);
    let original=source_url(&base);
    if event_url==&original{return base}
    let Some(url)=event_url.as_str()else{return base};
    if !url.starts_with("https://")&&!url.starts_with("http://"){return base}
    let mut out=Map::new();
    out.insert("quality".into(),json!("standard"));
    if let Some(object)=base.as_object(){for (key,value) in object{out.insert(key.clone(),value.clone());}}
    out.insert("url".into(),json!(url));
    out.insert("fetchedAt".into(),json!(now_ms));
    out.insert("preview".into(),json!(false));
    Value::Object(out)
}

/// Whether replacing the lyrics DTO array is accepted; unchanged identity and non-arrays pass through.
pub fn transformed_lyrics_lines_accepted(lines_after:&Value,changed:bool)->bool{changed&&lines_after.is_array()}
