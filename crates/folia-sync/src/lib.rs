//! User-hosted sync protocol support.
//!
//! This crate ports the sync server's client-side contracts and defensive parsing. The server is
//! user-hosted; nothing here depends on Electron or a Cognition-hosted service.

mod archive;
mod client;
mod config;
mod coordinator;
mod date;
mod file_store;
mod fingerprint;
mod merkle;
mod registry;
mod repository;
mod repository_io;
mod schema;
mod settings_snapshot;
mod sync_config;
mod theme;
mod types;

pub use archive::{ARCHIVE_KIND, SyncArchiveError, create_sync_library_zip, read_sync_library_zip};
pub use client::{SyncClient, SyncClientError, ThemeListPage};
pub use config::{is_sync_configured, normalize_config, normalized_config_for_storage};
pub use coordinator::{
    SyncCoordinatorHost, SyncNowOptions, SyncNowResult, export_sync_library_bundle, import_sync_library_bundle,
    initialize_sync_coordinator, is_sync_library_export_bundle, pull_remote_visual_settings, sync_now,
    test_sync_provider_connection,
};
pub use file_store::SyncFileStore;
pub use fingerprint::{
    create_netease_song_id_fingerprint, create_song_sync_fingerprint, create_song_sync_fingerprint_candidates,
};
pub use merkle::{
    THEME_BUCKET_COUNT, ThemeBucketInput, build_theme_bucket_summaries, get_theme_bucket_id, hash_sync_string,
};
pub use registry::{
    ThemeRegistryMigrationPlan, ThemeRegistryStorage, ThemeSyncRegistryRecord, build_theme_sync_record_for_song,
    create_legacy_netease_theme_sync_record, get_netease_theme_cache_key_from_fingerprint,
    get_theme_cache_key_from_fingerprint, get_theme_sync_registry_records, parse_registry_record,
    plan_legacy_theme_sync_registry_migration, playback_song_key, read_theme_sync_registry,
    register_theme_sync_record_for_song, register_theme_sync_record_for_song_if_missing, upsert_theme_sync_record,
    upsert_theme_sync_records, valid_theme_sync_records,
};
pub use repository::{
    ThemeSyncPlanInput, ThemeSyncPlanOutput, ThemeSyncWatermark, are_dual_themes_equal, are_theme_buckets_equal,
    get_local_theme_registry_signature, is_remote_newer, is_theme_watermark_fresh, plan_missing_local_theme_sync,
};
pub use repository_io::{
    SyncCacheEntry, SyncRepositoryError, SyncRepositoryHost, fetch_remote_settings_if_newer, fetch_remote_sync_state,
    get_synced_theme_for_song, hydrate_legacy_netease_theme_sync_records, list_all_remote_theme_records,
    merge_local_themes_into_records, push_missing_local_themes_to_remote, push_remote_settings,
    push_sync_library_bundle_to_remote, save_sync_library_bundle_to_local_cache, save_synced_theme_for_song,
};
pub use schema::{
    parse_sync_library_export_bundle, parse_sync_remote_state, parse_sync_theme_manifest, parse_synced_settings_record,
    parse_synced_theme_record, parse_synced_theme_records,
};
pub use settings_snapshot::{
    SyncedSettingsApplyOp, build_synced_settings_record, build_synced_visual_settings, collect_visualizer_tunings,
    get_synced_settings_signature, plan_apply_synced_visual_settings, to_stored_smart_beat,
};
pub use sync_config::{
    SYNC_CONFIG_STORAGE_KEY, SYNC_STATUS_STORAGE_KEY, SyncConfigStorage, SyncRuntimeStatusPatch, get_sync_config,
    get_sync_status, save_sync_config, set_sync_status, sync_config_is_configured,
};
pub use theme::{
    fallback_ai_dual_theme, is_theme_hex_color, normalize_theme_hex_color, sanitize_dual_theme,
    sanitize_dual_theme_with_fallback, sanitize_theme,
};
pub use types::{
    SYNC_PROVIDER, SYNC_SCHEMA_VERSION, SyncDualTheme, SyncLibraryExportBundle, SyncProvider, SyncProviderConfig,
    SyncRemoteState, SyncRuntimeStatus, SyncStatusState, SyncTheme, SyncThemeBucketSummary, SyncThemeManifest,
    SyncThemeWordColor, SyncedSettingsRecord, SyncedThemeRecord, SyncedThemeSource, SyncedVisualSettings,
    WorkerHealthResponse,
};
