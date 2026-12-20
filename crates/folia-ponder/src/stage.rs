//! `ponderStageLayout.ts` and `fitRectsToStage.ts`: where the teaching stage puts its picture, and
//! how a measured skeleton scales + translates into the usable band. Whole-transform, never
//! per-rect avoidance: the skeleton's entire value is positions matching the real interface, and
//! moving pieces one by one would destroy that.

use std::collections::BTreeMap;

use crate::types::PonderRect;

/// The title bar, and the small gap under it.
const TOP_BAND_PX: f64 = 66.0;
/// The transport row, the chapter line, five lines of caption and the key legend.
const BOTTOM_BAND_PX: f64 = 294.0;
/// Free space kept at each side of the screen.
const SIDE_PX: f64 = 24.0;
/// The screen is as wide as this where the window allows, and wider only to keep its shape.
const SCREEN_WIDTH_PX: f64 = 864.0;
/// Width over height of the screen on a tall window.
const SCREEN_ASPECT: f64 = 1.6;
/// The screen never gets lower or narrower than this, whatever the window.
const SCREEN_MIN_HEIGHT_PX: f64 = 160.0;
const SCREEN_MIN_WIDTH_PX: f64 = 320.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PonderStageScreen {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// The screen for a window of this size, centered. `side_gutter` is what something beside the screen
/// (the related-lessons card) takes at each side; the screen stays between the gutters while the
/// window is wide enough.
pub fn ponder_stage_screen(viewport: (f64, f64), side_gutter: f64) -> PonderStageScreen {
    let height = SCREEN_MIN_HEIGHT_PX.max(viewport.1 - TOP_BAND_PX - BOTTOM_BAND_PX);
    let wanted = SCREEN_WIDTH_PX.max(height * SCREEN_ASPECT);
    let widest = viewport.0 - 2.0 * SIDE_PX;
    let room = (viewport.0 - 2.0 * SIDE_PX.max(side_gutter)).max(widest.min(SCREEN_MIN_WIDTH_PX));
    let width = wanted.min(room);
    PonderStageScreen { left: (viewport.0 - width) / 2.0, top: TOP_BAND_PX, width, height }
}

/// Chrome edges eaten out of the stage: title bar and progress rail top/bottom; right for the
/// related-lessons card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FitChrome {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

const DEFAULT_GAP_PX: f64 = 24.0;

fn bounds_of(rects: &BTreeMap<String, PonderRect>) -> Option<(f64, f64, f64, f64)> {
    let mut iter = rects.values();
    let first = iter.next()?;
    let (mut top, mut bottom, mut left, mut right) = (first.top, first.top + first.height, first.left, first.left + first.width);
    for rect in iter {
        top = top.min(rect.top);
        bottom = bottom.max(rect.top + rect.height);
        left = left.min(rect.left);
        right = right.max(rect.left + rect.width);
    }
    Some((top, bottom, left, right))
}

/// Uniform scale + vertical centering into the usable band; horizontal scaling centered on the
/// viewport midline so left-right relations hold. When it fits, it only translates — 1:1 where it
/// can be, because spatial memory transfers best — and the translation is the minimum push into the
/// usable band, not a centering. Returns the input unchanged when nothing would move.
pub fn fit_rects_to_stage(
    rects: &BTreeMap<String, PonderRect>,
    viewport: (f64, f64),
    chrome: FitChrome,
    gap: Option<f64>,
) -> BTreeMap<String, PonderRect> {
    let gap = gap.unwrap_or(DEFAULT_GAP_PX);
    let Some((bounds_top, bounds_bottom, bounds_left, bounds_right)) = bounds_of(rects) else {
        return rects.clone();
    };

    let available_top = chrome.top + gap;
    let available_height = viewport.1 - chrome.bottom - gap - available_top;
    let content_height = bounds_bottom - bounds_top;
    if available_height <= 0.0 || content_height <= 0.0 {
        return rects.clone();
    }

    let available_left = chrome.left + gap;
    let available_right = viewport.0 - chrome.right - gap;
    let available_width = available_right - available_left;
    let content_width = bounds_right - bounds_left;
    let width_scale = if available_width > 0.0 && content_width > 0.0 { available_width / content_width } else { 1.0 };

    // No lower bound on the scale: the usable band is the stage screen, outside it sit the transport
    // and captions, and the picture must not reach out there.
    let scale = 1.0f64.min(available_height / content_height).min(width_scale);
    let available_bottom = available_top + available_height;
    let center_x = (available_left + available_right) / 2.0;

    let scaled_height = content_height * scale;
    let target_top = if scale < 1.0 {
        available_top + (available_height - scaled_height).max(0.0) / 2.0
    } else {
        bounds_top.max(available_top).min((available_bottom - content_height).max(available_top))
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
