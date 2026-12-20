use serde_json::{Value,json};
use std::collections::{HashMap,VecDeque};

pub const PER_MOD_PER_MINUTE:usize=120;
pub const PER_MOD_AT_ONCE:usize=8;
pub const PER_SOURCE_PER_MINUTE:usize=240;
pub const PER_SOURCE_AT_ONCE:usize=8;
pub const WINDOW_MS:u64=60_000;
pub const ANSWER_WITHIN_MS:u64=30_000;
pub const HOLD_AT_MOST_MS:u64=120_000;

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum FoliumSourceOrigin{Host,Mod}

#[derive(Clone,Debug)]
struct Allowance{
    per_minute:usize,
    at_once:usize,
    accepted:VecDeque<u64>,
    in_flight:usize,
    waiting:VecDeque<u64>,
}

impl Allowance{
    fn new(per_minute:usize,at_once:usize)->Self{Self{per_minute,at_once,accepted:VecDeque::new(),in_flight:0,waiting:VecDeque::new()}}
    fn has_room(&mut self,now:u64)->bool{
        while self.accepted.front().is_some_and(|at|now.saturating_sub(*at)>=WINDOW_MS){self.accepted.pop_front();}
        self.accepted.len()<self.per_minute
    }
}

#[derive(Clone,Debug)]
struct QuotaRequest{targets:Vec<String>,next:usize,held:Vec<String>,active:bool}

#[derive(Clone,Debug,Eq,PartialEq)]
pub enum QuotaStart{Started,Queued,RateLimited,Aborted}

/// Synchronous ledger behind `runFoliumRequest`. Promise settling, abort listeners and timers are host
/// boundaries; minute admission, place order and FIFO wakeups are modeled exactly here.
#[derive(Default)]
pub struct FoliumRequestQuota{
    allowances:HashMap<String,Allowance>,
    requests:HashMap<u64,QuotaRequest>,
    next:u64,
}

pub fn quota_error(code:&str)->Value{json!({"name":"Error","message":code,"code":code,"quota":true})}

impl FoliumRequestQuota{
    fn allowance(&mut self,key:&str,source:bool)->&mut Allowance{
        self.allowances.entry(key.into()).or_insert_with(||if source{Allowance::new(PER_SOURCE_PER_MINUTE,PER_SOURCE_AT_ONCE)}else{Allowance::new(PER_MOD_PER_MINUTE,PER_MOD_AT_ONCE)})
    }
    fn enter(&mut self,id:u64,from:usize)->QuotaStart{
        let Some(request)=self.requests.get(&id).cloned()else{return QuotaStart::Aborted};
        for index in from..request.targets.len(){
            let key=request.targets[index].clone();
            let source=key.starts_with("source:");
            let allowance=self.allowance(&key,source);
            if allowance.in_flight<allowance.at_once{
                allowance.in_flight+=1;
                if let Some(request)=self.requests.get_mut(&id){
                    request.next=index+1;
                    request.held.push(key);
                }
                continue;
            }
            allowance.waiting.push_back(id);
            if let Some(request)=self.requests.get_mut(&id){request.next=index;}
            return QuotaStart::Queued;
        }
        if let Some(request)=self.requests.get_mut(&id){request.active=true;}
        QuotaStart::Started
    }
    /// Accepts a request at `now` and either starts it or puts it in the oldest-first place queue.
    pub fn submit(&mut self,mod_id:&str,provider_id:&str,origin:FoliumSourceOrigin,per_source:bool,now:u64,aborted:bool)->(u64,QuotaStart){
        let id=self.next;self.next+=1;
        if aborted{return (id,QuotaStart::Aborted)}
        let own_key=format!("mod:{mod_id}");
        let source_key=format!("source:{provider_id}");
        if !self.allowance(&own_key,false).has_room(now){return (id,QuotaStart::RateLimited)}
        let uses_source=origin==FoliumSourceOrigin::Host&&per_source;
        if uses_source&&!self.allowance(&source_key,true).has_room(now){return (id,QuotaStart::RateLimited)}
        self.allowance(&own_key,false).accepted.push_back(now);
        if uses_source{self.allowance(&source_key,true).accepted.push_back(now);}
        let targets=if origin==FoliumSourceOrigin::Host{
            if uses_source{vec![own_key,source_key]}else{vec![own_key]}
        }else{Vec::new()};
        self.requests.insert(id,QuotaRequest{targets,next:0,held:Vec::new(),active:false});
        let result=self.enter(id,0);
        (id,result)
    }
    /// A source mod calling its own source bypasses quota entirely (`createFoliumRequestGate`).
    pub fn submit_gate(&mut self,mod_id:&str,provider_id:&str,origin:FoliumSourceOrigin,owns_source:bool,now:u64,aborted:bool)->(u64,QuotaStart){
        if owns_source{
            let id=self.next;self.next+=1;
            self.requests.insert(id,QuotaRequest{targets:Vec::new(),next:0,held:Vec::new(),active:true});
            return (id,if aborted{QuotaStart::Aborted}else{QuotaStart::Started})
        }
        self.submit(mod_id,provider_id,origin,true,now,aborted)
    }
    fn resume(&mut self,id:u64,key:&str)->bool{
        let mut index=0;
        if let Some(request)=self.requests.get_mut(&id){
            index=request.next+1;
            request.held.push(key.into());
        }
        self.enter(id,index)==QuotaStart::Started
    }
    /// Whether this accepted request currently holds all of its places. A host with a synchronous
    /// worker boundary polls this while other worker threads finish theirs.
    pub fn is_active(&self,id:u64)->bool{self.requests.get(&id).is_some_and(|request|request.active)}
    /// Removes a still-queued request before it starts. Active requests are not cancellable here:
    /// upstream's abort reaches the underlying transport, which is a host integration concern.
    pub fn cancel_queued(&mut self,id:u64)->bool{
        if self.requests.get(&id).is_none_or(|request|request.active){return false}
        self.requests.remove(&id);
        for allowance in self.allowances.values_mut(){allowance.waiting.retain(|waiting|*waiting!=id)}
        true
    }
    /// Returns the ids woken by giving this request's places back, oldest waiting first per allowance.
    pub fn finish(&mut self,id:u64)->Vec<u64>{
        let Some(request)=self.requests.get_mut(&id)else{return Vec::new()};
        let held=std::mem::take(&mut request.held);
        let mut woke=Vec::new();
        for key in held{
            let source=key.starts_with("source:");
            let mut waiting=None;
            if let Some(allowance)=self.allowances.get_mut(&key){
                allowance.in_flight=allowance.in_flight.saturating_sub(1);
                waiting=allowance.waiting.pop_front();
            }
            if let Some(next)=waiting{
                let source_key=key.clone();
                if let Some(allowance)=self.allowances.get_mut(&source_key){allowance.in_flight+=1;}
                if self.resume(next,&key){woke.push(next)}
            }
            let _=source;
        }
        woke
    }
}
