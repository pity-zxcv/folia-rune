use crate::login_host::login_row_status;
use serde_json::{Value,json};

#[derive(Clone,Debug,PartialEq)]
pub struct LoginWindowModel{
    pub is_open:bool,
    pub provider_id:Option<String>,
    pub request_id:u64,
    pub origin:Value,
    pub landing:Option<String>,
    pub intent:Option<String>,
    hosts:usize,
}
impl Default for LoginWindowModel{fn default()->Self{Self::new()}}
impl LoginWindowModel{
    pub fn new()->Self{Self{is_open:false,provider_id:None,request_id:0,origin:Value::Null,landing:None,intent:None,hosts:0}}
    /// `pressed` is the host-measured DOM rect `(left, top, width, height)`.
    pub fn open(&mut self,provider:Option<&str>,pressed:Option<(f64,f64,f64,f64)>,intent:Option<&str>){
        self.origin=pressed.filter(|(_,_,width,_)|*width>0.0).map(|(left,top,width,height)|json!({"x":left+width/2.0,"y":top+height/2.0,"size":width.min(height),"providerId":provider})).unwrap_or(Value::Null);
        self.is_open=true;self.provider_id=provider.map(str::to_owned);self.intent=intent.map(str::to_owned);self.request_id+=1;
    }
    pub fn close(&mut self){self.is_open=false}
    pub fn host_mounted(&mut self){self.hosts+=1}
    /// Returns whether upstream queues the host-count microtask. Scheduling itself is a host boundary.
    pub fn host_unmounted(&mut self)->bool{
        self.hosts=self.hosts.saturating_sub(1);self.hosts==0
    }
    /// The queued microtask closes only if no host remounted meanwhile (StrictMode's immediate remount cancels it).
    pub fn host_unmount_microtask(&mut self)->bool{
        if self.hosts==0{self.close();true}else{false}
    }
    pub fn set_landing(&mut self,landing:Option<&str>)->bool{
        let next=landing.map(str::to_owned);if self.landing==next{return false}
        self.landing=next;true
    }
    pub fn to_json(&self)->Value{json!({"isOpen":self.is_open,"providerId":self.provider_id,"requestId":self.request_id,"origin":self.origin,"landing":self.landing,"intent":self.intent})}
}

/// Horizontal wheel takeover for the platform row. Returns `(prevented, next_scroll_left)`.
pub fn login_platform_row_wheel(delta_y:f64,delta_x:f64,scroll_left:f64,client_width:f64,scroll_width:f64)->(bool,f64){
    let room=scroll_width-client_width;
    if delta_x!=0.0||delta_y==0.0||room<=0.0{return (false,scroll_left)}
    if if delta_y<0.0{scroll_left<=0.0}else{scroll_left>=room-1.0}{return (false,scroll_left)}
    (true,scroll_left+delta_y)
}

pub fn login_platform_row_choosable(row:&Value)->bool{login_row_status(row)!="off"}

/// Keyboard movement in the platform list. `shown` is the already search-filtered row list; `in_field` is the host's
/// `event.target instanceof HTMLInputElement` fact. Returns `(prevented, pointed_after, chosen_provider)`.
pub fn login_platform_row_key(key:&str,in_field:bool,shown:&[Value],lit_provider:Option<&str>,chosen_provider:Option<&str>,mut pointed:Option<String>)->(bool,Option<String>,Option<String>){
    let choosable=shown.iter().filter(|row|login_platform_row_choosable(row)).collect::<Vec<_>>();
    let lit_id=lit_provider.map(str::to_owned).or_else(||chosen_provider.map(str::to_owned)).filter(|id|shown.iter().any(|row|row.get("providerId").and_then(Value::as_str)==Some(id)));
    let at=lit_id.as_deref().and_then(|lit|choosable.iter().position(|row|row.get("providerId").and_then(Value::as_str)==Some(lit))).map(|index|index as isize).unwrap_or(-1);
    let to=if key=="ArrowDown"||(!in_field&&key=="ArrowRight"){Some(at+1)}
        else if key=="ArrowUp"||(!in_field&&key=="ArrowLeft"){Some(at-1)}
        else if in_field{None}
        else if key=="Home"{Some(0)}
        else if key=="End"{Some(choosable.len() as isize-1)}
        else{None};
    if let Some(to)=to{
        if choosable.is_empty(){return (true,pointed,None)}
        let index=to.max(0).min(choosable.len() as isize-1) as usize;
        pointed=choosable[index].get("providerId").and_then(Value::as_str).map(str::to_owned);
        return (true,pointed,None)
    }
    if key=="Enter"||(!in_field&&key==" "){
        let target=lit_id.as_deref().and_then(|lit|choosable.iter().find(|row|row.get("providerId").and_then(Value::as_str)==Some(lit))).or_else(||choosable.first());
        let chosen=target.and_then(|row|row.get("providerId").and_then(Value::as_str)).map(str::to_owned);
        return (true,pointed,chosen)
    }
    (false,pointed,None)
}
