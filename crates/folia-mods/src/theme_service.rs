use serde_json::{Map,Value,json};
use std::collections::HashMap;

pub const THEME_WRITE_MIN_INTERVAL_MS:u64=1000;
pub const THEME_WRITES_PER_MINUTE:usize=20;
pub const THEME_MINUTE_MS:u64=60_000;
pub const FROM_COLORS_MAX:usize=8;
pub const MAX_WORD_COLORS:usize=64;
pub const MAX_LYRICS_ICONS:usize=12;
pub const MAX_TEXT_LENGTH:usize=200;

fn invalid(problem:&str)->Value{json!({"name":"TypeError","message":format!("invalid-arguments: {problem}")})}
fn utf16_slice(text:&str,end:usize)->String{String::from_utf16_lossy(&text.encode_utf16().take(end).collect::<Vec<u16>>())}
pub fn is_theme_hex_color(value:&Value)->bool{
    let Some(text)=value.as_str()else{return false};
    let text=text.trim();let Some(hex)=text.strip_prefix('#')else{return false};
    (hex.len()==3||hex.len()==6)&&hex.chars().all(|char|char.is_ascii_hexdigit())
}

const COLOR_FIELDS:[&str;4]=["backgroundColor","primaryColor","accentColor","secondaryColor"];
const TEXT_FIELDS:[&str;2]=["name","description"];

fn side_of(value:&Value,side:&str)->Result<Value,Value>{
    let Some(input)=value.as_object()else{return Err(invalid(&format!("theme.{side} must be an object")))};
    let mut out=Map::new();
    for field in COLOR_FIELDS{
        if let Some(color)=input.get(field){
            if !is_theme_hex_color(color){return Err(invalid(&format!("theme.{side}.{field} must be a hex color (#rgb or #rrggbb)")))}
            out.insert(field.into(),color.clone());
        }
    }
    for field in TEXT_FIELDS{
        if let Some(text)=input.get(field){
            let Some(text)=text.as_str()else{return Err(invalid(&format!("theme.{side}.{field} must be a string")))};
            out.insert(field.into(),json!(utf16_slice(text,MAX_TEXT_LENGTH)));
        }
    }
    if let Some(colors)=input.get("wordColors"){
        let Some(items)=colors.as_array()else{return Err(invalid(&format!("theme.{side}.wordColors must be an array")))};
        let mut entries=Vec::new();
        for (index,entry) in items.iter().take(MAX_WORD_COLORS).enumerate(){
            let word=entry.get("word").and_then(Value::as_str);
            let color=entry.get("color");
            if word.is_none()||color.is_none_or(|color|!is_theme_hex_color(color)){
                return Err(invalid(&format!("theme.{side}.wordColors[{index}] must be {{ word: string, color: hex color }}")))
            }
            entries.push(json!({"word":utf16_slice(word.unwrap(),MAX_TEXT_LENGTH),"color":color.unwrap()}));
        }
        out.insert("wordColors".into(),json!(entries));
    }
    if let Some(icons)=input.get("lyricsIcons"){
        let Some(items)=icons.as_array()else{return Err(invalid(&format!("theme.{side}.lyricsIcons must be an array")))};
        let mut out_icons=Vec::new();
        for (index,icon) in items.iter().take(MAX_LYRICS_ICONS).enumerate(){
            let Some(icon)=icon.as_str()else{return Err(invalid(&format!("theme.{side}.lyricsIcons[{index}] must be a string")))};
            out_icons.push(json!(utf16_slice(icon,MAX_TEXT_LENGTH)));
        }
        out.insert("lyricsIcons".into(),json!(out_icons));
    }
    Ok(Value::Object(out))
}

pub fn check_folium_theme_input(theme:&Value)->Result<Value,Value>{
    if !theme.is_object(){return Err(invalid("theme must be { light, dark }"))}
    Ok(json!({"light":side_of(theme.get("light").unwrap_or(&Value::Null),"light")?,"dark":side_of(theme.get("dark").unwrap_or(&Value::Null),"dark")?}))
}

#[derive(Default)]
pub struct FoliumThemeWriteLimits{writes:HashMap<String,Vec<u64>>}

impl FoliumThemeWriteLimits{
    pub fn within_allowance(&mut self,mod_id:&str,now:u64)->bool{
        let recent=self.writes.entry(mod_id.into()).or_default();
        recent.retain(|at|now.saturating_sub(*at)<THEME_MINUTE_MS);
        if recent.last().is_some_and(|last|now.saturating_sub(*last)<THEME_WRITE_MIN_INTERVAL_MS){return false}
        recent.len()<THEME_WRITES_PER_MINUTE
    }
    pub fn count_write(&mut self,mod_id:&str,now:u64){self.writes.entry(mod_id.into()).or_default().push(now)}
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum ThemeWriteOutcome{OkNoChange,OkWrite,Stopped,CustomPreferred,RateLimited}

/// The pure ordering of `theme.apply` after validation; host source mutation is injected as booleans.
pub fn theme_write_outcome(stopped:bool,would_change:bool,writable:bool,within_allowance:bool,applied:bool)->ThemeWriteOutcome{
    if stopped{return ThemeWriteOutcome::Stopped}
    if !would_change{return ThemeWriteOutcome::OkNoChange}
    if !writable{return ThemeWriteOutcome::CustomPreferred}
    if !within_allowance{return ThemeWriteOutcome::RateLimited}
    let _=applied;
    ThemeWriteOutcome::OkWrite
}
