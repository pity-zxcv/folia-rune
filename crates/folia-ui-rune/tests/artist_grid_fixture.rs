//! Fixture verification for the artist detail grid against Electron
//! `ArtistGridView.tsx`, captured through upstream vitest.

use folia_ui_rune::artist_grid::*;
use serde_json::Value;
use std::collections::HashSet;

fn fixture() -> Value {
    serde_json::from_str(include_str!("artistGridFixture.json")).expect("fixture json")
}

fn close(actual: f64, expected: f64, label: &str) {
    assert!((actual - expected).abs() <= 1e-9, "{label}: actual {actual} vs expected {expected}");
}

#[test]
fn artist_grid_coords_exact() {
    let f = fixture();
    for case in f["cases"].as_array().unwrap() {
        let input = &case["input"];
        let coords = build_artist_grid_coords(
            input["songCount"].as_u64().unwrap() as usize,
            input["albumCount"].as_u64().unwrap() as usize,
            input["spacingX"].as_f64().unwrap(),
            input["spacingY"].as_f64().unwrap(),
        );
        let expected = case["coords"].as_array().unwrap();
        assert_eq!(coords.len(), expected.len());
        for (actual, expected) in coords.iter().zip(expected) {
            assert_eq!(actual.index, expected["index"].as_u64().unwrap() as usize);
            assert_eq!(actual.cube.x, expected["cube"]["x"].as_i64().unwrap() as i32);
            assert_eq!(actual.cube.y, expected["cube"]["y"].as_i64().unwrap() as i32);
            assert_eq!(actual.cube.z, expected["cube"]["z"].as_i64().unwrap() as i32);
            close(actual.base_x, expected["baseX"].as_f64().unwrap(), "baseX");
            close(actual.base_y, expected["baseY"].as_f64().unwrap(), "baseY");
        }
    }
}

#[test]
fn artist_layout_breakpoints_exact() {
    let f = fixture();
    for expected in f["layoutBoxes"].as_array().unwrap() {
        let actual = resolve_artist_grid_card_box(expected["width"].as_f64().unwrap());
        close(actual.card_width, expected["cardWidth"].as_f64().unwrap(), "cardWidth");
        close(actual.card_height, expected["cardHeight"].as_f64().unwrap(), "cardHeight");
        close(actual.spacing_x, expected["spacingX"].as_f64().unwrap(), "spacingX");
        close(actual.spacing_y, expected["spacingY"].as_f64().unwrap(), "spacingY");
        close(actual.max_distance, expected["maxDistance"].as_f64().unwrap(), "maxDistance");
        close(actual.lod_start, expected["lodStart"].as_f64().unwrap(), "lodStart");
        close(actual.lod_end, expected["lodEnd"].as_f64().unwrap(), "lodEnd");
        close(actual.avatar_size, expected["avatarSize"].as_f64().unwrap(), "avatarSize");
        close(actual.bio_width, expected["bioWidth"].as_f64().unwrap(), "bioWidth");
        close(actual.bio_height, expected["bioHeight"].as_f64().unwrap(), "bioHeight");
    }
}

#[test]
fn square_layout_boxes_exact() {
    let f = fixture();
    for expected in f["squareLayoutBoxes"].as_array().unwrap() {
        let actual = resolve_artist_grid_card_box(expected["width"].as_f64().unwrap()).squared();
        close(actual.card_width, expected["cardWidth"].as_f64().unwrap(), "square cardWidth");
        close(actual.card_height, expected["cardHeight"].as_f64().unwrap(), "square cardHeight");
        close(actual.spacing_x, expected["spacingX"].as_f64().unwrap(), "square spacingX");
        close(actual.spacing_y, expected["spacingY"].as_f64().unwrap(), "square spacingY");
        close(actual.max_distance, expected["maxDistance"].as_f64().unwrap(), "square maxDistance");
        close(actual.lod_start, expected["lodStart"].as_f64().unwrap(), "square lodStart");
        close(actual.lod_end, expected["lodEnd"].as_f64().unwrap(), "square lodEnd");
        close(actual.avatar_size, expected["avatarSize"].as_f64().unwrap(), "square avatarSize");
        close(actual.bio_width, expected["bioWidth"].as_f64().unwrap(), "square bioWidth");
        close(actual.bio_height, expected["bioHeight"].as_f64().unwrap(), "square bioHeight");
    }
}

#[test]
fn appended_albums_keep_existing_coordinates_stable() {
    let first = build_artist_grid_coords(10, 5, 250.0, 320.0);
    let extended = build_artist_grid_coords(10, 25, 250.0, 320.0);
    assert_eq!(&extended[..first.len()], &first[..]);

    let unique: HashSet<_> = extended.iter().map(|coord| (coord.cube.x, coord.cube.y, coord.cube.z)).collect();
    assert_eq!(unique.len(), extended.len());
}

#[test]
fn storage_key_exact() {
    assert_eq!(artist_grid_state_storage_key("online:p:artist:7"), "folia_artist_grid_state:v2:online:p:artist:7");
}

fn canonical_cover(song: &Value) -> Option<String> {
    song.get("album").and_then(|album| album.get("coverUrl")).and_then(Value::as_str).filter(|url| !url.is_empty()).map(str::to_owned)
}

#[test]
fn artist_grid_item_construction_exact() {
    let detail = serde_json::json!({
        "name": "Artist Name",
        "coverUrl": "https://img/artist.jpg",
        "description": "First line\nSecond line",
        "aliases": ["Alias One", "Alias Two"],
        "trackCount": 21,
        "albumCount": 2
    });
    let collection = serde_json::json!({ "source": "online", "providerId": "qq", "type": "artist", "id": "ar1", "name": "Artist Name" });
    let songs = vec![
        serde_json::json!({
            "id": 101, "name": "Song One", "durationMs": 61000,
            "artists": [{ "name": "A" }, { "name": "B" }],
            "album": { "id": "al1", "name": "Album One", "coverUrl": "https://img/s1.jpg" }
        }),
        serde_json::json!({
            "id": "102", "name": "Song Two", "durationMs": 62000,
            "artists": [],
            "album": { "id": "al2", "name": "Album Two" }
        }),
    ];
    let albums = vec![serde_json::json!({
        "id": "al1", "name": "Album One", "coverUrl": "http://img.example/al.jpg",
        "publishedAt": 1685577600000.0, "providerSpecific": { "kept": true }
    })];
    let album_items = build_artist_album_grid_items(&albums, &collection);
    assert_eq!(album_items.len(), 1);
    assert_eq!(album_items[0].kind, ArtistGridItemKind::Album);
    assert_eq!(album_items[0].cover_url.as_deref(), Some("https://img.example/al.jpg"));
    assert_eq!(album_items[0].description.as_deref(), Some("2023"));
    assert_eq!(album_items[0].raw_collection.as_ref().unwrap()["type"], "album");
    assert_eq!(album_items[0].raw_collection.as_ref().unwrap()["source"], "online");
    assert_eq!(album_items[0].raw_collection.as_ref().unwrap()["providerId"], "qq");
    assert_eq!(album_items[0].raw_collection.as_ref().unwrap()["providerSpecific"]["kept"], true);

    let items = build_artist_grid_items(Some(&detail), false, &songs, &album_items, canonical_cover);
    assert_eq!(items.len(), 2 + songs.len() + albums.len());
    assert_eq!(items[0].kind, ArtistGridItemKind::Avatar);
    assert_eq!(items[0].id, "__artist_avatar__");
    assert_eq!(items[0].name, "");
    assert_eq!(items[0].cover_url.as_deref(), Some("https://img/artist.jpg"));
    assert!(artist_grid_item_entry_key(Some(&items[0])).is_none());

    assert_eq!(items[1].kind, ArtistGridItemKind::Bio);
    assert_eq!(items[1].id, "__artist_bio__");
    assert_eq!(items[1].name, "Artist Name");
    assert_eq!(items[1].subtitle.as_deref(), Some("Alias One"));
    assert_eq!(items[1].description.as_deref(), Some("First line\nSecond line"));
    assert!(artist_grid_item_entry_key(Some(&items[1])).is_none());

    assert_eq!(items[2].kind, ArtistGridItemKind::Song);
    assert_eq!(items[2].id, 101);
    assert_eq!(items[2].subtitle.as_deref(), Some("1"));
    assert_eq!(items[2].description.as_deref(), Some("A/B"));
    assert_eq!(items[2].cover_url.as_deref(), Some("https://img/s1.jpg"));
    assert_eq!(items[2].raw_track_index, Some(0));
    assert_eq!(artist_grid_item_entry_key(Some(&items[2])).as_deref(), Some("song:online:netease:101"));

    assert_eq!(items[3].description.as_deref(), Some(""));
    assert_eq!(items[3].subtitle.as_deref(), Some("2"));
    assert_eq!(items[4].kind, ArtistGridItemKind::Album);
    assert_eq!(artist_grid_item_entry_key(Some(&items[4])).as_deref(), Some("album:al1"));
}

#[test]
fn artist_grid_item_loading_edges_exact() {
    let loading = build_artist_grid_items(None, true, &[], &[], |_| None);
    assert_eq!(loading.len(), 1);
    assert_eq!(loading[0].kind, ArtistGridItemKind::Avatar);
    assert!(loading[0].cover_url.is_none());
    assert!(build_artist_grid_items(None, false, &[], &[], |_| None).is_empty());
}
