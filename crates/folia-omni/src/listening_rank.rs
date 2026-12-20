use serde_json::{Map, Value, json};

pub const LISTENING_RANK_RANGES: [&str; 2] = ["week", "all"];
pub const DEFAULT_LISTENING_RANK_WEEK_NAME: &str = "Listening ranking · Last week";
pub const DEFAULT_LISTENING_RANK_ALL_NAME: &str = "Listening ranking · All time";
pub const DEFAULT_LISTENING_RANK_DESCRIPTION: &str = "Songs ranked by this account's listening on the platform";

fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => {
            let number = value.as_f64().unwrap_or_default();
            if number.fract() == 0.0 && number.abs() < 9.007_199_254_740_992e15 {
                format!("{number:.0}")
            } else {
                number.to_string()
            }
        }
        Value::String(value) => value.clone(),
        Value::Array(_) => "[object Array]".to_owned(),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

pub fn listening_rank_collection_with_translation(
    provider_id: &str,
    user: &Value,
    range: &str,
    songs: &[Value],
    week_name: &str,
    all_name: &str,
    description: &str,
) -> Value {
    let cover_url = songs
        .iter()
        .find_map(|song| song.pointer("/album/coverUrl").and_then(Value::as_str))
        .filter(|cover| !cover.is_empty())
        .or_else(|| user.get("avatarUrl").and_then(Value::as_str));

    let mut object = Map::new();
    object.insert("providerId".to_owned(), json!(provider_id));
    object.insert("id".to_owned(), json!(format!("listening-rank-{range}-{}", js_string(&user["id"]))));
    object.insert("type".to_owned(), json!("listening_rank"));
    object.insert("listeningRank".to_owned(), json!(range));
    object.insert("name".to_owned(), json!(if range == "week" { week_name } else { all_name }));
    object.insert("description".to_owned(), json!(description));
    if let Some(cover_url) = cover_url {
        object.insert("coverUrl".to_owned(), json!(cover_url));
    }
    object.insert("trackCount".to_owned(), json!(songs.len()));
    object.insert("isOwned".to_owned(), json!(false));
    object.insert("creator".to_owned(), user.clone());
    Value::Object(object)
}

pub fn listening_rank_collection(provider_id: &str, user: &Value, range: &str, songs: &[Value]) -> Value {
    listening_rank_collection_with_translation(
        provider_id,
        user,
        range,
        songs,
        DEFAULT_LISTENING_RANK_WEEK_NAME,
        DEFAULT_LISTENING_RANK_ALL_NAME,
        DEFAULT_LISTENING_RANK_DESCRIPTION,
    )
}

fn js_number(value: &Value) -> Option<f64> {
    match value {
        Value::Null => Some(0.0),
        Value::Bool(value) => Some(if *value { 1.0 } else { 0.0 }),
        Value::Number(value) => value.as_f64(),
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Some(0.0)
            } else if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
                u64::from_str_radix(hex, 16).ok().map(|value| value as f64)
            } else {
                trimmed.parse::<f64>().ok()
            }
        }
        Value::Array(_) | Value::Object(_) => None,
    }
}

pub fn with_listen_count(song: &Value, count: &Value) -> Value {
    let Some(value) = js_number(count).filter(|value| value.is_finite() && *value >= 0.0) else {
        return song.clone();
    };
    if matches!(count, Value::Null) || count.as_str() == Some("") {
        return song.clone();
    }
    let Value::Object(object) = song else {
        return song.clone();
    };
    let mut result = object.clone();
    result.insert("listenCount".to_owned(), json!(value.floor()));
    Value::Object(result)
}

pub fn listening_rank_page(songs: &[Value], limit: usize, offset: usize) -> Value {
    let end = offset.saturating_add(limit);
    let items = if offset >= songs.len() { Vec::new() } else { songs[offset..end.min(songs.len())].to_vec() };
    json!({
        "items": items,
        "total": songs.len(),
        "hasMore": offset + items.len() < songs.len(),
        "nextOffset": offset + items.len(),
    })
}
