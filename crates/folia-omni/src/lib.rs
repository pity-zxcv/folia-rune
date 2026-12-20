// Online music: one facade (`Omni`) over every platform provider; only providers talk to platform APIs.

#[cfg(test)]
pub(crate) fn test_reqwest_client() -> reqwest::Client {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::new()
}

mod online_recovery;
mod remote_queue;
mod remote_transition_feed;
mod account_reads;
mod audio_cache;
mod audio_quality;
mod auth_flow;
mod capability_matrix;
mod collection_routes;
mod cache_location;
mod cached_playback_lyrics;
mod resolver;
pub use online_recovery::{OnlineRecoveryBegin, OnlineRecoveryGate, online_recovery_key, should_refresh_online_audio_source};
pub use cache_location::{CacheSwitch, CachedCover};
mod account_moments;
mod account_primitives;
mod account_read;
mod sync_account_notice;
mod web_source;
mod active_guard;
mod aligned_pages;
mod audio_ranges;
mod catalog;
mod catalog_refs;
mod counterparts;
mod cross_source;
mod daily_recommendation_load;
mod explore_feed_memory;
mod explore_feed_store;
mod external_clock;
mod external_playback_gates;
mod external_queue;
mod external_status;
mod external_web_source_config;
mod external_web_sources;
mod held_providers;
mod fm_endings;
mod hifi_engine_rules;
mod hifi_runtime_state;
mod hifi_signal_path;
mod hifi_signal_system;
mod hifi_system_text;
mod hifi_signal_text;
mod hifi_source_spec;
mod fm_mode_options;
mod fm_modes;
mod folium_adapter;
mod folium_runtime_backend;
mod hifi_clock;
mod hifi_track_driver;
mod home_feed;
mod item_traits;
mod web_source_registry;
pub use account_reads::{
    AccountReads, account_reads_at_home, home_entered_status, should_read_on_window_return, songs_in_play,
};
pub use cached_playback_lyrics::{
    CachedPlaybackLyrics, CachedPlaybackLyricsDeps, EnsureLyricDataRenderHints, GetCachedPlaybackLyrics,
    GetOnlineLyrics, LoadOnlineLyricsState, REFRESH_WAIT_MS, SavePlaybackLyricsCache, saved_before_chorus_origin,
};
pub use catalog::{Artist, TrackCatalog};
pub use catalog_refs::{
    can_resolve_song_catalog_ref, resolve_collection_artist_catalog_id, resolve_song_catalog_ref,
    resolve_song_catalog_ref_set,
};
pub use counterparts::{
    CounterpartsAnswer, LX_MUSIC_PROVIDER, PlayViaTarget, PlayViaUnavailable, lx_platform_of_source,
    lxmusic_counterpart,
};
pub use fm_endings::{note_personal_fm_ended_with, personal_fm_endings_so_far};
pub use fm_mode_options::{build_personal_fm_matches, build_personal_fm_sections, read_personal_fm_option, MODE_ID_PREFIX, SCENE_ID_PREFIX};
pub use fm_modes::{
    DEFAULT_PERSONAL_FM_CATALOG, DEFAULT_PERSONAL_FM_SELECTION, EMPTY_PERSONAL_FM_CATALOG, PERSONAL_FM_MODES,
    PERSONAL_FM_SCENE_CATEGORIES, PERSONAL_FM_SCENES, PersonalFmCatalog, PersonalFmCatalogName, PersonalFmModeEntry,
    PersonalFmRequestOptions, PersonalFmSceneCategoryEntry, PersonalFmSceneEntry, PersonalFmSelection,
    PersonalFmStatusKind, get_personal_fm_open_picker_label, get_personal_fm_picker_title, get_personal_fm_scene_entry,
    get_personal_fm_selection_label, get_personal_fm_status_text, is_default_personal_fm_selection,
    is_same_personal_fm_selection, normalize_personal_fm_selection, personal_fm_entry_label,
    to_personal_fm_request_options,
};
pub use folium_adapter::{FoliumAdapterCapabilities, FoliumProviderAdapter, FoliumSourceBackend};
pub use folium_runtime_backend::{RuntimeFoliumSourceBackend, derive_source_declaration, folium_runtime_adapter, rewrite_mod_media_url, set_media_bridge_base, data_url_payload};
mod kept_after_read;
mod liked_checks;
mod listening_rank;
mod local_library_availability;
mod login_diagnostic_report;
mod login_failure;
mod loop_shuffle_hint;
mod lrclib;
pub mod amll_db;
pub mod amll_auto_match;
pub use amll_auto_match::track_to_song_value;
pub mod best_lyric_match;
pub mod lx;
mod lyric_fallback_gate_rules;
mod lyric_fallback_policy;
mod lyric_fallback_status;
mod lyric_fallback_transport;
mod metadata_match;
mod login_rows;
mod media_shim;
mod navidrome_match;
mod navidrome_server_preset;
mod navidrome_service;
mod online_failure;
mod online_failure_texts;
mod online_failure_toast;
mod online_lyrics_state;
mod online_metadata_hydration;
mod online_mutation_failure;
mod omni_misc;
mod omni_projection;
mod online_provider_account_store;
mod online_request_cooldown;
mod online_request_limit;
mod outside_link;
mod page_ponder_target;
mod personal_fm_lookahead;
mod personal_fm_mode_store;
mod playback_neighbors;
mod playback_report_gate;
mod playback_song_meta;
mod playback_sync_bridge;
mod preference_draft;
mod recommendation_preferences_store;
pub use account_moments::{
    AccountMoments, AccountMomentsDeps, LikedCountCall, MomentAccount, MomentAccountLookup, MomentFuture, MomentLog,
    MomentNow, ReadLikedWholeCall,
};
pub use account_primitives::{
    ANSWER_LIMIT_MS, AnswerTimeout, AnsweredWithinError, CHECK_INTERVAL_MS, LikedReadDecision, answered_within,
    decide_liked_read,
};
pub use sync_account_notice::sync_account_status_message;
pub use web_source::{folium_mod_text_namespace, KUGOU_WEB_MD5_ABC, web_api_base, web_cover_host_matches, web_cover_rule_fields, web_no_main_error, web_source_runtime_info};
pub use account_read::{AccountReadTiming, HOME_WAIT_MS, HomeReadDecision, PLAYLIST_OFFSET_LIMIT, PLAYLIST_PAGE_SIZE, WHO_RETRY_MAX_MS, WHO_WAIT_MS, account_read_failed_patch, decide_home_read, first_playlist_page, liked_read_join_result, next_playlist_page, playlist_page_continues, who_retry_wait_ms};
pub use active_guard::ActiveProviderGuard;
pub use aligned_pages::{ALIGNED_PAGE_SIZE, ARTIST_SONGS_CAP, read_aligned_pages};
pub use collection_routes::{CollectionTracksRoute, artist_page_limits, clamp_artist_page, collection_detail_of, collection_tracks_route, empty_page, subscription_status_read_only, subscription_status_type};
pub use capability_matrix::{can_add_song_to_playlist, can_dislike_collection_songs, can_dislike_song, can_edit_collection_tracks, can_like_song, can_subscribe_collection, is_read_only_list_type, source_has_likes};
pub use auth_flow::{confirms_login_in_browser, diagnostics_or_unavailable, opens_login_page_itself, qr_start_result, resolve_login_methods, unsupported_auth, validate_start_login, validate_submit_login_form};
pub use audio_quality::{AUDIO_SOURCE_LEVEL_LIMIT, AudioSourceMetadata, HandedOutAudioSource, audio_quality_levels_of, audio_source_level_key, handed_out_audio_source, normalized_safe_playback_url, resolve_audio_quality, to_safe_playback_url};
pub use audio_cache::{
    CacheStats, DEFAULT_CACHE_LIMIT_BYTES, PrefetchPlan, prefetch_indices, single_consumer_host, url_is_fresh,
};
pub use cross_source::{
    declared_participants, is_participant_ready_live, live_cross_source_state, live_participants,
    participant_route_live, participant_skip_reason_live, resolve_participants,
};
pub use explore_feed_memory::{
    ExploreFeedMemory, MAX_HEADINGS, STORAGE_KEY as EXPLORE_MEMORY_STORAGE_KEY, TAKEN_OUT_MS,
};
pub use explore_feed_store::{
    ExploreFeed, ExploreFeedDeps, ExploreFeedError, ExploreFeedStore, ExploreFeedStoreState, ExploreMemoryOps,
    ExploreScroll, KeptSection, MAX_EMPTY_PAGES, READ_ALREADY, SharedExploreMemory, explore_page_key,
};
pub use external_clock::{ExternalClock, ExternalClockSync};
pub use external_status::{END_TOLERANCE_SEC, ExternalStatusEffect, ExternalStatusSession, HANDOVER_RECLAIM_MS, MAX_SAMPLE_AGE_SEC, REPEAT_WRAP_SLACK_SEC, STATUS_INTERVAL_MS, STATUS_RETRY_INTERVAL_MS, announce_external_playback, apply_external_status, end_external_track, valid_duration_sec};
pub use external_playback_gates::{can_play_externally, can_play_song, external_answer_flag, plays_on_surface, unsupported_external_playback};
pub use external_queue::external_queue_successors;
pub use external_web_source_config::{
    ExternalWebSourceConfig, ExternalWebSourceEntry, read_external_web_source_config,
};
pub use held_providers::{FoliumHeldProviders, FoliumProviderHolder};
pub use external_web_sources::{
    EXTERNAL_WEB_SOURCE_VERSION, ExternalWebLoadOutcome, ExternalWebModuleCheck, IMPORT_TIMEOUT_MS,
    check_external_web_source_module, resolve_external_web_source_load,
};
pub use hifi_track_driver::{apply_hifi_clock,apply_hifi_engine_state,hifi_clock_update_age_sec};
pub use hifi_clock::{HifiClock, HifiClockState, HifiClockSync, MAX_EXTRAPOLATION_SEC, MAX_HELD_LAG_SEC};
pub use home_feed::settle_home_feed;
pub use item_traits::{item_traits, song_traits, sounds_in_host};
pub use kept_after_read::{PRESS_GRACE_MS, kept_after_read};
pub use liked_checks::{LIKED_CHECK_SLICE, LikedChecks, LikedChecksDeps, SongInPlay};
pub use listening_rank::{
    DEFAULT_LISTENING_RANK_ALL_NAME, DEFAULT_LISTENING_RANK_DESCRIPTION, DEFAULT_LISTENING_RANK_WEEK_NAME,
    LISTENING_RANK_RANGES, listening_rank_collection, listening_rank_collection_with_translation, listening_rank_page,
    with_listen_count,
};
pub use local_library_availability::{
    LocalLibraryAvailability, LocalLibraryEnvironment, get_local_library_availability,
};
pub use login_diagnostic_report::{
    DiagnosticValue, LOGIN_TIMELINE_LIMIT, LoginDiagnosticLine, build_login_issue_url, diagnostic_line,
    format_diagnostic_clock, format_login_diagnostic_report, format_login_self_check,
};
pub use login_failure::{LOGIN_CASE_IDS, LoginThrownError, login_case_of, login_failure_facts};
pub use loop_shuffle_hint::{
    HINT_COUNT_STORAGE_KEY, HINT_DURATION_MS, LoopPressAdvance, LoopPressStreak, MAX_HINT_SHOWS, MAX_PRESS_GAP_MS,
    PRESSES_TO_TRIGGER, advance_loop_press_streak,
};
pub use lyric_fallback_gate_rules::{lyric_fallback_gate_limits,counts_as_source_failure,lyric_fallback_failure_of};
pub use lyric_fallback_policy::{
    FallbackFuture, LYRIC_FALLBACK_ENABLED_KEY, LyricFallbackAccess, LyricFallbackGate, LyricFallbackGateError,
    LyricFallbackPolicy, LyricFallbackSwitch,
};
pub use lyric_fallback_status::lyric_fallback_platform_status;
pub use lyric_fallback_transport::{
    LyricFallbackRequestError, WEB_RELAY_WAIT_MS, encode_uri_component, lyric_fallback_host_of,
    lyric_fallback_network_error, lyric_fallback_relay_web_url, lyric_fallback_request_init, relay_reason_of,
    settle_lyric_fallback_response,
};
pub use navidrome_match::{navidrome_lyric_match_fingerprint, navidrome_lyric_match_key, navidrome_search_inputs, navidrome_song_may_auto_match};
pub use navidrome_service::{NavidromeStableUrlSalts,build_navidrome_capabilities,navidrome_cover_art_url,navidrome_song_dto,navidrome_stream_url};
pub use navidrome_server_preset::{
    NAVIDROME_PRESET_BOOT_TIMEOUT_MS, NAVIDROME_PRESET_REQUEST_TIMEOUT_MS, NavidromePresetStore,
    apply_navidrome_server_preset_with, boot_navidrome_server_preset_with, can_use_navidrome_server_preset,
    hash_navidrome_password, is_same_navidrome_credentials, mark_navidrome_config_as_preset_if_matching_with,
    normalize_navidrome_server_url, restore_navidrome_server_preset_with, to_navidrome_preset_config,
};
pub use online_failure::{
    ONLINE_FAILURE_CASE_IDS, OnlineThrownError, auto_retry_delays_ms, media_failure_of, offers_retry,
    online_failure_of, stops_playback,
};
pub use online_failure_texts::{online_failure_message, online_failure_message_with, online_failure_quote};
pub use online_failure_toast::{FAILURE_TOAST_MS, online_failure_toast_with};
pub use online_lyrics_state::{
    ONLINE_LYRICS_STATE_SUFFIX, get_online_lyrics_source_label, get_online_lyrics_state_cache_key,
    mark_online_lyrics_pure_music, resolve_online_lyrics, resolve_online_lyrics_pure_music,
};
pub use online_metadata_hydration::{
    OnlineSongMetadataHydration, is_same_online_song, merge_hydrated_online_song, online_song_key,
};
pub use online_mutation_failure::{online_mutation_failure_text, online_mutation_failure_text_with};
pub use omni_misc::{can_report_playback, lyrics_provider_user_id, preview_clip_start_ms, preview_notice_key, song_availability_or_unknown};
pub use omni_projection::{NO_CAPABILITIES, omni_is_song_liked, omni_provider_label, omni_provider_naming, omni_provider_search_kinds, omni_provider_summary, omni_sources_not_shown};
pub use online_provider_account_store::{
    OnlineProviderAccountPatch, OnlineProviderAccountState, OnlineProviderAccountStore, ProviderCollectionRef,
    ProviderCollections, place_account_entries_second, reconcile_provider_collections, resolve_effective_provider_id,
};
pub use online_request_cooldown::{CooldownScope, MAX_ONLINE_COOLDOWN_MS, OnlineRequestCooldowns, PREFETCH_BACKOFF_MS};
pub use online_request_limit::{
    OnlineRequestAbortSignal, OnlineRequestLimitError, OnlineRequestTimeout, with_online_request_limit,
};
pub use outside_link::{open_outside_link_with, open_ponder_action_url_with, opens_through_desktop_app};
pub use page_ponder_target::{PAGE_SCOPE_TARGETS, resolve_page_ponder_target};
pub use personal_fm_lookahead::{
    PersonalFmLookaheadController, PersonalFmTopUpLiveState, PersonalFmTopUpResolution, PersonalFmTopUpStart,
    begin_personal_fm_top_up, fm_lookahead_wanted, fresh_fm_songs, provider_id_for_top_up, resolve_personal_fm_top_up,
};
pub use personal_fm_mode_store::{
    ActivePersonalFmStation, PROVIDERS_KEY, PersonalFmCatalogRef, PersonalFmModeStore, STORAGE_KEY,
    default_personal_fm_catalog_ref,
};
pub use daily_recommendation_load::{DailyRecommendationChoice,DailyRecommendationModeState,choose_daily_recommendation_load};
pub use playback_neighbors::{
    PlaybackNeighbor, PlaybackNeighbors, can_shuffle_queue, fm_needs_top_up_at, fm_next_is_unfetched_at,
    has_track_after, has_track_to_skip_to, next_playable_queue_index, next_playable_queue_song, next_queue_index,
    next_transition_song, prev_queue_index, queue_index_of, queue_index_of_key, queue_loop_mode,
    resolve_playback_neighbors,
};
pub use playback_report_gate::{
    MAX_REPORTS_PER_HOUR, MIN_REPORT_GAP_MS, PlaybackReportGate, REPORT_TIMEOUT_MS, is_playback_report_offered,
    is_playback_report_ready, playback_report_provider_ids, playback_report_setting_provider_id,
};
pub use playback_song_meta::{resolve_playback_song_artist, resolve_playback_song_cover_url};
pub use playback_sync_bridge::{
    PlaybackSyncBridgeInput, PlaybackSyncBridgeModel, RemoteControlSnapshotOptions,
    build_discord_presence_snapshot_from_playback_sync_bridge, build_playback_sync_bridge_model,
    build_remote_control_snapshot_from_playback_sync_bridge, build_stage_player_snapshot_from_playback_sync_bridge,
    build_taskbar_controls_from_playback_sync_bridge, playback_sync_bridge_model_value,
};
pub use preference_draft::{changes_of, draft_of, ratio_side, snap_ratio};
pub use recommendation_preferences_store::{
    BeginSaveOutcome, RecommendationPreferencesState, RecommendationPreferencesStore, SaveResolution, SaveStart,
    current_preferences_owner, is_recommendation_preferences_offered, offers_recommendation_preferences_at,
    select_preferences_account_key,
};
pub use web_source_registry::{WebSource, register_web_sources};
mod paging;
mod provider_account_snapshot;
mod playlist_add;
mod provider_registry;
mod provider_storage;
mod providers;
mod qr;
mod raw_request_guard;
mod raw_response;
mod reads;
mod recommendation_preferences;
mod reporting;
mod resource_cache;
mod sync_config;
pub use provider_account_snapshot::{
    SNAPSHOT_CACHE_NAME, SNAPSHOT_VERSION, get_provider_account_snapshot_cache_key, make_provider_account_snapshot,
    normalize_provider_account_snapshot,
};
pub use playlist_add::{PLAYLIST_ADD_BATCH, add_songs_to_playlist_with};
pub use provider_registry::{
    AsyncSongValueCall, BUILT_IN_SOURCE_ORDER, OnlineMusicProviderRegistry, OnlineRegistryError, ProviderRegistration,
    SongValueCall, can_play_online_music_song, can_play_song_externally, has_provider_kept_song_audio,
    keep_provider_song_audio, keeps_own_song_audio, plays_song_on_surface, require_online_music_provider_for_song,
};
pub use provider_storage::{
    get_provider_cache_key, get_provider_cache_with_legacy_migration, get_provider_session_key,
    read_provider_session_value, remove_provider_session_value, write_provider_session_value,
};
#[cfg(feature = "navidrome")]
pub use providers::navidrome::{
    MusicFolder, NavidromeArtistCard, NavidromeCapabilities, NavidromeConnection, NavidromeHifiStream,
    NavidromeHomeData, NavidromeLicense, NavidromeServerProfile, NavidromeUserProfile, OpenSubsonicExtension,
};
pub use raw_request_guard::validate_raw_request;
pub use raw_response::{MAX_DEPTH, without_credentials};
pub use recommendation_preferences::{
    RECOMMENDATION_PREFERENCE_ENTRIES, RecommendationPreferenceChangeValue, RecommendationPreferenceChanges,
    RecommendationPreferenceItem, RecommendationPreferenceLabel, RecommendationPreferenceOption,
    RecommendationPreferences, check_recommendation_preference_changes, check_recommendation_preference_changes_json,
    normalize_recommendation_preferences, read_recommendation_preference_entries,
};
pub use reporting::PlaybackReport;
pub use resource_cache::{
    CachedBlob, FetchCoverBlob, GetCachedAudioBlob, GetCachedCoverUrl, GetFromCache, HasCachedAudio, HasCachedCover,
    Migration, MigrationResult, RemoveAudioBlob, RemoveFromCache, ResourceCacheDeps, SaveAudioBlob, SaveCoverBlob,
    SaveToCache, delete_cached_song_audio, get_cached_song_audio_blob, get_cached_song_cover_url,
    get_cached_song_replay_gain, get_song_cache_with_legacy_migration, has_cached_song_audio, has_cached_song_cover,
    save_song_audio_level, save_song_replay_gain,
};
pub use song_availability::{
    ask_played_song, get_song_availability, get_song_replacement, get_song_tag, get_song_unavailable_label,
    is_song_shown_unplayable, is_song_source_missing, is_song_unavailable,
};

pub use describe_bravais_track::{BravaisTrackFields, describe_bravais_sourced_track, describe_bravais_track};
pub use track_source_state::{
    TRACK_SWAPPED_MARK, TrackSourceDeps, get_track_source_key, get_track_source_label, get_track_swapped_from_label,
    get_track_unplayable_label, is_track_shown_unplayable, is_track_source_unavailable, resolve_track_source_availability,
    track_source_hue,
};
pub use song_counterparts::{
    SONG_COUNTERPARTS_CALL_TIMEOUT_MS, SONG_COUNTERPARTS_PER_CALL, SONG_COUNTERPARTS_TOTAL_TIMEOUT_MS,
    SongCounterpartsDeps, SongCounterpartsProvider, get_song_counterpart_sources, list_song_counterpart_targets,
    resolve_song_counterparts, to_foreign_song_query,
};
pub use lyric_source_labels::{
    get_lyric_provider_preference_label, get_online_lyric_source_label, get_song_native_lyric_provider_source,
};
pub use match_result::{
    get_amll_db_platform_label, get_lyric_match_source_label, get_lyric_provider_label, get_match_result_album_id,
    get_match_result_album_name, get_match_result_artist_entities, get_match_result_artists,
    get_match_result_cover_url, source_provides_song_metadata, source_supports_cover,
};
pub use song_metadata::{
    create_provider_song_metadata, get_provider_song_metadata, get_provider_song_page_url, get_song_album_label,
    get_song_artist_label, get_song_cover_url, get_song_duration_ms,
};
pub use source_declarations::SourceDeclarations;
pub use source_readiness::{
    SOURCE_REGISTER_WAIT_MS, SourceReadiness, is_source_enabled, is_source_matching_only, source_registered_with,
    source_switched_off,
};
pub use queue_add_behavior::{QueueAddBehaviorResult, QueueAddInsertBehavior, apply_queue_add_behavior, playback_song_key, queue_for_playing_now};
pub use song_details::{RunOutcome, get_song_details_with, run_through};
pub use source_states_sync::{apply_initial_source_states_read,normalize_source_states_read};
pub use source_states::{
    SourceState, SourceStates, can_source_match_only, declares_match_only, knows_whether_source_matches_only,
    read_remembered_match_only,
};
pub use stage_player_snapshot::{
    StagePlayerPositionInput, StagePlayerSnapshotInput, build_stage_player_queue_item_id, build_stage_player_snapshot,
    resolve_stage_player_position_sec, resolve_stage_player_queue_item_index,
};
pub use sync_config::{
    SYNC_CONFIG_EVENT, SYNC_CONFIG_STORAGE_KEY, SYNC_PROVIDER, SYNC_STATUS_EVENT, SYNC_STATUS_STORAGE_KEY,
    get_sync_config, get_sync_status, is_sync_configured, save_sync_config, set_sync_status,
};
mod queue_add_behavior;
mod session;
mod lyric_source_labels;
mod match_result;
mod describe_bravais_track;
mod song_availability;
mod track_source_state;
mod song_counterparts;
mod song_metadata;
mod source_declarations;
mod source_readiness;
mod song_details;
mod source_states;
mod source_states_sync;
mod stage_player_snapshot;
mod stream;
pub use stream::{
    YtmAudio, content_range_total, ytm_audio_for_quality, ytm_best_audio, ytm_loudness_db, ytm_replay_gain,
};

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;

use folia_core::{
    AudioQuality, ChorusRange, CrossProviderMode, Lyrics, OnlineId, Track, UNLISTED_AUDIO_QUALITY_LEVELS,
};
use folia_lyrics::{ChorusSource, resolve_chorus};
use serde_json::{Value, json};

pub use paging::{
    BodianCursor, bodian_search_page, kugou_collection_search_page, kugou_search_page, netease_collection_search_page,
    netease_search_page, qishui_search_continues, qq_anonymous_search_page, qq_collection_search_page,
    qq_session_search_page, spotify_search_done, spotify_search_page, ytm_search_page, ytm_walk_done,
};
pub use qr::LoginQr;

/// Fixture-row access to provider collection normalizers for offline integration tests.
/// Production code keeps the normalizers private; this module exists only with `test-utils`.
#[cfg(feature = "test-utils")]
pub mod collection_search_test_support {
    use serde_json::Value;

    use crate::{Collection, CollectionKind};

    pub fn netease(row: &Value, kind: CollectionKind) -> Option<Collection> {
        crate::providers::netease::collection(row, kind)
    }
    pub fn kugou(row: &Value, kind: CollectionKind) -> Option<Collection> {
        crate::providers::kugou::search_collection(row, kind)
    }
    pub fn qq_album(row: &Value) -> Option<Collection> {
        crate::providers::qq::search_collection(row, crate::CollectionKind::Album)
    }
    pub fn qq_playlist(row: &Value) -> Option<Collection> {
        crate::providers::qq::search_collection(row, crate::CollectionKind::Playlist)
    }
    pub fn qishui(row: &Value) -> Option<Collection> {
        crate::providers::qishui::collection(row)
    }
    pub fn ytm(row: &Value, kind: CollectionKind) -> Option<Collection> {
        crate::providers::ytm::collection_row(row.get("musicResponsiveListItemRenderer").unwrap_or(row), kind)
    }
    pub fn ytm_provider_with_origin(http: reqwest::Client, origin: String) -> Box<dyn crate::Provider> {
        Box::new(crate::providers::ytm::Ytm::with_origin_for_tests(http, origin))
    }
}

pub use online_audio_orchestration::{OnlineAudioCacheCopy, OnlineAudioProviderAnswer, OnlineAudioScenario, OnlineAudioTrace, run_online_audio_source_scenario};
pub use online_lyrics_orchestration::{OnlineLyricsAutoMatchOutcome, OnlineLyricsProcessed, OnlineLyricsScenario, OnlineLyricsTrace, run_online_lyrics_scenario};
pub use online_playback::apply_online_audio_source_metadata;
pub use metadata_match::{
    AUTO_MATCH_MIN_SCORE, AutomaticMetadataRequest, AutomaticMetadataSearchPlan, AutomaticMetadataStep, METADATA_SOURCES, MetadataCandidate, MetadataTarget, accepts_automatic_candidate, accepts_automatic_metadata_candidate, find_automatic_candidate, local_song_metadata_search_target_json, metadata_sources,
    normalize_candidate, normalize_match_text, query_for_target, score_candidate as metadata_score_candidate,
    search_online_metadata, search_query as metadata_search_query, target_for as metadata_target_for,
};
pub use resolver::{
    MATCH_THRESHOLD, MatchScore, first_artist, folded, normalized_title, provider_quality_rank, score_candidate,
    search_query, select_cross_provider_match,
};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, thiserror::Error)]
pub enum OmniError {
    #[error("unknown provider {0}")]
    UnknownProvider(String),
    #[error("request failed")]
    Http(#[from] reqwest::Error),
    #[cfg(feature = "qq")]
    #[error("QQ sign-in connection failed")]
    QqSocket(#[source] Box<tokio_tungstenite::tungstenite::Error>),
    #[cfg(feature = "qq")]
    #[error("QQ sign-in MQTT packet is invalid")]
    QqMqtt(#[from] rumqttc::v5::mqttbytes::Error),
    #[error("audio download timed out after 60 seconds waiting for {0}")]
    AudioTimeout(&'static str),
    #[error("platform answered with code {0}")]
    Platform(i64),
    #[error("unexpected response: {0}")]
    Response(String),
    #[error("song is not playable")]
    Unavailable,
    #[error("a paid subscription is required to play this song")]
    SubscriptionRequired,
    #[error("no enabled custom source can play this song")]
    CustomSourceUnavailable,
    #[error("not signed in")]
    SignedOut,
    #[error("listening report frequency exceeded")]
    ReportThrottled,
    #[error("listening report timed out")]
    ReportTimeout,
    #[error("cache relocation is in progress")]
    CacheMoving,
    #[error("audio download cancelled for a newer stream")]
    StreamCancelled,
    #[error("cache access failed")]
    Cache(#[source] folia_store::StoreError),
    /// The platform has no such capability in the original either.
    #[error("{0} is not supported on this platform")]
    Unsupported(&'static str),
    #[error("cannot draw the sign-in code")]
    Qr(#[from] qrcode::types::QrError),
    #[error("cannot read the sign-in code picture: {0}")]
    QrImage(String),
    #[error("system keyring refused")]
    Keyring(#[from] keyring::Error),
    #[error("invalid session vault data")]
    SessionVault,
    #[error("cannot write {path}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: Option<u64>,
    /// Another page follows (`hasMore`).
    pub has_more: bool,
    /// The offset the next page is requested at (`nextOffset`).
    pub next_offset: u32,
}

impl<T> Page<T> {
    /// An empty page whose next request would repeat `offset`.
    pub fn empty(offset: u32) -> Self {
        Self { items: Vec::new(), total: None, has_more: false, next_offset: offset }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioSource {
    pub url: String,
    /// File extension of the stream, such as `mp3` or `flac`.
    pub extension: String,
    /// The platform only gave a preview clip, not the whole song.
    pub preview: bool,
    /// Where that preview starts inside the song, milliseconds; meaningful only for previews.
    pub clip_start_ms: Option<f64>,
    /// The level the platform actually gave, which is lower than the one asked for when it fell back.
    pub level: AudioQuality,
    /// Loudness metadata the platform supplied with this stream.
    pub replay_gain: Option<folia_core::ReplayGain>,
}

/// A song's whole file as the platform hands it out, decrypted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioFile {
    pub bytes: Vec<u8>,
    /// File extension, such as `ogg`.
    pub extension: String,
    /// The level the platform actually gave.
    pub level: AudioQuality,
}

/// The progressive file sink Omni gives a platform producer. Producers write decrypted bytes in
/// order; every write is published to decoder readers immediately.
pub trait AudioChunkSink: Send {
    fn write_chunk(&mut self, chunk: &[u8]) -> Result<(), OmniError>;
}

/// A platform-owned blocking audio producer. It runs on a blocking thread because encrypted
/// platform readers such as librespot's `AudioDecrypt` are synchronous.
pub type AudioProducer = Box<dyn FnOnce(&mut dyn AudioChunkSink) -> Result<(), OmniError> + Send>;

/// A song file the platform can produce progressively instead of handing Omni one whole buffer.
pub struct StreamingAudioFile {
    /// File extension, such as `ogg`.
    pub extension: String,
    /// The level the platform actually gave.
    pub level: AudioQuality,
    /// Encoded byte length when the platform knows it; readers treat it as advisory until finish.
    pub total: Option<u64>,
    pub produce: AudioProducer,
}

/// One platform the original lists in its sign-in window, with its mark: a letter on a colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    pub id: &'static str,
    pub display_name: &'static str,
    pub short_name: &'static str,
    pub letter: char,
    /// `0xRRGGBB`.
    pub color: u32,
    /// The provider is compiled into this build.
    pub available: bool,
    /// Search and playback are meant to work without an account. Some platforms still keep paid or
    /// members-only songs behind sign-in, but a guest can use the platform itself.
    pub guest_capable: bool,
    /// The platform offers a sign-in flow Folia can start.
    pub sign_in: bool,
    /// The platform's own sign-in words (`getLoginTexts`), as i18n keys.
    pub login_title: &'static str,
    pub login_note: &'static str,
}

/// The original's providers in registration order (`providerRegistry.ts`), with the marks, guest support and
/// sign-in words they declare.
const PLATFORMS: [(&str, &str, &str, char, u32, bool, bool, &str, &str); 7] = [
    ("netease", "NetEase Cloud Music", "网易云", '云', 0xdc2626, true, true, "home.loginTitle", "home.loginNote"),
    ("kugou", "KuGou Music", "酷狗", 'K', 0x2563eb, true, true, "home.loginTitleKugou", "home.loginNoteKugou"),
    ("qq", "QQ Music", "QQ音乐", 'Q', 0x16a34a, true, true, "home.loginTitleQq", "home.loginNoteQqAppScan"),
    ("bodian", "波点音乐", "波点", '波', 0x0d9488, true, true, "home.loginTitleBodian", "home.loginNoteBodian"),
    ("ytm", "YouTube Music", "YT Music", 'Y', 0xe11d48, true, false, "home.loginTitleYtm", "home.loginNoteYtmBrowser"),
    ("spotify", "Spotify", "Spotify", 'S', 0x22c55e, false, true, "home.loginTitleSpotify", "home.loginNoteSpotify"),
    ("qishui", "汽水音乐", "汽水", '汽', 0x19a58c, false, true, "home.loginTitleQishui", "home.loginNoteQishui"),
];

/// A QR sign-in session: `key` is what the platform is asked about, `content` what the phone scans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginCode {
    pub key: String,
    pub content: QrContent,
}

/// A provider's available QR authorization channel and its localized label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginMethod {
    pub id: &'static str,
    pub label_key: &'static str,
}

/// What a sign-in code holds: an address to encode, or the platform's own picture of the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QrContent {
    Url(String),
    /// A PNG of the code as the platform drew it; its modules are read back from the picture.
    Png(Vec<u8>),
    /// A page to open in the system browser; the platform waits for the answer it sends back.
    Browser(String),
}

/// What the platform says about a sign-in code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginState {
    Waiting,
    Scanned,
    /// The phone confirmed; the provider now holds the session.
    Confirmed,
    Expired,
    Failed {
        code: i64,
        message: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub nickname: String,
    pub avatar_url: Option<String>,
    /// The account is a paying member (`vipType` above zero), where the platform says so.
    pub vip: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CollectionKind {
    Playlist,
    Album,
    /// An artist card; opening it uses the provider's artist catalogue rather than collection tracks.
    Artist,
    /// The account's daily songs.
    DailySongs,
    /// Personal FM: played straight away, not opened.
    PersonalFm,
    /// The account's cloud songs entry (`type: 'cloud'`).
    Cloud,
    /// One span of the account's listening ranking (`type: 'listening_rank'`).
    ListeningRank,
}

/// What one read of a signed-in account supplies the library with (`readAccount`'s settlement upstream).
#[derive(Debug, Clone)]
pub struct AccountSupply {
    pub account: Account,
    /// The account's playlists walked whole, then the cloud entry, then the listening ranking's
    /// entries — upstream's push order.
    pub collections: Vec<Collection>,
    /// The cloud entry could not be read: the host keeps the one it holds, exactly as upstream.
    pub cloud_failed: bool,
    /// The ids the liked list holds; `None` where the platform reads none or the read failed —
    /// the hearts stay as they were, and the host tells the two apart by its own held state.
    pub liked: Option<Vec<String>>,
}

/// A playlist or an album on a platform, as a home card shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Collection {
    pub provider: String,
    pub id: String,
    pub kind: CollectionKind,
    pub name: String,
    pub cover_url: Option<String>,
    pub track_count: Option<u32>,
    /// An artist's album count when the platform exposes one.
    pub album_count: Option<u32>,
    /// The playlist's creator, or the album's artists joined with `, `.
    pub creator: Option<String>,
    pub description: Option<String>,
    /// Album release time in milliseconds since the Unix epoch when search metadata carries it.
    pub published: Option<i64>,
    /// Playlist play count when the platform exposes one.
    pub play_count: Option<u64>,
    /// The signed-in account made it, so its songs can be changed (`isOwned`).
    pub owned: bool,
    /// The span a listening-ranking entry names (`listeningRank` upstream); absent on every
    /// other kind — an entry naming no span has nothing to read, exactly as upstream.
    pub rank_range: Option<String>,
    /// Last change, milliseconds since the epoch (`updatedAt` upstream). With
    /// `tracks_updated_at` this is the collection's version: a disk snapshot of its rows
    /// may be reused while the version is unchanged.
    pub updated_at: Option<i64>,
    /// Last change of the collection's songs, milliseconds since the epoch
    /// (`tracksUpdatedAt` upstream); preferred over `updated_at` as the rows version.
    pub tracks_updated_at: Option<i64>,
}

impl Collection {
    /// A stable negative id for the wall, apart from track ids.
    pub fn wall_id(&self) -> i64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (&self.provider, &self.id, self.kind).hash(&mut hasher);
        -((hasher.finish() >> 1) as i64) - 1
    }
}

/// A collection's songs and the account's relation to it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CollectionDetail {
    /// The album's own credits, distinct from guest credits on individual tracks.
    pub artists: Vec<folia_core::ArtistRef>,
    pub tracks: Vec<Track>,
    /// Whether the account saved it; `None` where saving does not apply (daily songs, personal FM).
    pub subscribed: Option<bool>,
    /// The playlist creator's user id: an account cannot save its own playlist.
    pub owner: Option<String>,
    /// An album's release time, milliseconds since the Unix epoch (`publishedAt`).
    pub published: Option<i64>,
}

/// The radio tab: personal FM, the daily songs and the recommended playlists (`getHomeFeed`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RadioFeed {
    pub personal_fm: Vec<Track>,
    pub daily_songs: Vec<Track>,
    pub recommended: Vec<Collection>,
    /// One part failed and is empty.
    pub partial: bool,
}

/// Whose heading a shelf of the explore page carries: the platform's, or one the app names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shelf {
    DailySongs,
    DailyPlaylists,
    Charts,
    Block(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExploreEntry {
    Song(Track),
    Collection(Collection),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExploreSection {
    pub key: String,
    pub shelf: Shelf,
    pub entries: Vec<ExploreEntry>,
}

/// A platform's lyrics and the raw text chorus detection reads (`mainText`, else `wordByWordText`); `None` reads
/// the lines themselves.
/// Upstream `ProviderLyricSearchAlias`: another name the song's own provider lists it under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricSearchAlias {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
}

pub struct ProviderLyrics {
    pub lyrics: Lyrics,
    pub source: Option<String>,
    /// The source marks the song as instrumental, independently of any parsed lines.
    pub is_pure_music: bool,
}

/// What one platform can do. Search results are tracks whose `online` id points back at the platform.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub artist_search: bool,
    pub album_search: bool,
    pub playlist_search: bool,
    pub artists: bool,
    pub albums: bool,
    /// `likes`: songs can be liked and the account's liked ids read.
    pub likes: bool,
    /// `playlistTrackMutations`: a song can be added to one of the account's own playlists.
    pub playlist_track_mutations: bool,
    /// `mutations.createPlaylist`: a playlist can be made on the spot.
    pub create_playlist: bool,
    /// `capabilities.recommendations`: the provider carries a recommendation feature set
    /// (daily songs and their management). Upstream reads it in `canDislikeSong` /
    /// `canDislikeCollectionSongs` — a provider without it cannot dislike.
    pub recommendations: bool,
    /// `recommendations.personalFmModes`: the personal FM can be steered by mode and scene, and the
    /// host offers the picker. Only netease's `/personal/fm/mode` understands them upstream.
    pub personal_fm_modes: bool,
}

/// Upstream `recommendations.dislikeSong`'s answer (`{ replacement?, limitReached?, removed? }`):
/// the song the platform put in the disliked one's place, whether the day's dislike budget is
/// spent, and whether the song is gone from the list it was disliked in.
#[derive(Debug, Clone, Default)]
pub struct DislikeOutcome {
    pub replacement: Option<Track>,
    pub limit_reached: bool,
    pub removed: bool,
}

/// Upstream `OmniHistoryEntry` (`recommendations.getHistoryEntries`): one day of earlier
/// recommendations — the provider's own id and label, with provider-specific data carried
/// through as JSON exactly as upstream's `data?: Record<string, FoliumJsonValue>`.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    pub id: String,
    pub label: String,
    pub data: Option<serde_json::Value>,
}

/// Upstream `DailyStyleGroup`'s tag (`recommendations.getDailyStyleGroups`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyStyleTag {
    pub id: String,
    pub name: String,
}

/// Upstream `DailyStyleGroup`: the styles daily recommendations can be narrowed to, in the
/// provider's own groups and words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyStyleGroup {
    pub id: String,
    pub name: String,
    pub tags: Vec<DailyStyleTag>,
}

/// Upstream `DailyStyleSelection`: some tags of one group (a provider takes tags of a single
/// group only).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DailyStyleSelection {
    pub group_id: String,
    pub tag_ids: Vec<String>,
}

/// Upstream `DailyStyleSongs` (`recommendations.getDailyStyleSongs`): the daily songs of the
/// picked styles, and the pick they were made for (null where the provider does not say).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DailyStyleSongs {
    pub songs: Vec<Track>,
    pub selection: Option<DailyStyleSelection>,
}

/// Upstream `OmniExploreItemsPage` (`explore.getSectionItems`): a section's further entries
/// and the cursor of the page after them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExploreItemsPage {
    pub entries: Vec<ExploreEntry>,
    pub more_cursor: Option<String>,
}

/// The provider feature projection upstream exposes to Folium mods as `supports`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OmniProviderSupports {
    pub search: bool,
    pub resolve: bool,
    pub lyrics: bool,
    pub albums: bool,
    pub artists: bool,
    /// `catalog@1` in any member — the source reads collections, playlists among them.
    pub catalog: bool,
}

impl OmniProviderSupports {
    fn to_json(self) -> Value {
        json!({
            "search": self.search,
            "resolve": self.resolve,
            "lyrics": self.lyrics,
            "albums": self.albums,
            "artists": self.artists,
            "catalog": self.catalog,
        })
    }
}

/// The cached account read upstream's account store exposes to host projections. Live provider calls never
/// happen while a Folium mod reads account state.
#[derive(Clone, Debug, PartialEq)]
pub struct OmniProviderAccount {
    pub status: String,
    pub user: Option<Account>,
}

impl Default for OmniProviderAccount {
    fn default() -> Self {
        Self { status: "unknown".to_owned(), user: None }
    }
}

/// One id lookup in a provider batch. Unlike `Result`, every row can carry its own failure.
#[derive(Debug)]
pub enum SongDetailLookup {
    Found(Track),
    Missing,
    Failed(OmniError),
}

/// Upstream `matchAliases.ts`'s kept answers: the other names a source lists for an artist hardly
/// change, so an answer is kept a day and "this artist has none" an hour, the least recently used
/// dropped past the limit. Keyed by source and artist id, exactly as upstream; module-global as
/// upstream's is, since the answer depends on the artist, not the Omni instance. Upstream also
/// deduplicates in-flight asks of the same key; a rune match asks once per search, so that layer
/// is not ported (documented in the sweep).
mod artist_alias_cache {
    use std::collections::HashMap;

    /// Upstream `ARTIST_ALIAS_CACHE_LIMIT`.
    const CACHE_LIMIT: usize = 2000;
    /// Upstream `ARTIST_ALIASES_KEPT_MS`: a record's other names hardly change.
    const ALIASES_KEPT_MS: u64 = 24 * 60 * 60 * 1000;
    /// Upstream `ARTIST_NO_ALIASES_KEPT_MS`: shorter, as a record may gain them.
    const NO_ALIASES_KEPT_MS: u64 = 60 * 60 * 1000;

    struct Entry {
        aliases: Vec<String>,
        until_ms: u64,
        seq: u64,
    }

    pub struct Cache {
        kept: HashMap<String, Entry>,
        seq: u64,
    }

    fn now_ms() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|since| since.as_millis() as u64)
            .unwrap_or(0)
    }

    impl Cache {
        pub fn new() -> Self {
            Self { kept: HashMap::new(), seq: 0 }
        }

        /// The kept answer of `key`, refreshing its recency; `None` when never kept or expired —
        /// upstream treats an expired entry as a miss and asks again.
        pub fn read(&mut self, key: &str) -> Option<Vec<String>> {
            let now = now_ms();
            let entry = self.kept.get_mut(key)?;
            if entry.until_ms <= now {
                return None;
            }
            self.seq += 1;
            entry.seq = self.seq;
            Some(entry.aliases.clone())
        }

        pub fn keep(&mut self, key: String, aliases: Vec<String>) {
            let until_ms = now_ms() + if aliases.is_empty() { NO_ALIASES_KEPT_MS } else { ALIASES_KEPT_MS };
            self.seq += 1;
            let seq = self.seq;
            self.kept.insert(key, Entry { aliases, until_ms, seq });
            while self.kept.len() > CACHE_LIMIT {
                let Some(oldest) = self
                    .kept
                    .iter()
                    .min_by_key(|(_, entry)| entry.seq)
                    .map(|(key, _)| key.clone())
                else {
                    break;
                };
                self.kept.remove(&oldest);
            }
        }
    }

    pub static CACHE: std::sync::LazyLock<parking_lot::Mutex<Cache>> =
        std::sync::LazyLock::new(|| parking_lot::Mutex::new(Cache::new()));

    /// Upstream keys on `source` NUL `artistId`.
    pub fn key_of(source: &str, artist_id: &str) -> String {
        format!("{source}\0{artist_id}")
    }
}

pub trait Provider: Send + Sync {
    /// Concrete access for independently configured providers whose connection UI is not QR sign-in.
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        None
    }

    fn playback_reporting_ready(&self) -> bool {
        false
    }
    fn can_report_playback(&self, _track: &Track) -> bool {
        false
    }
    fn report_playback<'a>(
        &'a self,
        _track: &'a Track,
        _report: PlaybackReport,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("listening reports")) })
    }
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn short_name(&self) -> &'static str {
        self.display_name()
    }
    /// Whether the provider is configured for use. Providers without an availability probe are configured,
    /// exactly as upstream's `{ configured: true }` fallback.
    fn availability_configured(&self) -> bool {
        true
    }

    /// Refreshes a dynamic availability probe when the provider has one. Native providers keep their
    /// synchronous connection-derived answer and use the default no-op.
    fn refresh_availability<'a>(&'a self) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
    /// Whether this source has accounts at all (`capabilities.auth`). Native compatibility providers do.
    fn requires_account(&self) -> bool {
        true
    }
    /// The host Omni projection. Rust's broad trait requires search/audio/lyrics methods even when they answer
    /// Unsupported, so native providers use the same conservative truth values their contract implies here.
    fn omni_supports(&self) -> OmniProviderSupports {
        let capabilities = self.capabilities();
        OmniProviderSupports {
            search: true,
            resolve: true,
            lyrics: true,
            albums: capabilities.albums,
            artists: capabilities.artists,
            catalog: true,
        }
    }
    /// Only the provider interprets its identifiers and maps them to an LX platform.
    fn lx_music_info(&self, _track: &Track) -> Option<lx::MusicInfo> {
        None
    }
    /// Upstream `lyrics.getAlternateArtistName`: the artist as the provider's other-language page
    /// names it, for the cross-source lyric match's last round. Only ytm implements it upstream.
    fn alternate_artist_name<'a>(&'a self, _track: &'a Track) -> BoxFuture<'a, Result<Option<String>, OmniError>> {
        Box::pin(async { Ok(None) })
    }
    /// The recording ISRC when catalog metadata already has it or the provider can read it cheaply.
    fn track_isrc<'a>(&'a self, track: &'a Track) -> BoxFuture<'a, Result<Option<String>, OmniError>> {
        let isrc = track.online_info.as_ref().and_then(|info| info.isrc.clone());
        Box::pin(async move { Ok(isrc) })
    }
    fn search_songs<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Track>, OmniError>>;
    fn search_artists<'a>(
        &'a self,
        _query: &'a str,
        _limit: u32,
        _offset: u32,
    ) -> BoxFuture<'a, Result<Page<Artist>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("artist search")) })
    }
    fn search_albums<'a>(
        &'a self,
        _query: &'a str,
        _limit: u32,
        _offset: u32,
    ) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("album search")) })
    }
    fn search_playlists<'a>(
        &'a self,
        _query: &'a str,
        _limit: u32,
        _offset: u32,
    ) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("playlist search")) })
    }
    fn artist_detail<'a>(&'a self, _artist: &'a OnlineId) -> BoxFuture<'a, Result<Artist, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("artist details")) })
    }
    fn artist_tracks<'a>(
        &'a self,
        _artist: &'a OnlineId,
        _limit: u32,
        _offset: u32,
    ) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("artist tracks")) })
    }
    fn artist_albums<'a>(
        &'a self,
        _artist: &'a OnlineId,
        _limit: u32,
        _offset: u32,
    ) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("artist albums")) })
    }
    fn track_catalog<'a>(&'a self, track: &'a Track) -> BoxFuture<'a, Result<TrackCatalog, OmniError>> {
        Box::pin(async move { Ok(TrackCatalog::from_track(track)) })
    }
    fn song_detail<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<Option<Track>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("song lookup")) })
    }
    fn song_details<'a>(&'a self, ids: &'a [String]) -> BoxFuture<'a, Vec<SongDetailLookup>> {
        Box::pin(async move {
            let mut lookups = Vec::with_capacity(ids.len());
            for id in ids {
                lookups.push(match self.song_detail(id).await {
                    Ok(Some(track)) => SongDetailLookup::Found(track),
                    Ok(None) => SongDetailLookup::Missing,
                    Err(error) => SongDetailLookup::Failed(error),
                });
            }
            lookups
        })
    }
    fn song_availability<'a>(&'a self, _track: &'a Track) -> BoxFuture<'a, Value> {
        Box::pin(async { json!({"state":"unknown"}) })
    }
    fn song_page_url<'a>(&'a self, _track: &'a Track) -> BoxFuture<'a, Option<String>> {
        Box::pin(async { None })
    }
    fn album<'a>(&'a self, _album: &'a OnlineId) -> BoxFuture<'a, Result<Collection, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("album details")) })
    }
    fn album_tracks<'a>(&'a self, album: &'a OnlineId, _limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async move {
            let collection = Collection {
                updated_at: None,
                tracks_updated_at: None,
                provider: album.provider.clone(),
                id: album.id.clone(),
                kind: CollectionKind::Album,
                name: String::new(),
                cover_url: None,
                track_count: None,
                album_count: None,
                creator: None,
                description: None,
                published: None,
                play_count: None,
                owned: false,
                rank_range: None,
            };
            let detail = self.collection_detail(&collection).await?;
            let total = detail.tracks.len() as u64;
            Ok(Page { items: detail.tracks, total: Some(total), has_more: false, next_offset: offset + total as u32 })
        })
    }
    /// The levels this platform tells apart, lowest first; without one it is `UNLISTED_AUDIO_QUALITY_LEVELS`.
    fn audio_quality_levels(&self) -> &'static [AudioQuality] {
        &UNLISTED_AUDIO_QUALITY_LEVELS
    }
    fn playback_quality_ceiling(&self) -> Option<AudioQuality> {
        self.audio_quality_levels().iter().copied().max()
    }
    fn audio_source<'a>(
        &'a self,
        song: &'a OnlineId,
        quality: AudioQuality,
    ) -> BoxFuture<'a, Result<AudioSource, OmniError>>;
    /// The song's file when the platform hands it out itself (decrypted) instead of at an address; `None` for
    /// platforms whose `audio_source` is downloaded.
    fn audio_file<'a>(
        &'a self,
        _song: &'a OnlineId,
        _quality: AudioQuality,
    ) -> Option<BoxFuture<'a, Result<AudioFile, OmniError>>> {
        None
    }
    /// The song as a progressive producer when the platform decrypts or otherwise generates the
    /// file itself. Omni owns the disk file and `Download` publication; the provider only writes bytes.
    fn streaming_audio_file<'a>(
        &'a self,
        _song: &'a OnlineId,
        _quality: AudioQuality,
    ) -> Option<BoxFuture<'a, Result<StreamingAudioFile, OmniError>>> {
        None
    }
    fn lyrics<'a>(&'a self, song: &'a OnlineId) -> BoxFuture<'a, Result<Option<ProviderLyrics>, OmniError>>;
    /// The stretches the platform marks as chorus (`getChorusRanges`); none where the platform has no such data.
    fn chorus_ranges<'a>(&'a self, _song: &'a OnlineId) -> BoxFuture<'a, Result<Vec<ChorusRange>, OmniError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// Upstream lyrics@1.getArtistAliases: other names the platform lists these artists under,
    /// keyed by artist id — the lyric match rescores near candidates with them. Platforms
    /// without such data answer empty.
    fn artist_aliases<'a>(
        &'a self,
        artist_ids: &'a [String],
    ) -> BoxFuture<'a, Result<std::collections::HashMap<String, Vec<String>>, OmniError>> {
        let _ = artist_ids;
        Box::pin(async { Ok(std::collections::HashMap::new()) })
    }
    fn login_methods(&self) -> &'static [LoginMethod] {
        &[]
    }
    fn cancel_login(&self) {}
    fn login_code(&self) -> BoxFuture<'_, Result<LoginCode, OmniError>>;
    fn login_code_with_method(&self, method: &str) -> BoxFuture<'_, Result<LoginCode, OmniError>> {
        if method.is_empty() {
            self.login_code()
        } else {
            Box::pin(async { Err(OmniError::Unsupported("login method")) })
        }
    }
    fn check_login<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<LoginState, OmniError>>;
    /// The signed-in account, or `None` when the session is missing or ran out.
    fn account(&self) -> BoxFuture<'_, Result<Option<Account>, OmniError>>;
    /// Tells the platform and drops the session held in memory, whatever it answers.
    fn logout(&self) -> BoxFuture<'_, Result<(), OmniError>>;
    /// The session to keep, serialised; `None` when nobody is signed in.
    fn session(&self) -> Option<String>;
    fn restore_session(&self, saved: &str) -> Result<(), OmniError>;
    /// Providers with internally refreshed credentials install Omni's persistence hook here.
    fn set_session_update_hook(&self, _hook: SessionUpdateHook) {}
    fn user_playlists<'a>(&'a self, user: &'a str) -> BoxFuture<'a, Result<Vec<Collection>, OmniError>>;
    /// One page of the account's playlists (`library@1.getUserPlaylists`). The default answers
    /// the unpaged member as a single whole page — providers that read pages override it.
    fn user_playlists_page<'a>(&'a self, user: &'a str, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async move {
            let _ = (limit, offset);
            let items = self.user_playlists(user).await?;
            let count = items.len() as u32;
            Ok(Page { items, total: None, has_more: false, next_offset: count })
        })
    }
    /// The entry of the account's cloud songs (`library@1.getCloudCollection`); upstream's
    /// missing member answers none.
    fn cloud_collection<'a>(&'a self, _account: &'a Account) -> BoxFuture<'a, Result<Option<Collection>, OmniError>> {
        Box::pin(async { Ok(None) })
    }
    /// The entries of the account's listening ranking, one a span (`library@1.getListeningRankCollections`).
    fn listening_rank_collections<'a>(&'a self, _account: &'a Account) -> BoxFuture<'a, Result<Vec<Collection>, OmniError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn collection_detail<'a>(
        &'a self,
        collection: &'a Collection,
    ) -> BoxFuture<'a, Result<CollectionDetail, OmniError>>;
    /// A playlist's songs, paged (`catalog@1.getPlaylistTracks`). Upstream's missing-member
    /// answer is an empty page, not an error — a source without the member simply has no
    /// readable playlists.
    fn playlist_tracks<'a>(
        &'a self,
        collection: &'a Collection,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        let _ = (collection, limit);
        Box::pin(async move { Ok(Page::empty(offset)) })
    }
    /// `catalog@1.getCloudTracks` — the account's cloud songs, paged; empty where the source
    /// has no cloud list, exactly as upstream's missing-member answer.
    fn cloud_tracks<'a>(&'a self, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        let _ = limit;
        Box::pin(async move { Ok(Page::empty(offset)) })
    }
    /// `catalog@1.getListeningRankTracks` — the listening ranking's songs, paged.
    fn listening_rank_tracks<'a>(&'a self, range: &'a str, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        let _ = (range, limit);
        Box::pin(async move { Ok(Page::empty(offset)) })
    }
    /// `catalog@1.getSubscriptionStatus` — whether the account saved this playlist or album;
    /// upstream's missing member answers false.
    fn subscription_status<'a>(&'a self, collection: &'a Collection) -> BoxFuture<'a, Result<bool, OmniError>> {
        let _ = collection;
        Box::pin(async { Ok(false) })
    }
    /// `catalog@1.resolveSongCatalogRefs` — the source fills in where a song's album and artists
    /// open in its catalog; the song crosses as JSON exactly as upstream passes it. Sources
    /// without the member answer the song unchanged.
    fn resolve_catalog_refs<'a>(&'a self, song: Value) -> BoxFuture<'a, Result<Value, OmniError>> {
        Box::pin(async move { Ok(song) })
    }
    /// Saves (`true`) or unsaves a playlist or an album for the signed-in account.
    fn set_subscribed<'a>(
        &'a self,
        collection: &'a Collection,
        subscribed: bool,
    ) -> BoxFuture<'a, Result<(), OmniError>>;
    fn favorite_albums(&self) -> BoxFuture<'_, Result<Vec<Collection>, OmniError>>;
    fn radio_feed(&self, limit: u32) -> BoxFuture<'_, Result<RadioFeed, OmniError>>;
    /// Upstream `recommendations.getPersonalFm(options)`: one batch of FM songs for the mode/scene
    /// selection, a plain batch when the options name the default mode. Providers without modes
    /// answer their plain batch and never see the picker (`capabilities.personal_fm_modes`).
    fn personal_fm<'a>(
        &'a self,
        _options: Option<&'a PersonalFmRequestOptions>,
    ) -> BoxFuture<'a, Result<Vec<Track>, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("personal fm modes")) })
    }
    /// Upstream `recommendations.getPersonalFmCatalog()` without a station: the catalogue the
    /// picker offers. Empty where the provider has no modes.
    fn personal_fm_catalog(&self) -> PersonalFmCatalogRef {
        std::sync::Arc::new(EMPTY_PERSONAL_FM_CATALOG.clone())
    }
    /// Whether the platform has daily songs at all (`supportsDailySongs`); the radio tab shows no card otherwise.
    fn has_daily_songs(&self) -> bool {
        true
    }
    fn explore(&self) -> BoxFuture<'_, Result<Vec<ExploreSection>, OmniError>>;
    /// The address of `url` resized to `px` square on the platform's image CDN, when `url` is on it.
    fn sized_cover(&self, url: &str, px: u32) -> Option<String>;
    /// What the platform does with songs and playlists; all false unless a provider implements it.
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }
    /// Likes or unlikes a song for the signed-in account (`mutations.likeSong`).
    fn like_song<'a>(&'a self, _song: &'a OnlineId, _liked: bool) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("liking songs")) })
    }
    /// The ids the account's liked list holds (`library.getLikedSongIds`); `None` where the platform reads none.
    fn liked_song_ids(&self) -> BoxFuture<'_, Result<Option<Vec<String>>, OmniError>> {
        Box::pin(async { Ok(None) })
    }
    /// Adds (`add`) songs to or removes them from one of the account's own playlists
    /// (`mutations.updatePlaylistTracks`). The songs carry the ids this provider gave them.
    fn update_playlist_tracks<'a>(
        &'a self,
        _playlist: &'a Collection,
        _songs: &'a [OnlineId],
        _add: bool,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("playlist track mutations")) })
    }

    /// `recommendations.dislikeSong`: the daily-recommendation "dislike and swap one" write.
    /// The default answers Unsupported exactly as upstream's absent optional method gates the
    /// capability closed (`Boolean(provider?.recommendations?.dislikeSong)`).
    fn dislike_song<'a>(&'a self, _song: &'a OnlineId) -> BoxFuture<'a, Result<DislikeOutcome, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("recommendation-dislike")) })
    }

    /// Renames one of the account's own playlists. Upstream has no omni-level primitive for this —
    /// the library mutation ports route it to navidrome's `updatePlaylist` or the local folia
    /// playlist storage, and online-provider playlists can never be renamed. Providers backed by a
    /// renamable server (navidrome) implement it; the default is upstream's absent optional port
    /// method answering unsupported.
    fn rename_playlist<'a>(&'a self, _playlist: &'a Collection, _name: &'a str) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("collection-rename")) })
    }

    /// Deletes one of the account's own playlists — the same upstream shape as `rename_playlist`.
    fn delete_playlist<'a>(&'a self, _playlist: &'a Collection) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("collection-delete")) })
    }
    /// Makes a playlist for the signed-in account (`mutations.createPlaylist`).
    fn create_playlist(&self, _name: &str) -> BoxFuture<'_, Result<Collection, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("creating playlists")) })
    }

    /// `explore.getSectionItems`: a section's further entries. Upstream's facade answers
    /// `{ items: [] }` when the provider or the member is absent (omni.ts:1225
    /// `provider.explore?.getSectionItems?.(cursor) ?? { items: [] }`), so the default is an
    /// empty page rather than an error; a member that exists and fails still errors.
    fn explore_section_items<'a>(&'a self, _cursor: &'a str) -> BoxFuture<'a, Result<ExploreItemsPage, OmniError>> {
        Box::pin(async { Ok(ExploreItemsPage::default()) })
    }

    /// `recommendations.getHistoryEntries` — the days of earlier recommendations, as entries.
    /// Absent member answers empty upstream (`?? []`).
    fn recommendation_history_entries(&self) -> BoxFuture<'_, Result<Vec<HistoryEntry>, OmniError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// `recommendations.getHistoryDates` — the days of earlier recommendations. Same empty default.
    fn recommendation_history_dates(&self) -> BoxFuture<'_, Result<Vec<String>, OmniError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// `recommendations.getHistorySongs` — the songs of one earlier day. The entry crosses as
    /// JSON exactly as upstream passes it (the object or the string). Same empty default.
    fn recommendation_history_songs<'a>(&'a self, _entry: &'a serde_json::Value) -> BoxFuture<'a, Result<Vec<Track>, OmniError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// `recommendations.getDailyStyleGroups` — the style groups today's songs can be narrowed
    /// to. Absent member answers empty upstream.
    fn daily_style_groups(&self) -> BoxFuture<'_, Result<Vec<DailyStyleGroup>, OmniError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// `recommendations.getDailyStyleSongs` — today's songs of the picked styles. Absent member
    /// answers `{ songs: [], selection: null }` upstream.
    fn daily_style_songs(&self) -> BoxFuture<'_, Result<DailyStyleSongs, OmniError>> {
        Box::pin(async { Ok(DailyStyleSongs::default()) })
    }

    /// `recommendations.setDailyStyle` — picks styles. Upstream throws unsupported when the
    /// member is absent (omni.ts:1163), so the default is an error here.
    fn set_daily_style<'a>(&'a self, _selection: &'a DailyStyleSelection) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("daily-styles")) })
    }

    /// `recommendations.getRecommendationPreferences` — the account's recommendation
    /// preferences. Upstream gates on the provider declaring both preference members and throws
    /// unsupported otherwise, so the default is an error.
    fn recommendation_preferences(&self) -> BoxFuture<'_, Result<crate::RecommendationPreferences, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("recommendation-preferences")) })
    }

    /// `recommendations.saveRecommendationPreferences` — saves what changed; the changes cross
    /// as JSON exactly as upstream's `Record<string, string | number>`. Answers `confirmed`
    /// (`false` when the provider read back something else). Same unsupported default.
    fn save_recommendation_preferences<'a>(&'a self, _changes: &'a serde_json::Value) -> BoxFuture<'a, Result<bool, OmniError>> {
        Box::pin(async { Err(OmniError::Unsupported("recommendation-preferences")) })
    }
}

/// Called by a provider after its serializable session changed inside the provider.
pub type SessionUpdateHook = Arc<dyn Fn() + Send + Sync>;

/// Shared hook holder for provider clients whose credentials rotate behind Omni's back.
#[derive(Default)]
pub(crate) struct SessionUpdateNotifier {
    hook: std::sync::Mutex<Option<SessionUpdateHook>>,
}

impl SessionUpdateNotifier {
    pub(crate) fn set(&self, hook: SessionUpdateHook) {
        *self.hook.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(hook);
    }

    pub(crate) fn notify(&self) {
        let hook = self.hook.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        if let Some(hook) = hook {
            hook();
        }
    }
}

type SessionWriter = Arc<dyn Fn(&str, Option<&str>) -> Result<(), OmniError> + Send + Sync>;

#[derive(Default)]
struct SessionSaveQueue {
    dirty: HashSet<&'static str>,
    scheduled: bool,
}

/// Debounced keyring persistence for sessions that rotate inside providers. Writes are
/// serialized and coalesced so rapid access-token rotations produce one vault write, while a
/// sign-out still removes the credential instead of leaving a stale one behind.
struct SessionPersistence {
    writer: SessionWriter,
    queue: parking_lot::Mutex<SessionSaveQueue>,
    written: parking_lot::Mutex<HashMap<&'static str, Option<String>>>,
    writing: parking_lot::Mutex<()>,
    debounce: Duration,
}

impl SessionPersistence {
    fn system(service: String) -> Self {
        Self::new(
            Arc::new(move |provider, value| match value {
                Some(value) => session::save(&service, provider, value),
                None => session::delete(&service, provider),
            }),
            Duration::from_millis(750),
        )
    }

    fn new(writer: SessionWriter, debounce: Duration) -> Self {
        Self {
            writer,
            queue: parking_lot::Mutex::new(SessionSaveQueue::default()),
            written: parking_lot::Mutex::new(HashMap::new()),
            writing: parking_lot::Mutex::new(()),
            debounce,
        }
    }

    fn note(self: &Arc<Self>, provider: &'static str, providers: std::sync::Weak<Vec<Box<dyn Provider>>>) {
        let schedule = {
            let mut queue = self.queue.lock();
            queue.dirty.insert(provider);
            if queue.scheduled {
                false
            } else {
                queue.scheduled = true;
                true
            }
        };
        if !schedule {
            return;
        }
        let persistence = Arc::clone(self);
        if let Err(err) = std::thread::Builder::new()
            .name(format!("folia-session-save-{provider}"))
            .spawn(move || persistence.save_worker(providers))
        {
            self.queue.lock().scheduled = false;
            tracing::warn!(error = &err as &dyn std::error::Error, provider, "session save worker could not start");
        }
    }

    fn save_worker(self: Arc<Self>, providers: std::sync::Weak<Vec<Box<dyn Provider>>>) {
        loop {
            std::thread::sleep(self.debounce);
            let batch = {
                let mut queue = self.queue.lock();
                if queue.dirty.is_empty() {
                    queue.scheduled = false;
                    return;
                }
                queue.dirty.drain().collect::<Vec<_>>()
            };
            let Some(providers) = providers.upgrade() else {
                self.queue.lock().scheduled = false;
                return;
            };
            for id in batch {
                let Some(provider) = providers.iter().find(|provider| provider.id() == id) else { continue };
                if let Err(err) = self.persist(id, provider.as_ref()) {
                    tracing::warn!(
                        error = &err as &dyn std::error::Error,
                        provider = id,
                        "rotated session could not be kept"
                    );
                }
            }
        }
    }

    /// Writes the current serializable session unless this exact value is already what Omni wrote.
    fn persist(&self, provider: &'static str, target: &dyn Provider) -> Result<(), OmniError> {
        let _turn = self.writing.lock();
        let value = target.session();
        if self.written.lock().get(provider) == Some(&value) {
            return Ok(());
        }
        (self.writer)(provider, value.as_deref())?;
        self.written.lock().insert(provider, value);
        Ok(())
    }

    fn record(&self, provider: &'static str, value: Option<String>) {
        self.written.lock().insert(provider, value);
    }

    fn delete(&self, provider: &'static str) -> Result<(), OmniError> {
        let _turn = self.writing.lock();
        if self.written.lock().get(provider) == Some(&None) {
            return Ok(());
        }
        (self.writer)(provider, None)?;
        self.written.lock().insert(provider, None);
        Ok(())
    }
}

fn install_session_hooks(providers: &Arc<Vec<Box<dyn Provider>>>, persistence: &Arc<SessionPersistence>) {
    for provider in providers.iter() {
        let id = provider.id();
        let providers = Arc::downgrade(providers);
        let persistence = Arc::clone(persistence);
        provider.set_session_update_hook(Arc::new(move || persistence.note(id, providers.clone())));
    }
}

/// Cover downloads at once: what a browser opens to one host, so the first screen of tiles does not queue dozens.
const COVER_DOWNLOADS: usize = 6;
/// Progressive stream downloads at once for hosts that refuse overlapping consumers. googlevideo
/// answers a second fast consumer — even of a different video — with 403 past the first piece, and
/// the refusal outlasts the overlap, so exactly one such download may run at a time app-wide.
const EXCLUSIVE_DOWNLOADS: usize = 1;
type CoverLocks = parking_lot::Mutex<std::collections::HashMap<PathBuf, std::sync::Weak<tokio::sync::Mutex<()>>>>;

fn cross_provider_mode_bits(mode: CrossProviderMode) -> u8 {
    match mode {
        CrossProviderMode::Off => 0,
        CrossProviderMode::Fallback => 1,
        CrossProviderMode::PreferYtm => 2,
        CrossProviderMode::BestQuality => 3,
    }
}

fn cross_provider_mode_from_bits(bits: u8) -> CrossProviderMode {
    match bits {
        0 => CrossProviderMode::Off,
        2 => CrossProviderMode::PreferYtm,
        3 => CrossProviderMode::BestQuality,
        _ => CrossProviderMode::Fallback,
    }
}

#[derive(Clone)]
pub struct Omni {
    providers: Arc<Vec<Box<dyn Provider>>>,
    dynamic_providers: Arc<parking_lot::RwLock<Vec<Arc<dyn Provider>>>>,
    source_declarations: Arc<parking_lot::RwLock<SourceDeclarations>>,
    source_states: Arc<parking_lot::RwLock<std::collections::BTreeMap<String, String>>>,
    chosen_provider_id: Arc<parking_lot::RwLock<String>>,
    active_provider_id: Arc<parking_lot::RwLock<String>>,
    provider_accounts: Arc<parking_lot::RwLock<std::collections::BTreeMap<String, OmniProviderAccount>>>,
    http: reqwest::Client,
    cache: Arc<cache_location::CacheLocation>,
    keyring_service: String,
    covers: Arc<tokio::sync::Semaphore>,
    cover_locks: Arc<CoverLocks>,
    sources: Arc<lx::Sources>,
    audio_cache: Arc<audio_cache::AudioCache>,
    disk_cache: Arc<audio_cache::DiskCache>,
    report_gate: Arc<reporting::ReportGate>,
    session_persistence: Arc<SessionPersistence>,
    lrclib: Arc<dyn lrclib::LrclibLookup>,
    hide_explicit: Arc<AtomicBool>,
    cross_provider_mode: Arc<AtomicU8>,
    /// One-permit gate serializing downloads off single-consumer hosts (googlevideo class):
    /// a playing track's stream, an automix preload and a skipped track still finishing in the
    /// background must never overlap, because the overlap itself is what the host refuses.
    stream_gate: Arc<tokio::sync::Semaphore>,
    #[cfg(feature = "test-utils")]
    single_consumer_override: bool,
}

#[derive(Clone)]
enum ProviderRef<'a> {
    Native(&'a dyn Provider),
    Dynamic(Arc<dyn Provider>),
}

impl<'a> std::ops::Deref for ProviderRef<'a> {
    type Target = dyn Provider + 'a;
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Native(provider) => *provider,
            Self::Dynamic(provider) => provider.as_ref(),
        }
    }
}

impl Omni {
    /// Registers every provider compiled in; downloads go under `cache_dir/audio`, sessions under `keyring_service`.
    pub fn new(cache_dir: PathBuf, keyring_service: String) -> Result<Self, OmniError> {
        #[cfg(test)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = folia_store::apply_active_proxy(reqwest::Client::builder())
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36")
            .build()?;
        let covers = Arc::new(tokio::sync::Semaphore::new(COVER_DOWNLOADS));
        let providers = Arc::new(providers::all(&http));
        let session_persistence = Arc::new(SessionPersistence::system(keyring_service.clone()));
        install_session_hooks(&providers, &session_persistence);
        Ok(Self {
            providers,
            dynamic_providers: Arc::default(),
            source_declarations: Arc::default(),
            source_states: Arc::default(),
            chosen_provider_id: Arc::default(),
            active_provider_id: Arc::default(),
            provider_accounts: Arc::default(),
            lrclib: Arc::new(lrclib::Lrclib::new(http.clone())),
            http,
            cache: Arc::new(cache_location::CacheLocation::new(cache_dir.clone())),
            keyring_service,
            covers,
            cover_locks: Arc::default(),
            sources: Arc::default(),
            audio_cache: Arc::default(),
            disk_cache: Arc::new(audio_cache::DiskCache::new(cache_dir.clone())),
            report_gate: Arc::default(),
            session_persistence,
            hide_explicit: Arc::default(),
            cross_provider_mode: Arc::new(AtomicU8::new(cross_provider_mode_bits(CrossProviderMode::default()))),
            stream_gate: Arc::new(tokio::sync::Semaphore::new(EXCLUSIVE_DOWNLOADS)),
            #[cfg(feature = "test-utils")]
            single_consumer_override: false,
        })
    }

    #[cfg(feature = "test-utils")]
    pub fn with_single_consumer_override_for_tests(mut self) -> Self {
        self.single_consumer_override = true;
        self
    }

    #[cfg(feature = "test-utils")]
    fn force_single_consumer(&self) -> bool {
        self.single_consumer_override
    }

    #[cfg(not(feature = "test-utils"))]
    fn force_single_consumer(&self) -> bool {
        false
    }

    /// Sets whether newly read online listings leave out tracks marked explicit.
    pub fn set_hide_explicit(&self, hide: bool) {
        self.hide_explicit.store(hide, Ordering::Relaxed);
    }

    pub(crate) fn explicit_hidden(&self) -> bool {
        self.hide_explicit.load(Ordering::Relaxed)
    }

    pub fn set_cross_provider_mode(&self, mode: CrossProviderMode) {
        self.cross_provider_mode.store(cross_provider_mode_bits(mode), Ordering::Relaxed);
        self.audio_cache.invalidate();
    }

    pub fn cross_provider_mode(&self) -> CrossProviderMode {
        cross_provider_mode_from_bits(self.cross_provider_mode.load(Ordering::Relaxed))
    }

    pub(crate) fn filter_explicit(&self, tracks: Vec<Track>) -> Vec<Track> {
        folia_core::filter_tracks(tracks, self.explicit_hidden())
    }

    fn filter_page(&self, mut page: Page<Track>) -> Page<Track> {
        page.items = self.filter_explicit(page.items);
        page
    }

    /// Uses an explicit provider registry, for embedders supplying their own native platforms.
    pub fn with_providers(
        cache_dir: PathBuf,
        keyring_service: String,
        providers: Vec<Box<dyn Provider>>,
    ) -> Result<Self, OmniError> {
        let mut omni = Self::new(cache_dir, keyring_service)?;
        let providers = Arc::new(providers);
        install_session_hooks(&providers, &omni.session_persistence);
        omni.providers = providers;
        Ok(omni)
    }

    #[cfg(test)]
    fn use_session_writer_for_test(&mut self, writer: SessionWriter, debounce: Duration) {
        self.session_persistence = Arc::new(SessionPersistence::new(writer, debounce));
        let providers = self.providers.clone();
        install_session_hooks(&providers, &self.session_persistence);
    }

    /// Loads and migrates the source domain, then starts every enabled script independently on background workers.
    pub fn restore_sources(
        &self,
        store: folia_store::Store,
        data_dir: PathBuf,
    ) -> Result<lx::SourceSettings, lx::SourceError> {
        let result = self.sources.restore(store, data_dir, self.http.clone());
        self.audio_cache.invalidate();
        result
    }

    pub fn custom_sources(&self) -> lx::SourceSettings {
        self.sources.list()
    }

    /// Whether audio is restricted to the enabled custom sources.
    pub fn custom_source_only(&self) -> bool {
        self.sources.custom_only()
    }

    /// Persists custom-only playback and invalidates work prepared under the previous routing policy.
    pub fn set_custom_source_only(&self, custom_only: bool) -> Result<lx::SourceSettings, lx::SourceError> {
        let settings = self.sources.set_custom_only(custom_only)?;
        self.audio_cache.invalidate();
        Ok(settings)
    }

    pub fn import_source(&self, path: &Path) -> Result<lx::SourceSettings, lx::SourceError> {
        self.sources.import(path, self.http.clone())
    }

    /// Downloads an HTTP(S) script and imports it through the same bounded validation as a file.
    pub async fn import_source_url(&self, url: &str) -> Result<lx::SourceSettings, lx::SourceError> {
        let url = url.trim();
        if url.len() > 8192 || url.chars().any(char::is_whitespace) {
            return Err(lx::SourceError::Url);
        }
        let url = reqwest::Url::parse(url).map_err(|_| lx::SourceError::Url)?;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
            return Err(lx::SourceError::Url);
        }
        let download_error = |err: reqwest::Error| {
            if err.is_timeout() { lx::SourceError::Timeout } else { lx::SourceError::Http(err.without_url()) }
        };
        let mut response = self
            .http
            .get(url)
            .timeout(std::time::Duration::from_secs(20))
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(download_error)?;
        if response.content_length().is_some_and(|n| n > lx::SCRIPT_BYTES as u64) {
            return Err(lx::SourceError::Limit);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(download_error)? {
            if bytes.len() + chunk.len() > lx::SCRIPT_BYTES {
                return Err(lx::SourceError::Limit);
            }
            bytes.extend_from_slice(&chunk);
        }
        let code = String::from_utf8(bytes).map_err(|_| lx::SourceError::Header)?;
        let (sources, http) = (self.sources.clone(), self.http.clone());
        tokio::task::spawn_blocking(move || sources.import_text(code, http))
            .await
            .map_err(|_| lx::SourceError::Stopped)?
    }

    pub fn enable_source(&self, id: &str, enabled: bool) -> Result<lx::SourceSettings, lx::SourceError> {
        self.audio_cache.invalidate();
        self.sources.enable(id, enabled, self.http.clone())
    }

    /// Changes the source's position in the playback fallback order without restarting any script.
    pub fn move_source(&self, id: &str, index: usize) -> Result<lx::SourceSettings, lx::SourceError> {
        self.audio_cache.invalidate();
        self.sources.move_to(id, index)
    }

    pub fn remove_source(&self, id: &str) -> Result<lx::SourceSettings, lx::SourceError> {
        self.audio_cache.invalidate();
        self.sources.remove(id)
    }

    pub fn source_update_alerts(&self) -> Vec<(String, lx::UpdateAlert)> {
        self.sources.take_alerts()
    }

    /// Sources that can exact-map this origin provider's rows for playVia (`listSongCounterpartTargets` upstream).
    pub fn play_via_targets(&self, origin_provider: &str) -> Vec<PlayViaTarget> {
        let Some(platform) = lx_platform_of_source(origin_provider) else { return Vec::new() };
        let settings = self.sources.list();
        if settings.scripts.is_empty() {
            return vec![PlayViaTarget {
                source_id: LX_MUSIC_PROVIDER.to_owned(),
                unavailable: Some(PlayViaUnavailable::NotConfigured),
            }];
        }
        if settings.enabled.is_empty() || self.sources.active(platform).is_empty() {
            return Vec::new();
        }
        vec![PlayViaTarget { source_id: LX_MUSIC_PROVIDER.to_owned(), unavailable: None }]
    }

    /// Answers aligned exact counterparts for a playVia target (`resolveSongCounterparts` upstream).
    /// The LX conversion is identifier-only and therefore synchronous internally; the async facade
    /// matches the upstream resolver and leaves room for providers with a real request.
    pub async fn resolve_counterparts(&self, target: &str, tracks: &[Track]) -> CounterpartsAnswer {
        if target != LX_MUSIC_PROVIDER {
            let reason = if self.provider(target).is_ok() {
                PlayViaUnavailable::Unsupported
            } else {
                PlayViaUnavailable::NotRegistered
            };
            return CounterpartsAnswer::unavailable(tracks.len(), reason);
        }
        let settings = self.sources.list();
        if settings.scripts.is_empty() {
            return CounterpartsAnswer::unavailable(tracks.len(), PlayViaUnavailable::NotConfigured);
        }
        if settings.enabled.is_empty() {
            return CounterpartsAnswer::unavailable(tracks.len(), PlayViaUnavailable::SwitchedOff);
        }
        let platforms: Vec<&str> =
            ["wy", "tx", "kg"].into_iter().filter(|platform| !self.sources.active(platform).is_empty()).collect();
        if platforms.is_empty() {
            return CounterpartsAnswer::unavailable(tracks.len(), PlayViaUnavailable::Unsupported);
        }
        let mut asked = 0usize;
        let answers = tracks
            .iter()
            .map(|track| {
                let eligible = track
                    .online
                    .as_ref()
                    .and_then(|song| lx_platform_of_source(&song.provider))
                    .is_some_and(|platform| platforms.contains(&platform));
                if eligible {
                    asked += 1;
                    lxmusic_counterpart(track, &platforms)
                } else {
                    None
                }
            })
            .collect();
        CounterpartsAnswer { tracks: answers, unavailable: None, asked, failed: 0 }
    }

    /// Tries enabled scripts in list order, lowering quality within each before moving to the next source.
    pub async fn resolve_audio_source(
        &self,
        track: &Track,
        preference: AudioQuality,
    ) -> Result<AudioSource, OmniError> {
        let song = track.online.as_ref().ok_or(OmniError::Unavailable)?;
        if song.provider == LX_MUSIC_PROVIDER {
            let info = counterparts::lxmusic_music_info(track).ok_or(OmniError::Unavailable)?;
            for (id, script) in self.sources.active(info.source) {
                if let Some(source) = Self::custom_audio_source(&id, &script, &info, preference).await {
                    return Ok(source);
                }
            }
            return Err(OmniError::CustomSourceUnavailable);
        }
        let provider = self.provider(&song.provider)?;
        if let Some(info) = provider.lx_music_info(track) {
            for (id, script) in self.sources.active(info.source) {
                if let Some(source) = Self::custom_audio_source(&id, &script, &info, preference).await {
                    return Ok(source);
                }
            }
        }
        self.allow_native_audio()?;
        tracing::info!(provider = song.provider, "resolving audio through native platform");
        let result = provider.audio_source(song, resolve_quality(provider.audio_quality_levels(), preference)).await;
        self.allow_native_audio()?;
        result
    }

    fn allow_native_audio(&self) -> Result<(), OmniError> {
        if self.sources.custom_only() { Err(OmniError::CustomSourceUnavailable) } else { Ok(()) }
    }

    async fn custom_audio_source(
        id: &str,
        script: &lx::Script,
        info: &lx::MusicInfo,
        preference: AudioQuality,
    ) -> Option<AudioSource> {
        let capability = script.sources().get(info.source)?;
        for quality in folia_core::UNLISTED_AUDIO_QUALITY_LEVELS.into_iter().rev().filter(|q| *q <= preference) {
            let name = lx::quality_name(quality);
            if !capability.qualitys.iter().any(|q| q == name) {
                continue;
            }
            match script.music_url(info.source, name, info.data.clone()).await {
                Ok(url) => {
                    tracing::info!(
                        source = id,
                        provider = info.source,
                        quality = name,
                        "audio resolved through custom source"
                    );
                    return Some(AudioSource {
                        url,
                        extension: if quality >= AudioQuality::Lossless { "flac" } else { "mp3" }.into(),
                        preview: false,
                clip_start_ms: None,
                        level: quality,
                        replay_gain: None,
                    });
                }
                Err(err) => {
                    tracing::warn!(
                        source = id,
                        provider = info.source,
                        quality = name,
                        error = &err as &dyn std::error::Error,
                        "custom source failed; lowering quality or trying the next source"
                    );
                    if matches!(err, lx::SourceError::Timeout | lx::SourceError::Memory | lx::SourceError::Stopped) {
                        break;
                    }
                }
            }
        }
        tracing::info!(
            source = id,
            provider = info.source,
            "custom source quality chain exhausted; trying the next source"
        );
        None
    }

    /// Replaces Omni's live view of the source-state table. Absent means enabled, exactly as upstream's
    /// sourceStates.ts; runtime source mods' per-source defaults have already been materialized by the mod loader.
    pub fn set_source_states(&self, states: std::collections::BTreeMap<String, String>) {
        *self.source_states.write() = states;
    }

    pub fn source_state(&self, provider: &str) -> String {
        self.source_states.read().get(provider).cloned().unwrap_or_else(|| "enabled".to_owned())
    }

    /// Whether the interface may show or use the source as a music provider. Matching-only sources stay
    /// registered for lyric/metadata matching but are not shown, signed in, searched, explored or played.
    pub fn is_source_shown(&self, provider: &str) -> bool {
        self.source_state(provider) == "enabled"
    }

    /// Registered providers visible as music providers, in registration order.
    pub fn shown_providers(&self) -> Vec<(&'static str, &'static str)> {
        self.providers().into_iter().filter(|(id, _)| self.is_source_shown(id)).collect()
    }

    /// Registered providers the lyric/metadata matcher may still ask, including matching-only sources.
    pub fn matching_providers(&self) -> Vec<(&'static str, &'static str)> {
        self.providers().into_iter().filter(|(id, _)| self.source_state(id) != "disabled").collect()
    }

    /// The listener's stored provider choice. Selection UI is a host surface; Omni keeps the same distinction
    /// between a stored choice and the fallback currently in effect.
    pub fn choose_provider(&self, provider: &str) {
        *self.chosen_provider_id.write() = provider.to_owned();
    }

    /// Resolves upstream's active provider rule on demand: chosen while shown, otherwise the current active one
    /// while still shown, otherwise the first shown provider. A registered but unshown choice is not in effect.
    pub fn active_provider_id(&self) -> String {
        let shown = self.shown_providers();
        let shown_ids = shown.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        let chosen = self.chosen_provider_id.read().clone();
        let current = self.active_provider_id.read().clone();
        let next = crate::online_provider_account_store::resolve_effective_provider_id(&chosen, &shown_ids, &current);
        let settled = if shown_ids.contains(&next.as_str()) || self.provider(&next).is_err() { next } else { String::new() };
        *self.active_provider_id.write() = settled.clone();
        settled
    }

    pub fn provider_requires_account(&self, provider: &str) -> bool {
        self.provider(provider).is_ok_and(|provider| provider.requires_account())
    }

    pub fn provider_account(&self, provider: &str) -> OmniProviderAccount {
        self.provider_accounts.read().get(provider).cloned().unwrap_or_default()
    }

    /// Refreshes one provider's cached account row. This is the host maintenance path; `folium.account`
    /// itself only reads the cache, as upstream's Omni provider summaries do.
    pub async fn refresh_provider_account(&self, provider: &str) -> Result<(), OmniError> {
        let target = self.shown_provider(provider)?;
        target.refresh_availability().await;
        if !target.requires_account() {
            self.provider_accounts.write().insert(provider.to_owned(), OmniProviderAccount { status: "anonymous".to_owned(), user: None });
            return Ok(());
        }
        let before = self.provider_account(provider);
        let next = match target.account().await {
            Ok(Some(user)) => OmniProviderAccount { status: "authenticated".to_owned(), user: Some(user) },
            Ok(None) => OmniProviderAccount { status: "anonymous".to_owned(), user: None },
            Err(_) if before.user.is_some() => before,
            Err(_) => OmniProviderAccount { status: "error".to_owned(), user: None },
        };
        self.provider_accounts.write().insert(provider.to_owned(), next);
        Ok(())
    }

    /// Reads every shown account-capable provider once. Startup and home entry use the same maintenance
    /// boundary; failures are retained per provider rather than stopping later providers.
    pub async fn refresh_provider_accounts(&self) {
        let ids = self.shown_providers().into_iter().map(|(id, _)| id.to_owned()).collect::<Vec<_>>();
        for id in ids {
            let _ = self.refresh_provider_account(&id).await;
        }
    }

    /// `omni.getProviderSummaries()` projected exactly to Folium's provider DTO shape. Only enabled/shown
    /// sources appear; matching-only sources remain registered for matching but are absent here.
    pub fn folium_provider_summaries(&self) -> Vec<Value> {
        let selected = self.active_provider_id();
        let dynamic = self.dynamic_providers.read();
        self.providers
            .iter()
            .map(|provider| provider.as_ref())
            .chain(dynamic.iter().map(|provider| provider.as_ref()))
            .filter(|provider| self.is_source_shown(provider.id()))
            .map(|provider| {
                let short_name = PLATFORMS
                    .iter()
                    .find(|(id, ..)| *id == provider.id())
                    .map(|(_, _, short, ..)| *short)
                    .unwrap_or_else(|| provider.short_name());
                json!({
                    "providerId": provider.id(),
                    "displayName": provider.display_name(),
                    "shortName": short_name,
                    "origin": if provider.id().starts_with("folium.") { "mod" } else { "host" },
                    "selected": provider.id() == selected,
                    "configured": provider.availability_configured(),
                    "supports": provider.omni_supports().to_json(),
                })
            })
            .collect()
    }

    fn shown_provider(&self, id: &str) -> Result<ProviderRef<'_>, OmniError> {
        let provider = self.provider(id)?;
        if !self.is_source_shown(id) {
            return Err(OmniError::Unavailable);
        }
        Ok(provider)
    }

    /// `(id, display name)` of each provider, in registration order.
    pub fn providers(&self) -> Vec<(&'static str, &'static str)> {
        let dynamic = self.dynamic_providers.read();
        self.providers
            .iter()
            .map(|provider| (provider.id(), provider.display_name()))
            .chain(dynamic.iter().map(|provider| (provider.id(), provider.display_name())))
            .collect()
    }

    /// Declares what a runtime source can contribute to cross-source lyric/metadata matching.
    pub fn declare_source(&self, source_id: &str, declaration: Value) -> u64 {
        self.source_declarations.write().declare(source_id, declaration)
    }

    /// Removes every declaration of a runtime source. Runtime reloads tear sources down wholesale;
    /// per-token replacement is handled by registering the replacement only after teardown.
    pub fn undeclare_source(&self, source_id: &str) {
        self.source_declarations.write().undeclare_source_id(source_id);
    }

    pub fn source_declaration(&self, source_id: &str) -> Option<Value> {
        self.source_declarations.read().get(source_id).cloned()
    }

    pub fn source_declarations(&self) -> Vec<(String, Value)> {
        self.source_declarations.read().list().into_iter().map(|(id, declaration)| (id.to_owned(), declaration.clone())).collect()
    }

    /// Registers a runtime provider such as an approved Folium source. Replacing the same id is fail-closed:
    /// the old provider is removed first, so stale runtime code cannot keep serving calls.
    pub fn add_provider(&self, provider: Arc<dyn Provider>) {
        let id = provider.id().to_owned();
        let mut dynamic = self.dynamic_providers.write();
        dynamic.retain(|existing| existing.id() != id);
        dynamic.push(provider);
        self.audio_cache.invalidate();
    }

    /// Whether an enabled runtime source currently supplies this platform. Native providers are the host's compatibility implementations, not enabled sources on their own.
    pub fn has_dynamic_provider(&self, id: &str) -> bool {
        self.dynamic_providers.read().iter().any(|provider| provider.id() == id)
    }

    /// Removes a dynamically registered provider. Built-in providers are immutable and cannot be removed here.
    pub fn remove_provider(&self, id: &str) -> bool {
        let mut dynamic = self.dynamic_providers.write();
        let before = dynamic.len();
        dynamic.retain(|provider| provider.id() != id);
        let removed = dynamic.len() != before;
        if removed {
            self.audio_cache.invalidate();
        }
        removed
    }

    /// Every platform the original lists, marked available when a provider for it is compiled in.
    pub fn platforms(&self) -> Vec<Platform> {
        PLATFORMS
            .iter()
            .filter(|&&(id, ..)| self.providers.iter().any(|provider| provider.id() == id))
            .map(|&(id, display_name, short_name, letter, color, guest_capable, sign_in, login_title, login_note)| {
                Platform {
                    id,
                    display_name,
                    short_name,
                    letter,
                    color,
                    available: true,
                    guest_capable,
                    sign_in,
                    login_title,
                    login_note,
                }
            })
            .collect()
    }

    #[cfg(feature = "navidrome")]
    fn navidrome_provider(&self) -> Result<&providers::navidrome::Navidrome, OmniError> {
        self.providers
            .iter()
            .find(|provider| provider.id() == "navidrome")
            .ok_or_else(|| OmniError::UnknownProvider("navidrome".to_owned()))?
            .as_any()
            .and_then(|provider| provider.downcast_ref::<providers::navidrome::Navidrome>())
            .ok_or_else(|| OmniError::UnknownProvider("navidrome".to_owned()))
    }

    /// Tests a Navidrome connection and adopts it in memory only after `ping` succeeds.
    /// Persistence is the host's explicit `save_session("navidrome")` decision, as with other providers.
    #[cfg(feature = "navidrome")]
    pub async fn connect_navidrome(
        &self,
        connection: NavidromeConnection,
    ) -> Result<NavidromeServerProfile, OmniError> {
        self.navidrome_provider()?.connect(connection).await
    }

    #[cfg(feature = "navidrome")]
    pub async fn navidrome_server_profile(&self) -> Result<NavidromeServerProfile, OmniError> {
        self.navidrome_provider()?.server_profile().await
    }

    /// The independent source's five-section home overview.
    #[cfg(feature = "navidrome")]
    pub async fn navidrome_home(&self) -> Result<NavidromeHomeData, OmniError> {
        self.navidrome_provider()?.home().await
    }

    #[cfg(feature = "navidrome")]
    pub fn navidrome_connection(&self) -> Option<NavidromeConnection> {
        self.navidrome_provider().ok().and_then(|provider| provider.connection())
    }

    #[cfg(feature = "navidrome")]
    pub fn navidrome_configured(&self) -> bool {
        self.navidrome_provider().is_ok_and(|provider| provider.configured())
    }

    /// Raw original-file stream and a suffix-bearing display filename for HiFi token bridging.
    #[cfg(feature = "navidrome")]
    pub async fn navidrome_hifi_stream(&self, song_id: &str) -> Result<NavidromeHifiStream, OmniError> {
        self.navidrome_provider()?.hifi_stream(song_id).await
    }

    pub async fn song_detail(&self, provider: &str, id: &str) -> Result<Option<Track>, OmniError> {
        self.shown_provider(provider)?.song_detail(id).await
    }

    pub async fn song_details(&self, provider: &str, ids: &[String]) -> Result<Vec<SongDetailLookup>, OmniError> {
        Ok(self.shown_provider(provider)?.song_details(ids).await)
    }

    pub async fn song_availability(&self, track: &Track) -> Result<Value, OmniError> {
        let song = track.online.as_ref().ok_or(OmniError::Unavailable)?;
        Ok(self.shown_provider(&song.provider)?.song_availability(track).await)
    }

    /// The provider's full lyrics answer for host interfaces; the ordinary audio cache projects this down to lines.
    pub async fn provider_lyrics(&self, track: &Track) -> Result<Option<ProviderLyrics>, OmniError> {
        let song = track.online.as_ref().ok_or(OmniError::Unavailable)?;
        self.shown_provider(&song.provider)?.lyrics(song).await
    }

    /// Upstream `lyrics.getSearchAlias`: another title the platform lists the same song under
    /// (its original name, without the display title's translation or version brackets), asked
    /// when the display title finds no word-level lyric. Metadata-derived for qq/kugou/bodian —
    /// their normalization keeps `original_name` on the track; appleMusic's jp-catalog lookup is
    /// a network port not yet implemented, documented in the sweep. Nothing when the platform
    /// lists no other name or it is the display title.
    /// The artist aliases one lyric source lists, for the match's rescoring — upstream
    /// `getMatchArtistAliases`: kept answers are reused (a day for names, an hour for "none"),
    /// and one call asks the source only for the artists no kept answer covers. A source without
    /// the member or a failed ask gives no aliases, without an error, exactly as upstream.
    pub async fn artist_aliases(&self, source: &str, artist_ids: &[String]) -> std::collections::HashMap<String, Vec<String>> {
        use artist_alias_cache::{CACHE, key_of};
        let mut answered: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
        let mut missing: Vec<String> = Vec::new();
        {
            let mut cache = CACHE.lock();
            for id in artist_ids {
                let key = key_of(source, id);
                match cache.read(&key) {
                    Some(aliases) if !aliases.is_empty() => {
                        answered.insert(id.clone(), aliases);
                    }
                    Some(_) => {}
                    None => missing.push(id.clone()),
                }
            }
        }
        if missing.is_empty() {
            return answered;
        }
        let fresh = match self.shown_provider(source) {
            Ok(provider) => provider.artist_aliases(&missing).await.unwrap_or_default(),
            Err(_) => std::collections::HashMap::new(),
        };
        let mut cache = CACHE.lock();
        for id in &missing {
            let aliases = fresh.get(id).cloned().unwrap_or_default();
            if !aliases.is_empty() {
                answered.insert(id.clone(), aliases.clone());
            }
            cache.keep(key_of(source, id), aliases);
        }
        answered
    }

    pub fn lyric_search_alias(&self, track: &Track) -> Option<LyricSearchAlias> {
        let info = track.online_info.as_ref()?;
        let original = info.original_name.as_deref()?.trim();
        if original.is_empty() || original == track.title {
            return None;
        }
        let artist = if info.artists.is_empty() {
            track.artist.clone().unwrap_or_default()
        } else {
            info.artists.iter().map(|artist| artist.name.as_str()).filter(|name| !name.is_empty()).collect::<Vec<_>>().join(", ")
        };
        Some(LyricSearchAlias {
            title: original.to_owned(),
            artist,
            album: track.album.clone(),
        })
    }

    /// The artist as the song's own provider's other-language page names it — upstream
    /// `omni.getAlternateArtistName`. Asked of the song's own provider, not the active one.
    pub async fn alternate_artist_name(&self, track: &Track) -> Option<String> {
        let song = track.online.as_ref()?;
        self.provider(&song.provider).ok()?.alternate_artist_name(track).await.ok().flatten()
    }

    pub async fn song_page_url(&self, track: &Track) -> Result<Option<String>, OmniError> {
        let song = track.online.as_ref().ok_or(OmniError::Unavailable)?;
        Ok(self.shown_provider(&song.provider)?.song_page_url(track).await)
    }

    pub async fn search(&self, provider: &str, query: &str, limit: u32, offset: u32) -> Result<Page<Track>, OmniError> {
        self.shown_provider(provider)?.search_songs(query, limit, offset).await.map(|page| self.filter_page(page))
    }

    /// The song's own platform lyrics first, then LRCLIB by metadata when the platform has none. Platform lyrics
    /// win because they can carry word timing, translations and platform chorus data; LRCLIB is the broad fallback.
    async fn fetch_lyrics(&self, track: &Track) -> Result<Option<Lyrics>, OmniError> {
        let song = track.online.as_ref().ok_or(OmniError::Unavailable)?;
        match self.provider(&song.provider)?.lyrics(song).await {
            Ok(Some(found)) => Ok(Some(self.finish_lyrics(song, found, true).await)),
            Ok(None) => self.fetch_lrclib_lyrics(track, song).await,
            Err(native_error) => match self.fetch_lrclib_lyrics(track, song).await {
                Ok(Some(lyrics)) => {
                    tracing::warn!(
                        provider = %song.provider,
                        song = %song.id,
                        error = &native_error as &dyn std::error::Error,
                        "native lyrics failed; using LRCLIB lyrics"
                    );
                    Ok(Some(lyrics))
                }
                Ok(None) => Err(native_error),
                Err(lrclib_error) => {
                    tracing::warn!(
                        provider = %song.provider,
                        song = %song.id,
                        error = &lrclib_error as &dyn std::error::Error,
                        "LRCLIB fallback failed after native lyrics failure"
                    );
                    Err(native_error)
                }
            },
        }
    }

    async fn fetch_lrclib_lyrics(&self, track: &Track, song: &OnlineId) -> Result<Option<Lyrics>, OmniError> {
        let Some(query) = lrclib::Query::of(track) else { return Ok(None) };
        let Some(found) = self.lrclib.lookup(query).await? else {
            log_chorus(song, ChorusSource::None, 0);
            return Ok(None);
        };
        tracing::info!(provider = %song.provider, song = %song.id, "lyrics found through LRCLIB fallback");
        Ok(Some(self.finish_lyrics(song, found, false).await))
    }

    /// Resolves chorus marks as `getLyrics` does. A cross-source LRCLIB sheet has no platform chorus data, so its
    /// own repeated text is the detection source, matching the original's line-only lyric-source rule.
    async fn finish_lyrics(&self, song: &OnlineId, found: ProviderLyrics, native_ranges: bool) -> Lyrics {
        let ProviderLyrics { mut lyrics, source, .. } = found;
        let ranges = if native_ranges {
            self.chorus_ranges(song).await.unwrap_or_else(|err| {
                tracing::warn!(
                    provider = %song.provider,
                    song = %song.id,
                    error = &err as &dyn std::error::Error,
                    "native chorus request failed; falling back to text detection"
                );
                Vec::new()
            })
        } else {
            Vec::new()
        };
        let mode = resolve_chorus(Some(&mut lyrics), &ranges, source.as_deref());
        log_chorus(song, mode, ranges.len());
        lyrics
    }

    /// The stretches the song's platform marks as chorus (`getChorusRanges`).
    pub async fn chorus_ranges(&self, song: &OnlineId) -> Result<Vec<ChorusRange>, OmniError> {
        self.provider(&song.provider)?.chorus_ranges(song).await
    }

    /// Asks for a sign-in code and draws it as a QR matrix.
    pub async fn login_qr(&self, provider: &str) -> Result<LoginQr, OmniError> {
        self.login_qr_with_method(provider, "").await
    }

    pub fn login_methods(&self, provider: &str) -> Result<&'static [LoginMethod], OmniError> {
        Ok(self.shown_provider(provider)?.login_methods())
    }

    pub fn cancel_login(&self, provider: &str) -> Result<(), OmniError> {
        self.shown_provider(provider)?.cancel_login();
        Ok(())
    }

    pub async fn login_qr_with_method(&self, provider: &str, method: &str) -> Result<LoginQr, OmniError> {
        let code = self.shown_provider(provider)?.login_code_with_method(method).await?;
        match code.content {
            QrContent::Url(url) => LoginQr::encode(code.key, &url),
            QrContent::Png(png) => LoginQr::decode_png(code.key, &png),
            QrContent::Browser(url) => Ok(LoginQr::browser(code.key, url)),
        }
    }

    pub async fn check_login(&self, provider: &str, key: &str) -> Result<LoginState, OmniError> {
        let state = self.shown_provider(provider)?.check_login(key).await?;
        if matches!(state, LoginState::Confirmed) {
            self.audio_cache.invalidate();
        }
        Ok(state)
    }

    pub async fn account(&self, provider: &str) -> Result<Option<Account>, OmniError> {
        self.shown_provider(provider)?.account().await
    }

    /// The sync button's read (`readAccount`): who is signed in and the playlists kept with the account.
    pub async fn sync_account(&self, provider: &str) -> Result<Option<(Account, Vec<Collection>)>, OmniError> {
        let target = self.shown_provider(provider)?;
        let Some(account) = target.account().await? else { return Ok(None) };
        let playlists = target.user_playlists(&account.id).await?;
        Ok(Some((account, playlists)))
    }

    pub async fn logout(&self, provider: &str) -> Result<(), OmniError> {
        self.audio_cache.invalidate();
        self.shown_provider(provider)?.logout().await
    }

    /// Reads the kept session from the system keyring into the provider. Blocking: call it off the UI thread.
    pub fn restore_session(&self, provider: &str) -> Result<bool, OmniError> {
        let target = self.provider(provider)?;
        match session::load(&self.keyring_service, provider)? {
            Some(saved) => {
                target.restore_session(&saved)?;
                self.session_persistence.record(target.id(), target.session());
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// Keeps the provider's session in the system keyring, or removes it when signed out. Blocking.
    pub fn save_session(&self, provider: &str) -> Result<(), OmniError> {
        let target = self.provider(provider)?;
        self.session_persistence.persist(target.id(), &*target)
    }

    /// Removes the kept session from the system keyring. Blocking.
    pub fn forget_session(&self, provider: &str) -> Result<(), OmniError> {
        let target = self.provider(provider)?;
        self.session_persistence.delete(target.id())
    }

    pub async fn user_playlists(&self, provider: &str, user: &str) -> Result<Vec<Collection>, OmniError> {
        self.shown_provider(provider)?.user_playlists(user).await
    }

    /// The account read's playlist walk (`playlistsOf` upstream): pages of `PLAYLIST_PAGE_SIZE`,
    /// on while the page says there is more and the cursor still advances, never past
    /// `PLAYLIST_OFFSET_LIMIT`.
    async fn read_all_user_playlists(&self, provider: &str, user: &str) -> Result<Vec<Collection>, OmniError> {
        let target = self.shown_provider(provider)?;
        let mut collections = Vec::new();
        let (limit, mut offset) = crate::account_read::first_playlist_page();
        loop {
            let page = target.user_playlists_page(user, limit as u32, offset as u32).await?;
            collections.extend(page.items);
            if !crate::account_read::playlist_page_continues(offset, page.has_more, u64::from(page.next_offset)) {
                break;
            }
            offset = u64::from(page.next_offset);
        }
        Ok(collections)
    }

    /// The whole account supply read (`readAccount` upstream): who is signed in, their playlists
    /// walked whole, the cloud entry, the listening ranking's entries and the liked song ids.
    /// Upstream's part-failure rules: the playlists failing fails the read and the liked songs
    /// are not attempted; the cloud entry, the ranking and the liked songs each fail isolated —
    /// the part reports `None`/empty here and the host keeps what it held, exactly as upstream's
    /// store does.
    pub async fn read_account_supply(&self, provider: &str) -> Result<Option<AccountSupply>, OmniError> {
        let target = self.shown_provider(provider)?;
        let Some(account) = target.account().await? else { return Ok(None) };
        let mut collections = self.read_all_user_playlists(provider, &account.id).await?;
        let cloud = match target.cloud_collection(&account).await {
            Ok(entry) => entry,
            Err(_) => None,
        };
        let cloud_failed = cloud.is_none();
        if let Some(entry) = cloud {
            collections.push(entry);
        }
        let ranks = target.listening_rank_collections(&account).await.unwrap_or_default();
        collections.extend(ranks);
        let liked = target.liked_song_ids().await.ok().flatten();
        Ok(Some(AccountSupply { account, collections, cloud_failed, liked }))
    }

    /// The playlists-alone refresh (`readPlaylists` upstream): walked whole, nothing else of the
    /// account touched. Rejects where they could not be read.
    pub async fn refresh_account_playlists(&self, provider: &str) -> Result<Vec<Collection>, OmniError> {
        let target = self.shown_provider(provider)?;
        let Some(account) = target.account().await? else { return Ok(Vec::new()) };
        self.read_all_user_playlists(provider, &account.id).await
    }

    /// `getCollectionTracks`: a collection's songs, paged, routed by kind exactly as upstream —
    /// albums read their album catalogue, artists read in small aligned pages up to
    /// ARTIST_SONGS_CAP (a provider paging by number reads each stretch once), playlists read
    /// their playlist catalogue, and kinds upstream never routes here answer an empty page.
    pub async fn collection_tracks(&self, collection: &Collection, limit: u32, offset: u32) -> Result<Page<Track>, OmniError> {
        if !self.is_source_shown(&collection.provider) {
            return Err(OmniError::Unavailable);
        }
        let provider = self.provider(&collection.provider)?;
        let online = OnlineId { provider: collection.provider.clone(), id: collection.id.clone() };
        match collection.kind {
            CollectionKind::Album => provider.album_tracks(&online, limit, offset).await,
            CollectionKind::Playlist => provider.playlist_tracks(collection, limit, offset).await,
            CollectionKind::Artist => {
                if offset >= crate::aligned_pages::ARTIST_SONGS_CAP {
                    return Ok(Page::empty(offset));
                }
                let capped = limit.min(crate::aligned_pages::ARTIST_SONGS_CAP - offset);
                let read = crate::aligned_pages::try_read_aligned_pages(
                    |chunk_limit, chunk_offset| provider.artist_tracks(&online, chunk_limit, chunk_offset),
                    f64::from(capped),
                    f64::from(offset),
                    crate::aligned_pages::ALIGNED_PAGE_SIZE,
                )
                .await?;
                Ok(Page {
                    total: read.total.map(|total| total.min(u64::from(crate::aligned_pages::ARTIST_SONGS_CAP))),
                    has_more: read.has_more && read.next_offset < crate::aligned_pages::ARTIST_SONGS_CAP,
                    items: read.items,
                    next_offset: read.next_offset,
                })
            }
            CollectionKind::Cloud => provider.cloud_tracks(limit, offset).await,
            CollectionKind::ListeningRank => match collection.rank_range.as_deref() {
                Some(range) => provider.listening_rank_tracks(range, limit, offset).await,
                None => Ok(Page::empty(offset)),
            },
            CollectionKind::DailySongs | CollectionKind::PersonalFm => Ok(Page::empty(offset)),
        }
    }

    pub async fn collection_detail(&self, collection: &Collection) -> Result<CollectionDetail, OmniError> {
        if !self.is_source_shown(&collection.provider) {
            return Err(OmniError::Unavailable);
        }
        let mut detail = self.provider(&collection.provider)?.collection_detail(collection).await?;
        detail.tracks = self.filter_explicit(detail.tracks);
        Ok(detail)
    }

    /// `getSubscriptionStatus`: whether the account saved this collection. Read-only list types
    /// answer false without a provider call, exactly as upstream; albums read as albums,
    /// everything else as playlists.
    pub async fn subscription_status(&self, collection: &Collection) -> bool {
        // Upstream: only playlists and albums are ever saved — every other type is a read-only
        // list and answers false without a provider call.
        if !matches!(collection.kind, CollectionKind::Playlist | CollectionKind::Album) {
            return false;
        }
        if !self.is_source_shown(&collection.provider) {
            return false;
        }
        let Ok(provider) = self.provider(&collection.provider) else { return false };
        provider.subscription_status(collection).await.unwrap_or(false)
    }

    pub async fn set_subscribed(&self, collection: &Collection, subscribed: bool) -> Result<(), OmniError> {
        if !self.is_source_shown(&collection.provider) {
            return Err(OmniError::Unavailable);
        }
        self.provider(&collection.provider)?.set_subscribed(collection, subscribed).await
    }

    pub async fn favorite_albums(&self, provider: &str) -> Result<Vec<Collection>, OmniError> {
        self.shown_provider(provider)?.favorite_albums().await
    }

    pub async fn radio_feed(&self, provider: &str, limit: u32) -> Result<RadioFeed, OmniError> {
        let mut feed = self.shown_provider(provider)?.radio_feed(limit).await?;
        feed.personal_fm = self.filter_explicit(feed.personal_fm);
        feed.daily_songs = self.filter_explicit(feed.daily_songs);
        Ok(feed)
    }

    /// Upstream omni's `getPersonalFm(options)`: one batch for the active provider's selection.
    /// Unsupported providers answer Unsupported; callers fall back to the radio feed's own batch.
    pub async fn personal_fm(
        &self,
        provider: &str,
        options: Option<&PersonalFmRequestOptions>,
    ) -> Result<Vec<Track>, OmniError> {
        let batch = self.shown_provider(provider)?.personal_fm(options).await?;
        Ok(self.filter_explicit(batch))
    }

    /// `capabilities.recommendations.personalFmModes` — whether the picker is offered at all.
    pub fn personal_fm_modes_supported(&self, provider: &str) -> bool {
        self.provider(provider).is_ok_and(|found| found.capabilities().personal_fm_modes)
    }

    /// Upstream omni's `getPersonalFmCatalog`: the catalogue the picker rows are built from.
    pub fn personal_fm_catalog(&self, provider: &str) -> PersonalFmCatalogRef {
        match self.provider(provider) {
            Ok(found) => found.personal_fm_catalog(),
            Err(_) => std::sync::Arc::new(EMPTY_PERSONAL_FM_CATALOG.clone()),
        }
    }

    pub fn has_daily_songs(&self, provider: &str) -> bool {
        self.provider(provider).is_ok_and(|found| found.has_daily_songs())
    }

    /// The levels `provider` tells apart, lowest first; empty when it is not compiled in.
    pub fn audio_quality_levels(&self, provider: &str) -> &'static [AudioQuality] {
        self.provider(provider).map_or(&[], |found| found.audio_quality_levels())
    }

    /// The level `preference` means to `provider` (`audioQualityFor`): the nearest level it lists at or below, or its
    /// lowest where it lists none below.
    pub fn resolve_audio_quality(&self, provider: &str, preference: AudioQuality) -> AudioQuality {
        resolve_quality(self.audio_quality_levels(provider), preference)
    }

    pub async fn explore(&self, provider: &str) -> Result<Vec<ExploreSection>, OmniError> {
        let mut sections = self.shown_provider(provider)?.explore().await?;
        if self.explicit_hidden() {
            for section in &mut sections {
                section.entries.retain(|entry| !matches!(entry, ExploreEntry::Song(track) if track.explicit));
            }
        }
        Ok(sections)
    }

    /// Upstream `omni.getExploreSectionItems` (omni.ts:1225): a section's further entries.
    /// Explicit filtering applies exactly as `explore`'s does.
    pub async fn explore_section_items(&self, provider: &str, cursor: &str) -> Result<ExploreItemsPage, OmniError> {
        let mut page = self.shown_provider(provider)?.explore_section_items(cursor).await?;
        if self.explicit_hidden() {
            page.entries.retain(|entry| !matches!(entry, ExploreEntry::Song(track) if track.explicit));
        }
        Ok(page)
    }

    /// Upstream `omni.getRecommendationHistory` (omni.ts:1138).
    pub async fn recommendation_history_entries(&self, provider: &str) -> Result<Vec<HistoryEntry>, OmniError> {
        self.shown_provider(provider)?.recommendation_history_entries().await
    }

    /// Upstream `omni.getRecommendationHistoryDates` (omni.ts:1142).
    pub async fn recommendation_history_dates(&self, provider: &str) -> Result<Vec<String>, OmniError> {
        self.shown_provider(provider)?.recommendation_history_dates().await
    }

    /// Upstream `omni.getRecommendationHistorySongs` (omni.ts:1146): the entry crosses as JSON
    /// exactly as upstream passes it — the object or the string.
    pub async fn recommendation_history_songs(&self, provider: &str, entry: &serde_json::Value) -> Result<Vec<Track>, OmniError> {
        let songs = self.shown_provider(provider)?.recommendation_history_songs(entry).await?;
        Ok(self.filter_explicit(songs))
    }

    /// Upstream `omni.getDailyStyleGroups` (omni.ts:1152).
    pub async fn daily_style_groups(&self, provider: &str) -> Result<Vec<DailyStyleGroup>, OmniError> {
        self.shown_provider(provider)?.daily_style_groups().await
    }

    /// Upstream `omni.getDailyStyleSongs` (omni.ts:1157).
    pub async fn daily_style_songs(&self, provider: &str) -> Result<DailyStyleSongs, OmniError> {
        let mut answer = self.shown_provider(provider)?.daily_style_songs().await?;
        answer.songs = self.filter_explicit(answer.songs);
        Ok(answer)
    }

    /// Upstream `omni.setDailyStyle` (omni.ts:1163) — unsupported when the provider lacks the member.
    pub async fn set_daily_style(&self, provider: &str, selection: &DailyStyleSelection) -> Result<(), OmniError> {
        self.shown_provider(provider)?.set_daily_style(selection).await
    }

    /// Upstream `omni.getRecommendationPreferences` (omni.ts:1184).
    pub async fn recommendation_preferences(&self, provider: &str) -> Result<crate::RecommendationPreferences, OmniError> {
        self.shown_provider(provider)?.recommendation_preferences().await
    }

    /// Upstream `omni.saveRecommendationPreferences` (omni.ts:1191): the changes are checked
    /// before the write exactly as upstream's `checkRecommendationPreferenceChanges` — invalid
    /// keys and values never reach the provider. Nothing changed confirms without a write.
    pub async fn save_recommendation_preferences(&self, provider: &str, changes: &serde_json::Value) -> Result<bool, OmniError> {
        // Upstream `checkRecommendationPreferenceChanges` throws a TypeError on invalid input
        // before the provider is ever called; the message text is the upstream one.
        let checked = crate::check_recommendation_preference_changes_json(changes).map_err(OmniError::Response)?;
        if checked.is_empty() {
            return Ok(true);
        }
        let checked_json = serde_json::Value::Object(
            checked
                .iter()
                .filter_map(|(key, value)| {
                    let json_value = match value {
                        crate::RecommendationPreferenceChangeValue::Text(text) => serde_json::Value::String(text.clone()),
                        crate::RecommendationPreferenceChangeValue::Number(number) => {
                            serde_json::Number::from_f64(*number).map(serde_json::Value::Number)?
                        }
                        crate::RecommendationPreferenceChangeValue::Other => return None,
                    };
                    Some((key.clone(), json_value))
                })
                .collect(),
        );
        self.shown_provider(provider)?.save_recommendation_preferences(&checked_json).await
    }

    /// What `provider` does with songs and playlists.
    pub fn capabilities(&self, provider: &str) -> Capabilities {
        self.provider(provider).map_or(Capabilities::default(), |found| found.capabilities())
    }

    /// `canLikeSong`: the song's platform takes hearts.
    pub fn can_like(&self, song: &OnlineId) -> bool {
        self.capabilities(&song.provider).likes
    }

    /// `canAddSongToPlaylist`.
    pub fn can_add_to_playlist(&self, song: &OnlineId) -> bool {
        self.capabilities(&song.provider).playlist_track_mutations
    }

    /// `canCreatePlaylistForSong`.
    pub fn can_create_playlist(&self, song: &OnlineId) -> bool {
        let capabilities = self.capabilities(&song.provider);
        capabilities.playlist_track_mutations && capabilities.create_playlist
    }

    pub async fn like_song(&self, song: &OnlineId, liked: bool) -> Result<(), OmniError> {
        if !self.is_source_shown(&song.provider) {
            return Err(OmniError::Unavailable);
        }
        let provider = self.provider(&song.provider)?;
        if !provider.capabilities().likes {
            return Err(OmniError::Unsupported("liking songs"));
        }
        provider.like_song(song, liked).await
    }

    /// The account's liked song ids, when the platform can read them.
    pub async fn liked_song_ids(&self, provider: &str) -> Result<Option<Vec<String>>, OmniError> {
        self.shown_provider(provider)?.liked_song_ids().await
    }

    /// `updateCollectionTracks`: the songs go in (`add`) or come out of the collection exactly as
    /// upstream delegates to `mutations.updatePlaylistTracks`. Read-only list types
    /// (`listening_rank`; `artist_songs` never reaches the Rust collection kinds) refuse before any
    /// provider call, and the mutation capability gate answers unsupported — everything else passes
    /// through unchanged. The same-provider and playlist-kind validation lives in the caller layer
    /// upstream (`addSongsToPlaylist` refuses mixed songs before anything is sent), not here.
    pub async fn update_collection_tracks(
        &self,
        collection: &Collection,
        add: bool,
        songs: &[OnlineId],
    ) -> Result<(), OmniError> {
        if !self.is_source_shown(&collection.provider) {
            return Err(OmniError::Unavailable);
        }
        let provider = self.provider(&collection.provider)?;
        if collection.kind == CollectionKind::ListeningRank || !provider.capabilities().playlist_track_mutations {
            return Err(OmniError::Unsupported("playlist-track-mutations"));
        }
        provider.update_playlist_tracks(collection, songs, add).await
    }

    /// `omni.dislikeSong` (omni.ts:1802): the daily-recommendation dislike-and-swap. Gated exactly
    /// as upstream's `canDislikeSong` — the source must be shown and the provider must carry the
    /// `recommendations` capability — then delegates with the song's media id; a provider without
    /// the mutation answers Unsupported through the default trait method, upstream's
    /// `Boolean(provider?.recommendations?.dislikeSong)` presence check.
    pub async fn dislike_song(&self, song: &OnlineId) -> Result<DislikeOutcome, OmniError> {
        if !self.is_source_shown(&song.provider) {
            return Err(OmniError::Unavailable);
        }
        let provider = self.provider(&song.provider)?;
        if !provider.capabilities().recommendations {
            return Err(OmniError::Unsupported("recommendation-dislike"));
        }
        provider.dislike_song(song).await
    }

    /// `canDislikeSong`: the gate without the write — the source is shown, the provider carries
    /// recommendations. Method presence is the Rust trait's default-unsupported answer, so this
    /// capability pair is all the caller can cheaply read upstream-equivalently.
    pub fn can_dislike_song(&self, song: &OnlineId) -> bool {
        self.is_source_shown(&song.provider) && self.capabilities(&song.provider).recommendations
    }

    /// Renames one of the account's own playlists on a port-backed provider (navidrome). Upstream
    /// routes this through the library mutation ports rather than omni — online-provider playlists
    /// are never renamable — so the facade is a thin delegate: providers without the operation
    /// answer Unsupported exactly as upstream's absent `renamePlaylist?` port method.
    pub async fn rename_collection(&self, collection: &Collection, name: &str) -> Result<(), OmniError> {
        if !self.is_source_shown(&collection.provider) {
            return Err(OmniError::Unavailable);
        }
        self.provider(&collection.provider)?.rename_playlist(collection, name).await
    }

    /// Deletes one of the account's own playlists — the same upstream shape as `rename_collection`.
    pub async fn delete_collection(&self, collection: &Collection) -> Result<(), OmniError> {
        if !self.is_source_shown(&collection.provider) {
            return Err(OmniError::Unavailable);
        }
        self.provider(&collection.provider)?.delete_playlist(collection).await
    }

    /// `createPlaylistWithSong`'s first half.
    pub async fn create_playlist(&self, provider: &str, name: &str) -> Result<Collection, OmniError> {
        self.shown_provider(provider)?.create_playlist(name).await
    }

    /// Downloads the song once into the cache at the resolved level and returns the file to play. Cached files are
    /// kept under the level asked for, so a platform that falls back to a lower one is found again next time; a file
    /// from before levels were recorded plays for any preference, and a preview is never reused.
    pub async fn fetch_audio(&self, song: &OnlineId, preference: AudioQuality) -> Result<PathBuf, OmniError> {
        self.fetch_track_audio(&Track { online: Some(song.clone()), ..Track::default() }, preference).await
    }

    /// Downloads a cover once into `covers/` and returns the cached file. The platform's CDN is asked for a `px`
    /// square (`getSizedCoverUrl`); `http://` is read as `https://`; at most `COVER_DOWNLOADS` run at once.
    pub async fn fetch_cover(&self, url: &str, px: u32) -> Result<CachedCover, OmniError> {
        loop {
            let mut access = self.cache.read().await?;
            let result = tokio::select! {
                biased;
                _ = access.changed.changed() => continue,
                result = self.fetch_cover_at(url, px, &access.path) => result,
            };
            return result.map(|path| CachedCover { path, _access: access });
        }
    }

    async fn fetch_cover_at(&self, url: &str, px: u32, cache: &Path) -> Result<PathBuf, OmniError> {
        let url = https(url);
        // A small preview can reuse a larger cached CDN representation without another download.
        if px <= 64 {
            for size in [64, 256, 512, 1024, 1920] {
                let address = self
                    .providers
                    .iter()
                    .map(|provider| provider.as_ref() as &dyn Provider)
                    .chain(self.dynamic_providers.read().iter().map(|provider| provider.as_ref()))
                    .find_map(|provider| provider.sized_cover(&url, size))
                    .unwrap_or_else(|| url.clone());
                if let Some(cached) = self.cached_cover_file(cache, &cover_cache_key(&address)).await {
                    return Ok(cached);
                }
            }
        }
        let url = self
            .providers
            .iter()
            .map(|provider| provider.as_ref() as &dyn Provider)
            .chain(self.dynamic_providers.read().iter().map(|provider| provider.as_ref()))
            .find_map(|provider| provider.sized_cover(&url, px))
            .unwrap_or(url);
        let dir = cache.join("covers");
        let path = dir.join(cover_cache_key(&url));
        if let Some(cached) = self.cached_cover_file(cache, &cover_cache_key(&url)).await {
            return Ok(cached);
        }
        let request = {
            let mut requests = self.cover_locks.lock();
            requests.retain(|_, request| request.strong_count() > 0);
            match requests.get(&path).and_then(std::sync::Weak::upgrade) {
                Some(request) => request,
                None => {
                    let request = Arc::new(tokio::sync::Mutex::new(()));
                    requests.insert(path.clone(), Arc::downgrade(&request));
                    request
                }
            }
        };
        let _request = request.lock().await;
        if let Some(cached) = self.cached_cover_file(cache, &cover_cache_key(&url)).await {
            return Ok(cached);
        }
        let _permit =
            self.covers.acquire().await.map_err(|err| OmniError::Response(format!("cover queue closed: {err}")))?;
        if let Some(cached) = self.cached_cover_file(cache, &cover_cache_key(&url)).await {
            return Ok(cached);
        }
        let io_err = |source| OmniError::Io { path: path.clone(), source };
        let create_dir = dir.clone();
        audio_cache::file_io(move || std::fs::create_dir_all(create_dir)).await.map_err(io_err)?;
        let bytes = self.http.get(&url).send().await?.error_for_status()?.bytes().await?;
        let partial = path.with_extension("part");
        let size = bytes.len() as u64;
        let (write_partial, write_path) = (partial.clone(), path.clone());
        audio_cache::file_io(move || {
            std::fs::write(&write_partial, bytes)?;
            std::fs::rename(write_partial, write_path)
        })
        .await
        .map_err(io_err)?;
        tracing::debug!(bytes = size, px, "cover cached");
        self.note_cover_cached(cache, path.clone(), size).await;
        Ok(path)
    }

    fn provider(&self, id: &str) -> Result<ProviderRef, OmniError> {
        // Dynamic (mod) providers win over the native compatibility fallback
        // with the same platform id: `add_provider` documents same-id
        // registration as a replacement, and the fallback exists exactly for
        // the no-mod case — with the mod live, its chain (ytm: BotGuard,
        // sandbox-evaluated player code) must serve, not be shadowed.
        if let Some(provider) = self
            .dynamic_providers
            .read()
            .iter()
            .find(|provider| provider.id() == id)
            .cloned()
        {
            return Ok(ProviderRef::Dynamic(provider));
        }
        if let Some(provider) = self.providers.iter().find(|provider| provider.id() == id) {
            return Ok(ProviderRef::Native(provider.as_ref()));
        }
        Err(OmniError::UnknownProvider(id.to_owned()))
    }
}

fn log_chorus(song: &OnlineId, mode: ChorusSource, ranges: usize) {
    let (provider, id) = (&song.provider, &song.id);
    match mode {
        ChorusSource::None => tracing::info!(provider, song = id, "no lyrics to mark chorus on"),
        ChorusSource::Existing => tracing::info!(provider, song = id, "using existing chorus markers"),
        ChorusSource::Native => tracing::info!(provider, song = id, ranges, "applied native chorus ranges"),
        ChorusSource::Text => {
            tracing::info!(provider, song = id, "native chorus unavailable or empty; applied text fallback")
        }
    }
}

/// Stable file name for a cover address, after `http://` is rewritten to `https://`.
pub fn cover_cache_key(url: &str) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    https(url).hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn https(url: &str) -> String {
    url.strip_prefix("http://").map(|rest| format!("https://{rest}")).unwrap_or_else(|| url.to_owned())
}

/// The nearest level a provider lists at or below `preference`, or its lowest.
fn resolve_quality(levels: &[AudioQuality], preference: AudioQuality) -> AudioQuality {
    levels
        .iter()
        .rev()
        .copied()
        .find(|level| *level <= preference)
        .or_else(|| levels.first().copied())
        .unwrap_or(AudioQuality::Standard)
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::Line;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn test_instance(name: &str) -> (PathBuf, String) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let instance = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let unique = format!("folia-omni-{name}-{}-{instance}", std::process::id());
        (std::env::temp_dir().join(&unique), unique)
    }

    #[derive(Clone, Copy)]
    enum NativeMode {
        Lyrics,
        None,
        Error,
    }

    #[derive(Clone, Copy)]
    enum FallbackMode {
        Lyrics,
        None,
        Error,
    }

    #[derive(Clone, Default)]
    struct SessionProbe {
        value: Arc<parking_lot::Mutex<Option<String>>>,
        hook: Arc<std::sync::Mutex<Option<SessionUpdateHook>>>,
    }

    impl SessionProbe {
        fn rotate(&self, value: &str) {
            *self.value.lock() = Some(value.to_owned());
            self.notify();
        }

        fn clear(&self) {
            *self.value.lock() = None;
            self.notify();
        }

        fn notify(&self) {
            let hook = self.hook.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
            if let Some(hook) = hook {
                hook();
            }
        }
    }

    struct FakeProvider {
        mode: NativeMode,
        session: SessionProbe,
    }

    struct FakeLrclib {
        mode: FallbackMode,
        calls: parking_lot::Mutex<usize>,
    }

    fn sheet(text: &str) -> ProviderLyrics {
        let line = folia_core::Line { start: 0.0, end: 2.0, text: text.to_owned(), ..Line::default() };
        ProviderLyrics { lyrics: Lyrics { lines: vec![line], ..Lyrics::default() }, source: None, is_pure_music: false }
    }

    impl lrclib::LrclibLookup for FakeLrclib {
        fn lookup<'a>(&'a self, _query: lrclib::Query<'a>) -> BoxFuture<'a, Result<Option<ProviderLyrics>, OmniError>> {
            *self.calls.lock() += 1;
            let mode = self.mode;
            Box::pin(async move {
                match mode {
                    FallbackMode::Lyrics => Ok(Some(sheet("lrclib line"))),
                    FallbackMode::None => Ok(None),
                    FallbackMode::Error => Err(OmniError::Response("fake LRCLIB failure".to_owned())),
                }
            })
        }
    }

    impl Provider for FakeProvider {
        fn id(&self) -> &'static str {
            "fake"
        }

        fn display_name(&self) -> &'static str {
            "Fake"
        }

        fn search_songs<'a>(
            &'a self,
            _query: &'a str,
            _limit: u32,
            offset: u32,
        ) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
            Box::pin(async move { Ok(Page::empty(offset)) })
        }

        fn audio_source<'a>(
            &'a self,
            _song: &'a OnlineId,
            _quality: AudioQuality,
        ) -> BoxFuture<'a, Result<AudioSource, OmniError>> {
            Box::pin(async { Err(OmniError::Unsupported("fake audio")) })
        }

        fn lyrics<'a>(&'a self, _song: &'a OnlineId) -> BoxFuture<'a, Result<Option<ProviderLyrics>, OmniError>> {
            let mode = self.mode;
            Box::pin(async move {
                match mode {
                    NativeMode::Lyrics => Ok(Some(sheet("native line"))),
                    NativeMode::None => Ok(None),
                    NativeMode::Error => Err(OmniError::Response("fake native failure".to_owned())),
                }
            })
        }

        fn login_code(&self) -> BoxFuture<'_, Result<LoginCode, OmniError>> {
            Box::pin(async { Err(OmniError::Unsupported("fake login")) })
        }

        fn check_login<'a>(&'a self, _key: &'a str) -> BoxFuture<'a, Result<LoginState, OmniError>> {
            Box::pin(async { Err(OmniError::Unsupported("fake login")) })
        }

        fn account(&self) -> BoxFuture<'_, Result<Option<Account>, OmniError>> {
            Box::pin(async { Ok(None) })
        }

        fn logout(&self) -> BoxFuture<'_, Result<(), OmniError>> {
            Box::pin(async { Ok(()) })
        }

        fn session(&self) -> Option<String> {
            self.session.value.lock().clone()
        }

        fn set_session_update_hook(&self, hook: SessionUpdateHook) {
            *self.session.hook.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(hook);
        }

        fn restore_session(&self, _saved: &str) -> Result<(), OmniError> {
            Ok(())
        }

        fn user_playlists<'a>(&'a self, _user: &'a str) -> BoxFuture<'a, Result<Vec<Collection>, OmniError>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn collection_detail<'a>(
            &'a self,
            _collection: &'a Collection,
        ) -> BoxFuture<'a, Result<CollectionDetail, OmniError>> {
            Box::pin(async { Ok(CollectionDetail::default()) })
        }

        fn set_subscribed<'a>(
            &'a self,
            _collection: &'a Collection,
            _subscribed: bool,
        ) -> BoxFuture<'a, Result<(), OmniError>> {
            Box::pin(async { Ok(()) })
        }

        fn favorite_albums(&self) -> BoxFuture<'_, Result<Vec<Collection>, OmniError>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn radio_feed(&self, _limit: u32) -> BoxFuture<'_, Result<RadioFeed, OmniError>> {
            Box::pin(async { Ok(RadioFeed::default()) })
        }

        fn explore(&self) -> BoxFuture<'_, Result<Vec<ExploreSection>, OmniError>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn sized_cover(&self, _url: &str, _px: u32) -> Option<String> {
            None
        }
    }

    fn harness(native: NativeMode, fallback: FallbackMode) -> Result<(Omni, Arc<FakeLrclib>), OmniError> {
        let provider: Box<dyn Provider> = Box::new(FakeProvider { mode: native, session: SessionProbe::default() });
        let (cache_dir, keyring_service) = test_instance("harness");
        let mut omni = Omni::with_providers(cache_dir, keyring_service, vec![provider])?;
        let lrclib = Arc::new(FakeLrclib { mode: fallback, calls: parking_lot::Mutex::new(0) });
        let lookup: Arc<dyn lrclib::LrclibLookup> = lrclib.clone();
        omni.lrclib = lookup;
        Ok((omni, lrclib))
    }

    fn track() -> Track {
        Track {
            title: "Fixture Song".to_owned(),
            artist: Some("Fixture Artist".to_owned()),
            duration: 12.0,
            online: Some(OnlineId { provider: "fake".to_owned(), id: "1".to_owned() }),
            ..Track::default()
        }
    }

    #[tokio::test]
    async fn provider_account_refresh_caches_anonymous_without_a_live_lookup() -> TestResult {
        let (omni, _lrclib) = harness(NativeMode::Lyrics, FallbackMode::Lyrics)?;
        assert_eq!(omni.provider_account("fake").status, "unknown");
        omni.refresh_provider_account("fake").await?;
        assert_eq!(omni.provider_account("fake").status, "anonymous");
        assert!(omni.provider_account("fake").user.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn platform_lyrics_win_and_lrclib_is_not_asked() -> TestResult {
        let (omni, lrclib) = harness(NativeMode::Lyrics, FallbackMode::Lyrics)?;
        let lyrics = omni.lyrics(&track()).await?.unwrap_or_default();
        assert_eq!(lyrics.lines.first().map(|line| line.text.as_str()), Some("native line"));
        assert_eq!(*lrclib.calls.lock(), 0);
        Ok(())
    }

    #[tokio::test]
    async fn lrclib_is_the_fallback_when_platform_has_no_lyrics() -> TestResult {
        let (omni, lrclib) = harness(NativeMode::None, FallbackMode::Lyrics)?;
        let lyrics = omni.lyrics(&track()).await?.unwrap_or_default();
        assert_eq!(lyrics.lines.first().map(|line| line.text.as_str()), Some("lrclib line"));
        assert_eq!(*lrclib.calls.lock(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn lrclib_recovers_a_native_lyrics_failure() -> TestResult {
        let (omni, lrclib) = harness(NativeMode::Error, FallbackMode::Lyrics)?;
        let lyrics = omni.lyrics(&track()).await?.unwrap_or_default();
        assert_eq!(lyrics.lines.first().map(|line| line.text.as_str()), Some("lrclib line"));
        assert_eq!(*lrclib.calls.lock(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn both_sources_missing_is_a_negative_answer() -> TestResult {
        let (omni, lrclib) = harness(NativeMode::None, FallbackMode::None)?;
        assert!(omni.lyrics(&track()).await?.is_none());
        assert_eq!(*lrclib.calls.lock(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn lrclib_errors_are_not_cached_as_negative_answers() -> TestResult {
        let (omni, lrclib) = harness(NativeMode::None, FallbackMode::Error)?;
        assert!(omni.lyrics(&track()).await.is_err());
        assert!(omni.lyrics(&track()).await.is_err());
        assert_eq!(*lrclib.calls.lock(), 2);
        Ok(())
    }

    #[test]
    fn folium_provider_summaries_project_selection_configuration_and_supports() -> TestResult {
        let (cache_dir, keyring_service) = test_instance("summary");
        let provider: Box<dyn Provider> = Box::new(FakeProvider { mode: NativeMode::Lyrics, session: SessionProbe::default() });
        let omni = Omni::with_providers(cache_dir, keyring_service, vec![provider])?;
        let summaries = omni.folium_provider_summaries();
        assert_eq!(summaries.len(), 1);
        let summary = &summaries[0];
        assert_eq!(summary.get("providerId").and_then(Value::as_str), Some("fake"));
        assert_eq!(summary.get("displayName").and_then(Value::as_str), Some("Fake"));
        assert_eq!(summary.get("shortName").and_then(Value::as_str), Some("Fake"));
        assert_eq!(summary.get("origin").and_then(Value::as_str), Some("host"));
        assert_eq!(summary.get("selected").and_then(Value::as_bool), Some(true));
        assert_eq!(summary.get("configured").and_then(Value::as_bool), Some(true));
        assert_eq!(summary.pointer("/supports/search").and_then(Value::as_bool), Some(true));
        assert_eq!(summary.pointer("/supports/resolve").and_then(Value::as_bool), Some(true));
        omni.set_source_states(std::collections::BTreeMap::from([("fake".to_owned(), "matching".to_owned())]));
        assert!(omni.folium_provider_summaries().is_empty());
        assert_eq!(omni.active_provider_id(), "");
        Ok(())
    }

    #[tokio::test]
    async fn matching_only_sources_match_but_do_not_use_account_search_or_playback() -> TestResult {
        let (omni, _) = harness(NativeMode::Lyrics, FallbackMode::None)?;
        assert!(omni.shown_providers().iter().any(|(id, _)| *id == "fake"));
        assert!(omni.matching_providers().iter().any(|(id, _)| *id == "fake"));
        omni.set_source_states(std::collections::BTreeMap::from([("fake".to_owned(), "matching".to_owned())]));
        assert!(omni.providers().iter().any(|(id, _)| *id == "fake"), "the registration itself stays present");
        assert!(!omni.shown_providers().iter().any(|(id, _)| *id == "fake"));
        assert!(omni.matching_providers().iter().any(|(id, _)| *id == "fake"));
        assert!(matches!(omni.search("fake", "song", 20, 0).await, Err(OmniError::Unavailable)));
        assert!(matches!(omni.account("fake").await, Err(OmniError::Unavailable)));
        assert!(matches!(omni.login_methods("fake"), Err(OmniError::Unavailable)));
        assert!(matches!(omni.explore("fake").await, Err(OmniError::Unavailable)));
        assert!(matches!(omni.fetch_audio(&OnlineId { provider: "fake".into(), id: "1".into() }, AudioQuality::Standard).await, Err(OmniError::Unavailable)));
        let lyrics = omni.lyrics(&track()).await?.expect("matching-only sources still serve lyrics");
        assert_eq!(lyrics.lines.first().map(|line| line.text.as_str()), Some("native line"));
        omni.set_source_states(std::collections::BTreeMap::from([("fake".to_owned(), "disabled".to_owned())]));
        assert!(!omni.matching_providers().iter().any(|(id, _)| *id == "fake"));
        Ok(())
    }

    async fn wait_for_session_writes(
        writes: &Arc<parking_lot::Mutex<Vec<Option<String>>>>,
        count: usize,
    ) -> Vec<Option<String>> {
        for _ in 0..2_000 {
            let snapshot = writes.lock().clone();
            if snapshot.len() >= count {
                return snapshot;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("timed out waiting for session write {count}: {:?}", writes.lock());
    }

    #[tokio::test]
    async fn provider_session_rotation_is_debounced_into_one_latest_keyring_write() -> TestResult {
        let probe = SessionProbe::default();
        let provider: Box<dyn Provider> = Box::new(FakeProvider { mode: NativeMode::None, session: probe.clone() });
        let (cache_dir, keyring_service) = test_instance("session");
        let mut omni = Omni::with_providers(cache_dir, keyring_service, vec![provider])?;
        let writes = Arc::new(parking_lot::Mutex::new(Vec::<Option<String>>::new()));
        let captured = writes.clone();
        omni.use_session_writer_for_test(
            Arc::new(move |_provider, value| {
                captured.lock().push(value.map(str::to_owned));
                Ok(())
            }),
            Duration::from_millis(30),
        );
        probe.rotate("access-one");
        probe.rotate("access-two");
        let first = wait_for_session_writes(&writes, 1).await;
        assert_eq!(first, vec![Some("access-two".to_owned())]);
        probe.rotate("access-two");
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(writes.lock().len(), 1, "an unchanged session must not be written again");
        probe.clear();
        let all = wait_for_session_writes(&writes, 2).await;
        assert_eq!(all, vec![Some("access-two".to_owned()), None]);
        Ok(())
    }
}

pub use remote_queue::{build_remote_queue_items, is_remote_queue_command, plan_remote_queue_command, resolve_remote_queue_index};

pub use remote_transition_feed::{RemoteTransitionCueCallback, RemoteTransitionFeed, RemoteTransitionFeedState};

pub use hifi_source_spec::navidrome_source_spec;

pub use hifi_engine_rules::{is_hifi_load_cancelled, is_load_result, is_output_probe, is_pipewire_output_driver, is_same_engine_config, is_same_output_probe, output_probe_log_fields, CANCELLED_LOAD_DETAILS, RUNTIME_FAILURE_CODES};

pub use hifi_signal_system::{build_system_findings, is_system_device_unknown, lists_own_stream, OWN_STREAM_MARK, SYSTEM_DEVICE_UNKNOWN};

pub use hifi_system_text::{describe_system_check, pipewire_allowed_rates_snippet, system_rate_hints, PIPEWIRE_UNFORCE_RATE_COMMAND};

pub use login_rows::{login_case_text, login_kind_text, login_pill_name_unfolds, login_pill_provider, login_pill_seen_next, login_row_status, login_step_text, order_login_rows};

pub use hifi_runtime_state::{can_offer_hifi_runtime_download, hifi_runtime_line, is_hifi_runtime_installing};

pub use media_shim::{MediaShimModel, HIFI_TIMEUPDATE_INTERVAL_MS, MEDIA_SHIM_TIMEUPDATE_INTERVAL_MS};

pub use hifi_signal_path::build_signal_path;

pub use hifi_signal_text::{
    describe_conversion, describe_stage, format_badge_format, format_bit_depth, format_channels, format_dsd_rate,
    format_hifi_badge, format_sample_depth, format_sample_rate, format_stage_format, is_conversion_lossless,
    is_value_preserving_path, signal_path_tone, stage_label, stage_status_label, verdict_description, verdict_key,
    verdict_label, verdict_title, verdict_tone,
};
pub mod online_audio_orchestration;
pub mod online_lyrics_orchestration;
pub mod online_playback;

