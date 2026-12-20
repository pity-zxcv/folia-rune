use serde_json::{Value,json};

pub fn login_row_status(provider:&Value)->&'static str{
    if !provider.pointer("/availability/configured").and_then(Value::as_bool).unwrap_or(false){return "off"}
    if provider.get("requiresAccount").and_then(Value::as_bool)==Some(false){return "accountless"}
    if provider.get("status").and_then(Value::as_str)==Some("authenticated"){return "signed-in"}
    if provider.get("status").and_then(Value::as_str)==Some("unknown")||provider.get("hydration").and_then(Value::as_str)==Some("loading"){return "checking"}
    if provider.get("error").and_then(Value::as_str)==Some("auth-required"){"ran-out"}else{"signed-out"}
}
pub fn login_host_row_lead(status:&str)->Option<&'static str>{
    match status{"off"=>None,"signed-in"=>Some("account"),"accountless"=>Some("accountless"),_=>Some("sign-in")}
}
pub fn login_phase_under_way(phase:&str)->bool{matches!(phase,"resolving-methods"|"loading"|"waiting"|"scanned"|"confirmed"|"checking")}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct LoginHostAsyncToken{turn:u64}

/// The sign-in window's turn-based host state. Controller, account, window and promise operations are emitted as
/// host-observable events; an async answer is applied only while its captured turn is current.
pub struct LoginHostModel{
    pub chosen_provider:Option<String>,
    pub chosen_lead:Option<&'static str>,
    pub done:bool,
    turn:u64,
    open:bool,
    confirmed_seen:bool,
    pub events:Vec<String>,
}

impl LoginHostModel{
    pub fn new()->Self{Self{chosen_provider:None,chosen_lead:None,done:false,turn:0,open:false,confirmed_seen:false,events:Vec::new()}}
    pub fn state_json(&self)->Value{json!({"chosen":self.chosen_provider.as_ref().map(|provider|json!({"providerId":provider,"lead":self.chosen_lead})).unwrap_or(Value::Null),"done":self.done})}
    fn set_chosen(&mut self,provider:Option<String>,lead:Option<&'static str>,done:bool){self.chosen_provider=provider;self.chosen_lead=lead;self.done=done}
    fn close_login(&mut self){self.events.push("stop".into())}

    fn row<'a>(rows:&'a [Value],provider:&str)->Option<&'a Value>{rows.iter().find(|row|row.get("providerId").and_then(Value::as_str)==Some(provider))}

    pub fn choose(&mut self,provider:&str,rows:&[Value],login_phase:Option<&str>,has_login_form:bool){
        let lead=Self::row(rows,provider).map(|row|login_host_row_lead(login_row_status(row))).flatten();
        if !self.open||lead.is_none()||self.done{return}
        let lead=lead.unwrap();
        if self.chosen_provider.as_deref()==Some(provider)&&self.chosen_lead==Some(lead){
            if lead!="sign-in"{return}
            if login_phase.is_some_and(login_phase_under_way){return}
        }
        self.turn+=1;self.confirmed_seen=false;self.set_chosen(Some(provider.into()),Some(lead),false);
        if lead=="sign-in"{
            if has_login_form{self.close_login()}else{self.events.push(format!("start {provider}"))}
        }else{self.close_login()}
    }

    pub fn opened(&mut self,provider:Option<&str>,rows:&[Value],intent:Option<&str>,login_phase:Option<&str>,has_login_form:bool){
        self.turn+=1;self.open=true;self.confirmed_seen=false;self.close_login();self.set_chosen(None,None,false);
        if let Some(provider)=provider{self.choose(provider,rows,login_phase,has_login_form)}
        if let(Some(provider),Some("setup"))=(provider,intent){
            if self.chosen_provider.as_deref()==Some(provider)&&self.chosen_lead==Some("account"){self.events.push(format!("setup {provider}"))}
        }
    }

    pub fn closed(&mut self){
        if !self.open{return}
        self.open=false;self.turn+=1;self.close_login();
    }

    fn for_chosen(&mut self,what:&str)->Option<LoginHostAsyncToken>{
        let provider=self.chosen_provider.clone()?;
        self.events.push(format!("{what} {provider}"));
        Some(LoginHostAsyncToken{turn:self.turn})
    }
    pub fn switch_to_chosen(&mut self)->Option<LoginHostAsyncToken>{self.for_chosen("switch")}
    pub fn sign_out_chosen(&mut self)->Option<LoginHostAsyncToken>{self.for_chosen("signout")}
    /// Applying a yes answer requests window close exactly as upstream's `then(closeWindow)`; stale turns do nothing.
    pub fn answer_async(&mut self,token:LoginHostAsyncToken,yes:bool)->bool{
        if yes&&token.turn==self.turn{self.events.push("close".into());true}else{false}
    }

    pub fn open_setup_chosen(&mut self){
        if self.open&&self.chosen_lead==Some("account")&&!self.done{if let Some(provider)=self.chosen_provider.clone(){self.events.push(format!("setup {provider}"))}}
    }

    pub fn submit_form_started(&mut self,provider:&str)->LoginHostAsyncToken{
        if self.open&&self.chosen_provider.as_deref()==Some(provider)&&self.chosen_lead==Some("sign-in"){self.confirmed_seen=true}
        self.events.push(format!("submit {provider}"));LoginHostAsyncToken{turn:self.turn}
    }
    pub fn submit_form_failed(&mut self,token:LoginHostAsyncToken){if token.turn==self.turn{self.confirmed_seen=false}}

    pub fn login_changed(&mut self,login_provider:Option<&str>,login_phase:Option<&str>){
        if self.open&&self.chosen_provider.as_deref().is_some()&&login_provider==self.chosen_provider.as_deref()&&login_phase==Some("confirmed"){self.confirmed_seen=true}
    }

    pub fn rows_changed(&mut self,rows:&[Value],login_phase:Option<&str>){
        if !self.open||self.chosen_lead!=Some("sign-in")||self.done||self.confirmed_seen{return}
        let Some(provider)=self.chosen_provider.clone()else{return};
        let Some(row)=Self::row(rows,&provider)else{return};
        if login_row_status(row)!="signed-in"||login_phase==Some("confirmed"){return}
        self.turn+=1;self.close_login();self.set_chosen(Some(provider),Some("account"),false);
    }

    pub fn completed(&mut self,provider:&str,outcome:&str,plays_done:bool){
        if !self.open||self.done||self.chosen_lead!=Some("sign-in")||self.chosen_provider.as_deref()!=Some(provider){return}
        if outcome=="refresh-failed"{return}
        if plays_done{self.done=true}else{self.events.push("close".into())}
    }
    pub fn done_ended(&mut self){if self.done{self.done=false}}
    pub fn motion_changed(&mut self,plays_done:bool){
        if !self.done||plays_done{return}
        self.done=false;self.events.push("close".into());
    }
}

impl Default for LoginHostModel{fn default()->Self{Self::new()}}
