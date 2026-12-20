//! Deterministic cache and request-coalescing rules of `utils/lyrics/matchAliases.ts`.

use serde_json::Value;
use std::collections::{HashMap,HashSet,VecDeque};

pub const ARTIST_ALIAS_CANDIDATES:usize=10;
pub const ARTIST_ALIAS_TIMEOUT_MS:u64=3500;
pub const ARTIST_ALIAS_CACHE_LIMIT:usize=2000;
pub const ARTIST_ALIASES_KEPT_MS:u64=24*60*60*1000;
pub const ARTIST_NO_ALIASES_KEPT_MS:u64=60*60*1000;

fn id_text(value:&Value)->String{
    match value{Value::String(id)=>id.clone(),Value::Number(id)=>id.to_string(),_=>String::new()}
}

pub fn folium_match_artist_ids(song:&Value)->Vec<String>{
    song.get("artists").and_then(Value::as_array).into_iter().flatten()
        .filter_map(|artist|artist.as_object()?.get("id").map(id_text))
        .filter(|id|!id.is_empty()).collect()
}

pub fn is_near_alias_candidate(duration_matched:Option<bool>,title_matched:bool,artist_matched:bool)->bool{
    duration_matched==Some(true)&&title_matched&&!artist_matched
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct AliasPlan{
    pub artist_ids:Vec<String>,
    pub known:Vec<(String,Vec<String>)>,
    pub joined:Vec<String>,
    pub missing:Vec<String>,
    pub asked_song_indices:Vec<usize>,
}

#[derive(Debug,Default)]
pub struct FoliumMatchAliasCache{
    entries:HashMap<String,(Vec<String>,u64)>,
    order:VecDeque<String>,
    pending:HashMap<String,u64>,
    next_token:u64,
}

impl FoliumMatchAliasCache{
    fn key(source:&str,artist_id:&str)->String{format!("{source}\0{artist_id}")}

    pub fn read(&mut self,source:&str,artist_id:&str,now:u64)->Option<Vec<String>>{
        let key=Self::key(source,artist_id);
        let Some((aliases,until))=self.entries.get(&key).cloned() else{return None};
        self.order.retain(|entry|entry!=&key);
        if until<=now{
            self.entries.remove(&key);
            return None
        }
        self.order.push_back(key);
        Some(aliases)
    }

    pub fn keep(&mut self,source:&str,artist_id:&str,aliases:Vec<String>,now:u64){
        let key=Self::key(source,artist_id);
        self.order.retain(|entry|entry!=&key);
        let ttl=if aliases.is_empty(){ARTIST_NO_ALIASES_KEPT_MS}else{ARTIST_ALIASES_KEPT_MS};
        self.entries.insert(key.clone(),(aliases,now+ttl));
        self.order.push_back(key);
        while self.order.len()>ARTIST_ALIAS_CACHE_LIMIT{
            let Some(oldest)=self.order.pop_front() else{break};
            self.entries.remove(&oldest);
        }
    }

    pub fn pending_token(&self,source:&str,artist_id:&str)->Option<u64>{
        self.pending.get(&Self::key(source,artist_id)).copied()
    }

    pub fn start_pending(&mut self,source:&str,artist_id:&str)->u64{
        self.next_token+=1;
        let token=self.next_token;
        self.pending.insert(Self::key(source,artist_id),token);
        token
    }

    /// Finish a started per-artist answer. Success is kept even when the caller already timed out;
    /// failure/timeout only removes the pending entry when it is still the same call.
    pub fn finish_pending(&mut self,source:&str,artist_id:&str,token:u64,answer:Option<Vec<String>>,now:u64){
        if self.pending_token(source,artist_id)==Some(token){self.pending.remove(&Self::key(source,artist_id));}
        if let Some(aliases)=answer{self.keep(source,artist_id,aliases,now)}
    }

    /// Plan one lookup: only the first ten candidate songs are considered, artist ids are unique in
    /// encounter order, fresh cache reads are touched to most-recently-used, pending ids are joined,
    /// and the backend is asked only for songs containing at least one missing id.
    pub fn plan(&mut self,source:&str,songs:&[Value],now:u64)->AliasPlan{
        let candidates=&songs[..songs.len().min(ARTIST_ALIAS_CANDIDATES)];
        let mut artist_ids=Vec::new();
        let mut seen=HashSet::new();
        for song in candidates{
            for id in folium_match_artist_ids(song){
                if seen.insert(id.clone()){artist_ids.push(id)}
            }
        }
        let mut known=Vec::new();
        let mut joined=Vec::new();
        let mut missing=Vec::new();
        for id in &artist_ids{
            if let Some(aliases)=self.read(source,id,now){known.push((id.clone(),aliases))}
            else if self.pending_token(source,id).is_some(){joined.push(id.clone())}
            else{missing.push(id.clone())}
        }
        let missing_set:HashSet<&str>=missing.iter().map(String::as_str).collect();
        let asked_song_indices=candidates.iter().enumerate()
            .filter(|(_,song)|folium_match_artist_ids(song).iter().any(|id|missing_set.contains(id.as_str())))
            .map(|(index,_)|index).collect();
        AliasPlan{artist_ids,known,joined,missing,asked_song_indices}
    }

    pub fn len(&self)->usize{self.entries.len()}
    pub fn clear(&mut self){self.entries.clear();self.order.clear();self.pending.clear()}
}
