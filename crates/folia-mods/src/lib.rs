pub mod animation_intensity;
pub mod client_loader;
pub use animation_intensity::FoliumAnimationIntensityModel;
pub use client_loader::{FOLIUM_START_LIMIT_MS,FoliumClientReconcilePlan,folium_client_starts_in,folium_mod_name_fallback,is_folium_source_mod,plan_folium_client_reconcile};
// Folium mod trust and loading primitives: manifests, dependencies, discovery, digests and signatures.

mod approval;
mod builtin_sources;
mod dependency;
mod digest;
mod discovery;
mod backgrounds_registry;
mod deprecated_compat;
mod equalizer_service;
mod experimental_hooks;
mod export_mode;
mod external_sources;
mod sources_onboarding;
mod folium_api;
mod folium_audio_account;
mod folium_dto;
mod lyrics_adapter;
mod match_aliases;
mod lyric_fallback_conversion;
mod lyrics_source;
mod folium_event_types;
mod folium_events;
mod folium_i18n;
mod folium_icons;
mod folium_kinds;
mod folium_old_names;
mod folium_omni_service;
mod folium_params;
mod auth_adapter;
mod catalog_adapter;
mod command_palette_sync;
mod folium_commands;
mod folium_styles;
mod folium_registry;
mod global_shortcuts;
mod guard;
mod folium_rpc;
mod home_tabs;
mod fault_notice;
mod host_account;
mod host_back;
mod host_actions;
mod host_equalizer;
mod host_bridge;
mod host_events;
mod host_omni;
mod host_theme;
mod host_visualizer;
mod host_queue;
mod host_seek;
mod folium_scope;
mod folium_shared;
mod library_adapter;
mod loader;
mod market_catalog;
mod market_client;
mod market_model;
mod missing_entries;
mod manifest;
mod mod_actions;
mod mod_errors;
mod mod_manager_classes;
mod omni_dto;
mod omni_paging;
mod omni_resolve_cache;
mod omni_providers;
mod mod_cost;
mod mod_feedback;
mod mod_switch;
mod mod_locales;
mod mods_query;
mod mods_store;
mod param_store;
mod playback_adapter;
mod provider_adapter;
mod net_service;
mod platform_raw;
mod playback_service;
mod queue_replace;
mod queue_undo;
mod queue_version;
mod ponder_text;
mod remote_actions;
mod request_quota;
mod recommendations_adapter;
mod readme_markdown;
mod recommended_mod_name;
mod signature;
mod source_adapter_kit;
mod source_adapter_parts;
mod source_capabilities;
mod source_dtos;
mod source_members;
mod stage_display;
mod stage_registry;
mod source_registry;
mod status;
mod source_page_store;
mod secrets;
mod source_switches;
mod source_text;
mod source_errors;
mod source_ownership;
mod source_state;
mod theme_service;
mod visualizer_task_events;
mod shared_helpers;
mod small_registries;
mod sources_service;
mod tunings_registry;
mod visualizer_service;
mod visualizers_registry;
mod ui_service;
mod zip_install;

pub use approval::{ApprovalStore, TrustResolution};
pub use builtin_sources::{
    BUILTIN_SOURCE_TABLE, BuiltinSourceRow, builtin_legacy_media_schemes, builtin_mod_of_source, builtin_source_ids,
    builtin_source_row, external_sources, is_carried_row, trusted_rows_by_mod, trusted_rows_by_source, trusted_source_row,
};
pub use dependency::{LoadPlan, resolve_load_plan};
pub use digest::{
    DIGEST_MAX_BYTES, DIGEST_MAX_FILES, DigestError, compute_signed_digest, compute_trust_digest, short_digest,
};
pub use discovery::{Discovery, ModTier, ModTrust, ScanDirectory, assess_discovery, discover_mods, resolve_mod_root};
pub use deprecated_compat::{deprecated_unknown_event_is_inert, internals_no_folia_error, internals_unavailable_error, rename_old_mount_in, rename_old_mount_name, with_old_definition_names};
pub use backgrounds_registry::{folium_background_label_key, folium_background_mode, folium_background_settings_scope, project_background_registry_entry, resolve_background_label_fallback, validate_background_registration};
pub use equalizer_service::{EqualizerWriteOutcome, FOLIUM_EQUALIZER_CUSTOM_IDS, FOLIUM_EQUALIZER_PRESET_IDS, FoliumEqualizerWriteLimits, equalizer_write_outcome, validate_equalizer_gains, validate_equalizer_mode};
pub use experimental_hooks::{transform_omni_audio_source, transformed_lyrics_lines_accepted, validate_omni_hook_type};
pub use external_sources::{
    EXTERNAL_SOURCE_NOTICE_ANSWERS_KEY, ExternalSourceNoticeItem, ExternalSourcesNotice, ExternalSourcesNoticeState,
    external_sources_footer_hint, has_used_external_source, held_by_row, listed_unheld_external_sources,
    replacement_installed, unheld_external_sources,
};
pub use folium_dto::{
    FOLIUM_SONG_REF_POOL_SIZE, FOLIUM_SONG_REF_PREFIX, FoliumSongRefPool, build_line_render_hints_json,
    from_folium_lines, to_folium_line, to_folium_lines, to_folium_playback_failure_reason, to_folium_song, to_folium_song_with_identity,
    to_folium_song_from_meta, to_folium_theme,
};
pub use folium_api::{EventSubscriptionDecision, FOLIUM_HOST_MAJOR, FOLIUM_HOST_MINOR, FOLIUM_ONE_MAJOR, FOLIUM_ONE_MINOR, RegistryRegistrationDecision, folium_api_version, inert_folium_handle_id, unavailable_context_error, unwrap_call_error, validate_event_subscription, validate_registry_registration, validate_rpc_listener};
pub use folium_audio_account::{
    folium_account_get_state, folium_audio_bands, folium_audio_power, folium_audio_spectrum,
    normalize_folium_audio_value, read_folium_account_state,
};
pub use folium_event_types::folium_event_types;
pub use folium_events::FoliumEventBus;
pub use folium_i18n::{folium_i18n_key, folium_i18n_text};
pub use folium_icons::{build_folium_icon_spec, create_folium_icon_spec_with, has_folium_icon};
pub use folium_kinds::{folium_entry_notice_words, folium_kind_names, folium_kinds, folium_mount_name};
pub use home_tabs::{FoliumHomeTabs, validate_home_tab_def};
pub use folium_rpc::{FoliumRpcRouter, folium_rpc_name_matches};
pub use fault_notice::{FoliumFaultNoticeAction,FoliumFaultNoticeModel};
pub use host_account::{ACCOUNT_KEY_LENGTH,ACCOUNT_SALT_KEY,AccountSaltOutcome,FoliumAccountChangeTracker,FoliumAccountKeys,folium_account_signature,folium_account_status,project_folium_account,resolve_account_salt,valid_account_salt};
pub use host_back::{FoliumBackStep,folium_back_step_name,step_folium_host_back,step_folium_host_back_from_state};
pub use host_actions::{can_shuffle_folium_queue,folium_can_like,folium_playback_state_projection};
pub use host_equalizer::{folium_equalizer_curve_suspension,folium_equalizer_host_has_mode,folium_equalizer_host_mode_id,folium_host_plays_audio_now};
pub use host_bridge::{FOLIUM_SNAPSHOT_PUSH_DEBOUNCE_MS,build_folium_runtime_snapshot,folium_playback_state_name};
pub use host_events::FoliumHostEventsModel;
pub use host_omni::{FoliumOmniFailureFacts,FoliumOmniSentAs,folium_omni_answer_is_stale,folium_omni_failure_code};
pub use host_theme::{FoliumThemeOverrideEvents,FoliumThemeOverrideProjection,folium_mod_enabled_in_list};
pub use host_visualizer::{folium_beat_patch_reaches_store,folium_mode_write_changes,folium_set_background_outcome,folium_set_mode_changed,folium_signature_changed,folium_tuning_write_reaches_store};
pub use host_queue::{build_folium_queue_snapshot,find_folium_queue_current_index,resolve_folium_queue_kind,resolve_folium_queue_play_request};
pub use host_seek::{FoliumSeekDetectionModel,FoliumSeekPending};
pub use guard::{FoliumCallStats,FoliumGatedChannel,FoliumGuard,FoliumMountView,Guarded};
pub use global_shortcuts::{describe_missing_folium_global_shortcut, folium_global_shortcut_ids, parse_folium_command_id, project_folium_global_shortcut_commands};
pub use folium_registry::{
    FoliumListeners, FoliumRegistry, FoliumRegistryEntry, FoliumRegistryHandle, folium_id,
};
pub use lyrics_adapter::{folium_alternate_artist_name, folium_artist_aliases, folium_chorus_ranges, folium_prefers_own_word_by_word, folium_search_alias};
pub use match_aliases::{ARTIST_ALIAS_CANDIDATES,ARTIST_ALIAS_CACHE_LIMIT,ARTIST_ALIAS_TIMEOUT_MS,ARTIST_ALIASES_KEPT_MS,ARTIST_NO_ALIASES_KEPT_MS,AliasPlan,FoliumMatchAliasCache,folium_match_artist_ids,is_near_alias_candidate};
pub use lyric_fallback_conversion::{to_fallback_song,to_host_fallback_song,to_provider_result};
pub use lyrics_source::{
    FOLIUM_CHORUS_RANGE_LIMIT, FOLIUM_LYRIC_FORMATS, FOLIUM_LYRIC_TEXT_LIMIT, FOLIUM_SOURCE_LYRIC_FORMATS,
    normalize_folium_lyrics_track, normalize_folium_source_lyrics_track, resolve_folium_lyrics_result,
    resolve_folium_source_lyrics_result,
};
pub use folium_styles::{
    FOLIUM_STYLE_MAX_CSS_CHARS, create_folium_styles_registry_with, folium_style_element_text, validate_folium_style,
};
pub use auth_adapter::{folium_login_picture, project_folium_login_diagnostics, project_folium_login_form, project_folium_login_methods, project_folium_login_texts, project_folium_old_kept_account, project_folium_setup};
pub use catalog_adapter::{project_folium_explore_feed, project_folium_explore_item, project_folium_explore_items, project_folium_explore_section_page, project_folium_songs_shown_as};
pub use command_palette_sync::{FOLIUM_COMMAND_PREFIX, build_folium_palette_command, folium_palette_command_available, sync_folium_palette_commands};
pub use folium_commands::{
    FoliumCommandRunState, FoliumCommandStateStore, create_folium_commands_registry_with, run_folium_command,
    summarize_folium_command_result, validate_folium_command,
};
pub use folium_params::{
    coerce_folium_param_value, filter_folium_param_patch, format_folium_param_number, is_folium_secret_param,
    merge_folium_param_values, resolve_folium_label, resolve_folium_param_default, resolve_folium_param_step,
    resolve_folium_select_display_value, sanitize_folium_params,
};
pub use folium_omni_service::{FOLIUM_OMNI_SONG_REF_PREFIX, LIST_PAGE_FALLBACK, LIST_PAGE_MOST, MAX_KEYS, MAX_QUERY_LENGTH, SEARCH_PAGE_FALLBACK, SEARCH_PAGE_MOST, folium_collection_ref, folium_limit, folium_omni_error, folium_page, folium_song_ref, omni_unavailable, optional_nonempty_string, validate_folium_collection_key, validate_folium_options, validate_folium_query, validate_folium_song_keys};
pub use folium_old_names::{
    FOLIUM_OLD_CLIENT_NAMES, FoliumOldNameRow, FoliumOldNameStore, folium_old_client_names_json,
    folium_old_name_advice, folium_old_name_pattern_matches, folium_old_registry_names_json,
};
pub use folium_scope::{FoliumScope, MAX_INTERVAL_MS, MIN_INTERVAL_MS, adopt_mount_disposer, folium_every_interval, validate_folium_every_ms};
pub use folium_shared::{
    folium_experimental, folium_host_version, folium_market_origin, folium_one_version, folium_shared_data,
    folium_shared_limits,
};
pub use library_adapter::{folium_create_playlist_result, project_folium_are_songs_liked, project_folium_cloud_collection, project_folium_liked_song_count, project_folium_liked_song_ids, project_folium_rank_collections};
pub use loader::{
    AlternateCopy, LoaderReport, ModSystemGate, PreparedMod, plan_mod_load, plan_persisted_mod_load,
    plan_persisted_mod_load_with_builtins,
};
pub use manifest::{
    ClientContext, Dependency, HostRangeClass, LocalizedText, Manifest, ManifestError, ManifestValidation,
    SourceClaims, SourceDeclaration, Version, classify_host_range, parse_dependency, parse_host_range, parse_manifest,
    satisfies_host_range, satisfies_range, validate_manifest,
};
pub use missing_entries::{MissingSelectionsCache, RestoreAction, missing_selections, owner_of_mode, read_saved_mode, restore_saved_selection_actions};
pub use market_catalog::{
    AwesomeDownload, AwesomeEntry, CATALOG_FORMAT, MarketCatalog, MarketCategory, MarketDownload, MarketModEntry, MarketOwner,
    MarketPreview, feedback_url_of, github_repository_of, https_link, issues_url_of as market_issues_url_of, normalize_catalog,
};
pub use market_client::{
    CATALOG_MAX_BYTES, CATALOG_TTL, CatalogResponse, DOWNLOAD_TIMEOUT, FETCH_TIMEOUT, GITHUB_PROXY_PREFIXES, MARKET_ORIGIN,
    MarketInstallResult, MarketProgress, MarketProgressCallback, ModMarket, README_MAX_BYTES, RELEASE_ROUTE_TIMEOUT,
    RELEASE_STALL_TIMEOUT, ReadmeResponse, github_proxy_urls, resolve_market_origin, resolve_release_proxies,
};
pub use market_model::{available_update_of, build_mod_view_items, compare_mod_versions, is_mod_on, matches_mods_query, search_mod_view_items, section_mod_view_items, sort_mod_view_items};
pub use mod_actions::{can_uninstall, primary_action_of};
pub use remote_actions::{FoliumRemoteActionInput, FoliumRemoteActions, ResolvedRemoteAction};
pub use omni_dto::{FOLIUM_COLLECTION_REF_PREFIX, FoliumCollectionRefs, MAX_COLLECTION_REFS, folium_availability_of, folium_can_resolve_songs, folium_collection_kind_of, to_folium_collection_with, to_folium_omni_lyrics, to_folium_omni_provider_info, to_folium_song_details};
pub use omni_resolve_cache::{FoliumResolveCache, RESOLVE_KEEP_MS, RESOLVE_MAX_ENTRIES};
pub use omni_paging::{FoliumOmniList, FoliumOmniPaging, MAX_CURSORS, MAX_LEFTOVER};
pub use omni_providers::{folium_legacy_provider_capabilities, folium_legacy_to_provider_song, folium_legacy_to_unified_song, is_folium_legacy_provider_song, normalize_folium_legacy_provider_song, project_folium_legacy_audio_source, project_folium_legacy_search_page, resolve_folium_legacy_lyrics_answer, validate_folium_omni_provider_definition};
pub use mods_query::{MODS_QUERY_FILTERS, is_empty_mods_query, parse_mods_query, toggle_mods_query_token};
pub use mods_store::{MAX_MOD_LOG_ENTRIES,MOD_UPDATE_CHECK_DELAY_MS,MOD_UPDATE_CHECK_INTERVAL_MS,append_mod_log_entry,mod_market_readme_should_load,mod_market_take_requested_query,mod_settings_row_id,mods_list_after_toggle,mods_selected_after_refresh,next_mod_update_check_delay_ms};
pub use mod_locales::{FoliumLocaleLoad, folium_locale_file_url, load_folium_mod_locales_with};
pub use mod_switch::switch_mod_on_with;
pub use mod_feedback::{COMPOUND_ISSUES_URL, FOLIA_ISSUES_URL, https_link_of, issues_url_of, mod_feedback_of};
pub use mod_cost::{SLOW_MAIN_CALL_MS, SLOW_RUNNING_MS, SLOW_START_MS, describe_mod_cost, is_mod_slow};
pub use param_store::{FoliumParamStore, normalize_folium_params_payload};
pub use playback_adapter::{FoliumDispatchPlayer, FoliumExternalDispatch, folium_counterpart_sources, folium_item_kinds, folium_route_of_answer, folium_song_details_answer, project_folium_audio_source, project_folium_replacement, project_folium_song_availability};
pub use net_service::{FoliumFetchResponseModel, build_fetch_response, fetch_response_json, fetch_response_text, net_failure, net_unavailable, prepare_fetch_init};
pub use platform_raw::{MAX_PARAMS_LENGTH, RAW_STRIP_MAX_DEPTH, RawAccess, check_platform_raw_access, check_platform_raw_params, describe_platform_raw, platform_answer, platform_error, platform_failure_code, strip_raw_credentials, validate_platform_raw_arguments};
pub use playback_service::{MAX_QUEUE_PAGE, QueuePage, permission_error, queue_replace_refs_of, require_service_action, resolve_queue_page, unavailable_error, validate_loop_mode, validate_lyric_seek_seconds, validate_muted, validate_queue_index, validate_seek_seconds, validate_song_ref, validate_volume};
pub use queue_replace::{FoliumQueueReplaceDecision,FoliumQueueReplaceLimiter,QUEUE_REPLACE_MIN_INTERVAL_MS};
pub use queue_undo::{FoliumQueueUndo,FoliumQueueUndoDecision,FoliumQueueUndoSnapshot,PROMPT_AGAIN_AFTER_MS};
pub use queue_version::FoliumQueueVersions;
pub use provider_adapter::{folium_first_external_player, folium_provider_mark, folium_provider_names, normalize_folium_provider_song, plan_folium_provider_presence, project_folium_provider_availability};
pub use ponder_text::{localize_ponder_target, ponder_text_namespace};
pub use mod_errors::translate_mod_error;
pub use recommendations_adapter::{project_folium_daily_style_groups, project_folium_daily_style_songs, project_folium_dislike_answer, project_folium_fm_catalog, project_folium_history_dates, project_folium_history_entries, project_folium_recommendation_preference, project_folium_recommendation_preferences, project_folium_save_preferences_answer};
pub use readme_markdown::{MAX_BLOCKS, MAX_DEPTH, MAX_SPAN, parse_readme, parse_readme_inline};
pub use recommended_mod_name::{RecommendedModNameController, RecommendedModNameStart, recommended_mod_name};
pub use signature::{
    KeyChannel, SignatureStatus, TrustedKey, Verification, builtin_trusted_keys, signed_message, verify_signature,
};
pub use source_adapter_kit::{source_adapter_collection, source_adapter_collections, source_adapter_key, source_adapter_label_of, source_adapter_now, source_adapter_song, source_adapter_songs, source_finite, source_last_of_with_identity, source_list, source_optional_text, source_record, source_text_value};
pub use source_adapter_parts::{FoliumSourceParts, derive_folium_source_capabilities_with, derive_folium_source_declaration, read_folium_source_parts_with};
pub use source_capabilities::{
    FoliumCapabilityKey, folium_custom_capability_matches, folium_source_capability_members,
    folium_source_capability_versions, folium_source_required_members, is_folium_standard_capability,
    parse_folium_capability_key, supports_folium_capability,
};
pub use source_members::folium_source_member_destinations;
pub use request_quota::{ANSWER_WITHIN_MS, FoliumRequestQuota, FoliumSourceOrigin, HOLD_AT_MOST_MS, PER_MOD_AT_ONCE, PER_MOD_PER_MINUTE, PER_SOURCE_AT_ONCE, PER_SOURCE_PER_MINUTE, QuotaStart, WINDOW_MS, quota_error};
pub use secrets::{FOLIUM_SECRET_MAX_BYTES, SecretDeclarations, SecretSubscriptions, secret_call_error, secrets_unavailable};
pub use source_switches::{SourceSwitchOutcome, SourceSwitchTable, matching_refusal, switch_source_state_with};
pub use source_text::{FoliumSourceTextBook, folium_mod_text_namespace, is_folium_text};
pub use stage_display::resolve_folium_display;
pub use stage_registry::{FoliumStageScope, folium_stage_layout_allowed};
pub use status::{FoliumStatus, RecordOutcome, WriteEffect, describe_error};
pub use source_registry::{FoliumSourceHandle, FoliumSourceRegistry, check_folium_source_definition, folium_cover_host_matches, folium_provider_id, folium_source_host_id, is_folium_provider_id};
pub use source_page_store::{
    FoliumPageStorage, FoliumPageStore, MemoryPageStorage, folium_page_store_key, forget_old_page_keys,
};
pub use source_dtos::{
    LYRIC_IDS_DATA_KEY, SOURCE_DATA_MAX_CHARS, is_folium_source_song, to_host_collection, to_host_page, to_host_song,
    to_host_user, to_source_collection, to_source_collection_or_id, to_source_song, to_source_song_or_id,
    to_source_user,
};
pub use source_errors::{
    FOLIUM_SOURCE_ERROR_CODES, FoliumSourceError, create_folium_source_error, folium_source_error_codes_json,
    is_folium_source_error,
};
pub use source_state::{SourceMode, default_source_host_id, source_mode_of, source_state_or_default};
pub use source_ownership::{
    BuiltinCopy, CandidateCopy, OwnershipContext, OwnershipRefusal, ResolvedSource, SourceLegacy, SourceOwnership,
    TrustedSourceRow, claim_refusal, override_refusal, resolve_source_ownership, third_party_source_id,
};
pub use shared_helpers::{build_line_render_hints, builtin_font_stack, folium_get_recent_completed_line, folium_get_upcoming_line, folium_get_upcoming_lines, folium_is_pure_music_text, folium_segment_words, get_line_render_end_time, normalize_font_weight, resolve_theme_font_stack, resolve_theme_font_weight, resolve_theme_translation_font_stack};
pub use visualizer_task_events::{FoliumVisualizerTaskEvents,folium_tuning_event_key};
pub use theme_service::{FoliumThemeWriteLimits, ThemeWriteOutcome, check_folium_theme_input, is_theme_hex_color, theme_write_outcome};
pub use small_registries::{FOLIUM_PANEL_TAB_PREFIX, FOLIUM_STAGE_SLOTS, PROGRESS_BUTTON_SLOTS, folium_panel_tab_id, progress_order_key, progress_seek_target, progress_time_to_ratio, settings_section_scope, settings_section_secret_keys, validate_player_panel_tab, validate_progress_button, validate_progress_layer, validate_settings_section_registration, validate_stage_layer};
pub use sources_service::{FoliumPageStoreCache, resolve_source_host_id, validate_source_page_host_id, validate_sources_access};
pub use tunings_registry::{FoliumTuningKeyOwners, merge_folium_tunings, validate_folium_tuning};
pub use visualizers_registry::{folium_visualizer_label_key, folium_visualizer_mode, folium_visualizer_settings_scope, project_visualizer_registry_entry, resolve_visualizer_label_fallback, validate_visualizer_registration, visualizer_host_layers};
pub use visualizer_service::{FOLIUM_ANIMATION_INTENSITIES, FOLIUM_BEAT_EFFECT_STRENGTH_MAX, FOLIUM_LYRIC_ANTIALIAS_MODES, FOLIUM_LYRIC_RENDER_SCALES, FoliumVisualizerWriteLimits, VisualizerWriteStatus, fit_tuning_value, validate_animation_intensity, validate_background_id, validate_beat_effects_patch, validate_render_quality_patch, validate_tuning_patch, validate_visualizer_mode_id, visualizer_write_with};
pub use ui_service::{DEFAULT_EMBED_ALLOW, EMBED_REFERRER_POLICY, EMBED_SANDBOX, EmbedSpec, player_panel_tab, ui_unavailable, validate_embed, validate_home_tab, validate_navigate};
pub use zip_install::{
    INSTALL_MAX_ARCHIVE_BYTES, INSTALL_MAX_ENTRIES, INSTALL_MAX_FILE_BYTES, INSTALL_MAX_TOTAL_BYTES, InstallSuccess,
    MarketExpectation, STAGING_DIRECTORY, ZipInstallOptions, install_mod_from_zip, prune_staging_directory,
};

pub use mod_manager_classes::{mod_kit_classes, mod_manager_classes_for, settings_card_class_for, settings_divider_class_for, settings_toggle_off_class_for};

pub use export_mode::{export_mode_mod_id, export_mode_problem, export_mode_wait_target};

pub use sources_onboarding::{pick_onboarding_external_sources,pick_onboarding_sources,resolve_sources_onboarding_choices};

