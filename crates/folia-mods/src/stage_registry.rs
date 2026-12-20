use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub fn folium_stage_layout_allowed(context:&str,experimental:&Value,is_preview:bool,is_main_app_surface:bool)->bool {
    context=="main"&&experimental.as_array().is_some_and(|items|items.iter().any(|item|item.as_str()==Some("player.layout")))&&!is_preview&&is_main_app_surface
}

/// Lifetime/listener state of one stage mount. Base/layout subscription effects are returned as booleans for the host to perform.
pub struct FoliumStageScope {
    active:bool,
    listeners:HashMap<u64,Rc<RefCell<dyn FnMut()>>>,
    order:Vec<u64>,
    next_token:u64,
    base_attached:bool,
    layout_attached:bool,
    layout_allowed:bool,
}

impl FoliumStageScope {
    pub fn new(layout_allowed:bool)->Self { Self{active:true,listeners:HashMap::new(),order:Vec::new(),next_token:0,base_attached:false,layout_attached:false,layout_allowed} }
    pub fn active(&self)->bool{self.active}
    pub fn listener_count(&self)->usize{self.listeners.len()}
    pub fn get_layout(&self,current:impl Fn()->bool,layout:impl Fn()->Value)->Option<Value> {
        (self.current(&current)&&self.layout_allowed).then(||layout())
    }
    fn current(&self,is_current:&impl Fn()->bool)->bool{self.active&&is_current()}
    /// Returns (token, attach_base, attach_layout). A dead/stale registration yields token 0 and no attachment.
    pub fn on_change(&mut self,is_current:impl Fn()->bool,listener:impl FnMut()+'static)->(u64,bool,bool) {
        if !self.current(&is_current){return (0,false,false)}
        self.next_token+=1;
        let token=self.next_token;
        self.listeners.insert(token,Rc::new(RefCell::new(listener)));
        self.order.push(token);
        let first=self.listeners.len()==1;
        if first{self.base_attached=true;if self.layout_allowed{self.layout_attached=true}}
        (token,first,first&&self.layout_allowed)
    }
    /// Returns whether base/layout subscriptions should detach.
    pub fn remove_listener(&mut self,token:u64)->bool {
        self.listeners.remove(&token);
        self.order.retain(|entry|*entry!=token);
        if self.listeners.is_empty(){self.detach()}
        else{false}
    }
    fn detach(&mut self)->bool {
        let had=self.base_attached||self.layout_attached;
        self.base_attached=false;self.layout_attached=false;
        had
    }
    pub fn dispose(&mut self)->bool {
        self.active=false;
        self.listeners.clear();
        self.order.clear();
        self.detach()
    }
    /// Fan out in insertion order. If the mount becomes stale, it disposes and no further listeners run.
    pub fn notify(&mut self,is_current:impl Fn()->bool)->bool {
        if !self.current(&is_current){self.dispose();return false}
        let tokens=self.order.clone();
        for token in tokens {
            if !self.current(&is_current){self.dispose();return false}
            if !self.listeners.contains_key(&token){continue}
            if let Some(listener)=self.listeners.get(&token).cloned(){
                (listener.borrow_mut())();
            }
        }
        true
    }
}
