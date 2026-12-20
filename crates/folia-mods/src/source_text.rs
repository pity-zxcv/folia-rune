use crate::ponder_text::resolve_folium_label;
use serde_json::{Value, json};
use std::collections::HashMap;

pub fn folium_mod_text_namespace(mod_id: &str) -> String {
    format!("folium-mod/{mod_id}")
}

fn is_text_key(value: &Value) -> bool {
    value.as_object().is_some_and(|object| object.get("i18nKey").is_some_and(Value::is_string))
}

fn is_label(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        !is_text_key(value) && object.values().any(Value::is_string)
    })
}

pub fn is_folium_text(value: &Value) -> bool {
    value.is_string() || is_text_key(value) || is_label(value)
}

fn fnv_name(serialized: &str) -> String {
    let mut hash = 0x811c9dc5u32;
    for unit in serialized.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(0x01000193);
    }
    let digits = "0123456789abcdefghijklmnopqrstuvwxyz";
    let mut n = hash;
    let mut out = String::new();
    loop {
        out.insert(0, digits.as_bytes()[usize::try_from(n % 36).unwrap_or(0)] as char);
        n /= 36;
        if n == 0 { break; }
    }
    format!("t{out}")
}

fn compact(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

pub struct FoliumSourceTextBook {
    pub namespace: String,
    mod_namespace: String,
    languages: Vec<String>,
    by_string: HashMap<String, String>,
    by_object: HashMap<u64, String>,
    added: HashMap<String, HashMap<String, String>>,
}

impl FoliumSourceTextBook {
    pub fn new(mod_id: &str, source_id: &str, supported_languages: &[&str]) -> Self {
        Self {
            namespace: format!("folium-source/{source_id}"),
            mod_namespace: folium_mod_text_namespace(mod_id),
            languages: supported_languages.iter().copied().filter(|language| *language != "cimode").map(str::to_owned).collect(),
            by_string: HashMap::new(),
            by_object: HashMap::new(),
            added: HashMap::new(),
        }
    }

    fn add(&mut self, serialized: &str, value: &Value) -> String {
        let name = fnv_name(serialized);
        if !self.added.contains_key(&name) {
            let mut entries = HashMap::new();
            for language in &self.languages {
                let text = if value.is_string() {
                    value.as_str().unwrap_or_default().to_owned()
                } else if value.get("__nested").is_some() {
                    value["__nested"].as_str().unwrap_or_default().to_owned()
                } else {
                    let fallback = value.as_object().and_then(|object| object.values().find_map(Value::as_str)).unwrap_or("");
                    resolve_folium_label(Some(value), language, fallback)
                };
                entries.insert(language.clone(), text);
            }
            self.added.insert(name.clone(), entries);
        }
        format!("{}:{name}", self.namespace)
    }

    /// `object_identity` stands in for JavaScript object identity / WeakMap membership at the host boundary.
    pub fn key(&mut self, text: &Value, field: &str, object_identity: u64) -> Result<Option<String>, String> {
        if text.is_null() || text.as_str() == Some("") { return Ok(None); }
        if let Some(text) = text.as_str() {
            if let Some(known) = self.by_string.get(text) { return Ok(Some(known.clone())); }
            let made = self.add(&compact(&json!(text)), &json!(text));
            self.by_string.insert(text.to_owned(), made.clone());
            return Ok(Some(made));
        }
        if !text.is_object() {
            return Err(format!("{field} must be a string, a {{ language: text }} label or folium.i18n.key(…)"));
        }
        if let Some(known) = self.by_object.get(&object_identity) { return Ok(Some(known.clone())); }
        let made = if is_text_key(text) {
            let key = text["i18nKey"].as_str().unwrap_or_default();
            let params = text.get("params").and_then(Value::as_object).filter(|params| !params.is_empty());
            if let Some(params) = params {
                let serialized = compact(&json!(["key",key,params]));
                let nested = format!("$t({}:{key}, {})", self.mod_namespace, compact(&Value::Object(params.clone())));
                self.add(&serialized, &json!({"__nested":nested}))
            } else {
                format!("{}:{key}", self.mod_namespace)
            }
        } else if is_label(text) {
            let serialized = compact(&json!(["label",text]));
            self.add(&serialized, text)
        } else {
            return Err(format!("{field} must be a string, a {{ language: text }} label or folium.i18n.key(…)"));
        };
        self.by_object.insert(object_identity, made.clone());
        Ok(Some(made))
    }

    /// Resolves a generated resource directly in `language`. Nested `$t` lookup/interpolation is an i18n host boundary.
    pub fn resource(&self, key: &str, language: &str) -> Option<String> {
        let (namespace, name) = key.split_once(':')?;
        if namespace != self.namespace { return None; }
        self.added.get(name)?.get(language).cloned()
    }

    pub fn resources_for_language(&self, language: &str) -> HashMap<String, String> {
        let mut out = HashMap::new();
        for (name, entries) in &self.added {
            if let Some(text) = entries.get(language) {
                out.insert(name.clone(), text.clone());
            }
        }
        out
    }

    /// The text now. `translate` is the host i18n lookup for a fully namespaced key, including nested `$t` semantics.
    pub fn now_with(
        &mut self,
        text: &Value,
        field: &str,
        object_identity: u64,
        mut translate: impl FnMut(&str) -> String,
    ) -> Result<String, String> {
        Ok(self.key(text, field, object_identity)?.map(|key| translate(&key)).unwrap_or_default())
    }

    pub fn dispose(&mut self) {
        self.added.clear();
        self.by_string.clear();
    }
}
