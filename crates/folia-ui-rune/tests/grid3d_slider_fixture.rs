//! Fixture verification for the pure Grid3D slider core against upstream
//! `test/unit/gridView/grid3DSlider.test.ts` behavior, captured through vitest.

use folia_ui_rune::grid3d_slider::*;
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("grid3dSliderFixture.json")).expect("fixture json")
}

fn close(actual: f64, expected: f64, label: &str) {
    assert!((actual - expected).abs() <= 1e-9, "{label}: actual {actual} vs expected {expected}");
}

#[test]
fn constants_and_text_exact() {
    let f = fixture();
    assert_eq!(GRID3D_WINDOW_RADIUS, f["constants"]["windowRadius"].as_u64().unwrap() as usize);
    assert_eq!(GRID3D_LEAP_CARDS, f["constants"]["leapCards"].as_u64().unwrap() as usize);

    let folder = Grid3DSliderTextItem {
        kind: "folder",
        name: Some("Astros/Classics/Cello"),
        description: Some("本地"),
        ..Default::default()
    };
    assert_eq!(grid3d_slider_display_name(&folder), f["text"]["folderDisplay"].as_str().unwrap());
    assert_eq!(grid3d_slider_secondary_text(&folder), f["text"]["folderSecondary"].as_str().unwrap());

    let virtual_folder = Grid3DSliderTextItem {
        kind: "folder",
        name: Some("All Songs"),
        description: Some("Folder"),
        is_virtual: true,
        ..Default::default()
    };
    assert_eq!(grid3d_slider_display_name(&virtual_folder), f["text"]["virtualDisplay"].as_str().unwrap());
    assert_eq!(grid3d_slider_secondary_text(&virtual_folder), f["text"]["virtualSecondary"].as_str().unwrap());

    let playlist = Grid3DSliderTextItem {
        kind: "playlist",
        description: Some("Creator"),
        summary: Some("猜你喜欢的歌单"),
        ..Default::default()
    };
    assert_eq!(grid3d_slider_secondary_text(&playlist), f["text"]["playlistSecondary"].as_str().unwrap());
    assert_eq!(
        grid3d_slider_secondary_text(&Grid3DSliderTextItem { kind: "playlist", description: Some("Creator"), summary: Some(""), ..Default::default() }),
        f["text"]["playlistFallback"].as_str().unwrap()
    );
    assert_eq!(
        grid3d_slider_secondary_text(&Grid3DSliderTextItem { kind: "playlist", ..Default::default() }),
        f["text"]["emptySecondary"].as_str().unwrap()
    );
    assert_eq!(
        grid3d_slider_summary_text(&Grid3DSliderTextItem { kind: "playlist", description: Some("歌单"), summary: Some("猜你喜欢的歌单"), ..Default::default() }),
        f["text"]["duplicateSummary"].as_str().unwrap()
    );
    assert_eq!(
        grid3d_slider_summary_text(&Grid3DSliderTextItem { kind: "album", description: Some("歌手"), summary: Some("专辑简介"), ..Default::default() }),
        f["text"]["albumSummary"].as_str().unwrap()
    );
    let long = format!("  alpha   beta\t{}  ", "x".repeat(90));
    assert_eq!(
        grid3d_slider_secondary_text(&Grid3DSliderTextItem { kind: "album", description: Some(&long), ..Default::default() }),
        f["text"]["longCompact"].as_str().unwrap()
    );
}

#[test]
fn geometry_keys_and_signatures_exact() {
    let f = fixture();
    let actual_keys = [
        grid3d_card_geometry_key(12, 1280.0, 218.0, 531.0),
        grid3d_card_geometry_key(12, 1280.0, 312.0, 484.0),
        grid3d_card_geometry_key(42, 960.0, 218.0, 480.0),
    ];
    for (actual, expected) in actual_keys.iter().zip(f["geometryKeys"].as_array().unwrap()) {
        assert_eq!(actual, expected.as_str().unwrap());
    }

    let signatures = [
        grid3d_items_signature(&["album-1".to_string(), "album-2".to_string()]),
        grid3d_items_signature(&["rock, pop".to_string()]),
        grid3d_items_signature(&["rock".to_string(), " pop".to_string()]),
        grid3d_items_signature(&["12".to_string(), "x\"y".to_string()]),
    ];
    for (actual, expected) in signatures.iter().zip(f["signatures"].as_array().unwrap()) {
        assert_eq!(actual, expected.as_str().unwrap());
    }
}

#[test]
fn window_ranges_exact() {
    let f = fixture();
    let cases = [
        grid3d_default_window_range(5000.0, 10_000),
        grid3d_default_window_range(0.0, 100),
        grid3d_default_window_range(99.0, 100),
        grid3d_default_window_range(4.0, 5),
    ];
    for (actual, expected) in cases.iter().zip(f["windowRanges"].as_array().unwrap()) {
        assert_eq!(actual.start, expected["start"].as_u64().unwrap() as usize);
        assert_eq!(actual.end, expected["end"].as_u64().unwrap() as usize);
    }
}

#[test]
fn wheel_inputs_exact() {
    let f = fixture();
    let cases = [
        resolve_grid3d_wheel_input(2.5, 12.25, 0, 1200.0),
        resolve_grid3d_wheel_input(0.0, 100.0, 0, 1200.0),
        resolve_grid3d_wheel_input(0.0, 3.0, 1, 1200.0),
        resolve_grid3d_wheel_input(-18.0, 7.0, 0, 1200.0),
        resolve_grid3d_wheel_input(0.0, 0.5, 2, 1200.0),
    ];
    for (actual, expected) in cases.iter().zip(f["wheelInputs"].as_array().unwrap()) {
        close(actual.delta, expected["delta"].as_f64().unwrap(), "wheel delta");
        assert_eq!(actual.is_discrete_mouse_wheel, expected["isDiscreteMouseWheel"].as_bool().unwrap());
    }
}

#[test]
fn target_scrolls_exact() {
    let f = fixture();
    let cases = [
        grid3d_target_scroll_left(2, 1000.0, 3000.0, 266.0, 218.0, 391.0),
        grid3d_target_scroll_left(0, 1200.0, 3000.0, 266.0, 218.0, 100.0),
        grid3d_target_scroll_left(50, 1000.0, 2000.0, 266.0, 218.0, 391.0),
        grid3d_target_scroll_left(3, 800.0, 700.0, 266.0, 218.0, 291.0),
    ];
    for (actual, expected) in cases.iter().zip(f["targetScrolls"].as_array().unwrap()) {
        close(*actual, expected.as_f64().unwrap(), "target scroll");
    }
}

#[test]
fn transition_modes_exact() {
    let f = fixture();
    let cases = [
        resolve_grid3d_transition_mode(true, 0, 5, false),
        resolve_grid3d_transition_mode(false, 3, 3, false),
        resolve_grid3d_transition_mode(false, 1, 3, true),
        resolve_grid3d_transition_mode(false, 1, 7, false),
        resolve_grid3d_transition_mode(false, 0, GRID3D_WINDOW_RADIUS, false),
        resolve_grid3d_transition_mode(false, 0, GRID3D_WINDOW_RADIUS + 1, false),
    ];
    for (actual, expected) in cases.iter().zip(f["transitionModes"].as_array().unwrap()) {
        let expected_mode = match expected.as_str().unwrap() {
            "none" => Grid3DTransitionMode::None,
            "direct" => Grid3DTransitionMode::Direct,
            "leap" => Grid3DTransitionMode::Leap,
            other => panic!("unknown mode {other}"),
        };
        assert_eq!(*actual, expected_mode);
    }
}

#[test]
fn leap_plans_exact() {
    let f = fixture();
    let cases = [
        resolve_grid3d_leap_plan(0, 30, 100, GRID3D_LEAP_CARDS),
        resolve_grid3d_leap_plan(50, 10, 100, GRID3D_LEAP_CARDS),
        resolve_grid3d_leap_plan(0, 2, 5, 4),
        resolve_grid3d_leap_plan(10, 3, 5, 4),
        resolve_grid3d_leap_plan(0, 30, 100, 6),
    ];
    for (actual, expected) in cases.iter().zip(f["leapPlans"].as_array().unwrap()) {
        assert_eq!(actual.direction, expected["direction"].as_i64().unwrap() as i32);
        assert_eq!(actual.staging_index, expected["stagingIndex"].as_u64().unwrap() as usize);
    }
}

#[test]
fn upstream_layout_breakpoint_transcription() {
    let base = grid3d_layout_metrics(1280.0, 800.0, false, GRID3D_CARD_GAP);
    assert_eq!(base.cover_size, 218.0);
    assert_eq!(base.edge_padding, 531.0);
    assert_eq!(base.card_pitch, 266.0);

    assert_eq!(grid3d_layout_metrics(1440.0, 600.0, false, GRID3D_CARD_GAP).cover_size, 312.0);
    assert_eq!(grid3d_layout_metrics(1440.0, 650.0, true, GRID3D_CARD_GAP).cover_size, 218.0);
    assert_eq!(grid3d_layout_metrics(2000.0, 720.0, false, GRID3D_CARD_GAP).cover_size, 360.0);
    assert_eq!(grid3d_layout_metrics(500.0, 800.0, false, GRID3D_CARD_GAP).cover_size, 192.0);
    assert_eq!(grid3d_layout_metrics(800.0, 370.0, false, GRID3D_CARD_GAP).cover_size, 208.0);
    assert_eq!(grid3d_layout_metrics(700.0, 800.0, false, GRID3D_CARD_GAP).cover_size, 192.0);
    assert_eq!(grid3d_layout_metrics(700.0, 500.0, false, GRID3D_CARD_GAP).cover_size, 192.0);
}

#[test]
fn card_frame_matches_upstream_transform_formula() {
    let metrics = grid3d_layout_metrics(1280.0, 800.0, false, GRID3D_CARD_GAP);
    let centered = grid3d_card_frame(0, 0.0, 1280.0, metrics.edge_padding, metrics.cover_size, metrics.card_pitch, 10, false);
    assert_eq!(centered.scale, 1.2);
    assert_eq!(centered.opacity, 1.0);
    assert_eq!(centered.y, -6.0);
    assert_eq!(centered.z, 10);
    assert_eq!(centered.closest_index, 0);

    let one_pitch = grid3d_card_frame(2, 0.0, 1280.0, metrics.edge_padding, metrics.cover_size, metrics.card_pitch, 10, false);
    let t = (2.0f32 * 266.0 / 600.0).min(1.0);
    assert!((one_pitch.scale - (1.2 - 0.7 * t)).abs() < 1e-6);
    assert!((one_pitch.opacity - (1.0 - 0.85 * t).max(0.15)).abs() < 1e-6);
    assert_eq!(one_pitch.closest_index, 0);
}
