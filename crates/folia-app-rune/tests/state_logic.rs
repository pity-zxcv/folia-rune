//! GPU-free logic tests: navigation surface transitions, collection
//! toggles, theme-override luminance math and wall pan accumulation.
//! These run anywhere — the GPU stepper tests in `collection.rs` cover
//! the rendered input path on hardware that can run one.

use folia_app_rune::state::{AppState, NavSurface, resolve_startup_view};
use folia_store::PlaybackEntryView;
use folia_app_rune::{MinimizeAction, resolve_minimize_action};
use folia_shell_rune::shared::ShellShared;
use folia_ui_rune::collection::CollectionScreen;
use folia_ui_rune::hexwall::HexWall;

fn state() -> AppState {
    AppState::new(ShellShared::new())
}

#[test]
fn nav_opens_to_collection_and_closes_to_player() {
    let mut s = state();
    assert!(matches!(s.nav, NavSurface::Player));
    assert!(s.collection.entered_at.is_none());
    s.open_collection();
    assert!(matches!(s.nav, NavSurface::Collection));
    assert!(s.collection.entered_at.is_some(), "morph cascade needs the entry instant");
    s.close_collection();
    assert!(matches!(s.nav, NavSurface::Player));
}

#[test]
fn collection_toggles_flip_independent_flags() {
    let mut s = state();
    assert!(!s.collection.info_open && !s.collection.list_open);
    s.collection_toggle_info_open();
    assert!(s.collection.info_open && !s.collection.list_open);
    s.collection_toggle_list_open();
    assert!(s.collection.info_open && s.collection.list_open);
    s.collection_toggle_info_open();
    assert!(!s.collection.info_open && s.collection.list_open);
}

#[test]
fn collection_reduced_motion_negates_morph_setting() {
    let mut s = state();
    s.settings.graphics.motion.collection_morph = true;
    assert!(!s.collection_reduced_motion());
    s.settings.graphics.motion.collection_morph = false;
    assert!(s.collection_reduced_motion());
}

#[test]
fn wall_pan_accumulates_deltas() {
    let mut s = state();
    let (x0, y0) = s.wall_offsets();
    s.wall_pan(12.0, -7.5);
    let (x1, y1) = s.wall_offsets();
    assert!((x1 - x0 - 12.0).abs() < 1e-5 && (y1 - y0 + 7.5).abs() < 1e-5);
    s.wall_pan(-12.0, 7.5);
    let (x2, y2) = s.wall_offsets();
    assert!((x2 - x0).abs() < 1e-5 && (y2 - y0).abs() < 1e-5);
}

#[test]
fn collection_ink_contrasts_with_paper() {
    let s = state();
    let paper = s.collection_paper();
    let ink = s.collection_ink();
    let lum = |c: rune::Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    assert!((lum(paper) - lum(ink)).abs() > 0.5, "ink must contrast paper for legibility");
}

#[test]
fn info_panel_open_stamps_entrance_clock() {
    let mut s = state();
    assert!(s.collection.info_opened_at.is_none());
    s.collection_toggle_info_open();
    assert!(s.collection.info_open);
    assert!(s.collection.info_opened_at.is_some(), "entrance animation needs the open instant");
    s.collection_toggle_info_open();
    assert!(!s.collection.info_open);
    assert!(s.collection.info_opened_at.is_none());
}

#[test]
fn info_track_count_follows_library() {
    use folia_ui_rune::collection::CollectionScreen;
    let mut s = state();
    assert_eq!(s.info_track_count(), None);
    s.collection.tracks.push(folia_ui_rune::collection::CollectionTrack {
        id: 1,
        title: "t".to_owned(),
        artist: None,
        album: None,
        duration: 60.0,
        cover: None,
        ..Default::default()
    });
    assert_eq!(s.info_track_count(), Some(1));
}

#[test]
fn minimize_to_tray_setting_decides_the_caption_minimize_action() {
    let mut s = state();
    assert_eq!(resolve_minimize_action(&s), MinimizeAction::Minimize, "off: plain minimize");
    s.set_minimize_to_tray(true);
    assert!(s.settings.desktop.minimize_to_tray);
    assert_eq!(resolve_minimize_action(&s), MinimizeAction::HideToTray, "on: hide the window to the tray");
    s.set_minimize_to_tray(false);
    assert_eq!(resolve_minimize_action(&s), MinimizeAction::Minimize);
}

#[test]
fn open_player_on_launch_and_entry_view_resolve_the_startup_surface() {
    assert_eq!(resolve_startup_view(false, PlaybackEntryView::Player, 5), NavSurface::Collection, "default launch opens home");
    assert_eq!(resolve_startup_view(false, PlaybackEntryView::Lattice, 0), NavSurface::Collection, "the setting off always opens home");
    assert_eq!(resolve_startup_view(true, PlaybackEntryView::Player, 0), NavSurface::Player, "player launch with an empty queue");
    assert_eq!(resolve_startup_view(true, PlaybackEntryView::Player, 4), NavSurface::Player);
    assert_eq!(resolve_startup_view(true, PlaybackEntryView::Lattice, 0), NavSurface::Player, "lattice needs a non-empty queue");
    assert_eq!(resolve_startup_view(true, PlaybackEntryView::Lattice, 4), NavSurface::Lattice);
    assert_eq!(resolve_startup_view(true, PlaybackEntryView::Stay, 4), NavSurface::Player, "explicit launch ignores stay");
}

#[test]
fn tray_reset_window_clears_the_presentation_switches() {
    use folia_app_rune::tray_modes::{can_reset_presentation, reset_presentation};
    let mut s = state();
    assert!(!can_reset_presentation(&s), "default presentation has nothing to reset");
    s.settings.desktop.main_click_through = true;
    s.settings.desktop.main_always_on_top = true;
    s.settings.desktop.hide_taskbar_icon = true;
    s.settings.theme.transparent_player_background = true;
    assert!(can_reset_presentation(&s));
    reset_presentation(&mut s);
    assert!(!s.settings.desktop.main_click_through);
    assert!(!s.settings.desktop.main_always_on_top);
    assert!(!s.settings.desktop.hide_taskbar_icon);
    assert!(!s.settings.theme.transparent_player_background);
    assert!(!can_reset_presentation(&s), "after reset the row is disabled again");
}

#[test]
fn missing_visualizer_and_background_commands_execute() {
    use folia_app_rune::palette::{COMMANDS, execute};
    let mut s = state();
    for (upstream, mode) in [("visualizer-metaphor", "metaphor"), ("visualizer-tune", "tune")] {
        let command = COMMANDS.iter().find(|command| command.upstream_id == upstream).expect("registered visualizer command");
        assert!(execute(&mut s, command.id, ""));
        assert_eq!(s.settings.appearance.visualizer, mode);
    }
    let url = COMMANDS.iter().find(|command| command.upstream_id == "background-url").expect("registered background-url command");
    assert!(execute(&mut s, url.id, ""));
    assert_eq!(s.settings.appearance.stored_background_mode(), Some("url"));
    assert!(matches!(folia_visualizer::Background::resolve(s.settings.appearance.stored_background_mode()), folia_visualizer::Background::Url));
}

#[test]
fn canonical_command_catalog_is_complete_and_surface_actions_run() {
    use folia_app_rune::palette::{COMMANDS, execute, is_available_pub};
    use folia_app_rune::state::parse_grid_filter_query;
    use folia_ui_rune::collection::{CollectionScreen, CollectionTrack, HomeSectionData};
    use folia_ui_rune::sortlist::SortField;
    let ids: std::collections::HashSet<&str> = COMMANDS.iter().map(|command| command.upstream_id).collect();
    assert!(ids.len() >= 341, "all canonical upstream ids are registered (plus historical duplicate settings rows and Rune-only ids)");
    for required in [
        "filter-view", "home-playlist", "home-folia", "grid-sort-file-name", "grid-save-to-folia",
        "directory-play-selection", "artist-reload", "panel-queue", "home-radio", "hifi-toggle",
        "mods-check-updates", "desktop-toggle-remote-control", "local-library-fill-missing",
        "desktop-toggle-wallpaper-mode", "execute-mode",
    ] {
        assert!(ids.contains(required), "{required} registered");
    }
    let command = |id: &str| {
        COMMANDS
            .iter()
            .find(|command| command.upstream_id == id)
            .unwrap_or_else(|| panic!("missing command {id}"))
    };
    let command_id = |id: &str| command(id).id;

    let row = |id: i64, title: &str| CollectionTrack {
        liked: false,
        online: None,
        artists: Vec::new(),
        cover_url: None,
        listen_count: None,
        id,
        title: title.to_owned(),
        artist: None,
        album: None,
        duration: 60.0,
        cover: None,
        file_name: Some(format!("{title}.mp3")),
        file_path: Some(format!("{title}.mp3")),
        file_last_modified: None,
        disc_number: None,
        track_number: None,
        aliases: Vec::new(),
        translated_names: Vec::new(),
    };
    let mut s = state();
    s.nav = NavSurface::Collection;
    s.settings.home.library_suite = "grid".to_owned();
    s.collection.tracks = vec![row(1, "alpha"), row(2, "beta")];
    s.library_rows = s.collection.tracks.clone();
    s.library_tracks = s
        .collection
        .tracks
        .iter()
        .map(|row| folia_core::Track { id: row.id, title: row.title.clone(), duration: 60.0, path: std::path::PathBuf::from(format!("{}.mp3", row.title)), ..Default::default() })
        .collect();
    let group = folia_core::local_groups::LocalGroup {
        kind: folia_core::local_groups::LocalGroupKind::Folder,
        name: "Music".to_owned(),
        song_ids: vec!["1".to_owned(), "2".to_owned()],
        cover_song_id: None,
        id: "folder-Music".to_owned(),
        is_virtual: false,
        track_count: 2,
        description: "Folder".to_owned(),
    };
    folia_app_rune::library_nav::open_root(&mut s.library_nav, &group, "grid");
    s.collection.list_sort = Some((SortField::FileName, folia_ui_rune::sortlist::SortDirection::Asc));

    // Grid surface: sorting, panel toggles, collect and shuffle act on real state.
    assert!(is_available_pub(&s, command("grid-sort-modified-date")));
    assert!(execute(&mut s, command_id("grid-sort-modified-date"), ""));
    assert_eq!(s.collection.list_sort.map(|(field, _)| field), Some(SortField::FileLastModified));
    assert!(execute(&mut s, command_id("grid-sort-album-track"), ""));
    assert_eq!(s.collection.list_sort.map(|(field, _)| field), Some(SortField::AlbumTrack));
    assert!(execute(&mut s, command_id("grid-sort-direction"), ""));
    assert_eq!(s.collection.list_sort.map(|(_, direction)| direction), Some(folia_ui_rune::sortlist::SortDirection::Desc));
    assert!(execute(&mut s, command_id("grid-toggle-info-panel"), ""));
    assert!(s.collection.info_open);
    assert!(execute(&mut s, command_id("grid-toggle-track-list"), ""));
    assert!(s.collection.list_open);
    assert!(execute(&mut s, command_id("grid-collect-filtered"), ""));
    assert!(!s.scratchpad.entries.is_empty(), "filtered collection collected into the scratchpad");
    assert!(execute(&mut s, command_id("grid-shuffle-play-filtered"), ""));
    assert_eq!(s.queue.len(), 2, "the shuffled collection is the whole queue");
    assert!(s.playback.current().is_some());

    // Edit mode on a local playlist requires only a library path and the playlist layer.
    s.nav = NavSurface::Collection;
    s.library_db = Some(std::path::PathBuf::from("unused.db"));
    let playlist_group = folia_core::local_groups::LocalGroup {
        kind: folia_core::local_groups::LocalGroupKind::Folder,
        name: "Mix".to_owned(),
        song_ids: vec!["1".to_owned()],
        cover_song_id: None,
        id: "playlist-5".to_owned(),
        is_virtual: false,
        track_count: 1,
        description: "Playlist".to_owned(),
    };
    folia_app_rune::library_nav::open_root(&mut s.library_nav, &playlist_group, "grid");
    assert!(is_available_pub(&s, command("grid-toggle-edit-mode")));
    assert!(execute(&mut s, command_id("grid-toggle-edit-mode"), ""));
    assert!(s.collection.collection_edit_mode);
    assert!(s.collection_rows_removable(), "local playlist rows become removable in edit mode");
    assert!(execute(&mut s, command_id("grid-toggle-edit-mode"), ""));
    assert!(!s.collection.collection_edit_mode);
    s.library_db = None;

    // Directory hide management and selection.
    s.nav = NavSurface::Collection;
    assert!(execute(&mut s, command_id("directory-manage-hidden"), ""));
    assert!(matches!(s.wall_visibility, folia_core::directory_visibility::VisibilityMode::Manage));
    assert!(execute(&mut s, command_id("directory-manage-hidden"), ""));
    assert!(matches!(s.wall_visibility, folia_core::directory_visibility::VisibilityMode::Browse));
    s.directory_panel.open = true;
    s.directory_panel.selected_ids.insert("folder-Music".to_owned());
    assert!(is_available_pub(&s, command("directory-clear-selection")));
    assert!(execute(&mut s, command_id("directory-clear-selection"), ""));
    assert!(s.directory_panel.selected_ids.is_empty());

    // Panel tab commands and home tab commands drive real navigation state.
    s.nav = NavSurface::Player;
    s.collection.tracks = vec![row(1, "alpha")];
    s.library_tracks = vec![folia_core::Track { id: 1, title: "alpha".to_owned(), duration: 60.0, path: std::path::PathBuf::from("alpha.mp3"), ..Default::default() }];
    s.play_collection_track(0);
    s.nav = NavSurface::Player;
    assert!(is_available_pub(&s, command("panel-queue")));
    assert!(execute(&mut s, command_id("panel-queue"), ""));
    assert!(s.player_panel_open && s.player_panel_tab == "queue");
    assert!(!is_available_pub(&s, command("panel-navi")), "Navidrome panel tab is not in the port's tab list");
    let section = |key: &str| HomeSectionData { key: key.to_owned(), label: key.to_owned(), cards: Vec::new() };
    s.home_sections = vec![
        section("folders"),
        section("albums"),
        section("online-radio:ytm"),
        section("online-explore:ytm:daily-songs"),
        section("online-playlists:navidrome"),
    ];
    s.nav = NavSurface::Player;
    assert!(execute(&mut s, command_id("home-local"), ""));
    assert_eq!(s.nav, NavSurface::Collection);
    assert_eq!(s.home_active_section, 0);
    assert!(execute(&mut s, command_id("home-albums"), ""));
    assert_eq!(s.home_active_section, 1);
    assert!(execute(&mut s, command_id("home-radio"), ""));
    assert_eq!(s.home_active_section, 2);
    assert!(execute(&mut s, command_id("home-explore"), ""));
    assert_eq!(s.home_active_section, 3);
    assert!(execute(&mut s, command_id("home-navidrome"), ""));
    assert_eq!(s.home_active_section, 4);

    // HiFi, mods, local library and desktop/window commands.
    let mut s = state();
    assert!(execute(&mut s, command_id("hifi-toggle"), ""));
    assert!(s.hifi_volume_confirm_open && s.settings_open == Some(folia_app_rune::settings_ui::SettingsSection::Playback));
    s.confirm_hifi_volume();
    assert!(s.settings.hifi.enabled);
    assert!(execute(&mut s, command_id("hifi-toggle"), ""));
    assert!(!s.settings.hifi.enabled);
    assert!(execute(&mut s, command_id("hifi-software-volume-toggle"), ""));
    assert!(s.settings.hifi.software_volume);
    assert!(!is_available_pub(&s, command("hifi-redetect-mpv")));
    assert!(!is_available_pub(&s, command("hifi-signal-path")));
    assert!(execute(&mut s, command_id("mods"), ""));
    assert_eq!(s.settings_open, Some(folia_app_rune::settings_ui::SettingsSection::Mods));
    assert_eq!(s.mods_query.text, "");
    assert!(execute(&mut s, command_id("mods-check-updates"), ""));
    assert_eq!(s.mods_query.text, "@updates");
    assert!(!is_available_pub(&s, command("local-library-fill-missing")), "requires a local library database");
    assert!(is_available_pub(&s, command("settings-local-library")));
    assert!(is_available_pub(&s, command("desktop-toggle-wallpaper-mode")));
    assert!(execute(&mut s, command_id("desktop-toggle-remote-control"), ""));
    assert!(s.remote_window_open);
    assert!(!is_available_pub(&s, command("desktop-unlock-remote-control")));
    s.set_remote_click_through(true);
    assert!(is_available_pub(&s, command("desktop-unlock-remote-control")));
    assert!(execute(&mut s, command_id("desktop-unlock-remote-control"), ""));
    assert!(!s.settings.remote.click_through);
    let before = s.settings.desktop.main_always_on_top;
    assert!(execute(&mut s, command_id("desktop-toggle-main-window-always-on-top"), ""));
    assert_eq!(s.settings.desktop.main_always_on_top, !before);
    let _ = parse_grid_filter_query;
}

#[test]
fn dev_memory_and_ponder_overlays_toggle_and_render() {
    use folia_app_rune::shortcuts_host::{
        dev_debug_overlay, memory_monitor_overlay, ponder_hint_overlay,
    };
    let mut s = state();
    // Developer overlay: Alt+Shift+D toggles it; the panel renders a real snapshot.
    assert!(dev_debug_overlay(&s).is_none());
    s.toggle_dev_debug_overlay();
    assert!(s.dev_debug_overlay_open);
    assert!(dev_debug_overlay(&s).is_some());
    s.toggle_dev_debug_overlay();
    assert!(!s.dev_debug_overlay_open);
    assert!(dev_debug_overlay(&s).is_none());

    // Memory monitor window: opening starts the sampler; closing stops it and
    // the panel renders the latest sample/history.
    let profile = std::env::temp_dir().join(format!(
        "folia-shortcut-memory-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0)
    ));
    s.settings.store = folia_store::Store::at(profile.clone());
    assert!(memory_monitor_overlay(&s).is_none());
    s.toggle_memory_monitor_overlay();
    assert!(s.memory_monitor_overlay_open);
    assert!(s.memory_monitor.is_some(), "opening the window starts the sampler");
    assert!(memory_monitor_overlay(&s).is_some());
    s.toggle_memory_monitor_overlay();
    assert!(!s.memory_monitor_overlay_open);
    assert!(memory_monitor_overlay(&s).is_none());
    // The developer setting also starts the sampler on its own.
    s.settings.developer.memory_monitor_enabled = true;
    s.sync_memory_monitor_sampler();
    assert!(s.memory_monitor.is_some());
    s.settings.developer.memory_monitor_enabled = false;
    s.sync_memory_monitor_sampler();
    drop(s);
    let _ = std::fs::remove_dir_all(&profile);

    // Ponder page hints: Ctrl+G opens/closes per page unless hints are off.
    let mut s = state();
    s.settings.ponder.hint_visibility = folia_store::PonderHintVisibility::Always;
    assert!(s.toggle_ponder_hint());
    assert!(s.ponder_hint_open);
    assert_eq!(s.ponder_page_id(), "player");
    assert!(!s.ponder_hint_lines().is_empty());
    assert!(ponder_hint_overlay(&s).is_some());
    s.nav = NavSurface::Collection;
    s.settings.home.library_suite = "grid".to_owned();
    assert_eq!(s.ponder_page_id(), "grid");
    assert!(s.ponder_hint_lines().iter().any(|line| line.contains("Ctrl+F")));
    s.nav = NavSurface::Lattice;
    assert_eq!(s.ponder_page_id(), "lattice");
    assert!(s.ponder_hint_lines().iter().any(|line| line.contains("PageUp")));
    assert!(s.toggle_ponder_hint());
    assert!(!s.ponder_hint_open);
    assert!(ponder_hint_overlay(&s).is_none());
    s.settings.ponder.hint_visibility = folia_store::PonderHintVisibility::Off;
    assert!(!s.toggle_ponder_hint(), "hints off: the chord falls through");
    assert!(!s.ponder_hint_open);
}

#[test]
fn canvas_delete_backspace_and_lattice_section_page_keys() {
    use folia_app_rune::palette_keys::canvas_delete_shortcut;
    use folia_ui_rune::bravais::{BravaisHomeKeyAction, BravaisKeyInput, resolve_bravais_home_key};
    let plain = rune::Mods::default();
    let key = |key| rune::KeyEvent { key, mods: plain };
    assert!(canvas_delete_shortcut(&key(rune::Key::Delete)));
    assert!(canvas_delete_shortcut(&key(rune::Key::Backspace)));
    assert!(!canvas_delete_shortcut(&key(rune::Key::Escape)));

    // F6 / Shift+F6 resolve to the home-tab cycle shared by Bravais and Grid.
    let input = |shift_key| BravaisKeyInput { key: "F6", shift_key, alt_key: false, ctrl_key: false, meta_key: false, repeat: false };
    assert!(matches!(resolve_bravais_home_key(&input(false)), Some(BravaisHomeKeyAction::CycleTab { delta: 1 })));
    assert!(matches!(resolve_bravais_home_key(&input(true)), Some(BravaisHomeKeyAction::CycleTab { delta: -1 })));

    // Lattice PageDown/PageUp jump between Played / Now / Upcoming sections.
    let mut s = state();
    s.nav = NavSurface::Lattice;
    s.queue = vec![1, 2, 3];
    s.queue_index = Some(1);
    s.library_tracks = (1..=3)
        .map(|id| folia_core::Track { id, title: format!("track {id}"), duration: 60.0, path: std::path::PathBuf::from(format!("{id}.mp3")), ..Default::default() })
        .collect();
    s.lattice_sync_tiles();
    assert!(s.lattice_jump_section(true), "PageDown moves from Now to Upcoming");
    assert_eq!(s.lattice_focused_queue_index(), Some(2), "first tile of the Upcoming section");
    assert!(s.lattice_jump_section(true), "PageDown wraps Upcoming to Played");
    assert_eq!(s.lattice_focused_queue_index(), Some(0), "first tile of the Played section");
    assert!(s.lattice_jump_section(false), "PageUp returns to Upcoming");
    assert_eq!(s.lattice_focused_queue_index(), Some(2));
}

#[test]
fn grid_filter_view_filters_live_and_acts_on_play_add_flags() {
    use folia_app_rune::palette::{COMMANDS, execute};
    use folia_app_rune::state::parse_grid_filter_query;
    use folia_ui_rune::collection::{CollectionScreen, CollectionTrack};
    let mut s = state();
    let row = |id: i64, title: &str| CollectionTrack {
        liked: false,
        online: None,
        artists: Vec::new(),
        cover_url: None,
        listen_count: None,
        id,
        title: title.to_owned(),
        artist: None,
        album: None,
        duration: 60.0,
        cover: None,
        file_name: Some(format!("{title}.mp3")),
        file_path: Some(format!("{title}.mp3")),
        file_last_modified: None,
        disc_number: None,
        track_number: None,
        aliases: Vec::new(),
        translated_names: Vec::new(),
    };
    s.collection.tracks = vec![row(1, "alpha"), row(2, "beta"), row(3, "gamma")];
    s.library_tracks = s
        .collection
        .tracks
        .iter()
        .map(|row| folia_core::Track { id: row.id, title: row.title.clone(), duration: 60.0, path: std::path::PathBuf::from(format!("{}.mp3", row.title)), ..Default::default() })
        .collect();
    s.nav = NavSurface::Collection;
    s.settings.home.library_suite = "grid".to_owned();

    let filter = COMMANDS.iter().find(|command| command.upstream_id == "filter-view").expect("filter-view registered");
    assert!(filter.requires_input);
    assert!(execute(&mut s, filter.id, "be"), "filter-view executes on the grid");
    assert!(s.collection.filter_editing);
    assert_eq!(s.collection.query, "be");
    assert_eq!(s.collection_query(), "be");
    assert_eq!(s.collection_display_order(), vec![1], "only the matching row remains, in sorted order");

    assert_eq!(parse_grid_filter_query("--play alpha"), (Some("play"), "alpha".to_owned()));
    assert_eq!(parse_grid_filter_query("--add queue"), (Some("add"), "queue".to_owned()));
    assert_eq!(parse_grid_filter_query("plain query"), (None, "plain query".to_owned()));

    // `--play` strips the flag, keeps the filter, and starts the filtered queue.
    assert!(execute(&mut s, filter.id, "--play alpha"));
    assert_eq!(s.collection.filter_edit.text, "alpha");
    assert_eq!(s.collection.query, "alpha");
    assert_eq!(s.queue, vec![1], "the filtered set is the whole play queue");
    assert_eq!(s.playback.current().map(|track| track.id), Some(1));
    assert_eq!(s.nav, NavSurface::Player, "playing from the filter lands on the player per the entry view");

    // Escape clears the query first, then ends editing.
    s.collection.filter_editing = true;
    s.collection.filter_edit = rune::TextEdit::new("gam");
    s.collection_filter_changed();
    s.collection_filter_escape();
    assert_eq!(s.collection.query, "");
    assert!(s.collection.filter_editing, "Escape with a query keeps editing");
    s.collection_filter_escape();
    assert!(!s.collection.filter_editing);

    // On the Bravais wall the same command writes the wall's own seam filter.
    s.nav = NavSurface::Collection;
    s.settings.home.library_suite = "bravais".to_owned();
    assert!(execute(&mut s, filter.id, "midnight"));
    assert_eq!(s.bravais.filter.text, "midnight");
    assert!(s.bravais.filter_editing);
}

#[test]
fn wallpaper_mode_confirmation_display_targeting_and_tray_mirror() {
    use folia_app_rune::wallpaper_host::{confirm_overlay, target_display, WallpaperDisplayInfo};
    let mut s = state();
    assert!(!s.settings.desktop.wallpaper_mode);
    assert!(s.settings.desktop.wallpaper_zguard);
    assert!(s.request_wallpaper_mode(true));
    assert!(s.wallpaper_confirm_open, "first entry asks for confirmation");
    assert!(!s.settings.desktop.wallpaper_mode);
    assert!(confirm_overlay(&s).is_some());
    s.cancel_wallpaper_mode();
    assert!(!s.wallpaper_confirm_open);
    assert!(!s.settings.desktop.wallpaper_mode);
    assert!(s.request_wallpaper_mode(true));
    s.confirm_wallpaper_mode();
    assert!(s.settings.desktop.wallpaper_entry_confirmed);
    assert!(s.settings.desktop.wallpaper_mode);
    assert!(!s.wallpaper_confirm_open);
    assert!(confirm_overlay(&s).is_none());
    s.request_wallpaper_mode(false);
    assert!(!s.settings.desktop.wallpaper_mode);
    assert!(s.request_wallpaper_mode(true), "second entry skips confirmation");
    assert!(s.settings.desktop.wallpaper_mode && !s.wallpaper_confirm_open);
    s.request_wallpaper_mode(false);

    let primary = WallpaperDisplayInfo {
        id: 11,
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        scale: 1.0,
        primary: true,
        label: "Primary".to_owned(),
    };
    let secondary = WallpaperDisplayInfo {
        id: 12,
        x: 1920,
        y: 0,
        width: 2560,
        height: 1440,
        scale: 1.0,
        primary: false,
        label: "Side".to_owned(),
    };
    s.wallpaper_displays = vec![primary.clone(), secondary.clone()];
    s.set_wallpaper_display_choice(Some(secondary.to_choice()));
    assert_eq!(s.settings.desktop.wallpaper_display.as_ref().map(|choice| choice.id), Some(12));
    assert_eq!(target_display(&s).map(|display| display.id), Some(12), "chosen display wins");
    s.set_wallpaper_display_choice(None);
    assert_eq!(target_display(&s).map(|display| display.id), Some(11), "automatic falls back to primary without a live window");

    for command in folia_app_rune::palette::COMMANDS.iter().filter(|command| command.upstream_id == "desktop-toggle-wallpaper-mode") {
        assert!(folia_app_rune::palette::is_available_pub(&s, command));
        assert!(folia_app_rune::palette::execute(&mut s, command.id, ""));
        assert!(s.settings.desktop.wallpaper_mode || s.wallpaper_confirm_open);
    }
    // The tray mirror follows the wallpaper mode and chosen display.
    s.settings.desktop.wallpaper_mode = true;
    s.settings.desktop.wallpaper_display = Some(secondary.to_choice());
    folia_app_rune::tray_modes::sync(&s);
    assert!(folia_app_rune::tray_modes::MIRROR_WALLPAPER_MODE.load(std::sync::atomic::Ordering::Acquire));
}

#[test]
fn local_library_settings_and_commands_drive_real_services() {
    use folia_app_rune::local_library_host::LocalAutoMatchField;
    let mut s = state();
    assert!(s.settings.local_library.auto_match_title);
    s.toggle_local_auto_match(LocalAutoMatchField::Title);
    assert!(!s.settings.local_library.auto_match_title);
    s.toggle_local_auto_match(LocalAutoMatchField::Title);
    assert!(s.settings.local_library.auto_match_title);
    s.set_local_auto_match(LocalAutoMatchField::Cover, false);
    assert!(!s.settings.local_library.auto_match_cover);
    assert!(s.settings.local_library.any_metadata_field_on());

    let command = |id: &str| {
        folia_app_rune::palette::COMMANDS
            .iter()
            .find(|command| command.upstream_id == id)
            .unwrap_or_else(|| panic!("command {id} missing"))
    };
    let settings = command("settings-local-library");
    assert!(folia_app_rune::palette::is_available_pub(&s, settings));
    assert!(folia_app_rune::palette::execute(&mut s, settings.id, ""));
    assert_eq!(s.settings_open, Some(folia_app_rune::settings_ui::SettingsSection::LocalLibrary));
    let ignore = command("settings-local-library-ignore");
    assert!(folia_app_rune::palette::is_available_pub(&s, ignore));
    assert!(folia_app_rune::palette::execute(&mut s, ignore.id, ""));
    assert_eq!(s.settings_open, Some(folia_app_rune::settings_ui::SettingsSection::LocalLibrary));

    // Restore-all is offered only with a library database, and its palette command
    // opens the page's confirmation rather than mutating straight away.
    let restore = command("local-library-restore-all");
    assert!(!folia_app_rune::palette::is_available_pub(&s, restore));
    let temp = std::env::temp_dir().join(format!("folia-d3-local-restore-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).unwrap();
    let db = folia_library::Library::open(&temp.join("library.db")).unwrap();
    drop(db);
    s.library_db = Some(temp.join("library.db"));
    assert!(folia_app_rune::palette::is_available_pub(&s, restore));
    assert!(folia_app_rune::palette::execute(&mut s, restore.id, ""));
    assert!(s.local_restore_confirm_open);
    assert_eq!(s.settings_open, Some(folia_app_rune::settings_ui::SettingsSection::LocalLibrary));
    s.cancel_restore_all_local_metadata();
    assert!(!s.local_restore_confirm_open);
    assert_eq!(s.confirm_restore_all_local_metadata(), 0, "an empty library restores nothing");
    let _ = std::fs::remove_dir_all(&temp);

    // The settings page renders all four groups without panicking.
    s.refresh_local_ignore_roots();
    s.open_settings(folia_app_rune::settings_ui::SettingsSection::LocalLibrary);
    assert!(folia_app_rune::local_library_host::fill_idle_status_key(&s).starts_with("options."));
    s.recheck_local_watch();
    assert!(s.local_watch.supported);
}

#[test]
fn search_local_sources_history_and_provider_rows() {
    use folia_core::Track;
    use folia_ui_rune::collection::CollectionTrack;
    let mut s = state();
    let local = Track {
        id: 77,
        path: std::path::PathBuf::from("C:/Music/Hello World.mp3"),
        title: "Hello World".to_owned(),
        artist: Some("Local Artist".to_owned()),
        album: Some("Local Album".to_owned()),
        duration: 12.0,
        ..Track::default()
    };
    s.library_tracks = vec![local];
    s.library_rows = vec![CollectionTrack {
        id: 77,
        title: "Hello World".to_owned(),
        artist: Some("Local Artist".to_owned()),
        album: Some("Local Album".to_owned()),
        duration: 12.0,
        cover: None,
        file_name: Some("Hello World.mp3".to_owned()),
        file_path: Some("C:/Music/Hello World.mp3".to_owned()),
        file_last_modified: None,
        disc_number: None,
        track_number: None,
        aliases: Vec::new(),
        translated_names: Vec::new(),
        liked: false,
        online: None,
        artists: Vec::new(),
        cover_url: None,
        listen_count: None,
    }];
    assert_eq!(s.search_workspace_sources(), vec!["local".to_owned()]);
    assert!(!s.navidrome_search_ready());
    assert!(s.search_workspace_open_source("local", "hello"));
    assert!(s.search_workspace.open);
    assert_eq!(s.search_workspace.results.len(), 1);
    assert_eq!(s.search_workspace.results[0].title, "Hello World");
    assert_eq!(s.settings.search.history, vec!["hello".to_owned()]);
    // Picking history searches it again; case-insensitive dedupe keeps one entry.
    s.search_workspace_pick_history("Hello");
    assert_eq!(s.settings.search.history, vec!["Hello".to_owned()]);
    s.search_history_forget("hello");
    assert!(s.settings.search.history.is_empty());
    s.search_history_remember("album query");
    s.search_history_clear();
    assert!(s.settings.search.history.is_empty());

    // Local album collection search + local collection open.
    let album = folia_core::local_groups::LocalGroup {
        kind: folia_core::local_groups::LocalGroupKind::Album,
        name: "Great Album".to_owned(),
        song_ids: vec!["77".to_owned()],
        cover_song_id: None,
        id: "album-great".to_owned(),
        is_virtual: false,
        track_count: 1,
        description: "Local Artist".to_owned(),
    };
    s.library_nav.albums = vec![album.clone()];
    s.search_workspace.kind = folia_app_rune::online_host::SearchKind::Album;
    s.search_workspace.edit = rune::TextEdit::new("great");
    s.search_workspace_submit();
    assert_eq!(s.search_workspace.collections.len(), 1);
    assert_eq!(s.search_workspace.collections[0].provider, "local");
    s.search_workspace_open_collection(0);
    assert_eq!(folia_app_rune::library_nav::current_group_id(&s.library_nav), Some("album-great"));

    // Navidrome source appears only when enabled and configured.
    s.settings.remote.phone_enabled = false;
    s.settings.navidrome.enabled = true;
    s.settings.navidrome.server_url = "http://nas.local".to_owned();
    s.settings.navidrome.username = "listener".to_owned();
    assert!(s.navidrome_search_ready());
    assert!(s.search_workspace_sources().contains(&"navidrome".to_owned()));

    // Palette commands: search-local available/executes; provider dynamic row command available
    // only when that provider is shown (state has no OnlineHost here, so no provider).
    let command = folia_app_rune::palette::COMMANDS
        .iter()
        .find(|command| command.upstream_id == "search-local")
        .expect("search-local command");
    assert!(folia_app_rune::palette::is_available_pub(&s, command));
    assert!(folia_app_rune::palette::execute(&mut s, command.id, "world"));
    assert_eq!(s.search_workspace.provider, "local");
    assert_eq!(s.search_workspace.results.len(), 1);
}

#[test]
fn remote_window_options_drive_main_window_and_remote_size() {
    use folia_store::{ChromeVisibilityMode, RemoteChrome};
    let mut s = state();
    assert!(s.settings.remote.main_border);
    s.set_remote_main_border(false);
    assert!(!s.settings.remote.main_border);
    s.set_remote_main_pin(true);
    assert!(s.settings.remote.main_pin && s.settings.desktop.main_always_on_top);
    s.set_remote_main_pin(false);
    assert!(!s.settings.remote.main_pin && !s.settings.desktop.main_always_on_top);
    s.set_remote_main_chrome(RemoteChrome::Hidden);
    assert_eq!(s.settings.remote.main_chrome, RemoteChrome::Hidden);
    assert_eq!(s.settings.player.chrome_visibility_mode, Some(ChromeVisibilityMode::AlwaysHidden));
    assert!(matches!(s.chrome_hide.borrow().mode, folia_ui_rune::chromehide::ChromeVisibilityMode::AlwaysHidden));
    s.set_remote_size_preset(0);
    assert_eq!(s.settings.remote.selected_preset, 0);
    assert!(s.settings.remote.size[0] >= 602.0 && s.settings.remote.size[1] >= 184.0);
    s.set_remote_size_preset(2);
    assert_eq!(s.settings.remote.selected_preset, 2);
    s.set_remote_size(700.0, 240.0);
    assert_eq!(s.settings.remote.size, [700.0, 240.0]);
}

#[test]
fn phone_remote_never_listens_when_disabled_and_requires_pairing_token() {
    use std::io::{Read, Write};
    let mut s = state();
    assert!(!s.settings.remote.phone_enabled && !s.settings.remote.listen_enabled);
    // Pick a currently free high port.
    let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    s.settings.remote.phone_port = port;
    folia_app_rune::remote_lan::reconcile(&mut s);
    assert!(!s.remote_phone.running, "disabled phone remote never binds a socket");
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());

    s.settings.remote.phone_enabled = true;
    folia_app_rune::remote_lan::reconcile(&mut s);
    assert!(s.remote_phone.running);
    let bound = s.remote_phone.port.expect("bound port");
    let token = s.remote_phone.pairing_token.clone().expect("pairing token");
    assert_eq!(token.len(), 32);
    assert_eq!(s.remote_phone.bind_addr.as_deref(), Some("127.0.0.1"));
    assert!(s.remote_phone.link.as_deref().is_some_and(|link| link.starts_with("http://127.0.0.1:")));
    let request = |raw: &str| -> String {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", bound)).expect("connect phone remote");
        stream.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
        stream.write_all(raw.as_bytes()).unwrap();
        let mut response = String::new();
        let _ = stream.read_to_string(&mut response);
        response
    };
    let unauthorized = request("GET /api/state HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    assert!(unauthorized.starts_with("HTTP/1.1 401"));
    let authorized = request(&format!("GET /api/state?token={token} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"));
    assert!(authorized.starts_with("HTTP/1.1 200"), "{authorized}");
    // A paired command is accepted and drained by the UI pump.
    let body = r#"{"action":"toggle"}"#;
    let command = request(&format!(
        "POST /api/command?token={token} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    ));
    assert!(command.starts_with("HTTP/1.1 200"), "{command}");
    folia_app_rune::remote_lan::pump_commands(&mut s);
    // Audio route is off while listen-together is off, even with a valid token.
    let audio_off = request(&format!("GET /api/audio?token={token} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"));
    assert!(audio_off.starts_with("HTTP/1.1 403"), "listen off must refuse audio: {audio_off}");
    s.settings.remote.listen_enabled = true;
    folia_app_rune::remote_lan::reconcile(&mut s);
    let audio_on = request(&format!("GET /api/audio?token={token} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"));
    assert!(!audio_on.starts_with("HTTP/1.1 403"), "listen on should pass gating: {audio_on}");
    // Traversal-shaped paths and oversized bodies are rejected (no arbitrary file serving).
    let traversal = request(&format!("GET /api/audio/../../secret.txt?token={token} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"));
    assert!(traversal.starts_with("HTTP/1.1 404"), "{traversal}");
    let encoded_traversal = request(&format!("GET /api/audio/%2e%2e/secret.txt?token={token} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"));
    assert!(encoded_traversal.starts_with("HTTP/1.1 404"), "{encoded_traversal}");
    let oversized = request(&format!("POST /api/command?token={token} HTTP/1.1\r\nHost: localhost\r\nContent-Length: 9000\r\nConnection: close\r\n\r\n"));
    assert!(oversized.starts_with("HTTP/1.1 413"), "{oversized}");
    // Auth failures are rate limited from the peer address.
    for attempt in 1..=5 {
        let failed = request("GET /api/state HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        assert!(failed.starts_with("HTTP/1.1 401"), "failure {attempt}: {failed}");
    }
    let throttled = request("GET /api/state HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    assert!(throttled.starts_with("HTTP/1.1 429"), "sixth failure throttled: {throttled}");
    // LAN access is a separate explicit opt-in; default bind stays loopback.
    s.settings.remote.phone_lan_enabled = true;
    folia_app_rune::remote_lan::reconcile(&mut s);
    assert_eq!(s.remote_phone.bind_addr.as_deref(), Some("0.0.0.0"));
    s.settings.remote.phone_lan_enabled = false;
    folia_app_rune::remote_lan::reconcile(&mut s);
    assert_eq!(s.remote_phone.bind_addr.as_deref(), Some("127.0.0.1"));
    // Turning phone remote off stops the listener.
    s.settings.remote.phone_enabled = false;
    folia_app_rune::remote_lan::reconcile(&mut s);
    assert!(!s.remote_phone.running);
    assert!(std::net::TcpStream::connect(("127.0.0.1", bound)).is_err(), "disabled phone remote must not listen");
}

#[test]
fn jam_defaults_off_deep_link_prefills_without_connecting() {
    let mut s = state();
    assert!(s.settings.remote.jam_relay_url.is_empty());
    assert!(!s.jam.connected && !s.jam.connecting);
    assert!(!s.settings.remote.phone_enabled && !s.settings.remote.listen_enabled && !s.settings.remote.jam_enabled);
    s.jam_prefill_invite("abc-234", Some("wss://relay.example"));
    assert_eq!(s.jam.code_edit.text, "ABC234");
    assert_eq!(s.settings.remote.jam_relay_url, "wss://relay.example");
    assert_eq!(s.settings_open, Some(folia_app_rune::settings_ui::SettingsSection::Remote));
    assert!(!s.jam.connected && !s.jam.connecting, "prefill never connects on its own");
    s.jam.relay_edit = rune::TextEdit::new("https://not-websocket.example");
    assert!(s.apply_jam_relay().is_none(), "only ws:// and wss:// relays are accepted");
    // Jam is off by default: even a valid-looking join refuses until explicitly enabled.
    s.jam.relay_edit = rune::TextEdit::new("wss://relay.example");
    s.jam.code_edit = rune::TextEdit::new("ABC234");
    assert!(!s.jam_join_room(), "explicit jam enable is required");
    assert!(!s.jam.connected);
    // Invalid relay with credentials/query is rejected even when enabled.
    s.settings.remote.jam_enabled = true;
    s.jam.relay_edit = rune::TextEdit::new("https://user:pass@relay.example?secret=1");
    assert!(s.apply_jam_relay().is_none(), "credentials/query relays are rejected");
    // Invalid relay with valid code refuses the join and leaves no active connection.
    assert!(!s.jam_join_room());
    assert!(!s.jam.connected);
}

#[test]
fn dynamic_palette_families_are_generated_matched_and_executed() {
    use folia_core::Track;
    use folia_ui_rune::collection::CollectionTrack;
    let mut s = state();
    s.library_tracks = vec![Track {
        id: 5,
        path: std::path::PathBuf::from("C:/Music/Recent Song.mp3"),
        title: "Recent Song".to_owned(),
        duration: 10.0,
        ..Track::default()
    }];
    s.library_rows = vec![CollectionTrack {
        id: 5,
        title: "Recent Song".to_owned(),
        artist: None,
        album: None,
        duration: 10.0,
        cover: None,
        file_name: None,
        file_path: None,
        file_last_modified: None,
        disc_number: None,
        track_number: None,
        aliases: Vec::new(),
        translated_names: Vec::new(),
        liked: false,
        online: None,
        artists: Vec::new(),
        cover_url: None,
        listen_count: None,
    }];
    s.settings.search.history = vec!["Recent Song".to_owned()];
    s.settings.graphics.gpu_preference = folia_store::GpuPreference::HighPerformance;
    s.settings.desktop.native_smtc_enabled = true;
    s.settings.desktop.native_smtc_cover_size = "1024".to_owned();
    let dynamic = folia_app_rune::palette::dynamic_commands(&s);
    let has = |id: &str| dynamic.iter().any(|command| command.upstream_id == id);
    assert!(has("search-history-0"));
    assert!(has("visualizer-pick-hanabi"));
    assert!(has("background-pick-latent"));
    if cfg!(windows) {
        assert!(has("gpu-preference-auto"));
        assert!(!has("gpu-preference-high-performance"), "current choice hidden");
        assert!(has("native-smtc-cover-size-original"));
        assert!(!has("native-smtc-cover-size-1024"), "current cover size hidden");
    }
    assert!(folia_app_rune::surface_commands::execute(&mut s, "visualizer-pick-hanabi", ""));
    assert_eq!(s.settings.appearance.visualizer, "hanabi");
    assert!(folia_app_rune::surface_commands::execute(&mut s, "background-pick-latent", ""));
    assert_eq!(s.settings.appearance.stored_background_mode(), Some("latent"));
    if cfg!(windows) {
        assert!(folia_app_rune::surface_commands::execute(&mut s, "gpu-preference-auto", ""));
        assert_eq!(s.settings.graphics.gpu_preference, folia_store::GpuPreference::Auto);
        assert!(folia_app_rune::surface_commands::execute(&mut s, "native-smtc-cover-size-300", ""));
        assert_eq!(s.settings.desktop.native_smtc_cover_size, "300");
    }
    assert!(folia_app_rune::surface_commands::execute(&mut s, "search-history-0", ""));
    assert!(s.search_workspace.open);
    assert_eq!(s.search_workspace.provider, "local");
    assert_eq!(s.search_workspace.results.len(), 1);
    s.palette.open_fresh();
    s.palette.query = rune::TextEdit::new("hanabi");
    let matches = s.palette.matches(&s);
    assert!(matches.iter().any(|row| row.command.upstream_id == "visualizer-pick-hanabi"));

    // Online-backed families: FM mode/scene rows, search-provider rows and per-source switches.
    let temp = std::env::temp_dir().join(format!("folia-d3-dynamic-palette-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    if let Ok(host) = folia_app_rune::online_host::OnlineHost::new(temp.join("online"), "folia-d3-test".to_owned()) {
        s.online = Some(host);
        let dynamic = folia_app_rune::palette::dynamic_commands(&s);
        let fm_mode = dynamic.iter().find(|command| command.upstream_id.starts_with("fm-mode-pick-")).map(|command| command.upstream_id.to_owned());
        let fm_scene = dynamic.iter().find(|command| command.upstream_id.starts_with("fm-scene-pick-")).map(|command| command.upstream_id.to_owned());
        assert!(fm_mode.is_some(), "FM mode picker rows are generated");
        assert!(fm_scene.is_some(), "FM scene picker rows are generated");
        let provider = s.online.as_ref().and_then(|host| host.omni().shown_providers().first().map(|(id, _)| (*id).to_owned())).expect("a shown provider");
        let disable = format!("source-disable-{provider}");
        let search = format!("search-{provider}");
        assert!(dynamic.iter().any(|command| command.upstream_id == disable));
        assert!(dynamic.iter().any(|command| command.upstream_id == search));
        assert!(folia_app_rune::surface_commands::available(&s, &disable));
        if let Some(mode_id) = fm_mode {
            assert!(folia_app_rune::surface_commands::available(&s, &mode_id));
            assert!(folia_app_rune::surface_commands::execute(&mut s, &mode_id, ""));
        }
        if let Some(scene_id) = fm_scene {
            assert!(folia_app_rune::surface_commands::available(&s, &scene_id));
            assert!(folia_app_rune::surface_commands::execute(&mut s, &scene_id, ""));
        }
        assert!(folia_app_rune::surface_commands::execute(&mut s, &disable, ""));
        assert_eq!(s.source_states.get(&provider).map(String::as_str), Some("disabled"));
        assert!(!folia_app_rune::surface_commands::available(&s, &disable));
        assert!(folia_app_rune::surface_commands::available(&s, &format!("source-enable-{provider}")));
        let _ = std::fs::remove_dir_all(&temp);
    }
}

#[test]
fn help_local_song_dialog_tui_lattice_and_settings_wiring_routes() {
    let mut s = state();
    let help = folia_app_rune::palette::COMMANDS
        .iter()
        .find(|command| command.upstream_id == "settings-help")
        .expect("settings-help");
    assert!(folia_app_rune::palette::execute(&mut s, help.id, ""));
    assert!(s.help_modal.open);
    assert!(folia_app_rune::help_ui::help_modal_overlay(&s).is_some());
    s.set_help_tab(folia_app_rune::help_ui::HelpTab::Releases);
    s.close_help_modal();
    assert!(!s.help_modal.open);

    // Home tab visibility/persistence and Navidrome section memory.
    let section = |key: &str, label: &str| folia_ui_rune::collection::HomeSectionData {
        key: key.to_owned(),
        label: label.to_owned(),
        cards: Vec::new(),
    };
    s.home_sections = vec![
        section("folders", "Folders"),
        section("albums", "Albums"),
        section("online-radio:ytm", "Radio"),
        section("online-explore:ytm:daily", "Explore"),
        section("navidrome:playlists", "Navidrome"),
    ];
    assert!(s.home_select_tab("radio"));
    assert_eq!(s.settings.general.home_tab, folia_store::HomeTab::Radio);
    s.settings.general.home_tabs_visibility.radio = false;
    assert!(!s.home_tab_enabled("radio"));
    assert!(!s.home_select_tab("radio"));
    assert!(!folia_app_rune::surface_commands::available(&s, "home-radio"));
    s.settings.general.home_tabs_visibility.radio = true;
    s.settings.navidrome.enabled = true;
    s.settings.navidrome.home_section = "navidrome:playlists".to_owned();
    assert!(s.home_select_tab("navidrome"));
    s.apply_saved_home_tab();
    assert_eq!(s.home_active_section, 4);
    s.settings.appearance.visualizer_random_per_song = true;
    s.settings.theme.random_pool = Some(vec!["hanabi".to_owned()]);
    assert_eq!(s.settings.theme.random_pool.as_deref(), Some(&["hanabi".to_owned()][..]));
    s.settings.stage.obs_track_card = false;
    let parts = folia_app_rune::obs_config::config_parts(&s, 0.0);
    assert!(parts.now_playing_card.is_null(), "obs_track_card off hides the card payload");
    // TUI suite uses the live filter and is distinct from the grid route.
    s.collection.tracks = vec![
        folia_ui_rune::collection::CollectionTrack {
            id: 1, title: "Alpha Song".to_owned(), artist: Some("A".to_owned()), album: Some("One".to_owned()), duration: 65.0,
            cover: None, file_name: None, file_path: None, file_last_modified: None, disc_number: None, track_number: None,
            aliases: Vec::new(), translated_names: Vec::new(), liked: false, online: None, artists: Vec::new(), cover_url: None, listen_count: None,
        },
        folia_ui_rune::collection::CollectionTrack {
            id: 2, title: "Beta Song".to_owned(), artist: Some("B".to_owned()), album: Some("Two".to_owned()), duration: 70.0,
            cover: None, file_name: None, file_path: None, file_last_modified: None, disc_number: None, track_number: None,
            aliases: Vec::new(), translated_names: Vec::new(), liked: false, online: None, artists: Vec::new(), cover_url: None, listen_count: None,
        },
    ];
    s.collection.filter_edit = rune::TextEdit::new("beta");
    let rows = folia_app_rune::tui_suite::tui_rows(&s);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Beta Song");
    assert_eq!(rows[0].duration, "1:10");
    let _ = folia_app_rune::tui_suite::tui_screen(&s);
    // Lattice radio/explore panel: queue cursor row and explore sections.
    s.queue = vec![1, 2];
    s.queue_tracks = s.collection.tracks.iter().map(|track| folia_core::Track { id: track.id, title: track.title.clone(), duration: track.duration, ..Default::default() }).collect();
    s.queue_index = Some(0);
    let radio = folia_app_rune::lattice_extras::radio_wall_entries(&s);
    assert_eq!(radio.iter().find(|entry| entry.role == "now").map(|entry| entry.title.as_str()), Some("Alpha Song"));
    s.nav = NavSurface::Lattice;
    assert!(folia_app_rune::lattice_extras::lattice_extras_panel(&s).is_some());

    // Local song match dialog edits and restores real library rows.
    let temp = std::env::temp_dir().join(format!("folia-d3-local-dialog-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).unwrap();
    let db = temp.join("library.db");
    let music_root = temp.join("Music");
    std::fs::create_dir_all(&music_root).unwrap();
    std::fs::write(music_root.join("alpha.mp3"), b"not-audio").unwrap();
    let mut library = folia_library::Library::open(&db).unwrap();
    library.add_folder(&music_root).unwrap();
    library.scan().unwrap();
    let stored = library.tracks().unwrap().into_iter().next().expect("scanned track");
    let track_id = stored.id;
    assert!(library.edit_local_song_metadata(track_id, "Original", Some("Artist"), Some("Album")).is_ok());
    let stored = library.tracks().unwrap().into_iter().find(|track| track.id == track_id).unwrap();
    drop(library);
    s.library_db = Some(db.clone());
    s.library_tracks = vec![stored.clone()];
    s.collection.tracks = vec![folia_ui_rune::collection::CollectionTrack {
        id: track_id,
        title: stored.title.clone(),
        artist: stored.artist.clone(),
        album: stored.album.clone(),
        duration: stored.duration,
        cover: None,
        file_name: None,
        file_path: Some(stored.path.to_string_lossy().into_owned()),
        file_last_modified: None,
        disc_number: None,
        track_number: None,
        aliases: Vec::new(),
        translated_names: Vec::new(),
        liked: false,
        online: None,
        artists: Vec::new(),
        cover_url: None,
        listen_count: None,
    }];
    s.play_collection_track(0);
    assert_eq!(s.playback.current().map(|track| track.id), Some(track_id));
    assert!(s.open_local_song_match_dialog());
    if let Some(dialog) = s.local_song_match.as_mut() {
        dialog.title = rune::TextEdit::new("Renamed");
    }
    assert!(s.apply_local_song_match_dialog());
    assert!(s.local_song_match.is_none());
    let lib = folia_library::Library::open(&db).unwrap();
    assert_eq!(lib.tracks().unwrap().first().map(|track| track.title.as_str()), Some("Renamed"));
    drop(lib);
    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn ponders_full_tutorial_catalog_lessons_steps_actions_and_seen() {
    let mut s = state();
    let targets = folia_app_rune::ponder_tour::catalog_targets();
    assert!(targets.len() >= 50);
    let command = folia_app_rune::palette::COMMANDS
        .iter()
        .find(|command| command.upstream_id == "ponder-current-page")
        .expect("ponder-current-page command");
    assert!(folia_app_rune::palette::is_available_pub(&s, command));
    assert!(folia_app_rune::palette::execute(&mut s, command.id, ""));
    assert!(s.ponder_tour.open);
    assert!(folia_app_rune::ponder_tour::ponder_tour_overlay(&s).is_some());
    let view = s.ponder_tour_view().expect("tour view");
    assert_eq!(view.target_id, "player-page");
    assert!(!view.title_key.is_empty() && !view.summary_key.is_empty());
    assert!(view.scene_count >= 2);
    let caption = view.caption_text.clone();
    assert!(!caption.is_empty() && caption != view.caption_key, "caption text resolved through i18n");
    assert!(s.settings.ponder.seen.iter().any(|id| id == "player-page"));
    assert_eq!(s.settings.ponder.last_seen_onboarding_version.as_deref(), Some("1"));
    s.ponder_tour_next_scene();
    assert_eq!(s.ponder_tour_view().unwrap().scene_index, 1);
    s.ponder_tour_prev_scene();
    assert_eq!(s.ponder_tour_view().unwrap().scene_index, 0);
    // Search filters the target list, selecting another lesson resets scenes.
    s.ponder_tour.query = rune::TextEdit::new("wallpaper");
    let filtered = s.ponder_tour_filtered();
    assert!(!filtered.is_empty() && filtered.len() < targets.len());
    let desktop_index = targets
        .iter()
        .position(|entry| entry.get("definition").unwrap_or(entry).get("id").and_then(|id| id.as_str()) == Some("folia-desktop"))
        .expect("desktop lesson");
    s.ponder_tour_select_target(desktop_index);
    assert_eq!(s.ponder_tour_view().unwrap().target_id, "folia-desktop");
    assert!(s.ponder_tour_view().unwrap().action_anchor.is_some());
    assert!(s.ponder_tour_run_action());
    assert!(!s.ponder_tour.open);
    assert_eq!(s.settings_open, Some(folia_app_rune::settings_ui::SettingsSection::Desktop));
}

#[test]
fn collection_export_entity_editor_organizer_and_cover_use_real_library() {
    use folia_core::local_groups::{LocalGroup, LocalGroupKind};
    let temp = std::env::temp_dir().join(format!("folia-d3-collection-ops-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    let root = temp.join("Music");
    std::fs::create_dir_all(root.join("rock")).unwrap();
    std::fs::write(root.join("rock/Artist - Song.mp3"), b"not-audio").unwrap();
    std::fs::write(root.join("rock/Other - Two.mp3"), b"not-audio").unwrap();
    let db = temp.join("library.db");
    let mut library = folia_library::Library::open(&db).unwrap();
    library.add_folder(&root).unwrap();
    library.scan().unwrap();
    let tracks = library.tracks().unwrap();
    let first_id = tracks[0].id;
    let second_id = tracks[1].id;
    drop(library);

    let mut s = state();
    s.library_db = Some(db.clone());
    s.cache_dir = Some(temp.join("cache"));
    s.library_slot = Some(Default::default());
    folia_app_rune::library_host::refresh_library_from_db(&mut s);
    assert_eq!(s.library_tracks.len(), 2);

    // Entity editor renames every track carrying the source artist.
    let source_artist = s.library_tracks[0].artist.clone().unwrap();
    s.open_entity_editor(folia_app_rune::collection_ops::EntityEditorKind::Artist, source_artist.clone());
    if let Some(editor) = s.entity_editor.as_mut() {
        editor.target = rune::TextEdit::new("Renamed Artist");
    }
    assert!(s.apply_entity_editor() >= 1);
    assert!(s.entity_editor.is_none());
    let lib = folia_library::Library::open(&db).unwrap();
    assert!(lib.tracks().unwrap().iter().any(|track| track.artist.as_deref() == Some("Renamed Artist")));
    drop(lib);

    // Organizer single-song edit and restore-to-file metadata.
    assert!(s.open_song_info_organizer(Some(first_id)));
    if let Some(organizer) = s.song_info_organizer.as_mut() {
        organizer.rows[0].title = rune::TextEdit::new("Edited Title");
    }
    assert_eq!(s.apply_song_info_organizer(), 1);
    assert_eq!(s.library_tracks.iter().find(|track| track.id == first_id).unwrap().title, "Edited Title");
    assert!(s.open_song_info_organizer(Some(first_id)));
    assert!(s.restore_song_info_row(0));
    assert_ne!(s.library_tracks.iter().find(|track| track.id == first_id).unwrap().title, "Edited Title");

    // Playlist export writes JSON and M3U8 to explicit paths.
    let mut lib = folia_library::Library::open(&db).unwrap();
    let playlist = lib.create_playlist("Road Mix").unwrap();
    lib.add_to_playlist(playlist.id, &[first_id, second_id]).unwrap();
    drop(lib);
    let group = LocalGroup {
        kind: LocalGroupKind::Folder,
        name: "Road Mix".to_owned(),
        song_ids: Vec::new(),
        cover_song_id: None,
        id: format!("playlist-{}", playlist.id),
        is_virtual: false,
        track_count: 2,
        description: String::new(),
    };
    s.library_rebuild_groups();
    folia_app_rune::library_nav::open_group(&mut s.library_nav, &group);
    assert!(s.open_playlist_export_dialog());
    let json_path = temp.join("mix.folia-playlist.json");
    let m3u_path = temp.join("mix.m3u8");
    let (json_count, _) = s.export_playlist_to_path(playlist.id, folia_app_rune::collection_ops::PlaylistExportFormat::Json, &json_path).unwrap();
    let (m3u_count, _) = s.export_playlist_to_path(playlist.id, folia_app_rune::collection_ops::PlaylistExportFormat::M3u8, &m3u_path).unwrap();
    assert_eq!((json_count, m3u_count), (2, 2));
    let parsed: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
    assert_eq!(parsed["format"], "folia-playlist");
    assert!(std::fs::read_to_string(&m3u_path).unwrap().starts_with("#EXTM3U"));
    s.cancel_playlist_export_dialog();

    // Collection cover pin is stored and used by home card projection.
    let folder_group = LocalGroup {
        kind: LocalGroupKind::Folder,
        name: "Music".to_owned(),
        song_ids: vec![first_id.to_string()],
        cover_song_id: None,
        id: "folder-Music".to_owned(),
        is_virtual: false,
        track_count: 2,
        description: String::new(),
    };
    folia_app_rune::library_nav::open_group(&mut s.library_nav, &folder_group);
    let cover = temp.join("cover.png");
    std::fs::write(&cover, b"png").unwrap();
    assert!(s.set_current_collection_cover(&cover));
    let lib = folia_library::Library::open(&db).unwrap();
    assert!(lib.collection_covers().unwrap().contains_key("folder-Music"));
    drop(lib);

    // Directory focused-row commands: rescan/remove what the selected folder item names.
    let row = |id: i64, path: String| folia_ui_rune::collection::CollectionTrack {
        id,
        title: String::new(),
        artist: None,
        album: None,
        duration: 0.0,
        cover: None,
        file_name: None,
        file_path: Some(path),
        file_last_modified: None,
        disc_number: None,
        track_number: None,
        aliases: Vec::new(),
        translated_names: Vec::new(),
        liked: false,
        online: None,
        artists: Vec::new(),
        cover_url: None,
        listen_count: None,
    };
    let rows = vec![
        row(first_id, format!("{}/rock/Artist - Song.mp3", root.to_string_lossy().replace('\\', "/"))),
        row(second_id, format!("{}/rock/Other - Two.mp3", root.to_string_lossy().replace('\\', "/"))),
    ];
    s.library_rows = rows;
    s.directory_panel.open = true;
    s.directory_panel.selected_ids.insert("folder-Music/rock".to_owned());
    let cmd = |id: &str| folia_app_rune::palette::COMMANDS.iter().find(|command| command.upstream_id == id).unwrap();
    let rescan = cmd("directory-rescan-root");
    assert!(folia_app_rune::palette::is_available_pub(&s, rescan));
    let clear = cmd("directory-clear-ignore");
    assert!(!folia_app_rune::palette::is_available_pub(&s, clear), "not ignored yet");
    s.directory_panel.selected_ids.clear();
    s.directory_panel.selected_ids.insert("folder-Music".to_owned());
    let remove = cmd("directory-remove-root");
    assert!(folia_app_rune::palette::is_available_pub(&s, remove));
    assert!(folia_app_rune::palette::execute(&mut s, remove.id, ""));
    assert_eq!(s.directory_remove_root_confirm.as_deref(), Some("Music"));
    s.directory_remove_root_confirm = None;
    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn six_dead_player_and_window_settings_drive_their_controls() {
    use folia_app_rune::view::titlebar_options;
    use folia_ui_rune::capsule::CapsuleHost;
    let mut s = state();
    // Titlebar reveal: hidden until the pointer reaches the 56px reveal strip
    // (or the always-show setting is on); click-through hides it regardless.
    assert!(!s.titlebar_controls_visible(), "no pointer and no setting: controls hidden");
    s.pointer_moved(400.0, 100.0);
    assert!(!s.titlebar_controls_visible());
    s.pointer_moved(400.0, 20.0);
    assert!(s.titlebar_controls_visible(), "top strip reveals the window controls");
    s.pointer_left();
    assert!(!s.titlebar_controls_visible());
    s.settings.player.always_show_main_window_titlebar = true;
    assert!(s.titlebar_controls_visible());
    assert!(titlebar_options(&s).controls_visible);
    s.settings.desktop.main_click_through = true;
    assert!(!s.titlebar_controls_visible(), "click-through hides the controls");
    s.settings.desktop.main_click_through = false;
    // Titlebar side moves the back button down when controls sit on the left.
    assert_eq!(s.player_back_button_top(), 24.0);
    s.settings.desktop.titlebar_side = folia_store::TitlebarSide::Left;
    assert_eq!(s.player_back_button_top(), 48.0);
    assert!(titlebar_options(&s).side_left);
    assert!(titlebar_options(&s).show_fullscreen, "fullscreen button shows by default");
    s.settings.desktop.hide_fullscreen_button = true;
    assert!(!titlebar_options(&s).show_fullscreen, "hide-fullscreen-button setting removes it");
    s.settings.desktop.hide_fullscreen_button = false;
    // Header blur: player page only, off in click-through, tied to controls visible.
    assert!(!s.titlebar_backdrop_visible());
    s.settings.player.header_blur = true;
    assert!(s.shows_player_header_blur());
    assert!(s.titlebar_backdrop_visible(), "always-show titlebar reveals the backdrop");
    s.pointer_left();
    s.settings.player.always_show_main_window_titlebar = false;
    assert!(!s.titlebar_backdrop_visible(), "backdrop follows the revealed titlebar");
    s.settings.player.always_show_main_window_titlebar = true;
    s.nav = NavSurface::Collection;
    assert!(!s.shows_player_header_blur(), "the blur backdrop is player-only");
    s.nav = NavSurface::Player;
    // Back button: hover hotspot 120px top-left, panel open, or always setting.
    assert!(!s.player_back_button_visible());
    s.pointer_moved(60.0, 60.0);
    assert!(s.player_back_button_visible(), "top-left hotspot reveals the back button");
    s.pointer_moved(60.0, 200.0);
    assert!(!s.player_back_button_visible());
    s.pointer_left();
    s.settings.player.always_show_back_button = true;
    assert!(s.player_back_button_visible());
    s.settings.player.always_show_back_button = false;
    s.player_panel_open = true;
    assert!(s.player_back_button_visible(), "an open panel keeps the back button");
    s.player_panel_open = false;
    // Track switch arrows: hidden unless the title navigator is hovered or the setting is on.
    assert!(!s.capsule_title_arrows_visible());
    s.capsule_title_hovered = true;
    assert!(s.capsule_title_arrows_visible(), "hovering the title zone reveals the arrows");
    s.capsule_title_hovered = false;
    s.settings.player.always_show_track_switch_buttons = true;
    assert!(s.capsule_title_arrows_visible(), "always-show keeps the arrows visible");
}

#[test]
fn auto_skip_unplayable_decides_which_online_failures_stop() {
    let mut s = state();
    // Unplayable refusal cases stop when the setting is off and skip when on.
    for case in ["subscription-required", "purchase-required", "entitlement-required", "preview-only", "region-restricted"] {
        s.settings.playback.auto_skip_unplayable = false;
        assert!(s.online_failure_stops_playback(case), "off: {case} stops playback");
        s.settings.playback.auto_skip_unplayable = true;
        assert!(!s.online_failure_stops_playback(case), "on: {case} auto-skips");
    }
    // A sign-in or account refusal is never skipped, even with the setting on.
    s.settings.playback.auto_skip_unplayable = true;
    assert!(s.online_failure_stops_playback("sign-in-needed"));
    assert!(s.online_failure_stops_playback("account-refused"));
    assert!(s.online_failure_stops_playback("not-configured"));
    // Transport / unplayable media failures always walk the queue.
    for case in ["unreachable", "audio-unplayable", "taken-down", "unknown"] {
        assert!(!s.online_failure_stops_playback(case), "{case} skips");
    }
}

#[test]
fn online_errors_classify_into_the_upstream_failure_cases() {
    use folia_app_rune::engine::classify_online_failure;
    use folia_omni::OmniError;
    assert_eq!(classify_online_failure(&OmniError::SubscriptionRequired), "subscription-required");
    assert_eq!(classify_online_failure(&OmniError::SignedOut), "sign-in-needed");
    assert_eq!(classify_online_failure(&OmniError::Unavailable), "audio-unplayable");
    assert_eq!(classify_online_failure(&OmniError::CustomSourceUnavailable), "not-configured");
    assert_eq!(classify_online_failure(&OmniError::Response("preview-only track".to_owned())), "preview-only");
    assert_eq!(classify_online_failure(&OmniError::Response("blocked in your region".to_owned())), "region-restricted");
    assert_eq!(classify_online_failure(&OmniError::Response("purchase required".to_owned())), "purchase-required");
    assert_eq!(classify_online_failure(&OmniError::Response("sign-in needed".to_owned())), "sign-in-needed");
    assert_eq!(classify_online_failure(&OmniError::Response("taken down".to_owned())), "audio-unplayable");
    assert_eq!(classify_online_failure(&OmniError::Response("network timeout".to_owned())), "unreachable");
    assert_eq!(classify_online_failure(&OmniError::Response("something else".to_owned())), "unknown");
}

#[test]
fn theme_source_commands_switch_the_generation_source() {
    use folia_app_rune::palette::{COMMANDS, execute, is_available_pub};
    use folia_store::ThemeGenerationSource;
    let mut s = state();
    assert_eq!(s.song_theme.generation_source, ThemeGenerationSource::Ai, "upstream default");
    let cover = COMMANDS.iter().find(|command| command.upstream_id == "theme-source-cover").expect("cover command registered");
    let ai = COMMANDS.iter().find(|command| command.upstream_id == "theme-source-ai").expect("ai command registered");
    assert!(is_available_pub(&s, cover), "cover becomes available while AI is the source");
    assert!(!is_available_pub(&s, ai), "the current source's own command is hidden");
    assert!(execute(&mut s, cover.id, ""));
    assert_eq!(s.song_theme.generation_source, ThemeGenerationSource::Cover);
    assert!(!execute(&mut s, cover.id, ""), "already the current source: rejects");
    assert!(execute(&mut s, ai.id, ""));
    assert_eq!(s.song_theme.generation_source, ThemeGenerationSource::Ai);
}

#[test]
fn search_current_command_takes_input_and_runs_from_the_palette() {
    let mut s = state();
    let entry = folia_app_rune::palette::COMMANDS
        .iter()
        .find(|command| command.upstream_id == "search-current")
        .expect("upstream search-current command registered");
    assert!(entry.requires_input, "the palette's input phase carries the query");
    assert_eq!(entry.execute_shortcut, Some('f'), "upstream execute mode :f");
    assert_eq!(entry.title, "Search songs");
    assert!(!folia_app_rune::palette::execute(&mut s, entry.id, "   "), "an empty query rejects and keeps the palette open");
    assert!(!s.search_workspace.open, "rejecting leaves the workspace closed");
    assert!(!folia_app_rune::palette::execute(&mut s, entry.id, "midnight"), "no online provider configured: the search cannot start");
}

#[test]
fn side_list_toggle_stamps_entrance_clock_and_carries_sort() {
    use folia_ui_rune::collection::CollectionScreen;
    let mut s = state();
    assert!(!s.collection_list_open());
    s.collection_toggle_list_open();
    assert!(s.collection_list_open());
    assert!(s.collection_list_opened_at().is_some());
    // Local-folder collections support sorting, defaulting fileName/asc.
    assert!(matches!(
        s.collection_list_sort(),
        Some((folia_ui_rune::sortlist::SortField::FileName, folia_ui_rune::sortlist::SortDirection::Asc))
    ));
    s.collection_toggle_list_open();
    assert!(s.collection_list_opened_at().is_none());
}
