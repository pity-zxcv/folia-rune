use serde_json::Value;
use std::collections::HashMap;

pub const MAX_CURSORS:usize=500;
pub const MAX_LEFTOVER:usize=1000;

#[derive(Clone,PartialEq,Debug)]
pub struct FoliumOmniList{pub method:String,pub provider_id:String,pub subject:String}

#[derive(Clone)]
struct CursorState{
    list:FoliumOmniList,
    provider_offset:f64,
    provider_has_more:bool,
    limit:usize,
    basis:Value,
    leftover:Vec<Value>,
    start:usize,
    total:Option<f64>,
}

pub struct FoliumOmniPaging{
    cursors:HashMap<String,CursorState>,
    order:Vec<String>,
    counter:u64,
}

impl Default for FoliumOmniPaging{fn default()->Self{Self::new()}}
impl FoliumOmniPaging{
    pub fn new()->Self{Self{cursors:HashMap::new(),order:Vec::new(),counter:0}}
    fn mint(&mut self,state:CursorState)->String{
        self.counter+=1;
        let cursor=format!("cursor-{}",to_base36(self.counter));
        self.cursors.insert(cursor.clone(),state);
        self.order.push(cursor.clone());
        if self.order.len()>MAX_CURSORS{
            let oldest=self.order.remove(0);
            self.cursors.remove(&oldest);
        }
        cursor
    }
    fn take(&mut self,cursor:&str)->Option<CursorState>{
        let state=self.cursors.get(cursor).cloned()?;
        self.order.retain(|entry|entry!=cursor);
        self.order.push(cursor.to_string());
        Some(state)
    }
    pub fn peek_list(&self,cursor:&str)->Option<&FoliumOmniList>{self.cursors.get(cursor).map(|state|&state.list)}
    /// Synchronous host-driven model of upstream async paging. Errors are `(kind,message)`.
    pub fn read_page(
        &mut self,
        list:&FoliumOmniList,
        basis:Value,
        cursor:Option<&str>,
        limit:usize,
        mut fetch:impl FnMut(usize,f64,&Value)->Value,
        keep:Option<&dyn Fn(&Value)->bool>,
    )->Result<Value,(String,String)>{
        let mut state=if cursor.is_none(){
            CursorState{list:list.clone(),provider_offset:0.0,provider_has_more:true,limit,basis,leftover:Vec::new(),start:0,total:None}
        }else{
            let cursor=cursor.unwrap();
            let Some(found)=self.take(cursor) else{return Err(("Error".into(),"stale-ref".into()))};
            if &found.list!=list{return Err(("TypeError".into(),"invalid-arguments: cursor is for another list".into()))}
            found
        };
        let limit=state.limit;
        let mut available=state.leftover.clone();
        let mut start=state.start;
        let mut provider_offset=state.provider_offset;
        let mut provider_has_more=state.provider_has_more;
        let mut total=state.total;
        if available.len().saturating_sub(start)<limit&&provider_has_more{
            let answer=fetch(limit,provider_offset,&state.basis);
            let answered=answer.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
            let items:Vec<Value>=if let Some(keep)=keep{answered.iter().filter(|item|keep(item)).cloned().collect()}else{answered.clone()};
            available=available.into_iter().skip(start).chain(items).collect();
            start=0;
            let next_offset=answer.get("nextOffset").and_then(Value::as_f64).filter(|value|value.is_finite()).unwrap_or(provider_offset+answered.len() as f64);
            provider_offset=next_offset;
            provider_has_more=answer.get("hasMore").and_then(Value::as_bool).unwrap_or(false);
            if let Some(answer_total)=answer.get("total").and_then(Value::as_f64).filter(|value|value.is_finite()&&*value>=0.0){total=Some(answer_total)}
            if provider_has_more&&available.len()>limit+MAX_LEFTOVER{
                let dropped=available.len()-(limit+MAX_LEFTOVER);
                available.truncate(limit+MAX_LEFTOVER);
                provider_offset=(next_offset-dropped as f64).max(0.0);
            }
        }
        let items=available.iter().skip(start).take(limit).cloned().collect::<Vec<_>>();
        let next=start+items.len();
        let next_cursor=(next<available.len()||provider_has_more).then(||{
            state.leftover=available.clone();state.start=next;state.provider_offset=provider_offset;state.provider_has_more=provider_has_more;state.total=total;
            self.mint(state)
        });
        Ok(serde_json::json!({"items":items,"nextCursor":next_cursor,"total":total}))
    }
}

fn to_base36(mut value:u64)->String{
    const DIGITS:&[u8]=b"0123456789abcdefghijklmnopqrstuvwxyz";
    if value==0{return "0".into()}
    let mut out=Vec::new();
    while value>0{out.push(DIGITS[(value%36) as usize]);value/=36}
    out.iter().rev().map(|byte|*byte as char).collect()
}
