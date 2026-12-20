use crate::command_palette_sync::FOLIUM_COMMAND_PREFIX;
use crate::folium_registry::FoliumRegistryEntry;
use crate::ponder_text::resolve_folium_label;
use serde_json::{Value,json};

fn valid_name(name:&str)->bool{
    !name.is_empty()&&name.chars().next().is_some_and(|ch|ch.is_ascii_lowercase()||ch.is_ascii_digit())&&name.chars().all(|ch|ch.is_ascii_lowercase()||ch.is_ascii_digit()||ch=='-')
}

pub fn folium_global_shortcut_ids(entries:&[FoliumRegistryEntry])->Vec<String>{
    entries.iter().filter(|entry|entry.def.get("globalShortcut").and_then(Value::as_bool)==Some(true)).map(|entry|format!("{FOLIUM_COMMAND_PREFIX}{}",entry.id)).collect()
}

pub fn parse_folium_command_id(command_id:&str)->Option<(String,String)>{
    let rest=command_id.strip_prefix(FOLIUM_COMMAND_PREFIX)?;
    let parts=rest.split(':').collect::<Vec<_>>();
    if parts.len()!=2{return None}
    let (mod_id,name)=(parts[0],parts[1]);
    (valid_name(mod_id)&&valid_name(name)).then(||(mod_id.into(),name.into()))
}

pub fn project_folium_global_shortcut_commands(entries:&[FoliumRegistryEntry],language:&str,mut mod_name:impl FnMut(&str)->String)->Vec<Value>{
    let mut commands=entries.iter().filter(|entry|entry.def.get("globalShortcut").and_then(Value::as_bool)==Some(true)).map(|entry|{
        let name=mod_name(&entry.mod_id);
        json!({
            "id":format!("{FOLIUM_COMMAND_PREFIX}{}",entry.id),
            "modId":entry.mod_id,
            "modName":name,
            "title":resolve_folium_label(entry.def.pointer("/def/label").or_else(||entry.def.get("label")),language,&entry.name),
        })
    }).collect::<Vec<_>>();
    commands.sort_by(|left,right|{
        left.get("modName").and_then(Value::as_str).unwrap_or("").cmp(right.get("modName").and_then(Value::as_str).unwrap_or(""))
            .then_with(||left.get("modId").and_then(Value::as_str).unwrap_or("").cmp(right.get("modId").and_then(Value::as_str).unwrap_or("")))
    });
    commands
}

pub fn describe_missing_folium_global_shortcut(
    command_id:&str,
    commands:&[Value],
    mut mod_name:impl FnMut(&str)->String,
    start_state:Option<&str>,
)->Value{
    let Some((mod_id,name))=parse_folium_command_id(command_id)else{return Value::Null};
    if commands.iter().any(|command|command.get("id").and_then(Value::as_str)==Some(command_id)){return Value::Null}
    json!({
        "modId":mod_id.clone(),
        "name":name,
        "modName":mod_name(&mod_id),
        "reason":if start_state.is_some_and(|state|state!="starting"){"command-missing"}else{"mod-inactive"},
    })
}
