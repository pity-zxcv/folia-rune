//! Deterministic store decisions of `mods/useModsStore.ts` and `market/useModMarketStore.ts`.

use serde_json::Value;

pub const MAX_MOD_LOG_ENTRIES:usize=50;
pub const MOD_UPDATE_CHECK_DELAY_MS:u64=60*1000;
pub const MOD_UPDATE_CHECK_INTERVAL_MS:u64=6*60*60*1000;

pub fn mod_settings_row_id(mod_id:&str)->String{format!("mod:{mod_id}")}

/// Mod log entries keep only the last fifty; with fifty-two arrivals the first two are gone.
pub fn append_mod_log_entry(logs:&mut Vec<Value>,entry:Value){
    logs.push(entry);
    if logs.len()>MAX_MOD_LOG_ENTRIES{
        let drop=logs.len()-MAX_MOD_LOG_ENTRIES;
        logs.drain(..drop);
    }
}

/// A refreshed list keeps the selected mod only while that id is still listed; nothing is chosen instead.
pub fn mods_selected_after_refresh<'a>(selected:Option<&'a str>,listed_ids:&[&str])->Option<&'a str>{
    selected.filter(|selected|listed_ids.contains(selected))
}

/// Upstream replaces the shown list when the answer carries one, even on failure (`mods.length > 0 || ok`).
/// A failed empty answer leaves the old list; a successful empty answer really clears it.
pub fn mods_list_after_toggle(current:&[Value],answer_ok:bool,answer_mods:&[Value])->Vec<Value>{
    if !answer_mods.is_empty()||answer_ok{answer_mods.to_vec()}else{current.to_vec()}
}

/// README cache decision: success and an in-flight read are not asked again; a failure is retried.
pub fn mod_market_readme_should_load(existing:Option<(Option<&str>,Option<&str>)>)->bool{
    match existing{
        None=>true,
        Some((text,error))=>!(text.is_some()||error.is_none()),
    }
}

pub fn mod_market_take_requested_query(current:&mut Option<String>)->Option<String>{current.take()}

/// Delay of the next background catalog read after one run: at least one minute, at most six hours,
/// otherwise the remainder of the six-hour interval measured from the last catalog read.
pub fn next_mod_update_check_delay_ms(checked_at_ms:u64,now_ms:u64)->u64{
    let due=checked_at_ms.saturating_add(MOD_UPDATE_CHECK_INTERVAL_MS).saturating_sub(now_ms);
    due.clamp(MOD_UPDATE_CHECK_DELAY_MS,MOD_UPDATE_CHECK_INTERVAL_MS)
}
