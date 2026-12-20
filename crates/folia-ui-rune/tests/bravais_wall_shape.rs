//! Replicates `test/unit/library/bravais/bravaisWallShape.test.ts` — the
//! shape geometry scenarios (display-integration cases needing the full
//! layer model stay with the display fixtures).

use folia_ui_rune::bravais_wall_shape::*;
use folia_ui_rune::explore_layout::{WallSection, WallSectionEntry, WallEntryKind, LOT_COLS, LOT_ROWS};
use folia_ui_rune::lattice_wall::Bounds;
use folia_ui_rune::wall_fixed::get_block_size;
use folia_ui_rune::bravais::bravais_metrics;

fn pitch() -> f64 {
    let m = bravais_metrics();
    m.cell_size + m.gap
}

fn sections() -> Vec<WallSection> {
    let kinds = [
        WallEntryKind::Album,
        WallEntryKind::Playlist,
        WallEntryKind::Song,
        WallEntryKind::Artist,
        WallEntryKind::Song,
    ];
    let mut next = 0usize;
    let mut make = |key: &str, count: usize| {
        let entries = (0..count)
            .map(|index| {
                let entry = WallSectionEntry {
                    index: next,
                    kind: kinds[index % kinds.len()].clone(),
                };
                next += 1;
                entry
            })
            .collect();
        WallSection {
            key: key.to_string(),
            heading: key.to_uppercase(),
            entries,
        }
    };
    vec![make("a", 5), make("b", 13), make("c", 2), make("d", 20)]
}

#[test]
fn explore_block_size_is_lot_plus_half_cell_street() {
    let (w, h) = explore_block_size();
    assert!((w - (f64::from(LOT_COLS) * pitch() + 64.0)).abs() < 1e-9);
    assert!((h - (f64::from(LOT_ROWS) * pitch() + 64.0)).abs() < 1e-9);
    assert_eq!(bravais_block_shape().block_size(), get_block_size(bravais_metrics()));
}

#[test]
fn explore_blocks_lay_out_as_the_grid_lots_shifted_by_origin() {
    let origin = (3, -2);
    let shape = create_explore_shape(&sections(), origin);
    let (bw, bh) = explore_block_size();
    for (column, row) in [(0, 0), (1, 0), (0, 1), (-1, 2), (2, -3)] {
        let slots = shape.block_slots(column + origin.0, row + origin.1);
        // Every slot sits inside this block's shifted frame.
        let dx = f64::from(column + origin.0) * bw;
        let dy = f64::from(row + origin.1) * bh;
        for slot in &slots {
            assert!(slot.x >= dx - 1e-6 && slot.x < dx + bw, "slot {} x {}", slot.key, slot.x);
            assert!(slot.y >= dy - 1e-6 && slot.y < dy + bh, "slot {} y {}", slot.key, slot.y);
        }
        // The last slot is the heading: heading_at gives a section, entry_at none.
        let heading = slots.last().unwrap();
        assert!(shape.heading_at(heading.column, heading.row, heading.slot_index).is_some());
        assert!(shape.entry_at(heading.column, heading.row, heading.slot_index).is_none());
        // Seats are entries.
        if slots.len() > 1 {
            assert!(shape.entry_at(slots[0].column, slots[0].row, slots[0].slot_index).is_some());
        }
    }
}

#[test]
fn first_section_on_origin_block_and_nearest_entry() {
    let shape = create_explore_shape(&sections(), (2, 1));
    let slots = shape.block_slots(2, 1);
    let heading = slots.last().unwrap();
    assert_eq!(shape.heading_at(heading.column, heading.row, heading.slot_index), Some(0));
    for index in [0usize, 7, 19, 39] {
        let slot = shape.nearest_entry(index, (5000.0, -3000.0)).expect("nearest");
        assert_eq!(shape.entry_at(slot.column, slot.row, slot.slot_index), Some(index));
    }
    assert!(shape.slot_at(2, 1, 99).is_none());
}

#[test]
fn grown_seat_stays_inside_its_lot_heading_kept() {
    let shape = create_explore_shape(&sections(), (0, 0));
    let resting = shape.block_slots(0, 0);
    let grown = shape.grown_block(0, 0, 1).expect("grown");
    assert_eq!(grown.len(), resting.len());
    assert!((grown[1].width - (6.0 * pitch() - bravais_metrics().gap)).abs() < 1e-9);
    assert_eq!(grown.last().unwrap().x, resting.last().unwrap().x);
    assert!(shape.grown_block(0, 0, resting.len() - 1).is_none());
    let right = f64::from(LOT_COLS) * pitch() - bravais_metrics().gap;
    let bottom = f64::from(LOT_ROWS) * pitch() - bravais_metrics().gap;
    for slot in &grown {
        assert!(slot.x >= -1e-9 && slot.y >= -1e-9);
        assert!(slot.x + slot.width <= right + 1e-9);
        assert!(slot.y + slot.height <= bottom + 1e-9);
    }
}

#[test]
fn resolve_layer_shape_blocks_without_sections() {
    assert_eq!(resolve_layer_shape(None, Some("1,1,0")).id, "blocks");
    let empty: Vec<WallSection> = vec![];
    assert_eq!(resolve_layer_shape(Some(&empty), None).id, "blocks");
    let sections = sections();
    let first = resolve_layer_shape(Some(&sections), Some("4,-1,3"));
    assert_eq!(first.kind, BravaisWallShapeKind::Explore);
    // Same origin from any slot index of the same block.
    let same = resolve_layer_shape(Some(&sections), Some("4,-1,0"));
    assert_eq!(first.id, same.id);
    let other = resolve_layer_shape(Some(&sections), Some("5,-1,0"));
    assert_ne!(first.id, other.id);
    let slots = first.block_slots(4, -1);
    let heading = slots.last().unwrap();
    assert_eq!(first.heading_at(heading.column, heading.row, heading.slot_index), Some(0));
}

#[test]
fn move_start_slot_to_block_under_centre() {
    let sections = sections();
    let explore = create_explore_shape(&sections, (0, 0));
    let blocks = bravais_block_shape();
    let from = blocks.slot_at(3, 2, 5).unwrap();
    let (bw, bh) = explore_block_size();
    let moved = move_start_slot_key(Some(&from.key), &blocks, &explore).unwrap();
    let expected = format!(
        "{},{},0",
        (from.center_x / bw).floor() as i32,
        (from.center_y / bh).floor() as i32
    );
    assert_eq!(moved, expected);
    // Same shape: unchanged.
    assert_eq!(move_start_slot_key(Some("1,1,1"), &explore, &explore).as_deref(), Some("1,1,1"));
}

#[test]
fn seam_boundary_sits_in_middle_of_street() {
    let sections = sections();
    let explore = create_explore_shape(&sections, (0, 0));
    let (bw, _) = explore_block_size();
    let gap = bravais_metrics().gap;
    let boundary = nearest_shape_boundary_x(&explore, 2.0 * bw + 100.0);
    assert!((boundary - (2.0 * bw - (64.0 + gap) / 2.0)).abs() < 1e-9);
    let blocks = bravais_block_shape();
    let (bbw, _) = get_block_size(bravais_metrics());
    let boundary = nearest_shape_boundary_x(&blocks, 2.0 * bbw + 100.0);
    assert!((boundary - (2.0 * bbw - gap / 2.0)).abs() < 1e-9);
}

#[test]
fn grown_explore_shape_only_when_sections_appended_same_origin() {
    let sections = sections();
    let opening = &sections[..2];
    let before = create_explore_shape(opening, (1, 0));
    let after = create_explore_shape(&sections, (1, 0));
    assert!(is_grown_explore_shape(&before, &after));
    assert!(!is_grown_explore_shape(&after, &before));
    assert!(!is_grown_explore_shape(&before, &create_explore_shape(&sections, (0, 0))));
    let reordered = vec![sections[1].clone(), sections[0].clone()];
    assert!(!is_grown_explore_shape(&create_explore_shape(&reordered, (1, 0)), &after));
    assert!(!is_grown_explore_shape(&bravais_block_shape(), &after));
    // The origin column's first lots are unchanged: same block keys, same rects.
    for row in [0, 1] {
        assert_eq!(after.block_key(1, row), before.block_key(1, row));
        let a = after.block_slots(1, row);
        let b = before.block_slots(1, row);
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b.iter()) {
            assert!((x.x - y.x).abs() < 1e-9 && (x.width - y.width).abs() < 1e-9);
        }
    }
    assert_ne!(bravais_block_shape().block_key(1, 0), after.block_key(1, 0));
}

#[test]
fn shift_start_remembered_used_as_is_on_previous_moved() {
    let sections = sections();
    let blocks = bravais_block_shape();
    // Remembered: taken as-is, slot read on the layer's shape (blocks here).
    let remembered = resolve_shift_start_remembered("0,0,11", None);
    assert_eq!(remembered.key.as_deref(), Some("0,0,11"));
    assert!(remembered.slot.is_some());
    // onPrevious: moved onto the new shape, slot is the old wall's.
    let moved = resolve_shift_start_on_previous(Some("2,1,3"), &blocks, Some(&sections));
    let expected = move_start_slot_key(Some("2,1,3"), &blocks, &resolve_layer_shape(Some(&sections), None));
    assert_eq!(moved.key, expected);
    assert_eq!(moved.slot.unwrap().key, "2,1,3");
    let none = resolve_shift_start_on_previous(None, &blocks, Some(&sections));
    assert!(none.key.is_none() && none.slot.is_none());
}

#[test]
fn explore_start_key_moves_off_headings() {
    let sections = sections();
    let shape = resolve_layer_shape(Some(&sections), Some("0,0,0"));
    assert_eq!(explore_start_key(&shape, Some("0,0,2")).as_deref(), Some("0,0,2"));
    let slots = shape.block_slots(0, 0);
    let heading_index = slots.len() - 1;
    let heading_key = format!("0,0,{heading_index}");
    assert_eq!(explore_start_key(&shape, Some(&heading_key)).as_deref(), Some("0,0,0"));
    assert_eq!(explore_start_key(&shape, Some("0,0,11")).as_deref(), Some("0,0,0"));
}

#[test]
fn collect_slots_by_shape_blocks() {
    let sections = sections();
    let explore = create_explore_shape(&sections, (0, 0));
    let (bw, bh) = explore_block_size();
    let slots = collect_shape_slots(
        &explore,
        Bounds { left: 0.0, top: 0.0, right: bw * 2.0 - 1.0, bottom: bh - 1.0 },
        usize::MAX,
    );
    let columns: std::collections::HashSet<_> = slots.iter().map(|s| s.column).collect();
    assert_eq!(columns, [0, 1].into_iter().collect::<std::collections::HashSet<i32>>());
    let capped = collect_shape_slots(
        &explore,
        Bounds { left: 0.0, top: 0.0, right: 5000.0, bottom: 5000.0 },
        3,
    );
    assert_eq!(capped.len(), 3);
}

#[test]
fn split_grown_slots_partitions_by_block_key() {
    let sections = sections();
    let opening = &sections[..2];
    let before = create_explore_shape(opening, (1, 0));
    let after = create_explore_shape(&sections, (1, 0));
    let (bw, bh) = explore_block_size();
    let slots = collect_shape_slots(
        &before,
        Bounds { left: 0.0, top: 0.0, right: bw * 3.0 - 1.0, bottom: bh * 2.0 - 1.0 },
        usize::MAX,
    );
    let (kept, remounted) = split_grown_slots(&before, &after, &slots);
    assert!(!kept.is_empty() && !remounted.is_empty());
    let kept_columns: std::collections::HashSet<_> = kept.iter().map(|s| s.column).collect();
    assert_eq!(kept_columns, [1].into_iter().collect::<std::collections::HashSet<i32>>());
    assert!(kept.iter().all(|slot| before.block_key(slot.column, slot.row) == after.block_key(slot.column, slot.row)));
}
