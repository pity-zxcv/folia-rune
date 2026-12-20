use serde_json::{Value,json};

#[derive(Clone,Debug,Default)]
pub struct HifiRouteGuard{unclaimed_track_key:Option<String>}

#[derive(Clone,Debug,Default,PartialEq,Eq)]
pub struct HifiRouteGuardEffects{
    pub invalidate_attempt:bool,
    pub clear_track:bool,
    pub clear_responder:bool,
    pub stop_engine:bool,
    pub set_route_web:bool,
}

impl HifiRouteGuardEffects{
    fn release()->Self{Self{invalidate_attempt:true,clear_track:true,clear_responder:true,stop_engine:true,set_route_web:false}}
    pub fn as_json(&self)->Value{json!({"invalidateAttempt":self.invalidate_attempt,"clearTrack":self.clear_track,"clearResponder":self.clear_responder,"stopEngine":self.stop_engine,"setRouteWeb":self.set_route_web})}
}

impl HifiRouteGuard{
    /// leaveHifiRoute: false only when neither the HiFi route nor a current track remains.
    pub fn leave_hifi_route(&mut self,is_hifi_route:bool,current_track:bool)->(bool,HifiRouteGuardEffects){
        if !is_hifi_route&&!current_track{return (false,HifiRouteGuardEffects::default())}
        let mut effects=HifiRouteGuardEffects::release();effects.set_route_web=true;
        (true,effects)
    }

    /// noteUnclaimedHifiTrack. Returns the immediate web-source release effects when one happens.
    pub fn note_unclaimed_hifi_track(
        &mut self,
        process_running:bool,
        track_key:Option<&str>,
        current_track_key:Option<&str>,
        playback_route:&str,
        audio_src:Option<&str>,
        engine_track_key:Option<&str>,
    )->Option<HifiRouteGuardEffects>{
        if !process_running||track_key.is_none()||(track_key.is_some()&&track_key==current_track_key){return None}
        self.unclaimed_track_key=track_key.map(str::to_owned);
        if playback_route=="web"&&audio_src.is_some(){return self.release_unclaimed_hifi_track(current_track_key.is_some(),engine_track_key).1}
        None
    }

    pub fn release_unclaimed_hifi_track(&mut self,has_current_track:bool,engine_track_key:Option<&str>)->(bool,Option<HifiRouteGuardEffects>) {
        let Some(track_key)=self.unclaimed_track_key.take() else{return (false,None)};
        if has_current_track{return (false,None)}
        if engine_track_key!=Some(track_key.as_str()){return (false,None)}
        (true,Some(HifiRouteGuardEffects{stop_engine:true,..HifiRouteGuardEffects::default()}))
    }

    pub fn forget_unclaimed_unless(&mut self,track_key:Option<&str>){
        if self.unclaimed_track_key.as_deref().is_some()&&track_key!=self.unclaimed_track_key.as_deref(){self.unclaimed_track_key=None}
    }
    pub fn claim_hifi_track(&mut self,track_key:&str){
        if self.unclaimed_track_key.as_deref()==Some(track_key){self.unclaimed_track_key=None}
    }
    pub fn unclaimed_track_key(&self)->Option<&str>{self.unclaimed_track_key.as_deref()}

    /// The pure decision of the playback-store subscription for one state transition.
    pub fn playback_transition(
        &mut self,
        own_write:bool,
        previous_route:&str,
        previous_audio_src:Option<&str>,
        route:&str,
        audio_src:Option<&str>,
        active_playback_context:&str,
        has_current_track:bool,
        engine_track_key:Option<&str>,
    )->(bool,HifiRouteGuardEffects){
        if own_write{return (false,HifiRouteGuardEffects::default())}
        if route=="hifi"{
            if audio_src.is_some()||active_playback_context=="stage"{
                let (returned,effects)=self.leave_hifi_route(true,has_current_track);return (returned,effects)
            }
            return (false,HifiRouteGuardEffects::default())
        }
        if previous_route=="hifi"{
            let mut effects=HifiRouteGuardEffects::release();
            return (true,{effects.set_route_web=false;effects})
        }
        if audio_src.is_some()&&audio_src!=previous_audio_src{
            let (returned,effects)=self.release_unclaimed_hifi_track(has_current_track,engine_track_key);
            return (returned,effects.unwrap_or_default())
        }
        (false,HifiRouteGuardEffects::default())
    }
}
