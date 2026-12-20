//! Port of upstream `components/wall/startTile.ts` (+ the block-count half of
//! `layout.ts`'s `getLatticeGeometry`): the infinite wall's repeating period and
//! its start tile. Content repeats over a landscape period of whole blocks;
//! inside a block, content takes the non-reserved slots in slot order. A wrap
//! offset rotates the sequence so the tile the user clicked — the start tile —
//! shows item 0. The offset belongs to the layer, so flipping to a finite mode
//! and back restores exactly the same wall.

use crate::wall_fixed::{get_block_capacity, get_block_reserved_mask};

/// Upstream `SLOTS_PER_BLOCK`.
pub const SLOTS_PER_BLOCK: usize = 12;
/// Upstream `BLOCK_COLS` / `BLOCK_ROWS` — the counts only; pixel sizes do not
/// matter for the period.
const BLOCK_COLS: usize = 12;
const BLOCK_ROWS: usize = 8;
/// Aspect of the repeating cell (layout.ts FIELD_ASPECT): a mild landscape
/// bias keeps the recurrence even.
const FIELD_ASPECT: f64 = 2.2;

pub type SlotAddress = (i32, i32, usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WrapPeriod {
    pub blocks_per_row: i32,
    pub block_rows: i32,
    /// Content slots per block after reserved ones.
    pub per_block: usize,
}

fn mod_positive(value: i64, size: i64) -> i64 {
    value.rem_euclid(size)
}

/// `getLatticeGeometry`'s block counts verbatim: `getWrapPeriod` uses it for
/// the blocks-per-row/rows of the period only.
fn lattice_block_counts(total_entries: usize) -> (i32, i32) {
    let blocks = (total_entries as f64 / SLOTS_PER_BLOCK as f64).ceil().max(1.0) as i64;
    let blocks_per_row = if blocks <= 1 {
        1
    } else {
        ((FIELD_ASPECT * blocks as f64 * BLOCK_ROWS as f64 / BLOCK_COLS as f64).sqrt().round() as i64).max(1)
    };
    let block_rows = (blocks + blocks_per_row - 1) / blocks_per_row;
    (blocks_per_row as i32, block_rows as i32)
}

/// `getWrapPeriod` verbatim.
pub fn get_wrap_period(item_count: usize, reserved_per_block: i32) -> WrapPeriod {
    let per_block = get_block_capacity(reserved_per_block);
    let blocks = item_count.max(0).div_ceil(per_block).max(1);
    let (blocks_per_row, block_rows) = lattice_block_counts(blocks * SLOTS_PER_BLOCK);
    WrapPeriod { blocks_per_row, block_rows, per_block }
}

/// `getWrapIndex` verbatim: position of a slot in the repeating sequence
/// before the wrap offset, or None for a reserved slot (and an empty layer).
/// Every period holds every item at least once.
pub fn get_wrap_index(slot: SlotAddress, item_count: usize, reserved_per_block: i32) -> Option<usize> {
    if item_count == 0 {
        return None;
    }
    let (column, row, slot_index) = slot;
    let mask = get_block_reserved_mask(column, row, reserved_per_block);
    if mask[slot_index] {
        return None;
    }
    let mut within = 0i64;
    for index in 0..slot_index {
        if !mask[index] {
            within += 1;
        }
    }
    let period = get_wrap_period(item_count, reserved_per_block);
    let block_in_period = mod_positive(row as i64, period.block_rows as i64) * period.blocks_per_row as i64
        + mod_positive(column as i64, period.blocks_per_row as i64);
    Some(((block_in_period * period.per_block as i64 + within) % item_count as i64) as usize)
}

/// `getStartWrapOffset` verbatim: offset that makes `start_slot` show item 0;
/// 0 when there is no usable start slot.
pub fn get_start_wrap_offset(start_slot: Option<SlotAddress>, item_count: usize, reserved_per_block: i32) -> usize {
    let Some(start_slot) = start_slot else { return 0 };
    match get_wrap_index(start_slot, item_count, reserved_per_block) {
        None => 0,
        Some(index) => ((item_count as i64 - index as i64) % item_count as i64) as usize,
    }
}

/// `getInfiniteSlotItem` verbatim: item index an infinite-mode slot shows,
/// or None when it is reserved / the layer is empty.
pub fn get_infinite_slot_item(slot: SlotAddress, item_count: usize, wrap_offset: usize, reserved_per_block: i32) -> Option<usize> {
    let index = get_wrap_index(slot, item_count, reserved_per_block)?;
    Some((index + wrap_offset) % item_count)
}
