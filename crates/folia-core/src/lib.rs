// Core data types shared by every Folia crate; depends on no other folia crate.

mod account_id_display;
mod acoustics;
mod analysis;
mod audio;
mod audio_eq;
mod audio_input;
mod audio_quality;
pub mod collection_nav;
mod debounced_focus_sync;
pub mod directory_visibility;
mod deep_link;
pub mod eq_mod_curve;
mod explicit;
mod folia_ignore;
pub mod hex_color;
mod language;
pub mod local_groups;
mod local_library_catalog;
mod local_library_watch_records;
mod local_lyric_search_stop;
mod local_song_metadata;
mod local_song_record_equality;
mod loop_mode;
mod lyric_render;
mod lyrics;
mod media_session;
pub mod morph;
pub mod natural;
pub mod folia_home;
pub mod local_collection_cover;
pub mod local_song_field_plan;
pub mod local_song_match_selection;
pub mod folia_playlist_availability;
mod playback_guards;
pub mod queue_ops;
mod playback_listen_tracker;
mod player_like_availability;
mod player_overlay_geometry;
mod ponder_anchor_resolve;
mod ponder_compile;
mod ponder_dom_snapshot;
mod ponder_fit_rects;
mod ponder_focus;
mod ponder_hint_gate;
mod ponder_hover_probe;
mod ponder_index_filter;
mod ponder_keyframes;
mod ponder_seen;
mod ponder_session_keys;
mod ponder_stage_layout;
mod queue;
mod recent_plays;
mod remote_action_activation;
mod remote_control_action_bridge;
mod remote_lyric_layout;
mod scene;
mod scratchpad_canvas;
mod scratchpad_history;
mod scratchpad_order;
mod simple_hook_decisions;
mod small_logic2;
mod small_ui_logic;
mod small_utils;
mod song_notes;
pub mod tempera_archive;
mod theme;
mod theme_editor_palette;
mod theme_sync_action;
mod track;
pub mod visualizer_image_asset;
mod visualizer_mode_stepper;
pub mod visualizer_modes;
mod word_color;

pub use account_id_display::{ACCOUNT_ID_PREFIX, short_account_id};
pub use acoustics::{
    AcousticMaterial, AcousticMesh, AcousticWorld, RoomImpulseResponse, RoomListener, RoomOutput, RoomRequest,
};
pub use analysis::{AnalysisSources, BeatEvent, DrumHits, SmartBeat, StemAnalysis, VocalEnvelope};
pub use audio::{
    AUTOMIX_DEFAULT_SECONDS, AUTOMIX_MAX_SECONDS, AUTOMIX_MIN_SECONDS, AudioFrame, AutomixSettings, STEM_WINDOW_RATE,
    STEM_WINDOW_SEC, StemChunk, StemMixerSettings, StemSource, StemWindow, StemWindowRole,
};
pub use audio_eq::{
    AudioEffects, BandShape, EQUALIZER_FREQUENCIES, EQUALIZER_MAX_GAIN_DB, EQUALIZER_MIN_GAIN_DB, EQUALIZER_Q,
    EqualizerModCurve, EqualizerSettings, EqualizerSlot, SOUND_PRESETS, SoundPreset, preset,
};
pub use audio_input::{AudioInput, Download, DownloadReader, ReadRequest};
pub use audio_quality::{AUDIO_QUALITY_LEVELS, AudioQuality, UNLISTED_AUDIO_QUALITY_LEVELS};
pub use debounced_focus_sync::DebouncedFocusSync;
pub use deep_link::{DeepLink, parse as parse_deep_link};
pub use explicit::{filter_tracks, play_selection};
pub use folia_ignore::{FoliaIgnoreMatcher, create_folia_ignore_matcher, is_ignored_by_folia_matchers};
pub use language::{Language, LanguagePreference};
pub use local_library_catalog::*;
pub use local_library_watch_records::{
    LocalLibraryChangeSummary, is_observer_error_record, is_relevant_local_library_change, summarize_local_library_changes,
};
pub use local_lyric_search_stop::*;
pub use local_song_metadata::{
    EMBEDDED_METADATA_VERSION, OLDEST_TRUSTED_EMBEDDED_METADATA_VERSION, build_imported_metadata_snapshot,
    get_local_song_imported_album_name, get_local_song_imported_artist_names, get_local_song_online_artist_names,
    get_local_song_online_cover_url, has_read_embedded_metadata, strip_local_audio_extension,
};
pub use local_song_record_equality::is_same_local_song_record;
pub use loop_mode::{next_loop_mode, shown_loop_mode};
pub use lyric_render::{LYRIC_RENDER_SCALES, LyricAntialias, LyricRenderOverride, LyricRenderQuality};
pub use lyrics::{
    BackgroundVocal, ChorusRange, INTERLUDE_TEXT, Line, LyricAlternateText, LyricRuby, LyricSyllable, Lyrics,
    SubtitleContentMode, Word,
};
pub use media_session::{
    MediaImageInit, MediaMetadataInit, MediaPositionState, MediaSessionSink, MediaSessionTrackMetadata,
    create_media_session_position_state, get_supported_media_session_artwork_url, is_media_session_source_ready,
    publish_media_session_track,
};
pub use playback_guards::*;
pub use playback_listen_tracker::{
    MAX_PROGRESS_STEP_SECONDS, MIN_LISTEN_SECONDS, PlaybackListenProgress, PlaybackListenReport, PlaybackListenTracker,
};
pub use player_like_availability::{OnlineLikeCapabilities,can_dislike_current_song,likes_go_to_folia,resolve_like_availability};
pub use player_overlay_geometry::{clip_player_layout_rect, freeze_player_layout, same_player_layout};
pub use ponder_anchor_resolve::{
    PonderAnchorOffset, PonderAnchorPoint, PonderAnchorSource, PonderExpand, PonderRelativeRect, PonderSize,
    PonderViewportRect, anchor_point_to_px, relative_rect_to_px, resolve_ponder_anchors, viewport_rect_to_px,
};
pub use ponder_compile::{
    PONDER_DEFAULT_DWELL_MS, PonderCompileEntry, PonderCompileKeyframe, PonderCompilePlan, PonderCompileStep,
    compile_ponder_scene,
};
pub use ponder_dom_snapshot::{PonderDomRectSnapshot, refresh_ponder_dom_rect_snapshot};
pub use ponder_fit_rects::{DEFAULT_GAP_PX, PonderRect, PonderStageChrome, PonderViewport, fit_rects_to_stage};
pub use ponder_focus::{
    DEFAULT_RADIUS_PX, FRAME_PAD_PX, PonderCaptionEntry, PonderCaptionWindow, PonderFocusBeat, PonderFocusBox,
    caption_windows, focus_beats, focus_frame_box,
};
pub use ponder_hint_gate::should_offer_ponder_hint;
pub use ponder_hover_probe::{PONDER_HOVER_DELAY_MS, PonderHoverGateInput, PonderHoverOutput, PonderHoverProbe};
pub use ponder_index_filter::{PonderIndexGroup, filter_ponder_index};
pub use ponder_keyframes::{
    PonderKeyframe, PonderTimelineEntry, PonderTimelinePlan, SEEK_TOLERANCE_MS, keyframe_index_at, keyframe_settle_at,
    keyframe_ticks, next_keyframe_at, prev_keyframe_at,
};
pub use ponder_seen::{
    MAX_ENTRIES as PONDER_SEEN_MAX_ENTRIES, parse_ponder_seen, serialize_ponder_seen, with_ponder_seen,
};
pub use ponder_session_keys::{
    PonderSessionKeyDecision, PonderSessionKeyEffect, effective_key_code, ponder_session_key_decision,
    ponder_step_scene_index,
};
pub use ponder_stage_layout::{
    BOTTOM_BAND_PX, PonderStageScreen, SCREEN_ASPECT, SCREEN_MIN_HEIGHT_PX, SCREEN_MIN_WIDTH_PX, SCREEN_WIDTH_PX,
    SIDE_PX, TOP_BAND_PX, ponder_stage_screen,
};
pub use queue::{Origin, Queue, QueueSnapshot, Repeat};
pub use recent_plays::*;
pub use remote_action_activation::{
    RemoteActionActivation, RemoteActionDescriptorKey, RemoteActionsSnapshotKey, create_remote_action_activation,
};
pub use remote_control_action_bridge::{RemoteActionSpec, RemoteActionsSource, RemoteControlActionBridge};
pub use remote_lyric_layout::{
    REMOTE_LYRIC_MAIN_ROWS, REMOTE_LYRIC_SUB_ROWS, RemoteLyricLayout, default_remote_lyric_layout,
    parse_remote_lyric_layout, read_remote_lyric_layout, serialize_remote_lyric_layout, with_remote_lyric_pairs,
    with_remote_lyric_row,
};
pub use scene::{CinemaOptions, SceneId, SceneQuality};
pub use scratchpad_canvas::*;
pub use scratchpad_history::*;
pub use scratchpad_order::*;
pub use simple_hook_decisions::{update_indicator_visible, window_buttons_at_top_left};
pub use small_logic2::{
    HifiPanelState, NEW_FEATURES_RELEASE_CODENAME, NEW_FEATURES_RELEASE_FEATURE_IDS, NEW_FEATURES_RELEASE_I18N_KEY,
    NEW_FEATURES_RELEASE_SERVICE_PACK, can_switch_to_provider_directly, describe_daily_style,
    local_metadata_fill_idle_status_key, resolve_online_provider_account_view, same_daily_style,
    settings_card_class_for, settings_divider_class_for, settings_toggle_off_class_for, toggle_daily_style_tag,
    web_audio_signal,
};
pub use small_utils::{format_byte_size, open_ai_endpoint_of, shuffled_copy};
pub use small_ui_logic::{
    NEUTRAL_PLATFORM_MARK_COLOR, PerfCheckSettings, PersonalFmLandings, external_source_name, filter_remote_queue,
    folium_provider_id, is_folium_provider_id, login_method_icon, loop_mode_icon_name, loop_mode_label_name,
    normalize_search_text, parse_number_text, perf_setting_labels, perf_settings_line, playback_route_summary,
    ponder_timeline_seeks, resolve_platform_mark, split_words,
};
pub use song_notes::*;
pub use theme::{AnimationIntensity, Rgb, Theme, ThemeFontStyle};
pub use theme_editor_palette::{RECOMMENDED_COLOR_LIMIT, build_recommended_colors, collect_theme_colors, normalize_palette_color};
pub use theme_sync_action::{COMPLETE_STATE_HOLD_MS, ThemeSyncAction, ThemeSyncStart, ThemeSyncState};
pub use visualizer_image_asset::*;
pub use visualizer_mode_stepper::{
    RANDOM_VISUALIZER_CHOICE, STEP_NOTIFY_DELAY_MS, VisualizerModeStepper, VisualizerStepAction, visualizer_step_from,
};
/// Which playback engine owns the audible track: the normal decoded pipeline, the mpv HiFi engine,
/// or a player outside this application. Route decisions are made at every track start and are not persisted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackRoute {
    #[default]
    Web,
    Hifi,
    External,
}

pub use track::{ArtistRef, CrossProviderMode, OnlineId, OnlineTrackInfo, ReplayGain, Track};
pub use word_color::{
    CjkMatchMode, WordColor, WordColorRange, parse_color, resolve_token_color_map, resolve_word_color,
    word_color_ranges,
};
