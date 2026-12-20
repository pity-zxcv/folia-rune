//! Electron Folia profile importer.
//!
//! The core is pure and testable: [`read_profile`] reads a profile directory without modifying
//! it and returns real [`folia_store`] config structs, a library plan, validated provider sessions
//! and a report. [`apply_import`] writes those values into the Rust profile, a library database
//! and (for sessions) a [`SessionSink`], then writes a once-only marker file.
//!
//! The importer never writes to the Electron profile and never puts a secret or a setting value
//! into the report.

pub mod library;
pub mod mapping;
pub mod report;
pub mod sessions;
pub mod settings;
pub mod storage;
pub mod deferred;
mod main_config;
mod renderer;
mod safestorage;

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::deferred::{
    resolve_pending_settings, DeferredInput, DeferredPlaylists, DeferredState, LocalMatcher, MarkerFile,
    PendingLocalSong,
};
use crate::library::{apply_library, read_library, LibraryImport};
use crate::report::{ImportReport, ReportEntry};
use crate::sessions::{apply_sessions, ImportedSession, KeyringSessionSink, SessionSink};
use crate::settings::ImportedSettings;

pub use deferred::{DeferredOutcome, PendingImportEntry, PendingImportSummary};

/// Marker written in the Rust config directory after a completed import.
pub const MARKER_FILE: &str = "electron-import.json";

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("Electron profile directory not found: {0}")]
    ProfileNotFound(PathBuf),
    #[error("cannot write Rust config: {0}")]
    ConfigWrite(String),
    #[error("cannot open or write the Rust library database: {0}")]
    Library(String),
    #[error("cannot write import marker {path}: {source}")]
    MarkerIo {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

#[derive(Debug, Clone)]
pub struct ImportOptions {
    /// Optional explicit mapping from an Electron root folder name (`LocalSong.folderName`'s
    /// first path segment or the saved handle name) to the folder's absolute path on this
    /// machine. Electron's File System Access handles do not expose absolute paths, so this is
    /// the only automatic way to recreate watched folders for current Electron profiles. The
    /// CLI accepts `--electron-root <name>=<absolute-path>` for this.
    pub root_folders: BTreeMap<String, PathBuf>,
    /// Extra directories searched (after known user folders) for an Electron root folder name
    /// when auto-discovering a watched folder. Each candidate `base/<root-name>` is accepted only
    /// when at least one persisted relative song path exists beneath it.
    pub root_search_dirs: Vec<PathBuf>,
    /// Whether `apply_import` may scan newly added roots to index tracks and match local
    /// playlist entries. Defaults to true.
    pub scan_library: bool,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self { root_folders: BTreeMap::new(), root_search_dirs: Vec::new(), scan_library: true }
    }
}

impl ImportOptions {
    pub fn with_scan(mut self, scan: bool) -> Self {
        self.scan_library = scan;
        self
    }
}

pub struct ProfileImport {
    pub source: PathBuf,
    pub settings: ImportedSettings,
    pub library: LibraryImport,
    pub sessions: Vec<ImportedSession>,
    pub deferred: DeferredInput,
    pub report: ImportReport,
    pub scan_library: bool,
}

impl Clone for ProfileImport {
    fn clone(&self) -> Self {
        Self {
            source: self.source.clone(),
            settings: self.settings.clone(),
            library: self.library.clone(),
            sessions: self.sessions.clone(),
            deferred: self.deferred.clone(),
            report: self.report.clone(),
            scan_library: self.scan_library,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyMode {
    /// Called by the app on a fresh Rust profile; refuses to clobber an existing Rust config.
    FirstLaunch,
    /// Explicit CLI request (`--import-electron-profile`): still once-only via the marker, but
    /// allowed to write into an existing Rust config directory.
    Cli,
}

#[derive(Debug)]
pub struct ApplyOutcome {
    pub report: ImportReport,
    pub marker_written: bool,
    pub skipped_by_marker: bool,
    pub skipped_by_existing_config: bool,
}

pub fn default_electron_profile_dir() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|dirs| dirs.config_dir().join("Folia"))
}

/// Whether a directory looks like an Electron Folia profile (rather than an unrelated empty
/// `%APPDATA%\Folia` folder). Used to avoid treating an empty folder as a profile on first launch.
pub fn looks_like_electron_profile(profile_dir: &Path) -> bool {
    profile_dir.join("config.json").is_file()
        || profile_dir.join("mod-system.json").is_file()
        || profile_dir.join("Local Storage").is_dir()
        || profile_dir.join("IndexedDB").is_dir()
}

pub fn config_dir_has_toml(config_dir: &Path) -> bool {
    match fs::read_dir(config_dir) {
        Ok(entries) => entries
            .flatten()
            .any(|entry| entry.path().extension().is_some_and(|extension| extension == "toml")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(_) => false,
    }
}

fn profile_file(profile_dir: &Path, name: &str, report: &mut ImportReport) -> Option<serde_json::Value> {
    let path = profile_dir.join(name);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => {
            report.skipped(name, name, format!("cannot read file: {error}"));
            return None;
        }
    };
    match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(value) => Some(value),
        Err(_) => {
            report.skipped(name, name, "file is not valid JSON");
            None
        }
    }
}

/// Read an Electron profile directory without modifying it.
pub fn read_profile(profile_dir: &Path, options: &ImportOptions) -> Result<ProfileImport, ImportError> {
    if !profile_dir.is_dir() {
        return Err(ImportError::ProfileNotFound(profile_dir.to_path_buf()));
    }
    let mut report = ImportReport::default();
    let mut settings = ImportedSettings::default();
    let mut sessions: Vec<ImportedSession> = Vec::new();
    let mut deferred = DeferredInput::default();
    let safe_storage = safestorage::SafeStorage::load(profile_dir);

    // Renderer localStorage first, so main-process values can override mirrored desktop keys.
    if let Some(mut snapshot) = storage::read_local_storage(profile_dir, &mut report) {
        let _origin = &snapshot.origin;
        renderer::map_local_storage(&mut snapshot.values, &mut settings, &mut sessions, &mut deferred, &mut report);
    }

    if let Some(value) = profile_file(profile_dir, "config.json", &mut report) {
        main_config::map_main_config(&value, &safe_storage, &mut settings, &mut sessions, &mut report);
    }
    if let Some(value) = profile_file(profile_dir, "mod-system.json", &mut report) {
        main_config::map_mod_system(&value, &mut settings, &mut report);
    }

    let idb = storage::read_indexeddb(profile_dir, &mut report);
    let library = read_library(&idb, options, &mut deferred.online_providers, &mut report);

    report.sort();
    Ok(ProfileImport {
        source: profile_dir.to_path_buf(),
        settings,
        library,
        sessions,
        deferred,
        report,
        scan_library: options.scan_library,
    })
}

fn skipped_outcome(report: ImportReport, skipped_by_marker: bool, skipped_by_existing_config: bool) -> ApplyOutcome {
    ApplyOutcome { report, marker_written: false, skipped_by_marker, skipped_by_existing_config }
}

/// Apply a profile import. Writes config domains, the library plan and validated sessions, then
/// writes the marker. If the marker already exists the call is a no-op (idempotent). In
/// [`ApplyMode::FirstLaunch`] an existing Rust TOML config also makes it a no-op.
pub fn apply_import(
    mut import: ProfileImport,
    config_dir: &Path,
    data_dir: &Path,
    marker_path: &Path,
    sink: &dyn SessionSink,
    mode: ApplyMode,
) -> Result<ApplyOutcome, ImportError> {
    if marker_path.exists() {
        let mut report = import.report;
        report.skipped("marker", MARKER_FILE, "already imported; marker exists");
        report.sort();
        return Ok(skipped_outcome(report, true, false));
    }
    if mode == ApplyMode::FirstLaunch && config_dir_has_toml(config_dir) {
        let mut report = import.report;
        report.skipped("marker", MARKER_FILE, "Rust config already exists; first-launch import skipped");
        report.sort();
        return Ok(skipped_outcome(report, false, true));
    }

    let mut pending = DeferredState {
        local_songs: import.library.local_songs.values().map(PendingLocalSong::from).collect(),
        lyric_offsets: import.deferred.lyric_offsets.clone(),
        recent_plays: import.deferred.recent_plays.clone(),
        scratchpad: import.deferred.scratchpad.clone(),
        playlists: DeferredPlaylists::default(),
    };
    let empty_tracks: Vec<folia_core::Track> = Vec::new();
    let tracks = match apply_library(&import.library, data_dir, import.scan_library, &mut import.report) {
        Ok(applied) => {
            pending.playlists = applied.pending_playlists;
            applied.tracks
        }
        Err(error) => {
            import
                .report
                .skipped("library.db", "library.db", format!("library database unavailable: {error}"));
            empty_tracks
        }
    };
    let matcher = LocalMatcher::new(pending.local_songs.clone(), &tracks);
    let _ = resolve_pending_settings(
        &mut pending,
        &matcher,
        &import.deferred.online_providers,
        &mut import.settings.lyric_offsets,
        &mut import.settings.recent_plays,
        &mut import.settings.scratchpad,
        &mut import.report,
        "deferred",
    );
    if !pending.is_empty() {
        import.report.skipped(
            "deferred",
            "pending",
            format!("{} item(s) queued in the import marker for post-scan matching", pending.item_count()),
        );
    }

    let store = folia_store::Store::at(config_dir);
    import.settings.save(&store).map_err(|error| ImportError::ConfigWrite(error.to_string()))?;
    apply_sessions(&import.sessions, sink, &mut import.report);
    import.report.sort();
    let marker = MarkerFile::new(import.report.imported_count(), import.report.skipped_count(), Some(pending));
    crate::deferred::write_marker(marker_path, &marker)?;

    Ok(ApplyOutcome { report: import.report, marker_written: true, skipped_by_marker: false, skipped_by_existing_config: false })
}

/// Convenience wrapper: marker check, read and apply.
pub fn import_profile(
    profile_dir: &Path,
    config_dir: &Path,
    data_dir: &Path,
    options: ImportOptions,
    sink: &dyn SessionSink,
    mode: ApplyMode,
) -> Result<ApplyOutcome, ImportError> {
    let marker_path = config_dir.join(MARKER_FILE);
    if marker_path.exists() {
        let mut report = ImportReport::default();
        report.skipped("marker", MARKER_FILE, "already imported; marker exists");
        return Ok(skipped_outcome(report, true, false));
    }
    if mode == ApplyMode::FirstLaunch && config_dir_has_toml(config_dir) {
        let mut report = ImportReport::default();
        report.skipped("marker", MARKER_FILE, "Rust config already exists; first-launch import skipped");
        return Ok(skipped_outcome(report, false, true));
    }
    let import = read_profile(profile_dir, &options)?;
    apply_import(import, config_dir, data_dir, &marker_path, sink, mode)
}

/// The first-launch hook used by the rune app. Never fails the app launch: the caller logs errors.
pub fn import_first_launch(
    profile_dir: &Path,
    config_dir: &Path,
    data_dir: &Path,
    keyring_service: &str,
) -> Result<ApplyOutcome, ImportError> {
    let sink = KeyringSessionSink::new(keyring_service);
    import_first_launch_with_sink(profile_dir, config_dir, data_dir, &sink)
}

/// First-launch import with an explicit session sink (tests and embedders that supply their own
/// keyring-compatible sink). Applies the same recognisable-profile guard and first-launch mode.
pub fn import_first_launch_with_sink(
    profile_dir: &Path,
    config_dir: &Path,
    data_dir: &Path,
    sink: &dyn SessionSink,
) -> Result<ApplyOutcome, ImportError> {
    if !looks_like_electron_profile(profile_dir) {
        let mut report = ImportReport::default();
        report.skipped("profile", "electron-profile", "directory does not contain Electron Folia profile data");
        return Ok(skipped_outcome(report, false, false));
    }
    import_profile(
        profile_dir,
        config_dir,
        data_dir,
        ImportOptions { root_folders: BTreeMap::new(), root_search_dirs: Vec::new(), scan_library: true },
        sink,
        ApplyMode::FirstLaunch,
    )
}

/// The CLI (`--import-electron-profile`) path.
pub fn import_cli(
    profile_dir: &Path,
    config_dir: &Path,
    data_dir: &Path,
    root_folders: BTreeMap<String, PathBuf>,
    keyring_service: &str,
) -> Result<ApplyOutcome, ImportError> {
    let sink = KeyringSessionSink::new(keyring_service);
    import_profile(
        profile_dir,
        config_dir,
        data_dir,
        ImportOptions { root_folders, root_search_dirs: Vec::new(), scan_library: true },
        &sink,
        ApplyMode::Cli,
    )
}

/// A helper for callers that want the marker skip entry without running an import.
pub fn marker_skip_report(marker_exists: bool) -> ImportReport {
    let mut report = ImportReport::default();
    if marker_exists {
        report.entries.push(ReportEntry::skipped("marker", MARKER_FILE, "already imported; marker exists"));
    }
    report
}

/// Run the deferred post-scan matching pass against the marker in `config_dir` and the library in
/// `data_dir/library.db`. Call after a library scan; missing/cleared marker state is a no-op.
pub fn apply_deferred_import(config_dir: &Path, data_dir: &Path) -> Result<DeferredOutcome, ImportError> {
    crate::deferred::run_deferred_import(config_dir, data_dir)
}

/// Debug/UI API: list unresolved pending entries held in the marker and the expiry policy.
pub fn pending_import_summary(config_dir: &Path) -> PendingImportSummary {
    crate::deferred::pending_import_summary(config_dir)
}
