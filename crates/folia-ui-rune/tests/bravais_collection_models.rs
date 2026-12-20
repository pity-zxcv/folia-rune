//! Replicates the removal/find/diff scenarios of upstream
//! `test/unit/library/bravais/bravaisCollectionModels.test.ts` against the
//! ported display helpers (diffDisplays, findDisplayItemSlot,
//! maskRemovedEntries, detectRemovedEntries).

use folia_ui_rune::bravais::{
    create_bravais_display, detect_removed_entries, diff_displays, find_display_item_slot,
    find_infinite_item_slot, mask_removed_entries, plan_bravais_finite, resolve_slot_item_index,
    BravaisWallLook,
};
use folia_ui_rune::wall_fixed::{collect_wall_slots, get_wall_slot, WallSlot};
use folia_ui_rune::lattice_wall::{Bounds, Metrics};
use folia_ui_rune::wall_fixed::WallView;

fn metrics() -> Metrics {
    Metrics { cell_size: 128.0, gap: 8.0 }
}

fn items(prefix: &str, count: usize) -> Vec<String> {
    (0..count).map(|index| format!("{}{}", prefix, index)).collect()
}

fn around(center: (f64, f64), radius: f64) -> Vec<WallSlot> {
    collect_wall_slots(
        Bounds {
            left: center.0 - radius,
            right: center.0 + radius,
            top: center.1 - radius,
            bottom: center.1 + radius,
        },
        metrics(),
        100000,
    )
}

fn solid_look() -> BravaisWallLook {
    folia_ui_rune::bravais::SOLID_WALL_LOOK
}

fn view() -> WallView {
    WallView { width: 1140.0, height: 1100.0, scale: 0.76, line_x: None }
}

fn finite_plan(count: usize) -> folia_ui_rune::bravais::BravaisFiniteState {
    plan_bravais_finite(count, Some(0.0), None, (0.0, 0.0), &view(), 0)
}

fn slot_item_key(display: &folia_ui_rune::bravais::BravaisDisplay, slot: &WallSlot) -> Option<String> {
    resolve_slot_item_index(display, slot.column, slot.row, slot.slot_index)
        .map(|index| display.item_keys[index].clone())
}

#[test]
fn finite_wall_round_trip_and_back_to_infinite() {
    let all = items("t", 60);
    let start = get_wall_slot(1, 0, 4, metrics()).unwrap();
    let infinite = create_bravais_display(all.clone(), false, 0, Some(start.key.clone()), solid_look());
    let finite = finite_plan(all.len());

    // Rank i sits on the i-th order slot, nothing repeats, the rest is wall.
    let matches: Vec<String> = all.iter().step_by(7).cloned().collect();
    let mut filtered = create_bravais_display(matches.clone(), false, 0, Some(start.key.clone()), solid_look());
    filtered.finite = Some(finite.clone());
    for (rank, key) in matches.iter().enumerate() {
        let slot = &finite.order[rank];
        assert_eq!(slot_item_key(&filtered, slot).as_deref(), Some(key.as_str()));
    }
    assert!(slot_item_key(&filtered, &finite.order[matches.len()]).is_none());

    // Back to infinite with the start tile still showing item 1.
    let back = create_bravais_display(all.clone(), false, 0, filtered.start_slot_key.clone(), solid_look());
    assert_eq!(slot_item_key(&back, &start).as_deref(), Some("t0"));

    // Entering the finite mode flips the slots whose content changed.
    let changes: Vec<_> = diff_displays(Some(&infinite), &filtered, &around((0.0, 0.0), 1600.0))
        .into_iter()
        .filter(|(_, from, to)| from != to)
        .collect();
    assert!(!changes.is_empty());
}

#[test]
fn paging_fills_only_bare_slots_when_period_is_kept() {
    let start = get_wall_slot(0, 0, 0, metrics()).unwrap();
    let before = create_bravais_display(items("t", 150), false, 400, Some(start.key.clone()), solid_look());
    let after = create_bravais_display(items("t", 300), false, 400, Some(start.key.clone()), solid_look());
    let slots = around((0.0, 0.0), 1600.0);
    let changes: Vec<_> = diff_displays(Some(&before), &after, &slots)
        .into_iter()
        .filter(|(_, from, to)| from != to)
        .collect();
    assert!(!changes.is_empty());
    assert!(changes.iter().all(|(_, from, _)| from.is_none()));
    assert_eq!(slot_item_key(&after, &start).as_deref(), Some("t0"));

    // Without the period every page reshuffles existing content too.
    let before_np = create_bravais_display(items("t", 150), false, 0, Some(start.key.clone()), solid_look());
    let after_np = create_bravais_display(items("t", 300), false, 0, Some(start.key.clone()), solid_look());
    let changes_np: Vec<_> = diff_displays(Some(&before_np), &after_np, &slots)
        .into_iter()
        .filter(|(_, from, to)| from != to)
        .collect();
    assert!(changes_np.iter().any(|(_, from, _)| from.is_some()));
}

#[test]
fn infinite_item_lookup_round_trips_near_the_point() {
    for count in [5usize, 12, 37, 400] {
        let start = get_wall_slot(3, -2, 7, metrics()).unwrap();
        let display = create_bravais_display(items("t", count), false, 0, Some(start.key.clone()), solid_look());
        let near = (2000.0, -900.0);
        for index in [0, 1, count / 2, count - 1] {
            let slot = find_infinite_item_slot(index, count, display.wrap_offset as i64, near, 0)
                .expect("a slot shows every item");
            assert_eq!(slot_item_key(&display, &slot).as_deref(), Some(format!("t{}", index).as_str()));
        }
    }
}

#[test]
fn display_item_lookup_picks_the_nearest_copy() {
    let display = create_bravais_display(items("t", 12), false, 0, None, solid_look());
    let near = (9000.0, 4000.0);
    let slot = find_display_item_slot(&display, "t3", near).expect("t3 is on the wall");
    let candidates: Vec<WallSlot> = around(near, 2400.0)
        .into_iter()
        .filter(|candidate| slot_item_key(&display, candidate).as_deref() == Some("t3"))
        .collect();
    let distance = |slot: &WallSlot| ((slot.center_x - near.0).powi(2) + (slot.center_y - near.1).powi(2)).sqrt();
    let nearest = candidates.iter().map(distance).fold(f64::INFINITY, f64::min);
    assert!((distance(&slot) - nearest).abs() < 1e-6);
}

#[test]
fn finite_lookup_uses_rank_slot_and_hidden_or_missing_is_none() {
    let finite = finite_plan(20);
    let mut display = create_bravais_display(items("t", 5), false, 0, None, solid_look());
    display.finite = Some(finite.clone());
    assert_eq!(
        find_display_item_slot(&display, "t4", (0.0, 0.0)).map(|slot| slot.key),
        Some(finite.order[4].key.clone())
    );
    assert!(find_display_item_slot(&display, "missing", (0.0, 0.0)).is_none());

    let removed: std::collections::HashSet<String> = ["t4".to_string()].into_iter().collect();
    let masked = mask_removed_entries(&display, &removed);
    assert!(find_display_item_slot(&masked, "t4", (0.0, 0.0)).is_none());
}

fn keyset(keys: &[&str]) -> std::collections::HashSet<String> {
    keys.iter().map(|k| k.to_string()).collect()
}

#[test]
fn removal_detection_matches_upstream() {
    let before = items("t", 8);
    let without = |keys: &[&str]| -> Vec<String> {
        before.iter().filter(|k| !keys.contains(&k.as_str())).cloned().collect()
    };
    assert_eq!(detect_removed_entries(&before, &without(&["t2"])), Some(keyset(&["t2"])));
    assert_eq!(detect_removed_entries(&before, &without(&["t2", "t5"])), Some(keyset(&["t2", "t5"])));

    // The daily dislike swaps one entry for a fresh key in place.
    let mut daily = before.clone();
    daily[0] = "r0".to_string();
    assert_eq!(detect_removed_entries(&before, &daily), Some(keyset(&["t0"])));

    assert_eq!(detect_removed_entries(&before, &before), None);
    assert_eq!(detect_removed_entries(&before, &items("u", 8)), None);
    // A reload with a flood of new entries is not a removal.
    let mut flooded: Vec<String> = before[1..].to_vec();
    flooded.extend(items("page", 150));
    assert_eq!(detect_removed_entries(&before, &flooded), None);
    // Reordered survivors are not a removal.
    let mut reordered = before.clone();
    reordered.swap(0, 1);
    reordered.remove(2);
    assert_eq!(detect_removed_entries(&before, &reordered), None);
}

#[test]
fn removal_two_phase_diff_moves_later_ranks_forward() {
    let before = items("t", 8);
    let finite = finite_plan(before.len());
    let mut old = create_bravais_display(before.clone(), false, 0, None, solid_look());
    old.finite = Some(finite.clone());

    let after_keys: Vec<String> = before.iter().filter(|k| k.as_str() != "t3").cloned().collect();
    let removed = detect_removed_entries(&before, &after_keys).unwrap();
    let phase_one = mask_removed_entries(&old, &removed);

    let slots: Vec<WallSlot> = finite.order.iter().take(before.len()).cloned().collect();
    let first_changes: Vec<_> = diff_displays(Some(&old), &phase_one, &slots)
        .into_iter()
        .filter(|(_, from, to)| from != to)
        .collect();
    assert_eq!(first_changes.len(), 1);
    assert_eq!(first_changes[0].0.key, finite.order[3].key);
    assert_eq!(first_changes[0].1.as_deref(), Some("t3"));
    assert_eq!(first_changes[0].2, None);

    let mut next = create_bravais_display(after_keys, false, 0, None, solid_look());
    next.finite = Some(finite.clone());
    let second_changes: Vec<_> = diff_displays(Some(&phase_one), &next, &slots)
        .into_iter()
        .filter(|(_, from, to)| from != to)
        .collect();
    let moves: Vec<(usize, Option<String>)> = second_changes
        .iter()
        .map(|(slot, _, to)| {
            let rank = finite.order.iter().position(|s| s.key == slot.key).unwrap();
            (rank, to.clone())
        })
        .collect();
    assert_eq!(
        moves,
        vec![
            (3, Some("t4".to_string())),
            (4, Some("t5".to_string())),
            (5, Some("t6".to_string())),
            (6, Some("t7".to_string())),
            (7, None),
        ]
    );
}
