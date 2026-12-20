use folia_ui_rune::overlay_layout::*;

const BOUNDS: LayoutRect = LayoutRect { left: 0.0, top: 0.0, width: 1200.0, height: 800.0 };

fn rect(left: f64, top: f64, width: f64, height: f64) -> LayoutRect {
    LayoutRect { left, top, width, height }
}

fn native(key: &'static str, role: &'static str, rect: LayoutRect) -> NativeObstacle {
    NativeObstacle { key, obstacle: PlayerObstacle { role, kind: ObstacleKind::Control, rect } }
}

#[test]
fn clip_intersects_with_bounds() {
    // Partially outside the viewport: clipped to the intersection.
    assert_eq!(
        clip_player_layout_rect(rect(-20.0, 100.0, 100.0, 50.0), BOUNDS),
        Some(rect(0.0, 100.0, 80.0, 50.0)),
    );
}

#[test]
fn clip_drops_empty_and_non_finite() {
    // Fully outside: no intersection remains.
    assert_eq!(clip_player_layout_rect(rect(1300.0, 0.0, 40.0, 40.0), BOUNDS), None);
    // Edge-touching (zero area) drops out too: upstream uses strict inequality.
    assert_eq!(clip_player_layout_rect(rect(1200.0, 0.0, 40.0, 40.0), BOUNDS), None);
    // NaN anywhere in the source rect drops it.
    assert_eq!(clip_player_layout_rect(rect(f64::NAN, 0.0, 40.0, 40.0), BOUNDS), None);
}

#[test]
fn freeze_merges_same_key_instances_into_their_union() {
    // Keyed controls may coexist while an old instance exits: both are reserved
    // as their union rect under one public obstacle.
    let layout = freeze_player_layout(
        BOUNDS,
        &[
            native("player-panel", "panel", rect(100.0, 700.0, 400.0, 100.0)),
            native("player-panel", "panel", rect(150.0, 650.0, 300.0, 100.0)),
        ],
        PlayerInsets::default(),
    );
    assert_eq!(layout.obstacles.len(), 1);
    assert_eq!(layout.obstacles[0].rect, rect(100.0, 650.0, 400.0, 150.0));
}

#[test]
fn freeze_sorts_by_key_and_drops_clipped_out() {
    let layout = freeze_player_layout(
        BOUNDS,
        &[
            native("zeta", "panel", rect(0.0, 0.0, 10.0, 10.0)),
            native("alpha", "toggle", rect(5000.0, 0.0, 10.0, 10.0)), // fully outside
            native("beta", "toggle", rect(20.0, 20.0, 10.0, 10.0)),
        ],
        PlayerInsets::default(),
    );
    // 'alpha' clipped out; remaining keys sorted.
    assert_eq!(layout.obstacles.len(), 2);
    assert_eq!(layout.obstacles[0].rect, rect(20.0, 20.0, 10.0, 10.0));
    assert_eq!(layout.obstacles[1].rect, rect(0.0, 0.0, 10.0, 10.0));
}

#[test]
fn insets_clamp_into_bounds_and_independent_edges() {
    let layout = freeze_player_layout(
        BOUNDS,
        &[],
        PlayerInsets { top: -50.0, right: f64::NAN, bottom: 900.0, left: 200.0 },
    );
    // Negative clamps to zero; non-finite clamps to zero; oversized clamps so
    // opposite edges can't cross: bottom caps at height - top.
    assert_eq!(layout.insets.top, 0.0);
    assert_eq!(layout.insets.right, 0.0);
    assert_eq!(layout.insets.bottom, 800.0);
    assert_eq!(layout.insets.left, 200.0);
    // Left inset consumes width for the right edge's cap.
    let layout = freeze_player_layout(BOUNDS, &[], PlayerInsets { left: 1100.0, right: 500.0, ..Default::default() });
    assert_eq!(layout.insets.left, 1100.0);
    assert_eq!(layout.insets.right, 100.0);
}

#[test]
fn same_layout_is_value_equality() {
    let a = freeze_player_layout(BOUNDS, &[native("k", "r", rect(1.0, 2.0, 3.0, 4.0))], PlayerInsets::default());
    let b = freeze_player_layout(BOUNDS, &[native("k", "r", rect(1.0, 2.0, 3.0, 4.0))], PlayerInsets::default());
    assert!(same_player_layout(Some(&a), Some(&b)));
    assert!(same_player_layout(None, None));
    assert!(!same_player_layout(Some(&a), None));
    let c = freeze_player_layout(BOUNDS, &[native("k", "r", rect(1.0, 2.0, 3.0, 5.0))], PlayerInsets::default());
    assert!(!same_player_layout(Some(&a), Some(&c)));
}

#[test]
fn registry_measure_memo_reports_only_real_changes() {
    let mut registry = OverlayRegistry::default();
    let r = rect(10.0, 700.0, 300.0, 60.0);
    registry.register(Box::new(move |_| Some(native("panel-toggle", "toggle", r))));
    // First measure is a change (None -> Some).
    assert!(registry.measure(Some(BOUNDS), PlayerInsets::default()));
    // Same inputs: no change.
    assert!(!registry.measure(Some(BOUNDS), PlayerInsets::default()));
    // Dead root (zero size): snapshot nulls out, a change.
    assert!(registry.measure(Some(rect(0.0, 0.0, 0.0, 0.0)), PlayerInsets::default()));
    assert!(registry.get().is_none());
    // Null bounds again: still null, no change.
    assert!(!registry.measure(None, PlayerInsets::default()));
    // Back live.
    assert!(registry.measure(Some(BOUNDS), PlayerInsets::default()));
    assert!(registry.get().is_some());
}

#[test]
fn registry_reader_returning_none_contributes_no_obstacle() {
    // Upstream: the hook reads null when the element is disconnected or disabled.
    let mut registry = OverlayRegistry::default();
    registry.register(Box::new(|_| None));
    assert!(registry.measure(Some(BOUNDS), PlayerInsets::default()));
    assert!(registry.get().unwrap().obstacles.is_empty());
}
