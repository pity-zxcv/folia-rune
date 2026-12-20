//! Tests for the useBravaisDisplay decision core: layout memory shape
//! fitting, mergeFlipSteps, the shift-kind plan table and the path
//! selection order.

use folia_ui_rune::bravais::{parse_bravais_layout_record, LayoutRecord};
use folia_ui_rune::bravais_display_orchestrator::*;
use folia_ui_rune::bravais_wall_shape::{bravais_block_shape, create_explore_shape};
use folia_ui_rune::explore_layout::{WallEntryKind, WallSection, WallSectionEntry};

fn sections() -> Vec<WallSection> {
    vec![WallSection {
        key: "a".to_string(),
        heading: "A".to_string(),
        entries: (0..5)
            .map(|index| WallSectionEntry { index, kind: WallEntryKind::Song })
            .collect(),
    }]
}

fn record() -> LayoutRecord {
    LayoutRecord {
        center: Some((1000.0, 500.0)),
        anchor_x: Some(1234.5),
        anchor_y: None,
        start_slot_key: Some("3,2,1".to_string()),
        focus_slot_key: Some("3,2,4".to_string()),
        shape_kind: None,
    }
}

#[test]
fn fit_same_kind_only_snaps_anchors() {
    let shape = bravais_block_shape();
    let fitted = fit_layout_to_shape(&record(), &shape);
    // Same kind: start and focus survive, the anchor snapped to a boundary.
    assert_eq!(fitted.start_slot_key.as_deref(), Some("3,2,1"));
    assert_eq!(fitted.focus_slot_key.as_deref(), Some("3,2,4"));
    let gap = 8.0;
    let block_w: f64 = 12.0 * (128.0 + gap);
    // blocks boundaries sit at n*block_w - gap/2.
    let n = (1234.5 / block_w).round();
    assert!((fitted.anchor_x.unwrap() - (n * block_w - gap / 2.0)).abs() < 1e-6);
}

#[test]
fn fit_across_kinds_moves_start_drops_focus() {
    let explore = create_explore_shape(&sections(), (0, 0));
    let fitted = fit_layout_to_shape(&record(), &explore);
    assert_eq!(fitted.shape_kind.as_deref(), Some("explore"));
    assert!(fitted.focus_slot_key.is_none());
    // The start moved onto the explore shape (a valid wall slot key).
    let start = fitted.start_slot_key.clone().expect("start");
    assert!(wall_slot_key_format(&start));
    // And back: the explore record fitted to blocks.
    let mut explore_record = fitted.clone();
    explore_record.shape_kind = Some("explore".to_string());
    let back = fit_layout_to_shape(&explore_record, &bravais_block_shape());
    assert_eq!(back.shape_kind.as_deref(), Some("blocks"));
    assert!(back.focus_slot_key.is_none());
}

fn wall_slot_key_format(key: &str) -> bool {
    key.split(',').count() == 3 && key.split(',').all(|p| p.parse::<i32>().is_ok())
}

#[test]
fn serialize_round_trips_through_parse() {
    let serialized = serialize_layout_record(&record());
    let parsed = parse_bravais_layout_record(&serialized).expect("parse");
    assert_eq!(parsed.center, Some((1000.0, 500.0)));
    assert!((parsed.anchor_x.unwrap() - 1234.5).abs() < 1e-9);
    assert_eq!(parsed.start_slot_key.as_deref(), Some("3,2,1"));
    assert_eq!(parsed.focus_slot_key.as_deref(), Some("3,2,4"));
}

#[test]
fn memory_anchor_requires_an_axis() {
    assert!(memory_anchor(None).is_none());
    let mut no_anchor = record();
    no_anchor.anchor_x = None;
    no_anchor.anchor_y = None;
    assert!(memory_anchor(Some(&no_anchor)).is_none());
    let anchor = memory_anchor(Some(&record())).expect("anchor");
    assert!((anchor.x.unwrap() - 1234.5).abs() < 1e-9);
}

#[test]
fn anchor_on_shape_reuses_same_axis() {
    let shape = bravais_block_shape();
    let from = folia_ui_rune::bravais::column_anchor(Some(1234.5));
    let anchor = anchor_on_shape(&shape, 'x', Some(from), (0.0, 0.0));
    // Same axis: reused (snapped), not the centre.
    assert!(anchor.y.is_none());
    assert!(anchor.x.unwrap() != 0.0);
    // Other axis: the centre's nearest boundary.
    let anchor = anchor_on_shape(&shape, 'y', Some(from), (0.0, 500.0));
    assert!(anchor.x.is_none());
    assert!(anchor.y.is_some());
}

// ---- mergeFlipSteps ----

#[derive(Debug, Clone, PartialEq)]
struct Step {
    to: String,
    wave: bool,
    delay: i32,
}

impl FlipStepLike for Step {
    fn to_face(&self) -> &str {
        &self.to
    }
    fn is_wave(&self) -> bool {
        self.wave
    }
    fn with_to(&self, to: &str) -> Self {
        Step { to: to.to_string(), ..self.clone() }
    }
}

fn step(to: &str) -> Step {
    Step { to: to.to_string(), wave: false, delay: 10 }
}

#[test]
fn merge_keeps_undisturbed_flips_with_same_target() {
    let previous = vec![
        ("a".to_string(), step("face1")),
        ("b".to_string(), step("face2")),
    ];
    // Fresh plan only touches "a"; "b" still flipping towards its target survives.
    let fresh = vec![("a".to_string(), step("face1"))];
    let merged = merge_flip_steps(
        &previous,
        &["a".to_string(), "b".to_string()],
        fresh,
        |key| if key == "b" { Some("face2".to_string()) } else { None },
        false,
    );
    assert_eq!(merged.len(), 2);
    assert!(merged.iter().any(|(k, s)| k == "b" && s.to == "face2"));
}

#[test]
fn merge_drops_flips_whose_target_changed() {
    let previous = vec![("b".to_string(), step("face2"))];
    let merged = merge_flip_steps(
        &previous,
        &["b".to_string()],
        vec![],
        |_| Some("face3".to_string()),
        false,
    );
    assert!(merged.is_empty());
}

#[test]
fn merge_wave_running_inherits_wave_step_with_new_target() {
    let wave_step = Step { to: "old".to_string(), wave: true, delay: 300 };
    let previous = vec![("a".to_string(), wave_step)];
    // The data update re-plans "a" as a plain flip; the wave step is inherited.
    let fresh = vec![("a".to_string(), Step { to: "new".to_string(), wave: false, delay: 0 })];
    let merged = merge_flip_steps(&previous, &["a".to_string()], fresh, |_| None, true);
    assert_eq!(merged.len(), 1);
    assert!(merged[0].1.wave);
    assert_eq!(merged[0].1.to, "new");
    assert_eq!(merged[0].1.delay, 300);
}

#[test]
fn merge_empty_previous_returns_fresh() {
    let fresh = vec![("a".to_string(), step("x"))];
    let merged = merge_flip_steps(&[], &["a".to_string()], fresh.clone(), |_| None, false);
    assert_eq!(merged.len(), 1);
}

// ---- plan_layer_shift ----

fn layer(surface: &str, album: bool) -> ShiftLayerInfo {
    ShiftLayerInfo {
        key: format!("{surface}:1"),
        surface: surface.to_string(),
        shape_sections: None,
        seam_is_album: album,
    }
}

#[test]
fn home_tab_switch_waves() {
    let plan = plan_layer_shift(ShiftKind::Replace, &layer("home", false), "home", false, false, false, false, false);
    assert!(plan.waves);
    assert!(!plan.entrance);
    assert!(plan.tween_camera);
}

#[test]
fn collection_replace_does_not_wave() {
    let plan = plan_layer_shift(ShiftKind::Replace, &layer("collection", false), "collection", false, false, false, false, false);
    assert!(!plan.waves);
}

#[test]
fn artist_album_hop_waves_both_directions() {
    // Push artist → album.
    let plan = plan_layer_shift(ShiftKind::Push, &layer("collection", true), "artist", false, false, false, false, false);
    assert!(plan.waves);
    // Back album → artist.
    let plan = plan_layer_shift(ShiftKind::Back, &layer("artist", false), "collection", true, false, false, false, false);
    assert!(plan.waves);
    // Push artist → non-album collection does not.
    let plan = plan_layer_shift(ShiftKind::Push, &layer("collection", false), "artist", false, false, false, false, false);
    assert!(!plan.waves);
}

#[test]
fn exit_waves_enter_enters() {
    let plan = plan_layer_shift(ShiftKind::Exit, &layer("home", false), "collection", false, false, false, false, false);
    assert!(plan.waves);
    let plan = plan_layer_shift(ShiftKind::Enter, &layer("collection", false), "home", false, false, false, false, true);
    assert!(plan.entrance);
    assert!(!plan.waves);
    // Enter: camera in place first, no tween.
    assert!(!plan.tween_camera);
}

#[test]
fn reduced_transitions_kill_the_wave() {
    let plan = plan_layer_shift(ShiftKind::Replace, &layer("home", false), "home", false, true, false, false, false);
    assert!(!plan.waves);
}

#[test]
fn focus_comes_from_session_without_pending_or_keyboard() {
    let plan = plan_layer_shift(ShiftKind::Push, &layer("collection", false), "home", false, false, false, false, false);
    assert!(plan.focus_from_session);
    let plan = plan_layer_shift(ShiftKind::Push, &layer("collection", false), "home", false, false, true, false, false);
    assert!(!plan.focus_from_session);
    let plan = plan_layer_shift(ShiftKind::Push, &layer("collection", false), "home", false, false, false, true, false);
    assert!(!plan.focus_from_session);
}

#[test]
fn release_kind_maps_enter_exit_to_push_back() {
    assert_eq!(plan_layer_shift(ShiftKind::Enter, &layer("collection", false), "home", false, false, false, false, false).release_kind, "push");
    assert_eq!(plan_layer_shift(ShiftKind::Exit, &layer("home", false), "collection", false, false, false, false, false).release_kind, "back");
    assert_eq!(plan_layer_shift(ShiftKind::Replace, &layer("home", false), "home", false, false, false, false, false).release_kind, "replace");
}

// ---- path selection ----

fn frame() -> ShiftFrameInput {
    ShiftFrameInput {
        has_previous: true,
        previous_layer_key: "home".to_string(),
        previous_surface: "home".to_string(),
        same_layer_object: true,
        previous_shape_id: "blocks".to_string(),
        previous_seam_is_album: false,
        layer_matches_navigation: true,
        displayed_depth: 0,
        displayed_origin_is_source: false,
        to_depth: 0,
        to_origin_is_source: false,
        wall_look_matches: true,
        removal_holding: false,
        shape_change_released: false,
        entrance_running: false,
        wave_running: false,
        previous_start_slot_key: Some("0,0,0".to_string()),
        grown_relay: false,
        shape_changed: false,
    }
}

#[test]
fn path_skips_identical_frame() {
    let home = ShiftLayerInfo { key: "home".to_string(), surface: "home".to_string(), shape_sections: None, seam_is_album: false };
    assert_eq!(resolve_display_shift_path(&frame(), &home), DisplayShiftPath::Skip);
}

#[test]
fn path_first_mount_entrance_only_from_source() {
    let mut f = frame();
    f.has_previous = false;
    f.to_depth = 1;
    f.to_origin_is_source = true;
    let layer = layer("collection", false);
    assert_eq!(resolve_display_shift_path(&f, &layer), DisplayShiftPath::FirstMount { entrance: true });
    f.to_origin_is_source = false;
    assert_eq!(resolve_display_shift_path(&f, &layer), DisplayShiftPath::FirstMount { entrance: false });
    assert!(first_mount_entrance(1, true, false));
    assert!(!first_mount_entrance(1, true, true));
    assert!(!first_mount_entrance(0, true, false));
}

#[test]
fn path_waits_for_removal_hold_on_same_layer() {
    let mut f = frame();
    f.removal_holding = true;
    f.same_layer_object = false;
    f.wall_look_matches = false;
    let home = ShiftLayerInfo { key: "home".to_string(), surface: "home".to_string(), shape_sections: None, seam_is_album: false };
    assert_eq!(resolve_display_shift_path(&f, &home), DisplayShiftPath::WaitForRemovalHold);
}

#[test]
fn path_data_update_and_shape_variants() {
    let mut f = frame();
    f.same_layer_object = false;
    let home = ShiftLayerInfo { key: "home".to_string(), surface: "home".to_string(), shape_sections: None, seam_is_album: false };
    assert_eq!(resolve_display_shift_path(&f, &home), DisplayShiftPath::DataUpdate);
    f.grown_relay = true;
    assert_eq!(resolve_display_shift_path(&f, &home), DisplayShiftPath::GrownRelay);
    f.grown_relay = false;
    f.shape_changed = true;
    assert_eq!(resolve_display_shift_path(&f, &home), DisplayShiftPath::BeginShapeChange);
}

#[test]
fn path_layer_shift_on_different_key() {
    let mut f = frame();
    f.same_layer_object = false;
    let collection = layer("collection", false);
    f.to_depth = 1;
    match resolve_display_shift_path(&f, &collection) {
        DisplayShiftPath::LayerShift(plan) => assert_eq!(plan.kind, ShiftKind::Push),
        other => panic!("expected layer shift, got {other:?}"),
    }
}

// ---- timing helpers ----

#[test]
fn shape_change_hold_timing() {
    // Reduced: half the 180ms fade plus the settle.
    assert!((shape_change_hold_ms(true) - (90.0 + 40.0)).abs() < 1e-9);
    // Full: the exit wave total (340 + 280) plus the settle.
    assert!((shape_change_hold_ms(false) - (620.0 + 40.0)).abs() < 1e-9);
    assert!((removal_hold_ms(500.0) - 540.0).abs() < 1e-9);
}

#[test]
fn settle_until_takes_the_later() {
    assert_eq!(settle_until(1000.0, 0.0, 500.0, false), Some(1000.0 + 500.0 + 80.0));
    // A shorter overlapping flip does not pull the deadline earlier.
    assert_eq!(settle_until(1000.0, 3000.0, 100.0, false), Some(3000.0));
    // Reduced motion: 180ms regardless of the plan.
    assert_eq!(settle_until(1000.0, 0.0, 500.0, true), Some(1000.0 + 180.0 + 80.0));
    assert_eq!(settle_until(1000.0, 0.0, 0.0, false), None);
}
