//! Animation-intensity write/origin decisions from `runtime/visualizer/hostAnimationIntensity.rs`'s TS original.

use serde_json::Value;

/// The write's pending mod marker plus the rendered-level reporter. Object identity is irrelevant:
/// upstream attributes the write only when its written value is the level the App eventually renders.
pub struct FoliumAnimationIntensityModel{
    pending_mod_write:Option<(String,String)>,
    reported:Option<String>,
}

impl FoliumAnimationIntensityModel{
    pub fn new(initial_intensity:&str)->Self{Self{pending_mod_write:None,reported:Some(initial_intensity.to_owned())}}

    /// `writeFoliumAnimationIntensity`. The host's App-mounted setter must synchronously update the
    /// stored value before returning, exactly as the theme controller does upstream.
    pub fn write(
        &mut self,
        app_mounted:bool,
        mod_id:&str,
        value:&str,
        before:&str,
        apply:impl FnOnce(&str)->String,
    )->Result<bool,&'static str>{
        if !app_mounted{return Err("visualizer-unavailable-in-main-context")}
        let after=apply(value);
        let changed=after!=before;
        if changed{self.pending_mod_write=Some((mod_id.to_owned(),value.to_owned()));}
        Ok(changed)
    }

    /// The effect that follows the rendered theme. First render only seeds the reported value;
    /// a repeated render of the same level emits nothing.
    pub fn rendered_intensity(&mut self,intensity:&str)->Option<Value>{
        if self.reported.as_deref()==Some(intensity){return None}
        self.reported=Some(intensity.to_owned());
        let write=self.pending_mod_write.take();
        let mod_hit=write.as_ref().filter(|(_,value)|value==intensity);
        let origin=match mod_hit{
            Some((mod_id,_))=>serde_json::json!({"kind":"mod","modId":mod_id}),
            None=>serde_json::json!({"kind":"user","modId":null}),
        };
        Some(serde_json::json!({"intensity":intensity,"origin":origin}))
    }
}
