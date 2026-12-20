use folia_core::{get_playback_song_key,same_playback_key_sequence};
use serde_json::Value;
use serde_json::json;

struct SeenQueue{
    identity:u64,
    keys:Vec<String>,
    kind:String,
    version:String,
}

/// Queue-version model. Array identity is supplied by the host as `queue_identity`.
pub struct FoliumQueueVersions{
    session:String,
    minted:u64,
    seen:Option<SeenQueue>,
    pending_writer:Option<(String,String)>,
}
impl FoliumQueueVersions{
    pub fn new(session:impl Into<String>)->Self{Self{session:session.into(),minted:0,seen:None,pending_writer:None}}
    fn mint(&mut self)->String{self.minted+=1;format!("{}.{}",self.session,self.minted)}
    pub fn read(&mut self,queue:&[Value],queue_identity:u64,kind:&str)->String{
        if self.seen.as_ref().is_some_and(|seen|seen.identity==queue_identity&&seen.kind==kind){return self.seen.as_ref().unwrap().version.clone()}
        let keys=queue.iter().map(get_playback_song_key).collect::<Vec<_>>();
        if self.seen.as_ref().is_some_and(|seen|seen.kind==kind&&same_key_strings(&seen.keys,&keys)){
            let seen=self.seen.as_mut().unwrap();
            seen.identity=queue_identity;
            return seen.version.clone();
        }
        let version=self.mint();
        self.seen=Some(SeenQueue{identity:queue_identity,keys,kind:kind.into(),version:version.clone()});
        version
    }
    pub fn record_replace(&mut self,queue:&[Value],queue_identity:u64,kind:&str,mod_id:&str)->String{
        let version=self.mint();
        self.seen=Some(SeenQueue{identity:queue_identity,keys:queue.iter().map(get_playback_song_key).collect(),kind:kind.into(),version:version.clone()});
        self.pending_writer=Some((version.clone(),mod_id.into()));
        version
    }
    pub fn take_change(&mut self,queue:&[Value],queue_identity:u64,kind:&str)->Value{
        let version=self.read(queue,queue_identity,kind);
        let writer=self.pending_writer.as_ref().filter(|(pending,_)|pending==&version).map(|(_,mod_id)|mod_id.clone());
        self.pending_writer=None;
        json!({"version":version,"writer":writer})
    }
    pub fn drop_writer(&mut self){self.pending_writer=None}
    pub fn reset(&mut self){self.seen=None;self.pending_writer=None}
}
fn same_key_strings(first:&[String],second:&[String])->bool{first.len()==second.len()&&first.iter().zip(second).all(|(a,b)|a==b)}
pub fn same_playback_keys(first:&[Value],second:&[Value])->bool{same_playback_key_sequence(first,second)}
