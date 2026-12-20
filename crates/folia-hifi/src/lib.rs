// HiFi mpv second-engine control plane. This crate deliberately does not modify or embed folia-player.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod approved_path;
pub mod args;
pub mod config_select;
pub mod engine;
mod automix_gate;
mod media_keepalive;
mod mpris;
mod route_transport;
mod web_yield;
mod gapless;
mod gapless_preload;
pub mod ipc;
pub mod route;
mod playback_begin;
mod route_guard;
mod track_load;
mod track_store;
mod transport;
mod web_route_notice;
pub mod runtime;
mod runtime_install;
mod runtime_manifest;
pub mod session;
pub mod signal;
pub mod source_bridge;
pub mod source_responder;
pub mod source_spec;

pub use config_select::{HifiPreferenceSnapshot, select_hifi_engine_config};
pub use approved_path::{APPROVED_PATH_SEGMENTS, ApprovedMpvPathStore, LEGACY_MANUAL_PATH_SETTING_KEY, is_reserved_hifi_setting_key};
pub use args::{
    IpcKind, build_loadfile_command, build_mpv_args, build_pipe_name, effective_exclusive, sanitize_audio_device,
};
pub use engine::{BeginOutcome, HifiEngine, HifiEngineError, HifiEngineSettings};
pub use route_transport::{HifiResumeDecision,HifiRouteTransportModel,HifiSeekDecision,resume_hifi_playback_decision,seek_hifi_route_decision};
pub use mpris::{MPRIS_ARTWORK_MIME_TYPES,mpris_command_action,mpris_command_enabled,mpris_status_of,read_mpris_artwork_decision};
pub use media_keepalive::{KEEP_ALIVE_ATTRIBUTE,OUTPUT_PROBE_PANEL_INTERVAL_MS,OUTPUT_PROBE_SETTLE_MS,SILENCE_SAMPLE_RATE,SILENCE_SECONDS,audio_out_params_key,build_silent_wav,is_exclusive_hifi_output,keep_alive_action,should_probe_output};
pub use web_yield::{PLAYBACK_DECK_ATTRIBUTE,find_playback_deck_ids,resume_web_engine_plan,select_hifi_signal_inputs,web_engine_route_change_action,yield_web_engine_plan};
pub use automix_gate::hifi_blocks_automix;
pub use gapless_preload::{GAPLESS_PRELOAD_DELAY_MS,hifi_gapless_next_song};
pub use gapless::{can_queue_hifi_after,hifi_gapless_pair,promote_hifi_next_decision,should_forget_hifi_source};
pub use ipc::{IpcError, MpvIpcClient};
pub use playback_begin::{can_adopt_hifi_running_snapshot,hifi_gapless_begin_adoption};
pub use track_store::HifiTrackStoreModel;
pub use track_load::{BUSY_RETRY_COUNT,BUSY_RETRY_DELAY_MS,HifiLoadJobIdentity,HifiLoadLifecycle,START_NEAR_END_SEC,WEB_HANDOVER_WINDOW_MS,busy_retries_left,busy_retry_continue,hifi_load_start_sec,hifi_source_request,song_duration_sec};
pub use transport::{HifiTransportAction,hifi_transport_is_paused,hifi_transport_pause,hifi_transport_resume,hifi_transport_seek};
pub use route_guard::{HifiRouteGuard,HifiRouteGuardEffects};
pub use web_route_notice::HifiWebRouteNotice;
pub use route::{HifiRouteContext, PlaybackKind, playback_kind_of_track, resolve_playback_route, resolve_track_route};
pub use runtime::{RuntimeProbe, RuntimeSource, RuntimeStatus, detect_in_candidates, detect_mpv, detect_mpv_with_downloaded, select_runtime_status};
pub use runtime_install::{HifiInstallProgress, HifiInstallResult, cancel_install, install_progress, install_runtime, installing_now};
pub use runtime_manifest::{
    ArchiveEntry, InstalledRuntimeVersion, RuntimeBuild, RuntimeInstallTarget, RuntimeManifest, asset_name_of,
    download_sources_for, embedded_manifest, executable_path_for, list_installed_versions, meets_minimum_version,
    resolve_install_target, runtime_root_for, safe_entry_segments,
};
pub use session::{HifiConfig, HifiDevice, HifiError, HifiErrorCode, HifiSession, HifiSnapshot, HifiStatus};
pub use source_responder::{HifiSourceResponderModel,create_hifi_source_key};
pub use source_bridge::{
    ByteRange, RegisteredSource, SourceBridge, SourceBridgeError, SourceErrorCode, parse_range_header,
};
