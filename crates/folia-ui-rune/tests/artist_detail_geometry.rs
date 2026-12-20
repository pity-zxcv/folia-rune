//! Focused regression tests for the artist-detail surface's camera, LOD and
//! polaroid sizing rules transcribed from `ArtistGridView.tsx` /
//! `PolaroidCard.tsx`.

use folia_ui_rune::artist_detail::*;
use folia_ui_rune::artist_grid::{ArtistGridItem, ArtistGridItemKind, build_artist_grid_coords, resolve_artist_grid_card_box};

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
}

#[test]
fn clip_render_and_bounds_exact() {
    let layout = resolve_artist_grid_card_box(1440.0);
    let clip = artist_clip_radius((1440.0, 900.0), layout.card_width, layout.card_height);
    close(clip, ((720.0f64).powi(2) + (450.0f64).powi(2)).sqrt() + (250.0f64.powi(2) + 375.0f64.powi(2)).sqrt() / 2.0 + 200.0);
    let render = artist_render_radius(clip, layout.spacing_x, layout.spacing_y);
    close(render, clip + 365.0 * 1.5);
    assert_eq!(artist_render_ring(render, layout.spacing_x, layout.spacing_y), (render / 285.0).ceil() as i32 + 1);

    let coords = build_artist_grid_coords(2, 2, layout.spacing_x, layout.spacing_y);
    let bounds = artist_drag_bounds(&coords, (1440.0, 900.0), layout.spacing_x, layout.spacing_y);
    assert!(bounds.left <= 0.0 && bounds.right >= 0.0);
    assert!(bounds.top <= 0.0 && bounds.bottom >= 0.0);
    assert_eq!(artist_drag_bounds(&[], (1440.0, 900.0), layout.spacing_x, layout.spacing_y).clamp((9.0, -9.0)), (0.0, 0.0));
}

#[test]
fn wheel_target_exact() {
    let bounds = ArtistDragBounds { left: -100.0, right: 100.0, top: -80.0, bottom: 80.0 };
    assert_eq!(artist_wheel_target((0.0, 0.0), (10.0, -20.0), 0, 900.0, bounds), (-28.0, 56.0));
    assert_eq!(artist_wheel_target((0.0, 0.0), (1.0, 0.0), 1, 900.0, bounds), (-89.6, 0.0));
    assert_eq!(artist_wheel_target((90.0, 0.0), (-10.0, 0.0), 0, 900.0, bounds), (100.0, 0.0));
}

#[test]
fn card_frame_exact() {
    let frame = artist_card_frame((100.0, 0.0), (20.0, 0.0), 500.0, 800.0, 340.0, 400.0, 0.45, 0.4);
    close(frame.distance, 120.0);
    close(frame.scale, 1.1 - (1.1 - 0.45) * 0.24);
    close(frame.opacity, 1.0 - 0.6 * 0.24);
    assert_eq!(frame.z_index, (50.0f64 - 49.0f64 * 0.24f64).round() as i32);
    assert!(frame.visible);
    close(frame.queue_opacity, 1.0);
    assert!(frame.queue_enabled);
    close(frame.play_opacity, 0.0);
    assert!(!frame.play_enabled);

    let close_frame = artist_card_frame((20.0, 0.0), (0.0, 0.0), 500.0, 800.0, 340.0, 400.0, 0.45, 0.4);
    close(close_frame.play_opacity, 0.5);
    close(close_frame.play_scale, 0.9);
    assert!(close_frame.play_enabled);

    let far = artist_card_frame((500.0, 0.0), (0.0, 0.0), 500.0, 450.0, 340.0, 400.0, 0.45, 0.4);
    assert!(!far.visible);
    close(far.queue_opacity, 0.0);
    assert!(!far.queue_enabled);
}

#[test]
fn polaroid_text_growth_exact() {
    let song = serde_json::json!({ "album": { "name": "Album" }, "durationMs": 61000.0 });
    let item = ArtistGridItem {
        kind: ArtistGridItemKind::Song,
        id: serde_json::json!(1),
        name: "12345678901234567890".to_owned(),
        cover_url: None,
        subtitle: Some("12345".to_owned()),
        description: Some("1234567890".to_owned()),
        raw_track: Some(song),
        raw_track_index: Some(0),
        raw_collection: None,
    };
    assert_eq!(polaroid_text_length(&item), 40);
    assert_eq!(polaroid_scale_factor(false, 35), 1.0);
    assert_eq!(polaroid_scale_factor(false, 36), 1.06);
    assert_eq!(polaroid_scale_factor(false, 66), 1.12);
    assert_eq!(polaroid_scale_factor(false, 101), 1.18);
    assert_eq!(polaroid_scale_factor(true, 101), 1.0);
    assert_eq!(polaroid_dimensions(250.0, 375.0, &item, false), (265.0, 397.5));
    assert_eq!(format_polaroid_duration_ms(61000.0), "1:01");
    assert_eq!(format_polaroid_duration_ms(59999.0), "0:59");
}

#[test]
fn navigation_and_stats_exact() {
    let coords = build_artist_grid_coords(4, 4, 285.0, 365.0);
    assert_eq!(artist_closest_index(&coords, (-coords[1].base_x, -coords[1].base_y), 0), 1);
    for key in ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"] {
        if let Some(next) = artist_arrow_next(&coords, 1, key) {
            assert_ne!(next, 1);
        }
    }
    assert_eq!(artist_bio_stats_line(Some(21.0), Some(2.0), "songs", "albums"), "21 songs • 2 albums");
    assert_eq!(artist_bio_stats_line(Some(0.0), Some(2.0), "songs", "albums"), "2 albums");
    assert_eq!(artist_bio_stats_line(None, None, "songs", "albums"), "");
}

#[test]
fn animation_and_entrance_rules_exact() {
    assert_eq!(ARTIST_WHEEL_SPRING_STIFFNESS, 560.0);
    assert_eq!(ARTIST_WHEEL_SPRING_DAMPING, 48.0);
    assert_eq!(ARTIST_WHEEL_SPRING_MASS, 0.65);
    assert_eq!(ARTIST_CENTER_SPRING_STIFFNESS, 220.0);
    assert_eq!(ARTIST_CENTER_SPRING_DAMPING, 28.0);
    assert_eq!(ARTIST_CENTER_SPRING_MASS, 1.0);
    assert_eq!(artist_focus_commit_delay(1000.0, 800.0), None);
    assert_eq!(artist_focus_commit_delay(950.0, 800.0), Some(50.0));

    assert_eq!(artist_morph_entrance_travel(1280.0, 800.0), 256.0);
    assert_eq!(artist_morph_entrance_travel(1000.0, 900.0), 260.0);
    assert_eq!(artist_morph_seed("abc"), 0.354);
    let fly = artist_morph_fly_in((300.0, 200.0), (-100.0, 0.0), 285.0, 256.0, 0.354);
    let distance = (400.0f64.powi(2) + 200.0f64.powi(2)).sqrt();
    assert!((fly.x - 400.0 / distance * 256.0).abs() < 1e-9);
    assert!((fly.y - 200.0 / distance * 256.0).abs() < 1e-9);
    assert_eq!(fly.rotate, 0.0);
    let normalized = (distance / (285.0 * 14.0)).min(1.0);
    let eased = normalized * normalized * (3.0 - 2.0 * normalized);
    assert!((fly.delay - (0.04 + eased * 0.34 + 0.354 * 0.04).min(0.32)).abs() < 1e-12);

    assert!(artist_uses_morph_fly_in(true, 2, true));
    assert!(!artist_uses_morph_fly_in(true, 1, true));
    assert!(!artist_uses_morph_fly_in(true, 2, false));
    assert!(!artist_uses_morph_fly_in(false, 2, true));
    assert_eq!(artist_drawn_indexes(&[]), vec![0]);
    assert_eq!(artist_drawn_indexes(&[2, 7]), vec![2, 7]);
    assert!(artist_is_landing_place(false, false));
    assert!(!artist_is_landing_place(true, false));
    assert!(artist_is_landing_place(true, true));
    assert_eq!(resolve_artist_picture(Some("artist"), Some("entry"), true, false, Some("morph")), Some("artist"));
    assert_eq!(resolve_artist_picture(None, Some("entry"), true, false, Some("morph")), Some("entry"));
    assert_eq!(resolve_artist_picture(None, Some("entry"), false, false, Some("morph")), Some("morph"));
    assert_eq!(resolve_artist_picture(None, Some("entry"), false, true, Some("morph")), Some("entry"));
}
