// Serialization of the seen-Ponder record; storage itself stays in the host.

pub const MAX_ENTRIES: usize = 64;

fn push_unique(list: &mut Vec<String>, entry: String) {
    if !list.iter().any(|known| *known == entry) {
        list.push(entry);
    }
}

/// Parse the comma-separated record. Malformed/absent data means unseen, never wrongly seen.
pub fn parse_ponder_seen(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else { return Vec::new() };
    if raw.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for entry in raw.split(',').map(str::trim).filter(|entry| !entry.is_empty()).take(MAX_ENTRIES) {
        push_unique(&mut out, entry.to_owned());
    }
    out
}

/// Serialize in insertion order, capped as upstream.
pub fn serialize_ponder_seen(seen: &[String]) -> String {
    seen.iter().take(MAX_ENTRIES).cloned().collect::<Vec<_>>().join(",")
}

/// Add one id; `None` when already present, matching upstream's no-write signal.
pub fn with_ponder_seen(seen: &[String], target_id: &str) -> Option<Vec<String>> {
    if seen.iter().any(|known| known == target_id) {
        return None;
    }
    let mut next = seen.to_vec();
    next.push(target_id.to_owned());
    Some(next)
}
