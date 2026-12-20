//! `localLibraryWatchRecords`: filters filesystem-observer records before incremental rescans.

use serde_json::Value;

const RELEVANT_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "m4a", "wav", "ogg", "opus", "aac", "alac", "ape", "wv", "tta", "wma", "aif", "aiff", "caf", "dsf",
    "dff", "lrc", "vtt", "ttml", "qrc", "yrc", "krc", "fia", "png", "jpg", "jpeg",
];
const IGNORED_EXTENSIONS: &[&str] = &["tmp", "temp", "part", "partial", "crdownload", "download", "bak"];

pub fn is_observer_error_record(record: &Value) -> bool {
    record.get("type").and_then(Value::as_str) == Some("errored")
}

/// `isRelevantLocalLibraryChange`: unknown or component-less records stay relevant by caution.
pub fn is_relevant_local_library_change(record: &Value) -> bool {
    if is_observer_error_record(record) {
        return false;
    }
    if record.get("type").and_then(Value::as_str) == Some("unknown") {
        return true;
    }
    let Some(components) = record.get("relativePathComponents").and_then(Value::as_array) else { return true };
    if components.is_empty() {
        return true;
    }
    let name = components.last().and_then(Value::as_str).unwrap_or_default();
    if name.is_empty() || name.starts_with('.') || name.starts_with('~') {
        return false;
    }
    let Some(dot_index) = name.rfind('.') else { return true };
    if dot_index == 0 {
        return true;
    }
    let extension = name[dot_index + 1..].to_ascii_lowercase();
    if IGNORED_EXTENSIONS.contains(&extension.as_str()) {
        return false;
    }
    RELEVANT_EXTENSIONS.contains(&extension.as_str())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalLibraryChangeSummary {
    pub relevant_count: usize,
    pub errored: bool,
}

pub fn summarize_local_library_changes(records: &[Value]) -> LocalLibraryChangeSummary {
    let mut summary = LocalLibraryChangeSummary::default();
    for record in records {
        if is_observer_error_record(record) {
            summary.errored = true;
        } else if is_relevant_local_library_change(record) {
            summary.relevant_count += 1;
        }
    }
    summary
}
