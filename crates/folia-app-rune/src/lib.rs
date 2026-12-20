//! # folia-app-rune — the rune host application (Stage 3 skeleton)
//!
//! The crate that becomes Folia's executable as the rune migration proceeds.
//! This slice delivers the skeleton:
//!
//! - [`playback`]: the iced-free playback read surface in real
//!   `folia-core`/`folia-player` types — mock-driven now, with
//!   [`playback::PlaybackSource`] as the seam the Stage 6 engine adapter
//!   implements;
//! - [`scene`]: the port of the iced shell's playback→`Scene` mapping;
//! - [`state`]: `AppState` implementing both integration traits;
//! - [`view`]: the scene root (visualizer slot + chrome, later screens stack
//!   above in painter order);
//! - [`build_app`]: the full wiring — shell window, compositor with the
//!   visualizer bridge, and shell services.
//!
//! ## Design decisions (recorded for the migration plan)
//!
//! - **The iced `Playback` controller is not portable.** It is a UI task
//!   orchestrator (iced::Task, casting, omni, store), not a state type. What
//!   ports is its read surface; the write side will be rebuilt around
//!   `folia_player::Player` in Stage 6 with far less framework glue because
//!   rune's update model is pull-based rather than message-passing.
//! - **Scene lifetimes dictate ownership.** `Scene<'a>` borrows lyrics,
//!   theme, audio and seed from app state, so the state owns one seed buffer
//!   rewritten on track change rather than allocating per frame.
//! - **`visualizer_animating` is purely about content.** The shell ANDs the
//!   answer with occlusion and Game Mode, so the app answers "is the music
//!   moving" and nothing else.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::dbg_macro,
    clippy::print_stdout,
    clippy::print_stderr
)]

pub mod debug_probe;
#[cfg(feature = "alloc-count")]
pub mod alloc_count;
pub mod electron_import;
pub mod export_video;
pub mod directory_batch_host;
pub mod directory_effects;
pub mod directory_panel_host;
pub mod deep_links;
pub mod hidden_window_ops;
pub mod mod_media_bridge;
pub mod lattice_tools;
pub mod lyric_match_host;
pub mod lyric_match_ui;
pub mod morph_overlay;
pub mod scratchpad_ui;
mod player_panel_ui;
pub mod theme_editor_ui;
pub mod song_notes_host;
pub mod bravais_collection;
mod bravais_keys;
mod room_sound;
mod seat_map;
pub mod capsule_host;
pub mod hifi_host;
pub mod library_host;
pub mod library_nav;
pub mod engine;
mod lyric_host;
pub mod cinema_host;
pub mod image_host;
pub mod cappella_host;
mod sora_host;
mod latent_host;
pub mod widgets;
pub mod automix_queue;
pub mod now_playing;
mod status_toast;
pub mod obs_config;
pub mod obs_host;
pub mod lyric_cache_host;
pub mod lyric_api;
mod lyric_window;
pub mod remote_window;
pub mod online_lyrics_state_host;
pub mod online_host;
pub mod online_collection_cache;
pub mod online_library;
pub mod global_shortcuts;
pub mod palette;
pub mod palette_keys;
pub mod smtc;
pub mod thumbbar;
pub mod update_host;
pub mod tray_modes;
pub mod palette_search;
pub mod palette_texts;
pub mod palette_syntax;
pub mod palette_view;
pub mod listen_tracker;
pub mod playback;
pub mod shuffle_round;
pub mod queue_search;
pub mod automix_stems;
pub mod balance;
pub mod stem_mixer;
pub mod scene;
pub mod smart_beat;
pub mod settings;
pub mod settings_ui;
pub mod sources_onboarding_ui;
pub mod sleep_timer;
pub mod transition_cue;
pub mod add_picker;
pub mod search_overlay;
pub mod playlist_host;
pub mod shortcuts_host;
pub mod wallpaper_host;
pub mod local_library_host;
pub mod collection_ops;
pub mod remote_lan;
pub mod jam_host;
pub mod ponder_tour;
pub mod choice_picker;
pub mod help_ui;
pub mod local_song_match;
pub mod tui_suite;
pub mod lattice_extras;
pub mod onboarding_ui;
pub mod settings_bundle;
pub mod external_url;
pub mod recognition_host;
pub mod recognition_ui;
pub mod presence_host;
pub mod update_ui;
#[cfg(target_os = "linux")]
pub mod mpris_host;
#[cfg(not(target_os = "linux"))]
pub mod mpris_host {
    pub fn sync(_state: &mut super::state::AppState) {}
}
mod surface_catalog;
pub mod surface_commands;
pub mod signin_overlay;
pub mod machi_camera_bar;
pub mod mod_bridge;
pub mod mod_hooks;
mod mod_host;
pub mod mod_runtime;
pub mod stage_host;
pub mod stage_player_backend;
pub mod state;
pub mod url_background_actions;
pub mod url_background_host;
pub mod view;
pub mod workbench;

use std::sync::Arc;

use folia_shell_rune::compositor::ShellCompositor;
use folia_shell_rune::shared::ShellShared;
use folia_shell_rune::window::{self, ShellWindowConfig};
use folia_shell_rune::{debug, tray};
use folia_visualizer_rune::VisualizerProducer;
use folia_visualizer_rune::cinema_producer::CinemaProducer;
use folia_visualizer_rune::image_producer::ImageProducer;
use folia_visualizer_rune::latent_producer::LatentProducer;
use folia_visualizer_rune::sora_producer::SoraProducer;

use crate::state::AppState;

/// The shared instance lives in a static because `AppSpec::init` is a plain
/// fn pointer. The compositor, the window services and the app state must
/// see one set of atomics.
static SHARED: std::sync::OnceLock<Arc<ShellShared>> = std::sync::OnceLock::new();

/// The setup waker, visible to the library scan thread's wake closure — the
/// scan spawns in `init` before `setup` runs, so the closure reads the
/// static lazily; a scan finishing before the first frame is drained by
/// that frame's pump anyway.
pub(crate) static SCAN_WAKER: std::sync::OnceLock<rune::Waker> = std::sync::OnceLock::new();

fn init() -> AppState {
    // Tests drive PlaybackView's mock clock directly. Opening the real engine
    // here makes its empty deck overwrite that fixture state on the next pump.
    match SHARED.get() {
        Some(shared) => AppState::new(shared.clone()),
        None => AppState::new(ShellShared::new()),
    }
}

/// `init` with the production settings: the disk-backed store under the
/// standard config directory, shared with the iced app's files.
fn init_production() -> AppState {
    let app_name = if cfg!(debug_assertions) { "Folia-rust-dev" } else { "Folia-rust" };
    startup_trace("init:start");
    let app_dirs = folia_store::AppDirs::new(app_name);
    // Freshness is upstream's once-only pre-write judgment: compute it before AppSettings or any
    // provider restoration can create the first domain file.
    let config_was_fresh = app_dirs.as_ref().ok().is_some_and(|dirs| crate::mod_runtime::config_profile_fresh(&dirs.config));
    // A first launch with no Rust TOML config imports the Electron profile once (marker-guarded)
    // before AppSettings::load reads the config directory. An imported profile is not a fresh
    // install for onboarding purposes.
    let imported_from_electron = if config_was_fresh {
        app_dirs
            .as_ref()
            .ok()
            .is_some_and(|dirs| crate::electron_import::first_launch(&dirs.config, &dirs.data, app_name))
    } else {
        false
    };
    let fresh_profile = config_was_fresh && !imported_from_electron;
    let settings = match &app_dirs {
        Ok(dirs) => crate::settings::AppSettings::load(folia_store::Store::at(&dirs.config)),
        Err(error) => {
            tracing::warn!(%error, "config directory unavailable — settings are in-memory this run");
            crate::settings::AppSettings::in_memory()
        }
    };
    folia_store::install_active_network(settings.network.clone());
    startup_trace("init:settings_loaded");
    let mut state = match SHARED.get() {
        Some(shared) => AppState::with_settings(shared.clone(), settings),
        None => AppState::with_settings(ShellShared::new(), settings),
    };
    startup_trace("init:state_built");
    // Upstream ships the pinned models beside the executable and keeps the
    // analysis cache in the data dir; both are inputs to the smart-beat
    // worker, which reports their absence as a status rather than failing.
    let models = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
        .unwrap_or_else(|| std::path::Path::new(".").to_path_buf())
        .join("assets")
        .join("models");
    state.stem_models = Some(models.clone());
    // The audio engine is opened lazily on the first play/seek intent (or by
    // an auto-playing restored session) instead of at startup: it is not
    // needed for the first frame and its output/decoder buffers are idle
    // memory otherwise.
    startup_trace("init:engine_lazy");
    if let Ok(dirs) = folia_store::AppDirs::new(if cfg!(debug_assertions) { "Folia-rust-dev" } else { "Folia-rust" }) {
        let store = folia_store::Store::at(&dirs.config);
        state.attach_recognition_store(dirs.config.clone());
        let session: folia_store::PlaybackSession = store.load_or_default();
        state.restore_session(session);
        state.nav = crate::state::resolve_startup_view(
            state.settings.desktop.open_player_on_launch,
            state.settings.playback.entry_view,
            state.queue.len(),
        );
    }
    startup_trace("init:session_restored");
    if let Ok(dirs) = folia_store::AppDirs::new(if cfg!(debug_assertions) { "Folia-rust-dev" } else { "Folia-rust" }) {
        let slot = crate::library_host::LibrarySlot::default();
        state.library_slot = Some(slot.clone());
        let wake: rune::Waker = Arc::new(|| {
            if let Some(waker) = SCAN_WAKER.get() {
                waker();
            }
        });
        state.library_db = Some(dirs.data.join("library.db"));
        state.cache_dir = Some(dirs.cache.clone());
        folia_player::transcode::configure(state.settings.playback.transcode_fallback, dirs.cache.clone());
        state.data_dir = Some(dirs.data.clone());
        state.install_personal_fm_store(&dirs.data);
        state.install_hidden_collections(&dirs.data);
        let online_cache = state.settings.storage.cache_path(&dirs.cache).to_path_buf();
        state.online_cache_dir = Some(online_cache.clone());
        // With the mod system switched off, every built-in/Host provider
        // disabled and no custom sources configured, nothing can consume an
        // online host: building its tokio runtime, HTTP stack and provider
        // registry (and hydrating empty snapshots) is pure startup and idle
        // memory cost. The all-optional online paths already handle `None`.
        const DISABLED_SOURCE_IDS: [&str; 11] = [
            "netease", "kugou", "qq", "bodian", "ytm", "spotify", "qishui", "navidrome", "appleMusic", "fnmusic",
            "lxmusic",
        ];
        let online_needed = state.settings.desktop.mod_system_enabled
            || !state.settings.sources.enabled.is_empty()
            || !state.settings.sources.scripts.is_empty()
            || DISABLED_SOURCE_IDS
                .iter()
                .any(|id| state.source_states.get(*id).map(String::as_str) != Some("disabled"));
        if online_needed {
            match crate::online_host::OnlineHost::new(
                online_cache,
                if cfg!(debug_assertions) { "Folia-rust-dev" } else { "Folia-rust" }.to_owned(),
            ) {
                Ok(online) => {
                    online.omni().set_cache_limit_bytes(state.settings.storage.media_cache_limit_bytes);
                    online.omni().set_hide_explicit(state.settings.content.hide_explicit);
                    online
                        .omni()
                        .set_cross_provider_mode(state.settings.playback.cross_provider_resolution);
                    online.omni().set_source_states(state.source_states.clone());
                    online.restore_sources(folia_store::Store::at(&dirs.config), dirs.data.clone());
                    // Restore provider sessions from the keyring (including sessions written by the
                    // first-launch Electron import) before refreshing the cached account rows.
                    online.restore_sessions();
                    state.online = Some(online);
                    state.hydrate_online_account_snapshots();
                }
                Err(error) => tracing::warn!(%error, "online music unavailable"),
            }
        } else {
            tracing::info!("online host skipped: no enabled sources");
        }
        if state.settings.hifi.enabled {
            match crate::hifi_host::HifiHost::new(
                state.settings.hifi.clone(),
                state.settings.playback.volume,
                state.settings.playback.muted,
            ) {
                Ok(hifi) => state.hifi = Some(hifi),
                Err(error) => tracing::warn!(%error, "HiFi engine unavailable"),
            }
        }
        startup_trace("init:online_ready");
        let mod_gate = folia_mods::ModSystemGate {
            mod_system_enabled: state.settings.desktop.mod_system_enabled,
            community_enabled: state.settings.desktop.mod_community_enabled,
        };
        if mod_gate.mod_system_enabled || mod_gate.community_enabled {
            let mut mods = crate::mod_runtime::ModSupervisor::new_with_profile(
                folia_store::Store::at(&dirs.config),
                dirs.data.clone(),
                if cfg!(debug_assertions) { "Folia-rust-dev" } else { "Folia-rust" }.to_owned(),
                fresh_profile,
            );
            if let Some(online) = state.online.as_ref() {
                mods.set_online_access(online.omni().clone(), online.runtime_handle());
            }
            mods.reload(state.online.as_ref().map(|host| host.omni()), mod_gate);
            startup_trace("init:mods_loaded");
            state.mods = Some(mods);
        } else {
            // The master switch disables every mod/source: do not build the
            // production mod host, its loopback media bridge or scan the mod
            // directories. All `state.mods` consumers already handle `None`.
            tracing::info!("mod system disabled; mod host skipped");
        }
        state.smart_beat.configure(models.clone(), dirs.data.join("analysis.db"));
        if let Some(engine) = state.engine.as_mut() {
            engine.set_stem_models(models);
        }
        crate::library_host::spawn_scan(dirs.data.join("library.db"), dirs.cache.clone(), slot, wake);
        startup_trace("init:scan_spawned");
        state.sync_obs_browser_source();
        if fresh_profile {
            state.begin_fresh_onboarding();
        }
        startup_trace("init:done");
    }
    join_font_install();
    state
}

/// Assemble the host app: state, view, shell window configuration, the
/// compositor boundary with the visualizer producer attached.
pub fn build_app(shared: Arc<ShellShared>) -> rune::App<AppState> {
    let app = build_app_with_init(shared, init_production);
    // Upstream's window-state restore: reopen at the saved frame; rune drops
    // the saved position itself when no connected display shows it.
    match production_saved_placement() {
        Some(placement) => app.window_placement(placement),
        None => app,
    }
}

/// The production window's saved frame, read before the app builder runs —
/// the placement must be on the builder before `run`, while the settings the
/// init loads only exist inside it. The document is tiny and the load
/// side-effect-free, so the doubled read costs nothing.
fn production_saved_placement() -> Option<rune::WindowPlacement> {
    let dirs = folia_store::AppDirs::new(if cfg!(debug_assertions) { "Folia-rust-dev" } else { "Folia-rust" }).ok()?;
    let desktop: folia_store::DesktopSettings = folia_store::Store::at(&dirs.config).load_or_default();
    desktop.window_placement.map(rune_placement_of)
}

/// Test/headless assembly with ephemeral in-memory settings. Integration tests
/// must not share the real debug profile: parallel tests otherwise mutate one
/// another's theme, library suite and panel state through disk-backed TOML.
/// The transport tick, upstream's `<audio>` event semantics: `onEnded`
/// fires independent of rendering, so the queue advance cannot live on
/// view construction alone — at a natural end the visualizer goes idle,
/// frames stop, and a frame-only pump never observes the state it must
/// react to. The poll re-runs the one-shot advance whenever it is pending
/// and reschedules itself through `wake_after` only while a track is in
/// flight, so an idle or paused player costs nothing (upstream's silent
/// audio element fires no events either). While frames flow the poll runs
/// on each of them, so the wake chain is always armed before the end.
fn transport_tick(state: &mut AppState, _clock: f64, tx: &mut rune::Tx) -> bool {
    let before = state.playback.status().state;
    // Upstream App.tsx: the player panel auto-closes when the player view is
    // left and never reopens by itself — enforced here rather than at every
    // nav mutation for the same reason upstream uses an effect: any path that
    // leaves the player surface counts.
    if state.nav != crate::state::NavSurface::Player && state.player_panel_open {
        state.player_panel_open = false;
    }
    if !std::env::var("FOLIA_BISECT").unwrap_or_default().contains("noend") {
        state.handle_track_end();
    }
    // Mod timers need no shell pump: each runtime worker self-ticks in its
    // idle() on every 25ms receive timeout (runtime.rs) — upstream's exact
    // shape, where the timers live in the mod process and cost the renderer
    // nothing. Driving them from this poll redraws an idle window.
    // tweenTo (useBravaisCamera): the bravais camera flight steps here —
    // the wake chain arms only while a flight is live, so the idle wall
    // keeps its strict zero render cost.
    let flying = state.step_bravais_camera_flight();
    if flying {
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    // Pan inertia coasting and the wheel chase — same arm-only-while-live
    // wake discipline as the camera flight.
    if state.step_bravais_pan_motion() {
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    // The hover pop transition — same arm-only-while-live discipline.
    if state.step_bravais_hover_motion() {
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    // The seam content flip — same arm-only-while-live discipline.
    if state.step_bravais_seam_flip() {
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    // The wall handoff session's timer queue and fade cross-fade — same
    // arm-only-while-live wake discipline.
    if state.pump_wall_handoff() {
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    // The morph flight carrier: frames while a card is in the air.
    if crate::morph_overlay::pump_morph_flight(state) {
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    // The lyric match window's async probe: upstream's answers land on React's
    // event-driven repaint, here a concluded search still needs a frame to be
    // polled and drawn — arm the chain while a search or save is in flight, so
    // a paused player's window is not the strict-zero idle case.
    if state.lyric_match.is_some() {
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    // Poll here as well as in the visualizer scene: the tick runs independent of
    // which surface the frame builds, so answers land even with the dialog over
    // a surface whose scene omits the visualizer. Job answers are consumed once,
    // so the doubled call is a cheap no-op in the common case.
    // A landing needs the trailing frames too: the tick ordering can put the
    // poll after the frame build, and the busy chain stops the moment the
    // answer arrives — arm once more so the landed state is drawn.
    if state.poll_lyric_match() {
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    // Online audio preparation is transport, not rendering: upstream's promise
    // settles while the window is hidden, whereas rune's full engine pump lives
    // on drawn frames. Poll the idempotent preparation step here and keep a
    // bounded wake chain only while its job is in flight.
    state.pump_online_audio_transport();
    if state.online_audio_pending() {
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    // Online supply/page answers use the same cross-surface rule: collection home
    // frames can omit the visualizer producer entirely, so the visualizer pump is
    // not a reliable delivery point. Job completion wakes this poll; the second
    // visualizer-side poll is a consumed-channel no-op.
    state.pump_online_library();
    if state.online.as_ref().is_some_and(|host| host.library_jobs_pending()) {
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    // The library scan/import slot obeys the same cross-surface rule: the scan
    // thread's completion wakes this poll, and upstream's collection refills
    // reactively with no further interaction. When rows land, arm one trailing
    // turn so the refilled collection is the frame that draws.
    if state.drain_library_slot() {
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    // A bare completion wake draws nothing on the strict-zero idle window —
    // the chain lives only while a scan thread is in flight, exactly the
    // lyric-match probe's discipline.
    if crate::library_host::scan_in_flight() {
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    // System-wide playback shortcuts follow the settings: the resolved set is
    // cached inside, so this is a comparison in the common case — upstream's
    // settings-change → apply shape, serviced by the same pump discipline.
    crate::global_shortcuts::maintain(state);
    // Desktop lyric window show/hide + click-through runtime sync — a
    // comparison in the common case; also flushes its drag-position debounce.
    // The desktop lyric and remote windows self-pump their content through
    // their own SharedWindowSpec::poll wake chains — cross-window dirty
    // marking does not wake a shared window's event loop in rune afd6ec0.
    // These calls remain the transition driver: a window hidden has no frames
    // and its poll chain is dead, so the open/close show-hide and the settings
    // toggles are applied from the main window's pump — a comparison in the
    // common case.
    crate::lyric_window::sync(state, tx);
    crate::lyric_api::sync(state);
    crate::remote_window::sync(state, tx);
    crate::wallpaper_host::sync(state, tx);
    crate::local_library_host::sync(state, tx);
    crate::collection_ops::sync(state, tx);
    crate::remote_lan::sync(state, tx);
    crate::jam_host::sync(state, tx);
    crate::recognition_host::tick(state, tx);
    crate::presence_host::sync(state);
    pump_window_placement(state);
    let after = state.playback.status().state;
    // Upstream useElectronDisplaySleepBlocker.ts: the blocker is active exactly
    // while the keep-screen-awake setting is on and playback is playing
    // (displaySleepBlocker.cjs over powerSaveBlocker 'prevent-display-sleep').
    // The primitive is atomic-guarded, so this sync is a comparison in the
    // common case; on non-Windows targets it is a no-op.
    folia_render::windows_power::set_display_awake(
        state.settings.desktop.keep_screen_awake && matches!(after, folia_player::PlayerState::Playing),
    );
    // Upstream navigator.mediaSession, free in Chromium: the Windows system
    // media panel (SMTC) — metadata, playback status and the position state
    // are one diffed publication, and the panel's buttons drain into the
    // same transport mapping the hardware media keys take.
    #[cfg(windows)]
    {
    crate::smtc::sync(state);
    crate::mpris_host::sync(state);
        crate::thumbbar::sync(state);
    }
    // Upstream scheduleStartupUpdateCheck: one check 4.5s after launch when
    // the setting allows; cross-platform, unlike the shell integrations above.
    crate::update_host::startup_tick(state);
    #[cfg(windows)]
    crate::tray_modes::sync(state);
    if matches!(before, folia_player::PlayerState::Playing) || matches!(after, folia_player::PlayerState::Playing) {
        tx.wake_after(std::time::Duration::from_millis(33));
    }
    if std::env::var("FOLIA_TICK_DEBUG").is_ok() {
        eprintln!("[tick] state={before:?} pos={:.1}", state.playback.status().position);
    }
    state.playback.status().state != before
}

pub fn build_test_app(shared: Arc<ShellShared>) -> rune::App<AppState> {
    build_app_with_init(shared, init)
}

fn saved_placement_of(placement: rune::WindowPlacement) -> folia_store::SavedWindowPlacement {
    folia_store::SavedWindowPlacement {
        x: placement.position.0,
        y: placement.position.1,
        width: placement.content_size.0,
        height: placement.content_size.1,
        scale: placement.scale,
        maximized: placement.maximized,
        full_screen: placement.full_screen,
        restore: placement.restore,
    }
}

fn rune_placement_of(saved: folia_store::SavedWindowPlacement) -> rune::WindowPlacement {
    rune::WindowPlacement {
        position: (saved.x, saved.y),
        content_size: (saved.width, saved.height),
        scale: saved.scale,
        maximized: saved.maximized,
        full_screen: saved.full_screen,
        restore: saved.restore,
        ..Default::default()
    }
}

/// Upstream's window-state keeper: placements land coalesced per idle turn,
/// so the write is debounced — persisting happens only once the window has
/// sat still, never once per drag frame, and at once on close below.
fn pump_window_placement(state: &mut AppState) {
    let Some((placement, at)) = state.pending_window_placement else { return };
    if at.elapsed() < std::time::Duration::from_millis(1500) {
        return;
    }
    state.settings.desktop.window_placement = Some(saved_placement_of(placement));
    state.settings.save_desktop();
    state.pending_window_placement = None;
}

/// Upstream main.cjs 'close' interception: with `closeToTray` stored, closing
/// the window hides it instead of ending the app — one funnel for the custom
/// caption button (`shell_close_request`) and the native close path
/// (`on_close_request`). Hiding trips the visibility hook, so presents stop
/// entirely; tray activation or a second launch restores with `open`, the
/// same restore path game mode already uses. The tray Quit item remains the
/// way to actually exit, exactly upstream's "app.quit() still emits a real
/// close" exception inverted — here Quit never passes this funnel.
pub(crate) fn close_or_hide_to_tray(state: &mut AppState, tx: &mut rune::Tx) {
    if state.settings.desktop.close_to_tray {
        folia_shell_rune::shared::set_window_open(&state.shared, false);
    } else {
        tx.close_window();
    }
}

/// Upstream main.cjs `window-minimize`: with `minimizeToTray` on the caption
/// minimize button hides the window to the tray, otherwise it minimizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinimizeAction {
    Minimize,
    HideToTray,
}

pub fn resolve_minimize_action(state: &AppState) -> MinimizeAction {
    if state.settings.desktop.minimize_to_tray {
        MinimizeAction::HideToTray
    } else {
        MinimizeAction::Minimize
    }
}

/// The minimize funnel for the caption button: hide-to-tray keeps the process
/// (and playback) alive exactly like close-to-tray; the tray restores it.
pub(crate) fn minimize_or_hide_to_tray(state: &mut AppState, tx: &mut rune::Tx) {
    match resolve_minimize_action(state) {
        MinimizeAction::HideToTray => folia_shell_rune::shared::set_window_open(&state.shared, false),
        MinimizeAction::Minimize => tx.minimize(),
    }
}

fn build_app_with_init(shared: Arc<ShellShared>, init: fn() -> AppState) -> rune::App<AppState> {
    let _ = SHARED.set(shared.clone());
    // The image cache decodes covers off the UI thread and invalidates the
    // frame through the setup waker when pixels land — built once here so
    // every surface (`CoverLibrary`) shares it.
    let setup: fn(&mut AppState, rune::Waker) = |s, waker| {
        let _ = SCAN_WAKER.set(waker.clone());
        s.images = Some(rune::ImageCache::new(waker));
    };
    let bisect = std::env::var("FOLIA_BISECT").unwrap_or_default();
    let spec = rune::AppSpec {
        setup: Some(setup),
        poll: if bisect.contains("nopoll") { None } else { Some(transport_tick) },
        ..rune::AppSpec::new("Folia Rune", (1280.0, 800.0), init, view::view)
    };
    // Producer chain in painter order: the cinema hall below, the lyric
    // visualizer above — the cinema screen is a see-through hole the lyric
    // surface shows through. The cinema paints nothing while its scene is not
    // selected (`cinema_input` returns None).
    // Painter order: cinema bottom, visualizer middle, lyrics top — the lyric
    // surface floats over the visualizer exactly as upstream's lyric page sits
    // above the style background. Cinema-active frames unmount both upper slots
    // in the view, so the hall draws alone (the screen-quad composite is the
    // documented pending slice).
    // Latent and the textured (monet/common) backgrounds share the bottom
    // slot mark — the modes are mutually exclusive, so at most one of the two
    // producers ever paints a frame.
    // Painter order with the cinema active: the warped surface content
    // (backgrounds → visualizer style → karaoke) paints first, the hall last —
    // upstream places the whole borrowed surface *behind* the scene canvas
    // (SceneHost.tsx: the surface has both lyrics+background, so it renders in
    // the behind-canvas branch) and the see-through screen hole reveals it.
    // Inactive, the hall paints nothing and the order is irrelevant.
    let surface = std::sync::Arc::new(folia_shell_rune::warp::SurfaceShared::default());
    // AnimGate wrapping is bisect instrumentation (`FOLIA_PRODUCER_OFF`):
    // inert in production, lets one build binary-search which producer holds
    // the pipeline hot.
    fn gate<P>(inner: P, name: &'static str) -> folia_shell_rune::compositor::AnimGate<P> {
        folia_shell_rune::compositor::AnimGate { inner, name }
    }
    let producers = (
        (
            ((gate(LatentProducer::shell(surface.clone()), "latent"), (gate(ImageProducer::shell(surface.clone()), "image"), gate(SoraProducer::shell(surface.clone()), "sora"))), gate(VisualizerProducer::shell(surface.clone()), "viz")),
            (gate(folia_text_rune::producer::KaraokeProducer::with_surface(folia_text_rune::producer::MARK_KARAOKE, surface.clone()), "karaoke"), gate(CinemaProducer::shell(surface.clone()), "cinema")),
        ),
        // The toast border paints after everything else — it sits on the
        // now-playing card, above the visualizer but inside the card's own
        // box (the card content covers the stroke's inner half).
        (
            gate(folia_visualizer_rune::toast_border_producer::ToastBorderProducer::shell(), "toast"),
            gate(folia_visualizer_rune::lattice_lyric_producer::LatticeLyricProducer::shell(), "lattice"),
        ),
    );
    let mut app = rune::App::new(spec)
        .compositor(ShellCompositor::new(shared.clone(), producers))
        .on_close_request(|state, tx| {
            if state.settings.desktop.close_to_tray {
                crate::close_or_hide_to_tray(state, tx);
                rune::CloseResponse::Defer
            } else {
                rune::CloseResponse::Close
            }
        })
        .on_placement(|state, placement, tx| {
            // A wallpaper window's geometry is dictated by the display and must never
            // clobber the normal frame restored when leaving wallpaper mode.
            if state.settings.desktop.wallpaper_mode || state.wallpaper_applied_bounds.is_some() {
                return false;
            }
            state.pending_window_placement = Some((placement, std::time::Instant::now()));
            // The debounce flush lives in the transport tick, which the strict-zero
            // idle window never runs on its own — arm the one wake the flush needs.
            // A drag re-arms per coalesced event, so this still costs nothing but
            // the one write after the window sits still.
            tx.wake_after(std::time::Duration::from_millis(1600));
            false
        })
        // Upstream's save-at-once on close: a drag that ends inside the
        // debounce window still lands its final frame before the process ends.
        .on_close(|state, _tx| {
            if let Some((placement, _)) = state.pending_window_placement.take() {
                state.settings.desktop.window_placement = Some(saved_placement_of(placement));
                state.settings.save_desktop();
            }
        })
        .on_open_url(crate::deep_links::on_open_url)
        .on_key_capture(|state, ev, tx| crate::palette_keys::handle_key(state, ev, tx))
        // Hardware media transport keys — upstream's mediaSession/Electron
        // playback bridge. Rune only delivers them with the opt-in.
        .media_keys();
    // The desktop lyric window is always registered at startup — hidden costs
    // no frames under strict-zero idle, and registration is the one safe
    // creation point: dynamic mid-poll `Tx::open_shared_window` overflows the
    // stack in rune afd6ec0 (see lyric_window.rs). The settings toggles drive
    // visibility/click-through through the tick sync. Initial state needs the
    // settings before `init` runs, so the desktop document is read here
    // directly — the same file init_production loads moments later.
    {
        let initial = folia_store::AppDirs::new(if cfg!(debug_assertions) { "Folia-rust-dev" } else { "Folia-rust" })
            .ok()
            .and_then(|dirs| folia_store::DesktopSettings::load(&folia_store::Store::at(&dirs.config)).ok())
            .unwrap_or_default();
        let handle = app.shared_window(crate::lyric_window::lyric_window_spec(
            initial.desktop_lyrics,
            initial.desktop_lyrics_click_through,
            initial.desktop_lyrics_position,
        ));
        crate::lyric_window::store_handle(handle);
    }
    // The remote-control window registers beside the lyric window for the same
    // startup-only creation discipline. Unlike the lyric window it never opens
    // on its own — upstream's remote opens from the tray checkbox per session,
    // here driven by the settings-page toggle until the tray lands.
    {
        let remote = folia_store::AppDirs::new(if cfg!(debug_assertions) { "Folia-rust-dev" } else { "Folia-rust" })
            .ok()
            .and_then(|dirs| folia_store::RemoteSettings::load(&folia_store::Store::at(&dirs.config)).ok())
            .unwrap_or_default();
        let handle = app.shared_window(crate::remote_window::remote_window_spec(remote.position, remote.hide_taskbar_icon));
        crate::remote_window::store_handle(handle);
    }
    window::configure(app, shared, &ShellWindowConfig::default())
}

/// The production entry. Opens a window — automation must use the headless
/// stepper in `tests/` instead.
/// Upstream `crashReporter.start({ uploadToServer: false })`: local crash
/// dumps only, nothing leaves the machine. Rust has no crashpad, so the port
/// writes panic context (message, location, thread, backtrace when the
/// runtime offers one) to `<data>/crashes/panic-<timestamp>.log`, keeps the
/// last 16 dumps, and chains to the default hook so stderr keeps the print.
/// Installed before the instance claim — a panic in any later phase lands
/// here exactly like upstream's crashpad catching early startup crashes.
fn install_crash_dump_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        write_crash_dump(info);
        default_hook(info);
    }));
}

fn write_crash_dump(info: &std::panic::PanicHookInfo<'_>) {
    let Ok(dirs) = folia_store::AppDirs::new(if cfg!(debug_assertions) { "Folia-rust-dev" } else { "Folia-rust" }) else {
        return;
    };
    let dir = dirs.data.join("crashes");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let payload = info
        .payload()
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| info.payload().downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "non-string panic payload".to_string());
    let location = info
        .location()
        .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
        .unwrap_or_else(|| "unknown location".to_string());
    let thread = std::thread::current();
    let thread_name = thread.name().unwrap_or("unnamed");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let body = format!(
        "folia-app-rune panic dump
timestamp_unix: {now}
thread: {thread_name}
location: {location}
payload: {payload}
backtrace:
{}
",
        std::backtrace::Backtrace::capture()
    );
    let file = dir.join(format!("panic-{now}-{}.log", std::process::id()));
    if std::fs::write(&file, body).is_err() {
        return;
    }
    // Retention: upstream crashpad rotates its own database; the port keeps
    // the newest 16 dumps so a crash loop cannot fill the disk.
    let mut dumps: Vec<_> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("panic-")))
        .collect();
    dumps.sort();
    let overflow = dumps.len().saturating_sub(16);
    for stale in dumps.into_iter().take(overflow) {
        let _ = std::fs::remove_file(stale);
    }
}

pub fn run() -> ! {
    startup_trace("run:start");
    #[cfg(feature = "alloc-count")]
    alloc_count::start_reporter();
    install_crash_dump_hook();
    // The interface font setup (family aliases, weight coverage, script-aware CJK fallback)
    // applies to both shared cosmic-text systems; iced's `install` wrapper covers both. Off
    // thread like the iced app: fontdb scanning blocks and must not serialize startup. Without
    // this every window shaped with the default FontSystem — no Folia CSS aliases, no weight
    // coverage (font-medium collapsed to regular), no Han fallback chain beyond the platform's.
    // Joined before the first window below: install replaces the FontSystem wholesale, and
    // glyphs shaped against the pre-install database carry stale face IDs.
    spawn_font_install();
    startup_trace("run:font_thread_spawned");
    // Upstream takes the single-instance lock before anything opens
    // (electron/main.cjs prepareMainProcessStartup): a second launch hands
    // its arguments to the running process — which brings its window to the
    // foreground, upstream's `second-instance` → focusMainWindow — and exits
    // without opening a window. Rune's single_instance is the same contract
    // verbatim (named pipe on Windows, AllowSetForegroundWindow handoff), so
    // a duplicate launch returns false here and the process exits before it
    // can touch the shared settings/library state. Debug verification may
    // suffix the id per instance (honoured by release too for harnesses that
    // must not collide with another running Folia); unset keeps upstream's id.
    let instance_id = std::env::var("FOLIA_INSTANCE_ID").ok().and_then(|value| {
        let clean: String = value.chars().filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_').take(32).collect();
        (!clean.is_empty()).then(|| format!("top.izuna.foliamajor.{clean}"))
    });
    // Name the deep-link scheme before the instance claim so a launch
    // carrying `folia://…` classifies the argument as a link (and forwards it
    // down the pipe) instead of a bare reactivation.
    rune::url_schemes(["folia"]);
    if !rune::single_instance(instance_id.as_deref().unwrap_or("top.izuna.foliamajor")) {
        std::process::exit(0);
    }
    startup_trace("run:instance_claimed");
    let shared = ShellShared::new();
    let app = build_app(shared.clone());
    startup_trace("run:build_app_done");
    crate::debug_probe::store_handle(app.handle());
    crate::wallpaper_host::store_handle(app.handle());
    // Claim folia:// for the running user (HKCU\Software\Classes\folia,
    // off-thread). The future only awaits the reply — the claim itself is
    // queued eagerly — so dropping it does not drop the registration.
    drop(app.handle().register_url_scheme("folia"));
    crate::remote_window::spawn_pump(app.handle());
    crate::global_shortcuts::store_handle(app.handle());
    startup_trace("run:services_pre_spawn");
    window::spawn_services(
        shared,
        app.handle(),
        debug::DebugConfig {
            port: debug::env_port(),
            app_name: "Folia Rune".into(),
            commit: env!("CARGO_PKG_VERSION").into(),
            delegate: Some(crate::debug_probe::delegate()),
        },
        Some(tray::TrayConfig {
            id: "folia".into(),
            tooltip: "Folia Rune".into(),
            icon: tray::solid_icon(32, [0x7c, 0x5c, 0xff, 0xff]),
            game_mode_item: true,
            show_hide_item: true,
            quit_item: true,
            extra_items: std::sync::Arc::new(crate::tray_modes::menu_items),
            on_menu: Some(std::sync::Arc::new(crate::tray_modes::on_menu)),
        }),
    );
    startup_trace("run:services_spawned");
    app.run();
    std::process::exit(0)
}

static STARTUP_EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
static STARTUP_TRACE_ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
static FIRST_VIEW_LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Anchor for `FOLIA_STARTUP_TRACE` elapsed timestamps. Call at the top of `main`.
pub fn mark_process_start() {
    let _ = STARTUP_EPOCH.set(std::time::Instant::now());
}

/// Log one startup milestone with ms since [`mark_process_start`] when `FOLIA_STARTUP_TRACE` is set.
pub fn startup_trace(stage: &str) {
    if !*STARTUP_TRACE_ON.get_or_init(|| std::env::var_os("FOLIA_STARTUP_TRACE").is_some()) {
        return;
    }
    let elapsed_ms = STARTUP_EPOCH.get().map_or(0, |start| start.elapsed().as_millis() as u64);
    tracing::info!(target: "folia_startup", elapsed_ms, stage, "startup");
}

/// Called from the first view build; records when the first frame's view work starts.
pub fn startup_trace_first_view() {
    if FIRST_VIEW_LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    startup_trace("view:first_call");
}

/// The font database scan runs while the shell services and production state
/// initialise; `init_production` joins it before the first view is built, so
/// it overlaps service startup and settings/engine/database setup instead of
/// serialising ahead of both.
static FONT_INSTALL: std::sync::Mutex<Option<std::thread::JoinHandle<()>>> = std::sync::Mutex::new(None);

fn spawn_font_install() {
    match std::thread::Builder::new()
        .name("folia-font-install".to_owned())
        .spawn(folia_render::typeface::install_core_only)
    {
        Ok(thread) => {
            if let Ok(mut slot) = FONT_INSTALL.lock() {
                *slot = Some(thread);
            }
        }
        Err(error) => tracing::warn!(?error, "font install thread could not start"),
    }
}

fn join_font_install() {
    let thread = FONT_INSTALL.lock().ok().and_then(|mut slot| slot.take());
    if let Some(thread) = thread {
        if let Err(error) = thread.join() {
            tracing::warn!(?error, "font install thread panicked, the interface keeps the default fonts");
        }
    }
    startup_trace("init:font_joined");
}
