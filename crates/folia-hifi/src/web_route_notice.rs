use crate::{PlaybackKind,playback_kind_of_track};
use folia_core::Track;
use serde_json::{Value,json};

#[derive(Default)]
pub struct HifiWebRouteNotice{shown:bool}

impl HifiWebRouteNotice{
    pub fn reset(&mut self){self.shown=false}
    pub fn maybe_show(
        &mut self,
        song:Option<&Track>,
        player_state:&str,
        enabled:bool,
        supported:bool,
        runtime_available:bool,
        exclusive_setting:bool,
        electron_platform:Option<&str>,
        translate:impl Fn(&str)->String,
    )->Option<Value>{
        if self.shown{return None}
        let Some(song)=song else{return None};
        if player_state!="PLAYING"||playback_kind_of_track(song)!=PlaybackKind::Online{return None}
        if !enabled||!supported||!runtime_available{return None}
        self.shown=true;
        let exclusive=exclusive_setting&&electron_platform.is_some_and(|platform|platform!="linux");
        Some(json!({"type":"info","text":translate("hifi.notice.onlineNotHifi"),"note":translate(if exclusive{"hifi.notice.onlineNotHifiExclusiveNote"}else{"hifi.notice.onlineNotHifiNote"})}))
    }
}
