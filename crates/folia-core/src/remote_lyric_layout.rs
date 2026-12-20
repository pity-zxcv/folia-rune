// Remote-window lyric row layout parsing, serialization and updates.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const REMOTE_LYRIC_MAIN_ROWS: [&str; 3] = ["original", "translation", "romanization"];
pub const REMOTE_LYRIC_SUB_ROWS: [&str; 5] = ["auto", "translation", "romanization", "original", "none"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RemoteLyricLayout {
    pub pairs: u8,
    pub rows: [String; 4],
}

pub fn default_remote_lyric_layout() -> RemoteLyricLayout {
    RemoteLyricLayout { pairs: 1, rows: ["original".into(), "auto".into(), "original".into(), "auto".into()] }
}

fn is_main_row(value: &str) -> bool {
    REMOTE_LYRIC_MAIN_ROWS.contains(&value)
}

fn is_sub_row(value: &str) -> bool {
    REMOTE_LYRIC_SUB_ROWS.contains(&value)
}

pub fn serialize_remote_lyric_layout(layout: &RemoteLyricLayout) -> String {
    format!("{}|{}+{}|{}+{}", layout.pairs, layout.rows[0], layout.rows[1], layout.rows[2], layout.rows[3])
}

pub fn parse_remote_lyric_layout(value: &Value) -> Option<RemoteLyricLayout> {
    let value = value.as_str()?;
    let parts: Vec<&str> = value.split('|').collect();
    if parts.len() != 3 || (parts[0] != "1" && parts[0] != "2") || parts[1].is_empty() || parts[2].is_empty() {
        return None;
    }
    let first: Vec<&str> = parts[1].split('+').collect();
    let second: Vec<&str> = parts[2].split('+').collect();
    if first.len() != 2 || second.len() != 2 {
        return None;
    }
    if !is_main_row(first[0]) || !is_sub_row(first[1]) || !is_main_row(second[0]) || !is_sub_row(second[1]) {
        return None;
    }
    Some(RemoteLyricLayout {
        pairs: if parts[0] == "2" { 2 } else { 1 },
        rows: [first[0].into(), first[1].into(), second[0].into(), second[1].into()],
    })
}

/// IPC object reader; malformed/missing input falls back to the pre-setting default.
pub fn read_remote_lyric_layout(value: &Value) -> RemoteLyricLayout {
    let default = default_remote_lyric_layout();
    let Some(object) = value.as_object() else { return default };
    let Some(rows) = object.get("rows").and_then(Value::as_array) else { return default };
    if rows.len() != 4 {
        return default;
    }
    let pairs = object.get("pairs").and_then(Value::as_u64);
    if !matches!(pairs, Some(1 | 2)) {
        return default;
    }
    let Some(rows) = rows.iter().map(Value::as_str).collect::<Option<Vec<_>>>().and_then(|rows| {
        if is_main_row(rows[0]) && is_sub_row(rows[1]) && is_main_row(rows[2]) && is_sub_row(rows[3]) {
            Some([rows[0].to_owned(), rows[1].to_owned(), rows[2].to_owned(), rows[3].to_owned()])
        } else {
            None
        }
    }) else {
        return default;
    };
    RemoteLyricLayout { pairs: pairs.unwrap() as u8, rows }
}

pub fn with_remote_lyric_pairs(layout: &RemoteLyricLayout, pairs: u8) -> RemoteLyricLayout {
    if layout.pairs == pairs { layout.clone() } else { RemoteLyricLayout { pairs, rows: layout.rows.clone() } }
}

/// Runtime behavior of upstream's overloaded row writer; host types should enforce main/sub slots.
pub fn with_remote_lyric_row(layout: &RemoteLyricLayout, index: usize, row: &str) -> RemoteLyricLayout {
    if layout.rows[index] == row {
        return layout.clone();
    }
    let mut next = layout.clone();
    next.rows[index] = row.to_owned();
    next
}
