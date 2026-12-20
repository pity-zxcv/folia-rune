use serde_json::{Value,json};
use std::collections::BTreeMap;

pub const PONDER_TARGET_CATEGORIES:[&str;5]=["basics","playback","browsing","appearance","desktop"];

#[derive(Default)]pub struct PonderTargetRegistry{targets:BTreeMap<String,Value>}
impl PonderTargetRegistry{
    pub fn register(&mut self,definition:Value)->bool{
        let Some(id)=definition.get("id").and_then(Value::as_str).map(str::to_owned)else{return false};
        if self.targets.contains_key(&id){return false}
        self.targets.insert(id,definition);true
    }
    pub fn unregister(&mut self,id:&str)->bool{self.targets.remove(id).is_some()}
    pub fn find(&self,id:&str)->Value{self.targets.get(id).cloned().unwrap_or(Value::Null)}
    pub fn list(&self)->Vec<Value>{self.targets.values().cloned().collect()}
    pub fn by_category(&self)->Vec<Value>{
        PONDER_TARGET_CATEGORIES.iter().filter_map(|category|{
            let targets=self.targets.values().filter(|target|target.get("category").and_then(Value::as_str)==Some(*category)).cloned().collect::<Vec<_>>();
            if targets.is_empty(){None}else{Some(json!({"category":category,"targets":targets}))}
        }).collect()
    }
}
/// Best-target choice among selector matches: greater DOM depth wins, then greater priority; exact ties keep the first match.
pub fn choose_ponder_hover_target<'a>(matches:&'a [Value])->Option<&'a Value>{
    let mut best:Option<&Value>=None;let mut best_depth=-1_i64;let mut best_priority=f64::NEG_INFINITY;
    for target in matches{
        let depth=target.get("depth").and_then(Value::as_i64).unwrap_or(0);
        let priority=target.get("priority").and_then(Value::as_f64).unwrap_or(0.0);
        if depth>best_depth||(depth==best_depth&&priority>best_priority){best=Some(target);best_depth=depth;best_priority=priority}
    }
    best
}
