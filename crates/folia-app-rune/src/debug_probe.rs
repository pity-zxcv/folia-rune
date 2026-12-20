//! The production debug delegate: a per-frame snapshot of the playback and
//! navigation state, exposed through the shell's `/api/debug/ui-state` when
//! `FOLIA_DEBUG_API` is on. Windowed smoke tests (and the usability pass in
//! docs/migration/USABILITY.md) need ground truth the pixels cannot give —
//! whether the transport actually paused, where the position clock sits,
//! what the volume is — so the view copies a handful of scalar fields into
//! a shared slot every frame and the endpoint serializes the last copy.

use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Map, Value, json};

use folia_shell_rune::debug::DebugDelegate;

use crate::state::AppState;

#[derive(Default)]
struct Snapshot {
    player_state: String,
    position: f64,
    duration: f64,
    volume: f64,
    muted: bool,
    track_title: String,
    track_artist: String,
    nav: String,
    settings_open: Option<String>,
    library_rows: usize,
    collection_rows: usize,
    online_collections: usize,
    online_resources: usize,
    online_liked_rows: usize,
    radio_feeds: usize,
    radio_fm_tracks: usize,
    radio_daily_songs: usize,
    radio_recommended: usize,
    favorite_albums: usize,
    queue_len: usize,
    queue_index: i64,
    player_panel_open: bool,
    player_panel_tab: String,
    bravais_focused: String,
    bravais_expanded: String,
    bravais_hovered: String,
    bravais_in_collection: bool,
    last_deep_link: String,
    pending_jam_invite: String,
    batch_active: bool,
    dir_selected: usize,
    dir_create_open: bool,
    dir_remove_open: bool,
    dir_rows: usize,
    dir_can_use_tracks: bool,
    dir_root_ops: bool,
    batch_selected: usize,
    bravais_seam_station: String,
    bravais_filter_editing: bool,
    bravais_filter_text: String,
    bravais_seam_open: bool,
    output_device: String,
    output_devices: String,
    engine_diag: Option<(u64, u64, bool)>,
    palette_open: bool,
    palette_query: String,
    signin_open: bool,
    signin_status: String,
    keys_injected: u64,
    search_open: bool,
    search_provider: String,
    search_submitted: String,
    search_kind: String,
    search_results: usize,
    search_collections: usize,
    search_first: String,
    search_searching: bool,
    search_error: String,
    scratchpad_open: bool,
    scratchpad_tab: String,
    scratchpad_expanded: bool,
    collection_depth: usize,
    collection_key: String,
    home_section: String,
    home_section_cards: usize,
    collection_info_open: bool,
    lyric_match: Option<String>,
    lyric_lines: usize,
    lyric_active: i64,
    lyric_first: String,
    update_status: String,
    update_version: String,
}

/// The one shared slot. Written inside `view` (the UI thread, every frame),
/// read on the debug server's worker threads.
static SLOT: OnceLock<Arc<Mutex<Snapshot>>> = OnceLock::new();

/// Last `mod_rpc` probe result (JSON string either way) — written when a
/// mod_rpc scene patch completes, read back through ui-state.
static MOD_RPC_RESULT: OnceLock<Arc<Mutex<Option<String>>>> = OnceLock::new();
static E2E_SNAPSHOT: OnceLock<Arc<Mutex<Value>>> = OnceLock::new();
static LAST_ACTION: OnceLock<Arc<Mutex<Value>>> = OnceLock::new();

fn e2e_snapshot_slot() -> Arc<Mutex<Value>> {
    E2E_SNAPSHOT.get_or_init(|| Arc::new(Mutex::new(Value::Null))).clone()
}

fn last_action_slot() -> Arc<Mutex<Value>> {
    LAST_ACTION.get_or_init(|| Arc::new(Mutex::new(Value::Null))).clone()
}

fn set_last_action(value: Value) {
    *last_action_slot().lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = value;
}

fn settings_json(settings: &crate::settings::AppSettings) -> Value {
    macro_rules! domain {
        ($name:literal, $field:ident) => {
            ($name, serde_json::to_value(&settings.$field).unwrap_or(Value::Null))
        };
    }
    Value::Object([
        domain!("general", general),
        domain!("appearance", appearance),
        domain!("graphics", graphics),
        domain!("playback", playback),
        domain!("desktop", desktop),
        domain!("player", player),
        domain!("home", home),
        domain!("remote", remote),
        domain!("interaction", interaction),
        domain!("stage", stage),
        domain!("lyrics", lyrics),
        domain!("localLibrary", local_library),
        domain!("theme", theme),
        domain!("ponder", ponder),
        domain!("navidrome", navidrome),
        domain!("search", search),
        domain!("obs", obs),
        domain!("content", content),
        domain!("sources", sources),
        domain!("audio", audio),
        domain!("hifi", hifi),
        domain!("network", network),
        domain!("ai", ai),
        domain!("developer", developer),
        domain!("storage", storage),
        domain!("scene", scene),
        domain!("presence", presence),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value))
    .collect())
}

fn refresh_e2e_snapshot(state: &AppState) {
    let queue_tracks: Vec<Value> = state
        .queue_tracks
        .iter()
        .map(|track| json!({"id": track.id, "title": track.title}))
        .collect();
    let playlists: Vec<Value> = state
        .local_playlists()
        .into_iter()
        .map(|playlist| {
            json!({
                "id": playlist.id,
                "name": playlist.name,
                "favorite": playlist.favorite,
                "song_ids": playlist.song_ids,
                "entries": playlist.entries.iter().map(|entry| entry.track_id).collect::<Vec<_>>(),
            })
        })
        .collect();
    let snapshot = json!({
        "queue": state.queue.clone(),
        "queue_len": state.queue.len(),
        "queue_tracks": queue_tracks,
        "queue_index": state.queue_index,
        "library_rows": state.library_rows.len(),
        "collection_rows": state.collection.tracks.len(),
        "settings": settings_json(&state.settings),
        "playlists": playlists,
        "playlist_selected": state.playlist_host.as_ref().and_then(|host| host.selected),
        "playlist_host_open": state.playlist_host.is_some(),
        "phone": {
            "enabled": state.settings.remote.phone_enabled,
            "listen_enabled": state.settings.remote.listen_enabled,
            "running": state.remote_phone.running,
            "port": state.remote_phone.port,
            "bind_addr": state.remote_phone.bind_addr,
            "link": state.remote_phone.link,
            "token": state.remote_phone.pairing_token,
            "error": state.remote_phone.error,
        },
        "onboarding": {
            "prompt": state.onboarding_prompt.map(crate::onboarding_ui::OnboardingPrompt::id),
            "seen": state.settings.general.onboarding_seen,
        },
        "recognition": {
            "open": state.recognition.open,
            "phase": state.recognition.phase.id(),
            "source": match state.recognition.source {
                folia_recognition::Source::System => "system",
                folia_recognition::Source::Microphone => "microphone",
            },
            "ms": state.recognition.ms,
            "level": state.recognition.level,
            "song": state.recognition.song.as_ref().map(|song| json!({"title": song.title.clone(), "artist": song.artist.clone()})),
            "error": state.recognition.error,
            "history_count": state.recognition.history.entries.len(),
            "opened_by_hotkeys": state.recognition.opened_by_hotkeys,
            "polling": state.recognition.polling(),
        },
        "global_shortcuts": crate::global_shortcuts::snapshot(),
        "network_proxy": {
            "mode": format!("{:?}", state.settings.network.proxy_mode).to_lowercase(),
            "custom_proxy_url": state.settings.network.custom_proxy_url,
            "active": folia_store::active_network(),
            "system": folia_store::system_proxy_settings(),
        },
        "presence_host": crate::presence_host::snapshot(),
        "update": {
            "status": match &state.update.status {
                crate::update_host::UpdateStatus::Unchecked => "unchecked",
                crate::update_host::UpdateStatus::Checking => "checking",
                crate::update_host::UpdateStatus::UpToDate => "up_to_date",
                crate::update_host::UpdateStatus::Available { .. } => "available",
                crate::update_host::UpdateStatus::Failed(_) => "failed",
            },
            "version": match &state.update.status {
                crate::update_host::UpdateStatus::Available { version, .. } => Some(version.clone()),
                _ => None,
            },
            "page_url": match &state.update.status {
                crate::update_host::UpdateStatus::Available { page_url, .. } => Some(page_url.clone()),
                _ => None,
            },
            "error": match &state.update.status {
                crate::update_host::UpdateStatus::Failed(error) => Some(error.clone()),
                _ => None,
            },
            "notice_visible": crate::update_ui::available_notice(state).is_some(),
            "link_allowed": crate::update_ui::available_notice(state).is_some_and(|(_, url)| crate::external_url::is_allowed_external_url(&url)),
            "repository": folia_update::REPOSITORY,
        },
        "ponder_tour_open": state.ponder_tour.open,
        "ponder_hint_open": state.ponder_hint_open,
        "help_modal_open": state.help_modal.open,
        "palette_query": state.palette.query_text(),
        "palette_open": state.palette.open,
        "shuffle_round": serde_json::to_value(&state.shuffle_round).unwrap_or(Value::Null),
        "settings_open": state.settings_open.map(|section| section.id()),
        "search": {
            "open": state.search_workspace.open,
            "provider": state.search_workspace.provider,
            "submitted": state.search_workspace.submitted,
            "results": state.search_workspace.results.len(),
            "collections": state.search_workspace.collections.len(),
            "error": state.search_workspace.error,
        },
        "last_action": last_action_slot().lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone(),
    });
    *e2e_snapshot_slot().lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = snapshot;
}

fn rpc_result_slot() -> Arc<Mutex<Option<String>>> {
    MOD_RPC_RESULT.get_or_init(|| Arc::new(Mutex::new(None))).clone()
}

fn slot() -> Arc<Mutex<Snapshot>> {
    SLOT.get_or_init(|| Arc::new(Mutex::new(Snapshot::default()))).clone()
}

/// Copy the probe fields out of the app state. Called from `view` — scalar
/// copies only, so the per-frame cost is noise.
pub fn update(s: &AppState) {
    let status = s.playback.status();
    let arc = slot();
    let mut snap = arc.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    snap.player_state = format!("{:?}", status.state);
    snap.position = status.position;
    snap.duration = status.duration;
    snap.volume = s.settings.playback.volume as f64;
    snap.muted = s.settings.playback.muted;
    snap.track_title = s.playback.current().map(|t| t.title.clone()).unwrap_or_default();
    snap.track_artist = s.playback.current().and_then(|t| t.artist.clone()).unwrap_or_default();
    match &s.update.status {
        crate::update_host::UpdateStatus::Unchecked => {
            snap.update_status = "unchecked".into();
            snap.update_version.clear();
        }
        crate::update_host::UpdateStatus::Checking => {
            snap.update_status = "checking".into();
            snap.update_version.clear();
        }
        crate::update_host::UpdateStatus::UpToDate => {
            snap.update_status = "up_to_date".into();
            snap.update_version.clear();
        }
        crate::update_host::UpdateStatus::Available { version, .. } => {
            snap.update_status = "available".into();
            snap.update_version = version.clone();
        }
        crate::update_host::UpdateStatus::Failed(error) => {
            snap.update_status = format!("failed:{error}");
            snap.update_version.clear();
        }
    }
    snap.nav = format!("{:?}", s.nav);
    snap.settings_open = s.settings_open.map(|section| format!("{section:?}"));
    snap.library_rows = s.library_rows.len();
    snap.collection_rows = s.collection.tracks.len();
    snap.online_collections = s.online_library.supplies.values().map(|supply| supply.collections.len()).sum();
    snap.online_resources = s.online_library.resources.len();
    snap.online_liked_rows =
        s.online_library.resources.values().flat_map(|resource| resource.rows.iter()).filter(|row| row.liked).count();
    snap.radio_feeds = s.online_library.radio_feeds.values().filter(|feed| feed.data.is_some()).count();
    snap.radio_fm_tracks = s
        .online_library
        .radio_feeds
        .values()
        .filter_map(|feed| feed.data.as_ref())
        .map(|data| data.personal_fm.len())
        .sum();
    snap.radio_daily_songs = s
        .online_library
        .radio_feeds
        .values()
        .filter_map(|feed| feed.data.as_ref())
        .map(|data| data.daily_songs.len())
        .sum();
    snap.radio_recommended = s
        .online_library
        .radio_feeds
        .values()
        .filter_map(|feed| feed.data.as_ref())
        .map(|data| data.recommended.len())
        .sum();
    snap.favorite_albums =
        s.online_library.favorite_albums.values().filter_map(|feed| feed.data.as_ref()).map(|data| data.len()).sum();
    snap.queue_len = s.queue.len();
    snap.queue_index = s.queue_index.map(|index| index as i64).unwrap_or(-1);
    snap.player_panel_open = s.player_panel_open;
    snap.player_panel_tab = s.player_panel_tab.clone();
    snap.bravais_focused = folia_ui_rune::bravais_view::BravaisScreen::bravais_focused_slot(s).unwrap_or_default();
    snap.bravais_hovered = folia_ui_rune::bravais_view::BravaisScreen::bravais_hovered_slot(s).unwrap_or_default();
    snap.bravais_expanded = folia_ui_rune::bravais_view::BravaisScreen::bravais_expanded_slot(s).unwrap_or_default();
    snap.bravais_in_collection = folia_ui_rune::bravais_view::BravaisScreen::bravais_in_collection(s);
    snap.last_deep_link = s.last_deep_link.clone().unwrap_or_default();
    snap.batch_active = s.bravais.batch_active;
    snap.dir_selected = s.directory_panel.selected_ids.len();
    snap.dir_create_open = s.directory_create_edit.is_some();
    snap.dir_remove_open = s.directory_remove_confirm_open;
    snap.dir_rows = s.directory_panel_rows().map(|(r, _)| r.len()).unwrap_or(0);
    snap.dir_can_use_tracks = s.directory_batch_capabilities().can_use_tracks;
    snap.dir_root_ops = s.directory_batch_capabilities().actions.len() > 4;
    snap.batch_selected = s.bravais.batch_selected.len();
    snap.pending_jam_invite = match &s.pending_deep_link {
        Some(folia_core::DeepLink::Jam { code, relay }) => {
            format!("{code} relay={}", relay.clone().unwrap_or_default())
        }
        _ => String::new(),
    };
    snap.bravais_seam_station = match s.bravais.seam_station {
        folia_ui_rune::bravais_seam_focus::SeamStation::Wall => "wall".to_string(),
        folia_ui_rune::bravais_seam_focus::SeamStation::EdgeTab => "edge-tab".to_string(),
        folia_ui_rune::bravais_seam_focus::SeamStation::Seam(index) => format!("seam:{}", index),
    };
    snap.bravais_filter_editing = folia_ui_rune::bravais_view::BravaisScreen::bravais_filter_editing(s);
    snap.bravais_filter_text = folia_ui_rune::bravais_view::BravaisScreen::bravais_filter_edit(s).text.clone();
    snap.bravais_seam_open = !matches!(s.bravais.seam.level, folia_ui_rune::bravais::SeamLevel::Hidden);
    snap.output_device = s.settings.audio.output_device.clone();
    snap.output_devices = s
        .output_devices_cache
        .iter()
        .map(|device| if device.is_default { format!("{}|default", device.name) } else { device.name.clone() })
        .collect::<Vec<_>>()
        .join(
            "
",
        );
    snap.engine_diag = s.engine.as_ref().map(|engine| engine.diag_counters());
    snap.palette_open = s.palette.open;
    snap.palette_query = s.palette.query_text();
    snap.signin_open = s.sign_in.open;
    snap.signin_status = format!("{:?}", s.sign_in.status);
    snap.search_open = s.search_workspace.open;
    snap.search_provider = s.search_workspace.provider.clone();
    snap.search_submitted = s.search_workspace.submitted.clone();
    snap.search_kind = format!("{:?}", s.search_workspace.kind);
    snap.search_results = s.search_workspace.results.len();
    snap.search_collections = s.search_workspace.collections.len();
    snap.search_first = s
        .search_workspace
        .results
        .first()
        .map(|track| track.title.clone())
        .or_else(|| s.search_workspace.collections.first().map(|collection| collection.name.clone()))
        .unwrap_or_default();
    snap.search_searching = s.search_workspace.searching || s.search_workspace.loading_more;
    snap.search_error = s.search_workspace.error.clone().unwrap_or_default();
    snap.scratchpad_open = s.scratchpad_open;
    snap.scratchpad_tab = format!("{:?}", s.scratchpad_tab);
    snap.scratchpad_expanded = s.scratchpad_expanded;
    snap.collection_depth = s.library_nav.depth();
    snap.collection_key = crate::library_nav::current_group_id(&s.library_nav).unwrap_or_default().to_string();
    snap.collection_info_open = s.collection.info_open;
    snap.home_section =
        s.home_sections.get(s.home_active_section).map(|section| section.key.clone()).unwrap_or_default();
    snap.home_section_cards =
        s.home_sections.get(s.home_active_section).map(|section| section.cards.len()).unwrap_or(0);
    snap.keys_injected = KEYS_INJECTED.load(std::sync::atomic::Ordering::Relaxed);
    if let Some(lyrics) = s.playback.lyrics_snapshot() {
        snap.lyric_lines = lyrics.lines.len();
        snap.lyric_active = lyrics.line_at(status.position).map(|index| index as i64).unwrap_or(-1);
        snap.lyric_first = lyrics.lines.first().map(|line| line.text.clone()).unwrap_or_default();
    } else {
        snap.lyric_lines = 0;
        snap.lyric_active = -1;
        snap.lyric_first = String::new();
    }
    snap.lyric_match = s.lyric_match.as_ref().map(|m| {
        serde_json::json!({
            "track_id": m.track_id,
            "searching": m.searching,
            "rows": m.rows.len(),
            "selected": m.selected_key,
            "saving": m.saving,
            "failed": m.failure.is_some() || m.search_failed,
            "preview_lines": m.preview_lines.as_ref().map(|lines| lines.len()),
        })
        .to_string()
    });
}

static KEYS_INJECTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The running app's handle, stored at startup so the delegate can drive
/// the UI thread through `AppHandle::update` — rune's designed cross-thread
/// mutation path (the update runs inside the event loop with the real
/// `&mut AppState` and `Tx`).
static HANDLE: OnceLock<rune::AppHandle<AppState>> = OnceLock::new();

pub fn store_handle(handle: rune::AppHandle<AppState>) {
    let _ = HANDLE.set(handle);
}

/// The stored app handle, for subsystems driving the UI thread from a
/// foreign thread (the SMTC button callback) — the same cross-thread
/// mutation path the debug endpoints use.
pub fn handle() -> Option<rune::AppHandle<AppState>> {
    HANDLE.get().cloned()
}

/// DOM-style key name → the rune key a real press produces. Letters and
/// printable characters arrive as `Text`, with one exception handled by the
/// caller: a character typed with the primary modifier arrives as
/// `Key::Command` (off macOS that is Ctrl).
fn rune_key(key: &str, ctrl: bool) -> Option<rune::Key> {
    Some(match key {
        "Escape" => rune::Key::Escape,
        "Enter" | "Return" => rune::Key::Enter,
        "Backspace" => rune::Key::Backspace,
        "Tab" => rune::Key::Tab,
        "Left" => rune::Key::Left,
        "Right" => rune::Key::Right,
        "Up" => rune::Key::Up,
        "Down" => rune::Key::Down,
        "Home" => rune::Key::Home,
        "End" => rune::Key::End,
        "PageUp" => rune::Key::PageUp,
        "PageDown" => rune::Key::PageDown,
        "Insert" => rune::Key::Insert,
        "Delete" => rune::Key::Delete,
        "F6" => rune::Key::Function(6),
        other if other.chars().count() == 1 => {
            let c = other.chars().next()?;
            if ctrl { rune::Key::Command(c) } else { rune::Key::Text(c.to_string()) }
        }
        _ => return None,
    })
}

pub struct ProbeDelegate;

impl DebugDelegate for ProbeDelegate {
    /// Key chords the Win32 message path cannot carry: the event is built
    /// exactly as a real press builds it (on Windows the primary modifier
    /// sets both `cmd` and `ctrl`) and dispatched through the app's own key
    /// routing on the UI thread. Modifier state and event ordering are
    /// therefore exact — deterministic where keystroke synthesis is not.
    fn debug_key(&self, key: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        let Some(handle) = HANDLE.get() else { return false };
        let Some(key) = rune_key(key, ctrl) else { return false };
        handle.update(move |state, tx| {
            KEYS_INJECTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let ev = rune::KeyEvent { key, mods: rune::Mods { shift, cmd: ctrl, alt, ctrl, logo: false } };
            crate::palette_keys::handle_key(state, &ev, tx);
        });
        true
    }

    /// Debug playback control: `{"seek": seconds}` jumps the transport,
    /// `{"play": true|false}` resumes/pauses. Automation cannot reach the
    /// end-of-track transition window any other way — click-to-seek is a
    /// ui-rune gap — so the probe drives the same state entry points the
    /// transport keys use.
    fn scene_update(&self, patch: &Map<String, Value>) {
        let seek = patch.get("seek").and_then(|v| v.as_f64());
        let play = patch.get("play").and_then(|v| v.as_bool());
        // `{"play_online": {"source": provider, "id": songId, "title": …}}`
        // drives an online track through the exact mod-host PlaySong path —
        // upstream's playSong entry — so automation can exercise the online
        // playback chain (provider resolution, media serving, queue insert)
        // without a search UI surface.
        let online = patch.get("play_online").and_then(|v| {
            let source = v.get("source").and_then(Value::as_str)?;
            let id = v.get("id").and_then(Value::as_str)?;
            let title = v.get("title").and_then(Value::as_str).unwrap_or("debug-online").to_owned();
            let online = folia_core::OnlineId { provider: source.to_owned(), id: id.to_owned() };
            Some(folia_core::Track {
                id: online.track_id(),
                title,
                duration: v.get("duration").and_then(Value::as_f64).unwrap_or(0.0),
                online: Some(online),
                ..folia_core::Track::default()
            })
        });
        // `{"nav": "player"|"collection"|"lattice"}` drives the same nav
        // entry points the palette commands use — automation cannot otherwise
        // reach surfaces whose only path is a ranked palette row.
        let nav = patch.get("nav").and_then(Value::as_str).map(str::to_owned);
        // `{"settings": "appearance"|...}` opens the exact settings section through
        // AppState::open_settings, avoiding coordinate/search automation for modal state.
        let settings = patch.get("settings").and_then(Value::as_str).map(str::to_owned);
        let settings_close = patch.get("settings_close").and_then(Value::as_bool).unwrap_or(false);
        // Scratchpad drawer state controls, likewise the same mutations used by its UI.
        let scratchpad_open = patch.get("scratchpad_open").and_then(Value::as_bool);
        let scratchpad_tab = patch.get("scratchpad_tab").and_then(Value::as_str).map(str::to_owned);
        let scratchpad_expanded = patch.get("scratchpad_expanded").and_then(Value::as_bool);
        // Deterministic collection-home automation: choose a section by key/index,
        // open one of its cards, or pop back to the sectioned root. These call the
        // same CollectionScreen methods as the real card/chip press handlers.
        let collection_home = patch.get("collection_home").and_then(Value::as_bool).unwrap_or(false);
        let home_section = patch.get("home_section").and_then(|value| {
            value.as_str().map(str::to_owned).or_else(|| value.as_u64().map(|index| index.to_string()))
        });
        let home_open_card = patch.get("home_open_card").and_then(Value::as_u64).map(|value| value as usize);
        let collection_info_open = patch.get("collection_info_open").and_then(Value::as_bool);
        // `search_query` writes the overlay input through the same TextEdit insertion
        // path as focused typing, then the ordinary submit action can run.
        let search_query = patch.get("search_query").and_then(Value::as_str).map(str::to_owned);
        // Player-panel shell state, the same fields the round handle and dock chips mutate.
        let player_panel_open = patch.get("player_panel_open").and_then(Value::as_bool);
        let player_panel_tab = patch.get("player_panel_tab").and_then(Value::as_str).map(str::to_owned);
        // `{"batch_active": bool}` flips the B9 batch mode presence flag —
        // stream B's panel activation point, exposed here for verification.
        let batch_active = patch.get("batch_active").and_then(Value::as_bool);
        // `{"seam_search": true|false}` opens/closes the bravais seam global-search
        // input (BravaisSeamSearch) — the slice-5 composition verify path.
        let seam_search = patch.get("seam_search").and_then(Value::as_bool);
        // `{"play_local": index}` plays the collection row the wall's activate
        // path would play — the local-playback entry automation cannot reach
        // without fragile tile clicking.
        let play_local = patch.get("play_local").and_then(Value::as_u64).map(|v| v as usize);
        // `{"home_select": index}` / `{"home_open": index}` drive the Bravais
        // home seam section and card activation through their exact input
        // handlers; the tiled wall's hit positions move with the camera, so
        // coordinate clicking cannot name a card reliably.
        let home_select = patch.get("home_select").and_then(Value::as_u64).map(|v| v as usize);
        let home_open = patch.get("home_open").and_then(Value::as_u64).map(|v| v as usize);
        // `{"panel_toggle": true}` opens/closes the Bravais side panel and
        // `{"directory_action": "create-playlist"|"remove"|...}` activates one
        // of its bottom actions through the same seam handler the click uses.
        let panel_toggle = patch.get("panel_toggle").and_then(Value::as_bool);
        let directory_action = patch.get("directory_action").and_then(Value::as_str).map(str::to_owned);
        // `{"search_open": true}` / `{"search_submit": true}` / `{"search_kind": "album"}` /
        // `{"search_play"|"search_enqueue"|"search_collect"|"search_open_collection": index}` —
        // the workspace's automation entry: real keystrokes cannot reach the overlay input
        // through the injected-key path (rune widget focus), so the surface's own methods run.
        let search_open = patch.get("search_open").and_then(Value::as_bool);
        let search_submit = patch.get("search_submit").and_then(Value::as_bool);
        let search_close = patch.get("search_close").and_then(Value::as_bool);
        let search_kind = patch.get("search_kind").and_then(Value::as_str).map(str::to_owned);
        let search_play = patch.get("search_play").and_then(Value::as_u64).map(|v| v as usize);
        let search_enqueue = patch.get("search_enqueue").and_then(Value::as_u64).map(|v| v as usize);
        let search_collect = patch.get("search_collect").and_then(Value::as_u64).map(|v| v as usize);
        let search_open_collection = patch.get("search_open_collection").and_then(Value::as_u64).map(|v| v as usize);
        // `{"signin_open": true}` / `{"signin_pick": "netease"}` / `{"signin_close": true}` —
        // the sign-in window's automation entry: the platform tiles are press
        // regions inside an overlay real keystrokes cannot reach.
        let signin_open = patch.get("signin_open").and_then(Value::as_bool);
        let signin_pick = patch.get("signin_pick").and_then(Value::as_str).map(str::to_owned);
        let signin_close = patch.get("signin_close").and_then(Value::as_bool);
        // `{"import_folder": "C:/path"}` enters the post-picker half of folder
        // import directly: the rfd common dialog is a native modal automation
        // cannot drive, but everything after the user's folder choice — root
        // registration, scan, slot refill — is the verifiable chain.
        let import_folder = patch.get("import_folder").and_then(Value::as_str).map(str::to_owned);
        // Queue operations, the transport rows the user touches most upstream:
        // `{"advance": true|false}` is next/previous through the same loop-mode
        // aware entry the forward/back buttons use; `{"queue_play": i}` clicks a
        // queue row; `{"queue_move": [from,to]}` drags one; `{"queue_remove": i}`
        // deletes one (with the island's playing-row guard); `{"enqueue": i}`
        // appends/inserts a collection row per the queue-add behavior setting.
        let advance = patch.get("advance").and_then(Value::as_bool);
        let queue_play = patch.get("queue_play").and_then(Value::as_u64).map(|v| v as usize);
        let queue_move = patch
            .get("queue_move")
            .and_then(Value::as_array)
            .and_then(|pair| Some((pair.first()?.as_u64()? as usize, pair.get(1)?.as_u64()? as usize)));
        let queue_remove = patch.get("queue_remove").and_then(Value::as_u64).map(|v| v as usize);
        let enqueue = patch.get("enqueue").and_then(Value::as_u64).map(|v| v as usize);
        // `{"output_device": "name"|""}` picks the audio output through the exact
        // chip mutation (empty is the system default); `{"output_devices": true}`
        // only re-enumerates, the refresh the playback settings section does on open.
        let output_device = patch.get("output_device").and_then(Value::as_str).map(str::to_owned);
        let output_devices_refresh = patch.get("output_devices").and_then(Value::as_bool).unwrap_or(false);
        // `{"open_online_collection": true|"online:…"}` opens a held online collection
        // through the exact home-card entry path. `true` picks the supply's first card,
        // letting laptop verification exercise the seam without knowing platform ids.
        let open_online_collection = patch.get("open_online_collection").and_then(|value| {
            if let Some(key) = value.as_str() {
                return Some(key.to_owned());
            }
            value.as_bool().filter(|on| *on).map(|_| String::new())
        });
        // `{"mod_rpc": {"mod": id, "name": rpcName, "args": [...]}}` invokes a
        // main-entry rpc handler directly through the router — the upstream
        // cross-thread shape the single-worker client path cannot take — so
        // automation can exercise main-side chains (ytm BotGuard/poToken) end
        // to end. The result lands in ui-state's `mod_rpc_result`.
        let mod_rpc = patch.get("mod_rpc").and_then(|v| {
            let mod_id = v.get("mod").and_then(Value::as_str)?.to_owned();
            let name = v.get("name").and_then(Value::as_str)?.to_owned();
            let args = v.get("args").and_then(Value::as_array).cloned().unwrap_or_default();
            Some((mod_id, name, args))
        });
        // `{"source_rpc": {"source": hostId, "capability": "auth@1", "member": "getLoginStatus", "args": []}}`
        // invokes one registered source capability directly. This is a verification boundary probe:
        // the production seam still goes through Omni, while this distinguishes mod data/auth state
        // from seam consumption in laptop runs.
        let source_rpc = patch.get("source_rpc").and_then(|v| {
            let source = v.get("source").and_then(Value::as_str)?.to_owned();
            let capability = v.get("capability").and_then(Value::as_str)?.to_owned();
            let member = v.get("member").and_then(Value::as_str)?.to_owned();
            let args = v.get("args").and_then(Value::as_array).cloned().unwrap_or_default();
            Some((source, capability, member, args))
        });
        let palette_command = patch.get("palette_command").and_then(|v| {
            let id = v.get("id").and_then(Value::as_str)?.to_owned();
            let input = v.get("input").and_then(Value::as_str).unwrap_or("").to_owned();
            Some((id, input))
        });
        let playlist_action = patch.get("playlist_action").cloned();
        let phone_remote = patch.get("phone_remote").and_then(Value::as_bool);
        let onboarding_prompt = patch.get("onboarding_prompt").and_then(Value::as_str).map(str::to_owned);
        let electron_import = patch.get("electron_import").and_then(Value::as_str).map(str::to_owned);
        let e2e_snapshot_requested = patch.get("e2e_snapshot").and_then(Value::as_bool).unwrap_or(false);
        let search_source = patch.get("search_source").and_then(Value::as_str).map(str::to_owned);
        let onboarding_choice = patch.get("onboarding_choice").and_then(Value::as_str).map(str::to_owned);
        let global_shortcut = patch.get("global_shortcut").and_then(Value::as_str).map(str::to_owned);
        let recognition_action = patch.get("recognition_action").and_then(Value::as_str).map(str::to_owned);
        let proxy_action = patch.get("proxy_action").cloned();
        let discord_presence = patch.get("discord_presence").cloned();
        let update_check = patch.get("update_check").and_then(Value::as_bool);
        if seek.is_none()
            && play.is_none()
            && online.is_none()
            && nav.is_none()
            && mod_rpc.is_none()
            && source_rpc.is_none()
            && play_local.is_none()
            && open_online_collection.is_none()
            && import_folder.is_none()
            && advance.is_none()
            && queue_play.is_none()
            && queue_move.is_none()
            && queue_remove.is_none()
            && enqueue.is_none()
            && output_device.is_none()
            && home_select.is_none()
            && home_open.is_none()
            && panel_toggle.is_none()
            && directory_action.is_none()
            && settings.is_none()
            && scratchpad_open.is_none()
            && scratchpad_tab.is_none()
            && scratchpad_expanded.is_none()
            && home_section.is_none()
            && home_open_card.is_none()
            && collection_info_open.is_none()
            && search_query.is_none()
            && player_panel_open.is_none()
            && player_panel_tab.is_none()
            && batch_active.is_none()
            && seam_search.is_none()
            && search_open.is_none()
            && search_submit.is_none()
            && search_close.is_none()
            && search_kind.is_none()
            && search_play.is_none()
            && search_enqueue.is_none()
            && search_collect.is_none()
            && search_open_collection.is_none()
            && signin_open.is_none()
            && signin_pick.is_none()
            && signin_close.is_none()
            && palette_command.is_none()
            && playlist_action.is_none()
            && phone_remote.is_none()
            && onboarding_prompt.is_none()
            && electron_import.is_none()
            && search_source.is_none()
            && onboarding_choice.is_none()
            && global_shortcut.is_none()
            && recognition_action.is_none()
            && proxy_action.is_none()
            && discord_presence.is_none()
            && update_check.is_none()
            && !settings_close
            && !output_devices_refresh
            && !collection_home
            && !e2e_snapshot_requested
            && patch.get("panic").and_then(Value::as_bool) != Some(true)
        {
            return;
        }
        let Some(handle) = HANDLE.get() else { return };
        if patch.get("panic").and_then(Value::as_bool) == Some(true) {
            // Verification entry for the crash-dump hook: panic on the UI
            // thread exactly like a real defect would.
            handle.update(move |_state, _tx| panic!("debug-triggered panic for crash-dump verification"));
            return;
        }
        handle.update(move |state, _tx| {
            if let Some(active) = batch_active {
                state.bravais.batch_active = active;
                if !active {
                    state.bravais.batch_selected.clear();
                }
            }
            if let Some(open) = seam_search {
                use folia_ui_rune::bravais_view::BravaisScreen;
                state.bravais_seam_search_set_open(open, _tx);
            }
            if settings_close {
                state.close_settings();
            }
            if let Some(section) = settings.as_deref() {
                use crate::settings_ui::SettingsSection as Sec;
                let parsed = match section {
                    "remote" => Some(Sec::Remote),
                    "appearance" => Some(Sec::Appearance),
                    "player" => Some(Sec::Player),
                    "home" => Some(Sec::Home),
                    "playback" => Some(Sec::Playback),
                    "lyrics" => Some(Sec::Lyrics),
                    "desktop" => Some(Sec::Desktop),
                    "mods" => Some(Sec::Mods),
                    "general" => Some(Sec::General),
                    "shortcuts" => Some(Sec::Shortcuts),
                    "integration" => Some(Sec::Integration),
                    "storage" => Some(Sec::Storage),
                    "graphics" => Some(Sec::Graphics),
                    "developer" => Some(Sec::Developer),
                    "sources" => Some(Sec::Sources),
                    "ai" => Some(Sec::Ai),
                    "about" => Some(Sec::About),
                    _ => None,
                };
                if let Some(parsed) = parsed {
                    state.open_settings(parsed);
                }
            }
            if let Some(open) = scratchpad_open {
                state.scratchpad_set_open(open);
            }
            if let Some(tab) = scratchpad_tab.as_deref() {
                use crate::state::ScratchpadTab;
                let parsed = match tab {
                    "notes" => Some(ScratchpadTab::Notes),
                    "history" => Some(ScratchpadTab::History),
                    "queue" => Some(ScratchpadTab::Queue),
                    "comments" => Some(ScratchpadTab::Comments),
                    _ => None,
                };
                if let Some(parsed) = parsed {
                    state.scratchpad_set_tab(parsed);
                }
            }
            if let Some(expanded) = scratchpad_expanded {
                state.scratchpad_set_expanded(expanded);
            }
            if collection_home {
                state.library_pop_to(0);
                state.open_collection();
            }
            if let Some(section) = home_section.as_deref() {
                let index = section.parse::<usize>().ok().or_else(|| {
                    state
                        .home_sections
                        .iter()
                        .position(|candidate| candidate.key == section || candidate.label.eq_ignore_ascii_case(section))
                });
                if let Some(index) = index {
                    <AppState as folia_ui_rune::collection::CollectionScreen>::home_select_section(state, index, _tx);
                }
            }
            if let Some(index) = home_open_card {
                <AppState as folia_ui_rune::collection::CollectionScreen>::home_open_card(state, index, _tx);
            }
            if let Some(open) = collection_info_open {
                if state.collection.info_open != open {
                    state.collection_toggle_info_open();
                }
            }
            if let Some(query) = search_query.as_deref() {
                state.search_workspace.edit = rune::TextEdit::default();
                state.search_workspace.edit.insert(query);
            }
            if let Some(open) = player_panel_open {
                state.player_panel_open = open;
            }
            if let Some(tab) = player_panel_tab.as_deref() {
                state.player_panel_tab = tab.to_owned();
            }
            match nav.as_deref() {
                Some("lattice") => state.open_lattice(),
                Some("collection") => state.open_collection(),
                Some("player") => state.close_collection(),
                _ => {}
            }
            if search_open == Some(true) {
                state.search_workspace_open();
            }
            if search_close == Some(true) {
                state.search_workspace_close();
            }
            if let Some(kind) = search_kind.as_deref() {
                let parsed = match kind {
                    "album" => Some(crate::online_host::SearchKind::Album),
                    "playlist" => Some(crate::online_host::SearchKind::Playlist),
                    "song" => Some(crate::online_host::SearchKind::Song),
                    _ => None,
                };
                if let Some(parsed) = parsed {
                    state.search_workspace_set_kind(parsed);
                }
            }
            if search_submit == Some(true) {
                state.search_workspace_submit();
            }
            if let Some(source) = search_source {
                state.search_workspace_set_source(&source);
            }
            if let Some(index) = search_play {
                state.search_workspace_play(index);
            }
            if let Some(index) = search_enqueue {
                state.search_workspace_enqueue(index);
            }
            if let Some(index) = search_collect {
                state.search_workspace_collect(index);
            }
            if let Some(index) = search_open_collection {
                state.search_workspace_open_collection(index);
            }
            if signin_open == Some(true) {
                state.sign_in_open();
            }
            if let Some(provider) = signin_pick {
                state.sign_in_pick(&provider);
            }
            if signin_close == Some(true) {
                state.sign_in_close();
            }
            if let Some(track) = online {
                state.mod_play_inserted_now(track);
            }
            if let Some(index) = play_local {
                state.play_collection_track(index);
            }
            if let Some(index) = home_select {
                use folia_ui_rune::bravais_view::BravaisScreen;
                state.bravais_home_select_section(index, _tx);
            }
            if let Some(index) = home_open {
                use folia_ui_rune::bravais_view::BravaisScreen;
                state.bravais_home_open_card(index, _tx);
            }
            if panel_toggle == Some(true) {
                use folia_ui_rune::bravais_view::BravaisScreen;
                state.bravais_toggle_panel(_tx);
            }
            if let Some(action) = directory_action.as_deref() {
                use folia_ui_rune::bravais_view::BravaisScreen;
                if action == "select-all" {
                    state.bravais_directory_select_all(_tx);
                } else {
                    state.bravais_directory_action_run(action, _tx);
                }
            }
            if let Some(folder) = import_folder {
                state.import_library_folder_path(std::path::PathBuf::from(folder));
            }
            if let Some(forward) = advance {
                state.advance_queue(forward);
            }
            if let Some(index) = queue_play {
                state.play_queue_position(index);
            }
            if let Some((from, to)) = queue_move {
                state.queue_move_item(from, to);
            }
            if let Some(index) = queue_remove {
                // The lattice island refuses to delete the playing row; the
                // probe keeps the same guard so verification matches what the
                // user can actually do.
                let current_id = state.queue_index.and_then(|i| state.queue.get(i).copied());
                if Some(state.queue.get(index).copied().unwrap_or(-1)) != current_id {
                    state.queue_batch_remove(&[index]);
                }
            }
            if let Some(index) = enqueue {
                state.enqueue_collection_track(index);
            }
            if output_devices_refresh {
                state.refresh_output_devices();
            }
            if let Some(name) = output_device {
                state.refresh_output_devices();
                state.set_output_device(name);
            }
            if let Some(mut key) = open_online_collection {
                if key.is_empty()
                    && let Some(collection) =
                        state.online_library.supplies.values().flat_map(|supply| supply.collections.iter()).next()
                {
                    key = crate::online_library::collection_key(collection);
                }
                if !key.is_empty() {
                    state.library_open_online_collection(&key);
                }
            }
            if let Some(t) = seek {
                state.seek_to_time(t, false);
            }
            if let Some(p) = play {
                if p {
                    state.resume_playback();
                } else {
                    state.pause_playback();
                }
            }
            if let Some((mod_id, name, args)) = mod_rpc {
                let outcome = state.mods.as_ref().map(|supervisor| supervisor.rpc_router().call(&mod_id, &name, args));
                let text = match outcome {
                    Some(Ok(value)) => serde_json::json!({"ok": true, "result": value}).to_string(),
                    Some(Err(error)) => serde_json::json!({"ok": false, "error": error}).to_string(),
                    None => serde_json::json!({"ok": false, "error": "no-mod-supervisor"}).to_string(),
                };
                *rpc_result_slot().lock().unwrap_or_else(|p| p.into_inner()) = Some(text);
            }
            if let Some((source, capability, member, args)) = source_rpc {
                let outcome = state
                    .mods
                    .as_ref()
                    .map(|supervisor| supervisor.invoke_provider_source(&source, &capability, &member, args));
                let text = match outcome {
                    Some(Ok(value)) => serde_json::json!({"ok": true, "result": value}).to_string(),
                    Some(Err(error)) => serde_json::json!({"ok": false, "error": error}).to_string(),
                    None => serde_json::json!({"ok": false, "error": "no-mod-supervisor"}).to_string(),
                };
                *rpc_result_slot().lock().unwrap_or_else(|p| p.into_inner()) = Some(text);
            }
            if let Some((id, input)) = palette_command {
                let command_id = crate::palette::COMMANDS
                    .iter()
                    .find(|command| command.upstream_id == id)
                    .map(|command| command.id)
                    .or_else(|| {
                        crate::palette::dynamic_commands(state)
                            .into_iter()
                            .find(|command| command.upstream_id == id)
                            .map(|command| command.id)
                    });
                let ok = command_id.is_some_and(|command_id| crate::palette::execute(state, command_id, &input));
                set_last_action(json!({"kind": "palette", "id": id, "ok": ok}));
            }
            if let Some(action) = playlist_action {
                let name = action.get("action").and_then(Value::as_str).unwrap_or("");
                let result: Result<Value, String> = match name {
                    "open" => {
                        state.open_playlist_host();
                        state.playlist_host_refresh();
                        Ok(json!({"opened": true}))
                    }
                    "create" => {
                        let title = action.get("name").and_then(Value::as_str).unwrap_or("E2E Playlist");
                        state.open_playlist_host();
                        state.playlist_host_refresh();
                        state.playlist_host_begin_create();
                        if let Some(host) = state.playlist_host.as_mut() {
                            host.create_edit = rune::TextEdit::new(title);
                        }
                        state.playlist_host_submit_create();
                        Ok(json!({"created": title}))
                    }
                    "select" => {
                        let id = action.get("id").and_then(Value::as_u64).unwrap_or(0) as i64;
                        state.playlist_host_select(id);
                        Ok(json!({"selected": id}))
                    }
                    "add" => {
                        let pid = action.get("id").and_then(Value::as_u64).unwrap_or(0) as i64;
                        let track = action.get("track_id").and_then(Value::as_u64).unwrap_or(0) as i64;
                        Ok(json!({"added": state.local_playlist_add(pid, track)}))
                    }
                    "remove" => {
                        let pid = action.get("id").and_then(Value::as_u64).unwrap_or(0) as i64;
                        let index = action.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                        state.playlist_host_select(pid);
                        state.playlist_host_remove_track(index);
                        Ok(json!({"removed": index}))
                    }
                    "reorder" => {
                        let pid = action.get("id").and_then(Value::as_u64).unwrap_or(0) as i64;
                        let index = action.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                        let up = action.get("up").and_then(Value::as_bool).unwrap_or(true);
                        state.playlist_host_select(pid);
                        state.playlist_host_move_track(index, up);
                        Ok(json!({"reordered": index, "up": up}))
                    }
                    "play" => {
                        let pid = action.get("id").and_then(Value::as_u64).unwrap_or(0) as i64;
                        let index = action.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                        state.playlist_host_select(pid);
                        state.playlist_host_play(index);
                        Ok(json!({"played": index}))
                    }
                    "delete" => {
                        let pid = action.get("id").and_then(Value::as_u64).unwrap_or(0) as i64;
                        state.playlist_host_request_delete(pid);
                        state.playlist_host_confirm_delete();
                        Ok(json!({"deleted": pid}))
                    }
                    other => Err(format!("unknown playlist action {other}")),
                };
                match result {
                    Ok(value) => set_last_action(json!({"kind": "playlist", "ok": true, "result": value})),
                    Err(error) => set_last_action(json!({"kind": "playlist", "ok": false, "error": error})),
                }
            }
            if let Some(enabled) = phone_remote {
                state.settings.remote.phone_enabled = enabled;
                if !enabled {
                    state.settings.remote.listen_enabled = false;
                }
                state.settings.save_remote();
                crate::remote_lan::reconcile(state);
                set_last_action(json!({"kind": "phone_remote", "ok": state.remote_phone.running == enabled, "enabled": enabled}));
            }
            if let Some(prompt) = onboarding_prompt {
                match prompt.as_str() {
                    "close" => state.dismiss_onboarding_prompt(),
                    "next" => state.advance_onboarding(),
                    id => {
                        if let Some(prompt) = crate::onboarding_ui::OnboardingPrompt::parse(id) {
                            state.show_onboarding_prompt(prompt);
                        }
                    }
                }
                set_last_action(json!({"kind": "onboarding", "ok": true, "prompt": state.onboarding_prompt.map(crate::onboarding_ui::OnboardingPrompt::id)}));
            }
            if let Some(path) = electron_import {
                let outcome = crate::settings_bundle::import_settings_bundle(state, std::path::Path::new(&path));
                set_last_action(match outcome {
                    Ok(groups) => json!({"kind": "electron_import", "ok": true, "groups": groups}),
                    Err(error) => json!({"kind": "electron_import", "ok": false, "error": error}),
                });
            }
            if let Some(choice) = onboarding_choice {
                match choice.as_str() {
                    "player" | "lattice" | "stay" => {
                        let view = match choice.as_str() {
                            "player" => folia_store::PlaybackEntryView::Player,
                            "lattice" => folia_store::PlaybackEntryView::Lattice,
                            _ => folia_store::PlaybackEntryView::Stay,
                        };
                        state.onboarding_choose_entry_view(view);
                    }
                    "import-folder" => state.onboarding_import_folder(),
                    "open-ai" => state.onboarding_open_ai_settings(),
                    _ => state.dismiss_onboarding_prompt(),
                }
                set_last_action(json!({"kind": "onboarding_choice", "ok": true, "choice": choice}));
            }
            if let Some(accelerator) = global_shortcut {
                let ok = crate::global_shortcuts::simulate_press(state, &accelerator);
                set_last_action(json!({"kind": "global_shortcut", "ok": ok, "accelerator": accelerator}));
            }
            if let Some(action) = recognition_action {
                match action.as_str() {
                    "close" => state.close_recognition(),
                    "retry" => state.retry_recognition(),
                    "clear-history" => state.clear_recognition_history(),
                    "source-system" => state.set_recognition_source(folia_recognition::Source::System),
                    "source-microphone" => state.set_recognition_source(folia_recognition::Source::Microphone),
                    _ => {}
                }
                set_last_action(json!({"kind": "recognition", "ok": true, "action": action}));
            }
            if let Some(action) = proxy_action {
                let mode = action.get("mode").and_then(Value::as_str).unwrap_or("system");
                if let Some(url) = action.get("url").and_then(Value::as_str) {
                    state.set_custom_proxy_url(url);
                }
                let parsed = match mode {
                    "off" => folia_store::ProxyMode::Off,
                    "custom" => folia_store::ProxyMode::Custom,
                    _ => folia_store::ProxyMode::System,
                };
                state.set_proxy_mode(parsed);
                set_last_action(json!({"kind": "proxy", "ok": true, "mode": mode}));
            }
            if let Some(action) = discord_presence {
                let enabled = match &action {
                    Value::Bool(on) => Some(*on),
                    _ => action.get("enabled").and_then(Value::as_bool),
                };
                if let Some(enabled) = enabled {
                    state.set_discord_presence_enabled(enabled);
                }
                if let Some(when_paused) = action.get("when_paused").and_then(Value::as_bool) {
                    state.set_discord_presence_when_paused(when_paused);
                }
                if let Some(buttons) = action.get("buttons").and_then(Value::as_bool) {
                    state.set_discord_presence_buttons(buttons);
                }
                set_last_action(json!({
                    "kind": "discord_presence",
                    "ok": true,
                    "enabled": state.settings.presence.discord_enabled,
                    "when_paused": state.settings.presence.discord_when_paused,
                    "buttons": state.settings.presence.discord_buttons,
                }));
            }
            if let Some(true) = update_check {
                crate::update_host::check_now(state);
                set_last_action(json!({"kind": "update_check", "ok": true}));
            }
            refresh_e2e_snapshot(state);
        });
    }

    /// Committed text lands in the palette query as a user edit — the same
    /// `TextEdit::insert` an input method's commit drives, so the ranked
    /// rows rebuild exactly as typed input would rebuild them.
    fn ime_inject(&self, text: &str, commit: bool) -> bool {
        if !commit {
            return false;
        }
        let Some(handle) = HANDLE.get() else { return false };
        let text = text.to_string();
        handle.update(move |state, _tx| {
            // The lyric match window's search box is the text focus when the
            // window is up — committed text lands there exactly as an input
            // method's commit would, and the palette otherwise.
            if state.search_workspace.open {
                state.search_workspace.edit.insert(&text);
            } else if let Some(m) = state.lyric_match.as_mut() {
                m.query = rune::TextEdit::new(text.clone());
            } else {
                state.palette.query.insert(&text);
                state.palette.active_index = 0;
            }
        });
        true
    }

    fn ui_state_extra(&self) -> Map<String, Value> {
        let arc = slot();
        let snap = arc.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut map = Map::new();
        map.insert(
            "playback".into(),
            json!({
                "state": snap.player_state,
                "position": snap.position,
                "duration": snap.duration,
                "volume": snap.volume,
                "muted": snap.muted,
                "track_title": snap.track_title,
                "track_artist": snap.track_artist,
            }),
        );
        map.insert("update".into(), json!({"status": snap.update_status, "version": snap.update_version}));
        map.insert("nav".into(), json!(snap.nav));
        if let Some(result) = rpc_result_slot().lock().unwrap_or_else(|p| p.into_inner()).clone() {
            map.insert("mod_rpc_result".into(), json!(result));
        }
        map.insert("lyric_match".into(), snap.lyric_match.as_ref().map(|v| json!(v)).unwrap_or(Value::Null));
        map.insert(
            "lyrics".into(),
            json!({
                "lines": snap.lyric_lines,
                "active": snap.lyric_active,
                "first": snap.lyric_first,
            }),
        );
        map.insert("settings_open".into(), json!(snap.settings_open));
        map.insert("library_rows".into(), json!(snap.library_rows));
        map.insert("signin_open".into(), json!(snap.signin_open));
        map.insert("signin_status".into(), json!(snap.signin_status));
        map.insert(
            "search_workspace".into(),
            json!({
                "open": snap.search_open,
                "provider": snap.search_provider,
                "submitted": snap.search_submitted,
                "kind": snap.search_kind,
                "results": snap.search_results,
                "collections": snap.search_collections,
                "first": snap.search_first,
                "searching": snap.search_searching,
                "error": snap.search_error,
            }),
        );
        map.insert(
            "scratchpad".into(),
            json!({
                "open": snap.scratchpad_open,
                "tab": snap.scratchpad_tab,
                "expanded": snap.scratchpad_expanded,
            }),
        );
        map.insert("collection_rows".into(), json!(snap.collection_rows));
        map.insert("online_collections".into(), json!(snap.online_collections));
        map.insert("online_resources".into(), json!(snap.online_resources));
        map.insert("online_liked_rows".into(), json!(snap.online_liked_rows));
        map.insert("queue_len".into(), json!(snap.queue_len));
        map.insert("queue_index".into(), json!(snap.queue_index));
        map.insert("output_device".into(), json!(snap.output_device));
        map.insert("output_devices".into(), json!(snap.output_devices));
        map.insert("engine_diag".into(), json!(snap.engine_diag));
        map.insert("palette_open".into(), json!(snap.palette_open));
        map.insert("palette_query".into(), json!(snap.palette_query));
        map.insert(
            "collection_nav".into(),
            json!({
                "depth": snap.collection_depth,
                "key": snap.collection_key,
                "home_section": snap.home_section,
                "home_section_cards": snap.home_section_cards,
                "info_open": snap.collection_info_open,
            }),
        );
        map.insert("player_panel_open".into(), json!(snap.player_panel_open));
        map.insert("bravais_focused".into(), json!(snap.bravais_focused));
        map.insert("bravais_expanded".into(), json!(snap.bravais_expanded));
        map.insert("bravais_hovered".into(), json!(snap.bravais_hovered));
        map.insert("last_deep_link".into(), json!(snap.last_deep_link));
        map.insert("pending_jam_invite".into(), json!(snap.pending_jam_invite));
        map.insert("batch_active".into(), json!(snap.batch_active));
        map.insert("dir_selected".into(), json!(snap.dir_selected));
        map.insert("dir_create_open".into(), json!(snap.dir_create_open));
        map.insert("dir_remove_open".into(), json!(snap.dir_remove_open));
        map.insert("dir_rows".into(), json!(snap.dir_rows));
        map.insert("dir_can_use_tracks".into(), json!(snap.dir_can_use_tracks));
        map.insert("dir_root_ops".into(), json!(snap.dir_root_ops));
        map.insert("batch_selected".into(), json!(snap.batch_selected));
        map.insert("bravais_in_collection".into(), json!(snap.bravais_in_collection));
        map.insert("bravais_seam_station".into(), json!(snap.bravais_seam_station));
        map.insert("bravais_filter_editing".into(), json!(snap.bravais_filter_editing));
        map.insert("bravais_filter_text".into(), json!(snap.bravais_filter_text));
        map.insert("bravais_seam_open".into(), json!(snap.bravais_seam_open));
        map.insert("player_panel_tab".into(), json!(snap.player_panel_tab));
        map.insert("keys_injected".into(), json!(snap.keys_injected));
        map.insert(
            "e2e".into(),
            e2e_snapshot_slot().lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone(),
        );
        map
    }
}

pub fn delegate() -> Arc<dyn DebugDelegate> {
    Arc::new(ProbeDelegate)
}
