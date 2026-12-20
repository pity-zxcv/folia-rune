use serde_json::{Value,json};
use std::cell::RefCell;

pub enum RunOutcome{
    Answered(Vec<Value>),
    Failed(Value),
    Refused(Value),
}

/// `runThrough`: separates failure of the provider work from a runner that refuses or stops waiting.
pub fn run_through(
    mut run:impl FnMut(&mut dyn FnMut()->Result<Vec<Value>,Value>)->Result<Vec<Value>,Value>,
    mut work:impl FnMut()->Result<Vec<Value>,Value>,
)->RunOutcome{
    let own=RefCell::new(None::<Value>);
    let mut wrapped=||{
        match work(){
            Ok(value)=>Ok(value),
            Err(error)=>{*own.borrow_mut()=Some(error.clone());Err(error)}
        }
    };
    match run(&mut wrapped){
        Ok(value)=>RunOutcome::Answered(value),
        Err(error)=>match own.borrow().clone(){Some(error)=>RunOutcome::Failed(error),None=>RunOutcome::Refused(error)},
    }
}

fn song_detail_of(song:Option<&Value>)->Value{
    match song.filter(|song|!song.is_null()){
        Some(song)=>json!({"status":"found","song":song}),
        None=>json!({"status":"missing"}),
    }
}
fn fill_skipped(details:&mut Vec<Value>,count:usize,error:&Value){while details.len()<count{details.push(json!({"status":"skipped","error":error}))}}

/// Batch/single lookup ordering and failure isolation of `omni.getSongDetails`; async providers and runners are host-driven synchronously here.
pub fn get_song_details_with(
    ids:&[Value],
    mut bulk_per_request:Option<usize>,
    mut bulk:Option<impl FnMut(&[Value])->Result<Vec<Value>,Value>>,
    mut single:Option<impl FnMut(&Value)->Result<Value,Value>>,
    mut runner:impl FnMut(&mut dyn FnMut()->Result<Vec<Value>,Value>)->Result<Vec<Value>,Value>,
)->Vec<Value>{
    let mut details=Vec::new();
    if bulk.is_none()&&single.is_none(){return ids.iter().map(|_|json!({"status":"missing"})).collect()}
    if ids.is_empty(){return details}
    if let Some(bulk_lookup)=bulk.as_mut(){
        let size=match bulk_per_request{Some(size)if size>0=>size,_=>ids.len()};
        let mut start=0;
        while start<ids.len(){
            let group=&ids[start..(start+size).min(ids.len())];
            let outcome=run_through(&mut runner,||bulk_lookup(group));
            match outcome{
                RunOutcome::Refused(error)=>{fill_skipped(&mut details,ids.len(),&error);break}
                RunOutcome::Failed(error)=>{for _ in group{details.push(json!({"status":"failed","error":error}))}}
                RunOutcome::Answered(values)=>{for index in 0..group.len(){details.push(song_detail_of(values.get(index)))}}
            }
            start+=size;
        }
        return details;
    }
    if let Some(single_lookup)=single.as_mut(){
        for id in ids{
            let outcome=run_through(&mut runner,||single_lookup(id).map(|song|vec![song]));
            match outcome{
                RunOutcome::Refused(error)=>{fill_skipped(&mut details,ids.len(),&error);break}
                RunOutcome::Failed(error)=>details.push(json!({"status":"failed","error":error})),
                RunOutcome::Answered(values)=>details.push(song_detail_of(values.first())),
            }
        }
    }
    details
}
