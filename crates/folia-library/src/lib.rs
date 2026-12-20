// Local music library: watched folders, an incremental scan into SQLite, and lyric lookup.

mod cover;
pub mod directory;
pub mod ignore;
pub mod snapshot;
mod export;
pub mod lyrics;
mod metadata;
pub use export::{M3uExport, normalize_m3u_path, playlist_m3u8};
mod playlists;
mod tags;

mod song_notes;

pub use cover::{
    embedded_bytes,
    Cover, CoverCache, cached_cover_thumbnail, cover_and_background, cover_bytes, cover_for, cover_rgba,
    cover_uncropped, has_cover,
};
pub use lyrics::{decode_text, lyrics_for, lyrics_for_ordered};
pub use metadata::{EntityKind, ImportedMetadata, LocalSongMetadata, MetadataName, StoredOnlineMetadata};
pub use playlists::{
    Playlist, PlaylistAddResult, PlaylistEntry, PlaylistOrigin, PlaylistRefreshResult, PlaylistTransferResult,
    append_entries, build_transfer_entries, counterpart_map, playback_entry_key, refresh_entries,
    refresh_entries_with_counterparts, stored_track_snapshot,
};
pub use tags::gain_from_tag;
pub use tags::read as read_track;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;

use folia_core::Track;
use rayon::prelude::*;
use rusqlite::{Connection, OptionalExtension, Transaction, params};

const SCHEMA_VERSION: i32 = 8;
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS folders (path TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS tracks (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    artist TEXT,
    album TEXT,
    album_artist TEXT,
    track_no INTEGER,
    disc_no INTEGER,
    duration REAL NOT NULL,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    replay_gain_track REAL,
    replay_gain_album REAL,
    replay_gain_track_peak REAL,
    replay_gain_album_peak REAL,
    bpm REAL,
    bpm_source TEXT,
    bpm_confidence REAL,
    cover_url TEXT,
    has_embedded_lyrics INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS playlists (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    favorite INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    origin_json TEXT
);
CREATE UNIQUE INDEX IF NOT EXISTS playlists_favorite ON playlists (favorite) WHERE favorite = 1;
CREATE TABLE IF NOT EXISTS playlist_songs (
    playlist_id INTEGER NOT NULL,
    track_id INTEGER NOT NULL,
    position INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS playlist_songs_order ON playlist_songs (playlist_id, position);
CREATE TABLE IF NOT EXISTS playlist_entries (
    playlist_id INTEGER NOT NULL,
    entry_key TEXT NOT NULL,
    position INTEGER NOT NULL,
    track_id INTEGER,
    provider TEXT,
    online_id TEXT,
    snapshot_json TEXT NOT NULL,
    added_at INTEGER NOT NULL,
    original_key TEXT,
    from_origin INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (playlist_id, entry_key)
);
CREATE INDEX IF NOT EXISTS playlist_entries_order ON playlist_entries (playlist_id, position);
CREATE INDEX IF NOT EXISTS playlist_entries_track ON playlist_entries (track_id);
CREATE TABLE IF NOT EXISTS collection_covers (
    collection_key TEXT PRIMARY KEY,
    path TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);";

/// Audio file extensions the library picks up, as in the original app.
pub const AUDIO_EXTENSIONS: [&str; 16] =
    ["mp3", "flac", "m4a", "wav", "ogg", "opus", "aac", "alac", "ape", "wv", "tta", "wma", "aif", "aiff", "caf", "dsf"];

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("library database error")]
    Db(#[from] rusqlite::Error),
    #[error("cannot create {path}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("path is not valid UTF-8: {0}")]
    NonUtf8Path(PathBuf),
    #[error("a playlist needs a name")]
    EmptyPlaylistName,
    #[error("playlist snapshot json error")]
    Json(#[from] serde_json::Error),
    #[error("library schema version {found} is newer than supported version {supported}")]
    NewerSchema { found: i32, supported: i32 },
    #[error("playlist {0} no longer exists")]
    PlaylistMissing(i64),
    #[error("none of the songs can go into a playlist ({rejected} rejected)")]
    NothingToSave { rejected: usize },
    #[error("library root is not watched")]
    RootNotWatched,
    #[error("library folder {path} is unavailable ({reason})")]
    FolderUnavailable { path: PathBuf, reason: &'static str },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub updated: usize,
    pub removed: usize,
    pub total: usize,
}

/// Which pass a progress report belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanStep {
    /// An audio file was found. `total` is still unknown.
    Found,
    /// Tags are being read because the file is new or changed. `total` is how many files are read.
    Reading,
}

/// One audio file during a scan. `index` is 1-based within the step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanProgress {
    pub path: PathBuf,
    pub index: usize,
    pub total: Option<usize>,
    pub step: ScanStep,
}

/// A local row waiting for tempo measurement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TempoCandidate {
    pub id: i64,
    pub path: PathBuf,
}

pub struct Library {
    conn: Connection,
}

impl Library {
    #[doc(hidden)]
    pub fn conn_ref_for_tests(&self) -> &Connection {
        &self.conn
    }

    #[doc(hidden)]
    pub fn conn_mut_for_tests(&mut self) -> &mut Connection {
        &mut self.conn
    }
}

struct FoundFile {
    path: PathBuf,
    key: String,
    size: i64,
    mtime: i64,
}

fn corrupt_index(error: &LibraryError) -> bool {
    let LibraryError::Db(error) = error else { return false };
    error
        .sqlite_error_code()
        .is_some_and(|code| matches!(code, rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase))
}

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

/// Moves a malformed database and its WAL sidecars aside without deleting them, returning the backup's base path.
fn backup_corrupt_index(db_path: &Path) -> Result<PathBuf, LibraryError> {
    let stamp = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_nanos()).unwrap_or(0);
    let backup = suffixed(db_path, &format!(".corrupt-{stamp}"));
    for suffix in ["", "-wal", "-shm"] {
        let source = suffixed(db_path, suffix);
        if !source.exists() {
            continue;
        }
        let target = suffixed(&backup, suffix);
        std::fs::rename(&source, &target).map_err(|error| LibraryError::Io { path: source.clone(), source: error })?;
    }
    Ok(backup)
}

impl Library {
    /// Opens or creates the database, migrating additive schema versions instead of dropping listener data.
    pub fn open(db_path: &Path) -> Result<Self, LibraryError> {
        if let Some(dir) = db_path.parent() {
            std::fs::create_dir_all(dir).map_err(|source| LibraryError::Io { path: dir.to_owned(), source })?;
        }
        match Self::open_existing_schema(db_path) {
            Err(error) if corrupt_index(&error) => {
                let backup = backup_corrupt_index(db_path)?;
                tracing::warn!(
                    path = %db_path.display(),
                    backup = %backup.display(),
                    "library index is corrupt; moved it aside and started a new one"
                );
                Self::open_existing_schema(db_path)
            }
            result => result,
        }
    }

    fn open_existing_schema(db_path: &Path) -> Result<Self, LibraryError> {
        let conn = Connection::open(db_path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let folders = Self::init(&conn)?;
        let library = Self { conn };
        for folder in folders {
            library.conn.execute("INSERT OR IGNORE INTO folders (path) VALUES (?1)", [folder])?;
        }
        Ok(library)
    }

    /// Creates the schema when needed and returns the folders to keep across a rebuild. Playlists are the
    /// listener's own data and are never dropped by a rebuild.
    fn init(conn: &Connection) -> Result<Vec<String>, LibraryError> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        let version: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(LibraryError::NewerSchema { found: version, supported: SCHEMA_VERSION });
        }
        if version == SCHEMA_VERSION {
            conn.execute_batch(SCHEMA)?;
            metadata::ensure_schema(conn)?;
            snapshot::ensure_schema(conn)?;
            return Ok(Vec::new());
        }
        if (2..=7).contains(&version) {
            tracing::info!(from = version, to = SCHEMA_VERSION, "migrating library index");
            if version == 2 {
                let mut columns = conn.prepare("PRAGMA table_info(tracks)")?;
                let existing: Vec<String> =
                    columns.query_map([], |row| row.get::<_, String>(1))?.collect::<Result<_, _>>()?;
                for (name, definition) in
                    [("bpm", "bpm REAL"), ("bpm_source", "bpm_source TEXT"), ("bpm_confidence", "bpm_confidence REAL")]
                {
                    if !existing.iter().any(|column| column == name) {
                        conn.execute_batch(&format!("ALTER TABLE tracks ADD COLUMN {definition};"))?;
                    }
                }
            }
            let mut columns = conn.prepare("PRAGMA table_info(tracks)")?;
            let existing: Vec<String> =
                columns.query_map([], |row| row.get::<_, String>(1))?.collect::<Result<_, _>>()?;
            if !existing.iter().any(|column| column == "cover_url") {
                conn.execute_batch("ALTER TABLE tracks ADD COLUMN cover_url TEXT;")?;
            }
            for (name, definition) in [
                ("replay_gain_track_peak", "replay_gain_track_peak REAL"),
                ("replay_gain_album_peak", "replay_gain_album_peak REAL"),
                ("has_embedded_lyrics", "has_embedded_lyrics INTEGER NOT NULL DEFAULT 0"),
            ] {
                if !existing.iter().any(|column| column == name) {
                    conn.execute_batch(&format!("ALTER TABLE tracks ADD COLUMN {definition};"))?;
                }
            }
            conn.execute_batch(SCHEMA)?;
            snapshot::ensure_schema(conn)?;
            metadata::ensure_schema(conn)?;
            metadata::backfill_imported(conn)?;
            playlists::migrate(conn)?;
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            return Ok(Vec::new());
        }
        let has_folders: bool = conn
            .query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'folders'", [], |_| Ok(true))
            .optional()?
            .unwrap_or(false);
        let folders = if has_folders { query_strings(conn, "SELECT path FROM folders")? } else { Vec::new() };
        if version != 0 {
            tracing::info!(from = version, to = SCHEMA_VERSION, "rebuilding library index");
        }
        conn.execute_batch("DROP TABLE IF EXISTS folders; DROP TABLE IF EXISTS tracks;")?;
        conn.execute_batch(SCHEMA)?;
        snapshot::ensure_schema(conn)?;
        metadata::ensure_schema(conn)?;
        metadata::backfill_imported(conn)?;
        playlists::migrate(conn)?;
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        Ok(folders)
    }

    /// Stores the pinned cover image path for one local collection key (`provider:id`).
    pub fn set_collection_cover(&self, collection_key: &str, path: &Path, updated_at: i64) -> Result<(), LibraryError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO collection_covers (collection_key, path, updated_at) VALUES (?1, ?2, ?3)",
            params![collection_key, utf8(path)?, updated_at],
        )?;
        Ok(())
    }

    pub fn remove_collection_cover(&self, collection_key: &str) -> Result<(), LibraryError> {
        self.conn.execute("DELETE FROM collection_covers WHERE collection_key = ?1", [collection_key])?;
        Ok(())
    }

    /// All pinned collection covers; missing or malformed rows simply do not appear.
    pub fn collection_covers(&self) -> Result<HashMap<String, PathBuf>, LibraryError> {
        let mut statement = self.conn.prepare("SELECT collection_key, path FROM collection_covers")?;
        let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
        let mut covers = HashMap::new();
        for row in rows {
            let (key, path) = row?;
            covers.insert(key, PathBuf::from(path));
        }
        Ok(covers)
    }

    pub fn folders(&self) -> Result<Vec<PathBuf>, LibraryError> {
        Ok(query_strings(&self.conn, "SELECT path FROM folders ORDER BY path")?
            .into_iter()
            .map(PathBuf::from)
            .collect())
    }

    pub fn add_folder(&self, folder: &Path) -> Result<(), LibraryError> {
        self.conn.execute("INSERT OR IGNORE INTO folders (path) VALUES (?1)", [utf8(folder)?])?;
        Ok(())
    }

    /// Every persisted scan snapshot keyed by root path, upstream's per-root
    /// `getLocalLibrarySnapshot` reads gathered for the directory tree builder.
    pub fn snapshots(&self) -> Result<Vec<(String, snapshot::RootSnapshot)>, LibraryError> {
        snapshot::load_all_snapshots(&self.conn)
    }

    /// Upstream's `setLocalFolderIgnored`: marks or unmarks a root-name-prefixed folder path in
    /// its root's scan snapshot. Returns false when the path names no known root or is a root
    /// itself. The next scan removes an ignored folder's songs through vanished-track cleanup
    /// and re-adds a cleared folder's songs.
    pub fn set_folder_ignored(&self, folder_path: &str, ignored: bool) -> Result<bool, LibraryError> {
        let roots: Vec<String> = self.folders()?.iter().filter_map(|p| p.to_str().map(str::to_owned)).collect();
        snapshot::set_folder_ignored(&self.conn, &roots, folder_path, ignored)
    }

    /// Forgets a folder and every track that only it covered.
    pub fn remove_folder(&mut self, folder: &Path) -> Result<usize, LibraryError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM folders WHERE path = ?1", [utf8(folder)?])?;
        // The root's snapshot — including its ignored paths — goes with the folder, upstream's
        // per-root snapshot lifecycle.
        tx.execute("DELETE FROM scan_snapshots WHERE root_path = ?1", [utf8(folder)?])?;
        let remaining = query_strings(&tx, "SELECT path FROM folders")?;
        let orphans: Vec<String> = query_strings(&tx, "SELECT path FROM tracks")?
            .into_iter()
            .filter(|path| !remaining.iter().any(|root| Path::new(path).starts_with(root)))
            .collect();
        let removed = delete_tracks(&tx, &orphans)?;
        tx.commit()?;
        Ok(removed)
    }

    /// Removes tracks by id, with their playlist entries and metadata side rows (`deleteSongsByIds`):
    /// the files on disk stay untouched; the next scan does not bring them back because their folders
    /// are still watched only when the caller keeps them.
    pub fn delete_tracks_by_ids(&mut self, ids: &[i64]) -> Result<usize, LibraryError> {
        if ids.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.transaction()?;
        let mut removed = 0usize;
        {
            let mut stmt = tx.prepare("DELETE FROM tracks WHERE id = ?1")?;
            for id in ids {
                removed += stmt.execute([id])?;
            }
        }
        tx.execute_batch(&format!(
            "DELETE FROM playlist_entries WHERE track_id NOT IN (SELECT id FROM tracks);
             DELETE FROM local_song_metadata WHERE track_id NOT IN (SELECT id FROM tracks);"
        ))?;
        tx.commit()?;
        Ok(removed)
    }

    /// Walks every folder, re-reads files whose size or modification time changed, and drops vanished files.
    pub fn scan(&mut self) -> Result<ScanReport, LibraryError> {
        self.scan_with(|_| {})
    }

    /// Refreshes one watched root in place, upstream's `resyncFolder`: tracks in other roots are not
    /// re-read and cannot disappear from this report.
    pub fn scan_folder(&mut self, folder: &Path) -> Result<ScanReport, LibraryError> {
        self.scan_folder_with(folder, |_| {})
    }

    /// [`scan_folder`](Self::scan_folder) with the same progress contract as [`scan_with`](Self::scan_with).
    pub fn scan_folder_with<F>(&mut self, folder: &Path, on_progress: F) -> Result<ScanReport, LibraryError>
    where
        F: Fn(ScanProgress) + Sync,
    {
        self.scan_scope(Some(folder), on_progress)
    }

    /// [`scan`](Self::scan), calling `on_progress` once per audio file as it is found and once per file whose tags
    /// are read. The callback runs on the scan thread and on the thread pool, so it must be safe to share.
    pub fn scan_with<F>(&mut self, on_progress: F) -> Result<ScanReport, LibraryError>
    where
        F: Fn(ScanProgress) + Sync,
    {
        self.scan_scope(None, on_progress)
    }

    fn scan_scope<F>(&mut self, scope: Option<&Path>, on_progress: F) -> Result<ScanReport, LibraryError>
    where
        F: Fn(ScanProgress) + Sync,
    {
        let (found, scanned_trees) = self.find_files(scope, &on_progress)?;
        let known: HashMap<String, (i64, i64)> = {
            let mut stmt = self.conn.prepare("SELECT path, size, mtime FROM tracks")?;
            stmt.query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .filter(|(path, _): &(String, (i64, i64))| scope.is_none_or(|root| Path::new(path).starts_with(root)))
                .collect()
        };

        // `LocalFolderUnavailableError`: a root that cannot be read, or one that suddenly reads as
        // empty while the index still has songs under it, must not delete those songs. Really clearing
        // a folder is the explicit remove-folder operation.
        if let Some(root) = scope {
            if std::fs::read_dir(root).is_err() {
                return Err(LibraryError::FolderUnavailable { path: root.to_path_buf(), reason: "unreadable" });
            }
            if found.is_empty() && !known.is_empty() {
                return Err(LibraryError::FolderUnavailable { path: root.to_path_buf(), reason: "empty" });
            }
        }

        let pending: Vec<&FoundFile> =
            found.iter().filter(|file| known.get(&file.key) != Some(&(file.size, file.mtime))).collect();
        let reading = pending.len();
        let next = AtomicUsize::new(0);
        let changed: Vec<(&FoundFile, Track)> = pending
            .par_iter()
            .map(|file| {
                let index = next.fetch_add(1, Ordering::Relaxed) + 1;
                on_progress(ScanProgress {
                    path: file.path.clone(),
                    index,
                    total: Some(reading),
                    step: ScanStep::Reading,
                });
                (*file, tags::read(&file.path))
            })
            .collect();
        let found_keys: HashSet<&str> = found.iter().map(|file| file.key.as_str()).collect();
        let vanished: Vec<String> = known.into_keys().filter(|key| !found_keys.contains(key.as_str())).collect();

        let tx = self.conn.transaction()?;
        {
            let mut upsert = tx.prepare(
                "INSERT INTO tracks (path, title, artist, album, album_artist, track_no, disc_no, duration, size, mtime,
                 replay_gain_track, replay_gain_album, replay_gain_track_peak, replay_gain_album_peak,
                 bpm, bpm_source, bpm_confidence, has_embedded_lyrics)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
                 ON CONFLICT(path) DO UPDATE SET
                 title = CASE WHEN (SELECT title_origin FROM local_song_metadata WHERE track_id = tracks.id) = 'online' THEN tracks.title ELSE ?2 END,
                 artist = CASE WHEN (SELECT title_origin FROM local_song_metadata WHERE track_id = tracks.id) = 'online' THEN tracks.artist ELSE ?3 END,
                 album = CASE WHEN (SELECT title_origin FROM local_song_metadata WHERE track_id = tracks.id) = 'online' THEN tracks.album ELSE ?4 END,
                 album_artist = ?5,
                 track_no = ?6, disc_no = ?7, duration = ?8, size = ?9, mtime = ?10,
                 replay_gain_track = ?11, replay_gain_album = ?12,
                 replay_gain_track_peak = ?16, replay_gain_album_peak = ?17,
                 has_embedded_lyrics = ?18,
                 bpm = CASE WHEN ?13 IS NOT NULL THEN ?13 WHEN tracks.bpm_source = 'analysis' THEN tracks.bpm ELSE NULL END,
                 bpm_source = CASE WHEN ?13 IS NOT NULL THEN 'tag' WHEN tracks.bpm_source = 'analysis' THEN 'analysis' ELSE NULL END,
                 bpm_confidence = CASE WHEN ?13 IS NOT NULL THEN 1.0 WHEN tracks.bpm_source = 'analysis' THEN tracks.bpm_confidence ELSE NULL END",
            )?;
            for (file, t) in &changed {
                upsert.execute(params![
                    file.key,
                    t.title,
                    t.artist,
                    t.album,
                    t.album_artist,
                    t.track_no,
                    t.disc_no,
                    t.duration,
                    file.size,
                    file.mtime,
                    t.replay_gain.and_then(|gain| gain.track_db),
                    t.replay_gain.and_then(|gain| gain.album_db),
                    t.bpm,
                    t.bpm.map(|_| "tag"),
                    t.bpm.map(|_| 1.0f32),
                    t.replay_gain.and_then(|gain| gain.track_peak),
                    t.replay_gain.and_then(|gain| gain.album_peak),
                    t.has_embedded_lyrics
                ])?;
                tx.execute(
                    "INSERT INTO local_song_metadata
                     (track_id, imported_title, imported_artist, imported_album, title_origin)
                     VALUES ((SELECT id FROM tracks WHERE path = ?1), ?2, ?3, ?4, 'import')
                     ON CONFLICT(track_id) DO UPDATE SET imported_title = ?2, imported_artist = ?3, imported_album = ?4",
                    params![file.key, t.title, t.artist, t.album],
                )?;
            }
        }
        let removed = delete_tracks(&tx, &vanished)?;
        tx.commit()?;

        // Persist each scanned root's snapshot tree, upstream's saveLocalLibrarySnapshot after
        // the scan diff lands. Ignored-path lists are user data carried forward untouched.
        let scanned_at = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs() as i64);
        for (root_key, ignored_paths, tree) in &scanned_trees {
            snapshot::save_snapshot(
                &self.conn,
                root_key,
                &snapshot::RootSnapshot { scanned_at, ignored_paths: ignored_paths.clone(), tree: tree.clone() },
            )?;
        }

        let report = ScanReport { updated: changed.len(), removed, total: found.len() };
        tracing::info!(updated = report.updated, removed = report.removed, total = report.total, "library scanned");
        Ok(report)
    }

    /// All tracks, ordered by artist, album, disc, track number and title.
    pub fn tracks(&self) -> Result<Vec<Track>, LibraryError> {
        let mut stmt = self.conn.prepare(&format!("{TRACK_COLUMNS} ORDER BY {TRACK_ORDER}"))?;
        let tracks = stmt.query_map([], map_track)?;
        Ok(tracks.collect::<Result<_, _>>()?)
    }

    /// One track by its row id, or `None` when the library has no such row.
    pub fn track(&self, id: i64) -> Result<Option<Track>, LibraryError> {
        let mut stmt = self.conn.prepare(&format!("{TRACK_COLUMNS} WHERE id = ?1"))?;
        Ok(stmt.query_row([id], map_track).optional()?)
    }

    /// Every local playlist, the liked-songs list first.
    pub fn playlists(&self) -> Result<Vec<Playlist>, LibraryError> {
        playlists::all(&self.conn)
    }

    pub fn create_playlist(&self, name: &str) -> Result<Playlist, LibraryError> {
        playlists::create(&self.conn, name)
    }

    /// Creates a named playlist and commits its ordered local tracks together.
    pub fn save_queue(&mut self, name: &str, tracks: &[i64]) -> Result<(), LibraryError> {
        let tx = self.conn.transaction()?;
        let playlist = playlists::create(&tx, name)?;
        playlists::add(&tx, playlist.id, tracks)?;
        tx.commit()?;
        Ok(())
    }

    /// The liked-songs list, created on first use (`getFavoriteLocalPlaylist`).
    pub fn favorite_playlist(&self) -> Result<Playlist, LibraryError> {
        playlists::favorite(&self.conn)
    }

    /// Appends indexed local tracks not already in the playlist; returns how many were added.
    pub fn add_to_playlist(&self, playlist: i64, tracks: &[i64]) -> Result<usize, LibraryError> {
        playlists::add(&self.conn, playlist, tracks)
    }

    /// Appends cross-source tracks not already in the playlist, keyed exactly like upstream playback entries.
    pub fn add_tracks_to_playlist(
        &self,
        playlist: i64,
        tracks: &[Track],
        from_origin: bool,
    ) -> Result<PlaylistAddResult, LibraryError> {
        playlists::add_tracks(&self.conn, playlist, tracks, from_origin)
    }

    /// Inserts a cross-source track at a specific playlist index, shifting later entries right.
    /// This keeps an imported playlist's original order when entries resolve at different times.
    pub fn insert_track_to_playlist(
        &self,
        playlist: i64,
        track: &Track,
        index: usize,
        from_origin: bool,
    ) -> Result<PlaylistAddResult, LibraryError> {
        playlists::insert_track_at(&self.conn, playlist, track, index, from_origin)
    }

    /// Saves an ordered collection as a Folia playlist, preserving its origin descriptor and full song snapshots.
    pub fn save_collection_as_playlist(
        &mut self,
        name: &str,
        tracks: &[Track],
        origin: Option<PlaylistOrigin>,
    ) -> Result<(Playlist, PlaylistTransferResult), LibraryError> {
        self.save_collection_as_playlist_with_counterparts(name, tracks, origin, &std::collections::HashMap::new())
    }

    /// Saves an ordered collection with playVia counterparts already resolved outside the database
    /// transaction (`saveCollectionAsFoliaPlaylist` upstream).
    pub fn save_collection_as_playlist_with_counterparts(
        &mut self,
        name: &str,
        tracks: &[Track],
        origin: Option<PlaylistOrigin>,
        counterparts: &std::collections::HashMap<String, Track>,
    ) -> Result<(Playlist, PlaylistTransferResult), LibraryError> {
        let (id, result) = {
            let tx = self.conn.transaction()?;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_millis() as i64);
            let mut stored_origin = origin;
            if let Some(origin) = stored_origin.as_mut() {
                origin.saved_at = now;
            }
            let playlist = playlists::create_with_origin(&tx, name, stored_origin.as_ref())?;
            let (entries, result) = playlists::build_transfer_entries(tracks, counterparts, now);
            if entries.is_empty() {
                return Err(LibraryError::NothingToSave { rejected: result.rejected });
            }
            playlists::insert_entries(&tx, playlist.id, &entries)?;
            let id = playlist.id;
            tx.commit()?;
            (id, result)
        };
        let playlist =
            self.playlists()?.into_iter().find(|entry| entry.id == id).ok_or(LibraryError::PlaylistMissing(id))?;
        Ok((playlist, result))
    }

    /// Applies the upstream refresh rule to already fetched origin songs and records `refreshedAt`.
    pub fn refresh_playlist_entries(
        &mut self,
        playlist: i64,
        origin_tracks: &[Track],
    ) -> Result<PlaylistRefreshResult, LibraryError> {
        self.refresh_playlist_entries_with_counterparts(playlist, origin_tracks, &std::collections::HashMap::new())
    }

    /// Applies the upstream refresh rule with playVia counterparts already resolved outside the
    /// database transaction (`refreshFoliaPlaylistFromOrigin`).
    pub fn refresh_playlist_entries_with_counterparts(
        &mut self,
        playlist: i64,
        origin_tracks: &[Track],
        counterparts: &std::collections::HashMap<String, Track>,
    ) -> Result<PlaylistRefreshResult, LibraryError> {
        // Upstream treats an empty origin read as `originEmpty`: nothing, not even `refreshedAt`, is written.
        if origin_tracks.is_empty() {
            return Ok(PlaylistRefreshResult::default());
        }
        let tx = self.conn.transaction()?;
        let current = playlists::entries(&tx, playlist)?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as i64);
        let (next, result) = refresh_entries_with_counterparts(&current, origin_tracks, counterparts, now);
        if next != current {
            playlists::replace_entries(&tx, playlist, &next)?;
        }
        playlists::set_origin_refreshed(&tx, playlist, now)?;
        tx.commit()?;
        Ok(result)
    }

    /// Resolves entries for display and playback: indexed local rows are authoritative, online rows use
    /// their stored snapshots carrying `online` source refs for Omni playback.
    pub fn playlist_tracks(&self, playlist: i64) -> Result<Vec<Track>, LibraryError> {
        let mut tracks = Vec::new();
        for entry in playlists::entries(&self.conn, playlist)? {
            if let Some(id) = entry.track_id {
                if let Some(track) = self.track(id)? {
                    tracks.push(track);
                }
            } else if entry.provider.is_some() && entry.online_id.is_some() {
                tracks.push(entry.track);
            }
        }
        Ok(tracks)
    }

    pub fn remove_from_playlist(&self, playlist: i64, tracks: &[i64]) -> Result<usize, LibraryError> {
        playlists::remove(&self.conn, playlist, tracks)
    }

    /// Removes entries by durable playback key, including cross-source online rows.
    pub fn remove_playlist_entry_keys(&self, playlist: i64, keys: &[String]) -> Result<usize, LibraryError> {
        playlists::remove_keys(&self.conn, playlist, keys)
    }

    /// `isLocalSongLiked`.
    pub fn is_favorite(&self, track: i64) -> Result<bool, LibraryError> {
        playlists::is_favorite(&self.conn, track)
    }

    /// `setLocalSongFavorite`.
    pub fn set_favorite(&self, track: i64, favorite: bool) -> Result<(), LibraryError> {
        playlists::set_favorite(&self.conn, track, favorite)
    }

    /// Renames a playlist (`renamePlaylist`); the liked-songs list refuses and reports `false`.
    pub fn rename_playlist(&self, playlist: i64, name: &str) -> Result<bool, LibraryError> {
        playlists::rename(&self.conn, playlist, name)
    }

    /// Moves the entry at `from` to `to` inside the playlist order (`reorderPlaylist`).
    pub fn move_playlist_song(&self, playlist: i64, from: usize, to: usize) -> Result<bool, LibraryError> {
        playlists::move_song(&self.conn, playlist, from, to)
    }

    pub fn delete_playlist(&self, playlist: i64) -> Result<(), LibraryError> {
        playlists::delete(&self.conn, playlist)
    }

    /// One track whose file still needs a tempo measurement. Rows with a BPM tag are never candidates.
    pub fn tempo_candidate(&self) -> Result<Option<TempoCandidate>, LibraryError> {
        self.conn
            .query_row("SELECT id, path FROM tracks WHERE bpm IS NULL ORDER BY id LIMIT 1", [], |row| {
                Ok(TempoCandidate { id: row.get(0)?, path: PathBuf::from(row.get::<_, String>(1)?) })
            })
            .optional()
            .map_err(LibraryError::Db)
    }

    /// Saves a measured tempo; zero means audio was inspected but no steady beat was found.
    /// Embedded tags always win over a measurement racing a rescan.
    pub fn record_measured_tempo(&self, id: i64, bpm: f64, confidence: f64) -> Result<bool, LibraryError> {
        let bpm = if bpm.is_finite() { bpm.clamp(0.0, 999.0) } else { 0.0 };
        let confidence = if confidence.is_finite() { confidence.clamp(0.0, 1.0) } else { 0.0 };
        let changed = self.conn.execute(
            "UPDATE tracks SET bpm = ?2, bpm_source = 'analysis', bpm_confidence = ?3
             WHERE id = ?1 AND (bpm_source IS NULL OR bpm_source != 'tag')",
            params![id, bpm, confidence],
        )?;
        Ok(changed > 0)
    }

    /// Finds audio files under the scanned roots while building each root's snapshot tree,
    /// upstream's scan-time traversal: ignored folders are not descended into, so their songs
    /// leave the library through the scan's vanished-track cleanup, and every folder — empty
    /// ones included — is recorded for the directory tree panel. Returns the files plus, per
    /// scanned root, its path key, persisted ignored paths, and fresh tree.
    fn find_files(
        &self,
        scope: Option<&Path>,
        report: &impl Fn(ScanProgress),
    ) -> Result<(Vec<FoundFile>, Vec<(String, Vec<String>, snapshot::SnapshotNode)>), LibraryError> {
        let mut seen = HashSet::new();
        let mut files = Vec::new();
        let mut trees = Vec::new();
        for folder in self.folders()?.into_iter().filter(|folder| scope.is_none_or(|root| folder == root)) {
            let root_key = utf8(&folder)?.to_string();
            let ignored = snapshot::load_snapshot(&self.conn, &root_key)?
                .map(|snap| snap.ignored_paths)
                .unwrap_or_default();
            let walk = snapshot::walk_root(&folder, &snapshot::root_folder_name(&folder), &ignored);
            trees.push((root_key, ignored, walk.tree));
            for path in walk.audio_paths {
                let Some(key) = path.to_str().map(str::to_owned) else {
                    tracing::warn!(path = %path.display(), "skipping non UTF-8 path");
                    continue;
                };
                let Ok(meta) = path.metadata() else { continue };
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |since| since.as_secs() as i64);
                if seen.insert(key.clone()) {
                    files.push(FoundFile { path: path.clone(), key, size: meta.len() as i64, mtime });
                    report(ScanProgress { path, index: files.len(), total: None, step: ScanStep::Found });
                }
            }
        }
        Ok((files, trees))
    }
}

pub(crate) const TRACK_COLUMNS: &str =
    "SELECT id, path, title, artist, album, album_artist, track_no, disc_no, duration,
     replay_gain_track, replay_gain_album, bpm, cover_url, mtime, replay_gain_track_peak, replay_gain_album_peak,
     has_embedded_lyrics
     FROM tracks";
const TRACK_ORDER: &str = "COALESCE(album_artist, artist) COLLATE NOCASE, album COLLATE NOCASE,
     disc_no, track_no, title COLLATE NOCASE";

pub(crate) fn map_track(row: &rusqlite::Row<'_>) -> rusqlite::Result<Track> {
    let track_gain: Option<f32> = row.get(9)?;
    let album_gain: Option<f32> = row.get(10)?;
    let bpm: Option<f32> = row.get(11)?;
    Ok(Track {
        id: row.get(0)?,
        path: PathBuf::from(row.get::<_, String>(1)?),
        title: row.get(2)?,
        artist: row.get(3)?,
        album: row.get(4)?,
        album_artist: row.get(5)?,
        track_no: row.get(6)?,
        disc_no: row.get(7)?,
        duration: row.get(8)?,
        replay_gain: (track_gain.is_some() || album_gain.is_some()).then_some(folia_core::ReplayGain {
            track_db: track_gain,
            album_db: album_gain,
            track_peak: row.get(14)?,
            album_peak: row.get(15)?,
        }),
        bpm: bpm.filter(|value| value.is_finite() && *value > 0.0),
        cover_url: row.get(12)?,
        mtime: row.get(13)?,
        has_embedded_lyrics: row.get(16)?,
        ..Track::default()
    })
}

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| AUDIO_EXTENSIONS.iter().any(|known| known.eq_ignore_ascii_case(ext)))
}

fn delete_tracks(tx: &Transaction<'_>, paths: &[String]) -> Result<usize, LibraryError> {
    let mut removed = 0;
    let mut ids = Vec::new();
    {
        let mut id_of = tx.prepare("SELECT id FROM tracks WHERE path = ?1")?;
        let mut delete = tx.prepare("DELETE FROM tracks WHERE path = ?1")?;
        for path in paths {
            match id_of.query_row([path], |row| row.get::<_, i64>(0)).optional()? {
                Some(id) => ids.push(id),
                None => continue,
            }
            removed += delete.execute([path])?;
        }
    }
    metadata::forget_tracks(tx, &ids)?;
    playlists::forget_tracks(tx, &ids)?;
    Ok(removed)
}

fn query_strings(conn: &Connection, sql: &str) -> Result<Vec<String>, rusqlite::Error> {
    let mut stmt = conn.prepare(sql)?;
    stmt.query_map([], |row| row.get(0))?.collect()
}

fn utf8(path: &Path) -> Result<&str, LibraryError> {
    path.to_str().ok_or_else(|| LibraryError::NonUtf8Path(path.to_owned()))
}

pub use song_notes::{
    SONG_NOTE_MAX_COMMENTS, SONG_NOTE_MAX_TAG_LENGTH, SONG_NOTE_MAX_TAGS, SONG_NOTE_MAX_TEXT, SongNoteComment,
    SongNoteDetail, SongNoteRow, SongNoteTag, SongNoteWriteError, SongNotes, format_note_at, keepable_comment,
    normalize_comment_at, normalize_comment_text, normalize_tag_name, tag_key_of,
};

#[cfg(test)]
mod scan_snapshot_tests {
    use super::*;

    /// End-to-end, upstream's scan → snapshot → ignore lifecycle: scanning persists the folder
    /// tree (empty folders included), ignoring a folder empties it in the snapshot and drops its
    /// songs on the next scan through vanished-track cleanup, clearing brings them back.
    #[test]
    fn scan_persists_snapshot_and_ignore_filters_next_scan() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Music");
        std::fs::create_dir_all(root.join("rock")).unwrap();
        std::fs::create_dir_all(root.join("empty")).unwrap();
        std::fs::write(root.join("top.mp3"), b"not-really-audio").unwrap();
        std::fs::write(root.join("rock/deep.mp3"), b"not-really-audio").unwrap();
        let db = temp.path().join("library.db");
        let mut library = Library::open(&db).unwrap();
        library.add_folder(&root).unwrap();
        library.scan().unwrap();

        let snaps = library.snapshots().unwrap();
        assert_eq!(snaps.len(), 1);
        let (root_key, snap) = &snaps[0];
        assert_eq!(root_key, &root.to_string_lossy().to_string());
        assert!(snap.scanned_at > 0);
        let names: Vec<&str> = snap.tree.children.iter().map(|n| n.name.as_str()).collect();
        assert!(names.contains(&"rock"), "scanned folders recorded: {names:?}");
        assert!(names.contains(&"empty"), "empty folders recorded: {names:?}");
        let track_count = library.tracks().unwrap().len();
        assert_eq!(track_count, 2);

        // Ignoring rock: snapshot marks the node empty immediately, the next scan drops its song.
        let rock_path = format!("{}/rock", snapshot::root_folder_name(&root));
        assert!(library.set_folder_ignored(&rock_path, true).unwrap());
        let snap = library.snapshots().unwrap().pop().unwrap().1;
        let rock = snap.tree.children.iter().find(|n| n.name == "rock").unwrap();
        assert!(rock.ignored && rock.children.is_empty());
        assert_eq!(snap.ignored_paths, vec![rock_path.clone()]);
        library.scan().unwrap();
        assert_eq!(library.tracks().unwrap().len(), 1, "ignored subtree songs vanish");
        // The ignored node survives the rescan as an empty entry.
        let snap = library.snapshots().unwrap().pop().unwrap().1;
        let rock = snap.tree.children.iter().find(|n| n.name == "rock").unwrap();
        assert!(rock.ignored, "ignored marker persists across scans");

        // Clearing re-includes the folder on the next scan.
        assert!(library.set_folder_ignored(&rock_path, false).unwrap());
        library.scan().unwrap();
        assert_eq!(library.tracks().unwrap().len(), 2, "cleared folder rescans its songs");
        let snap = library.snapshots().unwrap().pop().unwrap().1;
        let rock = snap.tree.children.iter().find(|n| n.name == "rock").unwrap();
        assert!(!rock.ignored);
    }
}
