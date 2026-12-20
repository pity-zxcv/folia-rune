use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};

#[derive(Clone,Debug,Default,PartialEq)]
pub struct FoliumCallStats{pub calls:u64,pub total_ms:f64,pub longest_ms:f64,pub failures:u64,pub listener_ms:f64,pub listener_seconds:u64}
impl FoliumCallStats{
    pub fn as_json(&self)->Value{json!({"calls":self.calls,"totalMs":self.total_ms,"longestMs":self.longest_ms,"failures":self.failures,"listenerMs":self.listener_ms,"listenerSeconds":self.listener_seconds})}
}
#[derive(Clone,Debug,Default)]
struct Counters{stats:FoliumCallStats,listener_second:i64}
fn count(stats:&mut FoliumCallStats,elapsed:f64){stats.calls+=1;stats.total_ms+=elapsed;if elapsed>stats.longest_ms{stats.longest_ms=elapsed}}

#[derive(Default)]
pub struct FoliumGuard{
    stats_by_mod:BTreeMap<String,Counters>,
    untimed_source_mods:BTreeSet<String>,
    logged_source_member_throws:BTreeSet<String>,
}
pub enum Guarded<T,E>{Ok(T),Reported,Rethrown(E)}

impl FoliumGuard{
    pub fn stats(&self,mod_id:&str)->Option<FoliumCallStats>{self.stats_by_mod.get(mod_id).map(|c|c.stats.clone())}
    fn counters(&mut self,mod_id:&str)->&mut Counters{self.stats_by_mod.entry(mod_id.into()).or_insert_with(||Counters{listener_second:-1,..Counters::default()})}

    /// One synchronous call into mod code. `Err` is the host representation of a synchronous throw.
    /// Async thenable adoption remains a host boundary; `record_async_rejection` is its exact counter effect.
    pub fn run<T,E>(&mut self,mod_id:&str,call:impl FnOnce()->Result<T,E>,clock:&mut impl FnMut()->f64,rethrow:bool)->Guarded<T,E>{
        let started=clock();let result=call();let elapsed=clock()-started;
        let counters=self.counters(mod_id);count(&mut counters.stats,elapsed);
        match result{
            Ok(value)=>Guarded::Ok(value),
            Err(error)=>{counters.stats.failures+=1;if rethrow{Guarded::Rethrown(error)}else{Guarded::Reported}}
        }
    }
    pub fn call_folium_mod<T,E>(&mut self,mod_id:&str,call:impl FnOnce()->Result<T,E>,clock:&mut impl FnMut()->f64)->Guarded<T,E>{self.run(mod_id,call,clock,false)}
    pub fn time_folium_mod<T,E>(&mut self,mod_id:&str,call:impl FnOnce()->Result<T,E>,clock:&mut impl FnMut()->f64)->Guarded<T,E>{self.run(mod_id,call,clock,true)}
    pub fn record_async_rejection(&mut self,mod_id:&str){self.counters(mod_id).stats.failures+=1}

    pub fn mark_source_mod(&mut self,mod_id:&str,is_source:bool){if is_source{self.untimed_source_mods.insert(mod_id.into());}else{self.untimed_source_mods.remove(mod_id);}}
    pub fn call_source_member<T,E>(&mut self,mod_id:&str,call:impl FnOnce()->Result<T,E>,clock:&mut impl FnMut()->f64)->Guarded<T,E>{
        if self.untimed_source_mods.contains(mod_id){match call(){Ok(v)=>Guarded::Ok(v),Err(e)=>Guarded::Rethrown(e)}}else{self.time_folium_mod(mod_id,call,clock)}
    }
    /// A marked source member: uncountered, caught, answered by fallback. `true` means this throw was newly logged this run.
    pub fn source_member<T,F>(&mut self,mod_id:&str,where_name:&str,member:impl FnOnce()->Result<T,F>,fallback:impl FnOnce()->T)->(T,bool)where F:core::fmt::Debug{
        if !self.untimed_source_mods.contains(mod_id){panic!("unmarked source members use the normal gate in the host")}
        match member(){
            Ok(value)=>(value,false),
            Err(_)=>{
                let key=format!("{mod_id}\n{where_name}");let newly=self.logged_source_member_throws.insert(key);
                (fallback(),newly)
            }
        }
    }

    /// One invocation of a listener/callback wrapper.
    pub fn gated_callback<T,E>(&mut self,mod_id:&str,call:impl FnOnce()->Result<T,E>,clock:&mut impl FnMut()->f64)->Guarded<T,E>{
        let started=clock();let result=call();let elapsed=clock()-started;
        let counters=self.counters(mod_id);count(&mut counters.stats,elapsed);
        counters.stats.listener_ms+=elapsed;
        let second=(started/1000.0).floor() as i64;
        if second!=counters.listener_second{counters.listener_second=second;counters.stats.listener_seconds+=1}
        match result{Ok(v)=>Guarded::Ok(v),Err(e)=>{counters.stats.failures+=1;drop(e);Guarded::Reported}}
    }
}

/// Subscription ownership of one view handed to a mod. Listeners and unsubscribe handles are host-owned opaque ids.
pub struct FoliumGatedChannel{
    unique:bool,
    wrappers:BTreeMap<usize,usize>,
    live:BTreeMap<usize,usize>,
    released:bool,
}
impl FoliumGatedChannel{
    pub fn new(unique:bool)->Self{Self{unique,wrappers:BTreeMap::new(),live:BTreeMap::new(),released:false}}
    pub fn subscribe(&mut self,listener_id:usize,attach:impl FnOnce(usize)->usize)->Option<(usize,usize)>{
        if self.released{return None}
        let gated=*self.wrappers.entry(listener_id).or_insert(listener_id);
        let off=attach(gated);
        let key=if self.unique{gated}else{off};
        self.live.insert(key,off);
        Some((key,off))
    }
    /// Unsubscribing deletes the shared record but invokes the handle captured by its own subscription.
    /// Like upstream, a unique duplicate can remove the shared key and leave the later handle forgotten by `release`.
    pub fn unsubscribe(&mut self,key:usize,off:usize)->usize{self.live.remove(&key);off}
    pub fn release(&mut self)->Vec<usize>{self.released=true;let offs=self.live.values().copied().collect();self.live.clear();offs}
    pub fn live_len(&self)->usize{self.live.len()}
}


/// Shape and ownership of the context object handed to one mod mount. The actual object spread/freeze is host-side;
/// this model preserves exactly which members exist, which clocks expose only `get`, and the release ordering.
pub struct FoliumMountView{
    pub on_change:Option<FoliumGatedChannel>,
    pub lyric_time:Option<FoliumGatedChannel>,
    pub playback_time:Option<FoliumGatedChannel>,
    pub settings:Option<FoliumGatedChannel>,
    pub shape:Value,
}
impl FoliumMountView{
    pub fn new(has_subscribe:bool,has_lyric_time:bool,has_playback_time:bool,has_settings:bool,other_keys:&[&str])->Self{
        let mut keys=other_keys.iter().map(|key|(*key).to_owned()).collect::<Vec<_>>();
        if has_lyric_time{keys.push("lyricTime".into());keys.push("onLyricTime".into())}
        if has_playback_time{keys.push("playbackTime".into());keys.push("onPlaybackTime".into())}
        if has_settings{keys.push("settings".into())}
        if has_subscribe{keys.push("onChange".into())}
        keys.retain(|key|key!="subscribe");keys.sort();
        Self{
            on_change:has_subscribe.then(||FoliumGatedChannel::new(true)),
            lyric_time:has_lyric_time.then(||FoliumGatedChannel::new(true)),
            playback_time:has_playback_time.then(||FoliumGatedChannel::new(true)),
            settings:has_settings.then(||FoliumGatedChannel::new(false)),
            shape:json!({"keys":keys,"hasSubscribe":false,"lyricKeys":if has_lyric_time{json!(["get"])}else{Value::Null},"playbackKeys":if has_playback_time{json!(["get"])}else{Value::Null},"frozen":true,"clockFrozen":has_lyric_time||has_playback_time,"settingsFrozen":has_settings}),
        }
    }
    pub fn release(&mut self)->Vec<usize>{
        let mut out=Vec::new();
        if let Some(channel)=&mut self.on_change{out.extend(channel.release())}
        if let Some(channel)=&mut self.lyric_time{out.extend(channel.release())}
        if let Some(channel)=&mut self.playback_time{out.extend(channel.release())}
        if let Some(channel)=&mut self.settings{out.extend(channel.release())}
        out
    }
}
