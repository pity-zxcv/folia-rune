//! `localSongRecordEquality`: persisted-content comparison that ignores in-memory file handles.

use serde_json::Value;

fn number_equal(left: &serde_json::Number, right: &serde_json::Number) -> bool {
    left.as_f64() == right.as_f64()
}

fn deep_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => number_equal(left, right),
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(left, right)| deep_equal(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, left)| right.get(key).is_some_and(|right| deep_equal(left, right)))
        }
        _ => left == right,
    }
}

/// `isSameLocalSongRecord`: `fileHandle` is memory-only and never participates in equality.
pub fn is_same_local_song_record(left: &Value, right: &Value) -> bool {
    let mut left = left.clone();
    let mut right = right.clone();
    if let Some(object) = left.as_object_mut() {
        object.remove("fileHandle");
    }
    if let Some(object) = right.as_object_mut() {
        object.remove("fileHandle");
    }
    deep_equal(&left, &right)
}
