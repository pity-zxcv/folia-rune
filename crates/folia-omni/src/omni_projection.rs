use serde_json::{Map,Value,json};

fn truthy(value:Option<&Value>)->bool{match value{None|Some(Value::Null)=>false,Some(Value::Bool(v))=>*v,Some(Value::Number(n))=>n.as_f64()!=Some(0.0),Some(Value::String(s))=>!s.is_empty(),Some(Value::Array(_))|Some(Value::Object(_))=>true}}
fn js_string(value:&Value)->String{match value{Value::String(s)=>s.clone(),Value::Number(n)=>{let number=n.as_f64().unwrap_or(0.0);if number.fract()==0.0&&number.abs()<9e15{format!("{}",number as i64)}else{format!("{}",number)}},Value::Bool(v)=>v.to_string(),Value::Null=>"null".into(),Value::Array(_)=>String::new(),Value::Object(_)=>"[object Object]".into()}}

pub const NO_CAPABILITIES:&str=r#"{"search":false,"playback":false,"lyrics":false,"auth":false,"userLibrary":false,"playlists":false,"albums":false,"artists":false,"recommendations":false,"mutations":false,"wordByWordLyrics":false}"#;

/// `summaryOf`: account may be absent; matching-only sources pass the frozen signed-out account from the host.
pub fn omni_provider_summary(provider:&Value,account:Option<&Value>)->Value{
    let mut out=Map::new();
    out.insert("providerId".into(),provider.get("id").cloned().unwrap_or(Value::Null));
    out.insert("displayName".into(),provider.get("displayName").cloned().unwrap_or(Value::Null));
    let short=provider.get("shortName").filter(|value|truthy(Some(value))).cloned().unwrap_or_else(||provider.get("displayName").cloned().unwrap_or(Value::Null));
    out.insert("shortName".into(),short);
    if let Some(key)=provider.get("shortNameKey").filter(|value|!value.is_null()){out.insert("shortNameKey".into(),key.clone());}
    out.insert("availability".into(),provider.get("availability").cloned().unwrap_or_else(||json!({"configured":true})));
    out.insert("requiresAccount".into(),provider.pointer("/capabilities/auth").cloned().unwrap_or(Value::Null));
    out.insert("status".into(),account.and_then(|account|account.get("status")).filter(|value|truthy(Some(value))).cloned().unwrap_or_else(||json!("unknown")));
    out.insert("user".into(),account.and_then(|account|account.get("user")).filter(|value|truthy(Some(value))).cloned().unwrap_or(Value::Null));
    out.insert("collections".into(),account.and_then(|account|account.get("collections")).filter(|value|truthy(Some(value))).cloned().unwrap_or_else(||json!([])));
    if let Some(error)=account.and_then(|account|account.get("error")).filter(|value|!value.is_null()){out.insert("error".into(),error.clone());}
    out.insert("hydration".into(),account.and_then(|account|account.get("hydration")).filter(|value|truthy(Some(value))).cloned().unwrap_or_else(||json!("loading")));
    out.insert("freshness".into(),account.and_then(|account|account.get("freshness")).filter(|value|truthy(Some(value))).cloned().unwrap_or_else(||json!("stale")));
    if let Some(at)=account.and_then(|account|account.get("lastUpdatedAt")).filter(|value|!value.is_null()){out.insert("lastUpdatedAt".into(),at.clone());}
    Value::Object(out)
}

pub fn omni_sources_not_shown(registered_ids:&[String],states:&Value)->Vec<String>{
    let mut ids=Vec::<String>::new();
    let mut push=|id:String|if !ids.contains(&id){ids.push(id)};
    for id in registered_ids{if states.get(id).and_then(Value::as_str).is_some_and(|state|state!="enabled"){push(id.clone())}}
    if let Some(object)=states.as_object(){for(id,state)in object{if state.as_str()!=Some("enabled"){push(id.clone())}}}
    ids
}

pub fn omni_provider_naming(provider:Option<&Value>)->Value{
    let Some(provider)=provider else{return Value::Null};
    let mut out=Map::new();
    out.insert("displayName".into(),provider.get("displayName").cloned().unwrap_or(Value::Null));
    out.insert("shortName".into(),json!(provider.get("shortName").and_then(Value::as_str).unwrap_or("")));
    if let Some(key)=provider.get("shortNameKey").filter(|value|!value.is_null()){out.insert("shortNameKey".into(),key.clone());}
    Value::Object(out)
}

pub fn omni_provider_label(provider:Option<&Value>,provider_id:&str)->String{
    provider.and_then(|provider|provider.get("shortName")).filter(|value|truthy(Some(value))).or_else(||provider.and_then(|provider|provider.get("displayName")).filter(|value|truthy(Some(value)))).and_then(Value::as_str).unwrap_or(provider_id).into()
}

pub fn omni_provider_search_kinds(provider:Option<&Value>)->Vec<&'static str>{
    let Some(provider)=provider else{return vec![]};
    if !truthy(provider.pointer("/capabilities/search"))||provider.get("search").is_none_or(Value::is_null){return vec![]}
    let mut out=vec!["song"];
    if provider.pointer("/search/searchAlbums").is_some_and(|value|!value.is_null())&&truthy(provider.pointer("/capabilities/albums")){out.push("album")}
    if provider.pointer("/search/searchPlaylists").is_some_and(|value|!value.is_null())&&truthy(provider.pointer("/capabilities/playlists")){out.push("playlist")}
    out
}

/// Cached like-state read. `media_id` is after the provider's optional like-id adaptation.
pub fn omni_is_song_liked(source_kind:&str,provider_id:&str,media_id:&Value,source_shown:bool,account:Option<&Value>)->bool{
    if source_kind!="online"||!source_shown{return false}
    let song_key=js_string(media_id);
    if let Some(wanted)=account.and_then(|account|account.pointer(&format!("/wantedLikes/{}",song_key.replace('~',"~0").replace('/',"~1")))).filter(|value|!value.is_null()){
        return truthy(Some(wanted));
    }
    account.and_then(|account|account.get("likedSongIds")).and_then(Value::as_array).is_some_and(|ids|ids.iter().any(|id|js_string(id)==song_key))
}
