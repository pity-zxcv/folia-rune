//! Fixture verification for `local_groups` against captured upstream output.

use folia_core::local_groups::{GroupableSong, LocalGroupLabels, build_local_home_groups};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../tests/localGroupsFixture.json")).expect("fixture json")
}

fn labels() -> LocalGroupLabels {
    LocalGroupLabels {
        all_songs: "All Songs".into(),
        unknown_album: "Unknown Album".into(),
        unknown_artist: "Unknown Artist".into(),
        folder: "Folder".into(),
        albums: "Albums".into(),
        artists: "Artists".into(),
    }
}

fn song(
    id: &str,
    folder: Option<&str>,
    album: Option<&str>,
    artists: &[&str],
    added_at: i64,
    cover: bool,
    disc: Option<u32>,
    track: Option<u32>,
    title: Option<&str>,
) -> GroupableSong {
    GroupableSong {
        id: id.into(),
        folder_name: folder.map(str::to_string),
        album_name: album.map(str::to_string),
        artist_names: artists.iter().map(|name| name.to_string()).collect(),
        added_at,
        has_cover: cover,
        disc_number: disc,
        track_number: track,
        title: title.map(str::to_string),
        file_name: format!("{id}.flac"),
        file_path: format!("/music/{id}.flac"),
    }
}

fn assert_group_list(actual: &[folia_core::local_groups::LocalGroup], expected: &Value, cover_prefix: &str) {
    let expected = expected.as_array().unwrap();
    assert_eq!(actual.len(), expected.len(), "group count");
    for (group, want) in actual.iter().zip(expected.iter()) {
        assert_eq!(group.id, want["id"].as_str().unwrap(), "id");
        assert_eq!(group.name, want["name"].as_str().unwrap(), "name of {}", want["id"]);
        assert_eq!(group.is_virtual, want["isVirtual"].as_bool().unwrap());
        assert_eq!(group.track_count, want["trackCount"].as_u64().unwrap() as usize);
        assert_eq!(group.description, want["description"].as_str().unwrap());
        let want_ids: Vec<String> = serde_json::from_value(want["songIds"].clone()).unwrap();
        assert_eq!(group.song_ids, want_ids, "song order of {}", want["id"]);
        // The port records the cover pick as a song id; the fixture records
        // the resolved url `cover://cov-<id>` — map one onto the other.
        match want["coverUrl"].as_str() {
            Some(url) => {
                let want_song = url.strip_prefix(cover_prefix).unwrap().strip_prefix("cov-").unwrap();
                assert_eq!(group.cover_song_id.as_deref(), Some(want_song), "cover of {}", want["id"]);
            }
            None => assert_eq!(group.cover_song_id, None, "no cover for {}", want["id"]),
        }
    }
}

#[test]
fn basic_scenario_exact() {
    let songs = vec![
        song("a", Some("Zeta"), Some("Album X"), &["One", "Two"], 100, true, None, None, None),
        song("b", Some("alpha"), Some("Album X"), &["One"], 200, false, None, None, None),
        song("c", Some("alpha"), None, &[], 300, true, None, None, None),
    ];
    let (folders, albums, artists) = build_local_home_groups(&songs, &labels());
    let f = &fixture()["basic"];
    assert_group_list(&folders, &f["folders"], "cover://");
    assert_group_list(&albums, &f["albums"], "cover://");
    assert_group_list(&artists, &f["artists"], "cover://");
}

#[test]
fn album_order_scenario_exact() {
    let songs = vec![
        song("t2", Some("F"), Some("Al"), &[], 0, false, None, Some(2), None),
        song("t1", Some("F"), Some("Al"), &[], 0, false, None, Some(1), None),
        song("d2t1", Some("F"), Some("Al"), &[], 0, false, Some(2), Some(1), None),
        song("unnum", Some("F"), Some("Al"), &[], 0, false, None, None, None),
        song("unnum2", Some("F"), Some("Al"), &[], 0, false, None, None, Some("Aardvark")),
    ];
    let (folders, albums, artists) = build_local_home_groups(&songs, &labels());
    let f = &fixture()["albumOrder"];
    assert_group_list(&folders, &f["folders"], "cover://");
    assert_group_list(&albums, &f["albums"], "cover://");
    assert_group_list(&artists, &f["artists"], "cover://");
}

#[test]
fn name_sort_scenario_exact() {
    let songs = vec![
        song("x1", Some("Album 10"), Some("A"), &[], 0, false, None, None, None),
        song("x2", Some("Album 2"), Some("A"), &[], 0, false, None, None, None),
        song("x3", Some("album 1"), Some("A"), &[], 0, false, None, None, None),
    ];
    let (folders, _, _) = build_local_home_groups(&songs, &labels());
    let f = &fixture()["nameSort"];
    assert_group_list(&folders, &f["folders"], "cover://");
}
