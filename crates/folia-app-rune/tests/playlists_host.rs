//! GPU-free tests for the local playlist host and the local add-to-playlist path.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use folia_app_rune::state::{AppState, NavSurface};
use folia_library::Library;
use folia_shell_rune::shared::ShellShared;
use folia_ui_rune::collection::CollectionTrack;

struct Fixture {
    state: AppState,
    dir: PathBuf,
    db: PathBuf,
    track_a: i64,
    track_b: i64,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn setup() -> Fixture {
    let dir = std::env::temp_dir().join(format!(
        "folia-playlist-host-test-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_nanos()).unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let db = dir.join("library.db");
    let library = Library::open(&db).expect("library opens");
    library
        .conn_ref_for_tests()
        .execute_batch(
            "INSERT INTO tracks (path, title, artist, album, album_artist, track_no, disc_no, duration, size, mtime,
             replay_gain_track, replay_gain_album) VALUES ('a.mp3', 'A', NULL, NULL, NULL, NULL, NULL, 1.0, 1, 1, NULL, NULL);
             INSERT INTO tracks (path, title, artist, album, album_artist, track_no, disc_no, duration, size, mtime,
             replay_gain_track, replay_gain_album) VALUES ('b.mp3', 'B', NULL, NULL, NULL, NULL, NULL, 1.0, 1, 1, NULL, NULL);",
        )
        .expect("fixture tracks inserted");
    let tracks = library.tracks().expect("tracks read");
    let track_a = tracks.iter().find(|track| track.title == "A").expect("track A").id;
    let track_b = tracks.iter().find(|track| track.title == "B").expect("track B").id;
    drop(library);

    let mut state = AppState::new(ShellShared::new());
    state.library_db = Some(db.clone());
    state.library_tracks = tracks.clone();
    state.library_rows = tracks
        .iter()
        .map(|track| CollectionTrack {
            liked: false,
            online: track.online.as_ref().map(|online| (online.provider.clone(), online.id.clone())),
            artists: track.artist.clone().into_iter().flat_map(|artist| artist.split(", ").map(str::to_owned).collect::<Vec<_>>()).collect(),
            cover_url: track.cover_url.clone(),
            listen_count: None,
            id: track.id,
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            duration: track.duration,
            cover: None,
            file_name: track.path.file_name().map(|name| name.to_string_lossy().to_string()),
            file_path: Some(track.path.to_string_lossy().to_string()),
            file_last_modified: Some(track.mtime),
            disc_number: track.disc_no,
            track_number: track.track_no,
            aliases: Vec::new(),
            translated_names: Vec::new(),
        })
        .collect();
    state.library_rebuild_groups();
    state.collection.tracks = state.library_rows.clone();
    Fixture { state, dir, db, track_a, track_b }
}

fn playlist_id(library: &Library, name: &str) -> i64 {
    library.playlists().expect("playlists list").into_iter().find(|playlist| playlist.name == name).map(|playlist| playlist.id).expect("playlist exists")
}

fn create_via_host(state: &mut AppState, name: &str) -> i64 {
    if state.playlist_host.is_none() {
        state.open_playlist_host();
    }
    state.playlist_host_begin_create();
    state.playlist_host.as_mut().expect("host open").create_edit = rune::TextEdit::new(name);
    state.playlist_host_submit_create();
    state.playlist_host.as_ref().expect("host open").rows.iter().find(|row| row.name == name).map(|row| row.id).expect("created playlist row")
}

#[test]
fn playlist_host_creates_renames_reorders_and_deletes() {
    let mut fx = setup();
    fx.state.open_playlist_host();
    assert!(fx.state.playlist_host.as_ref().expect("open").rows.is_empty(), "no playlists yet");

    let mix = create_via_host(&mut fx.state, "Mix");
    let road = create_via_host(&mut fx.state, "Road");
    assert_eq!(fx.state.playlist_host.as_ref().expect("open").rows.len(), 2);

    fx.state.playlist_host_move_playlist(road, true);
    let names: Vec<String> = fx.state.playlist_host.as_ref().expect("open").rows.iter().map(|row| row.name.clone()).collect();
    assert_eq!(names, vec!["Road".to_owned(), "Mix".to_owned()], "up moves among non-favorite playlists");
    assert_eq!(fx.state.playlist_order.first().copied(), Some(road), "new order is kept in memory (ephemeral test store)");

    fx.state.playlist_host_begin_rename(mix);
    assert_eq!(fx.state.playlist_host.as_ref().expect("open").rename_edit.text, "Mix", "rename seeds the current name");
    fx.state.playlist_host.as_mut().expect("open").rename_edit = rune::TextEdit::new("Mix Renamed");
    fx.state.playlist_host_submit_rename(mix);
    assert!(fx.state.playlist_host.as_ref().expect("open").rows.iter().any(|row| row.name == "Mix Renamed"));

    fx.state.playlist_host_request_delete(road);
    assert_eq!(fx.state.playlist_host.as_ref().expect("open").deleting, Some(road));
    fx.state.playlist_host_confirm_delete();
    let remaining = Library::open(&fx.db).expect("db").playlists().expect("playlists");
    assert!(remaining.iter().all(|playlist| playlist.id != road), "delete removes the playlist");
    assert!(remaining.iter().any(|playlist| playlist.id == mix && playlist.name == "Mix Renamed"));

    // The liked-songs list is pinned first, cannot be renamed or deleted, and
    // rejects those actions with a visible error instead of corrupting it.
    let favorite = Library::open(&fx.db).expect("db").favorite_playlist().expect("favorite playlist");
    fx.state.playlist_host_refresh();
    assert_eq!(fx.state.playlist_host.as_ref().expect("open").rows.first().map(|row| row.id), Some(favorite.id));
    fx.state.playlist_host_request_delete(favorite.id);
    assert!(fx.state.playlist_host.as_ref().expect("open").error.is_some());
    assert!(fx.state.playlist_host.as_ref().expect("open").deleting.is_none());
    fx.state.playlist_host_begin_rename(favorite.id);
    assert!(fx.state.playlist_host.as_ref().expect("open").error.is_some());
    assert!(fx.state.playlist_host.as_ref().expect("open").renaming.is_none());

    fx.state.close_playlist_host();
    assert!(fx.state.playlist_host.is_none());
}

#[test]
fn local_add_to_playlist_lists_playlists_and_creates_new_ones() {
    let mut fx = setup();
    let mix = create_via_host(&mut fx.state, "Mix");
    let _ = mix;
    let road = create_via_host(&mut fx.state, "Road");

    fx.state.open_add_picker_for_local(fx.track_a, "A".to_owned(), String::new());
    let entries: Vec<(String, Option<i64>)> = fx
        .state
        .add_picker
        .as_ref()
        .expect("picker open")
        .entries
        .iter()
        .map(|entry| (entry.name.clone(), entry.playlist_id))
        .collect();
    assert!(entries.iter().any(|(name, id)| name == "Road" && *id == Some(road)), "local playlists are offered");
    assert!(fx.state.add_picker.as_ref().expect("picker open").online.is_none());
    let road_index = fx.state.add_picker.as_ref().expect("picker open").entries.iter().position(|entry| entry.playlist_id == Some(road)).expect("road row");
    fx.state.add_picker_pick(road_index);
    assert!(fx.state.add_picker.is_none(), "a pick closes the dialog");
    let tracks = Library::open(&fx.db).expect("db").playlist_tracks(road).expect("playlist tracks");
    assert!(tracks.iter().any(|track| track.id == fx.track_a), "the local song was added to the playlist");

    fx.state.open_add_picker_for_local(fx.track_b, "B".to_owned(), String::new());
    fx.state.add_picker_begin_create();
    fx.state.add_picker.as_mut().expect("picker open").create_edit = rune::TextEdit::new("Fresh");
    fx.state.add_picker_submit_create();
    let library = Library::open(&fx.db).expect("db");
    let fresh = playlist_id(&library, "Fresh");
    let fresh_tracks = library.playlist_tracks(fresh).expect("fresh tracks");
    assert_eq!(fresh_tracks.iter().map(|track| track.id).collect::<Vec<_>>(), vec![fx.track_b]);

    // Pickers opened from the player slot path answer local songs too.
    fx.state.play_collection_track(0);
    fx.state.open_add_picker();
    assert!(fx.state.add_picker.as_ref().expect("picker open").track_id.is_some());
    fx.state.close_add_picker();
}

#[test]
fn playlists_appear_on_the_home_wall_and_open_as_ordered_collections() {
    let mut fx = setup();
    let mix = create_via_host(&mut fx.state, "Mix");
    fx.state.local_playlist_add(mix, fx.track_b);
    fx.state.local_playlist_add(mix, fx.track_a);
    let expected_order = Library::open(&fx.db).expect("db").playlist_tracks(mix).expect("tracks").iter().map(|track| track.id).collect::<Vec<_>>();
    fx.state.library_rebuild_groups();

    let group = fx
        .state
        .library_nav
        .folders
        .iter()
        .find(|group| group.id == format!("playlist-{mix}"))
        .expect("playlist card group");
    assert_eq!(group.name, "Mix");
    assert!(!group.description.is_empty(), "playlist cards carry the localized playlist kind label");
    assert_eq!(group.song_ids.iter().filter_map(|id| id.parse::<i64>().ok()).collect::<Vec<_>>(), expected_order);

    fx.state.library_rebuild_groups();
    let section_index = fx.state.home_sections.iter().position(|section| section.key == "folders").expect("folders section");
    let card_index = fx
        .state
        .home_sections
        .get(section_index)
        .and_then(|section| section.cards.iter().position(|card| card.id == format!("playlist-{mix}")))
        .expect("playlist home card");
    let (card_name, card_count) = {
        let card = &fx.state.home_sections[section_index].cards[card_index];
        (card.name.clone(), card.track_count)
    };
    assert_eq!(card_name, "Mix");
    assert_eq!(card_count, 2);
    fx.state.home_active_section = section_index;
    fx.state.library_open_group(&format!("playlist-{mix}"));
    assert_eq!(fx.state.library_nav.depth(), 1);
    assert_eq!(fx.state.collection.tracks.len(), 2);
    assert_eq!(fx.state.collection.tracks.iter().map(|row| row.id).collect::<Vec<_>>(), expected_order);
    let _ = card_index;
}

#[test]
fn playlist_tracks_reorder_remove_and_play() {
    let mut fx = setup();
    let ordered = create_via_host(&mut fx.state, "Ordered");
    fx.state.local_playlist_add(ordered, fx.track_a);
    fx.state.local_playlist_add(ordered, fx.track_b);
    fx.state.playlist_host_select(ordered);
    let before: Vec<i64> = fx.state.playlist_host.as_ref().expect("open").tracks.iter().map(|track| track.id).collect();
    assert_eq!(before, vec![fx.track_a, fx.track_b]);
    fx.state.playlist_host_move_track(1, true);
    let after: Vec<i64> = fx.state.playlist_host.as_ref().expect("open").tracks.iter().map(|track| track.id).collect();
    assert_eq!(after, vec![fx.track_b, fx.track_a], "moving the second entry up swaps the order");
    fx.state.playlist_host_remove_track(0);
    let left: Vec<i64> = fx.state.playlist_host.as_ref().expect("open").tracks.iter().map(|track| track.id).collect();
    assert_eq!(left, vec![fx.track_a], "removing the entry deletes it from the playlist");

    fx.state.playlist_host_play(0);
    assert_eq!(fx.state.nav, NavSurface::Player, "playback lands on the player view from the collection");
    assert_eq!(fx.state.playback.current().map(|track| track.id), Some(fx.track_a));
    assert_eq!(fx.state.queue_tracks.iter().map(|track| track.id).collect::<Vec<_>>(), vec![fx.track_a]);
}

#[test]
fn playlist_host_overlay_and_palette_commands_open_it() {
    let mut fx = setup();
    assert!(folia_app_rune::playlist_host::playlist_host_overlay(&fx.state, (1280.0, 800.0)).is_none());
    let command = folia_app_rune::palette::COMMANDS
        .iter()
        .find(|command| command.upstream_id == "home-playlist")
        .expect("home-playlist registered");
    assert!(folia_app_rune::palette::execute(&mut fx.state, command.id, ""));
    assert_eq!(fx.state.nav, NavSurface::Collection, "the home tab command navigates home");
    assert!(fx.state.playlist_host.is_some());
    assert!(folia_app_rune::playlist_host::playlist_host_overlay(&fx.state, (1280.0, 800.0)).is_some());
    let folia = folia_app_rune::palette::COMMANDS
        .iter()
        .find(|command| command.upstream_id == "home-folia")
        .expect("home-folia registered");
    fx.state.close_playlist_host();
    assert!(folia_app_rune::palette::execute(&mut fx.state, folia.id, ""));
    assert!(fx.state.playlist_host.is_some());
}
