use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::sync::OnceLock;

const PARAM_TYPES: [&str; 5] = ["number", "text", "boolean", "select", "color"];
const SECRET_TYPE: &str = "secret";
const DEFAULT_COLOR: &str = "#ffffff";

pub fn is_folium_secret_param(param: &Value) -> bool {
    param.get("type").and_then(Value::as_str) == Some(SECRET_TYPE)
}

fn finite(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|value| value.is_finite())
}

fn js_number(value: f64) -> Value {
    if value.is_finite() && value.fract() == 0.0 && value >= i64::MIN as f64 && value <= i64::MAX as f64 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

fn hex_color(value: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^#[0-9a-f]{6}$").expect("regex")).is_match(value)
}

fn well_formed_options(options: Option<&Value>) -> Vec<Value> {
    options.and_then(Value::as_array).cloned().unwrap_or_default().into_iter()
        .filter(|option| option.as_object().is_some_and(|object| object.get("value").is_some_and(Value::is_string)))
        .collect()
}

fn reject_param(raw: &Value, seen: &HashSet<String>, allow_secret: bool) -> Option<String> {
    let Some(object) = raw.as_object() else { return Some("not an object".to_owned()) };
    let key = object.get("key").and_then(Value::as_str).unwrap_or_default();
    if key.is_empty() { return Some("key must be a non-empty string".to_owned()) }
    if seen.contains(key) { return Some("the key is used by an earlier field".to_owned()) }
    let type_ = object.get("type").and_then(Value::as_str).unwrap_or_default();
    if type_ == SECRET_TYPE {
        return if allow_secret { None } else { Some("a secret field is only allowed in settings sections".to_owned()) };
    }
    if !PARAM_TYPES.contains(&type_) {
        let types = if allow_secret { "number, text, boolean, select, color, secret" } else { "number, text, boolean, select, color" };
        return Some(format!("type must be one of {types}"));
    }
    if let Some(fallback) = object.get("defaultValue") {
        match type_ {
            "number" if finite(Some(fallback)).is_none() => return Some("defaultValue must be a finite number".to_owned()),
            "boolean" if !fallback.is_boolean() => return Some("defaultValue must be true or false".to_owned()),
            "text" | "select" if !fallback.is_string() => return Some("defaultValue must be a string".to_owned()),
            "color" if fallback.as_str().is_none_or(|value| !hex_color(value)) => return Some("defaultValue must be a #rrggbb color".to_owned()),
            _ => {}
        }
    }
    if type_ == "select" && well_formed_options(object.get("options")).is_empty() {
        return Some("a select needs at least one option with a string value".to_owned());
    }
    None
}

pub fn sanitize_folium_params(params: &Value, allow_secret: bool, mut report: impl FnMut(&str, &str)) -> Vec<Value> {
    let Some(items) = params.as_array() else { return Vec::new() };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (index, raw) in items.iter().enumerate() {
        if let Some(reason) = reject_param(raw, &seen, allow_secret) {
            let key = raw.get("key").and_then(Value::as_str).filter(|key| !key.is_empty()).map(str::to_owned).unwrap_or_else(|| format!("#{index}"));
            report(&format!("settings {key}"), &reason);
            continue;
        }
        let object = raw.as_object().expect("object");
        let key = object.get("key").and_then(Value::as_str).unwrap_or_default().to_owned();
        let type_ = object.get("type").and_then(Value::as_str).unwrap_or_default();
        let mut normalized = Map::new();
        normalized.insert("key".to_owned(), json!(key));
        normalized.insert("type".to_owned(), json!(type_));
        normalized.insert("label".to_owned(), object.get("label").filter(|value| value.is_object() || value.is_array()).cloned().unwrap_or_else(|| json!({})));
        if let Some(value) = object.get("description").filter(|value| value.is_object() || value.is_array()) { normalized.insert("description".to_owned(), value.clone()); }
        if let Some(value) = object.get("group").filter(|value| value.is_object() || value.is_array()) { normalized.insert("group".to_owned(), value.clone()); }
        if type_ != SECRET_TYPE {
            if let Some(value) = object.get("defaultValue") {
                normalized.insert("defaultValue".to_owned(), if type_ == "color" { json!(value.as_str().unwrap_or_default().to_lowercase()) } else { value.clone() });
            }
        }
        let min_value = object.get("min").filter(|value| finite(Some(value)).is_some());
        let max_value = object.get("max").filter(|value| finite(Some(value)).is_some());
        let swap = match (min_value.and_then(Value::as_f64), max_value.and_then(Value::as_f64)) {
            (Some(left), Some(right)) => left > right,
            _ => false,
        };
        if let Some(value) = if swap { max_value } else { min_value } { normalized.insert("min".to_owned(), value.clone()); }
        if let Some(value) = if swap { min_value } else { max_value } { normalized.insert("max".to_owned(), value.clone()); }
        if let Some(value) = finite(object.get("step")).filter(|value| *value > 0.0) { normalized.insert("step".to_owned(), js_number(value)); }
        if let Some(value) = object.get("placeholder").and_then(Value::as_str) { normalized.insert("placeholder".to_owned(), json!(value)); }
        if type_ == "select" { normalized.insert("options".to_owned(), Value::Array(well_formed_options(object.get("options")))); }
        seen.insert(key);
        out.push(Value::Object(normalized));
    }
    out
}

pub fn resolve_folium_param_default(param: &Value) -> Value {
    if let Some(value) = param.get("defaultValue") { return value.clone(); }
    match param.get("type").and_then(Value::as_str) {
        Some("number") => param.get("min").cloned().unwrap_or_else(|| json!(0)),
        Some("boolean") => json!(false),
        Some("select") => param.pointer("/options/0/value").cloned().unwrap_or_else(|| json!("")),
        Some("color") => json!(DEFAULT_COLOR),
        _ => json!(""),
    }
}

pub fn coerce_folium_param_value(param: &Value, value: &Value) -> Option<Value> {
    match param.get("type").and_then(Value::as_str) {
        Some("number") => {
            let mut next = value.as_f64().filter(|value| value.is_finite())?;
            if let Some(min) = finite(param.get("min")) { next = next.max(min); }
            if let Some(max) = finite(param.get("max")) { next = next.min(max); }
            Some(js_number(next))
        }
        Some("boolean") => value.as_bool().map(|value| json!(value)),
        Some("select") => {
            let value = value.as_str()?;
            param.get("options").and_then(Value::as_array)?.iter().any(|option| option.get("value").and_then(Value::as_str) == Some(value)).then(|| json!(value))
        }
        Some("color") => {
            let value = value.as_str()?;
            hex_color(value).then(|| json!(value.to_lowercase()))
        }
        Some("secret") => None,
        _ => value.as_str().map(|value| json!(value)),
    }
}

pub fn filter_folium_param_patch(schema: &[Value], patch: &Value) -> Value {
    let mut out = Map::new();
    for param in schema {
        let key = param.get("key").and_then(Value::as_str).unwrap_or_default();
        if is_folium_secret_param(param) || patch.get(key).is_none() { continue; }
        if let Some(value) = coerce_folium_param_value(param, &patch[key]) { out.insert(key.to_owned(), value); }
    }
    Value::Object(out)
}

pub fn merge_folium_param_values(schema: &[Value], stored: Option<&Value>) -> Value {
    let mut out = Map::new();
    for param in schema {
        let key = param.get("key").and_then(Value::as_str).unwrap_or_default();
        if is_folium_secret_param(param) { continue; }
        let saved = stored.and_then(|stored| stored.get(key)).and_then(|value| coerce_folium_param_value(param, value));
        out.insert(key.to_owned(), saved.unwrap_or_else(|| resolve_folium_param_default(param)));
    }
    Value::Object(out)
}

fn integer_bound(value: Option<&Value>, fallback: f64) -> bool {
    finite(value).unwrap_or(fallback).fract() == 0.0
}

pub fn resolve_folium_param_step(param: &Value) -> f64 {
    if let Some(step) = finite(param.get("step")).filter(|step| *step > 0.0) { return step; }
    if integer_bound(param.get("min"), 0.0) && integer_bound(param.get("max"), 100.0) { 1.0 } else { 0.01 }
}

fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

fn js_to_fixed(value: f64, digits: u32) -> String {
    let scale = 10f64.powi(digits as i32);
    let rounded = (value.abs() * scale + 0.5).floor();
    let sign = if value.is_sign_negative() && rounded != 0.0 { "-" } else { "" };
    let whole = (rounded / scale).floor() as u64;
    let fraction = (rounded - whole as f64 * scale) as u64;
    if digits == 0 {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{fraction:0width$}", width = digits as usize)
    }
}

pub fn format_folium_param_number(value: f64) -> String {
    let abs = value.abs();
    if abs >= 100.0 { format!("{}", js_round(value)) } else if abs >= 10.0 { js_to_fixed(value, 1) } else { js_to_fixed(value, 2) }
}

pub fn resolve_folium_select_display_value(param: &Value, value: &Value) -> String {
    let options = param.get("options").and_then(Value::as_array).cloned().unwrap_or_default();
    let listed = |candidate: &Value| candidate.as_str().is_some_and(|text| options.iter().any(|option| option.get("value").and_then(Value::as_str) == Some(text)));
    if listed(value) { return value.as_str().unwrap_or_default().to_owned(); }
    if listed(param.get("defaultValue").unwrap_or(&Value::Null)) { return param["defaultValue"].as_str().unwrap_or_default().to_owned(); }
    options.first().and_then(|option| option.get("value")).and_then(Value::as_str).unwrap_or_default().to_owned()
}

pub use crate::ponder_text::resolve_folium_label;
