//! Execution and availability for the remaining upstream command ids registered
//! by `surface_catalog`. Supported ids drive real surfaces here; unsupported ids
//! stay hidden (available = false) rather than pretending to work.

use folia_ui_rune::collection::CollectionScreen;
use folia_ui_rune::sortlist::SortField;
use folia_store::HomeTab;

use crate::state::{AppState, NavSurface};

pub fn group(id: &str) -> &'static str {
    if id.starts_with("fm-") {
        "playback"
    } else if id.starts_with("grid-") || id.starts_with("directory-") || id.starts_with("artist-") {
        "grid"
    } else if id.starts_with("panel-") {
        "panel"
    } else if id.starts_with("home-") {
        "navigation"
    } else if id.starts_with("playback-") {
        "playback"
    } else if id.starts_with("lyric-") || id.starts_with("search-") {
        "search"
    } else if id.starts_with("background-")
        || id.starts_with("visualizer-")
        || id.starts_with("background-pick-")
        || id.starts_with("video-")
        || id.starts_with("scene-")
        || id.starts_with("perf-")
        || id.starts_with("lattice-")
        || id.starts_with("library-wall-")
    {
        "visualizer"
    } else {
        "settings"
    }
}

fn is_grid_suite(state: &AppState) -> bool {
    matches!(
        folia_ui_rune::bravais::LibrarySuiteId::from_str_opt(&state.settings.home.library_suite)
            .unwrap_or(folia_ui_rune::bravais::LibrarySuiteId::Bravais),
        folia_ui_rune::bravais::LibrarySuiteId::Grid | folia_ui_rune::bravais::LibrarySuiteId::Tui
    )
}

fn current_group(state: &AppState) -> Option<String> {
    crate::library_nav::current_group_id(&state.library_nav).map(str::to_owned)
}

fn current_online_collection(state: &AppState) -> Option<(String, folia_omni::Collection)> {
    let key = current_group(state)?;
    if !crate::online_library::is_online_collection_key(&key) {
        return None;
    }
    state.online_library.collection_for_key(&key).cloned().map(|collection| (key, collection))
}

fn artist_key(state: &AppState) -> Option<String> {
    let (key, collection) = current_online_collection(state)?;
    (collection.kind == folia_omni::CollectionKind::Artist).then_some(key)
}

fn collection_layer(state: &AppState) -> bool {
    matches!(state.nav, NavSurface::Collection) && state.library_nav.in_collection()
}

fn grid_layer(state: &AppState) -> bool {
    collection_layer(state) && is_grid_suite(state)
}

pub fn available(state: &AppState, id: &str) -> bool {
    match id {
        other if other.starts_with("search-history-") => other
            .trim_start_matches("search-history-")
            .parse::<usize>()
            .ok()
            .is_some_and(|index| {
                index < state.settings.search.history.len()
                    && (state.has_local_songs_for_search()
                        || state.online.as_ref().is_some_and(|host| !host.omni().shown_providers().is_empty())
                        || state.navidrome_search_ready())
            }),
        other if other.starts_with("fm-mode-pick-") || other.starts_with("fm-scene-pick-") => {
            let (scene, value_id) = if let Some(value) = other.strip_prefix("fm-mode-pick-") {
                (false, value)
            } else if let Some(value) = other.strip_prefix("fm-scene-pick-") {
                (true, value)
            } else {
                (false, "")
            };
            crate::palette::fm_mode_provider(state).is_some_and(|provider| {
                state.online.as_ref().is_some_and(|host| {
                    let catalog = host.omni().personal_fm_catalog(&provider);
                    if scene {
                        catalog.scenes.iter().any(|entry| entry.id == value_id)
                    } else {
                        catalog.modes.iter().any(|entry| entry.id == value_id)
                    }
                })
            })
        }
        other if other.starts_with("source-enable-") || other.starts_with("source-matching-") || other.starts_with("source-disable-") => {
            let (target, source_id) = if let Some(value) = other.strip_prefix("source-enable-") {
                ("enabled", value)
            } else if let Some(value) = other.strip_prefix("source-matching-") {
                ("matching", value)
            } else if let Some(value) = other.strip_prefix("source-disable-") {
                ("disabled", value)
            } else {
                ("", "")
            };
            let current = state
                .online
                .as_ref()
                .map(|host| host.omni().source_state(source_id))
                .or_else(|| state.source_states.get(source_id).cloned())
                .unwrap_or_else(|| "enabled".to_owned());
            let current = current.as_str();
            !source_id.is_empty()
                && current != target
                && state.online.as_ref().is_some_and(|host| host.omni().providers().iter().any(|(id, _)| *id == source_id))
        }
        other if other.starts_with("gpu-preference-") => {
            let requested = other.trim_start_matches("gpu-preference-");
            let current = match state.settings.graphics.gpu_preference {
                folia_store::GpuPreference::Auto => "auto",
                folia_store::GpuPreference::HighPerformance => "high-performance",
                folia_store::GpuPreference::LowPower => "low-power",
            };
            cfg!(windows)
                && matches!(requested, "auto" | "high-performance" | "low-power")
                && requested != current
        }
        other if other.starts_with("native-smtc-cover-size-") => {
            cfg!(windows)
                && state.settings.desktop.native_smtc_enabled
                && crate::palette::NATIVE_SMTC_COVER_SIZES.contains(&other.trim_start_matches("native-smtc-cover-size-"))
                && state.settings.desktop.native_smtc_cover_size != other.trim_start_matches("native-smtc-cover-size-")
        }
        other if other.starts_with("visualizer-pick-") => {
            crate::palette::VISUALIZER_PICKER_MODES.contains(&other.trim_start_matches("visualizer-pick-"))
        }
        other if other.starts_with("background-pick-") => {
            crate::palette::BACKGROUND_PICKER_MODES.contains(&other.trim_start_matches("background-pick-"))
        }
        // --- grid surface ---
        "grid-sort-file-name" | "grid-sort-modified-date" | "grid-sort-album-track" | "grid-sort-direction" => {
            grid_layer(state) && state.collection.list_sort.is_some()
        }
        "grid-toggle-info-panel" | "grid-toggle-track-list" => grid_layer(state),
        "grid-resync-folder" => {
            collection_layer(state)
                && state.library_db.is_some()
                && current_group(state).is_some_and(|key| key.starts_with("folder-"))
        }
        "grid-resync-all-folders" => {
            collection_layer(state) && state.library_db.is_some() && !state.directory_import_roots().is_empty()
        }
        "grid-reorder-playlist" | "grid-toggle-edit-mode" => {
            collection_layer(state)
                && state.library_db.is_some()
                && current_group(state).is_some_and(|key| key.starts_with("playlist-"))
        }
        "grid-reload-online-collection" | "grid-toggle-subscribe" => {
            collection_layer(state) && current_group(state).is_some_and(|key| crate::online_library::is_online_collection_key(&key))
        }
        "grid-collect-filtered" | "grid-shuffle-play-filtered" => {
            collection_layer(state) && !state.collection.tracks.is_empty()
        }
        "grid-save-to-folia" => {
            collection_layer(state)
                && state.library_db.is_some()
                && !state.collection.tracks.is_empty()
                && current_online_collection(state)
                    .is_some_and(|(_, collection)| !collection.owned && matches!(collection.kind, folia_omni::CollectionKind::Playlist | folia_omni::CollectionKind::Album))
        }
        "grid-export-playlist" => {
            state.library_db.is_some()
                && state
                    .current_local_collection_group()
                    .is_some_and(|key| key.starts_with("playlist-"))
        }
        "grid-refresh-from-origin" => {
            state.library_db.is_some()
                && state.online.is_some()
                && state.current_local_playlist_origin().is_some()
                && !state.playlist_origin_refresh.as_ref().is_some_and(|refresh| refresh.active)
        }
        "grid-edit-entity" => crate::collection_ops::can_edit_current_entity(state, false),
        "grid-organize-song-info" => state.library_db.is_some() && crate::collection_ops::current_is_local_folder(state),
        "grid-set-cover" => state.library_db.is_some() && state.current_local_collection_group().is_some(),
        "playback-edit-local-song-info" => {
            state.library_db.is_some()
                && state.playback.current().is_some_and(|track| track.online.is_none() && track.id > 0)
        }
        "playback-restore-file-metadata" => state.can_restore_playing_song_metadata(),
        // --- directory surface ---
        "directory-play-selection"
        | "directory-enqueue-selection"
        | "directory-create-playlist"
        | "directory-remove-selection" => {
            state.directory_panel.open && state.directory_batch_capabilities().can_use_tracks
        }
        "directory-select-all" => state.directory_panel.open,
        "directory-clear-selection" => state.directory_panel.open && !state.directory_panel.selected_ids.is_empty(),
        "directory-toggle-hidden" => crate::collection_ops::focused_hideable_playlist_key(state)
            .is_some_and(|key| folia_core::directory_visibility::is_hideable(folia_core::directory_visibility::type_of_key(&key), None)),
        "directory-clear-ignore" => state.directory_panel.open
            && state.library_db.is_some()
            && crate::collection_ops::focused_directory_selection(state).is_some_and(|(_, _, _, ignored)| ignored),
        "directory-rescan-root" => state.directory_panel.open
            && crate::collection_ops::focused_directory_selection(state).is_some_and(|(_, _, root, _)| {
                state.directory_import_roots().iter().any(|absolute| std::path::Path::new(absolute).file_name().is_some_and(|name| name == std::ffi::OsStr::new(&root)))
            }),
        "directory-remove-root" => state.directory_panel.open
            && state.library_db.is_some()
            && crate::collection_ops::focused_directory_selection(state).is_some_and(|(_, folder, root, _)| {
                !folder.contains('/') && state.directory_import_roots().iter().any(|absolute| std::path::Path::new(absolute).file_name().is_some_and(|name| name == std::ffi::OsStr::new(&root)))
            }),
        "directory-manage-hidden" => matches!(state.nav, NavSurface::Collection),
        // --- artist surface ---
        "artist-play-top-songs" | "artist-shuffle-top-songs" | "artist-enqueue-top-songs" | "artist-reload" => {
            artist_key(state).is_some()
        }
        "artist-retry-albums" => {
            let Some(key) = artist_key(state) else { return false };
            state.online.as_ref().is_some_and(|_| {
                state.online_library.artist_surfaces.get(&key).is_some_and(|surface| {
                    surface.loaded && !surface.in_flight && !surface.album_page_in_flight && !surface.albums_exhausted
                })
            })
        }
        "artist-edit-entity" => crate::collection_ops::can_edit_current_entity(state, true),
        "artist-open-all-songs" => artist_key(state).is_some(),
        // --- player panel tabs ---
        "panel-cover" | "panel-controls" | "panel-queue" | "panel-account" | "panel-local" => {
            let tab = id.strip_prefix("panel-").unwrap_or_default();
            state.playback.current().is_some() && crate::player_panel_ui::panel_tabs().iter().any(|entry| entry.id == tab)
        }
        // --- home tabs ---
        "home-local" => state.home_tab_enabled("local"),
        "home-albums" => state.home_tab_enabled("albums"),
        "home-radio" => state.home_tab_enabled("radio") && state.home_sections.iter().any(|section| section.key.starts_with("online-radio:")),
        "home-explore" => state.home_tab_enabled("explore") && state.home_sections.iter().any(|section| section.key.starts_with("online-explore")),
        "home-navidrome" => state.home_tab_enabled("navidrome") && state.home_sections.iter().any(|section| section.key.contains("navidrome")),
        // --- HiFi ---
        "hifi-toggle" | "hifi-software-volume-toggle" => true,
        "hifi-redetect-mpv" | "hifi-download-mpv" => state.hifi.is_some(),
        "hifi-signal-path" => state.hifi_route_current(),
        // --- mods ---
        "mods" | "mods-market" | "mods-check-updates" => state.settings.desktop.mod_system_enabled,
        // --- execute mode surface ---
        "execute-mode" => true,
        "ponder-current-page" => true,
        // --- picker / settings surfaces ported ---
        "background-picker" | "visualizer-picker" | "library-wall-look-picker"
        | "settings-visualizer-background"
        | "library-wall-windows-picker"
        | "lattice-poster-tint" | "settings-gridview-cards" | "settings-reduce-motion"
        | "settings-subtitles" | "video-layer-pick" | "video-layer-toggle"
        | "lyric-segmentation" | "obs-toggle-keep-main-window-animation"
        | "obs-toggle-track-card" | "desktop-toggle-lyric-api" | "lyric-fallback-toggle"
        | "playback-recommendation-preferences" | "playback-station-mode"
        | "settings-toggle-track-click-filtered-queue" | "perf-check-run"
        | "export-lyric-cache" | "sync-now" | "scene-reload" => true,
        "desktop-toggle-native-smtc" | "settings-native-smtc" => cfg!(windows),
        "lattice-focus-current" => state.queue_index.is_some(),
        "panel-navi" => state
            .playback
            .current()
            .and_then(|track| track.online.as_ref())
            .is_some_and(|online| online.provider == "navidrome"),
        "panel-onlineLyrics" => state.playback.current().and_then(|track| track.online.as_ref()).is_some(),
        "playback-undo-queue-replace" => state.queue_undo.is_some(),
        "playback-auto-match-best-lyric" => state.playback.current().is_some(),
        "provider-playback-setup" => true,
        "source-enable" | "source-matching" | "source-disable" => state
            .online
            .as_ref()
            .is_some_and(|host| !host.omni().active_provider_id().is_empty()),
        "settings-now-playing-card-position" => true,
        "settings-player-bottom-bar-position" => true,
        // --- search sources ---
        "search-local" => state.has_local_songs_for_search(),
        "search-navidrome" => state.navidrome_search_ready(),
        other if other.starts_with("search-")
            && !matches!(other, "search-local" | "search-navidrome" | "search-current")
            && !other.starts_with("search-history-") =>
        {
            let provider = other.trim_start_matches("search-");
            state
                .online
                .as_ref()
                .is_some_and(|host| host.omni().shown_providers().iter().any(|(id, _)| *id == provider))
        }
        // --- local library ---
        "local-library-fill-missing" => {
            state.settings.local_library.any_metadata_field_on() && state.online.is_some()
        }
        "local-library-restore-all" => state.library_db.is_some(),
        "settings-local-library" | "settings-local-library-ignore" => true,
        "desktop-toggle-wallpaper-mode" => cfg!(windows),
        "desktop-toggle-wallpaper-dock-autohide" => cfg!(target_os = "macos"),
        "library-wall-seam-direction-picker" | "library-wall-seam-style-picker" | "library-wall-home-wide-seam-toggle" => false,
        // --- desktop window controls ---
        "desktop-toggle-remote-control" | "desktop-toggle-main-window-always-on-top" => true,
        "desktop-unlock-remote-control" => state.settings.remote.click_through,
        _ => false,
    }
}

pub fn execute(state: &mut AppState, id: &str, input: &str) -> bool {
    if !available(state, id) {
        return false;
    }
    match id {
        // --- grid surface ---
        "grid-sort-file-name" | "grid-sort-modified-date" | "grid-sort-album-track" => {
            let field = match id {
                "grid-sort-file-name" => SortField::FileName,
                "grid-sort-modified-date" => SortField::FileLastModified,
                _ => SortField::AlbumTrack,
            };
            if let Some((_, direction)) = state.collection.list_sort {
                state.collection.list_sort = Some((field, direction));
            }
            true
        }
        "grid-sort-direction" => {
            if let Some((field, direction)) = state.collection.list_sort {
                state.collection.list_sort = Some((field, direction.flipped()));
            }
            true
        }
        "grid-toggle-info-panel" => {
            state.collection_toggle_info_open();
            true
        }
        "grid-toggle-track-list" => {
            state.collection_toggle_list_open();
            true
        }
        "grid-resync-folder" => {
            let Some(key) = current_group(state) else { return false };
            let folder = key.strip_prefix("folder-").unwrap_or(&key).to_owned();
            let result = state.directory_batch_run(folia_library::directory::DirectoryBatchAction::RescanRoot, Some(&folder));
            state.directory_notice_result(&result);
            true
        }
        "grid-resync-all-folders" => {
            let roots = state.directory_import_roots();
            for root in roots {
                let leaf = std::path::Path::new(&root)
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or(root);
                let result = state.directory_batch_run(folia_library::directory::DirectoryBatchAction::RescanRoot, Some(&leaf));
                state.directory_notice_result(&result);
            }
            true
        }
        "grid-reorder-playlist" | "grid-toggle-edit-mode" => {
            if id == "grid-toggle-edit-mode" {
                state.collection.collection_edit_mode = !state.collection.collection_edit_mode;
                return true;
            }
            let Some(playlist_id) = current_group(state).and_then(|key| key.strip_prefix("playlist-").and_then(|raw| raw.parse::<i64>().ok())) else {
                return false;
            };
            if state.playlist_host.is_none() {
                state.open_playlist_host();
            }
            state.playlist_host_select(playlist_id);
            true
        }
        "grid-reload-online-collection" => {
            let Some(key) = current_group(state) else { return false };
            let Some(collection) = state.online_library.collection_for_key(&key).cloned() else { return false };
            let revision = state.online_library.revision();
            state
                .online_library
                .resources
                .insert(key.clone(), crate::online_library::OnlineCollectionResource::new(collection, revision));
            state.ensure_online_collection_resource(&key);
            state.library_apply_layer();
            true
        }
        "grid-toggle-subscribe" => {
            let Some(key) = current_group(state) else { return false };
            state.online_toggle_subscribe(&key)
        }
        "grid-collect-filtered" => {
            state.collect_collection_filtered();
            true
        }
        "grid-shuffle-play-filtered" => {
            state.play_collection_shuffled();
            true
        }
        "grid-save-to-folia" => {
            let Some((key, collection)) = current_online_collection(state) else { return false };
            let Some(db) = state.library_db.clone() else { return false };
            let tracks = state.online_library.resources.get(&key).map(|resource| resource.tracks.clone()).unwrap_or_default();
            if tracks.is_empty() {
                return false;
            }
            let origin = folia_library::PlaylistOrigin::new(&collection.provider, &collection.id, &collection.name, 0);
            let name = collection.name.clone();
            let Ok(mut library) = folia_library::Library::open(&db) else { return false };
            let Ok((playlist, _result)) = library.save_collection_as_playlist(&name, &tracks, Some(origin)) else {
                return false;
            };
            let playlist_id = playlist.id;
            state.library_rebuild_groups();
            state.library_apply_layer();
            if state.playlist_host.is_none() {
                state.open_playlist_host();
            }
            state.playlist_host_select(playlist_id);
            true
        }
        "grid-export-playlist" => state.open_playlist_export_dialog(),
        "grid-organize-song-info" => state.open_song_info_organizer(None),
        "grid-edit-entity" => state.open_entity_editor_for_current_collection(),
        "artist-edit-entity" => state.open_entity_editor_for_current_collection(),
        "artist-open-all-songs" => state.open_artist_all_songs(),
        "grid-refresh-from-origin" => state.start_refresh_current_playlist_from_origin(),
        "grid-set-cover" => state.choose_current_collection_cover(),
        "playback-edit-local-song-info" => state.open_playing_song_metadata_editor(),
        "playback-restore-file-metadata" => state.restore_playing_song_metadata(),
        // --- directory surface ---
        "directory-play-selection" => {
            let result = state.directory_batch_run(folia_library::directory::DirectoryBatchAction::Play, None);
            state.directory_notice_result(&result);
            true
        }
        "directory-enqueue-selection" => {
            let result = state.directory_batch_run(folia_library::directory::DirectoryBatchAction::Enqueue, None);
            state.directory_notice_result(&result);
            true
        }
        "directory-create-playlist" => {
            let name = input.trim();
            if name.is_empty() {
                return false;
            }
            let result = state.directory_batch_run(folia_library::directory::DirectoryBatchAction::CreatePlaylist, Some(name));
            state.directory_notice_result(&result);
            true
        }
        "directory-remove-selection" => {
            state.directory_remove_confirm_open = true;
            state.directory_create_edit = None;
            state.directory_remove_root_confirm = None;
            state.directory_form_error = None;
            true
        }
        "directory-toggle-hidden" => {
            let Some(key) = crate::collection_ops::focused_hideable_playlist_key(state) else { return false };
            state.toggle_wall_card_hidden(&key);
            true
        }
        "directory-clear-ignore" => {
            let Some((_, folder_path, _, true)) = crate::collection_ops::focused_directory_selection(state) else { return false };
            let result = state.directory_batch_run(folia_library::directory::DirectoryBatchAction::ClearIgnore, Some(&folder_path));
            state.directory_notice_result(&result);
            true
        }
        "directory-rescan-root" => {
            let Some((_, _, root_name, _)) = crate::collection_ops::focused_directory_selection(state) else { return false };
            let result = state.directory_batch_run(folia_library::directory::DirectoryBatchAction::RescanRoot, Some(&root_name));
            state.directory_notice_result(&result);
            true
        }
        "directory-remove-root" => {
            let Some((_, _, root_name, _)) = crate::collection_ops::focused_directory_selection(state) else { return false };
            state.directory_remove_root_confirm = Some(root_name);
            state.directory_remove_confirm_open = false;
            state.directory_create_edit = None;
            state.directory_form_error = None;
            true
        }
        "directory-select-all" => {
            state.directory_select_all();
            true
        }
        "directory-clear-selection" => {
            state.directory_panel.clear_selection();
            true
        }
        "directory-manage-hidden" => {
            use folia_core::directory_visibility::VisibilityMode;
            state.wall_visibility = if state.wall_visibility == VisibilityMode::Manage {
                VisibilityMode::Browse
            } else {
                VisibilityMode::Manage
            };
            state.library_rebuild_groups();
            true
        }
        // --- artist surface ---
        "artist-play-top-songs" => {
            if state.collection.tracks.is_empty() {
                return false;
            }
            state.play_collection_track(0);
            true
        }
        "artist-shuffle-top-songs" => {
            if state.collection.tracks.is_empty() {
                return false;
            }
            state.play_collection_shuffled();
            true
        }
        "artist-enqueue-top-songs" => {
            let order = state.collection_display_order();
            for index in order {
                state.enqueue_collection_track(index);
            }
            true
        }
        "artist-reload" => {
            let Some(key) = artist_key(state) else { return false };
            state.reload_online_artist_collection(&key);
            true
        }
        "artist-retry-albums" => {
            let Some(key) = artist_key(state) else { return false };
            state.retry_online_artist_albums(&key)
        }
        // --- player panel tabs ---
        "panel-cover" | "panel-controls" | "panel-queue" | "panel-account" | "panel-local" => {
            let Some(tab) = id.strip_prefix("panel-") else { return false };
            if !matches!(state.nav, NavSurface::Player) {
                state.close_collection();
            }
            state.player_panel_open = true;
            state.player_panel_tab = tab.to_owned();
            true
        }
        // --- home tabs ---
        "home-local" | "home-albums" | "home-radio" | "home-explore" | "home-navidrome" => {
            let kind = id.strip_prefix("home-").unwrap_or_default();
            state.home_select_tab(kind)
        }
        // --- HiFi ---
        "hifi-toggle" => {
            let next = !state.settings.hifi.enabled;
            state.request_hifi_enabled(next);
            if state.hifi_volume_confirm_open {
                state.open_settings(crate::settings_ui::SettingsSection::Playback);
            }
            true
        }
        "hifi-software-volume-toggle" => {
            state.set_hifi_software_volume(!state.settings.hifi.software_volume);
            true
        }
        "hifi-redetect-mpv" => {
            let Some(host) = state.hifi.as_mut() else { return false };
            host.refresh_runtime();
            true
        }
        "hifi-download-mpv" => {
            let Some(host) = state.hifi.as_mut() else { return false };
            if host.install_in_flight() {
                return false;
            }
            host.install_runtime();
            state.open_settings(crate::settings_ui::SettingsSection::Playback);
            true
        }
        "hifi-signal-path" => {
            state.hifi_signal_panel_open = true;
            true
        }
        // --- mods ---
        "mods" => {
            state.open_settings(crate::settings_ui::SettingsSection::Mods);
            state.mods_query = rune::TextEdit::new(String::new());
            true
        }
        "mods-market" => {
            state.open_settings(crate::settings_ui::SettingsSection::Mods);
            state.mods_query = rune::TextEdit::new(String::new());
            true
        }
        "mods-check-updates" => {
            state.mods_query = rune::TextEdit::new("@updates");
            state.open_settings(crate::settings_ui::SettingsSection::Mods);
            if let Some(mods) = state.mods.as_mut() {
                if let Err(error) = mods.refresh_market_catalog(true) {
                    tracing::warn!(%error, "mod market update check failed");
                }
            }
            true
        }
        // --- execute mode ---
        "execute-mode" => {
            state.palette.open = true;
            state.palette.execute_mode = true;
            state.palette.execute_buffer.clear();
            state.palette.input_command = None;
            true
        }
        "ponder-current-page" => state.open_ponder_tour(),
        other if other.starts_with("search-history-") => {
            let Some(index) = other.trim_start_matches("search-history-").parse::<usize>().ok() else { return false };
            let Some(query) = state.settings.search.history.get(index).cloned() else { return false };
            if !state.search_workspace.open {
                state.search_workspace_open();
            }
            if !state.search_workspace.open {
                return false;
            }
            state.search_workspace_pick_history(&query);
            true
        }
        other if other.starts_with("fm-mode-pick-") || other.starts_with("fm-scene-pick-") => {
            let (scene, value_id) = if let Some(value) = other.strip_prefix("fm-mode-pick-") {
                (false, value)
            } else {
                (true, other.trim_start_matches("fm-scene-pick-"))
            };
            let Some(provider) = crate::palette::fm_mode_provider(state) else { return false };
            if scene {
                state.apply_personal_fm_selection(&provider, "SCENE_RCMD", Some(value_id));
            } else {
                state.apply_personal_fm_selection(&provider, value_id, None);
            }
            true
        }
        other if other.starts_with("source-enable-") || other.starts_with("source-matching-") || other.starts_with("source-disable-") => {
            let (target, source_id) = if let Some(value) = other.strip_prefix("source-enable-") {
                ("enabled", value)
            } else if let Some(value) = other.strip_prefix("source-matching-") {
                ("matching", value)
            } else {
                ("disabled", other.trim_start_matches("source-disable-"))
            };
            if source_id.is_empty() {
                return false;
            }
            state.set_host_source_state(source_id, target);
            true
        }
        other if other.starts_with("gpu-preference-") => {
            let preference = match other.trim_start_matches("gpu-preference-") {
                "auto" => folia_store::GpuPreference::Auto,
                "high-performance" => folia_store::GpuPreference::HighPerformance,
                "low-power" => folia_store::GpuPreference::LowPower,
                _ => return false,
            };
            state.set_gpu_preference(preference);
            true
        }
        other if other.starts_with("native-smtc-cover-size-") => {
            let size = other.trim_start_matches("native-smtc-cover-size-");
            if !crate::palette::NATIVE_SMTC_COVER_SIZES.contains(&size) {
                return false;
            }
            state.settings.desktop.native_smtc_cover_size = size.to_owned();
            state.settings.save_desktop();
            true
        }
        other if other.starts_with("visualizer-pick-") => {
            let mode = other.trim_start_matches("visualizer-pick-");
            if !crate::palette::VISUALIZER_PICKER_MODES.contains(&mode) {
                return false;
            }
            state.set_visualizer_style(mode);
            true
        }
        other if other.starts_with("background-pick-") => {
            let mode = other.trim_start_matches("background-pick-");
            if !crate::palette::BACKGROUND_PICKER_MODES.contains(&mode) {
                return false;
            }
            state.set_background_mode(mode);
            true
        }
        "background-picker" => {
            state.open_background_picker();
            true
        }
        "settings-visualizer-background" => {
            state.open_background_picker();
            true
        }
        "visualizer-picker" => {
            state.open_visualizer_picker();
            true
        }
        "library-wall-look-picker" => {
            state.open_wall_look_picker();
            true
        }
        "library-wall-windows-picker" => {
            state.open_wall_windows_picker();
            true
        }
        "library-wall-seam-direction-picker" => {
            state.open_seam_direction_picker();
            true
        }
        "library-wall-seam-style-picker" => {
            state.open_seam_style_picker();
            true
        }
        "library-wall-home-wide-seam-toggle" => state.toggle_wall_home_wide_seam(),
        "lattice-poster-tint" => {
            state.open_lattice_tint_picker();
            true
        }
        "settings-gridview-cards" => {
            state.open_grid_cards_picker();
            true
        }
        "settings-reduce-motion" => {
            state.open_reduce_motion_picker();
            true
        }
        "settings-subtitles" => {
            state.open_subtitles_picker();
            true
        }
        "settings-now-playing-card-position" => {
            state.begin_toast_positioning();
            true
        }
        "settings-player-bottom-bar-position" => {
            state.begin_bar_positioning();
            true
        }
        "settings-toggle-track-click-filtered-queue" => state.toggle_track_click_filtered_queue(),
        "video-layer-toggle" => {
            let next = !state.settings.appearance.stored_background_mode().is_some_and(|mode| mode == "video");
            state.settings.appearance.set_background_mode(next.then_some("video"));
            state.settings.save_appearance();
            state.apply_settings_to_config();
            true
        }
        "video-layer-pick" => state.pick_video_layer_command(),
        "lyric-segmentation" => {
            state.open_lyric_segmentation_picker();
            true
        }
        "lyric-fallback-toggle" => state.toggle_lyric_fallback(),
        "desktop-toggle-lyric-api" => state.toggle_lyric_api_enabled(),
        "desktop-toggle-native-smtc" | "settings-native-smtc" => state.toggle_native_smtc(),
        "export-lyric-cache" => state.export_lyric_cache_dialog(),
        "lattice-focus-current" => state.lattice_focus_current_command(),
        "obs-toggle-keep-main-window-animation" => {
            let next = !state.settings.stage.obs_keep_main_window_animation;
            state.settings.stage.set_obs_keep_main_window_animation(next);
            state.settings.save_stage();
            true
        }
        "obs-toggle-track-card" => state.toggle_obs_track_card(),
        "panel-navi" => {
            if !matches!(state.nav, NavSurface::Player) {
                state.close_collection();
            }
            state.player_panel_open = true;
            state.player_panel_tab = "navi".to_owned();
            true
        }
        "panel-onlineLyrics" => {
            if !matches!(state.nav, NavSurface::Player) {
                state.close_collection();
            }
            state.player_panel_open = true;
            state.player_panel_tab = "onlineLyrics".to_owned();
            true
        }
        "perf-check-run" => state.run_perf_check_command(),
        "playback-auto-match-best-lyric" => {
            state.open_lyric_match();
            true
        }
        "playback-undo-queue-replace" => state.undo_queue_replace_command(),
        "playback-recommendation-preferences" => {
            state.open_recommendation_picker(false);
            true
        }
        "playback-station-mode" => {
            state.open_recommendation_picker(true);
            true
        }
        "provider-playback-setup" => state.open_provider_playback_setup(),
        "scene-reload" => state.reload_scene_command(),
        "source-enable" => state.source_state_command("enabled"),
        "source-matching" => state.source_state_command("matching"),
        "source-disable" => state.source_state_command("disabled"),
        "sync-now" => state.sync_now_command(),
        // --- search sources ---
        "search-local" => state.search_workspace_open_source("local", input.trim()),
        "search-navidrome" => state.search_workspace_open_source("navidrome", input.trim()),
        other if other.starts_with("search-")
            && !matches!(other, "search-local" | "search-navidrome" | "search-current")
            && !other.starts_with("search-history-") =>
        {
            state.search_workspace_open_source(other.trim_start_matches("search-"), input.trim())
        }
        // --- local library ---
        "local-library-fill-missing" => {
            state.start_local_metadata_fill_with_toast();
            true
        }
        "local-library-restore-all" => {
            state.request_restore_all_local_metadata();
            true
        }
        "settings-local-library" => {
            state.open_settings(crate::settings_ui::SettingsSection::LocalLibrary);
            true
        }
        "settings-local-library-ignore" => {
            state.open_settings(crate::settings_ui::SettingsSection::LocalLibrary);
            state.refresh_local_ignore_roots();
            true
        }
        // --- desktop wallpaper ---
        "desktop-toggle-wallpaper-mode" => {
            state.toggle_wallpaper_mode();
            true
        }
        "desktop-toggle-wallpaper-dock-autohide" => {
            state.settings.desktop.wallpaper_mac_autohide_dock = !state.settings.desktop.wallpaper_mac_autohide_dock;
            state.settings.save_desktop();
            true
        }
        // --- desktop window controls ---
        "desktop-toggle-remote-control" => {
            state.remote_window_open = !state.remote_window_open;
            true
        }
        "desktop-unlock-remote-control" => {
            state.set_remote_click_through(false);
            true
        }
        "desktop-toggle-main-window-always-on-top" => {
            state.settings.desktop.main_always_on_top = !state.settings.desktop.main_always_on_top;
            state.settings.save_desktop();
            true
        }
        _ => false,
    }
}

impl AppState {
    /// Collect the visible collection rows (filtered and sorted) into the
    /// scratchpad — upstream `collect-scope` / `grid-collect-filtered`.
    pub fn collect_collection_filtered(&mut self) {
        let order = self.collection_display_order();
        let tracks: Vec<folia_core::Track> = order
            .iter()
            .filter_map(|index| {
                let id = self.collection.tracks.get(*index)?.id;
                self.library_tracks.iter().find(|track| track.id == id).cloned().or_else(|| {
                    self.online_library
                        .resources
                        .values()
                        .flat_map(|resource| resource.tracks.iter())
                        .find(|track| track.id == id)
                        .cloned()
                })
            })
            .collect();
        if tracks.is_empty() {
            return;
        }
        let name = self.collection_name().to_owned();
        let label = if name.is_empty() { None } else { Some(name.as_str()) };
        self.collect_songs_to_scratchpad(&tracks, label);
    }

    fn home_visibility_kind(kind: &str) -> Option<HomeTab> {
        Some(match kind {
            "local" => HomeTab::Local,
            "albums" => HomeTab::Albums,
            "radio" => HomeTab::Radio,
            "explore" => HomeTab::Explore,
            "navidrome" => HomeTab::Navidrome,
            "playlist" => HomeTab::Playlist,
            "folia" => HomeTab::Folia,
            _ => return None,
        })
    }

    pub fn home_tab_enabled(&self, kind: &str) -> bool {
        let visibility = &self.settings.general.home_tabs_visibility;
        match kind {
            "local" => visibility.local,
            "albums" => visibility.albums,
            "radio" => visibility.radio,
            "explore" => visibility.explore,
            "navidrome" => true,
            "playlist" => visibility.playlist,
            "folia" => visibility.folia,
            _ => true,
        }
    }

    pub fn apply_saved_home_tab(&mut self) {
        let kind = match self.settings.general.home_tab {
            HomeTab::Local => "local",
            HomeTab::Albums => "albums",
            HomeTab::Radio => "radio",
            HomeTab::Explore => "explore",
            HomeTab::Navidrome => "navidrome",
            HomeTab::Playlist | HomeTab::Folia => return,
        };
        if self.home_tab_enabled(kind)
            && let Some(index) = self.home_section_index_for(kind)
        {
            self.home_active_section = index;
        }
    }

    fn home_section_index_for(&self, kind: &str) -> Option<usize> {
        match kind {
            "local" => self.home_sections.iter().position(|section| section.key == "folders").or(Some(0)),
            "albums" => self.home_sections.iter().position(|section| section.key == "albums"),
            "radio" => self.home_sections.iter().position(|section| section.key.starts_with("online-radio:")),
            "explore" => self.home_sections.iter().position(|section| section.key.starts_with("online-explore")),
            "navidrome" => {
                let preferred = self.settings.navidrome.home_section.as_str();
                (!preferred.is_empty())
                    .then(|| self.home_sections.iter().position(|section| section.key == preferred))
                    .flatten()
                    .or_else(|| self.home_sections.iter().position(|section| section.key.contains("navidrome")))
            }
            _ => None,
        }
    }

    /// Select one of the home tabs by category keyword (home-local / home-albums
    /// / home-radio / home-explore / home-navidrome): return to the home root
    /// and focus that section.
    pub fn home_select_tab(&mut self, kind: &str) -> bool {
        if !self.home_tab_enabled(kind) && !matches!(kind, "local" | "albums") {
            return false;
        }
        if !matches!(self.nav, NavSurface::Collection) {
            self.open_collection();
        }
        while self.library_nav.in_collection() {
            if crate::library_nav::pop_layer(&mut self.library_nav) {
                self.nav_serial += 1;
                self.morph_stand_in = None;
                self.library_apply_layer();
            } else {
                break;
            }
        }
        let position = self.home_section_index_for(kind);
        match position {
            Some(index) => {
                self.home_active_section = index;
                if let Some(tab) = Self::home_visibility_kind(kind) {
                    self.settings.general.home_tab = tab;
                    self.settings.save_general();
                }
                if kind == "navidrome"
                    && let Some(section) = self.home_sections.get(index)
                {
                    self.settings.navidrome.home_section = section.key.clone();
                    self.settings.save_navidrome();
                }
                true
            }
            None => matches!(kind, "local" | "albums"),
        }
    }

    /// Reload the open online artist collection: reset both its rows resource
    /// and artist surface, then let the pump re-read them.
    pub fn reload_online_artist_collection(&mut self, key: &str) {
        let Some(collection) = self.online_library.collection_for_key(key).cloned() else { return };
        let revision = self.online_library.revision();
        self.online_library
            .resources
            .insert(key.to_owned(), crate::online_library::OnlineCollectionResource::new(collection, revision));
        if let Some(surface) = self.online_library.artist_surfaces.get_mut(key) {
            surface.detail = None;
            surface.albums.clear();
            surface.loaded = false;
            surface.in_flight = false;
            surface.album_page_in_flight = false;
            surface.albums_exhausted = false;
            surface.revision = revision;
        }
        self.ensure_online_collection_resource(key);
        self.ensure_online_artist_surface(key);
        self.library_apply_layer();
    }

    /// Retry the artist album page: clear the exhausted/in-flight flags and
    /// request the next page from the host.
    pub fn retry_online_artist_albums(&mut self, key: &str) -> bool {
        let Some(collection) = self.online_library.collection_for_key(key).cloned() else { return false };
        let Some(surface) = self.online_library.artist_surfaces.get_mut(key) else { return false };
        if surface.in_flight || surface.album_page_in_flight || !surface.loaded {
            return false;
        }
        surface.albums_exhausted = false;
        surface.album_page_in_flight = true;
        let offset = surface.albums.len() as u32;
        let revision = surface.revision;
        let Some(host) = self.online.as_mut() else {
            if let Some(surface) = self.online_library.artist_surfaces.get_mut(key) {
                surface.album_page_in_flight = false;
            }
            return false;
        };
        host.start_artist_album_page(key, &collection.provider, &collection.id, offset, revision);
        true
    }
}
