use md5::{Digest,Md5};
use serde_json::{Value,json};
use std::collections::HashMap;
use url::Url;

pub const NAVIDROME_MAX_STABLE_URL_SALT_CACHE_ENTRIES:usize=512;

fn md5_hex(input:&str)->String{format!("{:x}",Md5::digest(input.as_bytes()))}
fn stable_cache_key(config:&Value)->String{md5_hex(&json!([config["serverUrl"],config["username"],config["passwordHash"]]).to_string())}
fn auth_pairs(config:&Value,salt:&str)->Vec<(String,String)>{
    vec![
        ("u".into(),config["username"].as_str().unwrap_or("").to_owned()),
        ("t".into(),md5_hex(&format!("{}{}",config["passwordHash"].as_str().unwrap_or(""),salt))),
        ("s".into(),salt.to_owned()),
        ("v".into(),"1.16.1".into()),
        ("c".into(),"Folia".into()),
        ("f".into(),"json".into()),
    ]
}

/// Upstream's insertion-ordered LRU of per-scope salts for stable stream/cover URLs.
#[derive(Default)]
pub struct NavidromeStableUrlSalts{
    entries:HashMap<String,String>,
    order:Vec<String>,
}
impl NavidromeStableUrlSalts{
    pub fn clear(&mut self){self.entries.clear();self.order.clear()}
    pub fn len(&self)->usize{self.entries.len()}
    pub fn salt_for(&mut self,config:&Value,scope:&str,generate:impl FnOnce()->String)->String{
        let key=format!("{}:{}",stable_cache_key(config),scope);
        if let Some(salt)=self.entries.get(&key).cloned(){
            self.order.retain(|existing|existing!=&key);self.order.push(key);return salt
        }
        let salt=generate();
        self.entries.insert(key.clone(),salt.clone());self.order.push(key);
        if self.entries.len()>NAVIDROME_MAX_STABLE_URL_SALT_CACHE_ENTRIES{
            let oldest=self.order.remove(0);self.entries.remove(&oldest);
        }
        salt
    }
}

fn endpoint_url(server_url:&str,endpoint:&str,auth:&[(String,String)],extra:&[(String,String)])->String{
    let mut url=Url::parse(&format!("{server_url}/rest/{endpoint}")).unwrap();
    for(key,value)in auth.iter().chain(extra.iter()){url.query_pairs_mut().append_pair(key,value);}
    url.to_string()
}

pub fn navidrome_stream_url(config:&Value,song_id:&str,format:Option<&str>,salts:&mut NavidromeStableUrlSalts,salt:impl FnOnce()->String)->String{
    let scope=format!("stream:{}:{}",song_id,format.unwrap_or(""));
    let salt=salts.salt_for(config,&scope,salt);
    let auth=auth_pairs(config,&salt);
    let mut extra=vec![("id".into(),song_id.to_owned())];
    if let Some(format)=format{extra.push(("format".into(),format.to_owned()))}
    endpoint_url(config["serverUrl"].as_str().unwrap_or(""),"stream",&auth,&extra)
}
pub fn navidrome_cover_art_url(config:&Value,cover_art_id:&str,size:Option<u32>,salts:&mut NavidromeStableUrlSalts,salt:impl FnOnce()->String)->String{
    let scope=format!("cover:{}:{}",cover_art_id,size.map(|size|size.to_string()).unwrap_or_default());
    let salt=salts.salt_for(config,&scope,salt);
    let auth=auth_pairs(config,&salt);
    let mut extra=vec![("id".into(),cover_art_id.to_owned())];
    if let Some(size)=size{extra.push(("size".into(),size.to_string()))}
    endpoint_url(config["serverUrl"].as_str().unwrap_or(""),"getCoverArt",&auth,&extra)
}

pub fn build_navidrome_capabilities(extensions:&[Value],open_subsonic:bool)->Value{
    let mut versions=serde_json::Map::new();
    for extension in extensions{
        if let Some(name)=extension.get("name").and_then(Value::as_str){versions.insert(name.to_owned(),extension.get("versions").cloned().unwrap_or_else(||json!([])));}
    }
    let has=|name:&str|versions.contains_key(name);
    json!({"openSubsonic":open_subsonic,"extensionVersions":versions,"supportsApiKeyAuthentication":has("apiKeyAuthentication"),"supportsFormPost":has("formPost"),"supportsPlaybackReport":has("playbackReport"),"supportsSongLyrics":has("songLyrics"),"supportsTranscoding":has("transcoding")})
}

fn copy_if_present(out:&mut serde_json::Map<String,Value>,song:&Value,key:&str){if let Some(value)=song.get(key).filter(|value|!value.is_null()){out.insert(key.to_owned(),value.clone());}}

/// Subsonic song → host NavidromeSong DTO. `now_ms` is only the upstream invalid-numeric-id fallback.
pub fn navidrome_song_dto(config:&Value,song:&Value,album:Option<&Value>,now_ms:i64,salts:&mut NavidromeStableUrlSalts,mut next_salt:impl FnMut()->String)->Value{
    let cover_id=song.get("coverArt").filter(|value|!value.is_null()).or_else(||album.and_then(|album|album.get("coverArt")).filter(|value|!value.is_null()));
    let cover_url=cover_id.and_then(Value::as_str).map(|id|navidrome_cover_art_url(config,id,Some(600),salts,&mut next_salt));
    let digits:String=song["id"].as_str().unwrap_or("").chars().filter(|ch|ch.is_ascii_digit()).collect();
    let numeric=digits.parse::<i64>().unwrap_or(now_ms).abs();
    let song_id=song["id"].as_str().unwrap_or("");
    let stream_url=navidrome_stream_url(config,song_id,None,salts,&mut next_salt);
    let mut data=serde_json::Map::new();
    data.insert("id".into(),json!(song_id));data.insert("streamUrl".into(),json!(stream_url));
    if let Some(cover)=cover_url.clone(){data.insert("coverArtUrl".into(),json!(cover));}
    for key in ["albumId","artistId","path","bitRate","suffix","contentType","bitDepth","samplingRate","channelCount","starred","replayGain"]{copy_if_present(&mut data,song,key)}
    json!({
        "id":-numeric,
        "name":song["title"],
        "artists":[{"id":0,"name":song["artist"]}],
        "album":{"id":0,"name":song["album"],"coverUrl":cover_url},
        "durationMs":song["duration"].as_f64().unwrap_or(0.0)*1000.0,
        "isNavidrome":true,
        "sourceRef":{"kind":"navidrome","mediaId":song_id},
        "navidromeData":data,
    })
}
