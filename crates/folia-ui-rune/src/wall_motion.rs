//! Wall motion + reveal + flip scheduling — line-by-line ports of upstream
//! `src/components/wall/{startTile,revealRect,wallPanMotion,flipPlan,wallDoubleClick}.ts`.
//! `titleLayoutWidth` is N/A: it reads the live CSS cascade (DOM computed
//! styles) to predict a title column — the rune layout knows its own insets
//! directly, so there is nothing to port.

use crate::lattice_wall::{get_pitch, overlaps, Bounds, Metrics, SLOTS_PER_BLOCK};
use crate::wall_fixed::{get_block_capacity, get_block_reserved_mask, WallSlot};

// ---------------------------------------------------------------------------
// startTile.ts — the infinite wall's wrap offset: the tile the user clicked
// shows item 0; flipping to a finite mode and back restores the same wall.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WrapPeriod {
    pub blocks_per_row: i32,
    pub block_rows: i32,
    pub per_block: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotAddress {
    pub column: i32,
    pub row: i32,
    pub slot_index: usize,
}

fn mod_floor(value: i64, size: i64) -> i64 {
    ((value % size) + size) % size
}

/// `getWrapPeriod` — getLatticeGeometry for its block counts only.
pub fn get_wrap_period(item_count: usize, reserved_per_block: i32) -> WrapPeriod {
    let per_block = get_block_capacity(reserved_per_block);
    let blocks = ((item_count + per_block - 1) / per_block).max(1);
    let geometry = crate::lattice_wall::get_lattice_geometry(
        blocks * SLOTS_PER_BLOCK,
        Metrics { cell_size: 1.0, gap: 0.0 },
    );
    WrapPeriod { blocks_per_row: geometry.blocks_per_row, block_rows: geometry.block_rows, per_block }
}

/// `getWrapIndex` — position of a slot in the repeating sequence before
/// the wrap offset; None for a reserved slot or an empty layer.
pub fn get_wrap_index(slot: SlotAddress, item_count: usize, reserved_per_block: i32) -> Option<usize> {
    if item_count == 0 {
        return None;
    }
    let mask = get_block_reserved_mask(slot.column, slot.row, reserved_per_block);
    if mask[slot.slot_index] {
        return None;
    }
    let mut within = 0usize;
    for index in 0..slot.slot_index {
        if !mask[index] {
            within += 1;
        }
    }
    let period = get_wrap_period(item_count, reserved_per_block);
    let block_in_period = mod_floor(slot.row as i64, period.block_rows as i64) * period.blocks_per_row as i64
        + mod_floor(slot.column as i64, period.blocks_per_row as i64);
    Some(((block_in_period * period.per_block as i64 + within as i64) % item_count as i64) as usize)
}

/// `getStartWrapOffset` — offset that makes `start_slot` show item 0.
pub fn get_start_wrap_offset(start_slot: Option<SlotAddress>, item_count: usize, reserved_per_block: i32) -> usize {
    let Some(slot) = start_slot else { return 0 };
    match get_wrap_index(slot, item_count, reserved_per_block) {
        None => 0,
        Some(index) => mod_floor(-(index as i64), item_count as i64) as usize,
    }
}

/// `getInfiniteSlotItem` — item index an infinite-mode slot shows.
pub fn get_infinite_slot_item(
    slot: SlotAddress,
    item_count: usize,
    wrap_offset: usize,
    reserved_per_block: i32,
) -> Option<usize> {
    get_wrap_index(slot, item_count, reserved_per_block)
        .map(|index| ((index + wrap_offset) % item_count) as usize)
}

// ---------------------------------------------------------------------------
// revealRect.ts — smallest camera move that brings a world rect fully on
// screen while keeping an open split on screen when both fit.
// ---------------------------------------------------------------------------

pub const REVEAL_PAD: f64 = 24.0;

fn clampf(value: f64, min: f64, max: f64) -> f64 {
    value.max(min).min(max)
}

/// `resolveRevealCenter` — view centre after the minimal move.
#[allow(clippy::too_many_arguments)]
pub fn resolve_reveal_center(
    rect: (f64, f64, f64, f64),
    center: (f64, f64),
    view: &crate::wall_fixed::WallView,
    metrics: Metrics,
    anchor_x: Option<f64>,
    anchor_y: Option<f64>,
    seam_width: f64,
    pad: f64,
    bottom_inset: f64,
    centered: bool,
) -> (f64, f64) {
    let line_x = crate::wall_fixed::get_view_line_x(view);
    let scale = view.scale;
    let has_seam = anchor_x.is_some() && seam_width > 1.0;
    let offsets = if has_seam {
        crate::wall_fixed::get_seam_split_offsets(seam_width, scale, metrics)
    } else {
        (0.0, 0.0)
    };
    let (rx, ry, rw, rh) = rect;
    let rect_center_x = rx + rw / 2.0;
    let offset = if anchor_x.is_some() && rect_center_x < anchor_x.unwrap() { offsets.0 } else { offsets.1 };

    let fit_low = rx + rw - (view.width - pad - line_x - offset) / scale;
    let fit_high = rx - (pad - line_x - offset) / scale;
    let want_x = if centered {
        rect_center_x - (view.width / 2.0 - line_x - offset) / scale
    } else {
        center.0
    };
    let x;
    if has_seam {
        let need = seam_width / 2.0 + crate::wall_fixed::SEAM_EDGE_MARGIN;
        let anchor = anchor_x.unwrap();
        let seam_low = anchor - (view.width - need - line_x) / scale;
        let seam_high = anchor + (line_x - need) / scale;
        let low = fit_low.max(seam_low);
        let high = fit_high.min(seam_high);
        x = if low <= high {
            clampf(want_x, low, high)
        } else {
            clampf(want_x, fit_low.min(fit_high), fit_low.max(fit_high))
        };
    } else {
        x = clampf(want_x, fit_low.min(fit_high), fit_low.max(fit_high));
    }

    // Row split: the rect's half is pushed up or down.
    let has_row_seam = anchor_y.is_some() && seam_width > 1.0;
    let row_offsets = if has_row_seam {
        crate::wall_fixed::get_seam_split_offsets(seam_width, scale, metrics)
    } else {
        (0.0, 0.0)
    };
    let rect_center_y = ry + rh / 2.0;
    let offset_y = if anchor_y.is_some() && rect_center_y < anchor_y.unwrap() { row_offsets.0 } else { row_offsets.1 };
    let half = view.height / 2.0;
    let y_low = ry + rh - (half - bottom_inset - offset_y) / scale;
    let y_high = ry - (pad - half - offset_y) / scale;
    let want_y = if centered {
        rect_center_y - ((pad + view.height - bottom_inset) / 2.0 - half - offset_y) / scale
    } else {
        center.1
    };
    let y;
    if has_row_seam {
        let need = seam_width / 2.0 + crate::wall_fixed::SEAM_EDGE_MARGIN;
        let anchor = anchor_y.unwrap();
        let seam_low = anchor - (view.height - need - half) / scale;
        let seam_high = anchor + (half - need) / scale;
        let low = y_low.max(seam_low);
        let high = y_high.min(seam_high);
        y = if low <= high {
            clampf(want_y, low, high)
        } else if y_low <= y_high {
            clampf(want_y, y_low, y_high)
        } else {
            rect_center_y
        };
    } else if y_low <= y_high {
        y = clampf(want_y, y_low, y_high);
    } else {
        y = rect_center_y;
    }
    (x, y)
}

// ---------------------------------------------------------------------------
// wallPanMotion.ts — pan inertia + wheel classification/smoothing.
// ---------------------------------------------------------------------------

/// `WALL_PAN_INERTIA` — drag-release inertia (framer `inertia`).
pub mod pan_inertia {
    pub const MIN_SPEED: f64 = 40.0;
    pub const MAX_SPEED: f64 = 4000.0;
    pub const POWER: f64 = 0.3;
    pub const TIME_CONSTANT: f64 = 280.0;
    pub const REST_DELTA: f64 = 0.5;
    pub const STALE_RELEASE_MS: f64 = 80.0;
}

/// `WALL_WHEEL_SMOOTHING` — wheel smoothing and discrimination parameters.
pub mod wheel_smoothing {
    pub const TIME_CONSTANT_MS: f64 = 80.0;
    pub const REST_DISTANCE_PX: f64 = 0.5;
    pub const MAX_FRAME_MS: f64 = 50.0;
    pub const LINE_HEIGHT_PX: f64 = 16.0;
    pub const MIN_NOTCH_PX: f64 = 50.0;
    pub const GESTURE_GAP_MS: f64 = 120.0;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelSource {
    Wheel,
    Trackpad,
}

/// `createWallWheelClassifier` — wheel-source discriminator with one
/// gesture of memory. Stateful: feed every wheel event in order.
pub struct WheelClassifier {
    last_time: f64,
    gesture: Option<WheelSource>,
}

impl Default for WheelClassifier {
    fn default() -> Self {
        Self::new()
    }
}

impl WheelClassifier {
    pub fn new() -> Self {
        Self { last_time: f64::NEG_INFINITY, gesture: None }
    }

    /// delta_mode: 0 pixel, 1 line, 2 page (DOM WheelEvent.deltaMode).
    pub fn classify(&mut self, delta_mode: u32, delta_x: f64, delta_y: f64, time_stamp: f64) -> WheelSource {
        let same_gesture = time_stamp - self.last_time <= wheel_smoothing::GESTURE_GAP_MS;
        self.last_time = time_stamp;
        if !same_gesture {
            self.gesture = None;
        }
        if delta_mode != 0 {
            self.gesture = Some(WheelSource::Wheel);
            return WheelSource::Wheel;
        }
        let x = delta_x.abs();
        let y = delta_y.abs();
        let single_axis = (x == 0.0) != (y == 0.0);
        if !single_axis || x.max(y) < wheel_smoothing::MIN_NOTCH_PX || self.gesture == Some(WheelSource::Trackpad) {
            self.gesture = Some(WheelSource::Trackpad);
            return WheelSource::Trackpad;
        }
        self.gesture = Some(WheelSource::Wheel);
        WheelSource::Wheel
    }
}

/// `wallWheelDelta` — camera displacement for one wheel event; Shift +
/// vertical wheel goes horizontal.
pub fn wall_wheel_delta(delta_mode: u32, delta_x: f64, delta_y: f64, shift_key: bool, viewport_height: f64) -> (f64, f64) {
    let unit = if delta_mode == 1 {
        wheel_smoothing::LINE_HEIGHT_PX
    } else if delta_mode == 2 {
        viewport_height
    } else {
        1.0
    };
    let horizontal_from_shift = shift_key && delta_x == 0.0;
    (
        (if horizontal_from_shift { delta_y } else { delta_x }) * unit,
        (if horizontal_from_shift { 0.0 } else { delta_y }) * unit,
    )
}

/// `stepWallWheel` — one smoothing frame: exponential approach, snapping
/// the remainder below rest distance. Returns (step, pending_after).
pub fn step_wall_wheel(pending: (f64, f64), dt_ms: f64) -> ((f64, f64), (f64, f64)) {
    let dt = dt_ms.max(0.0).min(wheel_smoothing::MAX_FRAME_MS);
    let factor = 1.0 - (-dt / wheel_smoothing::TIME_CONSTANT_MS).exp();
    let mut step = (pending.0 * factor, pending.1 * factor);
    let after = (pending.0 - step.0, pending.1 - step.1);
    if after.0.hypot(after.1) < wheel_smoothing::REST_DISTANCE_PX {
        step = pending;
        return (step, (0.0, 0.0));
    }
    (step, after)
}

// ---------------------------------------------------------------------------
// flipPlan.ts — split-flap schedule for one content change.
// ---------------------------------------------------------------------------

pub const FLIP_DURATION_MS: f64 = 360.0;
pub const FLIP_STAGGER_MS_PER_CELL: f64 = 18.0;
pub const FLIP_MAX_DELAY_MS: f64 = 420.0;
pub const FLIP_MAX_TILES: usize = crate::lattice_wall::MAX_RENDERED_INSTANCES;

/// `FlipOrigin` — where the wave starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FlipOrigin {
    Point { x: f64, y: f64 },
    SeamEdgesX { x: f64 },
    SeamEdgesY { y: f64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct FlipStep {
    pub key: String,
    pub to: Option<String>,
    pub delay: f64,
    /// Turn away from the origin: -1 for tiles left of it, 1 otherwise.
    pub direction: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FlipPlan {
    pub flips: Vec<FlipStep>,
    pub swaps: Vec<(String, Option<String>)>,
    pub unchanged: usize,
    pub duration_ms: f64,
}

fn distance_from_origin(slot: &WallSlot, origin: FlipOrigin) -> f64 {
    match origin {
        FlipOrigin::Point { x, y } => ((slot.center_x - x).powi(2) + (slot.center_y - y).powi(2)).sqrt(),
        FlipOrigin::SeamEdgesX { x } => (slot.center_x - x).abs(),
        FlipOrigin::SeamEdgesY { y } => (slot.center_y - y).abs(),
    }
}

fn direction_from_origin(slot: &WallSlot, origin: FlipOrigin) -> i32 {
    match origin {
        FlipOrigin::Point { x, .. } | FlipOrigin::SeamEdgesX { x } => {
            if slot.center_x < x {
                -1
            } else {
                1
            }
        }
        FlipOrigin::SeamEdgesY { .. } => 1,
    }
}

/// `getFlipDelay`.
pub fn get_flip_delay(distance: f64, metrics: Metrics) -> f64 {
    ((distance / get_pitch(metrics)) * FLIP_STAGGER_MS_PER_CELL).min(FLIP_MAX_DELAY_MS)
}

/// `planFlip` — builds the flip schedule: nearest changed slots flip
/// first, budget keeps the nearest maxTiles, everything else swaps.
pub fn plan_flip(
    changes: &[(WallSlot, Option<String>, Option<String>)],
    origin: FlipOrigin,
    visible: Bounds,
    metrics: Metrics,
    max_tiles: usize,
) -> FlipPlan {
    let mut candidates: Vec<(&(WallSlot, Option<String>, Option<String>), f64)> = Vec::new();
    let mut swaps: Vec<(String, Option<String>)> = Vec::new();
    let mut unchanged = 0usize;

    for change in changes {
        let (slot, from, to) = change;
        if from == to {
            unchanged += 1;
            continue;
        }
        let slot_bounds = Bounds {
            left: slot.x,
            right: slot.x + slot.width,
            top: slot.y,
            bottom: slot.y + slot.height,
        };
        if overlaps(slot_bounds, visible) {
            candidates.push((change, distance_from_origin(slot, origin)));
        } else {
            swaps.push((slot.key.clone(), to.clone()));
        }
    }

    candidates.sort_by(|first, second| first.1.partial_cmp(&second.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut flips: Vec<FlipStep> = Vec::new();
    let mut max_delay = 0.0f64;
    for (index, (change, distance)) in candidates.iter().enumerate() {
        let (slot, _, to) = change;
        if index >= max_tiles {
            swaps.push((slot.key.clone(), to.clone()));
            continue;
        }
        let delay = get_flip_delay(*distance, metrics);
        max_delay = max_delay.max(delay);
        flips.push(FlipStep {
            key: slot.key.clone(),
            to: to.clone(),
            delay,
            direction: direction_from_origin(slot, origin),
        });
    }

    FlipPlan {
        duration_ms: if flips.is_empty() { 0.0 } else { max_delay + FLIP_DURATION_MS },
        flips,
        swaps,
        unchanged,
    }
}

// ---------------------------------------------------------------------------
// wallDoubleClick.ts — which card a double click belongs to (#834): the
// first click moves the wall, so a double click only acts when its first
// click landed on the same card showing the same item.
// ---------------------------------------------------------------------------

/// Stateful double-click tracker (the upstream module singleton, instanced
/// per wall in the port).
pub struct DoubleClickTracker {
    first_press_key: Option<String>,
}

impl Default for DoubleClickTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl DoubleClickTracker {
    pub fn new() -> Self {
        Self { first_press_key: None }
    }

    /// `noteWallPress` — detail is the click count (1 = first click).
    pub fn note_press(&mut self, detail: u32, card_key: &str) {
        if detail == 1 {
            self.first_press_key = Some(card_key.to_owned());
        }
    }

    /// `isWallDoubleClickOn`.
    pub fn is_double_click_on(&self, card_key: &str) -> bool {
        self.first_press_key.as_deref() == Some(card_key)
    }
}
