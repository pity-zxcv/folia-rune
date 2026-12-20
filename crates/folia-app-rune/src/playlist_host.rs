//! Local playlist host — the Rune port's Folia/local playlist surface.
//!
//! Upstream's aggregate playlists (`folia-playlists` host + `folia-playlist-order`
//! dialog) persist cross-source entries; the Rune port keeps its local playlists
//! in `folia-library`'s SQLite store (`playlists` / `playlist_entries`). This
//! host is the UI over that store: list/create/rename/delete/reorder playlists,
//! inspect a playlist's tracks, reorder/remove entries, play the playlist, and
//! the shared add-to-playlist picker's local path. Playlist card order is kept
//! in `playlist_order.toml` because the library table has no ordering column.

use folia_core::Track;
use folia_library::{Library, Playlist};
use rune::{Color, El, TextStyle, Tx, col, el, row, text};
use serde::{Deserialize, Serialize};

use crate::state::AppState;

/// Persisted order of the local playlists (upstream `reorderPlaylists`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaylistOrder {
    pub ids: Vec<i64>,
}

impl folia_store::Domain for PlaylistOrder {
    const FILE: &'static str = "playlist_order.toml";
    const SCHEMA_VERSION: u32 = 1;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistHostRow {
    pub id: i64,
    pub name: String,
    pub count: usize,
    pub favorite: bool,
}

pub struct PlaylistHostState {
    pub rows: Vec<PlaylistHostRow>,
    pub selected: Option<i64>,
    pub tracks: Vec<Track>,
    pub creating: bool,
    pub create_edit: rune::TextEdit,
    pub renaming: Option<i64>,
    pub rename_edit: rune::TextEdit,
    pub deleting: Option<i64>,
    pub error: Option<String>,
}

impl Default for PlaylistHostState {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            selected: None,
            tracks: Vec::new(),
            creating: false,
            create_edit: rune::TextEdit::default(),
            renaming: None,
            rename_edit: rune::TextEdit::default(),
            deleting: None,
            error: None,
        }
    }
}

impl PlaylistHostState {
    pub fn selected_name(&self) -> Option<&str> {
        let id = self.selected?;
        self.rows.iter().find(|row| row.id == id).map(|row| row.name.as_str())
    }
}

fn error_text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn ordered_playlists(library: &Library, order: &[i64]) -> Vec<Playlist> {
    let mut playlists = library.playlists().unwrap_or_default();
    let index_of = |id: i64| order.iter().position(|entry| *entry == id).unwrap_or(usize::MAX);
    let original: std::collections::HashMap<i64, usize> =
        playlists.iter().enumerate().map(|(index, playlist)| (playlist.id, index)).collect();
    playlists.sort_by_key(|playlist| {
        let position = if playlist.favorite { 0 } else { index_of(playlist.id).saturating_add(1) };
        let original_index = original.get(&playlist.id).copied().unwrap_or(usize::MAX);
        (position, original_index)
    });
    playlists
}

impl AppState {
    /// The ordered local playlists, reading the stored order beside the DB.
    pub fn local_playlists(&self) -> Vec<Playlist> {
        let Some(db) = self.library_db.as_ref() else { return Vec::new() };
        let Ok(library) = Library::open(db) else { return Vec::new() };
        ordered_playlists(&library, &self.playlist_order)
    }

    pub fn local_playlist_rows(&self) -> Vec<PlaylistHostRow> {
        self.local_playlists()
            .into_iter()
            .map(|playlist| PlaylistHostRow {
                id: playlist.id,
                name: playlist.name,
                count: playlist.entries.len(),
                favorite: playlist.favorite,
            })
            .collect()
    }

    fn local_playlist_tracks(&self, id: i64) -> Vec<Track> {
        let Some(db) = self.library_db.as_ref() else { return Vec::new() };
        let Ok(library) = Library::open(db) else { return Vec::new() };
        library.playlist_tracks(id).unwrap_or_default()
    }

    fn save_playlist_order(&mut self, mut ids: Vec<i64>) {
        let mut ordered: Vec<i64> = self.local_playlist_rows().iter().filter(|row| !row.favorite).map(|row| row.id).collect();
        ids.retain(|id| ordered.contains(id));
        for id in ordered.drain(..) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        self.playlist_order = ids.clone();
        if self.settings.ephemeral_session() {
            return;
        }
        let order = PlaylistOrder { ids };
        if let Err(error) = self.settings.store.save(&order) {
            tracing::warn!(error = &error as &dyn std::error::Error, "playlist order save failed");
        }
    }

    pub fn open_playlist_host(&mut self) {
        self.playlist_host = Some(PlaylistHostState::default());
        self.playlist_host_refresh();
    }

    pub fn close_playlist_host(&mut self) {
        self.playlist_host = None;
    }

    pub fn playlist_host_refresh(&mut self) {
        let rows = self.local_playlist_rows();
        let selected = self.playlist_host.as_ref().and_then(|host| host.selected);
        let tracks = selected.map(|id| self.local_playlist_tracks(id)).unwrap_or_default();
        let selected_valid = selected.is_some_and(|id| rows.iter().any(|row| row.id == id));
        if let Some(host) = self.playlist_host.as_mut() {
            host.rows = rows;
            if selected_valid {
                host.tracks = tracks;
            } else {
                host.selected = None;
                host.tracks.clear();
            }
        }
    }

    fn after_playlist_change(&mut self) {
        self.playlist_host_refresh();
        self.library_rebuild_groups();
    }

    /// Every playlist as a local group card: playlists join the home wall's
    /// "Folders & Playlists" section after the folder groups, in stored order.
    pub fn local_playlist_groups(&self) -> Vec<folia_core::local_groups::LocalGroup> {
        let Some(db) = self.library_db.as_ref() else { return Vec::new() };
        let Ok(library) = Library::open(db) else { return Vec::new() };
        let kind_label = {
            let value = self.i18n.t("libraryBravais.kind.playlist");
            if value == "libraryBravais.kind.playlist" { "Playlist".to_string() } else { value.to_string() }
        };
        ordered_playlists(&library, &self.playlist_order)
            .into_iter()
            .map(|playlist| {
                let tracks = library.playlist_tracks(playlist.id).unwrap_or_default();
                let song_ids: Vec<String> = tracks.iter().map(|track| track.id.to_string()).collect();
                let cover_song_id = tracks
                    .iter()
                    .find(|track| self.library_rows.iter().any(|row| row.id == track.id && row.cover.is_some()))
                    .map(|track| track.id.to_string());
                folia_core::local_groups::LocalGroup {
                    kind: folia_core::local_groups::LocalGroupKind::Folder,
                    name: playlist.name,
                    song_ids,
                    cover_song_id,
                    id: format!("playlist-{}", playlist.id),
                    is_virtual: false,
                    track_count: tracks.len(),
                    description: kind_label.clone(),
                }
            })
            .collect()
    }

    pub fn playlist_host_begin_create(&mut self) {
        if let Some(host) = self.playlist_host.as_mut() {
            host.creating = true;
            host.create_edit = rune::TextEdit::default();
            host.error = None;
        }
    }

    pub fn playlist_host_cancel_create(&mut self) {
        if let Some(host) = self.playlist_host.as_mut() {
            host.creating = false;
            host.error = None;
        }
    }

    /// Creates a playlist from the inline name input; empty names never submit.
    pub fn playlist_host_submit_create(&mut self) {
        let Some(host) = self.playlist_host.as_ref() else { return };
        let name = host.create_edit.text.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let result = match self.library_db.as_ref().map(|db| Library::open(db)) {
            Some(Ok(library)) => library.create_playlist(&name).map(|_| ()).map_err(error_text),
            Some(Err(error)) => Err(error_text(error)),
            None => Err("no library database is loaded".to_owned()),
        };
        match result {
            Ok(()) => {
                if let Some(host) = self.playlist_host.as_mut() {
                    host.creating = false;
                    host.create_edit = rune::TextEdit::default();
                    host.error = None;
                }
                self.after_playlist_change();
            }
            Err(error) => {
                if let Some(host) = self.playlist_host.as_mut() {
                    host.error = Some(error);
                }
            }
        }
    }

    pub fn playlist_host_select(&mut self, id: i64) {
        if let Some(host) = self.playlist_host.as_mut() {
            host.selected = Some(id);
            host.error = None;
        }
        self.playlist_host_refresh();
    }

    pub fn playlist_host_back(&mut self) {
        if let Some(host) = self.playlist_host.as_mut() {
            host.selected = None;
            host.tracks.clear();
            host.error = None;
        }
    }

    pub fn playlist_host_begin_rename(&mut self, id: i64) {
        let Some(host) = self.playlist_host.as_mut() else { return };
        let Some(row) = host.rows.iter().find(|row| row.id == id) else { return };
        if row.favorite {
            host.error = Some("The liked-songs list keeps its name".to_owned());
            return;
        }
        host.renaming = Some(id);
        host.rename_edit = rune::TextEdit::new(row.name.clone());
        host.deleting = None;
        host.error = None;
    }

    pub fn playlist_host_cancel_rename(&mut self) {
        if let Some(host) = self.playlist_host.as_mut() {
            host.renaming = None;
            host.error = None;
        }
    }

    pub fn playlist_host_submit_rename(&mut self, id: i64) {
        let Some(host) = self.playlist_host.as_ref() else { return };
        let name = host.rename_edit.text.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let result = match self.library_db.as_ref().map(|db| Library::open(db)) {
            Some(Ok(library)) => library.rename_playlist(id, &name).map(|_| ()).map_err(error_text),
            Some(Err(error)) => Err(error_text(error)),
            None => Err("no library database is loaded".to_owned()),
        };
        match result {
            Ok(()) => {
                if let Some(host) = self.playlist_host.as_mut() {
                    host.renaming = None;
                    host.error = None;
                }
                self.after_playlist_change();
            }
            Err(error) => {
                if let Some(host) = self.playlist_host.as_mut() {
                    host.error = Some(error);
                }
            }
        }
    }

    pub fn playlist_host_request_delete(&mut self, id: i64) {
        let Some(host) = self.playlist_host.as_mut() else { return };
        let Some(row) = host.rows.iter().find(|row| row.id == id) else { return };
        if row.favorite {
            host.error = Some("The liked-songs list cannot be deleted".to_owned());
            return;
        }
        host.deleting = Some(id);
        host.renaming = None;
        host.error = None;
    }

    pub fn playlist_host_cancel_delete(&mut self) {
        if let Some(host) = self.playlist_host.as_mut() {
            host.deleting = None;
            host.error = None;
        }
    }

    pub fn playlist_host_confirm_delete(&mut self) {
        let Some(id) = self.playlist_host.as_ref().and_then(|host| host.deleting) else { return };
        let result = match self.library_db.as_ref().map(|db| Library::open(db)) {
            Some(Ok(library)) => library.delete_playlist(id).map_err(error_text),
            Some(Err(error)) => Err(error_text(error)),
            None => Err("no library database is loaded".to_owned()),
        };
        match result {
            Ok(()) => {
                if let Some(host) = self.playlist_host.as_mut() {
                    host.deleting = None;
                    if host.selected == Some(id) {
                        host.selected = None;
                        host.tracks.clear();
                    }
                    host.error = None;
                }
                self.after_playlist_change();
            }
            Err(error) => {
                if let Some(host) = self.playlist_host.as_mut() {
                    host.error = Some(error);
                }
            }
        }
    }

    /// Moves a playlist one step among the non-favorite playlists and persists
    /// the new order (upstream `reorderPlaylists`).
    pub fn playlist_host_move_playlist(&mut self, id: i64, up: bool) {
        let Some(host) = self.playlist_host.as_mut() else { return };
        let Some(index) = host.rows.iter().position(|row| row.id == id) else { return };
        if host.rows[index].favorite {
            return;
        }
        let target = if up { index.checked_sub(1) } else { Some(index + 1) };
        let Some(target) = target.filter(|target| *target < host.rows.len()) else { return };
        if host.rows[target].favorite {
            return;
        }
        host.rows.swap(index, target);
        let ids: Vec<i64> = host.rows.iter().filter(|row| !row.favorite).map(|row| row.id).collect();
        host.error = None;
        self.save_playlist_order(ids);
        self.after_playlist_change();
    }

    pub fn playlist_host_move_track(&mut self, index: usize, up: bool) {
        let Some(host) = self.playlist_host.as_ref() else { return };
        let Some(playlist) = host.selected else { return };
        let length = host.tracks.len();
        let target = if up { index.checked_sub(1) } else { Some(index + 1) };
        let Some(target) = target.filter(|target| *target < length) else { return };
        let result = match self.library_db.as_ref().map(|db| Library::open(db)) {
            Some(Ok(library)) => library.move_playlist_song(playlist, index, target).map(|_| ()).map_err(error_text),
            Some(Err(error)) => Err(error_text(error)),
            None => Err("no library database is loaded".to_owned()),
        };
        match result {
            Ok(()) => self.after_playlist_change(),
            Err(error) => {
                if let Some(host) = self.playlist_host.as_mut() {
                    host.error = Some(error);
                }
            }
        }
    }

    pub fn playlist_host_remove_track(&mut self, index: usize) {
        let Some(host) = self.playlist_host.as_ref() else { return };
        let Some(playlist) = host.selected else { return };
        let Some(track) = host.tracks.get(index) else { return };
        let track_id = track.id;
        let result = match self.library_db.as_ref().map(|db| Library::open(db)) {
            Some(Ok(library)) => library.remove_from_playlist(playlist, &[track_id]).map(|_| ()).map_err(error_text),
            Some(Err(error)) => Err(error_text(error)),
            None => Err("no library database is loaded".to_owned()),
        };
        match result {
            Ok(()) => self.after_playlist_change(),
            Err(error) => {
                if let Some(host) = self.playlist_host.as_mut() {
                    host.error = Some(error);
                }
            }
        }
    }

    /// Plays the selected playlist's tracks from `index` with the playlist as
    /// the queue, following the playback entry-view preference.
    pub fn playlist_host_play(&mut self, index: usize) {
        let Some(host) = self.playlist_host.as_ref() else { return };
        let tracks = host.tracks.clone();
        if tracks.is_empty() {
            return;
        }
        let index = index.min(tracks.len() - 1);
        self.fm_provider = None;
        self.queue_tracks = tracks.clone();
        self.queue = tracks.iter().map(|track| track.id).collect();
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.queue_index = Some(index);
        self.playback_failures = 0;
        self.playback_failure_forward = true;
        self.play_queue_current();
        if self.nav == crate::state::NavSurface::Collection {
            match self.settings.playback.entry_view {
                folia_store::PlaybackEntryView::Player => self.nav = crate::state::NavSurface::Player,
                folia_store::PlaybackEntryView::Lattice => self.open_lattice(),
                folia_store::PlaybackEntryView::Stay => {}
            }
        }
    }

    /// Adds a local track to a local playlist (the picker's local path).
    pub fn local_playlist_add(&mut self, playlist: i64, track_id: i64) -> bool {
        let result = match self.library_db.as_ref().map(|db| Library::open(db)) {
            Some(Ok(library)) => library.add_to_playlist(playlist, &[track_id]).map(|_| ()).map_err(error_text),
            Some(Err(error)) => Err(error_text(error)),
            None => Err("no library database is loaded".to_owned()),
        };
        match result {
            Ok(()) => {
                self.library_rebuild_groups();
                true
            }
            Err(error) => {
                tracing::warn!(%error, playlist, track = track_id, "local playlist add failed");
                false
            }
        }
    }

    /// Creates a local playlist and puts the track in it (picker's "New playlist…").
    pub fn local_playlist_create_with_track(&mut self, name: &str, track_id: i64) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        let result = match self.library_db.as_ref().map(|db| Library::open(db)) {
            Some(Ok(mut library)) => library.save_queue(name, &[track_id]).map_err(error_text),
            Some(Err(error)) => Err(error_text(error)),
            None => Err("no library database is loaded".to_owned()),
        };
        match result {
            Ok(()) => {
                self.library_rebuild_groups();
                true
            }
            Err(error) => {
                tracing::warn!(%error, name, track = track_id, "local playlist create failed");
                false
            }
        }
    }
}

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

fn label(content: &str, size: f32, weight: f32, color: Color) -> El {
    text(content).font(TextStyle::new(size, weight)).color(color)
}

fn chip(key: String, glyph: &str, color: Color, action: impl Fn(&mut AppState, &mut Tx) + Send + Sync + 'static) -> El {
    el()
        .key(key)
        .padding(5.0)
        .radius(7.0)
        .fill(srgba(0xffffff, 0.06))
        .center()
        .child(label(glyph, 11.5, 500.0, color))
        .on_press(action)
}

const WIDTH: f32 = 560.0;
const ROW_H: f32 = 36.0;

pub fn playlist_host_overlay(s: &AppState, viewport: (f64, f64)) -> Option<El> {
    let host = s.playlist_host.as_ref()?;
    let (vw, vh) = (viewport.0 as f32, viewport.1 as f32);
    let ink = srgba(0xf4f4f5, 1.0);
    let faint = srgba(0xa1a1aa, 1.0);
    let accent = srgba(0x93c5fd, 1.0);
    let danger = srgba(0xfca5a5, 1.0);

    let mut body = col().key("playlist_host_body").gap(3.0);
    if let Some(selected) = host.selected {
        let name = host.selected_name().unwrap_or("Playlist").to_owned();
        let mut header = row().key("playlist_host_detail_head").gap(8.0).items_center();
        header = header
            .child(chip("playlist_host_back".to_owned(), "‹", ink, |s, _| s.playlist_host_back()))
            .child(label(&name, 14.0, 600.0, ink))
            .child(el().key("playlist_host_detail_sp").grow(1.0))
            .child(chip("playlist_host_play_all".to_owned(), "▶ Play all", accent, |s, _| s.playlist_host_play(0)));
        body = body.child(header);
        if host.tracks.is_empty() {
            body = body.child(label("This playlist has no tracks.", 12.0, 400.0, faint));
        }
        let length = host.tracks.len();
        for (index, track) in host.tracks.iter().enumerate() {
            let title = track.display_name();
            let count = length;
            let mut line = row().key(format!("playlist_host_track_{index}")).h(ROW_H).w_full().gap(6.0).items_center();
            line = line
                .child(
                    el()
                        .key(format!("playlist_host_track_open_{index}"))
                        .grow(1.0)
                        .padding(6.0)
                        .radius(7.0)
                        .fill(srgba(0xffffff, 0.04))
                        .child(label(&title, 12.5, 400.0, ink))
                        .on_press(move |s: &mut AppState, _: &mut Tx| s.playlist_host_play(index)),
                )
                .child(chip(format!("playlist_host_track_up_{index}"), "↑", if index > 0 { ink } else { faint }, move |s, _| s.playlist_host_move_track(index, true)))
                .child(chip(format!("playlist_host_track_down_{index}"), "↓", if index + 1 < count { ink } else { faint }, move |s, _| s.playlist_host_move_track(index, false)))
                .child(chip(format!("playlist_host_track_remove_{index}"), "×", danger, move |s, _| s.playlist_host_remove_track(index)));
            body = body.child(line);
        }
    } else {
        let mut list = col().key("playlist_host_list").gap(3.0);
        for (index, playlist) in host.rows.iter().enumerate() {
            let id = playlist.id;
            let name = playlist.name.clone();
            let detail = format!("{} {}", playlist.count, if playlist.count == 1 { "song" } else { "songs" });
            let favorite = playlist.favorite;
            let is_renaming = host.renaming == Some(id);
            if is_renaming {
                let input = rune::text_input(&host.rename_edit, TextStyle::new(13.0, 400.0))
                    .key("playlist_host_rename_input")
                    .single_line()
                    .autofocus()
                    .h(26.0)
                    .padding(4.0)
                    .color(ink)
                    .on_edit(|s: &mut AppState| &mut s.playlist_host.as_mut().expect("playlist host open").rename_edit)
                    .on_input_key(move |s: &mut AppState, key: &rune::KeyEvent, _tx: &mut Tx| {
                        if key.key == rune::Key::Enter {
                            s.playlist_host_submit_rename(id);
                            return true;
                        }
                        if key.key == rune::Key::Escape {
                            s.playlist_host_cancel_rename();
                            return true;
                        }
                        false
                    });
                list = list.child(el().key(format!("playlist_host_rename_row_{id}")).h(ROW_H).w_full().gap(6.0).padding(4.0).child(input));
                continue;
            }
            let mut line = row().key(format!("playlist_host_row_{id}")).h(ROW_H).w_full().gap(6.0).items_center();
            line = line
                .child(
                    el()
                        .key(format!("playlist_host_open_{id}"))
                        .grow(1.0)
                        .padding(6.0)
                        .radius(7.0)
                        .fill(srgba(0xffffff, 0.04))
                        .child(row().gap(8.0).items_center().child(label(&name, 13.0, 500.0, ink)).child(label(&detail, 11.0, 400.0, faint)))
                        .on_press(move |s: &mut AppState, _: &mut Tx| s.playlist_host_select(id)),
                )
                .child(chip(format!("playlist_host_up_{id}"), "↑", if index > 0 && !host.rows.get(index - 1).is_some_and(|row| row.favorite) && !favorite { ink } else { faint }, move |s, _| s.playlist_host_move_playlist(id, true)))
                .child(chip(format!("playlist_host_down_{id}"), "↓", if index + 1 < host.rows.len() && !favorite { ink } else { faint }, move |s, _| s.playlist_host_move_playlist(id, false)))
                .child(chip(format!("playlist_host_rename_{id}"), "✎", if favorite { faint } else { ink }, move |s, _| s.playlist_host_begin_rename(id)))
                .child(chip(format!("playlist_host_delete_{id}"), "🗑", if favorite { faint } else { danger }, move |s, _| s.playlist_host_request_delete(id)));
            list = list.child(line);
        }
        if host.rows.is_empty() {
            list = list.child(label("No local playlists yet.", 12.0, 400.0, faint));
        }
        body = body.child(list);
        if host.creating {
            let input = rune::text_input(&host.create_edit, TextStyle::new(13.0, 400.0))
                .key("playlist_host_create_input")
                .single_line()
                .autofocus()
                .h(26.0)
                .padding(4.0)
                .color(ink)
                .on_edit(|s: &mut AppState| &mut s.playlist_host.as_mut().expect("playlist host open").create_edit)
                .on_input_key(|s: &mut AppState, key: &rune::KeyEvent, _tx: &mut Tx| {
                    if key.key == rune::Key::Enter {
                        s.playlist_host_submit_create();
                        return true;
                    }
                    if key.key == rune::Key::Escape {
                        s.playlist_host_cancel_create();
                        return true;
                    }
                    false
                });
            body = body.child(el().key("playlist_host_create_row").h(ROW_H).w_full().padding(4.0).child(input));
        } else {
            body = body.child(
                el()
                    .key("playlist_host_create_row")
                    .h(ROW_H)
                    .w_full()
                    .radius(8.0)
                    .fill(srgba(0xffffff, 0.04))
                    .padding(8.0)
                    .child(label("New playlist…", 13.0, 500.0, accent))
                    .on_press(|s: &mut AppState, _: &mut Tx| s.playlist_host_begin_create()),
            );
        }
    }
    if let Some(id) = host.deleting {
        let name = host.rows.iter().find(|row| row.id == id).map(|row| row.name.clone()).unwrap_or_default();
        body = body.child(
            row()
                .key("playlist_host_delete_confirm_row")
                .gap(8.0)
                .items_center()
                .child(label(&format!("Delete “{name}”?"), 12.0, 500.0, ink))
                .child(el().key("playlist_host_delete_confirm").padding(5.0).radius(7.0).fill(danger).child(label("Delete", 11.5, 600.0, srgba(0x18181b, 1.0))).on_press(|s: &mut AppState, _: &mut Tx| s.playlist_host_confirm_delete()))
                .child(chip("playlist_host_delete_cancel".to_owned(), "Cancel", ink, |s, _| s.playlist_host_cancel_delete())),
        );
    }
    if let Some(error) = &host.error {
        body = body.child(label(error, 11.0, 400.0, danger));
    }

    let card = col()
        .key("playlist_host_card")
        .w(WIDTH)
        .gap(8.0)
        .padding(12.0)
        .radius(14.0)
        .fill(srgba(0x18181b, 0.96))
        .child(
            row().gap(8.0).items_center()
                .child(label("Playlists", 14.0, 600.0, ink))
                .child(el().key("playlist_host_head_sp").grow(1.0))
                .child(chip("playlist_host_close".to_owned(), "×", ink, |s, _| s.close_playlist_host())),
        )
        .child(body);

    Some(
        el()
            .key("playlist_host_stack")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .child(
                el()
                    .key("playlist_host_outside")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .fill(srgba(0x000000, 0.4))
                    .backdrop_blur(24.0)
                    .on_press(|s: &mut AppState, _: &mut Tx| s.close_playlist_host()),
            )
            .child(el().key("playlist_host_anchor").absolute(((vw - WIDTH) / 2.0).max(0.0), (vh * 0.12).max(0.0)).child(card)),
    )
}
