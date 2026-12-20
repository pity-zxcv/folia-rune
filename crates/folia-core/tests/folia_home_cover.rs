//! Behavior tests for `folia_home.rs` (buildFoliaHomeGroups/getLocalCoverUrl/
//! resolveFoliaHomeActions) and `local_collection_cover.rs`, derived from the
//! upstream module contracts in `library/core/home/foliaHomeModel.ts` and
//! `library/core/collection/cover/localCollectionCover.ts`.

use folia_core::folia_home::*;
use folia_core::local_collection_cover::*;

fn song(id: &str, added_at: i64, asset: Option<&str>, online: Option<&str>, use_online: bool) -> CoverPickSong {
    CoverPickSong {
        id: id.to_owned(),
        added_at,
        use_online_cover: use_online,
        local_cover_asset_id: asset.map(str::to_owned),
        online_cover_url: online.map(str::to_owned),
    }
}

fn resolver<'a>(ids: &'a [&str]) -> impl Fn(Option<&str>, Option<u32>) -> Option<String> + 'a {
    move |asset, size| match asset {
        Some(id) if ids.contains(&id) => Some(format!("asset://{id}/{}", size.unwrap_or(0))),
        _ => None,
    }
}

#[test]
fn cover_url_picks_newest_song_with_a_cover() {
    let resolve = resolver(&["a1", "a2"]);
    let songs = vec![
        song("s-old", 100, Some("a1"), None, false),
        song("s-new-no-cover", 300, None, None, false),
        song("s-mid", 200, Some("a2"), None, false),
    ];
    // newest has no cover → mid wins, local asset resolved at 512
    assert_eq!(local_cover_url(&songs, &resolve).as_deref(), Some("asset://a2/512"));
}

#[test]
fn cover_url_online_preference() {
    let resolve = resolver(&["a1"]);
    let songs = vec![song("s", 100, Some("a1"), Some("https://img/x.jpg"), true)];
    assert_eq!(local_cover_url(&songs, &resolve).as_deref(), Some("https://img/x.jpg"));
    let songs = vec![song("s", 100, Some("a1"), Some("https://img/x.jpg"), false)];
    assert_eq!(local_cover_url(&songs, &resolve).as_deref(), Some("asset://a1/512"));
}

#[test]
fn folia_groups_favorite_first_and_track_count_adjusted() {
    let resolve = resolver(&["a1"]);
    let playlists = vec![
        FoliaPlaylistHomeSummary {
            id: "p2".into(), name: "Rock".into(), is_favorite: false,
            cover_local_song_ids: Some(vec!["s1".into(), "gone".into()]),
            entry_count: 10, cover_url: Some("https://img/pl.jpg".into()),
        },
        FoliaPlaylistHomeSummary {
            id: "p1".into(), name: "whatever".into(), is_favorite: true,
            cover_local_song_ids: None, entry_count: 3, cover_url: None,
        },
    ];
    let songs = vec![song("s1", 100, Some("a1"), None, false)];
    let groups = build_folia_home_groups(&playlists, &songs, "我喜欢的音乐", "Folia 歌单", &resolve);
    assert_eq!(groups.len(), 2);
    // favorite first, virtual, labeled by i18n not by its own name
    assert_eq!(groups[0].playlist_id, "p1");
    assert_eq!(groups[0].name, "我喜欢的音乐");
    assert!(groups[0].is_virtual);
    assert_eq!(groups[0].track_count, 3);
    // second: one of the two head songs is gone from the library
    assert_eq!(groups[1].track_count, 10 - (2 - 1));
    // automatic cover from the head local song beats the playlist's own
    assert_eq!(groups[1].cover_url.as_deref(), Some("asset://a1/512"));
    assert_eq!(groups[1].id, "playlist-p2");
}

#[test]
fn folia_actions_rules() {
    let actions = resolve_folia_home_actions(1, false);
    assert_eq!(actions.len(), 4);
    // reorder needs at least two besides the favorite
    assert!(actions[1].disabled);
    assert!(!resolve_folia_home_actions(2, false)[1].disabled);
    // importing: the import entry spins and is disabled with the other label
    let importing = resolve_folia_home_actions(3, true);
    assert_eq!(importing[2].label_key, "localMusic.importingPlaylist");
    assert!(importing[2].pending && importing[2].disabled);
    assert_eq!(importing[2].title_key, Some("localMusic.importPlaylist"));
}

// --- localCollectionCover ---

fn target(kind: &str, id: &str) -> LocalCollectionCoverTarget {
    LocalCollectionCoverTarget { kind: kind.to_owned(), id: id.to_owned(), ..Default::default() }
}

#[test]
fn cover_keys_per_collection_kind() {
    assert_eq!(local_collection_cover_key(&target("folder", "folder-Music/Rock")).as_deref(), Some("folder:Music/Rock"));
    // 「全部歌曲」: fixed id, name varies by language — key uses the id
    assert_eq!(local_collection_cover_key(&target("folder", "folder-__all-songs__")).as_deref(), Some("folder:__all-songs__"));
    // album prefers the entity id over the legacy tag-based group id
    let album = LocalCollectionCoverTarget { entity_id: Some("ent-9".into()), ..target("album", "album-xyz") };
    assert_eq!(local_collection_cover_key(&album).as_deref(), Some("album:ent-9"));
    assert_eq!(local_collection_cover_key(&target("album", "album-xyz")).as_deref(), Some("album:album-xyz"));
    // playlist prefers playlistId, else strips the prefix
    let pl = LocalCollectionCoverTarget { playlist_id: Some("pl-1".into()), ..target("playlist", "playlist-x") };
    assert_eq!(local_collection_cover_key(&pl).as_deref(), Some("playlist:pl-1"));
    assert_eq!(local_collection_cover_key(&target("playlist", "playlist-x")).as_deref(), Some("playlist:x"));
    // artists and online kinds cannot have one
    assert_eq!(local_collection_cover_key(&target("artist", "a")), None);
    assert!(!supports_local_collection_cover(&target("artist", "a")));
    assert!(supports_local_collection_cover(&target("folder", "folder-x")));
}

#[test]
fn cover_resolution_override_wins() {
    let mut overrides = std::collections::HashMap::new();
    overrides.insert("folder:Music".to_owned(), "custom.jpg".to_owned());
    let folder = target("folder", "folder-Music");
    assert_eq!(resolve_local_collection_cover(&folder, Some("auto.jpg"), &overrides), Some("custom.jpg"));
    assert_eq!(resolve_local_collection_cover(&target("artist", "a"), Some("auto.jpg"), &overrides), Some("auto.jpg"));
}

#[test]
fn poster_folder_rules() {
    // folder: itself, except the virtual all-songs card
    assert_eq!(
        resolve_local_collection_poster_folder(&target("folder", "folder-Music/Rock"), &[]).as_deref(),
        Some("Music/Rock")
    );
    let virtual_folder = LocalCollectionCoverTarget { is_virtual: true, ..target("folder", "folder-__all-songs__") };
    assert_eq!(resolve_local_collection_poster_folder(&virtual_folder, &[]), None);
    // album: only when every song shares one folder
    let album = target("album", "album-x");
    assert_eq!(
        resolve_local_collection_poster_folder(&album, &[Some("Music/A"), Some("Music/A")]).as_deref(),
        Some("Music/A")
    );
    assert_eq!(resolve_local_collection_poster_folder(&album, &[Some("Music/A"), Some("Music/B")]), None);
    assert_eq!(resolve_local_collection_poster_folder(&album, &[]), None);
    // playlist never
    assert_eq!(resolve_local_collection_poster_folder(&target("playlist", "playlist-x"), &[Some("Music/A")]), None);
}

#[test]
fn song_cover_candidates_preference_order() {
    let local = Some("asset://l".to_owned());
    let online = Some("https://img/o".to_owned());
    assert_eq!(resolve_local_song_cover_candidates(false, local.clone(), online.clone()), vec!["asset://l", "https://img/o"]);
    assert_eq!(resolve_local_song_cover_candidates(true, local.clone(), online.clone()), vec!["https://img/o", "asset://l"]);
    // missing side drops out
    assert_eq!(resolve_local_song_cover_candidates(false, None, online.clone()), vec!["https://img/o"]);
}

#[test]
fn cover_picks_merge_same_identity() {
    let songs = vec![
        ("s1".to_owned(), "One".to_owned(), vec!["img-a".to_owned()], Some("thumb-a".to_owned())),
        ("s2".to_owned(), "Two".to_owned(), vec!["img-a".to_owned()], Some("thumb-a".to_owned())),
        ("s3".to_owned(), "Three".to_owned(), vec![], None),
        ("s4".to_owned(), "Four".to_owned(), vec!["img-b".to_owned()], None),
    ];
    let picks = build_cover_picks(&songs);
    assert_eq!(picks.len(), 2);
    assert_eq!(picks[0].song_id, "s1");
    assert_eq!(picks[0].song_count, 2);
    assert_eq!(picks[0].cover_url, "thumb-a");
    // no thumbnail: the identity itself displays
    assert_eq!(picks[1].cover_url, "img-b");
    assert_eq!(picks[1].song_count, 1);
}

