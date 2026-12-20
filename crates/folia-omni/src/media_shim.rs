pub const MEDIA_SHIM_TIMEUPDATE_INTERVAL_MS:u64=250;
pub const HIFI_TIMEUPDATE_INTERVAL_MS:u64=MEDIA_SHIM_TIMEUPDATE_INTERVAL_MS;

pub struct MediaShimModel{
    source_prefix:String,
    track_key:Option<String>,
    duration_sec:f64,
    paused:bool,
    ended:bool,
    metadata_loaded:bool,
    ended_at_sec:Option<f64>,
    ticking:bool,
    events:Vec<&'static str>,
}
impl MediaShimModel{
    pub fn new(source_prefix:&str)->Self{Self{source_prefix:source_prefix.into(),track_key:None,duration_sec:f64::NAN,paused:true,ended:false,metadata_loaded:false,ended_at_sec:None,ticking:false,events:Vec::new()}}
    fn fire(&mut self,event:&'static str){self.events.push(event)}
    pub fn current_time(&self,clock:f64)->f64{
        if self.track_key.is_none(){return 0.0}
        if let Some(ended)=self.ended_at_sec{return ended}
        if !clock.is_finite()||clock<=0.0{return 0.0}
        if self.duration_sec.is_finite(){clock.min(self.duration_sec)}else{clock}
    }
    pub fn duration(&self)->f64{self.duration_sec}
    pub fn paused(&self)->bool{self.paused}
    pub fn ended(&self)->bool{self.ended}
    pub fn playback_rate(&self)->f64{1.0}
    pub fn ready_state(&self)->u8{u8::from(self.metadata_loaded)}
    pub fn current_src(&self)->String{self.track_key.as_ref().map(|key|format!("{}{key}",self.source_prefix)).unwrap_or_default()}
    pub fn ticking(&self)->bool{self.ticking}
    pub fn take_events(&mut self)->Vec<&'static str>{std::mem::take(&mut self.events)}
    pub fn begin_track(&mut self,track_key:&str){
        self.ticking=false;self.track_key=Some(track_key.into());self.duration_sec=f64::NAN;self.metadata_loaded=false;self.paused=true;self.ended=false;self.ended_at_sec=None;
    }
    pub fn set_duration(&mut self,duration_sec:f64){
        if self.track_key.is_none()||!duration_sec.is_finite()||duration_sec<=0.0{return}
        if self.metadata_loaded&&duration_sec==self.duration_sec{return}
        self.duration_sec=duration_sec;self.fire("durationchange");
        if !self.metadata_loaded{self.metadata_loaded=true;self.fire("loadedmetadata")}
    }
    pub fn mark_playing(&mut self){
        if self.track_key.is_none(){return}
        let was_paused=self.paused;self.paused=false;self.ended=false;self.ended_at_sec=None;
        if was_paused{self.fire("play")}
        self.fire("playing");self.ticking=true;
    }
    pub fn announce_start(&mut self){
        if self.track_key.is_none()||self.paused{return}
        self.fire("play");self.fire("playing");
    }
    pub fn mark_paused(&mut self){
        if self.paused{return}
        self.ticking=false;self.paused=true;self.fire("timeupdate");self.fire("pause");
    }
    pub fn mark_seeked(&mut self){
        if self.track_key.is_none(){return}
        self.ended=false;self.ended_at_sec=None;self.fire("timeupdate");self.fire("seeked");
        if !self.paused{self.fire("playing")}
    }
    pub fn mark_ended(&mut self,clock:f64){
        if self.track_key.is_none()||self.ended{return}
        self.ticking=false;self.ended_at_sec=Some(if self.duration_sec.is_finite(){self.duration_sec}else{self.current_time(clock)});
        self.fire("timeupdate");let was_paused=self.paused;self.paused=true;self.ended=true;
        if !was_paused{self.fire("pause")}
        self.fire("ended");
    }
    pub fn tick_timeupdate(&mut self){if self.ticking{self.fire("timeupdate")}}
    pub fn reset(&mut self){
        self.ticking=false;self.track_key=None;self.duration_sec=f64::NAN;self.metadata_loaded=false;self.paused=true;self.ended=false;self.ended_at_sec=None;
    }
}
