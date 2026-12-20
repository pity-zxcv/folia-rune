use serde_json::Value;
use std::sync::OnceLock;

pub fn folium_source_member_destinations() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("source-member-data.json")).expect("member data"))
}
