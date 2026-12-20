// Ponder teaching-stage screen placement.

use crate::PonderViewport;

pub const TOP_BAND_PX: f64 = 66.0;
pub const BOTTOM_BAND_PX: f64 = 294.0;
pub const SIDE_PX: f64 = 24.0;
pub const SCREEN_WIDTH_PX: f64 = 864.0;
pub const SCREEN_ASPECT: f64 = 1.6;
pub const SCREEN_MIN_HEIGHT_PX: f64 = 160.0;
pub const SCREEN_MIN_WIDTH_PX: f64 = 320.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PonderStageScreen {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

pub fn ponder_stage_screen(viewport: PonderViewport, side_gutter: Option<f64>) -> PonderStageScreen {
    let side_gutter = side_gutter.unwrap_or(0.0);
    let height = SCREEN_MIN_HEIGHT_PX.max(viewport.height - TOP_BAND_PX - BOTTOM_BAND_PX);
    let wanted = SCREEN_WIDTH_PX.max(height * SCREEN_ASPECT);
    let widest = viewport.width - 2.0 * SIDE_PX;
    let room = (viewport.width - 2.0 * SIDE_PX.max(side_gutter)).max(widest.min(SCREEN_MIN_WIDTH_PX));
    let width = wanted.min(room);
    PonderStageScreen { left: (viewport.width - width) / 2.0, top: TOP_BAND_PX, width, height }
}
