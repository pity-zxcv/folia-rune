//! Fixture verification for artist surface pure rules against Electron
//! `artistSurface.ts` / `artistModel.ts`, captured through upstream vitest.

use folia_ui_rune::artist_surface::*;
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("artistSurfaceFixture.json")).expect("fixture json")
}

fn action_list(values: &[String]) -> Vec<ArtistActionId> {
    values.iter().map(|action| serde_json::from_value(Value::String(action.clone())).unwrap()).collect()
}

fn surface_action_strings(actions: Vec<ArtistSurfaceActionId>) -> Vec<String> {
    actions.into_iter().map(ArtistSurfaceActionId::as_str).map(str::to_owned).collect()
}

fn artist_action_strings(actions: Vec<ArtistActionId>) -> Vec<String> {
    actions.into_iter().map(ArtistActionId::as_str).map(str::to_owned).collect()
}

#[test]
fn artist_capabilities_and_surface_actions_exact() {
    let fixture = fixture();
    let all_declared = fixture["allArtistActionIds"].as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let all_declared = action_list(&all_declared);
    let filtered_declared = action_list(&["play-scope".to_owned(), "edit-entity".to_owned()]);

    for case in fixture["capabilityCases"].as_array().unwrap() {
        let input = &case["input"];
        let snapshot = input.get("snapshot").filter(|snapshot| !snapshot.is_null());
        let capabilities = resolve_artist_capabilities(
            &input["collection"],
            snapshot,
            input["playableTopSongCount"].as_u64().unwrap() as usize,
            input["queueableTopSongCount"].as_u64().unwrap() as usize,
        );
        let actual = json!({
            "capabilities": serde_json::to_value(capabilities).unwrap(),
            "surfaceActions": surface_action_strings(resolve_artist_surface_actions(&capabilities, None)),
            "surfaceActionsAllDeclared": surface_action_strings(resolve_artist_surface_actions(&capabilities, Some(&all_declared))),
            "surfaceActionsFiltered": surface_action_strings(resolve_artist_surface_actions(&capabilities, Some(&filtered_declared))),
            "offeredAllDeclared": artist_action_strings(resolve_offered_artist_actions(&all_declared, &capabilities)),
        });
        assert_eq!(actual, case["output"], "case {}", case["id"]);
    }
}

#[test]
fn artist_album_filtering_exact() {
    let fixture = fixture();
    let albums = fixture["filterAlbums"].as_array().unwrap();
    for case in fixture["filterCases"].as_array().unwrap() {
        let filtered = filter_artist_albums(albums, case["query"].as_str().unwrap());
        let ids = filtered.iter().map(|album| album["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        let expected = case["outputIds"].as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(ids, expected, "query {:?}", case["query"]);
    }
}

#[test]
fn artist_album_cover_and_link_exact() {
    let fixture = fixture();
    for case in fixture["coverCases"].as_array().unwrap() {
        let input = case["input"].as_str();
        let album = match input {
            Some(input) => json!({ "coverUrl": input }),
            None => json!({ "coverUrl": Value::Null }),
        };
        let actual = artist_album_cover_url(&album);
        let expected = case["output"].as_str().map(str::to_owned);
        assert_eq!(actual, expected, "cover case {:?}", case["input"]);
    }

    for case in fixture["albumLinkCases"].as_array().unwrap() {
        let actual = artist_album_link(&case["album"], &case["artist"]);
        assert_eq!(actual, case["output"], "album link case {}", case["id"]);
    }
}

#[test]
fn artist_session_and_entry_keys_exact() {
    let fixture = fixture();
    let keys = &fixture["keys"];
    let descriptor = json!({ "source": "online", "providerId": "p", "type": "artist", "id": 7, "name": "X" });
    let local_descriptor = json!({ "source": "local", "type": "artist", "id": "rewritten", "name": "L" });
    assert_eq!(artist_session_key(&descriptor, Some("resource-key")), keys["sessionResource"]);
    assert_eq!(artist_session_key(&descriptor, None), keys["sessionFallback"]);
    assert_eq!(artist_session_key(&local_descriptor, Some("local:artist:original")), keys["localResource"]);

    let song3 = json!({ "id": 3, "name": "Song 3", "artists": [], "album": { "id": 1, "name": "A" }, "duration": 1000 });
    let online_ref = json!({ "id": "m1", "sourceRef": { "kind": "online", "providerId": "qq", "mediaId": "m1" }, "name": "N", "artists": [], "duration": 1 });
    let local_ref = json!({ "id": 9, "isLocal": true, "localRef": { "songId": "local-9" }, "name": "L", "artists": [], "duration": 1 });
    assert_eq!(artist_song_entry_key(&song3), keys["song3"]);
    assert_eq!(artist_song_entry_key(&online_ref), keys["songOnlineRef"]);
    assert_eq!(artist_song_entry_key(&local_ref), keys["songLocalRef"]);
    assert_eq!(artist_album_entry_key(&json!({ "id": 42 })), keys["album42"]);

    let inputs = [Some("song:abc"), Some("album:42"), None, None, Some("intro"), Some("song:"), Some("album:")];
    let actual = inputs.into_iter().map(|input| artist_entry_pane(input)).collect::<Vec<_>>();
    let expected = keys["panes"].as_array().unwrap().iter().map(|pane| pane.as_str()).collect::<Vec<_>>();
    assert_eq!(actual, expected);
}

#[test]
fn artist_songs_collection_exact() {
    let fixture = fixture();
    let collection = json!({
        "source": "online", "providerId": "p", "type": "artist", "id": "a1", "name": "Artist", "coverUrl": "collection-cover"
    });
    let detail = json!({ "name": "Detail Name", "coverUrl": "detail-cover", "trackCount": 88 });
    assert_eq!(artist_songs_collection(&collection, Some(&detail), "All songs").unwrap(), fixture["allSongs"]["online"]);
    assert_eq!(artist_songs_collection(&collection, None, "All songs").unwrap(), fixture["allSongs"]["noDetail"]);
    let local = json!({ "source": "local", "type": "artist", "id": "a1", "name": "Artist" });
    assert!(artist_songs_collection(&local, None, "All songs").is_none());
}

#[test]
fn surface_action_source_mapping_exact() {
    let fixture = fixture();
    let mapping = fixture["surfaceActionSources"].as_object().unwrap();
    assert_eq!(mapping.len(), ArtistSurfaceActionId::ORDER.len());
    for action in ArtistSurfaceActionId::ORDER {
        assert_eq!(mapping[action.as_str()].as_str().unwrap(), action.source_action().as_str());
    }
}
