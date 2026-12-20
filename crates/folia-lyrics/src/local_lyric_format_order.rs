//! Sidecar lyric-format ordering from upstream `localLyricFormatOrder.ts`.

use serde_json::Value;

pub const LOCAL_LYRIC_FILE_FORMATS: [&str; 6] = ["lrc", "vtt", "ttml", "qrc", "yrc", "krc"];
pub const DEFAULT_LOCAL_LYRIC_FORMAT_ORDER: [&str; 6] = LOCAL_LYRIC_FILE_FORMATS;

fn is_local_lyric_file_format(value: &str) -> bool { LOCAL_LYRIC_FILE_FORMATS.contains(&value) }

pub fn normalize_local_lyric_format_order(value: Option<&Value>) -> Vec<&'static str> {
    let mut order = Vec::new();
    if let Some(items) = value.and_then(Value::as_array) {
        for format in items.iter().filter_map(Value::as_str) {
            if is_local_lyric_file_format(format) && !order.contains(&format) {
                order.push(LOCAL_LYRIC_FILE_FORMATS.iter().copied().find(|known| *known == format).unwrap());
            }
        }
    }
    for format in DEFAULT_LOCAL_LYRIC_FORMAT_ORDER {
        if !order.contains(&format) { order.push(format); }
    }
    order
}

pub fn is_same_local_lyric_format_order(left: &[&str], right: &[&str]) -> bool {
    left.len() == right.len() && left.iter().zip(right).all(|(left, right)| left == right)
}

pub fn get_local_lyric_file_priority(file_name: &str, order: &[&str]) -> f64 {
    let extension = file_name.rsplit('.').next().unwrap_or("").to_lowercase();
    if extension == "fia" { return -1.0; }
    if is_local_lyric_file_format(&extension) {
        order.iter().position(|format| *format == extension).map(|index| index as f64).unwrap_or(9_007_199_254_740_991.0)
    } else {
        9_007_199_254_740_991.0
    }
}
