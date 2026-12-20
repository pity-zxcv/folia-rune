//! Collection-surface actions: playlist export (JSON/M3U8), refresh from origin,
//! local entity rename/merge editor, folder song-info organizer, local song
//! metadata editor/restore, collection cover picking, and the online artist
//! all-songs view.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use folia_core::Track;
use folia_library::{EntityKind, Library, Playlist, PlaylistOrigin};
use folia_store::StatusMessage;
use rune::{Color, El, TextStyle, col, el, row, text};

use crate::state::{AppState, NavSurface};

fn unix_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as i64)
}

fn wake() {
    if let Some(waker) = crate::SCAN_WAKER.get() {
        waker();
    }
}

fn toast(state: &mut AppState, kind: &str, message: &str) {
    state.status_messages.set_message(Some(StatusMessage::new(kind, message)));
}

// --- playlist export --------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaylistExportFormat {
    Json,
    M3u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistExportDialogState {
    pub playlist_id: i64,
    pub name: String,
    pub format: PlaylistExportFormat,
    pub json_count: usize,
    pub json_skipped: usize,
    pub m3u_count: usize,
    pub m3u_skipped: usize,
}

fn playlist_local_tracks(playlist: &Playlist, tracks: &[Track]) -> (Vec<Track>, usize) {
    let mut out = Vec::new();
    let mut skipped = 0usize;
    for entry in &playlist.entries {
        let Some(track_id) = entry.track_id else {
            skipped += 1;
            continue;
        };
        match tracks.iter().find(|track| track.id == track_id) {
            Some(track) if !track.path.as_os_str().is_empty() => out.push(track.clone()),
            _ => skipped += 1,
        }
    }
    (out, skipped)
}

/// Serialize one playlist into the portable Folia JSON file shape.
pub fn serialize_playlist_json(playlist: &Playlist, tracks: &[Track], now_ms: i64) -> (String, usize, usize) {
    let mut entries = Vec::new();
    let mut skipped = 0usize;
    for entry in &playlist.entries {
        let mut value = serde_json::Map::new();
        value.insert("addedAt".into(), serde_json::Value::from(entry.added_at));
        if entry.from_origin {
            value.insert("fromOrigin".into(), serde_json::Value::Bool(true));
        }
        if let Some(track_id) = entry.track_id {
            match tracks.iter().find(|track| track.id == track_id && !track.path.as_os_str().is_empty()) {
                Some(track) => {
                    value.insert("source".into(), "local".into());
                    value.insert("title".into(), track.title.clone().into());
                    if let Some(artist) = &track.artist {
                        value.insert("artist".into(), artist.clone().into());
                    }
                    if let Some(album) = &track.album {
                        value.insert("album".into(), album.clone().into());
                    }
                    let path = track.path.to_string_lossy().replace('\\', "/");
                    let file_name = track.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    value.insert("local".into(), serde_json::json!({"path": path, "fileName": file_name}));
                }
                None => {
                    skipped += 1;
                    continue;
                }
            }
        } else if let Some(online) = entry.track.online.as_ref().filter(|online| !online.provider.is_empty() && !online.id.is_empty()) {
            let source = entry.track.online_info.as_ref();
            value.insert("source".into(), "online".into());
            value.insert("title".into(), entry.track.title.clone().into());
            let mut song = serde_json::Map::new();
            song.insert("provider".into(), online.provider.clone().into());
            song.insert("id".into(), online.id.clone().into());
            song.insert("title".into(), entry.track.title.clone().into());
            if let Some(artist) = &entry.track.artist {
                song.insert("artist".into(), artist.clone().into());
            }
            if let Some(album) = &entry.track.album {
                song.insert("album".into(), album.clone().into());
            }
            if let Some(album_id) = source.map(|info| info.album_id.clone()).filter(|id| !id.is_empty()) {
                song.insert("albumId".into(), album_id.into());
            }
            value.insert("song".into(), serde_json::Value::Object(song));
        } else {
            skipped += 1;
            continue;
        }
        entries.push(serde_json::Value::Object(value));
    }
    let exported = entries.len();
    let mut playlist_obj = serde_json::Map::new();
    playlist_obj.insert("name".into(), playlist.name.clone().into());
    if playlist.favorite {
        playlist_obj.insert("favorite".into(), serde_json::Value::Bool(true));
    }
    playlist_obj.insert("createdAt".into(), (playlist.created_at.max(0)).into());
    if let Some(origin) = playlist.origin.as_ref() {
        let mut origin_obj = serde_json::Map::new();
        origin_obj.insert("sourceId".into(), origin.source_id.clone().into());
        origin_obj.insert("collectionId".into(), origin.collection_id.clone().into());
        origin_obj.insert("name".into(), origin.name.clone().into());
        origin_obj.insert("savedAt".into(), origin.saved_at.max(0).into());
        if let Some(play_via) = origin.play_via.as_ref().filter(|value| !value.is_empty()) {
            origin_obj.insert("playVia".into(), play_via.clone().into());
        }
        if let Some(collection_type) = origin.collection_type.as_deref().filter(|kind| *kind == "album") {
            origin_obj.insert("collectionType".into(), collection_type.to_owned().into());
        }
        playlist_obj.insert("origin".into(), serde_json::Value::Object(origin_obj));
    }
    playlist_obj.insert("entries".into(), serde_json::Value::Array(entries));
    let file = serde_json::json!({
        "format": "folia-playlist",
        "version": 1,
        "exportedAt": now_ms,
        "playlist": serde_json::Value::Object(playlist_obj),
    });
    let content = format!("{}\n", serde_json::to_string_pretty(&file).unwrap_or_else(|_| "{}".to_owned()));
    (content, exported, skipped)
}

/// Serialize one playlist as an M3U8 (local files only; skipped counts online entries).
pub fn serialize_playlist_m3u(playlist: &Playlist, tracks: &[Track]) -> (String, usize, usize) {
    let (local, skipped) = playlist_local_tracks(playlist, tracks);
    let refs: Vec<&Track> = local.iter().collect();
    let export = folia_library::playlist_m3u8(&playlist.name, &refs);
    (export.content, export.exported, skipped.saturating_add(export.skipped))
}

fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| if matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { ch })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() { "playlist".to_owned() } else { trimmed.to_owned() }
}

impl AppState {
    /// Open the export dialog for the currently open local playlist.
    pub fn open_playlist_export_dialog(&mut self) -> bool {
        let Some(group_id) = crate::library_nav::current_group_id(&self.library_nav).map(str::to_owned) else { return false };
        let Some(id_text) = group_id.strip_prefix("playlist-") else { return false };
        let Ok(playlist_id) = id_text.parse::<i64>() else { return false };
        let Some(db) = self.library_db.as_ref() else { return false };
        let Ok(library) = Library::open(db) else { return false };
        let Ok(playlists) = library.playlists() else { return false };
        let Some(playlist) = playlists.into_iter().find(|playlist| playlist.id == playlist_id) else { return false };
        let tracks = library.tracks().unwrap_or_default();
        let (_, json_count, json_skipped) = serialize_playlist_json(&playlist, &tracks, unix_ms());
        let (_, m3u_count, m3u_skipped) = serialize_playlist_m3u(&playlist, &tracks);
        let name = if playlist.favorite {
            let label = self.i18n.t("localMusic.favoritePlaylist").to_string();
            if label == "localMusic.favoritePlaylist" { playlist.name.clone() } else { label }
        } else {
            playlist.name.clone()
        };
        self.playlist_export_dialog = Some(PlaylistExportDialogState {
            playlist_id,
            name,
            format: if m3u_count == 0 { PlaylistExportFormat::Json } else { PlaylistExportFormat::Json },
            json_count,
            json_skipped,
            m3u_count,
            m3u_skipped,
        });
        true
    }

    pub fn cancel_playlist_export_dialog(&mut self) {
        self.playlist_export_dialog = None;
    }

    pub fn set_playlist_export_format(&mut self, format: PlaylistExportFormat) {
        if let Some(dialog) = self.playlist_export_dialog.as_mut() {
            dialog.format = format;
        }
    }

    /// Write the chosen playlist format to an explicit path (dialog-independent, used by tests).
    pub fn export_playlist_to_path(&self, playlist_id: i64, format: PlaylistExportFormat, path: &Path) -> Result<(usize, usize), String> {
        let db = self.library_db.as_ref().ok_or_else(|| "library unavailable".to_owned())?;
        let library = Library::open(db).map_err(|error| error.to_string())?;
        let playlists = library.playlists().map_err(|error| error.to_string())?;
        let playlist = playlists.into_iter().find(|playlist| playlist.id == playlist_id).ok_or_else(|| "playlist missing".to_owned())?;
        let tracks = library.tracks().map_err(|error| error.to_string())?;
        let (content, exported, skipped) = match format {
            PlaylistExportFormat::Json => serialize_playlist_json(&playlist, &tracks, unix_ms()),
            PlaylistExportFormat::M3u8 => serialize_playlist_m3u(&playlist, &tracks),
        };
        std::fs::write(path, content).map_err(|error| error.to_string())?;
        Ok((exported, skipped))
    }

    pub fn confirm_playlist_export_dialog(&mut self) {
        let Some(dialog) = self.playlist_export_dialog.clone() else { return };
        let (extension, filter_name) = match dialog.format {
            PlaylistExportFormat::Json => (".folia-playlist.json", "Folia playlist JSON"),
            PlaylistExportFormat::M3u8 => (".m3u8", "M3U8 playlist"),
        };
        let file_name = format!("{}{extension}", sanitize_file_name(&dialog.name));
        let Some(path) = rfd::FileDialog::new().set_file_name(file_name).add_filter(filter_name, &[extension.trim_start_matches('.')]).save_file() else {
            return;
        };
        match self.export_playlist_to_path(dialog.playlist_id, dialog.format, &path) {
            Ok((exported, skipped)) => {
                self.playlist_export_dialog = None;
                let message = if skipped > 0 {
                    format!("Exported {exported} songs; {skipped} skipped")
                } else {
                    format!("Exported {exported} songs")
                };
                toast(self, "success", &message);
            }
            Err(error) => toast(self, "error", &format!("Export failed: {error}")),
        }
    }
}

// --- refresh from origin ----------------------------------------------------

struct OriginRefreshRun {
    rx: std::sync::mpsc::Receiver<Result<Vec<Track>, String>>,
    playlist_id: i64,
}

static ORIGIN_RUN: Mutex<Option<OriginRefreshRun>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginRefreshState {
    pub playlist_id: i64,
    pub name: String,
    pub active: bool,
    pub last_error: Option<String>,
}

fn current_local_playlist(state: &AppState) -> Option<(i64, Playlist)> {
    let group_id = crate::library_nav::current_group_id(&state.library_nav)?;
    let id: i64 = group_id.strip_prefix("playlist-")?.parse().ok()?;
    let db = state.library_db.as_ref()?;
    let library = Library::open(db).ok()?;
    library.playlists().ok()?.into_iter().find(|playlist| playlist.id == id).map(|playlist| (id, playlist))
}

impl AppState {
    pub fn current_local_playlist_origin(&self) -> Option<PlaylistOrigin> {
        current_local_playlist(self).and_then(|(_, playlist)| playlist.origin)
    }

    /// Re-read a saved playlist's original platform playlist and merge its new rows into
    /// the local Folia playlist (`grid-refresh-from-origin`).
    pub fn start_refresh_current_playlist_from_origin(&mut self) -> bool {
        if self.playlist_origin_refresh.as_ref().is_some_and(|state| state.active) {
            return false;
        }
        let Some((playlist_id, playlist)) = current_local_playlist(self) else { return false };
        let Some(origin) = playlist.origin.clone() else { return false };
        if origin.source_id.is_empty() || origin.collection_id.is_empty() {
            return false;
        }
        let Some(online) = self.online.as_ref() else { return false };
        let omni = online.omni().clone();
        let runtime = online.runtime_handle();
        let kind = if origin.collection_type.as_deref() == Some("album") {
            folia_omni::CollectionKind::Album
        } else {
            folia_omni::CollectionKind::Playlist
        };
        let collection = folia_omni::Collection {
            provider: origin.source_id.clone(),
            id: origin.collection_id.clone(),
            kind,
            name: origin.name.clone(),
            cover_url: None,
            track_count: None,
            album_count: None,
            creator: None,
            description: None,
            published: None,
            play_count: None,
            owned: false,
            rank_range: None,
            updated_at: None,
            tracks_updated_at: None,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        runtime.spawn(async move {
            let mut all: Vec<Track> = Vec::new();
            let mut offset = 0u32;
            let mut failure = None;
            for _ in 0..200 {
                match omni.collection_tracks(&collection, 500, offset).await {
                    Ok(page) => {
                        let count = page.items.len();
                        all.extend(page.items);
                        let next = page.next_offset.max(offset.saturating_add(count as u32));
                        if !page.has_more || count == 0 || next <= offset {
                            break;
                        }
                        offset = next;
                    }
                    Err(error) => {
                        failure = Some(error.to_string());
                        break;
                    }
                }
            }
            let _ = tx.send(match failure {
                Some(error) => Err(error),
                None => Ok(all),
            });
            wake();
        });
        *ORIGIN_RUN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(OriginRefreshRun { rx, playlist_id });
        self.playlist_origin_refresh = Some(OriginRefreshState {
            playlist_id,
            name: playlist.name.clone(),
            active: true,
            last_error: None,
        });
        true
    }

    /// Apply one origin-refresh result: merge the fresh origin tracks into the playlist
    /// and refresh every collection surface.
    pub fn apply_origin_refresh_result(&mut self, playlist_id: i64, result: Result<Vec<Track>, String>) -> Result<usize, String> {
        match result {
            Ok(tracks) => {
                let Some(db) = self.library_db.as_ref() else { return Err("library unavailable".to_owned()) };
                let mut library = Library::open(db).map_err(|error| error.to_string())?;
                let outcome = library.refresh_playlist_entries(playlist_id, &tracks).map_err(|error| error.to_string())?;
                crate::library_host::refresh_library_from_db(self);
                self.library_rebuild_groups();
                self.library_apply_layer();
                self.playlist_host_refresh();
                self.playlist_origin_refresh = None;
                toast(self, "success", &format!("Updated from original playlist: {} added", outcome.added));
                Ok(outcome.added)
            }
            Err(error) => {
                if let Some(state) = self.playlist_origin_refresh.as_mut() {
                    state.active = false;
                    state.last_error = Some(error.clone());
                }
                toast(self, "error", &format!("Could not update from the original playlist: {error}"));
                Err(error)
            }
        }
    }
}

/// Per-tick pump for the origin-refresh read.
pub fn sync(state: &mut AppState, _tx: &mut rune::Tx) {
    let mut finished: Option<(i64, Result<Vec<Track>, String>)> = None;
    {
        let mut guard = ORIGIN_RUN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let ready = guard.as_ref().and_then(|run| match run.rx.try_recv() {
            Ok(result) => Some((run.playlist_id, result)),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some((run.playlist_id, Err("refresh read ended unexpectedly".to_owned()))),
        });
        if ready.is_some() {
            *guard = None;
        }
        finished = ready;
    }
    if let Some((playlist_id, result)) = finished {
        let _ = state.apply_origin_refresh_result(playlist_id, result);
    }
}

// --- local entity editor ----------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityEditorKind {
    Artist,
    Album,
}

#[derive(Clone, Debug)]
pub struct EntityEditorState {
    pub kind: EntityEditorKind,
    pub source: String,
    pub target: rune::TextEdit,
    pub error: Option<String>,
}

fn current_local_entity_context(state: &AppState) -> Option<(EntityEditorKind, String)> {
    let group_id = crate::library_nav::current_group_id(&state.library_nav)?;
    let group = crate::library_nav::find_group(&state.library_nav, group_id)?;
    let kind = match group.kind {
        folia_core::local_groups::LocalGroupKind::Artist => EntityEditorKind::Artist,
        folia_core::local_groups::LocalGroupKind::Album => EntityEditorKind::Album,
        _ => return None,
    };
    Some((kind, group.name.clone()))
}

/// Whether the current local collection is an album (or artist when `artist_only` is set).
pub fn can_edit_current_entity(state: &AppState, artist_only: bool) -> bool {
    match current_local_entity_context(state) {
        Some((EntityEditorKind::Artist, _)) => true,
        Some((EntityEditorKind::Album, _)) if !artist_only => true,
        _ => false,
    }
}

/// Whether the current collection is a local folder (organize song info target).
pub fn current_is_local_folder(state: &AppState) -> bool {
    crate::library_nav::current_group_id(&state.library_nav).is_some_and(|id| id.starts_with("folder-"))
}

impl AppState {
    pub fn open_entity_editor(&mut self, kind: EntityEditorKind, source: String) -> bool {
        if source.trim().is_empty() {
            return false;
        }
        self.entity_editor = Some(EntityEditorState {
            kind,
            target: rune::TextEdit::new(source.clone()),
            source,
            error: None,
        });
        true
    }

    pub fn open_entity_editor_for_current_collection(&mut self) -> bool {
        let Some((kind, source)) = current_local_entity_context(self) else { return false };
        self.open_entity_editor(kind, source)
    }

    pub fn cancel_entity_editor(&mut self) {
        self.entity_editor = None;
    }

    /// Rename/merge the entity: every track carrying `source` as album or artist moves to
    /// the typed target, then the local library groups rebuild.
    pub fn apply_entity_editor(&mut self) -> usize {
        let Some(editor) = self.entity_editor.as_ref() else { return 0 };
        let source = editor.source.clone();
        let target = editor.target.text.trim().to_owned();
        let kind = editor.kind;
        if target.is_empty() {
            if let Some(editor) = self.entity_editor.as_mut() {
                editor.error = Some("Enter a new name".to_owned());
            }
            return 0;
        }
        if target == source {
            if let Some(editor) = self.entity_editor.as_mut() {
                editor.error = Some("The name is unchanged".to_owned());
            }
            return 0;
        }
        let Some(db) = self.library_db.clone() else { return 0 };
        let Ok(mut library) = Library::open(&db) else { return 0 };
        let entity_kind = match kind {
            EntityEditorKind::Artist => EntityKind::Artist,
            EntityEditorKind::Album => EntityKind::Album,
        };
        match library.move_entity_members(entity_kind, &source, &target, None) {
            Ok(count) if count > 0 => {
                crate::library_host::refresh_library_from_db(self);
                self.library_rebuild_groups();
                self.library_apply_layer();
                self.playlist_host_refresh();
                self.entity_editor = None;
                let label = match kind {
                    EntityEditorKind::Artist => "artist",
                    EntityEditorKind::Album => "album",
                };
                toast(self, "success", &format!("Moved {count} songs to {target} ({label})"));
                count
            }
            Ok(_) => {
                if let Some(editor) = self.entity_editor.as_mut() {
                    editor.error = Some("No songs matched this entity".to_owned());
                }
                0
            }
            Err(error) => {
                if let Some(editor) = self.entity_editor.as_mut() {
                    editor.error = Some(error.to_string());
                }
                0
            }
        }
    }
}

// --- song info organizer / local metadata editor ----------------------------

pub struct SongInfoRowState {
    pub id: i64,
    pub title: rune::TextEdit,
    pub artist: rune::TextEdit,
    pub album: rune::TextEdit,
    pub original: (String, Option<String>, Option<String>),
    pub error: Option<String>,
}

pub struct SongInfoOrganizerState {
    pub heading: String,
    pub single: bool,
    pub rows: Vec<SongInfoRowState>,
    pub error: Option<String>,
}

fn row_from_track(track: &Track) -> SongInfoRowState {
    SongInfoRowState {
        id: track.id,
        title: rune::TextEdit::new(track.title.clone()),
        artist: rune::TextEdit::new(track.artist.clone().unwrap_or_default()),
        album: rune::TextEdit::new(track.album.clone().unwrap_or_default()),
        original: (track.title.clone(), track.artist.clone(), track.album.clone()),
        error: None,
    }
}

impl AppState {
    /// Open the folder song-info organizer, or the single-song editor for the playing song.
    pub fn open_song_info_organizer(&mut self, single_track_id: Option<i64>) -> bool {
        let Some(db) = self.library_db.clone() else { return false };
        let Ok(library) = Library::open(&db) else { return false };
        let Ok(all_tracks) = library.tracks() else { return false };
        if let Some(id) = single_track_id {
            let Some(track) = all_tracks.iter().find(|track| track.id == id).cloned() else { return false };
            self.song_info_organizer = Some(SongInfoOrganizerState {
                heading: track.title.clone(),
                single: true,
                rows: vec![row_from_track(&track)],
                error: None,
            });
            return true;
        }
        let Some(group_id) = crate::library_nav::current_group_id(&self.library_nav).map(str::to_owned) else { return false };
        let is_folder = group_id.starts_with("folder-");
        if !is_folder {
            return false;
        }
        let id_set: std::collections::HashSet<i64> = self.collection.tracks.iter().map(|row| row.id).collect();
        let rows: Vec<SongInfoRowState> = all_tracks
            .iter()
            .filter(|track| id_set.is_empty() || id_set.contains(&track.id))
            .map(row_from_track)
            .collect();
        if rows.is_empty() {
            return false;
        }
        let heading = crate::library_nav::current_group_id(&self.library_nav)
            .and_then(|id| crate::library_nav::find_group(&self.library_nav, id))
            .map(|group| group.name.clone())
            .or_else(|| (!self.collection.meta.is_empty()).then(|| self.collection.meta.clone()))
            .unwrap_or_else(|| "Song info".to_owned());
        self.song_info_organizer = Some(SongInfoOrganizerState { heading, single: false, rows, error: None });
        true
    }

    pub fn close_song_info_organizer(&mut self) {
        self.song_info_organizer = None;
    }

    /// Apply all edited title/artist/album fields to the library.
    pub fn apply_song_info_organizer(&mut self) -> usize {
        let Some(organizer) = self.song_info_organizer.as_ref() else { return 0 };
        let updates: Vec<(i64, String, Option<String>, Option<String>)> = organizer
            .rows
            .iter()
            .map(|row| {
                let title = row.title.text.trim().to_owned();
                let artist = (!row.artist.text.trim().is_empty()).then(|| row.artist.text.trim().to_owned());
                let album = (!row.album.text.trim().is_empty()).then(|| row.album.text.trim().to_owned());
                (row.id, title, artist, album)
            })
            .collect();
        let Some(db) = self.library_db.clone() else { return 0 };
        let Ok(mut library) = Library::open(&db) else { return 0 };
        let mut changed = 0usize;
        let mut first_error = None;
        for (id, title, artist, album) in updates {
            if title.is_empty() {
                first_error = Some("A title cannot be empty".to_owned());
                continue;
            }
            match library.edit_local_song_metadata(id, &title, artist.as_deref(), album.as_deref()) {
                Ok(true) => changed += 1,
                Ok(false) => {}
                Err(error) => first_error = Some(error.to_string()),
            }
        }
        if changed > 0 {
            crate::library_host::refresh_library_from_db(self);
            self.library_rebuild_groups();
            self.library_apply_layer();
            self.playlist_host_refresh();
            self.close_song_info_organizer();
            toast(self, "success", &format!("Updated {changed} songs"));
        } else if let Some(error) = first_error {
            if let Some(organizer) = self.song_info_organizer.as_mut() {
                organizer.error = Some(error);
            }
        }
        changed
    }

    /// Restore one organizer row to the file's imported metadata.
    pub fn restore_song_info_row(&mut self, index: usize) -> bool {
        let Some(id) = self.song_info_organizer.as_ref().and_then(|organizer| organizer.rows.get(index)).map(|row| row.id) else { return false };
        let Some(db) = self.library_db.clone() else { return false };
        let Ok(mut library) = Library::open(&db) else { return false };
        if !matches!(library.restore_imported_metadata(id), Ok(true)) {
            return false;
        }
        crate::library_host::refresh_library_from_db(self);
        self.library_rebuild_groups();
        self.library_apply_layer();
        if let Some(track) = self.library_tracks.iter().find(|track| track.id == id).cloned()
            && let Some(row) = self.song_info_organizer.as_mut().and_then(|organizer| organizer.rows.get_mut(index))
        {
            row.title = rune::TextEdit::new(track.title.clone());
            row.artist = rune::TextEdit::new(track.artist.clone().unwrap_or_default());
            row.album = rune::TextEdit::new(track.album.clone().unwrap_or_default());
            row.original = (track.title, track.artist, track.album);
            row.error = None;
        }
        toast(self, "success", "Restored the file metadata");
        true
    }

    /// Queue the organizer's folder songs for online metadata fill.
    pub fn auto_match_song_info_folder(&mut self) -> usize {
        let Some(organizer) = self.song_info_organizer.as_ref() else { return 0 };
        let ids: Vec<i64> = organizer.rows.iter().map(|row| row.id).collect();
        let count = self.start_local_metadata_fill_for_songs(&ids);
        if count > 0 {
            let message = format!("Queued {count} songs for filling");
            toast(self, "success", &message);
        } else {
            toast(self, "info", "No song is missing anything to fill");
        }
        count
    }

    pub fn can_restore_playing_song_metadata(&self) -> bool {
        self.can_restore_playing_song_file_metadata()
    }

    pub fn restore_playing_song_metadata(&mut self) -> bool {
        self.restore_playing_song_file_metadata()
    }

    /// Open the metadata editor for the playing local song (`playback-edit-local-song-info`).
    pub fn open_playing_song_metadata_editor(&mut self) -> bool {
        self.open_local_song_match_dialog()
    }
}

// --- collection cover -------------------------------------------------------

impl AppState {
    /// Pin a cover image for the current local collection (folder/album/artist/playlist).
    pub fn set_current_collection_cover(&mut self, path: &Path) -> bool {
        let Some(group_id) = crate::library_nav::current_group_id(&self.library_nav).map(str::to_owned) else { return false };
        if group_id.starts_with("online:") {
            return false;
        }
        if !path.is_file() {
            return false;
        }
        let Some(db) = self.library_db.clone() else { return false };
        let Ok(library) = Library::open(&db) else { return false };
        if let Err(error) = library.set_collection_cover(&group_id, path, unix_ms()) {
            tracing::warn!(%error, "collection cover save failed");
            return false;
        }
        self.library_rebuild_groups();
        self.library_apply_layer();
        toast(self, "success", "Collection cover updated");
        true
    }

    pub fn choose_current_collection_cover(&mut self) -> bool {
        let Some(path) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "webp"]).pick_file() else {
            return false;
        };
        self.set_current_collection_cover(&path)
    }

    /// Open every online artist song page on the current artist collection.
    pub fn open_artist_all_songs(&mut self) -> bool {
        let Some(group_id) = crate::library_nav::current_group_id(&self.library_nav).map(str::to_owned) else { return false };
        if !crate::online_library::is_online_collection_key(&group_id) {
            return false;
        }
        let Some(collection) = self.online_library.collection_for_key(&group_id).cloned() else { return false };
        if collection.kind != folia_omni::CollectionKind::Artist {
            return false;
        }
        self.ensure_online_collection_resource(&group_id);
        if let Some(resource) = self.online_library.resources.get(&group_id)
            && resource.first_page_ready
            && resource.has_more
            && !resource.in_flight
        {
            let offset = resource.next_offset;
            self.start_online_collection_page(&group_id, crate::online_library::ONLINE_COLLECTION_BACKGROUND_PAGE_SIZE, offset, false);
        }
        let name = self.online_library.artist_surfaces.get(&group_id).and_then(|surface| surface.detail.as_ref()).map(|detail| detail.name.clone()).unwrap_or(collection.name.clone());
        toast(self, "info", &format!("Showing all songs by {name}"));
        true
    }

    /// Current local collection key (folder/album/artist/playlist group) for cover/organize.
    pub fn current_local_collection_group(&self) -> Option<String> {
        let key = crate::library_nav::current_group_id(&self.library_nav)?;
        if key.starts_with("online:") {
            return None;
        }
        matches!(self.nav, NavSurface::Collection).then(|| key.to_owned())
    }
}

// --- directory focus helpers ------------------------------------------------

fn node_ignored(nodes: &[folia_library::directory::DirectoryNode], id: &str) -> bool {
    for node in nodes {
        if node.id == id {
            return node.ignored;
        }
        if node_ignored(&node.children, id) {
            return true;
        }
    }
    false
}

/// The focused directory row from the open panel: selected item id stripped of its
/// `folder-` prefix, root folder name (first path segment), and whether it is ignored.
pub fn focused_directory_selection(state: &AppState) -> Option<(String, String, String, bool)> {
    let selected = state.directory_panel.selected_ids.iter().next()?.clone();
    let folder_path = selected.strip_prefix("folder-")?.to_owned();
    if folder_path == "__all-songs__" {
        return None;
    }
    let root_name = folder_path.split('/').next().unwrap_or(&folder_path).to_owned();
    let (_, trees) = state.directory_panel_inputs();
    let ignored = node_ignored(&trees, &selected);
    Some((selected, folder_path, root_name, ignored))
}

/// Focused hideable playlist key: the open local playlist collection or a selected
/// playlist directory row.
pub fn focused_hideable_playlist_key(state: &AppState) -> Option<String> {
    if let Some(selected) = state.directory_panel.selected_ids.iter().next()
        && selected.starts_with("playlist-")
    {
        return Some(selected.clone());
    }
    let key = crate::library_nav::current_group_id(&state.library_nav)?;
    key.starts_with("playlist-").then(|| key.to_owned())
}

// --- overlays ---------------------------------------------------------------

fn overlay_shell(key: &str, width: f32, panel: El) -> El {
    el().key(key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.55 })
        .center()
        .child(panel.w(width).radius(14.0).fill(Color { r: 0.085, g: 0.085, b: 0.11, a: 0.98 }).border(1.0, Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 }).padding(16.0).gap(8.0))
}

fn button(key: &str, label: &str, primary: bool, enabled: bool, f: impl Fn(&mut AppState, &mut rune::Tx) + 'static) -> El {
    let base = el().key(key.to_owned()).h(30.0).px(12.0).center().radius(8.0)
        .fill(if primary { Color { r: 0.486, g: 0.361, b: 1.0, a: 0.9 } } else { Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 } })
        .opacity(if enabled { 1.0 } else { 0.45 })
        .child(text(label.to_owned()).font(TextStyle::new(11.5, 500.0)).color(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.95 }));
    if enabled { base.on_press(f) } else { base }
}

pub fn playlist_export_overlay(s: &AppState) -> Option<El> {
    let dialog = s.playlist_export_dialog.as_ref()?;
    let panel = col()
        .key("playlist_export_dialog")
        .child(text(format!("Export {}", dialog.name)).font(TextStyle::new(15.0, 700.0)).color(Color { r: 0.95, g: 0.95, b: 0.96, a: 1.0 }))
        .child(text("Choose the format; M3U8 carries local files only.").font(TextStyle::new(11.5, 400.0)).color(Color { r: 0.68, g: 0.68, b: 0.74, a: 1.0 }))
        .child(row().gap(8.0)
            .child(button("playlist_export_json", &format!("JSON ({} songs)", dialog.json_count), dialog.format == PlaylistExportFormat::Json, true, |st, _| st.set_playlist_export_format(PlaylistExportFormat::Json)))
            .child(button("playlist_export_m3u", &format!("M3U8 ({} songs)", dialog.m3u_count), dialog.format == PlaylistExportFormat::M3u8, dialog.m3u_count > 0, |st, _| st.set_playlist_export_format(PlaylistExportFormat::M3u8))))
        .child(row().gap(8.0).padding(4.0)
            .child(button("playlist_export_cancel", "Cancel", false, true, |st, _| st.cancel_playlist_export_dialog()))
            .child(button("playlist_export_confirm", "Export", true, true, |st, _| st.confirm_playlist_export_dialog())));
    Some(overlay_shell("playlist_export_overlay", 460.0, panel))
}

pub fn entity_editor_overlay(s: &AppState) -> Option<El> {
    let editor = s.entity_editor.as_ref()?;
    let kind = match editor.kind {
        EntityEditorKind::Artist => "Artist",
        EntityEditorKind::Album => "Album",
    };
    let input = rune::text_input(&editor.target, TextStyle::new(13.0, 400.0))
        .key("entity_editor_target")
        .single_line()
        .autofocus()
        .h(30.0)
        .w_full()
        .padding(6.0)
        .color(Color { r: 0.95, g: 0.95, b: 0.96, a: 1.0 })
        .on_edit(|st: &mut AppState| &mut st.entity_editor.as_mut().expect("entity editor open").target);
    let mut panel = col()
        .key("entity_editor_dialog")
        .child(text(format!("Edit {kind}")).font(TextStyle::new(15.0, 700.0)).color(Color { r: 0.95, g: 0.95, b: 0.96, a: 1.0 }))
        .child(text(format!("Current name: {}", editor.source)).font(TextStyle::new(11.5, 400.0)).color(Color { r: 0.68, g: 0.68, b: 0.74, a: 1.0 }))
        .child(text(format!("Rename all songs from this {kind} to:" )).font(TextStyle::new(11.5, 400.0)).color(Color { r: 0.68, g: 0.68, b: 0.74, a: 1.0 }))
        .child(input);
    if let Some(error) = editor.error.as_ref() {
        panel = panel.child(text(error.clone()).font(TextStyle::new(11.0, 400.0)).color(Color { r: 1.0, g: 0.55, b: 0.55, a: 1.0 }));
    }
    panel = panel.child(row().gap(8.0)
        .child(button("entity_editor_cancel", "Cancel", false, true, |st, _| st.cancel_entity_editor()))
        .child(button("entity_editor_apply", "Rename / merge", true, true, |st, _| { st.apply_entity_editor(); })));
    Some(overlay_shell("entity_editor_overlay", 440.0, panel))
}

pub fn song_info_organizer_overlay(s: &AppState) -> Option<El> {
    let organizer = s.song_info_organizer.as_ref()?;
    let mut rows_col = col().key("song_info_rows").w_full().gap(6.0);
    for (index, song_row) in organizer.rows.iter().enumerate() {
        let title_input = rune::text_input(&song_row.title, TextStyle::new(12.0, 400.0))
            .key(format!("song_info_title_{index}")).single_line().h(26.0).w(200.0).padding(4.0)
            .color(Color { r: 0.94, g: 0.94, b: 0.96, a: 1.0 })
            .on_edit(move |st: &mut AppState| &mut st.song_info_organizer.as_mut().unwrap().rows[index].title);
        let artist_input = rune::text_input(&song_row.artist, TextStyle::new(12.0, 400.0))
            .key(format!("song_info_artist_{index}")).single_line().h(26.0).w(150.0).padding(4.0)
            .color(Color { r: 0.94, g: 0.94, b: 0.96, a: 1.0 })
            .on_edit(move |st: &mut AppState| &mut st.song_info_organizer.as_mut().unwrap().rows[index].artist);
        let album_input = rune::text_input(&song_row.album, TextStyle::new(12.0, 400.0))
            .key(format!("song_info_album_{index}")).single_line().h(26.0).w(150.0).padding(4.0)
            .color(Color { r: 0.94, g: 0.94, b: 0.96, a: 1.0 })
            .on_edit(move |st: &mut AppState| &mut st.song_info_organizer.as_mut().unwrap().rows[index].album);
        let mut line = row().key(format!("song_info_row_{index}")).w_full().gap(6.0).items_center()
            .child(title_input).child(artist_input).child(album_input)
            .child(button(&format!("song_info_restore_{index}"), "Restore", false, true, move |st, _| { st.restore_song_info_row(index); }));
        if let Some(error) = song_row.error.as_ref() {
            line = line.child(text(error.clone()).font(TextStyle::new(10.5, 400.0)).color(Color { r: 1.0, g: 0.55, b: 0.55, a: 1.0 }));
        }
        rows_col = rows_col.child(line);
    }
    let mut panel = col()
        .key("song_info_organizer_dialog")
        .w_full()
        .child(text(organizer.heading.clone()).font(TextStyle::new(15.0, 700.0)).color(Color { r: 0.95, g: 0.95, b: 0.96, a: 1.0 }))
        .child(text("Edit titles, artists and albums; automatic matcher fills switched-on missing fields.").font(TextStyle::new(11.5, 400.0)).color(Color { r: 0.68, g: 0.68, b: 0.74, a: 1.0 }))
        .child(rows_col.scroll(rune::ScrollSpec::default()).max_h(300.0));
    if let Some(error) = organizer.error.as_ref() {
        panel = panel.child(text(error.clone()).font(TextStyle::new(11.0, 400.0)).color(Color { r: 1.0, g: 0.55, b: 0.55, a: 1.0 }));
    }
    panel = panel.child(row().gap(8.0)
        .child(button("song_info_auto_match", &format!("Auto-match {}", if organizer.single { "song" } else { "folder" }), false, s.online.is_some(), |st, _| { st.auto_match_song_info_folder(); }))
        .child(button("song_info_close", "Close", false, true, |st, _| st.close_song_info_organizer()))
        .child(button("song_info_apply", "Apply", true, true, |st, _| { st.apply_song_info_organizer(); })));
    Some(overlay_shell("song_info_organizer_overlay", 780.0, panel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_library::PlaylistEntry;

    fn track(id: i64, path: &str) -> Track {
        Track { id, path: PathBuf::from(path), title: "Title".to_owned(), artist: Some("Artist".to_owned()), album: Some("Album".to_owned()), duration: 10.0, ..Track::default() }
    }

    fn playlist() -> Playlist {
        let local = track(1, "C:/Music/Artist - Title - 01.mp3");
        let snapshot = folia_library::stored_track_snapshot(&local);
        Playlist {
            id: 5,
            name: "Mix".to_owned(),
            favorite: false,
            song_ids: vec![1],
            entries: vec![PlaylistEntry {
                key: "local:1".to_owned(),
                track: snapshot,
                track_id: Some(1),
                provider: None,
                online_id: None,
                added_at: 100,
                original_key: None,
                from_origin: false,
            }],
            origin: None,
            created_at: 50,
            updated_at: 100,
        }
    }

    #[test]
    fn playlist_export_json_and_m3u_roundtrip_counts() {
        let playlist = playlist();
        let tracks = vec![track(1, "C:/Music/Artist - Title - 01.mp3")];
        let (json, exported, skipped) = serialize_playlist_json(&playlist, &tracks, 123);
        assert_eq!((exported, skipped), (1, 0));
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["format"], "folia-playlist");
        assert_eq!(parsed["playlist"]["entries"][0]["source"], "local");
        assert_eq!(parsed["playlist"]["entries"][0]["local"]["path"], "C:/Music/Artist - Title - 01.mp3");
        let (m3u, exported, skipped) = serialize_playlist_m3u(&playlist, &tracks);
        assert_eq!((exported, skipped), (1, 0));
        assert!(m3u.starts_with("#EXTM3U"));
        assert!(m3u.contains("Artist - Title - 01.mp3"), "{m3u}");
    }

    #[test]
    fn export_dialog_counts_and_sanitizes_name() {
        assert_eq!(sanitize_file_name("My/Mix:*?"), "My_Mix___");
        assert_eq!(sanitize_file_name(".."), "playlist");
    }
}
