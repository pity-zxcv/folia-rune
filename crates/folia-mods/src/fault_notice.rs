pub const FOLIUM_FAULT_NOTICE_DURATION_MS:u64=12_000;
pub const FOLIUM_FAULT_NOTICE_MAX_SHOWS:u32=3;

#[derive(Debug,Clone,PartialEq,Eq)]
pub struct FoliumFaultPending{pub mod_id:String,pub piece:Option<String>,pub shows:u32}
#[derive(Debug,Clone,PartialEq,Eq)]
pub enum FoliumFaultNoticeAction{Show{token:u64,mod_id:String,piece:Option<String>,toast_type:&'static str}}

struct Shown{notice:FoliumFaultPending,token:u64,at:u64,answered:bool}

/// The waiting/reinstatement queue behind faultNotice.ts. Token 0 means no host toast is current;
/// all other tokens are host toast object identities.
pub struct FoliumFaultNoticeModel{
    waiting:Vec<FoliumFaultPending>,
    shown:Option<Shown>,
    next_token:u64,
}

impl Default for FoliumFaultNoticeModel{fn default()->Self{Self::new()}}
impl FoliumFaultNoticeModel{
    pub fn new()->Self{Self{waiting:Vec::new(),shown:None,next_token:1}}
    pub fn enqueue(&mut self,mod_id:&str,piece:Option<&str>)->Vec<FoliumFaultNoticeAction>{
        self.waiting.push(FoliumFaultPending{mod_id:mod_id.to_owned(),piece:piece.map(str::to_owned),shows:0});
        Vec::new()
    }
    pub fn answer_shown(&mut self,token:u64){if self.shown.as_ref().is_some_and(|shown|shown.token==token){if let Some(shown)=self.shown.as_mut(){shown.answered=true}}}
    pub fn shown_mod(&self)->Option<&str>{self.shown.as_ref().map(|shown|shown.notice.mod_id.as_str())}
    pub fn waiting_len(&self)->usize{self.waiting.len()}

    /// Run the store-change pump. `current_token` is the host's current toast object identity, or 0.
    pub fn pump(&mut self,current_token:u64,now_ms:u64)->Vec<FoliumFaultNoticeAction>{
        if let Some(shown)=self.shown.take(){
            if current_token==shown.token{self.shown=Some(shown);return Vec::new()}
            let seen=shown.answered||now_ms.saturating_sub(shown.at)>=FOLIUM_FAULT_NOTICE_DURATION_MS;
            if !seen&&shown.notice.shows<FOLIUM_FAULT_NOTICE_MAX_SHOWS{self.waiting.insert(0,shown.notice)}
        }
        if current_token!=0{return Vec::new()}
        let Some(mut next)=(if self.waiting.is_empty(){None}else{Some(self.waiting.remove(0))})else{return Vec::new()};
        next.shows+=1;
        let token=self.next_token;self.next_token+=1;
        let piece=next.piece.clone();
        self.shown=Some(Shown{notice:next.clone(),token,at:now_ms,answered:false});
        vec![FoliumFaultNoticeAction::Show{token,mod_id:next.mod_id,piece:piece.clone(),toast_type:if piece.as_deref()==Some("slow-start"){"info"}else{"error"}}]
    }
}
