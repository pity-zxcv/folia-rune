//! `ponderFocus.ts`: when each caption is on screen and what the focus frame does meanwhile.
//! The caption has one fixed place under the picture; the frame is the one outline on the picture
//! marking what the caption is about, traveling from one caption's anchor to the next.

use crate::types::{PonderRect, PonderTimelinePlan};

/// One caption's time on screen.
#[derive(Debug, Clone, PartialEq)]
pub struct PonderCaptionWindow {
    pub id: String,
    pub at_ms: f64,
    /// A caption leaves when its reading time is over, at the latest when the next one starts.
    pub end_ms: f64,
    pub anchor: Option<String>,
    /// The chapter's last caption stays to the end: the next-chapter offer stands beside it.
    pub stays: bool,
}

pub fn caption_windows(plan: &PonderTimelinePlan) -> Vec<PonderCaptionWindow> {
    let mut captions: Vec<_> = plan.entries.iter().filter(|entry| entry.step.is_caption()).collect();
    captions.sort_by(|a, b| a.at_ms.partial_cmp(&b.at_ms).unwrap_or(std::cmp::Ordering::Equal));
    captions
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let next = captions.get(index + 1);
            PonderCaptionWindow {
                id: entry.step.id().to_owned(),
                at_ms: entry.at_ms,
                end_ms: (entry.at_ms + entry.duration_ms).min(next.map_or(f64::INFINITY, |next| next.at_ms)),
                anchor: entry.step.caption_anchor().map(str::to_owned),
                stays: next.is_none(),
            }
        })
        .collect()
}

/// One stop of the focus frame.
#[derive(Debug, Clone, PartialEq)]
pub struct PonderFocusBeat {
    pub anchor: String,
    pub at_ms: f64,
    /// The anchor the frame is on when this stop begins: it travels from there. None: appears here.
    pub from: Option<String>,
    /// When the frame starts to hide. None: the next stop takes over, or the chapter ends with it on.
    pub hide_at_ms: Option<f64>,
}

/// The frame's stops for a chapter: it travels when the next pointing caption follows at once, hides
/// when a caption ends with nothing to go to, stays on with the last one. `has_anchor` says whether
/// an anchor has a rectangle on this stage; a caption whose anchor has none shows no frame.
pub fn focus_beats(windows: &[PonderCaptionWindow], has_anchor: &dyn Fn(&str) -> bool, hide_ms: f64) -> Vec<PonderFocusBeat> {
    let pointed: Vec<_> = windows.iter().filter(|window| window.anchor.as_deref().is_some_and(|anchor| has_anchor(anchor))).collect();
    pointed
        .iter()
        .enumerate()
        .map(|(index, window)| {
            let previous = index.checked_sub(1).and_then(|i| pointed.get(i));
            let next = pointed.get(index + 1);
            let hands_over = next.is_some_and(|next| next.at_ms <= window.end_ms);
            PonderFocusBeat {
                anchor: window.anchor.clone().unwrap_or_default(),
                at_ms: window.at_ms,
                from: previous
                    .filter(|previous| previous.end_ms >= window.at_ms)
                    .and_then(|previous| previous.anchor.clone()),
                hide_at_ms: if hands_over || window.stays { None } else { Some(window.at_ms.max(window.end_ms - hide_ms)) },
            }
        })
        .collect()
}

/// JS `Number.parseFloat`: the longest valid numeric prefix, NaN when none.
fn parse_float_prefix(text: &str) -> f64 {
    let text = text.trim_start();
    let mut end = 0;
    for (index, ch) in text.char_indices() {
        if ch.is_ascii_digit() || matches!(ch, '.' | '+' | '-' | 'e' | 'E') && index > 0 || matches!(ch, '+' | '-') && index == 0 {
            end = index + ch.len_utf8();
        } else {
            break;
        }
    }
    text[..end].parse::<f64>().unwrap_or(f64::NAN)
}

/// How far the frame stands off the thing it marks, px.
const FRAME_PAD_PX: f64 = 5.0;
/// The corner of an anchor whose own radius was not measured or declared, px.
const DEFAULT_RADIUS_PX: f64 = 8.0;

#[derive(Debug, Clone, PartialEq)]
pub struct PonderFocusBox {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub radius: f64,
}

/// The frame around an anchor's rectangle: a little larger, corners grown by the same amount.
/// A percentage radius is a pill or a circle (unbounded, then clamped); a length is taken as it is.
pub fn focus_frame_box(rect: &PonderRect) -> PonderFocusBox {
    let declared = match &rect.radius {
        None => f64::NAN,
        Some(radius) if radius.contains('%') => f64::INFINITY,
        Some(radius) => parse_float_prefix(radius),
    };
    let radius = if declared.is_nan() { DEFAULT_RADIUS_PX } else { declared }.min(rect.width.min(rect.height) / 2.0);
    PonderFocusBox {
        left: rect.left - FRAME_PAD_PX,
        top: rect.top - FRAME_PAD_PX,
        width: rect.width + FRAME_PAD_PX * 2.0,
        height: rect.height + FRAME_PAD_PX * 2.0,
        radius: radius + FRAME_PAD_PX,
    }
}
