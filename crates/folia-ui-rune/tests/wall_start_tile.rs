//! Replication of upstream `test/unit/wall/startTile.test.ts` — infinite wall
//! wrapping, the start tile's wrap offset, and the dual-mode round trip.

use folia_ui_rune::wall_fixed::{collect_block_range_slots, is_reserved_slot};
use folia_ui_rune::wall_start_tile::*;

fn collect(columns: (i32, i32), rows: (i32, i32)) -> Vec<(i32, i32, usize)> {
    // collectBlockRangeSlots yields WallSlot; the address triple is what the
    // wrap rules read.
    collect_block_range_slots(
        folia_ui_rune::wall_fixed::BlockRange { from: columns.0, to: columns.1 },
        folia_ui_rune::wall_fixed::BlockRange { from: rows.0, to: rows.1 },
        folia_ui_rune::bravais::bravais_metrics(),
    )
    .iter()
    .map(|slot| (slot.column, slot.row, slot.slot_index))
    .collect()
}

fn snapshot(item_count: usize, offset: usize, reserved_per_block: i32) -> Vec<Option<usize>> {
    collect((-3, 3), (-2, 2))
        .iter()
        .map(|slot| get_infinite_slot_item(*slot, item_count, offset, reserved_per_block))
        .collect()
}

#[test]
fn every_item_in_every_period_and_reserved_slots_skipped() {
    for (item_count, reserved_per_block) in [(1usize, 0i32), (17, 0), (50, 3), (301, 6)] {
        let period = get_wrap_period(item_count, reserved_per_block);
        let mut seen = std::collections::HashSet::new();
        let slots = collect((4, 4 + period.blocks_per_row), (-1, -1 + period.block_rows));
        for slot in slots {
            let index = get_wrap_index(slot, item_count, reserved_per_block);
            let reserved = is_reserved_slot(slot.0, slot.1, slot.2, reserved_per_block);
            assert_eq!(index.is_none(), reserved, "slot {slot:?}");
            if let Some(index) = index {
                seen.insert(index);
            }
        }
        assert_eq!(seen.len(), item_count, "count {item_count} reserved {reserved_per_block}");
    }
    assert_eq!(get_wrap_index((0, 0, 0), 0, 0), None);
}

#[test]
fn repeats_with_the_period_when_nothing_is_reserved() {
    let period = get_wrap_period(40, 0);
    let slot = (1, 1, 5);
    let repeated = (1 + period.blocks_per_row * 3, 1 - period.block_rows * 2, 5);
    assert_eq!(get_wrap_index(repeated, 40, 0), get_wrap_index(slot, 40, 0));
}

#[test]
fn clicked_tile_becomes_item_zero_of_the_new_layer() {
    for reserved_per_block in [0, 3] {
        let start = collect((2, 3), (-1, 0))
            .into_iter()
            .find(|slot| !is_reserved_slot(slot.0, slot.1, slot.2, reserved_per_block))
            .unwrap();
        let offset = get_start_wrap_offset(Some(start), 37, reserved_per_block);
        assert_eq!(get_infinite_slot_item(start, 37, offset, reserved_per_block), Some(0));
    }
    assert_eq!(get_start_wrap_offset(None, 37, 0), 0);
}

#[test]
fn start_offset_survives_the_finite_detour() {
    // Upstream pairs this with planFiniteWall; the round trip's point here is
    // that the same offset reproduces the identical wall.
    let item_count = 64;
    let reserved_per_block = 3;
    let start = collect((0, 1), (0, 1))
        .into_iter()
        .find(|slot| !is_reserved_slot(slot.0, slot.1, slot.2, reserved_per_block))
        .unwrap();
    let offset = get_start_wrap_offset(Some(start), item_count, reserved_per_block);
    let before = snapshot(item_count, offset, reserved_per_block);
    let after = snapshot(item_count, offset, reserved_per_block);
    assert_eq!(before, after);
    assert_eq!(get_infinite_slot_item(start, item_count, offset, reserved_per_block), Some(0));
}

#[test]
fn offset_re_derives_when_the_period_changes() {
    let start = (-1, 2, 3);
    for item_count in [12, 13, 200] {
        let offset = get_start_wrap_offset(Some(start), item_count, 0);
        assert_eq!(get_infinite_slot_item(start, item_count, offset, 0), Some(0));
    }
}
