//! `utils/lyrics/sourcePriority.ts` ordering and stored-preference migration.

use crate::{is_lyric_source_id, DEFAULT_PREFERRED_LYRIC_SOURCE};
use serde_json::Value;

/// Preferred id first, then every registered source exactly once in registry order.
pub fn build_lyric_source_order(preferred_source: Option<&str>, registered_ids: &[&str]) -> Vec<String> {
    let preferred = preferred_source.unwrap_or(DEFAULT_PREFERRED_LYRIC_SOURCE);
    let mut out = vec![preferred.to_string()];
    out.extend(registered_ids.iter().filter(|source| **source != preferred).map(|source| (*source).to_string()));
    out
}

/// A stored new-format id is kept even when its source is not registered yet; invalid values reset.
/// The legacy key only carried the three fixed legacy names.
pub fn migrate_preferred_lyric_source(versioned_value: &Value, legacy_value: &Value) -> String {
    if !versioned_value.is_null() {
        return versioned_value.as_str().filter(|value| is_lyric_source_id(value))
            .unwrap_or(DEFAULT_PREFERRED_LYRIC_SOURCE).to_string();
    }
    match legacy_value.as_str() {
        Some("amll" | "qq" | "kugou") => legacy_value.as_str().unwrap().to_string(),
        _ => DEFAULT_PREFERRED_LYRIC_SOURCE.to_string(),
    }
}
