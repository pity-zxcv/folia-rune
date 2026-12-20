// Caption windows and focus-frame travel for Ponder chapters.

use crate::PonderRect;
use serde::{Deserialize, Serialize};

pub const FRAME_PAD_PX: f64 = 5.0;
pub const DEFAULT_RADIUS_PX: f64 = 8.0;

#[derive(Clone, Debug, PartialEq)]
pub struct PonderCaptionEntry {
    pub id: String,
    pub at_ms: f64,
    pub duration_ms: f64,
    pub anchor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderCaptionWindow {
    pub id: String,
    pub at_ms: f64,
    pub end_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    pub stays: bool,
}

pub fn caption_windows(entries: &[PonderCaptionEntry]) -> Vec<PonderCaptionWindow> {
    let mut captions = entries.to_vec();
    captions.sort_by(|a, b| a.at_ms.partial_cmp(&b.at_ms).unwrap_or(std::cmp::Ordering::Equal));
    captions
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let next = captions.get(index + 1);
            PonderCaptionWindow {
                id: entry.id.clone(),
                at_ms: entry.at_ms,
                end_ms: (entry.at_ms + entry.duration_ms).min(next.map(|next| next.at_ms).unwrap_or(f64::INFINITY)),
                anchor: entry.anchor.clone(),
                stays: next.is_none(),
            }
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderFocusBeat {
    pub anchor: String,
    pub at_ms: f64,
    pub from: Option<String>,
    pub hide_at_ms: Option<f64>,
}

pub fn focus_beats(
    windows: &[PonderCaptionWindow],
    has_anchor: impl Fn(&str) -> bool,
    hide_ms: f64,
) -> Vec<PonderFocusBeat> {
    let pointed: Vec<&PonderCaptionWindow> =
        windows.iter().filter(|window| window.anchor.as_deref().is_some_and(|anchor| has_anchor(anchor))).collect();
    pointed
        .iter()
        .enumerate()
        .map(|(index, window)| {
            let previous = index.checked_sub(1).and_then(|previous| pointed.get(previous));
            let next = pointed.get(index + 1);
            let hands_over = next.is_some_and(|next| next.at_ms <= window.end_ms);
            PonderFocusBeat {
                anchor: window.anchor.clone().unwrap(),
                at_ms: window.at_ms,
                from: previous
                    .filter(|previous| previous.end_ms >= window.at_ms)
                    .and_then(|previous| previous.anchor.clone()),
                hide_at_ms: if hands_over || window.stays {
                    None
                } else {
                    Some(window.at_ms.max(window.end_ms - hide_ms))
                },
            }
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PonderFocusBox {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub radius: f64,
}

fn parse_float_prefix(value: &str) -> Option<f64> {
    let value = value.trim_start();
    let mut end = 0;
    let bytes = value.as_bytes();
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        end = 1;
    }
    let mut digits = 0;
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
        digits += 1;
    }
    if bytes.get(end) == Some(&b'.') {
        end += 1;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let exponent_mark = end;
        end += 1;
        if matches!(bytes.get(end), Some(b'+' | b'-')) {
            end += 1;
        }
        let exponent_start = end;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
        if end == exponent_start {
            end = exponent_mark;
        }
    }
    value[..end].parse().ok()
}

pub fn focus_frame_box(rect: &PonderRect) -> PonderFocusBox {
    let declared = match rect.radius.as_deref() {
        None => f64::NAN,
        Some(radius) if radius.contains('%') => f64::INFINITY,
        Some(radius) => parse_float_prefix(radius).unwrap_or(f64::NAN),
    };
    let declared = if declared.is_nan() { DEFAULT_RADIUS_PX } else { declared };
    let radius = declared.min(rect.width.min(rect.height) / 2.0);
    PonderFocusBox {
        left: rect.left - FRAME_PAD_PX,
        top: rect.top - FRAME_PAD_PX,
        width: rect.width + FRAME_PAD_PX * 2.0,
        height: rect.height + FRAME_PAD_PX * 2.0,
        radius: radius + FRAME_PAD_PX,
    }
}
