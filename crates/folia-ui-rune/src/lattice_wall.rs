//! The queue wall's lattice geometry — line-by-line port of upstream
//! `src/components/wall/layout.ts` + `blockTemplates.ts` (Electron truth).
//! The data tables live in `lattice_wall_data.rs` (mechanical transcription
//! of the upstream-generated fixture capture); behaviour is pinned by the
//! `lattice_wall_fixture` test against upstream-computed JSON.

use crate::lattice_wall_data::{REFLOWS, TEMPLATES};

pub const BLOCK_COLS: i32 = 12;
pub const BLOCK_ROWS: i32 = 8;
pub const SLOTS_PER_BLOCK: usize = 12;
/// `EXPANSION_SPAN` — the only gear with an exact re-cover for every slot.
pub const EXPANSION_SPAN: (i32, i32) = (6, 6);
/// `MAX_RENDERED_INSTANCES` — ceiling on posters built for one viewport.
pub const MAX_RENDERED_INSTANCES: usize = 400;
/// `FIELD_ASPECT` — aspect of the repeating cell; a mild landscape bias
/// keeps the recurrence even.
pub const FIELD_ASPECT: f64 = 2.2;

/// `BlockSlot` — seat of one card inside a 12x8 block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub x: i32,
    pub y: i32,
    pub cols: i32,
    pub rows: i32,
}

/// `WallMetrics` — cell size + gap in world units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub cell_size: f64,
    pub gap: f64,
}

/// `Bounds` — a viewport rectangle in world units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

/// `QueueInstance` — one drawn poster: a song's seat inside one lattice
/// cell plus which copy of the cell this is.
#[derive(Debug, Clone, PartialEq)]
pub struct Instance {
    pub instance_id: String,
    pub queue_index: usize,
    pub cell_slot: usize,
    pub repeat_x: i32,
    pub repeat_y: i32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `LatticeGeometry` — the repeating unit: a rectangle of blocks holding
/// one pass over the queue.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    pub blocks_per_row: i32,
    pub block_rows: i32,
    pub cell_slots: usize,
    pub cell_width: f64,
    pub cell_height: f64,
    pub block_width: f64,
    pub block_height: f64,
}

/// `WallRect` — a rectangle of the wall in world units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn overlaps(first: Bounds, second: Bounds) -> bool {
    first.left < second.right
        && first.right > second.left
        && first.top < second.bottom
        && first.bottom > second.top
}

pub fn get_pitch(metrics: Metrics) -> f64 {
    metrics.cell_size + metrics.gap
}

/// `mixBlockCoords` — integer hash picking the reflection so the field
/// never settles into a visible period. `Math.imul` is i32 wrapping
/// multiplication; `>>>` is the unsigned shift.
fn mix_block_coords(block_column: i32, block_row: i32) -> u32 {
    let mut value: i32 = block_column
        .wrapping_mul(0x9e3779b1u32 as i32)
        ^ block_row.wrapping_mul(0x85ebca6bu32 as i32);
    value = (value ^ ((value as u32) >> 15) as i32).wrapping_mul(0x2c1b3c6du32 as i32);
    let uv = value as u32;
    uv ^ (uv >> 12)
}

/// `getBlockOrientation` — the template steps linearly (+1 across, +2
/// down) so neighbouring blocks never share one, while the reflection
/// comes from the hash.
fn block_orientation(block_column: i32, block_row: i32) -> usize {
    let count = TEMPLATES.len() as i32;
    let template = ((block_column + block_row * 2) % count + count) % count;
    (template as usize) * 4 + (mix_block_coords(block_column, block_row) % 4) as usize
}

fn flip_x(slot: Slot) -> Slot {
    Slot { x: BLOCK_COLS - slot.x - slot.cols, ..slot }
}

fn flip_y(slot: Slot) -> Slot {
    Slot { y: BLOCK_ROWS - slot.y - slot.rows, ..slot }
}

fn orient(mut slots: [Slot; 12], reflection: usize) -> [Slot; 12] {
    // Reflections preserve slot order, so a card keeps its index in every
    // orientation. flipX(flipY(slots)) upstream = apply flipY then flipX.
    for slot in slots.iter_mut() {
        *slot = match reflection {
            0 => *slot,
            1 => flip_x(*slot),
            2 => flip_y(*slot),
            _ => flip_x(flip_y(*slot)),
        };
    }
    slots
}

/// `getBlockTemplate` — the oriented template of one block. Orientation
/// index = template * 4 + reflection, reflection 0 identity, 1 flipX,
/// 2 flipY, 3 flipX∘flipY — the ordering of upstream `REFLECTIONS`.
pub fn get_block_template(block_column: i32, block_row: i32) -> [Slot; 12] {
    let orientation = block_orientation(block_column, block_row);
    orient(TEMPLATES[orientation / 4], orientation % 4)
}

/// `getBlockReflow` — where every card in this block sits while
/// `expanded_slot` is open; None for out-of-range slots.
pub fn get_block_reflow(block_column: i32, block_row: i32, expanded_slot: usize) -> Option<[Slot; 12]> {
    if expanded_slot >= SLOTS_PER_BLOCK {
        return None;
    }
    let orientation = block_orientation(block_column, block_row);
    Some(orient(REFLOWS[orientation / 4][expanded_slot], orientation % 4))
}

/// `getLatticeGeometry`.
pub fn get_lattice_geometry(total_entries: usize, metrics: Metrics) -> Geometry {
    let pitch = get_pitch(metrics);
    let block_width = BLOCK_COLS as f64 * pitch;
    let block_height = BLOCK_ROWS as f64 * pitch;
    // Math.max(1, Math.ceil(Math.max(0, totalEntries) / SLOTS_PER_BLOCK))
    let blocks = ((total_entries + SLOTS_PER_BLOCK - 1) / SLOTS_PER_BLOCK).max(1) as i32;
    let blocks_per_row = if blocks <= 1 {
        1
    } else {
        ((FIELD_ASPECT * blocks as f64 * BLOCK_ROWS as f64 / BLOCK_COLS as f64).sqrt().round() as i32).max(1)
    };
    let block_rows = (blocks + blocks_per_row - 1) / blocks_per_row;
    Geometry {
        blocks_per_row,
        block_rows,
        cell_slots: (blocks_per_row * block_rows) as usize * SLOTS_PER_BLOCK,
        cell_width: blocks_per_row as f64 * block_width,
        cell_height: block_rows as f64 * block_height,
        block_width,
        block_height,
    }
}

fn build_instance(
    geometry: Geometry,
    total_entries: usize,
    absolute_column: i32,
    absolute_row: i32,
    slot_index: usize,
    metrics: Metrics,
) -> Instance {
    // Math.floor for possibly-negative coordinates = div_euclid here since
    // the divisors are positive.
    let repeat_x = absolute_column.div_euclid(geometry.blocks_per_row);
    let repeat_y = absolute_row.div_euclid(geometry.block_rows);
    let local_column = absolute_column - repeat_x * geometry.blocks_per_row;
    let local_row = absolute_row - repeat_y * geometry.block_rows;
    let cell_slot = (local_row * geometry.blocks_per_row + local_column) as usize * SLOTS_PER_BLOCK + slot_index;
    let slot = get_block_template(local_column, local_row)[slot_index];
    let pitch = get_pitch(metrics);
    Instance {
        instance_id: format!("{cell_slot}:{repeat_x}:{repeat_y}"),
        // Cells hold whole blocks, so they seat more posters than the queue
        // has songs. Wrapping fills the remainder.
        queue_index: cell_slot % total_entries,
        cell_slot,
        repeat_x,
        repeat_y,
        x: repeat_x as f64 * geometry.cell_width
            + local_column as f64 * geometry.block_width
            + slot.x as f64 * pitch,
        y: repeat_y as f64 * geometry.cell_height
            + local_row as f64 * geometry.block_height
            + slot.y as f64 * pitch,
        width: slot.cols as f64 * pitch - metrics.gap,
        height: slot.rows as f64 * pitch - metrics.gap,
    }
}

/// `getInstanceBlock` — absolute block coordinates an instance sits in.
pub fn get_instance_block(geometry: Geometry, instance: &Instance) -> (i32, i32, usize) {
    let block_in_cell = instance.cell_slot / SLOTS_PER_BLOCK;
    (
        instance.repeat_x * geometry.blocks_per_row + (block_in_cell as i32 % geometry.blocks_per_row),
        instance.repeat_y * geometry.block_rows + (block_in_cell as i32 / geometry.blocks_per_row),
        instance.cell_slot % SLOTS_PER_BLOCK,
    )
}

/// `locateInstanceAt` — the poster in a given block slot; block
/// coordinates may be negative.
pub fn locate_instance_at(
    geometry: Geometry,
    total_entries: usize,
    absolute_column: i32,
    absolute_row: i32,
    slot_index: usize,
    metrics: Metrics,
) -> Option<Instance> {
    if total_entries == 0 || slot_index >= SLOTS_PER_BLOCK {
        return None;
    }
    Some(build_instance(geometry, total_entries, absolute_column, absolute_row, slot_index, metrics))
}

/// `locateNearestInstance` — copy of one song closest to a world point.
pub fn locate_nearest_instance(
    geometry: Geometry,
    total_entries: usize,
    queue_index: usize,
    point: (f64, f64),
    metrics: Metrics,
) -> Option<Instance> {
    if total_entries == 0 || queue_index >= total_entries {
        return None;
    }
    let mut best: Option<Instance> = None;
    let mut best_distance = f64::INFINITY;
    let mut cell_slot = queue_index;
    while cell_slot < geometry.cell_slots {
        let block_in_cell = cell_slot / SLOTS_PER_BLOCK;
        let local_column = (block_in_cell as i32) % geometry.blocks_per_row;
        let local_row = (block_in_cell as i32) / geometry.blocks_per_row;
        let slot_index = cell_slot % SLOTS_PER_BLOCK;
        let base = build_instance(geometry, total_entries, local_column, local_row, slot_index, metrics);
        let repeat_x = ((point.0 - base.x - base.width / 2.0) / geometry.cell_width).round() as i32;
        let repeat_y = ((point.1 - base.y - base.height / 2.0) / geometry.cell_height).round() as i32;
        let candidate = build_instance(
            geometry,
            total_entries,
            repeat_x * geometry.blocks_per_row + local_column,
            repeat_y * geometry.block_rows + local_row,
            slot_index,
            metrics,
        );
        let dx = candidate.x + candidate.width / 2.0 - point.0;
        let dy = candidate.y + candidate.height / 2.0 - point.1;
        let distance = dx * dx + dy * dy;
        if distance < best_distance {
            best_distance = distance;
            best = Some(candidate);
        }
        cell_slot += total_entries;
    }
    best
}

/// `layoutLattice` — posters intersecting the viewport, cost scaling with
/// what is on screen.
pub fn layout_lattice(
    geometry: Geometry,
    total_entries: usize,
    bounds: Bounds,
    overscan: f64,
    metrics: Metrics,
) -> Vec<Instance> {
    if total_entries == 0 || geometry.block_width <= 0.0 || geometry.block_height <= 0.0 {
        return Vec::new();
    }
    let view = Bounds {
        left: bounds.left - overscan,
        right: bounds.right + overscan,
        top: bounds.top - overscan,
        bottom: bounds.bottom + overscan,
    };
    let from_column = (view.left / geometry.block_width).floor() as i32;
    let to_column = (view.right / geometry.block_width).floor() as i32;
    let from_row = (view.top / geometry.block_height).floor() as i32;
    let to_row = (view.bottom / geometry.block_height).floor() as i32;
    let mut result = Vec::new();
    for row in from_row..=to_row {
        for column in from_column..=to_column {
            for slot_index in 0..SLOTS_PER_BLOCK {
                let instance = build_instance(geometry, total_entries, column, row, slot_index, metrics);
                let ib = Bounds {
                    left: instance.x,
                    right: instance.x + instance.width,
                    top: instance.y,
                    bottom: instance.y + instance.height,
                };
                if !overlaps(ib, view) {
                    continue;
                }
                result.push(instance);
                if result.len() >= MAX_RENDERED_INSTANCES {
                    return result;
                }
            }
        }
    }
    result
}

/// `layoutExpandedBlock` — rects for every card in the block holding
/// `active` while that card is expanded. Keyed by instance id, in slot
/// order (the upstream Map's insertion order).
pub fn layout_expanded_block(
    geometry: Geometry,
    total_entries: usize,
    active: &Instance,
    metrics: Metrics,
) -> Vec<(String, Rect)> {
    let mut result = Vec::new();
    if total_entries == 0 {
        return result;
    }
    let (bcolumn, brow, bslot) = get_instance_block(geometry, active);
    let local_column = bcolumn - active.repeat_x * geometry.blocks_per_row;
    let local_row = brow - active.repeat_y * geometry.block_rows;
    let Some(reflow) = get_block_reflow(local_column, local_row, bslot) else {
        return result;
    };
    let pitch = get_pitch(metrics);
    let origin_x = active.repeat_x as f64 * geometry.cell_width + local_column as f64 * geometry.block_width;
    let origin_y = active.repeat_y as f64 * geometry.cell_height + local_row as f64 * geometry.block_height;
    let block_in_cell = local_row * geometry.blocks_per_row + local_column;
    for slot_index in 0..SLOTS_PER_BLOCK {
        let slot = reflow[slot_index];
        let cell_slot = (block_in_cell as usize) * SLOTS_PER_BLOCK + slot_index;
        result.push((
            format!("{cell_slot}:{}:{}", active.repeat_x, active.repeat_y),
            Rect {
                x: origin_x + slot.x as f64 * pitch,
                y: origin_y + slot.y as f64 * pitch,
                width: slot.cols as f64 * pitch - metrics.gap,
                height: slot.rows as f64 * pitch - metrics.gap,
            },
        ));
    }
    result
}

/// `locateStepCandidates` — every poster of the block `from` sits in and
/// of the eight blocks around it.
pub fn locate_step_candidates(
    geometry: Geometry,
    total_entries: usize,
    from: &Instance,
    metrics: Metrics,
) -> Vec<Instance> {
    let (ocolumn, orow, _) = get_instance_block(geometry, from);
    let mut candidates = Vec::new();
    for row in (orow - 1)..=(orow + 1) {
        for column in (ocolumn - 1)..=(ocolumn + 1) {
            for slot_index in 0..SLOTS_PER_BLOCK {
                if let Some(candidate) = locate_instance_at(geometry, total_entries, column, row, slot_index, metrics) {
                    candidates.push(candidate);
                }
            }
        }
    }
    candidates
}

// ---------------------------------------------------------------------------
// wallNavigation.ts — directional focus movement. The lattice has no edge, so
// a step always lands somewhere; scoring prefers a short step and penalises
// sideways drift and failing to share a band.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

struct Axis {
    sign: i32,
    // true: travel along x (left/right), cross is y.
    along_x: bool,
}

fn axis_of(direction: Direction) -> Axis {
    match direction {
        Direction::Right => Axis { sign: 1, along_x: true },
        Direction::Left => Axis { sign: -1, along_x: true },
        Direction::Down => Axis { sign: 1, along_x: false },
        Direction::Up => Axis { sign: -1, along_x: false },
    }
}

fn along(rect: Rect, axis: &Axis) -> f64 {
    if axis.along_x { rect.x } else { rect.y }
}

fn along_size(rect: Rect, axis: &Axis) -> f64 {
    if axis.along_x { rect.width } else { rect.height }
}

fn cross(rect: Rect, axis: &Axis) -> f64 {
    if axis.along_x { rect.y } else { rect.x }
}

fn cross_size(rect: Rect, axis: &Axis) -> f64 {
    if axis.along_x { rect.height } else { rect.width }
}

// Positive when the two spans truly share a band, zero when they merely
// touch, negative by the size of the gap when they miss.
fn cross_overlap(a: Rect, b: Rect, axis: &Axis) -> f64 {
    let a_start = cross(a, axis);
    let b_start = cross(b, axis);
    (a_start + cross_size(a, axis)).min(b_start + cross_size(b, axis)) - a_start.max(b_start)
}

// Gap between the trailing edge of `from` and the leading edge of
// `candidate` along the travel axis; negative disqualifies.
fn along_gap(from: Rect, candidate: Rect, axis: &Axis) -> f64 {
    if axis.sign == 1 {
        along(candidate, axis) - (along(from, axis) + along_size(from, axis))
    } else {
        along(from, axis) - (along(candidate, axis) + along_size(candidate, axis))
    }
}

/// `pickAdjacentRect` — the scoring behind every directional step. On a
/// full tie the earlier candidate wins: callers control tie order through
/// the candidate order.
pub fn pick_adjacent_rect<T: Clone>(
    source: Rect,
    candidates: &[(T, Rect)],
    direction: Direction,
    metrics: Metrics,
) -> Option<T> {
    let axis = axis_of(direction);
    let miss_penalty = metrics.cell_size + metrics.gap;
    let mut best: Option<T> = None;
    let mut best_score = f64::INFINITY;
    let mut best_cross = f64::INFINITY;
    for (value, rect) in candidates {
        let step = along_gap(source, *rect, &axis);
        if step < 0.0 {
            continue;
        }
        let overlap = cross_overlap(source, *rect, &axis);
        let score = step + if overlap > 0.0 { 0.0 } else { -overlap * 2.0 + miss_penalty };
        let cross_delta = (cross(*rect, &axis) + cross_size(*rect, &axis) / 2.0
            - (cross(source, &axis) + cross_size(source, &axis) / 2.0))
        .abs();
        if score < best_score || (score == best_score && cross_delta < best_cross) {
            best_score = score;
            best_cross = cross_delta;
            best = Some(value.clone());
        }
    }
    best
}

fn rect_of(instance: &Instance) -> Rect {
    Rect { x: instance.x, y: instance.y, width: instance.width, height: instance.height }
}

/// `pickAdjacentInstance` — the poster a directional key should move to.
/// Inside the block holding an expanded card every poster is re-geared, so
/// navigate by where things are actually drawn (`rendered` overrides).
pub fn pick_adjacent_instance(
    from: &Instance,
    direction: Direction,
    candidates: &[Instance],
    metrics: Metrics,
    rendered: Option<&std::collections::HashMap<String, Rect>>,
) -> Option<Instance> {
    let drawn = |instance: &Instance| -> Rect {
        rendered
            .and_then(|map| map.get(&instance.instance_id).copied())
            .unwrap_or_else(|| rect_of(instance))
    };
    let scored: Vec<(Instance, Rect)> = candidates
        .iter()
        .filter(|base| base.instance_id != from.instance_id)
        .map(|base| (base.clone(), drawn(base)))
        .collect();
    pick_adjacent_rect(drawn(from), &scored, direction, metrics)
}

/// `findAdjacentInstance` — directional step on the queue wall's lattice,
/// scanning the blocks around the current one.
pub fn find_adjacent_instance(
    from: &Instance,
    direction: Direction,
    geometry: Geometry,
    total_entries: usize,
    metrics: Metrics,
    rendered: Option<&std::collections::HashMap<String, Rect>>,
) -> Option<Instance> {
    if total_entries == 0 {
        return None;
    }
    pick_adjacent_instance(from, direction, &locate_step_candidates(geometry, total_entries, from, metrics), metrics, rendered)
}

/// `findNearestInstance` — seeds keyboard focus from whatever is already
/// on screen.
pub fn find_nearest_instance(instances: &[Instance], point: (f64, f64)) -> Option<Instance> {
    let mut best: Option<Instance> = None;
    let mut best_distance = f64::INFINITY;
    for instance in instances {
        let dx = instance.x + instance.width / 2.0 - point.0;
        let dy = instance.y + instance.height / 2.0 - point.1;
        let distance = dx * dx + dy * dy;
        if distance < best_distance {
            best_distance = distance;
            best = Some(instance.clone());
        }
    }
    best
}
