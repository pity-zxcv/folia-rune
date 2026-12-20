//! Fixture verification for grid navigation restore against Electron
//! `gridViewRestore.ts` and `ArtistGridView.tsx`, captured through upstream vitest.

use folia_ui_rune::artist_grid::*;
use folia_ui_rune::grid_restore::*;
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("gridRestoreFixture.json")).expect("fixture json")
}

fn target(value: &Value) -> GridRestoreTarget {
    GridRestoreTarget {
        entry_key: value.get("entryKey").and_then(Value::as_str).map(str::to_owned),
        fallback_index: value.get("fallbackIndex").and_then(Value::as_f64).unwrap(),
        had_query: value.get("hadQuery").and_then(Value::as_bool).unwrap(),
    }
}

#[test]
fn shared_grid_restore_fixture_exact() {
    let fixture = fixture();
    assert_eq!(grid_view_state_storage_key("online:netease:playlist:1"), fixture["storageKey"]);

    let stored = StoredGridViewNavigationState {
        focused_entry_key: Some("a-0".to_owned()),
        focused_index: Some(0.0),
        drag_x: Some(0.0),
        drag_y: Some(0.0),
    };
    assert_eq!(resolve_grid_restore_target(Some(&stored), Some("c-0"), ""), Some(target(&fixture["preferredTarget"])));

    let stored = StoredGridViewNavigationState {
        focused_entry_key: Some("b-0".to_owned()),
        focused_index: Some(1.0),
        drag_x: Some(0.0),
        drag_y: Some(0.0),
    };
    assert_eq!(resolve_grid_restore_target(Some(&stored), None, ""), Some(target(&fixture["storedTarget"])));
    assert_eq!(resolve_grid_restore_target(None, None, "cedar"), Some(target(&fixture["queryTarget"])));
    assert_eq!(resolve_grid_restore_target(None, None, ""), None);

    let entries = ["a-0", "b-0", "c-0", "a-1"];
    let find = |key: &str| entries.iter().position(|entry| *entry == key).map_or(-1, |index| index as isize);
    let indexes = &fixture["indexes"];
    let t = |entry_key: Option<&str>, fallback_index: f64| GridRestoreTarget {
        entry_key: entry_key.map(str::to_owned),
        fallback_index,
        had_query: entry_key == Some("c-0") || entry_key == Some("a-1"),
    };
    assert_eq!(resolve_grid_restore_index(Some(&t(Some("a-1"), 0.0)), 4, find, None), indexes["key"].as_i64().unwrap() as isize);
    assert_eq!(resolve_grid_restore_index(Some(&t(Some("c-0"), 0.0)), 2, find, Some(&[1, 2])), indexes["filtered"].as_i64().unwrap() as isize);
    assert_eq!(resolve_grid_restore_index(Some(&t(Some("a-1"), 2.0)), 2, find, Some(&[1, 2])), indexes["filteredMissing"].as_i64().unwrap() as isize);
    assert_eq!(resolve_grid_restore_index(Some(&t(Some("gone"), 9.0)), 4, find, None), indexes["clampedHigh"].as_i64().unwrap() as isize);
    assert_eq!(resolve_grid_restore_index(Some(&t(None, -4.0)), 4, find, None), indexes["clampedLow"].as_i64().unwrap() as isize);
    assert_eq!(resolve_grid_restore_index(Some(&t(Some("b-0"), 1.0)), 0, find, None), indexes["emptyGrid"].as_i64().unwrap() as isize);
    assert_eq!(resolve_grid_restore_index(None, 4, find, None), indexes["noTarget"].as_i64().unwrap() as isize);

    let initial = &fixture["initialFocus"];
    assert_eq!(should_apply_initial_grid_focus(3, false, false, false), initial["clean"].as_bool().unwrap());
    assert_eq!(should_apply_initial_grid_focus(0, false, false, false), initial["empty"].as_bool().unwrap());
    assert_eq!(should_apply_initial_grid_focus(3, true, false, false), initial["already"].as_bool().unwrap());
    assert_eq!(should_apply_initial_grid_focus(3, false, true, false), initial["appliedRestore"].as_bool().unwrap());
    assert_eq!(should_apply_initial_grid_focus(3, false, false, true), initial["pendingRestore"].as_bool().unwrap());
}

#[test]
fn parse_grid_state_and_artist_state_exact() {
    let parsed = parse_stored_grid_view_state(Some(r#"{"focusedEntryKey":"song:x","focusedIndex":2,"dragX":3.5,"dragY":-4}"#)).unwrap();
    assert_eq!(parsed.focused_entry_key.as_deref(), Some("song:x"));
    assert_eq!(parsed.focused_index, Some(2.0));
    assert_eq!(parse_stored_grid_view_state(Some("not json")), None);
    assert_eq!(parse_stored_grid_view_state(Some("[]")), None);

    let artist = parse_stored_artist_grid_state(Some(r#"{"focusedIndex":4,"dragX":12.5,"dragY":-8}"#)).unwrap();
    assert_eq!(artist, StoredArtistGridNavigationState { focused_index: 4.0, drag_x: 12.5, drag_y: -8.0 });
    let defaulted = parse_stored_artist_grid_state(Some("{}")).unwrap();
    assert_eq!(defaulted.focused_index, 1.0);
    assert!(defaulted.drag_x.is_nan());
    assert!(defaulted.drag_y.is_nan());
    assert_eq!(parse_stored_artist_grid_state(Some("broken")), None);
}

fn album_item(id: i64) -> ArtistGridItem {
    ArtistGridItem {
        kind: ArtistGridItemKind::Album,
        id: json!(id),
        name: format!("album {id}"),
        cover_url: None,
        subtitle: None,
        description: None,
        raw_track: None,
        raw_track_index: None,
        raw_collection: Some(json!({"id": id})),
    }
}

#[test]
fn artist_initial_camera_and_restore_exact() {
    let fixture = fixture();
    let camera = initial_artist_camera(None, 285.0, 365.0);
    assert_eq!(camera.0, fixture["artistBiographyCamera"]["x"].as_f64().unwrap());
    assert_eq!(camera.1, fixture["artistBiographyCamera"]["y"].as_f64().unwrap());
    assert_eq!(initial_artist_camera(Some(StoredArtistGridNavigationState { focused_index: 2.0, drag_x: 11.0, drag_y: -13.0 }), 285.0, 365.0), (11.0, -13.0));

    let items = vec![
        ArtistGridItem { kind: ArtistGridItemKind::Avatar, id: json!(1), name: "avatar".into(), cover_url: None, subtitle: None, description: None, raw_track: None, raw_track_index: None, raw_collection: None },
        ArtistGridItem { kind: ArtistGridItemKind::Bio, id: json!(1), name: "bio".into(), cover_url: None, subtitle: None, description: None, raw_track: None, raw_track_index: None, raw_collection: None },
        album_item(2),
        album_item(3),
    ];
    let coords = build_artist_grid_coords(0, 2, 285.0, 365.0);

    let target = ArtistGridRestoreTarget {
        entry_key: Some("album:2".to_owned()),
        stored: Some(StoredArtistGridNavigationState { focused_index: 0.0, drag_x: 99.0, drag_y: 88.0 }),
    };
    let restored = resolve_artist_grid_restore(&target, &items, &coords).unwrap();
    assert_eq!(restored.restored_index, 2);
    assert!(!restored.keeps_stored_camera);
    assert_eq!((restored.camera_x, restored.camera_y), (-coords[2].base_x, -coords[2].base_y));

    let target = ArtistGridRestoreTarget {
        entry_key: Some("missing".to_owned()),
        stored: Some(StoredArtistGridNavigationState { focused_index: 1.0, drag_x: 99.0, drag_y: 88.0 }),
    };
    let restored = resolve_artist_grid_restore(&target, &items, &coords).unwrap();
    assert_eq!(restored.restored_index, 1);
    assert!(restored.keeps_stored_camera);
    assert_eq!((restored.camera_x, restored.camera_y), (99.0, 88.0));

    assert_eq!(artist_grid_persisted_index(-2, 4), 0);
    assert_eq!(artist_grid_persisted_index(99, 4), 3);
    assert_eq!(stored_artist_grid_state_json(1, 2.5, -3.0), r#"{"focusedIndex":1,"dragX":2.5,"dragY":-3.0}"#);
}
