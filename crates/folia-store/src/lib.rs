// Settings persistence: each domain is one versioned TOML file in the config directory.

mod ai;
mod cache_move;
mod content;
pub use cache_move::{CacheLease, CacheMigration, CacheMoveResult};
pub use content::ContentSettings;
pub use song_notes::{
    SongNoteRow, SongNoteSnapshot, SongNoteTag, SongNoteTagGroup, SongNoteWriteError, SongNotes, UNTAGGED_GROUP_KEY,
    build_song_note_tag_groups,
};
mod storage;
pub use storage::StorageSettings;
mod appearance;
mod audio;
mod desktop;
mod developer;
mod file_log;
mod general;
mod graphics;
mod hidden;
mod hifi;
mod home;
mod interaction;
mod lattice;
mod listening;
mod log_file;
mod lyric_offsets;
mod local_library;
mod lyrics;
mod memory;
mod mods;
mod navidrome;
mod network;
mod obs;
mod palette;
mod playback;
mod playback_session;
mod player;
mod ponder;
mod ratings;
mod recent_plays;
mod remote;
mod runtime_log;
mod scene;
mod scratchpad;
mod search;
mod settings_anchor;
mod settings_anchor_registry;
mod settings_modal;
mod smart_beat;
mod smart_playlist;
mod song_notes;
mod sources;
mod stage;
mod status_message;
mod tempo;
mod theme;
mod visualizer;

pub use ai::{AiProtocol, AiSettings, SongThemeSettings, ThemeGenerationSource};
pub use appearance::{
    AppearanceSettings, FontSettings, LibraryWallSeamDirection, FontStyle, FrameRate, RowSource, SubtitleContentMode, SubtitleLayout,
    SubtitleSettings, ThemeMode, WallAppearance, WallLook,
};
pub use audio::{AudioOutputMode, AudioSettings, CrossfeedStrength, ReplayGainMode, TransitionMode};
pub use desktop::{DesktopSettings, HotkeyBindings, SavedWindowPlacement, TitlebarSide, WallpaperDisplayBounds, WallpaperDisplayChoice};
pub use developer::{DeveloperSettings, LogMode, clamp_interval_ms};
pub use file_log::FileLog;
pub use general::{GeneralSettings, HomeTab, HomeTabsVisibility};
pub use graphics::{GpuPreference, GraphicsSettings, MotionSettings, MotionSurface};
pub use hidden::HiddenCollections;
pub use hifi::{HifiDsdMode, HifiSettings};
pub use home::{
    GridCardStyle, GridViewSettings, HomeSettings, LibrarySuite, ScratchpadHandleStyle, ScratchpadSettings,
    clamp_grid_view_min_card_opacity, clamp_grid_view_min_card_scale,
};
pub use interaction::{GridSlideTarget, InteractionSettings};
pub use lattice::{LatticeSettings, WallForm};
pub use listening::{
    ListenEvent, ListenSession, ListenTrack, ListeningHistory, MAX_PLAYS, MIN_PLAY_MS, SHORT_TRACK_MS, STREAM_MS,
    StatsAlbum, StatsArtist, StatsPeriod, StatsPlay, StatsSummary, StatsTrack, counts_as_stream,
};
pub use log_file::{LOG_ENTRIES, LOG_LINES, LogFile};
pub use lyric_offsets::{LyricOffset, LyricOffsets, lyric_offset_key};
pub use local_library::LocalLibrarySettings;
pub use lyrics::{LocalLyricFormat, LocalLyricsPriority, LyricsSettings};
pub use memory::{MEMORY_HISTORY, MemoryHistory, MemoryMonitor, MemorySample};
pub use mods::{ModDigestRecord, ModSwitchRecord, ModTrustRecord, ModsSettings};
pub use navidrome::NavidromeSettings;
pub use network::{
    NetworkSettings, ProxyMode, SystemProxyConfig, active_network, apply_active_proxy, install_active_network,
    parse_windows_proxy, system_proxy_settings, valid_proxy_url,
};
pub use obs::{DEFAULT_OBS_BROWSER_SOURCE_PORT, ObsSettings};
pub use palette::{CommandUse, PaletteUsage};
pub use playback::{PlaybackEntryView, PlaybackSettings, QueueAddBehavior};
pub use playback_session::{FmSession, PlaybackSession};
pub use player::{
    BOTTOM_BAR_BASE, ChromeVisibilityMode, PlayerSettings, bottom_bar_max_offset, clamp_bottom_bar_offset,
};
pub use ponder::{PonderHintVisibility, PonderSettings};
pub use ratings::{MAX_STARS, MIN_STARS, TrackRating, TrackRatings, rating_key};
pub use recent_plays::{LOCAL_SCOPE, RecentPlayEntry, RecentPlays};
pub use remote::{RemoteAppearance, RemoteBackground, RemoteChrome, RemoteSettings, RemoteSource};
pub use runtime_log::{LogLine, RuntimeLog, clock, error_chain, iso};
pub use scene::{SceneOptions, SceneSettings};
pub use scratchpad::{
    SCRATCHPAD_CAPACITY, ScratchpadAddResult, ScratchpadEntries, ScratchpadEntry, ScratchpadGroupRef, append_entries,
    group_entries, move_within_group, scratchpad_group_key, track_key,
};
pub use search::{
    SEARCH_HISTORY_LIMIT, SEARCH_HISTORY_MAX_QUERY_LENGTH, SearchSettings, normalize_history_query, sanitize_history,
    with_history_query, without_history_query,
};
pub use settings_anchor_registry::{DOCUMENT_POSITION_FOLLOWING,SettingsAnchorEntry,SettingsAnchorRegistry};
pub use settings_anchor::{SETTINGS_ANCHOR_SECTIONS, settings_anchor_subview};
pub use settings_modal::{
    DEFAULT_PINNED_COMMAND_IDS, GUIDE_STORAGE_KEY, PINNED_STORAGE_KEY, SettingsAnchorRequest, SettingsModalDeps,
    SettingsModalState, SettingsModalStore, SettingsModalStoreState, default_pinned_commands,
    normalize_pinned_commands, parse_pinned_commands,
};
pub use smart_beat::{
    BeatEffectSetting, DIORAMA_RIPPLE, HANABI_BEAT_BURSTS, HANABI_BEAT_PULSE, MACHI_DRUM_RIPPLE, MACHI_NEON_PULSE,
    MACHI_SCREEN_FLASH, METAPHOR_ANNIHILATION, NEBBIA_AQUA_BEAT, NEBBIA_DRIZZLE_RIDE, PENDOLO_DRUMHEAD, SMART_BEAT_KEY,
    SONNET_LENS_TEAR, SmartBeatMode, SmartBeatSettings, TEMPERA_INK_FLASH, TUNE_ACTOR_BEAT,
};
pub use smart_playlist::{
    ASSUMED_TRACK_MS, EvalContext, Evaluation, LimitKind, MAX_LIMIT_MINUTES, MAX_LIMIT_SONGS, MAX_RULES, Rule,
    RuleField, RuleGroup, RuleOp, RuleTrack, RuleType, SmartDefinition, SmartPlaylist, SmartPlaylists, SortKey,
    TrackPlayStats, aggregate_listening, default_op as smart_default_op, evaluate as evaluate_smart,
    fold as smart_fold, matches as smart_matches, ops_for as smart_ops_for, stats_key, valid as smart_rule_valid,
};
pub use sources::{CustomSource, SourceMetadata, SourcePlatform, SourceSettings};
pub use stage::{CardPosition, PlayerCapTimeBasis, StageSettings, TrackPillMode, WebObsThemeMode};
pub use status_message::{
    MAX_TOASTS, STATUS_LOADING_DELAY_MS, StatusCountdown, StatusMessage, StatusMessageSnapshot, StatusMessageStore,
    StatusQuote, StatusToastEntry,
};
pub use tempo::{OnlineTempo, OnlineTempos};
pub use theme::{DualTheme, StoredTheme, ThemeSettings, ThemeSource};
pub use visualizer::VisualizerSettings;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use directories::ProjectDirs;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const VERSION_KEY: &str = "schema_version";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("no app directories are available on this system")]
    NoAppDirs,
    #[error("cannot access {path}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("cannot parse {path}")]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("cannot serialize {file}")]
    Serialize {
        file: &'static str,
        #[source]
        source: toml::ser::Error,
    },
    #[error("{file} has schema version {found}, expected {expected}")]
    SchemaVersion { file: &'static str, found: u32, expected: u32 },
}

/// A group of settings stored in its own file; bump `SCHEMA_VERSION` whenever the layout changes.
pub trait Domain: Serialize + DeserializeOwned + Default {
    const FILE: &'static str;
    const SCHEMA_VERSION: u32;
}

#[derive(Deserialize)]
struct Header {
    schema_version: Option<u32>,
}

static SAVE_SEQUENCE: AtomicU32 = AtomicU32::new(0);
static BACKUP_SEQUENCE: AtomicU32 = AtomicU32::new(0);

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

fn temporary_path(path: &Path) -> PathBuf {
    let sequence = SAVE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    suffixed(path, &format!(".tmp-{}-{sequence}", std::process::id()))
}

fn backup_path(path: &Path) -> PathBuf {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_nanos()).unwrap_or(0);
    let sequence = BACKUP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    suffixed(path, &format!(".bak-{stamp}-{sequence}"))
}

fn backup_unreadable(path: &Path) -> io::Result<PathBuf> {
    let backup = backup_path(path);
    fs::rename(path, &backup)?;
    Ok(backup)
}

#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

/// Platform directories of one app name: settings, data such as databases, and caches.
#[derive(Debug, Clone)]
pub struct AppDirs {
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
}

impl AppDirs {
    pub fn new(app_name: &str) -> Result<Self, StoreError> {
        // Isolated verification profile: FOLIA_HOME redirects config/data/cache to one
        // directory in every build (used by the perf bench, packaged smoke tests and
        // tools/e2e/behavior-e2e.ps1).
        if let Ok(home) = std::env::var("FOLIA_HOME") {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                let home = std::path::PathBuf::from(trimmed);
                return Ok(Self { config: home.join("config"), data: home.join("data"), cache: home.join("cache") });
            }
        }
        // Debug verification sometimes needs two live instances on one machine (the laptop relay
        // is shared between work streams). A compact profile suffix keeps their config, data and
        // cache roots disjoint; release builds ignore the variable and keep upstream's one profile.
        let profiled;
        let app_name = if cfg!(debug_assertions) {
            profiled = std::env::var("FOLIA_PROFILE").ok().and_then(|value| {
                let clean: String = value.chars().filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_').take(32).collect();
                (!clean.is_empty()).then(|| format!("{app_name}-{clean}"))
            });
            profiled.as_deref().unwrap_or(app_name)
        } else {
            app_name
        };
        let dirs = ProjectDirs::from("", "", app_name).ok_or(StoreError::NoAppDirs)?;
        Ok(Self { config: dirs.config_dir().into(), data: dirs.data_dir().into(), cache: dirs.cache_dir().into() })
    }
}

impl Store {
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Reads a domain; an unreadable file is preserved aside, logged, and replaced by the defaults.
    pub fn load_or_default<T: Domain>(&self) -> T {
        self.load().unwrap_or_else(|err| {
            let backup = match backup_unreadable(&self.dir.join(T::FILE)) {
                Ok(backup) => Some(backup),
                Err(backup_error) => {
                    tracing::warn!(
                        file = T::FILE,
                        error = &backup_error as &dyn std::error::Error,
                        "unreadable settings could not be preserved"
                    );
                    None
                }
            };
            if let Some(backup) = backup {
                tracing::warn!(
                    file = T::FILE,
                    error = &err as &dyn std::error::Error,
                    backup = %backup.display(),
                    "settings unreadable, using defaults"
                );
            } else {
                tracing::warn!(
                    file = T::FILE,
                    error = &err as &dyn std::error::Error,
                    "settings unreadable, using defaults"
                );
            }
            T::default()
        })
    }

    /// Reads a domain, returning its default when the file does not exist yet.
    pub fn load<T: Domain>(&self) -> Result<T, StoreError> {
        let path = self.dir.join(T::FILE);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(T::default()),
            Err(source) => return Err(StoreError::Io { path, source }),
        };

        let parse_err = |source| StoreError::Parse { path: path.clone(), source };
        let found = toml::from_str::<Header>(&text).map_err(parse_err)?.schema_version.unwrap_or(0);
        if found != T::SCHEMA_VERSION {
            return Err(StoreError::SchemaVersion { file: T::FILE, found, expected: T::SCHEMA_VERSION });
        }
        toml::from_str(&text).map_err(parse_err)
    }

    /// Writes a domain atomically through a temporary file.
    pub fn save<T: Domain>(&self, value: &T) -> Result<(), StoreError> {
        let body = toml::to_string(value).map_err(|source| StoreError::Serialize { file: T::FILE, source })?;
        let text = format!("{VERSION_KEY} = {}\n{body}", T::SCHEMA_VERSION);

        let path = self.dir.join(T::FILE);
        let tmp = temporary_path(&path);
        let io_err = |source| StoreError::Io { path: path.clone(), source };
        fs::create_dir_all(&self.dir).map_err(io_err)?;
        fs::write(&tmp, text).map_err(io_err)?;
        fs::rename(&tmp, &path).map_err(io_err)
    }
}
