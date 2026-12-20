use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};

pub const FLUSH_INTERVAL_MS:u64=1000;
pub const LOG_INTERVAL_MS:u64=1000;
pub const MAX_PLACES_PER_MOD:usize=50;
pub const OTHER_PLACES:&str="other places";
pub const MAX_MESSAGE_LENGTH:usize=500;
pub const MUTED_STORAGE_KEY:&str="folia_folium_fault_notice_muted_v1";

pub fn describe_error(error:&Value)->String{
    let text=if let Some(message)=error.get("message").and_then(Value::as_str).filter(|message|!message.is_empty()){
        message.to_string()
    }else if let Some(name)=error.get("name").and_then(Value::as_str).filter(|_|error.get("message").is_some()){
        name.to_string()
    }else if let Some(text)=error.as_str(){
        text.to_string()
    }else{
        serde_json::to_string(error).unwrap_or_else(|_|"an error that cannot be printed".into())
    };
    text.chars().take(MAX_MESSAGE_LENGTH).collect()
}

#[derive(Clone,Debug)]
struct LiveIssue{where_name:String,count:u64,first_at:u64,last_at:u64,message:String,piece:Option<String>,logged_at:i64}

impl LiveIssue{
    fn issue(&self)->Value{
        let mut out=json!({"where":self.where_name,"message":self.message,"count":self.count,"firstAt":self.first_at,"lastAt":self.last_at});
        if let Some(piece)=&self.piece{out["piece"]=json!(piece)}
        out
    }
}

#[derive(Default)]
struct ModRecord{places:Vec<LiveIssue>,written_at:Option<u64>,timer_pending:bool}

#[derive(Clone,Debug,Eq,PartialEq)]
pub enum WriteEffect{Written,AlreadyScheduled,ScheduleIn(u64)}

#[derive(Clone,Debug,Eq,PartialEq)]
pub struct RecordOutcome{pub log_line:Option<String>,pub write:WriteEffect}

#[derive(Default)]
pub struct FoliumStatus{
    records:BTreeMap<String,ModRecord>,
    store_issues:BTreeMap<String,Vec<Value>>,
    muted:BTreeSet<String>,
    announced:BTreeSet<String>,
    announced_slow:BTreeSet<String>,
}

impl FoliumStatus{
    pub fn new(muted:impl IntoIterator<Item=String>)->Self{Self{muted:muted.into_iter().collect(),..Self::default()}}
    pub fn issues(&self,mod_id:&str)->Vec<Value>{self.records.get(mod_id).map(|record|record.places.iter().map(LiveIssue::issue).collect()).unwrap_or_default()}
    pub fn store_issues(&self,mod_id:&str)->Vec<Value>{self.store_issues.get(mod_id).cloned().unwrap_or_default()}
    pub fn is_muted(&self,mod_id:&str)->bool{self.muted.contains(mod_id)}
    pub fn muted_notices(&self)->Vec<String>{self.muted.iter().cloned().collect()}

    fn write(&mut self,mod_id:&str,now:u64){
        if let Some(record)=self.records.get_mut(mod_id){
            record.written_at=Some(now);
            self.store_issues.insert(mod_id.into(),record.places.iter().map(LiveIssue::issue).collect());
        }
    }

    /// Count one failure. Timer execution itself is host-controlled; `ScheduleIn` is the exact delay upstream requests.
    pub fn record(&mut self,mod_id:&str,where_name:&str,error:&Value,piece:Option<&str>,now:u64)->RecordOutcome{
        let message=describe_error(error);
        let record=self.records.entry(mod_id.into()).or_default();
        let index=record.places.iter().position(|issue|issue.where_name==where_name).or_else(||{
            let place=if record.places.len()<MAX_PLACES_PER_MOD{where_name}else{OTHER_PLACES};
            record.places.iter().position(|issue|issue.where_name==place)
        });
        let index=match index{
            Some(index)=>index,
            None=>{
                let place=if record.places.len()<MAX_PLACES_PER_MOD{where_name}else{OTHER_PLACES};
                record.places.push(LiveIssue{where_name:place.into(),count:0,first_at:now,last_at:now,message:message.clone(),piece:piece.map(str::to_string),logged_at:i64::MIN});
                record.places.len()-1
            }
        };
        let issue=&mut record.places[index];
        issue.count+=1;
        issue.last_at=now;
        issue.message=message;
        if piece.is_some(){issue.piece=piece.map(str::to_string)}
        let mut log_line=None;
        if (now as i64).saturating_sub(issue.logged_at)>=LOG_INTERVAL_MS as i64{
            issue.logged_at=now as i64;
            log_line=Some(format!("[Folium:{mod_id}] {}: {}{}",issue.where_name,issue.message,if issue.count>1{format!(" ({} times)",issue.count)}else{String::new()}));
        }
        let write=if record.timer_pending{WriteEffect::AlreadyScheduled}else{
            match record.written_at{
                Some(written)if written+FLUSH_INTERVAL_MS>now=>{record.timer_pending=true;WriteEffect::ScheduleIn(written+FLUSH_INTERVAL_MS-now)}
                _=>{let places=record.places.iter().map(LiveIssue::issue).collect::<Vec<_>>();record.written_at=Some(now);self.store_issues.insert(mod_id.into(),places);WriteEffect::Written}
            }
        };
        RecordOutcome{log_line,write}
    }

    /// The timeout fired. Upstream writes only if the record was not cleared meanwhile; host callers must not call after clear.
    pub fn flush(&mut self,mod_id:&str,now:u64){
        if let Some(record)=self.records.get_mut(mod_id){record.timer_pending=false;}
        self.write(mod_id,now);
    }

    pub fn clear(&mut self,mod_id:&str){self.records.remove(mod_id);self.store_issues.remove(mod_id);}

    /// Returns the notice to show, if this fault is the first unmuted one for the mod in this run.
    pub fn report_fault(&mut self,mod_id:&str,where_name:&str,error:&Value,piece:Option<&str>,now:u64,notifier_present:bool)->(RecordOutcome,Option<(String,Option<String>)>){
        let outcome=self.record(mod_id,where_name,error,piece,now);
        let notice=if notifier_present&&!self.announced.contains(mod_id)&&!self.muted.contains(mod_id){
            self.announced.insert(mod_id.into());
            Some((mod_id.into(),piece.map(str::to_string)))
        }else{None};
        (outcome,notice)
    }

    pub fn announce_slow_start(&mut self,mod_id:&str,notifier_present:bool)->Option<(String,&'static str)>{
        if notifier_present&&!self.announced_slow.contains(mod_id)&&!self.muted.contains(mod_id){
            self.announced_slow.insert(mod_id.into());
            Some((mod_id.into(),"slow-start"))
        }else{None}
    }

    /// Returns the storage representation when the mute state changed; unmuting also rearms both once-only notices.
    pub fn set_muted(&mut self,mod_id:&str,mute:bool)->Option<Vec<String>>{
        if mute==self.muted.contains(mod_id){return None}
        if mute{self.muted.insert(mod_id.into());}else{
            self.muted.remove(mod_id);
            self.announced.remove(mod_id);
            self.announced_slow.remove(mod_id);
        }
        Some(self.muted_notices())
    }
}
