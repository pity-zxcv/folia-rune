use serde_json::{Value,json};
use std::sync::{Arc,Mutex};

#[derive(Default)]pub struct RemoteTransitionFeedState{latest:Value}
impl RemoteTransitionFeedState{
    pub fn new()->Self{Self{latest:Value::Null}}
    /// A cue announcement exactly as the remote feed stores it; previews are ignored wholesale.
    pub fn announce(&mut self,cue:Option<&Value>,can_publish:bool,now_ms:f64){
        if cue.and_then(|cue|cue.get("preview")).is_some_and(|preview|!preview.is_null()){return}
        self.latest=match cue{
            None=>Value::Null,
            Some(cue)if !can_publish=>Value::Null,
            Some(cue)=>json!({"startedAtMs":now_ms,"durationSec":cue.get("seconds").cloned().unwrap_or(Value::Null),"crossover":cue.get("crossover").cloned().unwrap_or(Value::Null)}),
        }
    }
    pub fn read(&self,can_publish:bool)->Value{if can_publish{self.latest.clone()}else{Value::Null}}
}

/// Callback shape handed to the transition-cue subscription host. Cues are owned at this boundary;
/// the snapshot semantics remain the upstream feed's nullable latest value.
pub type RemoteTransitionCueCallback=Box<dyn FnMut(Option<Value>)+Send+'static>;

/// Host-connected counterpart of upstream `createRemoteTrackTransitionFeed`.
///
/// The host supplies only its native seams: whether publication is currently meaningful, a clock,
/// and a subscription installer whose return value unsubscribes. Preview cues short-circuit before
/// either host callback, null cues clear without consulting them, and the clock is read only for a
/// publishable non-preview cue, matching the upstream short-circuit order exactly.
pub struct RemoteTransitionFeed{
    state:Arc<Mutex<RemoteTransitionFeedState>>,
    can_publish:Arc<dyn Fn()->bool+Send+Sync+'static>,
    unsubscribe:Option<Box<dyn FnOnce()+Send+'static>>,
}

impl RemoteTransitionFeed{
    pub fn connect<C,N,S,U>(can_publish:C,now:N,subscribe:S)->Self
    where
        C:Fn()->bool+Send+Sync+'static,
        N:Fn()->f64+Send+Sync+'static,
        S:FnOnce(RemoteTransitionCueCallback)->U,
        U:FnOnce()+Send+'static,
    {
        let state=Arc::new(Mutex::new(RemoteTransitionFeedState::new()));
        let can_publish=Arc::new(can_publish);
        let now=Arc::new(now);
        let listener_state=Arc::clone(&state);
        let listener_can_publish=Arc::clone(&can_publish);
        let listener_now=Arc::clone(&now);
        let callback:RemoteTransitionCueCallback=Box::new(move|cue|{
            let Some(cue)=cue else{
                listener_state.lock().expect("remote transition feed poisoned").announce(None,false,0.0);
                return;
            };
            if cue.get("preview").is_some_and(|preview|!preview.is_null()){return}
            let can_publish=listener_can_publish();
            let now_ms=if can_publish{listener_now()}else{0.0};
            listener_state.lock().expect("remote transition feed poisoned").announce(Some(&cue),can_publish,now_ms);
        });
        let unsubscribe=subscribe(callback);
        Self{state,can_publish,unsubscribe:Some(Box::new(unsubscribe))}
    }

    /// Current publishable hand-off, or null. `can_publish` is consulted on every read exactly as
    /// upstream does, so a cue can disappear when the blend stops being audible.
    pub fn read(&self)->Value{
        self.state.lock().expect("remote transition feed poisoned").read((self.can_publish)())
    }

    /// Unsubscribe from the host cue source. Disposal is idempotent from the caller's perspective;
    /// the host uninstaller itself is invoked at most once.
    pub fn dispose(&mut self){
        if let Some(unsubscribe)=self.unsubscribe.take(){unsubscribe()}
    }
}

impl Drop for RemoteTransitionFeed{
    fn drop(&mut self){self.dispose()}
}
