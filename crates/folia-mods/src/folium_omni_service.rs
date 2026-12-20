use serde_json::{Value,json};

pub const MAX_QUERY_LENGTH:usize=200;
pub const MAX_KEYS:usize=50;
pub const SEARCH_PAGE_FALLBACK:u64=30;
pub const SEARCH_PAGE_MOST:u64=50;
pub const LIST_PAGE_FALLBACK:u64=50;
pub const LIST_PAGE_MOST:u64=100;
pub const FOLIUM_COLLECTION_REF_PREFIX:&str="collection-";
pub const FOLIUM_OMNI_SONG_REF_PREFIX:&str="song-";

fn invalid(problem:&str)->Value{json!({"name":"TypeError","message":format!("invalid-arguments: {problem}"),"code":Value::Null})}
pub fn folium_omni_error(code:&str)->Value{json!({"name":"Error","message":code,"code":code})}
pub fn omni_unavailable(context:&str)->Value{json!({"name":"Error","message":format!("omni-unavailable-in-{context}-context"),"code":Value::Null})}

pub fn validate_folium_query(query:&str)->Result<String,Value>{
    let trimmed=query.trim();
    let length=trimmed.encode_utf16().count();
    if length==0||length>MAX_QUERY_LENGTH{Err(invalid(&format!("query must be 1-{MAX_QUERY_LENGTH} characters after trimming")))}else{Ok(trimmed.into())}
}

pub fn validate_folium_options(options:&Value)->Result<(),Value>{
    if options.is_object(){Ok(())}else{Err(invalid("options must be an object"))}
}

pub fn optional_nonempty_string(options:&Value,name:&str)->Result<Option<String>,Value>{
    match options.get(name){
        None=>Ok(None),
        Some(Value::String(value))if !value.is_empty()=>Ok(Some(value.clone())),
        _=>Err(invalid(&format!("options.{name} must be a non-empty string"))),
    }
}

pub fn folium_limit(limit:Option<f64>,fallback:u64,most:u64)->Result<u64,Value>{
    match limit{
        None=>Ok(fallback),
        Some(value)if value.is_finite()=>Ok((value.floor() as i64).clamp(1,most as i64) as u64),
        _=>Err(invalid("options.limit must be a finite number")),
    }
}

pub fn folium_page(options:&Value,fallback:u64,most:u64)->Result<Value,Value>{
    Ok(json!({"cursor":optional_nonempty_string(options,"cursor")?,"limit":folium_limit(options.get("limit").and_then(Value::as_f64),fallback,most)?}))
}

pub fn folium_song_ref(song:&Value)->Result<String,Value>{
    match song.get("ref").and_then(Value::as_str){
        Some(reference)if reference.starts_with(FOLIUM_OMNI_SONG_REF_PREFIX)=>Ok(reference.into()),
        _=>Err(invalid("pass a song DTO that came from the host")),
    }
}

pub fn folium_collection_ref(collection:&Value)->Result<String,Value>{
    match collection.get("ref").and_then(Value::as_str){
        Some(reference)if reference.starts_with(FOLIUM_COLLECTION_REF_PREFIX)=>Ok(reference.into()),
        _=>Err(invalid("pass a collection DTO that came from the host")),
    }
}

pub fn validate_folium_song_keys(keys:&Value)->Result<Vec<Value>,Value>{
    let Some(items)=keys.as_array()else{return Err(invalid(&format!("keys must be an array of 1-{MAX_KEYS} {{ source, id }}")))};
    if items.is_empty()||items.len()>MAX_KEYS{return Err(invalid(&format!("keys must be an array of 1-{MAX_KEYS} {{ source, id }}")))}
    let mut out=Vec::new();
    for (index,key) in items.iter().enumerate(){
        let source=key.get("source").and_then(Value::as_str);
        let id=key.get("id").and_then(Value::as_str);
        if source.is_none_or(str::is_empty)||id.is_none_or(str::is_empty){
            return Err(invalid(&format!("keys[{index}] must be {{ source, id }}, both non-empty strings")))
        }
        out.push(json!({"source":source.unwrap(),"id":id.unwrap()}));
    }
    Ok(out)
}

pub fn validate_folium_collection_key(key:&Value)->Result<Value,Value>{
    let source=key.get("source").and_then(Value::as_str);
    let kind=key.get("kind").and_then(Value::as_str);
    let id=key.get("id").and_then(Value::as_str);
    if source.is_none_or(str::is_empty)||!matches!(kind,Some("album")|Some("artist"))||id.is_none_or(str::is_empty){
        return Err(invalid("key must be { source, kind: 'album' | 'artist', id }, source and id non-empty strings"))
    }
    Ok(json!({"source":source.unwrap(),"kind":kind.unwrap(),"id":id.unwrap()}))
}
