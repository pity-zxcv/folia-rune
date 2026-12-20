//! The fixed-world wall geometry — line-by-line port of upstream
//! `src/components/wall/{wallSlots,rankSlots,blockReservedSlots,wallView,seamPlan,finiteWall}.ts`.
//! Unlike the Lattice queue wall there is no repeating cell here; the block
//! field itself never wraps. Behaviour pinned by the `wall_fixed_fixture`
//! test against upstream-computed JSON.

use crate::lattice_wall::{get_block_reflow, get_block_template, get_pitch, overlaps, Bounds, Metrics, Slot, SLOTS_PER_BLOCK};

// ---------------------------------------------------------------------------
// blockReservedSlots.ts — structural slots held back from content, k per
// block, seeded apart from the template orientation hash.
// ---------------------------------------------------------------------------

pub const MIN_RESERVED_PER_BLOCK: i32 = 0;
pub const MAX_RESERVED_PER_BLOCK: i32 = 6;

/// `clampReservedPerBlock` — integer in [0, 6]; NaN/infinite counts as none.
pub fn clamp_reserved_per_block(count: f64) -> i32 {
    if !count.is_finite() {
        return MIN_RESERVED_PER_BLOCK;
    }
    count.round().max(MIN_RESERVED_PER_BLOCK as f64).min(MAX_RESERVED_PER_BLOCK as f64) as i32
}

fn hash_block(column: i32, row: i32) -> u32 {
    let mut value: i32 = column
        .wrapping_mul(0x27d4eb2du32 as i32)
        ^ row.wrapping_mul(0x165667b1u32 as i32)
        ^ (0x5bd1e995u32 as i32);
    value = (value ^ ((value as u32) >> 15) as i32).wrapping_mul(0x85ebca6bu32 as i32);
    value = (value ^ ((value as u32) >> 13) as i32).wrapping_mul(0xc2b2ae35u32 as i32);
    let uv = value as u32;
    uv ^ (uv >> 16)
}

/// mulberry32 — tiny deterministic PRNG, verbatim.
struct Mulberry {
    state: i32,
}

impl Mulberry {
    fn new(seed: u32) -> Self {
        Self { state: seed as i32 }
    }
    fn next(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b79f5u32 as i32);
        let mut t = (self.state ^ ((self.state as u32) >> 15) as i32).wrapping_mul(1i32 | self.state);
        t = (t.wrapping_add((t ^ ((t as u32) >> 7) as i32).wrapping_mul(61i32 | t))) ^ t;
        (((t ^ ((t as u32) >> 14) as i32) as u32) as f64) / 4294967296.0
    }
}

/// `getBlockSlotShuffle` — the block's fixed slot shuffle; reserved slots
/// are a prefix of it.
pub fn get_block_slot_shuffle(column: i32, row: i32) -> [usize; 12] {
    let mut order: [usize; 12] = std::array::from_fn(|index| index);
    let mut random = Mulberry::new(hash_block(column, row));
    for index in (1..order.len()).rev() {
        let swap = (random.next() * (index + 1) as f64).floor() as usize;
        order.swap(index, swap);
    }
    order
}

/// `blockReservedSlots` — slot indices held back in this block, in shuffle
/// order.
pub fn block_reserved_slots(column: i32, row: i32, count: i32) -> Vec<usize> {
    let shuffle = get_block_slot_shuffle(column, row);
    shuffle[..clamp_reserved_per_block(count as f64) as usize].to_vec()
}

/// `getBlockReservedMask` — per-slot lookup for one block.
pub fn get_block_reserved_mask(column: i32, row: i32, count: i32) -> [bool; 12] {
    let mut mask = [false; 12];
    for slot_index in block_reserved_slots(column, row, count) {
        mask[slot_index] = true;
    }
    mask
}

pub fn is_reserved_slot(column: i32, row: i32, slot_index: usize, count: i32) -> bool {
    block_reserved_slots(column, row, count).contains(&slot_index)
}

/// `getBlockCapacity` — content capacity of one block once k slots are
/// held back.
pub fn get_block_capacity(count: i32) -> usize {
    SLOTS_PER_BLOCK - clamp_reserved_per_block(count as f64) as usize
}

// ---------------------------------------------------------------------------
// wallSlots.ts — fixed-world slots: every block addressed by absolute block
// coordinates keeps its template; a slot is a stable identity content flips
// onto.
// ---------------------------------------------------------------------------

/// `WallSlot` — one slot of the fixed wall.
#[derive(Debug, Clone, PartialEq)]
pub struct WallSlot {
    pub key: String,
    pub column: i32,
    pub row: i32,
    pub slot_index: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub center_x: f64,
    pub center_y: f64,
    pub area: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockRange {
    pub from: i32,
    pub to: i32,
}

pub fn wall_slot_key(column: i32, row: i32, slot_index: usize) -> String {
    format!("{column},{row},{slot_index}")
}

/// `getBlockSize`.
pub fn get_block_size(metrics: Metrics) -> (f64, f64) {
    let pitch = get_pitch(metrics);
    (crate::lattice_wall::BLOCK_COLS as f64 * pitch, crate::lattice_wall::BLOCK_ROWS as f64 * pitch)
}

fn to_wall_slot(column: i32, row: i32, slot_index: usize, rect: Slot, metrics: Metrics) -> WallSlot {
    let pitch = get_pitch(metrics);
    let x = column as f64 * crate::lattice_wall::BLOCK_COLS as f64 * pitch + rect.x as f64 * pitch;
    let y = row as f64 * crate::lattice_wall::BLOCK_ROWS as f64 * pitch + rect.y as f64 * pitch;
    let width = rect.cols as f64 * pitch - metrics.gap;
    let height = rect.rows as f64 * pitch - metrics.gap;
    WallSlot {
        key: wall_slot_key(column, row, slot_index),
        column,
        row,
        slot_index,
        x,
        y,
        width,
        height,
        center_x: x + width / 2.0,
        center_y: y + height / 2.0,
        area: rect.cols * rect.rows,
    }
}

/// `getBlockSlots`.
pub fn get_block_slots(column: i32, row: i32, metrics: Metrics) -> Vec<WallSlot> {
    get_block_template(column, row)
        .iter()
        .enumerate()
        .map(|(slot_index, rect)| to_wall_slot(column, row, slot_index, *rect, metrics))
        .collect()
}

/// `getWallSlot`.
pub fn get_wall_slot(column: i32, row: i32, slot_index: usize, metrics: Metrics) -> Option<WallSlot> {
    if slot_index >= SLOTS_PER_BLOCK {
        return None;
    }
    Some(to_wall_slot(column, row, slot_index, get_block_template(column, row)[slot_index], metrics))
}

/// `parseWallSlotKey`.
pub fn parse_wall_slot_key(key: &str) -> Option<(i32, i32, usize)> {
    let parts: Vec<&str> = key.split(',').collect();
    if parts.len() != 3 {
        return None;
    }
    let column = parts[0].parse::<i32>().ok()?;
    let row = parts[1].parse::<i32>().ok()?;
    let slot_index = parts[2].parse::<usize>().ok()?;
    // Number.isInteger rejects fractions; parse::<i32> does too. But
    // Number("") is 0 — upstream's empty-string edge: split of a valid key
    // never yields empty parts, so reject them here.
    if parts.iter().any(|part| part.is_empty()) {
        return None;
    }
    Some((column, row, slot_index))
}

/// `collectBlockRangeSlots` — every slot of every block in a block
/// rectangle; `to` exclusive, row-major.
pub fn collect_block_range_slots(columns: BlockRange, rows: BlockRange, metrics: Metrics) -> Vec<WallSlot> {
    let mut result = Vec::new();
    for row in rows.from..rows.to {
        for column in columns.from..columns.to {
            result.extend(get_block_slots(column, row, metrics));
        }
    }
    result
}

/// `collectWallSlots` — slots overlapping a world rect, capped.
pub fn collect_wall_slots(bounds: Bounds, metrics: Metrics, limit: usize) -> Vec<WallSlot> {
    let (bw, bh) = get_block_size(metrics);
    let mut result = Vec::new();
    let from_column = (bounds.left / bw).floor() as i32;
    let to_column = (bounds.right / bw).floor() as i32;
    let from_row = (bounds.top / bh).floor() as i32;
    let to_row = (bounds.bottom / bh).floor() as i32;
    for row in from_row..=to_row {
        for column in from_column..=to_column {
            for slot in get_block_slots(column, row, metrics) {
                let slot_bounds = Bounds {
                    left: slot.x,
                    right: slot.x + slot.width,
                    top: slot.y,
                    bottom: slot.y + slot.height,
                };
                if !overlaps(slot_bounds, bounds) {
                    continue;
                }
                result.push(slot);
                if result.len() >= limit {
                    return result;
                }
            }
        }
    }
    result
}

/// `layoutFocusedBlock` — the twelve slots of one block while
/// `focused_slot` is expanded to the 6x6 gear.
pub fn layout_focused_block(column: i32, row: i32, focused_slot: usize, metrics: Metrics) -> Option<Vec<WallSlot>> {
    let reflow = get_block_reflow(column, row, focused_slot)?;
    Some(
        reflow
            .iter()
            .enumerate()
            .map(|(slot_index, rect)| to_wall_slot(column, row, slot_index, *rect, metrics))
            .collect(),
    )
}

// ---------------------------------------------------------------------------
// rankSlots.ts — strict rank order over the world's non-reserved slots.
// ---------------------------------------------------------------------------

pub const RANK_VERTICAL_WEIGHT: f64 = 0.9;
pub const RANK_AREA_WEIGHT: f64 = 0.35;

/// `scoreWallSlot` — lower is better: distance to the origin minus a size
/// bonus.
pub fn score_wall_slot(slot: &WallSlot, origin: (f64, f64), metrics: Metrics) -> f64 {
    (slot.center_x - origin.0).abs()
        + (slot.center_y - origin.1).abs() * RANK_VERTICAL_WEIGHT
        - (slot.area as f64).sqrt() * get_pitch(metrics) * RANK_AREA_WEIGHT
}

/// `withoutReservedSlots` — drops reserved slots, each block's mask once.
pub fn without_reserved_slots(slots: &[WallSlot], reserved_per_block: i32) -> Vec<WallSlot> {
    if reserved_per_block == 0 {
        return slots.to_vec();
    }
    let mut masks: std::collections::HashMap<(i32, i32), [bool; 12]> = std::collections::HashMap::new();
    slots
        .iter()
        .filter(|slot| {
            let mask = masks
                .entry((slot.column, slot.row))
                .or_insert_with(|| get_block_reserved_mask(slot.column, slot.row, reserved_per_block));
            !mask[slot.slot_index]
        })
        .cloned()
        .collect()
}

/// `rankSlots` — strict rank: score order, ties on world position, the
/// start slot pinned to rank 0.
pub fn rank_slots(
    candidates: &[WallSlot],
    origin: (f64, f64),
    metrics: Metrics,
    reserved_per_block: i32,
    start_slot_key: Option<&str>,
) -> Vec<WallSlot> {
    let open = without_reserved_slots(candidates, reserved_per_block);
    let mut scored: Vec<(f64, WallSlot)> = open.iter().map(|slot| (score_wall_slot(slot, origin, metrics), slot.clone())).collect();
    // compareSlots: ties break on world position, never on input order.
    scored.sort_by(|(sa, a), (sb, b)| {
        sa.partial_cmp(sb)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then((a.row - b.row).cmp(&0))
            .then((a.column - b.column).cmp(&0))
            .then((a.slot_index as i64 - b.slot_index as i64).cmp(&0))
    });
    let mut order: Vec<WallSlot> = scored.into_iter().map(|(_, slot)| slot).collect();
    if let Some(key) = start_slot_key {
        if let Some(start_index) = order.iter().position(|slot| slot.key == key) {
            if start_index > 0 {
                let slot = order.remove(start_index);
                order.insert(0, slot);
            }
        }
    }
    order
}

/// `indexRanks` — slot key -> rank.
pub fn index_ranks(order: &[WallSlot]) -> std::collections::HashMap<String, usize> {
    order.iter().enumerate().map(|(rank, slot)| (slot.key.clone(), rank)).collect()
}

// ---------------------------------------------------------------------------
// wallView.ts — viewport <-> world conversions.
// ---------------------------------------------------------------------------

/// `WallView` — viewport size in screen px + scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallView {
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    /// Screen x of the seam's base line; the horizontal middle when None.
    pub line_x: Option<f64>,
}

pub fn get_view_line_x(view: &WallView) -> f64 {
    view.line_x.unwrap_or(view.width / 2.0)
}

/// `viewCenterFromCamera` — camera is `screen = camera + world * scale`.
pub fn view_center_from_camera(camera: (f64, f64, f64), view: &WallView) -> (f64, f64) {
    (
        (get_view_line_x(view) - camera.0) / camera.2,
        (view.height / 2.0 - camera.1) / camera.2,
    )
}

/// `cameraFromViewCenter`.
pub fn camera_from_view_center(center: (f64, f64), view: &WallView) -> (f64, f64, f64) {
    (
        get_view_line_x(view) - center.0 * view.scale,
        view.height / 2.0 - center.1 * view.scale,
        view.scale,
    )
}

/// `getViewWorldBounds` — world rect on screen around a view centre.
pub fn get_view_world_bounds(center: (f64, f64), view: &WallView, seam_width: f64, seam_height: f64, overscan: f64) -> Bounds {
    let line_x = get_view_line_x(view);
    Bounds {
        left: center.0 - (line_x + seam_width) / view.scale - overscan,
        right: center.0 + (view.width - line_x + seam_width) / view.scale + overscan,
        top: center.1 - (view.height / 2.0 + seam_height) / view.scale - overscan,
        bottom: center.1 + (view.height / 2.0 + seam_height) / view.scale + overscan,
    }
}

// ---------------------------------------------------------------------------
// seamPlan.ts — where a split may open and how it reacts to the camera.
// ---------------------------------------------------------------------------

pub const SEAM_EDGE_MARGIN: f64 = 14.0;
pub const SEAM_LINE_DISTANCE_WEIGHT: f64 = 0.15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeamAxis {
    X,
    Y,
}

pub fn get_view_line(view: &WallView, axis: SeamAxis) -> f64 {
    match axis {
        SeamAxis::X => get_view_line_x(view),
        SeamAxis::Y => view.height / 2.0,
    }
}

fn get_view_extent(view: &WallView, axis: SeamAxis) -> f64 {
    match axis {
        SeamAxis::X => view.width,
        SeamAxis::Y => view.height,
    }
}

fn get_block_span(metrics: Metrics, axis: SeamAxis) -> f64 {
    let (w, h) = get_block_size(metrics);
    match axis {
        SeamAxis::X => w,
        SeamAxis::Y => h,
    }
}

/// How far the gap midline stands before a block's leading edge.
fn seam_offset(metrics: Metrics, block_span: f64, axis: SeamAxis) -> f64 {
    (block_span - get_block_span(metrics, axis) + metrics.gap) / 2.0
}

fn seam_boundary(index: i32, metrics: Metrics, block_span: f64, axis: SeamAxis) -> f64 {
    index as f64 * block_span - seam_offset(metrics, block_span, axis)
}

fn nearest_seam_boundary(at: f64, metrics: Metrics, block_span: f64, axis: SeamAxis) -> f64 {
    seam_boundary(((at + seam_offset(metrics, block_span, axis)) / block_span).round() as i32, metrics, block_span, axis)
}

/// `getSeamBoundaryX`.
pub fn get_seam_boundary_x(column: i32, metrics: Metrics, block_width: Option<f64>) -> f64 {
    seam_boundary(column, metrics, block_width.unwrap_or_else(|| get_block_size(metrics).0), SeamAxis::X)
}

pub fn nearest_seam_boundary_x(x: f64, metrics: Metrics, block_width: Option<f64>) -> f64 {
    nearest_seam_boundary(x, metrics, block_width.unwrap_or_else(|| get_block_size(metrics).0), SeamAxis::X)
}

pub fn is_seam_boundary_x(x: f64, metrics: Metrics) -> bool {
    (nearest_seam_boundary_x(x, metrics, None) - x).abs() < 1e-6
}

pub fn get_seam_boundary_y(row: i32, metrics: Metrics, block_height: Option<f64>) -> f64 {
    seam_boundary(row, metrics, block_height.unwrap_or_else(|| get_block_size(metrics).1), SeamAxis::Y)
}

pub fn nearest_seam_boundary_y(y: f64, metrics: Metrics, block_height: Option<f64>) -> f64 {
    nearest_seam_boundary(y, metrics, block_height.unwrap_or_else(|| get_block_size(metrics).1), SeamAxis::Y)
}

struct AxisPlanInput {
    camera: f64,
    open_width: f64,
    view: WallView,
    metrics: Metrics,
    block_span: f64,
    prefer: Option<f64>,
    edge: f64,
    axis: SeamAxis,
}

fn plan_on_axis(input: &AxisPlanInput) -> (f64, f64, f64) {
    let line = get_view_line(&input.view, input.axis);
    let extent = get_view_extent(&input.view, input.axis);
    let need = input.open_width / 2.0 + input.edge;
    let base = ((input.camera + input.metrics.gap / 2.0) / input.block_span).round() as i32;
    let candidates: Vec<f64> = match input.prefer {
        Some(prefer) => vec![prefer],
        None => [base - 1, base, base + 1]
            .iter()
            .map(|index| seam_boundary(*index, input.metrics, input.block_span, input.axis))
            .collect(),
    };
    let mut best: Option<(f64, f64, f64)> = None;
    let mut best_score = f64::INFINITY;
    for at in candidates {
        let screen = line + (at - input.camera) * input.view.scale;
        let fit = need.max((extent - need).min(screen));
        let next_camera = at - (fit - line) / input.view.scale;
        let shift = (next_camera - input.camera).abs() * input.view.scale;
        let score = shift + (fit - line).abs() * SEAM_LINE_DISTANCE_WEIGHT;
        if best.is_none() || score < best_score {
            best = Some((at, next_camera, shift));
            best_score = score;
        }
    }
    best.expect("at least one candidate")
}

/// `blockSeamPlan` — picks the boundary for a split, scored by
/// shift + weight × distance from the base line.
pub fn block_seam_plan(
    camera_x: f64,
    open_width: f64,
    view: WallView,
    metrics: Metrics,
    block_width: Option<f64>,
    prefer_x: Option<f64>,
    edge: Option<f64>,
) -> (f64, f64, f64) {
    plan_on_axis(&AxisPlanInput {
        camera: camera_x,
        open_width,
        view,
        metrics,
        block_span: block_width.unwrap_or_else(|| get_block_size(metrics).0),
        prefer: prefer_x,
        edge: edge.unwrap_or(SEAM_EDGE_MARGIN),
        axis: SeamAxis::X,
    })
}

/// `blockSeamPlanY` — for a split between two block rows.
pub fn block_seam_plan_y(
    camera_y: f64,
    open_width: f64,
    view: WallView,
    metrics: Metrics,
    block_height: Option<f64>,
    prefer_y: Option<f64>,
    edge: Option<f64>,
) -> (f64, f64, f64) {
    plan_on_axis(&AxisPlanInput {
        camera: camera_y,
        open_width,
        view,
        metrics,
        block_span: block_height.unwrap_or_else(|| get_block_size(metrics).1),
        prefer: prefer_y,
        edge: edge.unwrap_or(SEAM_EDGE_MARGIN),
        axis: SeamAxis::Y,
    })
}

/// `getSeamGeometry` — follow coupling: the split sits on its world anchor
/// and narrows near the viewport edges.
fn geometry_on_axis(anchor: f64, camera: f64, open_width: f64, view: &WallView, edge: f64, axis: SeamAxis) -> (f64, f64, bool, bool) {
    let line = get_view_line(view, axis);
    let screen = line + (anchor - camera) * view.scale;
    let room = screen.min(get_view_extent(view, axis) - screen) - edge;
    let width = open_width.min(room * 2.0).max(0.0);
    (screen, width, open_width > 1.0 && width < 2.0, screen < line)
}

/// Returns (screen_x, width, collapsed, side) with side true = left/top.
pub fn get_seam_geometry(anchor_x: f64, camera_x: f64, open_width: f64, view: &WallView, edge: Option<f64>) -> (f64, f64, bool, bool) {
    geometry_on_axis(anchor_x, camera_x, open_width, view, edge.unwrap_or(SEAM_EDGE_MARGIN), SeamAxis::X)
}

pub fn get_seam_geometry_y(anchor_y: f64, camera_y: f64, open_width: f64, view: &WallView, edge: Option<f64>) -> (f64, f64, bool, bool) {
    geometry_on_axis(anchor_y, camera_y, open_width, view, edge.unwrap_or(SEAM_EDGE_MARGIN), SeamAxis::Y)
}

fn camera_span_on_axis(anchor: f64, open_width: f64, view: &WallView, edge: f64, axis: SeamAxis) -> (f64, f64) {
    let line = get_view_line(view, axis);
    let extent = get_view_extent(view, axis);
    let need = open_width / 2.0 + edge;
    let min = anchor - (extent - need - line) / view.scale;
    let max = anchor + (line - need) / view.scale;
    if min <= max {
        return (min, max);
    }
    // Wider than the viewport: the only sensible spot is centred.
    let centred = anchor - (extent / 2.0 - line) / view.scale;
    (centred, centred)
}

/// `getSeamCameraSpan` — camera x range that keeps the whole opening on
/// screen.
pub fn get_seam_camera_span(anchor_x: f64, open_width: f64, view: &WallView, edge: Option<f64>) -> (f64, f64) {
    camera_span_on_axis(anchor_x, open_width, view, edge.unwrap_or(SEAM_EDGE_MARGIN), SeamAxis::X)
}

pub fn get_seam_camera_span_y(anchor_y: f64, open_width: f64, view: &WallView, edge: Option<f64>) -> (f64, f64) {
    camera_span_on_axis(anchor_y, open_width, view, edge.unwrap_or(SEAM_EDGE_MARGIN), SeamAxis::Y)
}

/// `getSeamSplitOffsets` — screen-px offsets for the two halves.
pub fn get_seam_split_offsets(width: f64, scale: f64, metrics: Metrics) -> (f64, f64) {
    let pad = (metrics.gap / 2.0) * scale * (width / 16.0).min(1.0);
    (-width / 2.0 - pad, width / 2.0 + pad)
}

// ---------------------------------------------------------------------------
// finiteWall.ts — the finite wall: no wrapping, every item at most once.
// ---------------------------------------------------------------------------

/// `getFiniteWallBlocks` — block rectangle of the finite world:
/// content-sized around the origin, grown to cover the screen.
pub fn get_finite_wall_blocks(
    item_count: usize,
    reserved_per_block: i32,
    metrics: Metrics,
    view: &WallView,
    origin: (f64, f64),
    view_center: Option<(f64, f64)>,
) -> (BlockRange, BlockRange, Bounds, usize) {
    let per_block = get_block_capacity(reserved_per_block);
    let blocks = ((item_count + per_block - 1) / per_block).max(1);
    let geometry = crate::lattice_wall::get_lattice_geometry(blocks * SLOTS_PER_BLOCK, metrics);
    let (bw, bh) = get_block_size(metrics);

    let screen = get_view_world_bounds(view_center.unwrap_or(origin), view, 0.0, 0.0, 0.0);
    let screen_columns = BlockRange {
        from: (screen.left / bw).floor() as i32,
        to: (screen.right / bw).floor() as i32 + 1,
    };
    let screen_rows = BlockRange {
        from: (screen.top / bh).floor() as i32,
        to: (screen.bottom / bh).floor() as i32 + 1,
    };
    let centred = |center: f64, count: i32| -> BlockRange {
        let from = (center - count as f64 / 2.0).round() as i32;
        BlockRange { from, to: from + count }
    };
    let union = |first: BlockRange, second: BlockRange| -> BlockRange {
        BlockRange { from: first.from.min(second.from), to: first.to.max(second.to) }
    };
    let columns = union(centred(origin.0 / bw, geometry.blocks_per_row), screen_columns);
    let rows = union(centred(origin.1 / bh, geometry.block_rows), screen_rows);

    (
        columns,
        rows,
        Bounds {
            left: columns.from as f64 * bw,
            right: columns.to as f64 * bw - metrics.gap,
            top: rows.from as f64 * bh,
            bottom: rows.to as f64 * bh - metrics.gap,
        },
        ((columns.to - columns.from) * (rows.to - rows.from)) as usize * per_block,
    )
}

/// `planFiniteWall` — strict rank order over the world's slots.
pub fn plan_finite_wall(
    item_count: usize,
    reserved_per_block: i32,
    metrics: Metrics,
    view: &WallView,
    origin: (f64, f64),
    start_slot_key: Option<&str>,
    view_center: Option<(f64, f64)>,
) -> (BlockRange, BlockRange, Bounds, usize, Vec<WallSlot>, std::collections::HashMap<String, usize>) {
    let (columns, rows, bounds, capacity) =
        get_finite_wall_blocks(item_count, reserved_per_block, metrics, view, origin, view_center);
    let order = rank_slots(
        &collect_block_range_slots(columns, rows, metrics),
        origin,
        metrics,
        reserved_per_block,
        start_slot_key,
    );
    let ranks = index_ranks(&order);
    (columns, rows, bounds, capacity, order, ranks)
}

/// `getRankedContentBounds` — bounding rect of the first `count` ranks.
pub fn get_ranked_content_bounds(order: &[WallSlot], count: usize) -> Option<Bounds> {
    let used: Vec<&WallSlot> = order.iter().take(count).collect();
    if used.is_empty() {
        return None;
    }
    Some(Bounds {
        left: used.iter().map(|slot| slot.x).fold(f64::INFINITY, f64::min),
        right: used.iter().map(|slot| slot.x + slot.width).fold(f64::NEG_INFINITY, f64::max),
        top: used.iter().map(|slot| slot.y).fold(f64::INFINITY, f64::min),
        bottom: used.iter().map(|slot| slot.y + slot.height).fold(f64::NEG_INFINITY, f64::max),
    })
}

pub const FINITE_CAMERA_PAD: f64 = 60.0;

/// `WallCameraRange` — clamp for a finite layer's view centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraRange {
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
    pub locked_x: bool,
    pub locked_y: bool,
}

/// `getFiniteCameraRange` — the content rect (plus pad) minus the screen
/// on either side of the split, locked onto the anchor when content fits;
/// widened so the anchor point is always reachable.
pub fn get_finite_camera_range(
    content_bounds: Option<Bounds>,
    anchor: (f64, f64),
    view: &WallView,
    seam_width: f64,
    seam_axis: SeamAxis,
    pad: f64,
) -> CameraRange {
    let scale = view.scale;
    let line_x = get_view_line_x(view);
    let across = if seam_axis == SeamAxis::X { seam_width } else { 0.0 };
    let down = if seam_axis == SeamAxis::Y { seam_width } else { 0.0 };
    let left_span = (line_x - across / 2.0) / scale;
    let right_span = (view.width - line_x - across / 2.0) / scale;
    let half_height = (view.height / 2.0 - down / 2.0) / scale;
    let content = content_bounds.unwrap_or(Bounds {
        left: anchor.0,
        right: anchor.0,
        top: anchor.1,
        bottom: anchor.1,
    });

    let mut min_x = content.left + left_span - pad;
    let mut max_x = content.right - right_span + pad;
    let mut min_y = content.top + half_height - pad;
    let mut max_y = content.bottom - half_height + pad;
    let locked_x = min_x > max_x;
    let locked_y = min_y > max_y;
    if locked_x {
        min_x = anchor.0;
        max_x = anchor.0;
    }
    if locked_y {
        min_y = anchor.1;
        max_y = anchor.1;
    }

    let span_x = if seam_axis == SeamAxis::X {
        get_seam_camera_span(anchor.0, seam_width, view, None)
    } else {
        (anchor.0, anchor.0)
    };
    let span_y = if seam_axis == SeamAxis::Y {
        get_seam_camera_span_y(anchor.1, seam_width, view, None)
    } else {
        (anchor.1, anchor.1)
    };
    CameraRange {
        min_x: min_x.min(span_x.0),
        max_x: max_x.max(span_x.1),
        min_y: min_y.min(span_y.0),
        max_y: max_y.max(span_y.1),
        locked_x,
        locked_y,
    }
}

/// `clampToCameraRange` — where a released camera settles.
pub fn clamp_to_camera_range(center: (f64, f64), range: &CameraRange) -> (f64, f64) {
    (
        center.0.max(range.min_x).min(range.max_x),
        center.1.max(range.min_y).min(range.max_y),
    )
}

/// `stepCameraAxis` — full speed inside the range, resisted outside it
/// (rubber band).
pub fn step_camera_axis(value: f64, delta: f64, min: f64, max: f64, resistance: f64) -> f64 {
    let next = value + delta;
    if next < min || next > max {
        value + delta * resistance
    } else {
        next
    }
}
