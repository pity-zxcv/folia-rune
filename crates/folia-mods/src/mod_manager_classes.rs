use serde_json::{Value,json};

pub fn settings_card_class_for(is_daylight:bool)->&'static str{if is_daylight{"bg-black/[0.025] border-black/10"}else{"bg-white/5 border-white/5"}}
pub fn settings_toggle_off_class_for(is_daylight:bool)->&'static str{if is_daylight{"bg-zinc-300/90"}else{"bg-white/10"}}
pub fn settings_divider_class_for(is_daylight:bool)->&'static str{if is_daylight{"border-black/5"}else{"border-white/5"}}
pub fn mod_manager_classes_for(is_daylight:bool)->Value{
    json!({
        "card":settings_card_class_for(is_daylight),
        "divider":settings_divider_class_for(is_daylight),
        "toggleOff":settings_toggle_off_class_for(is_daylight),
        "ghostButton":if is_daylight{"border-black/10 bg-black/[0.025] hover:bg-black/[0.06]"}else{"border-white/10 bg-white/5 hover:bg-white/10"},
        "activeButton":if is_daylight{"border-black/20 bg-black/10"}else{"border-white/25 bg-white/15"},
        "rowHover":if is_daylight{"hover:bg-black/[0.03]"}else{"hover:bg-white/[0.03]"},
        "expandedRow":if is_daylight{"bg-black/[0.03]"}else{"bg-white/[0.03]"},
        "chip":if is_daylight{"bg-black/[0.05]"}else{"bg-white/[0.06]"},
        "muted":if is_daylight{"text-zinc-400"}else{"text-white/35"},
        "warning":if is_daylight{"border-amber-500/30 bg-amber-500/10 text-amber-800"}else{"border-amber-400/20 bg-amber-400/10 text-amber-200"},
        "danger":if is_daylight{"border-red-500/25 bg-red-500/10 text-red-700"}else{"border-red-400/20 bg-red-500/10 text-red-300"},
        "preview":if is_daylight{"border-violet-500/25 bg-violet-500/10 text-violet-700"}else{"border-violet-400/20 bg-violet-500/10 text-violet-300"},
        "success":if is_daylight{"border-emerald-500/25 bg-emerald-500/10 text-emerald-700"}else{"border-emerald-400/20 bg-emerald-500/10 text-emerald-300"},
    })
}
pub fn mod_kit_classes()->Value{json!({
    "card":"border-transparent bg-[var(--st-card)] shadow-[0_0_0_1px_var(--st-line)]",
    "divider":"border-[color:var(--st-line)]",
    "toggleOff":"bg-[var(--st-track)]",
    "ghostButton":"border-transparent bg-[var(--st-fill)] hover:bg-[var(--st-fill2)]",
    "activeButton":"border-transparent bg-[var(--st-track)]",
    "rowHover":"hover:bg-[var(--st-fill)]",
    "expandedRow":"bg-[var(--st-fill)]",
    "chip":"bg-[var(--st-fill)]",
    "muted":"text-[color:var(--st-t3)]",
    "warning":"border-[color:var(--st-warn)]/25 bg-[var(--st-warn)]/10 text-[color:var(--st-t1)]",
    "danger":"border-[color:var(--st-err)]/25 bg-[var(--st-err)]/10 text-[color:var(--st-t1)]",
    "preview":"border-violet-400/25 bg-violet-500/10 text-[color:var(--st-t1)]",
    "success":"border-[color:var(--st-ok)]/25 bg-[var(--st-ok)]/10 text-[color:var(--st-t1)]",
})}
