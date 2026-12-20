//! Small client-loader placement decisions from `runtime/clientLoader.ts`.

use serde_json::Value;

pub const FOLIUM_START_LIMIT_MS:u64=5000;

pub fn is_folium_source_mod(mod_entry:&Value)->bool{mod_entry["kind"]=="source"}

/// `startsIn`: a source mod never starts in the export window, even when its contexts name it;
/// without `contexts` a client starts everywhere, as in Folium 1.
pub fn folium_client_starts_in(mod_entry:&Value,context:&str)->bool{
    if context=="export"&&is_folium_source_mod(mod_entry){return false}
    match mod_entry.get("contexts").and_then(Value::as_array){
        Some(contexts)=>contexts.iter().any(|entry|entry==context),
        None=>true,
    }
}

pub fn folium_mod_name_fallback(names:&std::collections::HashMap<String,String>,mod_id:&str)->String{
    names.get(mod_id).filter(|name|!name.is_empty()).cloned().unwrap_or_else(||mod_id.to_owned())
}


#[derive(Clone,Debug,Eq,PartialEq)]
pub struct FoliumClientReconcilePlan{
    pub teardowns:Vec<String>,
    /// Source clients start as one concurrent group before every ordinary client.
    pub source_group:Vec<String>,
    /// Ordinary clients start one after another in this order.
    pub ordinary:Vec<String>,
}

fn load_order(mod_entry:&Value)->i64{mod_entry.get("loadOrder").and_then(Value::as_i64).unwrap_or(9_007_199_254_740_991)}

/// The deterministic plan inside upstream `reconcileFoliumClients`.
///
/// `mods` are the exact mod objects (upstream duplicates collapse as a `Map`: first key position, last value);
/// `active_clients` are `{id,url}` objects in the host map's insertion order. Promise serialization, import,
/// activate and the five-second race stay at the async host boundary. The teardown scan follows active insertion
/// order; pending activations sort by `loadOrder` then id; all source clients form the first concurrent group,
/// then ordinary clients are sequential. Folium mod ids are ASCII in practice, where JavaScript `localeCompare`
/// and Rust's ordinal string ordering agree.
pub fn plan_folium_client_reconcile(mods:&[Value],active_clients:&[Value],context:&str)->FoliumClientReconcilePlan{
    let mut desired:Vec<Value>=Vec::new();
    for mod_entry in mods{
        let client_url=mod_entry.get("clientUrl").and_then(Value::as_str).unwrap_or("");
        if mod_entry.get("status").and_then(Value::as_str)!=Some("loaded")||client_url.is_empty()||!folium_client_starts_in(mod_entry,context){continue}
        let id=mod_entry.get("id").and_then(Value::as_str).unwrap_or("");
        match desired.iter().position(|existing|existing.get("id").and_then(Value::as_str)==Some(id)){
            Some(index)=>desired[index]=mod_entry.clone(),
            None=>desired.push(mod_entry.clone()),
        }
    }
    let teardowns:Vec<String>=active_clients.iter().filter_map(|active|{
        let id=active.get("id").and_then(Value::as_str).unwrap_or("");
        let url=active.get("url").and_then(Value::as_str).unwrap_or("");
        let current=desired.iter().any(|mod_entry|mod_entry.get("id").and_then(Value::as_str)==Some(id)&&mod_entry.get("clientUrl").and_then(Value::as_str)==Some(url));
        (!current).then(||id.to_owned())
    }).collect();
    let torn_down=teardowns.iter().map(String::as_str).collect::<std::collections::BTreeSet<_>>();
    let active_ids=active_clients.iter().filter_map(|active|active.get("id").and_then(Value::as_str)).filter(|id|!torn_down.contains(id)).collect::<std::collections::BTreeSet<_>>();
    let mut pending=desired.into_iter().filter(|mod_entry|!active_ids.contains(mod_entry.get("id").and_then(Value::as_str).unwrap_or(""))).collect::<Vec<_>>();
    pending.sort_by(|left,right|load_order(left).cmp(&load_order(right)).then_with(||left.get("id").and_then(Value::as_str).unwrap_or("").cmp(right.get("id").and_then(Value::as_str).unwrap_or(""))));
    let ids=|entries:&mut dyn Iterator<Item=&Value>|entries.filter_map(|mod_entry|mod_entry.get("id").and_then(Value::as_str).map(str::to_owned)).collect::<Vec<_>>();
    let source_group=ids(&mut pending.iter().filter(|mod_entry|is_folium_source_mod(mod_entry)));
    let ordinary=ids(&mut pending.iter().filter(|mod_entry|!is_folium_source_mod(mod_entry)));
    FoliumClientReconcilePlan{teardowns,source_group,ordinary}
}
