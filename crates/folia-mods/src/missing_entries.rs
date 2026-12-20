use serde_json::{Value,json};

pub const VISUALIZER_MODE_KEY:&str="visualizer_mode";
pub const BACKGROUND_MODE_KEY:&str="visualizer_background_mode";

pub fn read_saved_mode(saved:Option<&str>)->Option<&str>{saved.filter(|mode|mode.starts_with("mod:"))}

/// `mod:<modid>:<name>` → `<modid>`; a malformed one-piece mode owns itself, exactly as `split(':')[1] ?? mode`.
pub fn owner_of_mode(mode:&str)->&str{mode.split(':').nth(1).unwrap_or(mode)}

#[derive(Clone,Debug,Eq,PartialEq)]
pub enum RestoreAction{Visualizer(String),Background(String)}

/// Decision half of `restoreSavedFoliumSelections`; localStorage, registries and store writes are injected host state.
pub fn restore_saved_selection_actions(
    saved_visualizer:Option<&str>,
    saved_background:Option<&str>,
    current_visualizer:&str,
    current_background:&str,
    visualizer_exists:impl Fn(&str)->bool,
    background_exists:impl Fn(&str)->bool,
)->Vec<RestoreAction>{
    let mut actions=Vec::new();
    if let Some(mode)=read_saved_mode(saved_visualizer){
        if visualizer_exists(mode)&&current_visualizer!=mode{actions.push(RestoreAction::Visualizer(mode.into()))}
    }
    if let Some(mode)=read_saved_mode(saved_background){
        if background_exists(mode)&&current_background!=mode{actions.push(RestoreAction::Background(mode.into()))}
    }
    actions
}

pub fn missing_selections(saved_visualizer:Option<&str>,saved_background:Option<&str>,visualizer_exists:impl Fn(&str)->bool,background_exists:impl Fn(&str)->bool)->Vec<Value>{
    let mut missing=Vec::new();
    if let Some(mode)=read_saved_mode(saved_visualizer){
        if !visualizer_exists(mode){missing.push(json!({"kind":"visualizer","mode":mode,"modId":owner_of_mode(mode)}))}
    }
    if let Some(mode)=read_saved_mode(saved_background){
        if !background_exists(mode){missing.push(json!({"kind":"background","mode":mode,"modId":owner_of_mode(mode)}))}
    }
    missing
}

/// Stable-identity cache behind `useSyncExternalStore`; a generation stands in for JS array identity at the Rust boundary.
#[derive(Default)]
pub struct MissingSelectionsCache{key:String,generation:u64}

impl MissingSelectionsCache{
    pub fn snapshot(&mut self,missing:&[Value])->(Vec<Value>,u64){
        let key=missing.iter().filter_map(|entry|entry.get("mode").and_then(Value::as_str)).collect::<Vec<_>>().join("|");
        if key!=self.key{self.key=key;self.generation+=1;(missing.to_vec(),self.generation)}else{(missing.to_vec(),self.generation)}
    }
}
