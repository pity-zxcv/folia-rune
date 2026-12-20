// Fit a measured Ponder skeleton into the stage region without losing its relative geometry.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const DEFAULT_GAP_PX: f64 = 24.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PonderRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PonderViewport {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PonderStageChrome {
    pub top: f64,
    pub bottom: f64,
    pub left: Option<f64>,
    pub right: Option<f64>,
}

fn bounds_of(rects: &BTreeMap<String, PonderRect>) -> Option<(f64, f64, f64, f64)> {
    let mut iter = rects.values();
    let first = iter.next()?;
    let mut top = first.top;
    let mut bottom = first.top + first.height;
    let mut left = first.left;
    let mut right = first.left + first.width;
    for rect in iter {
        top = top.min(rect.top);
        bottom = bottom.max(rect.top + rect.height);
        left = left.min(rect.left);
        right = right.max(rect.left + rect.width);
    }
    Some((top, bottom, left, right))
}

/// Uniform scale plus translation into the usable vertical band, exactly upstream `fitRectsToStage`.
pub fn fit_rects_to_stage(
    rects: &BTreeMap<String, PonderRect>,
    viewport: PonderViewport,
    chrome: PonderStageChrome,
    gap: Option<f64>,
) -> BTreeMap<String, PonderRect> {
    let gap = gap.unwrap_or(DEFAULT_GAP_PX);
    let Some((bounds_top, bounds_bottom, bounds_left, bounds_right)) = bounds_of(rects) else {
        return rects.clone();
    };
    let available_top = chrome.top + gap;
    let available_height = viewport.height - chrome.bottom - gap - available_top;
    let content_height = bounds_bottom - bounds_top;
    if available_height <= 0.0 || content_height <= 0.0 {
        return rects.clone();
    }
    let available_left = chrome.left.unwrap_or(0.0) + gap;
    let available_right = viewport.width - chrome.right.unwrap_or(0.0) - gap;
    let available_width = available_right - available_left;
    let content_width = bounds_right - bounds_left;
    let width_scale = if available_width > 0.0 && content_width > 0.0 { available_width / content_width } else { 1.0 };
    let scale = 1.0f64.min(available_height / content_height).min(width_scale);
    let available_bottom = available_top + available_height;
    let center_x = (available_left + available_right) / 2.0;
    let scaled_height = content_height * scale;
    let target_top = if scale < 1.0 {
        available_top + 0.0f64.max((available_height - scaled_height) / 2.0)
    } else {
        bounds_top.max(available_top).min(available_top.max(available_bottom - content_height))
    };
    let scaled_left = center_x + (bounds_left - center_x) * scale;
    let scaled_right = scaled_left + content_width * scale;
    let shift_x = if scaled_left < available_left {
        available_left - scaled_left
    } else if scaled_right > available_right {
        available_right - scaled_right
    } else {
        0.0
    };
    if scale == 1.0 && (target_top - bounds_top).abs() < 0.5 && shift_x.abs() < 0.5 {
        return rects.clone();
    }
    rects
        .iter()
        .map(|(name, rect)| {
            (
                name.clone(),
                PonderRect {
                    left: center_x + (rect.left - center_x) * scale + shift_x,
                    top: target_top + (rect.top - bounds_top) * scale,
                    width: rect.width * scale,
                    height: rect.height * scale,
                    radius: rect.radius.clone(),
                },
            )
        })
        .collect()
}
