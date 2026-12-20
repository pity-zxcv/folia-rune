use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub const LYRIC_SOURCE_BUILT_IN_ORDER: [&str; 6] = ["netease", "amll", "qq", "kugou", "spotify", "appleMusic"];

fn source_id(source: &Value) -> &str {
    source.get("id").and_then(Value::as_str).unwrap_or_default()
}

#[derive(Clone)]
pub struct LyricSourceFallbackPolicy {
    availability: Rc<dyn Fn(&str) -> String>,
    source_paused: Option<Rc<dyn Fn(&str) -> bool>>,
    token: u64,
}

impl LyricSourceFallbackPolicy {
    pub fn closed(token: u64) -> Self {
        Self { availability: Rc::new(|_| "off".to_owned()), source_paused: None, token }
    }
    pub fn new(
        token: u64,
        availability: impl Fn(&str) -> String + 'static,
        source_paused: Option<impl Fn(&str) -> bool + 'static>,
    ) -> Self {
        Self { availability: Rc::new(availability), source_paused: source_paused.map(|f| Rc::new(f) as Rc<dyn Fn(&str) -> bool>), token }
    }
    pub fn availability(&self, id: &str) -> String { (self.availability)(id) }
    pub fn source_paused(&self, id: &str) -> bool { self.source_paused.as_ref().is_some_and(|paused| paused(id)) }
    fn token(&self) -> u64 { self.token }
}

#[derive(Default)]
pub struct LyricSourceRegistry {
    sources: Vec<(u64, Value)>,
    sources_by_id: HashMap<String, u64>,
    fallbacks_by_id: HashMap<String, (u64, Value)>,
    merged: Vec<Value>,
    merged_by_id: HashMap<String, Value>,
    registered_at: HashMap<String, u64>,
    registration_count: u64,
    own_access_by_id: HashMap<String, u64>,
    version: u64,
    listeners: HashMap<u64, Rc<dyn Fn()>>,
    next_token: u64,
    policy: Option<LyricSourceFallbackPolicy>,
}

impl LyricSourceRegistry {
    pub fn new() -> Self {
        let mut registry = Self::default();
        registry.policy = Some(LyricSourceFallbackPolicy::closed(0));
        registry.register_source(&serde_json::json!({"id":"amll","labelKey":"lyricProvider.amll","platform":false}));
        registry
    }

    fn token(&mut self) -> u64 {
        self.next_token += 1;
        self.next_token
    }

    fn rank_of(&mut self, id: &str) -> u64 {
        if let Some(index) = LYRIC_SOURCE_BUILT_IN_ORDER.iter().position(|known| *known == id) {
            return index as u64;
        }
        let count = match self.registered_at.get(id) {
            Some(count) => *count,
            None => {
                self.registration_count += 1;
                self.registered_at.insert(id.to_owned(), self.registration_count);
                self.registration_count
            }
        };
        LYRIC_SOURCE_BUILT_IN_ORDER.len() as u64 + count
    }

    fn insert_by_rank(&mut self, list: &mut Vec<(u64, Value)>, token: u64, source: Value) {
        let rank = self.rank_of(source_id(&source));
        let mut before = list.len();
        for (index, (_, known)) in list.iter().enumerate() {
            if self.rank_of(source_id(known)) > rank {
                before = index;
                break;
            }
        }
        list.insert(before, (token, source));
    }

    fn notify(&mut self) {
        self.version += 1;
        let version = self.version;
        for listener in self.listeners.values() {
            listener();
        }
        let _ = version;
    }

    fn rebuild_merged(&mut self) {
        let mut next: Vec<(u64, Value)> = self.sources.clone();
        let fallback_rows: Vec<(u64, Value)> = self.fallbacks_by_id.values().map(|(token, source)| (*token, source.clone())).collect();
        for (token, source) in fallback_rows {
            if !self.sources_by_id.contains_key(source_id(&source)) {
                self.insert_by_rank(&mut next, token, source);
            }
        }
        self.merged = next.iter().map(|(_, source)| source.clone()).collect();
        self.merged_by_id = self.merged.iter().map(|source| (source_id(source).to_owned(), source.clone())).collect();
        self.notify();
    }

    /// Registers or replaces a main-layer source. The returned token removes only that registration.
    pub fn register_source(&mut self, entry: &Value) -> u64 {
        let token = self.token();
        let id = source_id(entry).to_owned();
        if let Some(existing) = self.sources_by_id.get(&id).copied() {
            if let Some((slot, _)) = self.sources.iter_mut().find(|(known, _)| *known == existing) {
                *slot = token;
                self.sources_by_id.insert(id.clone(), token);
                if let Some((_, source)) = self.sources.iter_mut().find(|(known, _)| *known == token) {
                    *source = entry.clone();
                }
            }
        } else {
            let mut sources = std::mem::take(&mut self.sources);
            self.insert_by_rank(&mut sources, token, entry.clone());
            self.sources = sources;
            self.sources_by_id.insert(id, token);
        }
        self.rebuild_merged();
        token
    }

    pub fn unregister_source(&mut self, id: &str, token: u64) {
        if self.sources_by_id.get(id) != Some(&token) { return; }
        self.sources.retain(|(known, _)| *known != token);
        self.sources_by_id.remove(id);
        self.rebuild_merged();
    }

    /// Registers/replaces the fallback layer entry. Access invocation is an async host boundary;
    /// ordering/visibility/policy semantics are exact.
    pub fn register_fallback(&mut self, entry: &Value) -> u64 {
        let token = self.token();
        self.fallbacks_by_id.insert(source_id(entry).to_owned(), (token, entry.clone()));
        self.rebuild_merged();
        token
    }

    pub fn unregister_fallback(&mut self, id: &str, token: u64) {
        if self.fallbacks_by_id.get(id).map(|(known, _)| *known) != Some(token) { return; }
        self.fallbacks_by_id.remove(id);
        self.rebuild_merged();
    }

    pub fn fallback(&self, id: &str) -> Option<&Value> {
        self.fallbacks_by_id.get(id).map(|(_, source)| source)
    }

    pub fn list_fallbacks(&mut self) -> Vec<Value> {
        let mut list = Vec::new();
        let rows: Vec<(u64, Value)> = self.fallbacks_by_id.values().map(|(token, source)| (*token, source.clone())).collect();
        for (token, source) in rows { self.insert_by_rank(&mut list, token, source); }
        list.into_iter().map(|(_, source)| source).collect()
    }

    pub fn set_policy(&mut self, policy: LyricSourceFallbackPolicy) -> u64 {
        let token = policy.token();
        self.policy = Some(policy);
        self.notify();
        token
    }

    pub fn unset_policy(&mut self, token: u64) {
        if self.policy.as_ref().map(LyricSourceFallbackPolicy::token) != Some(token) { return; }
        self.policy = Some(LyricSourceFallbackPolicy::closed(0));
        self.notify();
    }

    pub fn policy(&self) -> Option<&LyricSourceFallbackPolicy> { self.policy.as_ref() }
    pub fn note_policy_changed(&mut self) { self.notify(); }

    pub fn register_access(&mut self, id: &str, access_token: u64) {
        self.own_access_by_id.insert(id.to_owned(), access_token);
        self.notify();
    }
    pub fn unregister_access(&mut self, id: &str, access_token: u64) {
        if self.own_access_by_id.get(id) != Some(&access_token) { return; }
        self.own_access_by_id.remove(id);
        self.notify();
    }
    pub fn own_access_token(&self, id: &str) -> Option<u64> { self.own_access_by_id.get(id).copied() }

    pub fn version(&self) -> u64 { self.version }
    pub fn subscribe(&mut self, listener: Rc<dyn Fn()>) -> u64 {
        let token = self.token();
        self.listeners.insert(token, listener);
        token
    }
    pub fn unsubscribe(&mut self, token: u64) { self.listeners.remove(&token); }

    pub fn ids(&self) -> Vec<String> { self.merged.iter().map(|source| source_id(source).to_owned()).collect() }
    pub fn entries(&self) -> &[Value] { &self.merged }
    pub fn is_registered_source(&self, id: &str) -> bool { self.merged_by_id.contains_key(id) }
    pub fn get(&self, id: &str) -> Option<&Value> { self.merged_by_id.get(id) }
    pub fn registered(&self, id: &str) -> Option<&Value> {
        let token = self.sources_by_id.get(id)?;
        self.sources.iter().find(|(known, _)| known == token).map(|(_, source)| source)
    }
    pub fn platform_source(&self, provider_id: Option<&str>) -> Option<&Value> {
        self.get(provider_id?).filter(|source| source.get("platform") == Some(&Value::Bool(true)))
    }
}

pub fn is_lyric_source_id(value: &str) -> bool {
    let mut chars = value.chars();
    chars.next().is_some_and(|first| first.is_ascii_alphabetic())
        && value.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
        && value.encode_utf16().count() <= 128
}
