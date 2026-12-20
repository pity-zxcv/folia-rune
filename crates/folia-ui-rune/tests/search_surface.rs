//! Replication of upstream `test/unit/search/searchSources.test.ts` 1:1 plus
//! the dispatch/adapter/local-search helper scenarios from
//! `searchTrackActions.test.ts` and `searchCollectionAdapters.test.ts`
//! (provider-mod catalog-ref cases are host-resolved here — the ref itself is
//! an input — so those scenarios exercise the post-resolution assembly).

use std::collections::HashMap;

use folia_ui_rune::search_surface::*;

fn provider(provider_id: &str, signed_in: bool, configured: bool, requires_account: bool) -> SearchProvider {
    SearchProvider {
        provider_id: provider_id.to_owned(),
        configured,
        signed_in,
        requires_account,
        declared_access: None,
        can_search: true,
    }
}

fn test_providers() -> Vec<SearchProvider> {
    vec![
        provider("netease", true, true, true),
        provider("qq", false, true, true),
        provider("kugou", true, true, true),
        provider("spotify", true, false, true),
        SearchProvider { requires_account: false, ..provider("folium.mod.source", false, true, true) },
    ]
}

#[test]
fn lists_current_first_then_signed_in_and_accountless_then_library_sources() {
    let sources = resolve_search_sources(&test_providers(), "netease", true, true);
    assert_eq!(sources, vec!["netease", "kugou", "folium.mod.source", "local", "navidrome"]);
}

#[test]
fn lists_current_even_when_nobody_signed_in_to_it() {
    let sources = resolve_search_sources(&test_providers(), "qq", false, false);
    assert_eq!(sources, vec!["qq", "netease", "kugou", "folium.mod.source"]);
}

#[test]
fn leaves_out_unready_library_sources_and_unsigned_providers() {
    let sources = resolve_search_sources(&test_providers(), "kugou", false, false);
    assert!(!sources.contains(&"local".to_owned()));
    assert!(!sources.contains(&"navidrome".to_owned()));
    assert!(!sources.contains(&"qq".to_owned()));
    assert!(!sources.contains(&"spotify".to_owned()));
}

#[test]
fn leaves_out_platform_without_search_even_the_current_one() {
    let mut providers = test_providers();
    for provider in providers.iter_mut() {
        if provider.provider_id == "folium.mod.source" || provider.provider_id == "qq" {
            provider.can_search = false;
        }
    }
    assert_eq!(resolve_search_sources(&providers, "netease", true, false), vec!["netease", "kugou", "local"]);
    assert_eq!(resolve_search_sources(&providers, "qq", false, false), vec!["netease", "kugou"]);
}

#[test]
fn declared_access_overrides_requires_account() {
    // a Folium 2 source declaring search@1 access 'account' is skipped when unsigned
    // even if requiresAccount is false at the provider row.
    let declared = SearchProvider {
        declared_access: Some("account".to_owned()),
        requires_account: false,
        ..provider("modacc", false, true, false)
    };
    let providers = vec![provider("netease", true, true, true), declared];
    assert_eq!(resolve_search_sources(&providers, "netease", false, false), vec!["netease"]);
    // declaring 'anonymous' participates while unsigned even if requiresAccount is true
    let anon = SearchProvider {
        declared_access: Some("anonymous".to_owned()),
        ..provider("modanon", false, true, true)
    };
    let providers = vec![provider("netease", true, true, true), anon];
    assert_eq!(resolve_search_sources(&providers, "netease", false, false), vec!["netease", "modanon"]);
}

// --- dispatchSearchTrackAction scenarios ---

#[test]
fn dispatch_decision_matrix() {
    // local with the library song present
    assert_eq!(dispatch_search_track_decision(false, true, true, false, false), SearchTrackDispatch::Local);
    // online
    assert_eq!(dispatch_search_track_decision(false, false, false, false, false), SearchTrackDispatch::Online);
    // navidrome with and without a carrier
    assert_eq!(dispatch_search_track_decision(false, false, false, true, true), SearchTrackDispatch::Navidrome);
    assert_eq!(dispatch_search_track_decision(false, false, false, true, false), SearchTrackDispatch::NavidromeNoCarrier);
    // unavailable blocks everything
    assert_eq!(dispatch_search_track_decision(true, true, true, false, false), SearchTrackDispatch::Unavailable);
    assert_eq!(dispatch_search_track_decision(true, false, false, false, false), SearchTrackDispatch::Unavailable);
    // isLocal but the song is not in the library: upstream falls through to onOnline
    assert_eq!(dispatch_search_track_decision(false, true, false, false, false), SearchTrackDispatch::Online);
}

// --- collection adapters ---

#[test]
fn online_descriptors_use_the_resolved_ref() {
    let descriptor = search_item_collection(
        false, false, true, None, None, None,
        Some(("netease", "2")), "Artist", "artist", Some("https://example.com/cover.jpg".to_owned()),
    ).unwrap();
    assert_eq!(descriptor.source, "online");
    assert_eq!(descriptor.provider_id.as_deref(), Some("netease"));
    assert_eq!(descriptor.id, "2");
    assert_eq!(descriptor.kind, "artist");
    // no ref resolved: nothing opens (e.g. an artist the platform gave no id)
    assert!(search_item_collection(false, false, true, None, None, None, None, "Someone", "artist", None).is_none());
    // non-online non-local non-navidrome source: null
    assert!(search_item_collection(false, false, false, None, None, None, None, "X", "artist", None).is_none());
}

#[test]
fn local_descriptors_use_entity_ids_and_refuse_unresolved_links() {
    let descriptor = search_item_collection(
        true, false, false, Some("song-1"), Some("artist-1"), None, None,
        "Artist", "artist", None,
    ).unwrap();
    assert_eq!(descriptor.source, "local");
    assert_eq!(descriptor.id, "artist-1");
    assert_eq!(descriptor.entity_id.as_deref(), Some("artist-1"));
    assert_eq!(descriptor.song_ids, vec!["song-1"]);
    // no entity id: null
    assert!(search_item_collection(true, false, false, Some("song-1"), None, None, None, "Album", "album", None).is_none());
}

#[test]
fn navidrome_descriptors_use_carrier_ids() {
    let artist = search_item_collection(
        false, true, false, None, None, Some("artist-1"), None, "Artist", "artist", None,
    ).unwrap();
    assert_eq!(artist.source, "navidrome");
    assert_eq!(artist.id, "artist-1");
    let album = search_item_collection(
        false, true, false, None, None, Some("album-1"), None, "Album", "album", None,
    ).unwrap();
    assert_eq!(album.id, "album-1");
    assert!(search_item_collection(false, true, false, None, None, None, None, "Artist", "artist", None).is_none());
}

// --- localSearchCollections helpers ---

#[test]
fn song_artists_follow_merged_entities() {
    let mut entities = HashMap::new();
    entities.insert("artist-1".to_owned(), serde_json::json!({"id": "artist-1", "kind": "artist", "displayName": "夜车"}));
    // merged-away entity redirects to artist-1
    entities.insert("artist-old".to_owned(), serde_json::json!({"id": "artist-old", "kind": "artist", "displayName": "old", "mergedInto": "artist-1"}));
    entities.insert("album-1".to_owned(), serde_json::json!({"id": "album-1", "kind": "album", "displayName": "not an artist"}));
    let assignments = vec![
        ("song-1".to_owned(), vec!["artist-1".to_owned()]),
        ("song-2".to_owned(), vec!["album-1".to_owned()]), // not an artist: skipped
    ];
    let map = build_song_artists(&assignments, &entities);
    assert_eq!(map["song-1"][0].name, "夜车");
    assert!(map.get("song-2").is_none());
}

#[test]
fn album_artists_union_dedupes_in_first_appearance_order() {
    let mut song_artists = HashMap::new();
    let artist = |id: &str, name: &str| SearchArtist { id: id.to_owned(), entity_id: id.to_owned(), name: name.to_owned() };
    song_artists.insert("s1".to_owned(), vec![artist("a1", "A"), artist("a2", "B")]);
    song_artists.insert("s2".to_owned(), vec![artist("a2", "B"), artist("a3", "C")]);
    let union = album_artists_of(&["s1".to_owned(), "s2".to_owned()], &song_artists);
    assert_eq!(union.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["a1", "a2", "a3"]);
}

#[test]
fn reader_memo_semantics() {
    let mut memo = LocalSearchReaderMemo::new();
    // groups build once
    assert!(memo.take_groups_build());
    assert!(!memo.take_groups_build());
    assert!(memo.take_playlist_groups_build());
    assert!(!memo.take_playlist_groups_build());
    assert!(memo.take_song_artists_build());
    assert!(!memo.take_song_artists_build());
    // album list rebuilds only when the cover snapshot changed
    assert!(memo.albums_stale(&"snap-1".to_string()));
    assert!(!memo.albums_stale(&"snap-1".to_string()));
    assert!(memo.albums_stale(&"snap-2".to_string()));
}
