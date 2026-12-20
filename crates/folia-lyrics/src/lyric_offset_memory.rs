//! Per-song manual lyric-offset memory semantics from upstream `lyricOffsetMemory.ts`.
//! Storage bytes are host-supplied; insertion order and overflow trimming are part of the port.

use serde_json::Value;

pub const LYRIC_OFFSET_STORAGE_KEY: &str = "lyric_timeline_offsets";
pub const LYRIC_OFFSET_MAX_ENTRIES: usize = 1000;

#[derive(Debug, Clone, Default)]
pub struct LyricOffsetMemory {
    entries: Vec<(String, f64)>,
}

fn key_of(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) if text.is_empty() => None,
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn parse_storage(raw: &str) -> Vec<(String, f64)> {
    // serde_json's default map does not retain object order, while upstream's persisted order is
    // observable through the 1000-entry overflow trim. Parse the flat string-key/number-value
    // object manually; malformed input hydrates empty, exactly through the caller-facing result.
    let bytes = raw.as_bytes();
    let mut entries = Vec::new();
    let mut pos = 0;
    while pos < bytes.len() {
        while pos < bytes.len() && bytes[pos] != b'"' { pos += 1; }
        if pos >= bytes.len() { break; }
        let key_start = pos;
        pos += 1;
        let mut escaped = false;
        while pos < bytes.len() && (escaped || bytes[pos] != b'"') {
            escaped = !escaped && bytes[pos] == b'\\';
            if bytes[pos] != b'\\' { escaped = false; }
            pos += 1;
        }
        if pos >= bytes.len() { break; }
        pos += 1;
        let key_source = &raw[key_start..pos];
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() { pos += 1; }
        if pos >= bytes.len() || bytes[pos] != b':' { continue; }
        pos += 1;
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() { pos += 1; }
        let number_start = pos;
        while pos < bytes.len() && matches!(bytes[pos], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') { pos += 1; }
        if number_start == pos { continue; }
        let Ok(key) = serde_json::from_str::<String>(key_source) else { continue };
        let Ok(value) = raw[number_start..pos].parse::<f64>() else { continue };
        if value.is_finite() && value != 0.0 { entries.push((key, value)); }
    }
    entries
}

fn escape_key(key: &str) -> String {
    serde_json::to_string(key).unwrap_or_else(|_| "\"\"".to_string())
}

impl LyricOffsetMemory {
    pub fn hydrate(stored: Option<&str>) -> Self {
        Self { entries: stored.map(parse_storage).unwrap_or_default() }
    }
    pub fn read(&self, song_key: &Value) -> f64 {
        let Some(key) = key_of(song_key) else { return 0.0 };
        self.entries.iter().find(|(entry, _)| *entry == key).map(|(_, value)| *value).unwrap_or(0.0)
    }
    pub fn write(&mut self, song_key: &Value, offset_ms: f64) {
        let Some(key) = key_of(song_key) else { return };
        self.entries.retain(|(entry, _)| *entry != key);
        if offset_ms.is_finite() && offset_ms != 0.0 { self.entries.push((key, offset_ms)); }
        while self.entries.len() > LYRIC_OFFSET_MAX_ENTRIES { self.entries.remove(0); }
    }
    pub fn persisted(&self) -> String {
        let fields = self.entries.iter().map(|(key, value)| {
            let number = if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0 { format!("{}", *value as i64) } else { format!("{value}") };
            format!("{}:{number}", escape_key(key))
        }).collect::<Vec<_>>();
        format!("{{{}}}", fields.join(","))
    }
}
