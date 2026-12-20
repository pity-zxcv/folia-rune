use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

fn data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("folium-capability-data.json")).expect("capability data"))
}
pub fn folium_source_capability_versions() -> Value { data()["versions"].clone() }
pub fn folium_source_capability_members() -> Value { data()["members"].clone() }
pub fn folium_source_required_members() -> Value { data()["required"].clone() }

pub fn folium_custom_capability_matches(key: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^x\.[a-z0-9][a-z0-9-]*\.[a-zA-Z0-9][a-zA-Z0-9._-]*@[1-9]\d*$").expect("regex")).is_match(key)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoliumCapabilityKey {
    pub id: String,
    pub version: u64,
}

pub fn parse_folium_capability_key(key: &str) -> Option<FoliumCapabilityKey> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let captures = RE.get_or_init(|| Regex::new(r"^([a-z][a-zA-Z0-9.-]*)@([1-9]\d*)$").expect("regex")).captures(key)?;
    Some(FoliumCapabilityKey { id: captures.get(1)?.as_str().to_owned(), version: captures.get(2)?.as_str().parse().ok()? })
}

pub fn is_folium_standard_capability(id: &str) -> bool {
    data()["versions"].as_object().is_some_and(|versions| versions.contains_key(id))
}

pub fn supports_folium_capability(id: &str, version: u64) -> bool {
    data()["versions"].get(id).and_then(Value::as_array).is_some_and(|versions| versions.iter().any(|entry| entry.as_u64() == Some(version)))
}
