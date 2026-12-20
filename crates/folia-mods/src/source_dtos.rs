use serde_json::{Map, Value, json};

pub const LYRIC_IDS_DATA_KEY: &str = "@lyricIds";
pub const SOURCE_DATA_MAX_CHARS: usize = 16 * 1024;
const TOP_LYRIC_IDS: [(&str, &str); 2] = [("qq", "qqMid"), ("kugou", "kgHash")];
const OLD_TOP_FIELDS: [&str; 6] = ["fee", "privilege", "noCopyrightRcmd", "resourceState", "t", "sourceType"];

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Number(value)) if value.as_f64().is_some_and(f64::is_finite) => value.to_string(),
        _ => String::new(),
    }
}

fn optional_text(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).filter(|value| !value.is_empty()).map(str::to_owned)
}

fn finite(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|value| value.is_finite())
}

fn jnum(value: f64) -> Value {
    if value.fract() == 0.0 { json!(value as i64) } else { json!(value) }
}

fn text_list(value: Option<&Value>) -> Option<Vec<String>> {
    let list = value?
        .as_array()?
        .iter()
        .filter_map(|item| item.as_str().filter(|item| !item.is_empty()).map(str::to_owned))
        .collect::<Vec<_>>();
    (!list.is_empty()).then_some(list)
}

fn catalog_ref(provider_id: &str, kind: &str, id: &str) -> Value {
    json!({"providerId":provider_id,"kind":kind,"id":id})
}

pub fn is_folium_source_song(value: &Value) -> bool {
    value.as_object().is_some_and(|song| {
        song.get("id").and_then(Value::as_str).is_some_and(|id| !id.is_empty())
            && song.get("title").is_some_and(Value::is_string)
    })
}

fn named_refs(provider_id: &str, value: Option<&Value>) -> Vec<Value> {
    let mut artists = Vec::new();
    let Some(items) = value.and_then(Value::as_array) else { return artists };
    for item in items {
        let Some(reference) = item.as_object() else { continue };
        let id = text(reference.get("id"));
        let name = text(reference.get("name"));
        if name.is_empty() && id.is_empty() {
            continue;
        }
        let mut artist = Map::new();
        artist.insert("id".to_owned(), json!(id));
        artist.insert("name".to_owned(), json!(name));
        if !artist["id"].as_str().unwrap().is_empty() && reference.get("ref") != Some(&Value::Bool(false)) {
            artist.insert("catalogRef".to_owned(), catalog_ref(provider_id, "artist", artist["id"].as_str().unwrap()));
        }
        artists.push(Value::Object(artist));
    }
    artists
}

fn json_record(value: Option<&Value>) -> Option<Map<String, Value>> {
    let object = value?.as_object()?;
    let serialized = serde_json::to_string(&Value::Object(object.clone())).ok()?;
    if serialized.len() > SOURCE_DATA_MAX_CHARS {
        return None;
    }
    serde_json::from_str::<Value>(&serialized).ok()?.as_object().cloned()
}

fn lyric_ids_of(value: Option<&Value>) -> Option<Map<String, Value>> {
    let found = value?.as_object()?;
    let mut ids = Map::new();
    for (key, value) in found {
        if value.is_string() {
            ids.insert(key.clone(), value.clone());
        }
    }
    (!ids.is_empty()).then_some(ids)
}

pub fn to_host_song(provider_id: &str, song: &Value) -> Value {
    let raw = song.as_object().cloned().unwrap_or_default();
    let id = raw.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
    let public_id = optional_text(raw.get("publicId"));
    let album = raw.get("album").and_then(Value::as_object);
    let album_id = album.map(|album| text(album.get("id"))).unwrap_or_default();
    let cover_url =
        optional_text(raw.get("coverUrl")).or_else(|| album.and_then(|album| optional_text(album.get("coverUrl"))));
    let lyric_ids = lyric_ids_of(raw.get("lyricIds"));
    let mut top_ids = Vec::new();
    for (source, field) in TOP_LYRIC_IDS {
        if let Some(value) = lyric_ids.as_ref().and_then(|ids| optional_text(ids.get(source))) {
            top_ids.push((field, value));
        }
    }
    let data = json_record(raw.get("data"));
    let provider_data = if let Some(lyric_ids) = lyric_ids {
        let mut merged = data.clone().unwrap_or_default();
        merged.insert(LYRIC_IDS_DATA_KEY.to_owned(), Value::Object(lyric_ids));
        Some(merged)
    } else {
        data
    };
    let row = raw.get("row").and_then(Value::as_object);
    let row_id = row.and_then(|row| optional_text(row.get("id")));
    let listen_count = row.and_then(|row| finite(row.get("listenCount")));
    let duration_ms = finite(raw.get("durationMs"));
    let replay_gain = raw.get("replayGain").and_then(Value::as_object);

    let mut album_out = Map::new();
    album_out.insert("id".to_owned(), json!(album_id));
    album_out.insert("name".to_owned(), json!(album.map(|album| text(album.get("name"))).unwrap_or_default()));
    if let Some(cover_url) = cover_url.clone() {
        album_out.insert("coverUrl".to_owned(), json!(cover_url));
    }
    if !album_out["id"].as_str().unwrap().is_empty()
        && album.and_then(|album| album.get("ref")) != Some(&Value::Bool(false))
    {
        album_out.insert("catalogRef".to_owned(), catalog_ref(provider_id, "album", album_out["id"].as_str().unwrap()));
    }

    let mut out = Map::new();
    out.insert("id".to_owned(), json!(public_id.unwrap_or_else(|| id.clone())));
    out.insert("name".to_owned(), raw.get("title").cloned().unwrap_or(json!("")));
    out.insert("artists".to_owned(), json!(named_refs(provider_id, raw.get("artists"))));
    out.insert("album".to_owned(), Value::Object(album_out));
    out.insert("durationMs".to_owned(), jnum(duration_ms.filter(|duration| *duration > 0.0).unwrap_or(0.0)));
    if let Some(aliases) = text_list(raw.get("aliases")) {
        out.insert("aliases".to_owned(), json!(aliases));
    }
    if let Some(translated) = text_list(raw.get("translatedTitles")) {
        out.insert("translatedNames".to_owned(), json!(translated));
    }
    if raw.get("pureMusic") == Some(&Value::Bool(true)) {
        out.insert("isPureMusic".to_owned(), json!(true));
    }
    if raw.get("video") == Some(&Value::Bool(true)) {
        out.insert("isVideo".to_owned(), json!(true));
    }
    if let Some(kind) = raw.get("kind").and_then(Value::as_str).filter(|kind| !kind.is_empty() && *kind != "song") {
        out.insert("itemKind".to_owned(), json!(kind));
    }
    if let Some(replay_gain) = replay_gain {
        out.insert("replayGain".to_owned(), Value::Object(replay_gain.clone()));
    }
    for (field, value) in top_ids {
        out.insert(field.to_owned(), json!(value));
    }
    if let Some(row_id) = row_id {
        out.insert("collectionRowId".to_owned(), json!(row_id));
    }
    if let Some(listen_count) = listen_count {
        out.insert("listenCount".to_owned(), jnum(listen_count));
    }
    let mut source_ref = Map::new();
    source_ref.insert("kind".to_owned(), json!("online"));
    source_ref.insert("providerId".to_owned(), json!(provider_id));
    source_ref.insert("mediaId".to_owned(), json!(id));
    if let Some(variant) = optional_text(raw.get("variant")) {
        source_ref.insert("variant".to_owned(), json!(variant));
    }
    if let Some(provider_data) = provider_data {
        source_ref.insert("providerData".to_owned(), Value::Object(provider_data));
    }
    out.insert("sourceRef".to_owned(), Value::Object(source_ref));
    Value::Object(out)
}

fn source_refs_of(artists: Option<&Value>) -> Vec<Value> {
    artists
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|artist| {
            let mut out = Map::new();
            out.insert("id".to_owned(), json!(text(artist.get("id"))));
            out.insert("name".to_owned(), json!(artist.get("name").and_then(Value::as_str).unwrap_or_default()));
            if artist.get("catalogRef").is_none() {
                out.insert("ref".to_owned(), json!(false));
            }
            Value::Object(out)
        })
        .collect()
}

pub fn to_source_song(song: &Value) -> Value {
    let loose = song.as_object().cloned().unwrap_or_default();
    let reference =
        loose.get("sourceRef").filter(|reference| reference.get("kind").and_then(Value::as_str) == Some("online"));
    let provider_data = reference.and_then(|reference| reference.get("providerData")).and_then(Value::as_object);
    let mut lyric_ids = Map::new();
    if let Some(kept) = provider_data.and_then(|data| data.get(LYRIC_IDS_DATA_KEY)).and_then(Value::as_object) {
        for (source, value) in kept {
            if value.is_string() {
                lyric_ids.insert(source.clone(), value.clone());
            }
        }
    }
    for (source, field) in TOP_LYRIC_IDS {
        if let Some(value) = loose.get(field).filter(|value| !value.is_null()) {
            lyric_ids.insert(source.to_owned(), value.clone());
        }
    }
    let mut data = provider_data
        .map(|provider_data| {
            provider_data
                .iter()
                .filter(|(key, _)| key.as_str() != LYRIC_IDS_DATA_KEY)
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect::<Map<_, _>>()
        })
        .filter(|data: &Map<String, Value>| !data.is_empty());
    for field in OLD_TOP_FIELDS {
        let Some(value) = loose.get(field).filter(|value| !value.is_null()) else { continue };
        if data.as_ref().is_some_and(|data| data.contains_key(field)) {
            continue;
        }
        data.get_or_insert_with(Map::new).insert(field.to_owned(), value.clone());
    }

    let album = loose.get("album").and_then(Value::as_object);
    let media_id = reference
        .and_then(|reference| reference.get("mediaId").and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_else(|| text(loose.get("id")));
    let mut out = Map::new();
    out.insert("id".to_owned(), json!(media_id.clone()));
    let host_id = loose.get("id").filter(|id| !id.is_null()).map(|id| text(Some(id))).unwrap_or_default();
    if reference.is_some() && !host_id.is_empty() && host_id != media_id {
        out.insert("publicId".to_owned(), json!(host_id));
    }
    out.insert("title".to_owned(), json!(loose.get("name").and_then(Value::as_str).unwrap_or_default()));
    out.insert("artists".to_owned(), json!(source_refs_of(loose.get("artists"))));
    if album.is_some_and(|album| {
        album.get("name").and_then(Value::as_str).is_some_and(|name| !name.is_empty()) || album.contains_key("id")
    }) {
        let album = album.unwrap();
        let mut album_out = Map::new();
        album_out.insert("id".to_owned(), json!(text(album.get("id"))));
        album_out.insert("name".to_owned(), json!(album.get("name").and_then(Value::as_str).unwrap_or_default()));
        if let Some(cover) = album.get("coverUrl").and_then(Value::as_str) {
            album_out.insert("coverUrl".to_owned(), json!(cover));
        }
        if album.get("catalogRef").is_none() {
            album_out.insert("ref".to_owned(), json!(false));
        }
        out.insert("album".to_owned(), Value::Object(album_out));
    }
    if let Some(duration) = finite(loose.get("durationMs")).filter(|duration| *duration != 0.0) {
        out.insert("durationMs".to_owned(), jnum(duration));
    }
    if let Some(cover) = album.and_then(|album| album.get("coverUrl")).and_then(Value::as_str) {
        out.insert("coverUrl".to_owned(), json!(cover));
    }
    if let Some(aliases) = loose.get("aliases").and_then(Value::as_array).filter(|items| !items.is_empty()) {
        out.insert("aliases".to_owned(), json!(aliases));
    }
    if let Some(names) = loose.get("translatedNames").and_then(Value::as_array).filter(|items| !items.is_empty()) {
        out.insert("translatedTitles".to_owned(), json!(names));
    }
    if let Some(variant) = reference.and_then(|reference| reference.get("variant")).and_then(Value::as_str) {
        out.insert("variant".to_owned(), json!(variant));
    }
    if loose.get("isPureMusic").and_then(Value::as_bool) == Some(true) {
        out.insert("pureMusic".to_owned(), json!(true));
    }
    if loose.get("isVideo").and_then(Value::as_bool) == Some(true) {
        out.insert("video".to_owned(), json!(true));
    }
    if let Some(kind) = loose.get("itemKind").and_then(Value::as_str).filter(|kind| !kind.is_empty()) {
        out.insert("kind".to_owned(), json!(kind));
    }
    if !lyric_ids.is_empty() {
        out.insert("lyricIds".to_owned(), Value::Object(lyric_ids));
    }
    if loose.get("collectionRowId").is_some_and(|value| value.as_str().is_some_and(|value| !value.is_empty()))
        || loose.contains_key("listenCount")
    {
        let mut row = Map::new();
        if let Some(id) = loose.get("collectionRowId").and_then(Value::as_str).filter(|id| !id.is_empty()) {
            row.insert("id".to_owned(), json!(id));
        }
        if let Some(count) = loose.get("listenCount") {
            row.insert("listenCount".to_owned(), count.clone());
        }
        out.insert("row".to_owned(), Value::Object(row));
    }
    if let Some(replay_gain) = loose.get("replayGain").and_then(Value::as_object) {
        out.insert("replayGain".to_owned(), Value::Object(replay_gain.clone()));
    }
    if let Some(data) = data {
        out.insert("data".to_owned(), Value::Object(data));
    }
    Value::Object(out)
}

pub fn to_source_song_or_id(song: &Value) -> Value {
    if song.is_object() { to_source_song(song) } else { json!(text(Some(song))) }
}

pub fn to_host_user(value: &Value) -> Value {
    let user = value.as_object().cloned().unwrap_or_default();
    let mut out = Map::new();
    out.insert("id".to_owned(), json!(text(user.get("id"))));
    out.insert("nickname".to_owned(), json!(text(user.get("nickname"))));
    if let Some(avatar) = optional_text(user.get("avatarUrl")) {
        out.insert("avatarUrl".to_owned(), json!(avatar));
    }
    if let Some(background) = optional_text(user.get("backgroundUrl")) {
        out.insert("backgroundUrl".to_owned(), json!(background));
    }
    if let Some(vip) = finite(user.get("vipType")) {
        out.insert("vipType".to_owned(), json!(vip));
    }
    Value::Object(out)
}

pub fn to_source_user(user: &Value) -> Value {
    let mut out = Map::new();
    out.insert("id".to_owned(), json!(text(user.get("id"))));
    out.insert("nickname".to_owned(), user.get("nickname").cloned().unwrap_or(json!("")));
    if let Some(avatar) = user.get("avatarUrl").and_then(Value::as_str).filter(|avatar| !avatar.is_empty()) {
        out.insert("avatarUrl".to_owned(), json!(avatar));
    }
    if let Some(background) =
        user.get("backgroundUrl").and_then(Value::as_str).filter(|background| !background.is_empty())
    {
        out.insert("backgroundUrl".to_owned(), json!(background));
    }
    if let Some(vip) = user.get("vipType") {
        out.insert("vipType".to_owned(), vip.clone());
    }
    Value::Object(out)
}

fn fm_launch_of(value: Option<&Value>) -> Option<Map<String, Value>> {
    let fm = value?.as_object()?;
    let mode = fm.get("mode").and_then(Value::as_str)?;
    if !matches!(mode, "DEFAULT" | "FAMILIAR" | "EXPLORE" | "SCENE_RCMD" | "PUZZLE_MODE_RCMD") {
        return None;
    }
    let mut out = Map::new();
    out.insert("mode".to_owned(), json!(mode));
    out.insert("scene".to_owned(), fm.get("scene").filter(|value| value.is_string()).cloned().unwrap_or(Value::Null));
    if fm.contains_key("station") {
        out.insert(
            "station".to_owned(),
            fm.get("station").filter(|value| value.is_string()).cloned().unwrap_or(Value::Null),
        );
    }
    Some(out)
}

pub fn to_host_collection(provider_id: &str, collection: &Value) -> Value {
    let raw = collection.as_object().cloned().unwrap_or_default();
    let artists = named_refs(provider_id, raw.get("artists"));
    let personal_fm = fm_launch_of(raw.get("personalFm"));
    let data = json_record(raw.get("data"));
    let creator = raw.get("creator").filter(|value| value.is_object());
    let mut out = Map::new();
    out.insert("providerId".to_owned(), json!(provider_id));
    out.insert("id".to_owned(), json!(text(raw.get("id"))));
    out.insert("name".to_owned(), json!(text(raw.get("name"))));
    let type_text = text(raw.get("type"));
    out.insert("type".to_owned(), json!(if type_text.is_empty() { "playlist".to_owned() } else { type_text }));
    if let Some(cover) = optional_text(raw.get("coverUrl")) {
        out.insert("coverUrl".to_owned(), json!(cover));
    }
    if let Some(description) = raw.get("description").filter(|value| value.is_string()) {
        out.insert("description".to_owned(), description.clone());
    }
    for field in ["trackCount", "albumCount", "publishedAt", "playCount", "updatedAt", "tracksUpdatedAt"] {
        if let Some(value) = finite(raw.get(field)) {
            out.insert(field.to_owned(), json!(value));
        }
    }
    if let Some(value) = raw.get("isOwned").filter(|value| value.is_boolean()) {
        out.insert("isOwned".to_owned(), value.clone());
    }
    if let Some(creator) = creator {
        out.insert("creator".to_owned(), to_host_user(creator));
    }
    if !artists.is_empty() {
        out.insert("artists".to_owned(), json!(artists));
    }
    if let Some(aliases) = text_list(raw.get("aliases")) {
        out.insert("aliases".to_owned(), json!(aliases));
    }
    if let Some(publisher) = raw.get("publisher").filter(|value| value.is_string()) {
        out.insert("publisher".to_owned(), publisher.clone());
    }
    if let Some(value) = raw.get("isLiked").filter(|value| value.is_boolean()) {
        out.insert("isLiked".to_owned(), value.clone());
    }
    if let Some(rank) = raw.get("listeningRank").and_then(Value::as_str).filter(|rank| matches!(*rank, "week" | "all"))
    {
        out.insert("listeningRank".to_owned(), json!(rank));
    }
    if let Some(personal_fm) = personal_fm {
        out.insert("personalFm".to_owned(), Value::Object(personal_fm));
    }
    if let Some(data) = data {
        out.insert("providerData".to_owned(), Value::Object(data));
    }
    Value::Object(out)
}

pub fn to_source_collection(collection: &Value) -> Value {
    let mut out = Map::new();
    out.insert("id".to_owned(), json!(text(collection.get("id"))));
    out.insert("type".to_owned(), collection.get("type").cloned().unwrap_or(json!("")));
    out.insert("name".to_owned(), collection.get("name").cloned().unwrap_or(json!("")));
    if let Some(cover) = collection.get("coverUrl").and_then(Value::as_str).filter(|cover| !cover.is_empty()) {
        out.insert("coverUrl".to_owned(), json!(cover));
    }
    for key in ["description", "trackCount", "albumCount", "isOwned"] {
        if let Some(value) = collection.get(key) {
            out.insert(key.to_owned(), value.clone());
        }
    }
    if let Some(creator) = collection.get("creator") {
        out.insert("creator".to_owned(), to_source_user(creator));
    }
    if let Some(artists) = collection.get("artists") {
        out.insert("artists".to_owned(), json!(source_refs_of(Some(artists))));
    }
    if let Some(aliases) = collection.get("aliases") {
        out.insert("aliases".to_owned(), aliases.clone());
    }
    for key in ["publishedAt", "publisher", "playCount", "updatedAt", "tracksUpdatedAt", "isLiked"] {
        if let Some(value) = collection.get(key) {
            out.insert(key.to_owned(), value.clone());
        }
    }
    if let Some(rank) = collection
        .get("listeningRank")
        .filter(|rank| !rank.is_null() && *rank != &Value::String(String::new()) && *rank != &Value::Bool(false))
    {
        out.insert("listeningRank".to_owned(), rank.clone());
    }
    if let Some(personal) =
        collection.get("personalFm").filter(|personal| !personal.is_null() && *personal != &Value::Bool(false))
    {
        out.insert("personalFm".to_owned(), personal.clone());
    }
    if let Some(data) = collection.get("providerData").filter(|data| !data.is_null() && *data != &Value::Bool(false)) {
        out.insert("data".to_owned(), data.clone());
    }
    Value::Object(out)
}

pub fn to_source_collection_or_id(collection: &Value) -> Value {
    if collection.is_object() { to_source_collection(collection) } else { json!(text(Some(collection))) }
}

pub fn to_host_page(value: &Value, offset: f64, convert: impl Fn(&Value) -> Option<Value>) -> Value {
    let page = value.as_object();
    let given = page.and_then(|page| page.get("items")).and_then(Value::as_array).cloned().unwrap_or_default();
    let items = given.iter().filter_map(convert).collect::<Vec<_>>();
    let total = finite(page.and_then(|page| page.get("total")));
    let next_offset = finite(page.and_then(|page| page.get("nextOffset")));
    let mut out = Map::new();
    out.insert("items".to_owned(), json!(items));
    if let Some(total) = total {
        out.insert("total".to_owned(), json!(total));
    }
    out.insert("hasMore".to_owned(), json!(page.and_then(|page| page.get("hasMore")) == Some(&Value::Bool(true))));
    out.insert("nextOffset".to_owned(), json!(next_offset.unwrap_or(offset + given.len() as f64)));
    Value::Object(out)
}
