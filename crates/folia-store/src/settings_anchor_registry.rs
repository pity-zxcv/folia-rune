use serde_json::{Value,json};

pub const DOCUMENT_POSITION_FOLLOWING:i32=4;

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct SettingsAnchorEntry{pub token:usize,pub id:String,pub label:String,pub node:usize}

/// Dynamic section-anchor registry. DOM nodes are host-assigned numeric handles; `compare` is the host's
/// `compareDocumentPosition` adapter. Entry identity is the registration token, matching upstream object identity.
pub struct SettingsAnchorRegistry<F:Fn(usize,usize)->i32>{
    entries:Vec<SettingsAnchorEntry>,
    snapshot:Vec<SettingsAnchorEntry>,
    snapshot_version:u64,
    listeners:Vec<usize>,
    next_listener:usize,
    next_token:usize,
    compare:F,
}

impl<F:Fn(usize,usize)->i32> SettingsAnchorRegistry<F>{
    pub fn new(compare:F)->Self{Self{entries:Vec::new(),snapshot:Vec::new(),snapshot_version:0,listeners:Vec::new(),next_listener:0,next_token:0,compare}}
    fn same_sequence(a:&[SettingsAnchorEntry],b:&[SettingsAnchorEntry])->bool{a.len()==b.len()&&a.iter().zip(b).all(|(x,y)|x.id==y.id&&x.label==y.label)}
    fn rebuild(&mut self)->bool{
        let mut next=self.entries.clone();
        next.sort_by(|a,b|if (self.compare)(a.node,b.node)&DOCUMENT_POSITION_FOLLOWING!=0{std::cmp::Ordering::Less}else{std::cmp::Ordering::Greater});
        if Self::same_sequence(&self.snapshot,&next){return false}
        self.snapshot=next;self.snapshot_version+=1;true
    }
    /// Returns the registration token; dropping it unregisters exactly that registration.
    pub fn register(&mut self,id:&str,label:&str,node:usize)->usize{
        self.next_token+=1;let token=self.next_token;
        self.entries.push(SettingsAnchorEntry{token,id:id.into(),label:label.into(),node});
        self.rebuild();token
    }
    pub fn unregister(&mut self,token:usize)->bool{
        let before=self.entries.len();self.entries.retain(|entry|entry.token!=token);
        if self.entries.len()==before{return false}
        self.rebuild();true
    }
    pub fn subscribe(&mut self)->usize{self.next_listener+=1;self.listeners.push(self.next_listener);self.next_listener}
    pub fn unsubscribe(&mut self,listener:usize)->bool{let before=self.listeners.len();self.listeners.retain(|id|*id!=listener);self.listeners.len()!=before}
    /// Count of listeners that would fire for the current pending rebuild. Notification delivery itself is a host boundary.
    pub fn listener_count(&self)->usize{self.listeners.len()}
    pub fn snapshot(&self)->Vec<Value>{self.snapshot.iter().map(|entry|json!({"id":entry.id,"label":entry.label,"node":entry.node,"token":entry.token})).collect()}
    pub fn ids(&self)->Vec<String>{self.snapshot.iter().map(|entry|entry.id.clone()).collect()}
    pub fn snapshot_version(&self)->u64{self.snapshot_version}
    pub fn reset(&mut self){self.entries.clear();self.snapshot.clear();self.snapshot_version+=1}
}
