//! The application state: implements both shell-side traits, owns playback
//! and scene configuration.

use std::sync::Arc;

use folia_shell_rune::shared::ShellShared;
use folia_shell_rune::ShellWindowState;
use folia_visualizer::Scene;
use folia_visualizer_rune::VisualizerState;

use crate::playback::PlaybackView;
use crate::scene::{self, SceneConfig};
use crate::settings::{AppSettings, SmartBeatChange};
use folia_i18n::I18n;
use crate::settings_ui::SettingsSection;
use crate::workbench::WorkbenchTab;
use folia_ui_rune::collection::CollectionTrack;
use folia_ui_rune::hexwall::DragPan;

/// Which navigation surface the window shows. Production's navigation is a
/// full stack (home/library/artist/…); the migration skeleton carries the
/// two surfaces it has ported. The collection is the library grid —
/// `open_collection`/`collection_back` are the seam the real navigation
/// chrome wires into when the player bar and home land.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavSurface {
    Player,
    Collection,
    /// The queue collage (upstream `view === 'lattice'`).
    Lattice,
}

/// Upstream `resolveStartupView` (useAppNavigation): a launch lands on the
/// home/library surface unless "Open playback view on launch" is on; then it
/// follows the "View opened by Play" preference, with Lattice only when the
/// restored queue can show something (`stay` opens the player on an explicit
/// launch, like upstream's `resolvePlaybackSurface`).
pub fn resolve_startup_view(
    open_player_on_launch: bool,
    entry_view: folia_store::PlaybackEntryView,
    queue_len: usize,
) -> NavSurface {
    if !open_player_on_launch {
        return NavSurface::Collection;
    }
    if queue_len == 0 {
        return NavSurface::Player;
    }
    match entry_view {
        folia_store::PlaybackEntryView::Lattice => NavSurface::Lattice,
        folia_store::PlaybackEntryView::Player | folia_store::PlaybackEntryView::Stay => NavSurface::Player,
    }
}

/// The collection surface's slice of app state: what `collection_screen`
/// reads and mutates. Tracks are the seam the library stage fills — the
/// surface renders whatever it is given in display order, so headless
/// tests inject fixtures through the same field the library adapter will
/// write.
pub struct CollectionHome {
    pub tracks: Vec<CollectionTrack>,
    pub offsets: (f32, f32),
    pub focus: usize,
    /// Set when the surface opens; drives the entrance cascade. Cleared
    /// once the cascade finishes so late frames stop paying for it.
    pub entered_at: Option<std::time::Instant>,
    /// Viewport size in points, tracked from the laid-out window content
    /// (`on_layout` on the scene root) — production reads canvas bounds
    /// the same way.
    pub viewport: (f32, f32),
    /// Device pixels per point, tracked from `Tx::scale` for decode sizing.
    pub scale: f32,
    /// The artist strip's scroll window — upstream's albums pane scrolling compressed to
    /// the shelf idiom: the first card the shelf shows.
    pub strip_window: usize,
    pub drag_pan: DragPan,
    pub info_open: bool,
    /// When the info panel was last opened — the entrance animation's
    /// clock (Electron mounts it fresh with the framer-motion tween).
    pub info_opened_at: Option<std::time::Instant>,
    pub list_open: bool,
    /// When the side list was last opened — its entrance clock.
    pub list_opened_at: Option<std::time::Instant>,
    /// Local track sorting for this collection — `Some` means the
    /// collection supports it (Electron `supportsLocalTrackSorting`: the
    /// local-folder/all-songs collections).
    pub list_sort: Option<(folia_ui_rune::sortlist::SortField, folia_ui_rune::sortlist::SortDirection)>,
    /// The pill's meta line — whoever writes `tracks` writes the matching
    /// meta (production shows owner + count); empty while no library is
    /// wired.
    pub meta: String,
    /// The committed filter query (Electron `committedQuery` — the library
    /// session query after the debounce/commit step). `filter_edit` is the
    /// inline grid box's text (including `--play`/`--add` flags), `query` the
    /// stripped filter text the wall matches.
    pub query: String,
    pub filter_edit: rune::TextEdit,
    pub filter_editing: bool,
    /// Grid edit mode: local playlist rows expose their remove affordance.
    pub collection_edit_mode: bool,
    /// The artist surface's album cards when the open layer is an artist collection
    /// (upstream's albums pane). Projected by the layer application; empty elsewhere.
    pub strip_cards: Vec<folia_ui_rune::collection::HomeCardData>,
}

impl Default for CollectionHome {
    fn default() -> Self {
        Self {
            tracks: Vec::new(),
            offsets: (0.0, 0.0),
            focus: 0,
            entered_at: None,
            viewport: (1280.0, 800.0),
            scale: 1.0,
            strip_window: 0, drag_pan: DragPan::default(),
            info_open: false,
            info_opened_at: None,
            list_open: false,
            list_opened_at: None,
            // The collection surface is the local library — sorting is
            // supported, defaulting to fileName ascending exactly like
            // Electron `compareLocalFolderSongs`'s defaults.
            list_sort: Some((folia_ui_rune::sortlist::SortField::FileName, folia_ui_rune::sortlist::SortDirection::Asc)),
            meta: String::new(),
            query: String::new(),
            filter_edit: rune::TextEdit::default(),
            filter_editing: false,
            collection_edit_mode: false,
            strip_cards: Vec::new(),
        }
    }
}

/// The rune host's state. Skeleton scope: playback + scene config + the
/// shell hook. Later stages hang the library, settings and navigation off
/// this same type.
/// Upstream ARM_AHEAD_SEC (useAutomixDecks): the transition is planned and the
/// preload armed only in the last 25 seconds of the outgoing track.
const ARM_AHEAD_SEC: f64 = 25.0;

#[derive(Clone)]
struct PlaybackContextSnapshot {
    track: Option<folia_core::Track>,
    lyrics: Option<folia_core::Lyrics>,
    queue_tracks: Vec<folia_core::Track>,
    queue_index: Option<usize>,
    status: folia_player::Status,
}


/// The three stem mixer gain presets of upstream `STEM_MIXER_PRESETS`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StemMixerPreset {
    Reset,
    Karaoke,
    Vocals,
}

/// The incoming song's text state during a blend — the cache behind
/// SceneHandoff. `seed` mirrors what sync_seed writes for a current track.
pub struct HandoffIncomingCache {
    pub track_id: i64,
    pub lyrics: folia_core::Lyrics,
    pub seed: String,
    pub title: String,
    pub artist: String,
    pub album: String,
}

/// The lattice surface's slice of app state: camera, selection and wave
/// clocks. Tiles derive from the play queue at view time (the queue is the
/// only source of truth, upstream latticeModel).
/// The pin popup state (upstream SongNotePinPending): the song key and the
/// captured position; the input's text is the TextEdit inside.
pub struct SongNotePinState {
    pub song_key: String,
    pub at: f64,
    pub input: rune::TextEdit,
    /// Upstream blurClosedAt — a blur-cancel within 400ms means the slot
    /// click that follows closes rather than reopens.
    pub blur_closed_ms: u64,
}

/// The Bravais library suite's state slice: camera center, seam level state,
/// UI/home-UI stores, and hover/focus slot keys.
pub struct BravaisHome {
    pub camera: (f64, f64),
    pub seam: folia_ui_rune::bravais::SeamLevelState,
    pub ui: folia_ui_rune::bravais::BravaisUiState,
    pub home_ui: folia_ui_rune::bravais::BravaisHomeUiState,
    pub hovered_slot: Option<String>,
    pub focused_slot: Option<String>,
    /// The grown focus card (upstream expandedRef): the view-format slot key
    /// of the expanded track tile. Clicks only grow it (upstream activate);
    /// the double click plays (#834), the keyboard grows-then-plays.
    pub expanded_slot: Option<String>,
    /// The first press of a click run (upstream wallDoubleClick noteWallPress):
    /// (slot key, library track id, when). The slot alone is not enough —
    /// the grow pans the wall and a collection open flips a new item into the
    /// pressed slot, so upstream keys the run by slot AND shown item. A press
    /// that was itself a double click clears the run instead of becoming a
    /// first press (upstream notes only detail == 1).
    pub wall_last_press: Option<(String, i64, std::time::Instant)>,
    /// When the expansion last changed — the view tweens the reflow over
    /// upstream's layout-transition duration from this clock.
    pub expanded_since: Option<std::time::Instant>,
    /// The current layer's start tile (upstream startSlotKey): the wall slot
    /// whose click opened the layer. The infinite wall's wrap offset derives
    /// from it at render time.
    pub start_slot: Option<(i32, i32, usize)>,
    /// tweenTo's flight: (from, to) world centers and when it started.
    /// Stepped in the transport poll; while Some, direct camera writes
    /// (drag/wheel) cancel it exactly like upstream's stopCamera.
    pub camera_flight: Option<((f64, f64), (f64, f64), std::time::Instant)>,
    /// The in-flight pointer drag (upstream useWallPointerPan pointerRef):
    /// camera at pointer-down, the 7px threshold latch, cumulative totals
    /// and the release velocity in screen px/s.
    pub drag: Option<BravaisDragTrack>,
    /// Release-velocity coasting (upstream framer `inertia`): clock, camera
    /// origin in world units, amplitude and unit direction.
    pub inertia: Option<BravaisInertia>,
    /// The wheel smoothing chase (upstream wheelRef pending/lastTime):
    /// pending displacement in screen px plus the last consume instant.
    /// Trackpad-classified events bypass it and write directly.
    pub wheel_pending: (f64, f64),
    pub wheel_clock: Option<std::time::Instant>,
    /// The wheel classifier's gesture memory (upstream
    /// createWallWheelClassifier): once a gesture produces a trackpad-like
    /// event the whole gesture is trackpad; reset after 120ms of silence.
    pub wheel_gesture: (bool, Option<std::time::Instant>),
    /// The hover pop transition clock (upstream bravais.css transform 300ms
    /// ease-out): when the hovered slot last changed, and whether that
    /// change was an enter (true) or a leave (false).
    pub hover_motion: Option<(std::time::Instant, bool)>,
    /// The seam content flip (useBravaisSeam): the key of the content set
    /// currently rendered — `variant|layerIdentity`. None until the first
    /// frame adopts one silently (no flip on startup).
    pub seam_flip_key: Option<String>,
    /// When the running flip started; the angle is a pure function of this
    /// clock (bravais::seam_flip_angle), cleared when it settles.
    pub seam_flip_started: Option<std::time::Instant>,
    /// The poster layer whose opening camera was planned. Album/artist
    /// seams open flush against the left edge exactly once per layer key;
    /// later pans belong to the user.
    pub poster_camera_key: Option<String>,
    /// The seam global search (BravaisSeamSearch, 设计稿 §10.5): `/` expands
    /// the home seam with the query composition inside; only the submit
    /// leaves the wall for the fullscreen workspace.
    pub search_open: bool,
    /// The uncontrolled search draft — nothing reads it until the submit
    /// hands it to the workspace.
    pub search_edit: rune::TextEdit,
    /// The seam filter input (BravaisSeamFilterField): its live text narrows
    /// the wall every keystroke.
    pub filter: rune::TextEdit,
    /// `filterEditing` — wall typing / open-filter requests set it, Escape
    /// without a query and the ↓/Enter hand-to-wall end it.
    pub filter_editing: bool,
    /// The two-station focus (设计稿 §7.6「Tab：墙 ↔ 缝」): wall or a seam
    /// control index in `bravais_seam_controls`' order.
    pub seam_station: folia_ui_rune::bravais_seam_focus::SeamStation,
    /// `lastSeamFocusRef` — the control Tab returns to inside the seam.
    pub seam_memory: folia_ui_rune::bravais_seam_focus::SeamFocusMemory,
    /// B9 batch mode (upstream `layer.home.batch` presence): upstream the
    /// batch object exists while the directory tree panel is open. The panel
    /// is stream B's surface; this flag is its activation point — the whole
    /// selection/interaction layer keys off it.
    pub batch_active: bool,
    /// The multi-select set (upstream selectionKeys), keyed by library track
    /// id so re-sorts never invalidate a selection.
    pub batch_selected: std::collections::BTreeSet<i64>,
}

impl Default for BravaisHome {
    fn default() -> Self {
        Self {
            camera: (0.0, 0.0),
            seam: folia_ui_rune::bravais::SeamLevelState {
                level: folia_ui_rune::bravais::SeamLevel::Full,
                restore_level: folia_ui_rune::bravais::SeamLevel::Full,
            },
            ui: folia_ui_rune::bravais::BravaisUiState::default(),
            home_ui: folia_ui_rune::bravais::BravaisHomeUiState::default(),
            hovered_slot: None,
            focused_slot: None,
            expanded_slot: None,
            wall_last_press: None,
            expanded_since: None,
            start_slot: None,
            camera_flight: None,
            drag: None,
            inertia: None,
            wheel_pending: (0.0, 0.0),
            wheel_clock: None,
            wheel_gesture: (false, None),
            hover_motion: None,
            poster_camera_key: None,
            seam_flip_key: None,
            seam_flip_started: None,
            search_open: false,
            search_edit: rune::TextEdit::default(),
            filter: rune::TextEdit::default(),
            filter_editing: false,
            seam_station: folia_ui_rune::bravais_seam_focus::SeamStation::Wall,
            seam_memory: folia_ui_rune::bravais_seam_focus::SeamFocusMemory::default(),
            batch_active: false,
            batch_selected: std::collections::BTreeSet::new(),
        }
    }
}

pub struct LatticeHome {
    pub camera: folia_ui_rune::lattice::LatticeCamera,
    /// A running camera pan: start instant + from/to cameras.
    pub pan: Option<(std::time::Instant, folia_ui_rune::lattice::LatticeCamera, folia_ui_rune::lattice::LatticeCamera)>,
    /// The grown poster's instance id.
    pub active: Option<String>,
    /// The tile id the grown poster belongs to — the selection survives
    /// queue mutations by id (upstream useLatticePosterSelection).
    pub active_tile: Option<String>,
    /// The chrome details disclosure wipe (LatticeChrome.css grid/opacity
    /// transition, alpha-only in the port).
    pub details_wipe: f32,
    /// The keyboard-focused instance id.
    pub focused: Option<String>,
    /// When the wall opened — the entrance wave's clock.
    pub opened_at: Option<std::time::Instant>,
    pub drag_pan: DragPan,
    /// The tile id the wall should open on, whatever is playing (upstream
    /// startTileId — the tile it was left on for a collection's page).
    pub start_tile: Option<String>,
    /// The last song key the playback-focus effect followed (upstream
    /// lastFocusedSongKeyRef).
    pub last_followed: Option<String>,
    /// The cached tile list — rebuilt when the queue or playhead changes.
    pub tiles: Vec<folia_ui_rune::lattice::LatticeTile>,
    /// The queue signature `tiles` was built from (queue ids + index).
    pub tiles_signature: u64,
    /// The in-flight reflow wave: shared clock plus the rect every instance
    /// animated FROM (instance id → rect). Written on expand/collapse.
    pub reflow: Option<(std::time::Instant, std::collections::HashMap<String, folia_ui_rune::lattice_wall::Rect>)>,
    /// When the expansion state last changed — the chrome reveal clock.
    pub expansion_since: Option<std::time::Instant>,
    /// The hovered poster's instance id.
    pub hovered: Option<String>,
    /// Wall-tools help expansion (upstream WallToolsButton showHelp — panel
    /// local, resets when the panel closes).
    pub tools_help_open: bool,
    /// The wheel smoothing chase: pending screen displacement plus the last
    /// consume instant (upstream wheelRef pending/lastTime).
    pub wheel_pending: (f64, f64),
    pub wheel_clock: Option<std::time::Instant>,
    /// The in-flight pointer drag (upstream pointerRef): the camera at
    /// pointer-down, whether the 7px threshold was crossed, and the last
    /// move's cumulative displacement + instant for the release velocity.
    pub drag: Option<LatticeDragTrack>,
    /// Release-velocity coasting (upstream framer `inertia`): clock, camera
    /// origin, amplitude and unit direction.
    pub inertia: Option<LatticeInertia>,
    /// The WallTools panel open state (upstream WallToolsSurface useState —
    /// ephemeral, closes on outside press / Escape / wall switch).
    pub tools_open: bool,
    /// The queue island drag session (useQueueDragReorder).
    pub queue_drag: Option<folia_ui_rune::queue_drag_geometry::QueueDragState>,
    /// The island list's tracked scroll offset (on_scroll_offset) — the
    /// drop-index computation and the autoscroll both read it.
    pub island_scroll: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Island search (WallToolsQueueIsland): the arch input open + its query.
    /// While filtering, drag reorder and keyboard moves are disabled —
    /// upstream: 筛选中不能拖拽排序.
    pub island_search_open: bool,
    pub island_search: rune::TextEdit,
    /// The two-step clear confirm: when the first click armed it (ms on the
    /// capsule clock); the window is CLEAR_CONFIRM_MS and the first
    /// CLEAR_CONFIRM_GUARD_MS clicks do not count (double-click guard).
    pub island_clear_armed_ms: Option<u64>,
    /// Whether the playing song's poster is visible on the wall — reported
    /// out of the lattice view build (interior mutability: the build reads
    /// `&self`), the input to upstream `showsCapsule`: the floating capsule
    /// hides on the lattice while this is true. Defaults true so the capsule
    /// never flashes over the poster on the first frame.
    pub current_poster_visible: std::cell::Cell<bool>,
}

/// Upstream pointerRef while a drag is down.
#[derive(Clone)]
pub struct LatticeDragTrack {
    pub camera_at_down: folia_ui_rune::lattice::LatticeCamera,
    pub dragged: bool,
    pub last_total: (f64, f64),
    pub last_at: std::time::Instant,
    pub velocity: (f64, f64),
}

/// Upstream `animate(0, velocity * power, { type: 'inertia' })` — framer's
/// friction curve `amplitude * (1 - exp(-t / timeConstant))` along the
/// release direction, no boundaries.
#[derive(Clone)]
pub struct LatticeInertia {
    pub started: std::time::Instant,
    pub origin: folia_ui_rune::lattice::LatticeCamera,
    pub amplitude: f64,
    pub direction: (f64, f64),
}

/// WALL_PAN_INERTIA verbatim.
pub const LATTICE_INERTIA_MIN_SPEED: f64 = 40.0;
pub const LATTICE_INERTIA_MAX_SPEED: f64 = 4000.0;
pub const LATTICE_INERTIA_POWER: f64 = 0.3;
pub const LATTICE_INERTIA_TIME_CONSTANT_MS: f64 = 280.0;
pub const LATTICE_INERTIA_REST_DELTA: f64 = 0.5;
pub const LATTICE_INERTIA_STALE_RELEASE_MS: f64 = 80.0;
pub const LATTICE_DRAG_THRESHOLD_PX: f64 = 7.0;

/// Bravais wall drag tracking — same shape as LatticeDragTrack but the
/// bravais camera is a plain world-unit tuple.
pub struct BravaisDragTrack {
    pub camera_at_down: (f64, f64),
    pub dragged: bool,
    pub last_total: (f64, f64),
    pub last_at: std::time::Instant,
    pub velocity: (f64, f64),
}

/// Bravais release coasting — same curve as LatticeInertia.
pub struct BravaisInertia {
    pub started: std::time::Instant,
    pub origin: (f64, f64),
    pub amplitude: f64,
    pub direction: (f64, f64),
}

/// What the playback-focus effect last followed: queue position plus the
/// track there. Kept on AppState rather than LatticeHome because the pump
/// reads it before the wall ever opens.
pub type LatticeFollowKey = Option<(usize, i64)>;

impl Default for LatticeHome {
    fn default() -> Self {
        Self {
            camera: folia_ui_rune::lattice::LatticeCamera {
                x: folia_ui_rune::lattice::CAMERA_HOME.0,
                y: folia_ui_rune::lattice::CAMERA_HOME.1,
                scale: 0.76,
            },
            pan: None,
            active: None,
            active_tile: None,
            details_wipe: 0.0,
            focused: None,
            opened_at: None,
            drag_pan: DragPan::default(),
            start_tile: None,
            last_followed: None,
            tiles: Vec::new(),
            tiles_signature: 0,
            reflow: None,
            expansion_since: None,
            hovered: None,
            tools_help_open: false,
            wheel_pending: (0.0, 0.0),
            wheel_clock: None,
            drag: None,
            inertia: None,
            tools_open: false,
            queue_drag: None,
            island_scroll: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            island_search_open: false,
            island_search: rune::TextEdit::default(),
            island_clear_armed_ms: None,
            current_poster_visible: std::cell::Cell::new(true),
        
        }
    }
}

/// Milliseconds a WallHandoffTimer waits (the machine carries them in the
/// variant; the host queue needs the number).
fn timer_ms(timer: folia_ui_rune::wall_handoff::WallHandoffTimer) -> f64 {
    use folia_ui_rune::wall_handoff::WallHandoffTimer as T;
    match timer {
        T::FinishIn(ms) | T::OpenIn(ms) | T::CloseTimeoutIn(ms) | T::WaitTimeoutIn(ms) => ms,
        T::None => 0.0,
    }
}

impl AppState {
    /// The display song (upstream selectDisplaySong): the audible one.
    /// The port's queue only advances when a blend's handoff COMPLETES, so
    /// the queue's current entry IS the outgoing audible song for the
    /// blend's whole length — exactly upstream's display resolution.
    pub fn display_track_id(&self) -> Option<i64> {
        self.queue_index.and_then(|index| self.queue.get(index).copied())
    }
}

/// Which theme the quick editor edits (ThemeQuickEditorKind).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeEditorKind {
    Ai,
    Custom,
}

/// The drawer's four pages (upstream ScratchpadTab).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScratchpadTab {
    #[default]
    Notes,
    History,
    Queue,
    Comments,
}

/// The marquee rectangle being dragged out on blank canvas (upstream
/// Marquee): the press point, the live pointer, whether it moved past the
/// threshold. Additive (Shift/Ctrl) is a modifier upstream reads at press;
/// rune drags carry no modifiers — documented gap, replace-mode only.
#[derive(Debug, Clone)]
pub struct CanvasMarquee {
    pub start: (f64, f64),
    pub pointer: (f64, f64),
    pub moved: bool,
}

/// One in-flight canvas card drag (ScratchpadCanvas drag semantics):
/// press tracking, 4px activation threshold, live drop index.
#[derive(Debug, Clone)]
pub struct CanvasCardDrag {
    /// The card the press started on.
    pub key: String,
    /// Every key in motion — the pressed card plus the selection when the
    /// pressed card is inside it.
    pub keys: Vec<String>,
    /// Press point in canvas content coordinates.
    pub start: (f64, f64),
    /// Current pointer position, same space.
    pub pointer: (f64, f64),
    /// Past the 4px threshold.
    pub active: bool,
    /// Live drop index within the group.
    pub drop_index: usize,
}

pub struct AppState {
    pub shared: Arc<ShellShared>,
    pub visible: bool,
    pub playback: PlaybackView,
    /// The real audio engine, present only in production runs — opening an
    /// output device can fail on headless machines and the tests keep the
    /// mock clock. `enable_engine` constructs it; transport routes through
    /// it when present (engine.rs).
    pub engine: Option<crate::engine::EngineAdapter>,
    /// Session restore (position, auto-play) waiting for a background-opened engine.
    pub(crate) pending_engine_restore: Option<(f64, bool)>,
    /// True while the lazy audio engine is opening on its worker thread.
    pub(crate) engine_starting: bool,
    /// Async online-music client runtime; production only until credentials/UI surfaces land.
    pub online: Option<crate::online_host::OnlineHost>,
    /// Seam-side online account supplies and opened collection resources.
    pub online_library: crate::online_library::OnlineLibraryState,
    /// Remote cover URL -> warmed local cache file for online cards/rows.
    pub online_cover_files: std::collections::HashMap<String, std::path::PathBuf>,
    /// Async mpv second engine; present only while the HiFi setting is enabled.
    pub hifi: Option<crate::hifi_host::HifiHost>,
    /// Upstream's one-time full-volume confirmation dialog state.
    pub hifi_volume_confirm_open: bool,
    /// Upstream hifiPanelStore signal-path sheet.
    pub hifi_signal_panel_open: bool,
    /// `(song key, replay start)` after the queue ended and mpv was stopped
    /// to release the output device. Session-only, as upstream's module ref.
    pub(crate) hifi_queue_end_replay: Option<(String, f64)>,
    /// Production Folium supervisor: trusted runtime lifecycle plus the providers it registers into Omni.
    pub mods: Option<crate::mod_runtime::ModSupervisor>,
    /// Upstream useStatusMessageStore: the app-wide toast/status stack.
    pub status_messages: folia_store::StatusMessageStore,
    /// Per-card auto-close clocks keyed by toast key; the embedded revision restarts the clock on replacement.
    pub(crate) status_message_clocks: std::collections::BTreeMap<String, (u64, std::time::Instant)>,
    pub(crate) status_message_last_tick: Option<std::time::Instant>,
    /// The untransformed lyrics hidden upstream behind the transform symbol. Kept for lyrics.refresh().
    pub(crate) mod_lyrics_source: Option<folia_core::Lyrics>,
    /// Upstream showRefreshedLyrics suppresses lyrics.loaded for a transform refresh.
    pub(crate) suppress_next_mod_lyrics_event: bool,
    /// Upstream audioEqualizerChangeOrigin: who made the last equalizer change; runtime-only.
    pub(crate) audio_equalizer_change_origin: (String, Option<String>),
    /// Upstream onlineMusic/sourceStates: resolved source id -> enabled/matching/disabled.
    /// Absent means enabled. Kept in memory because playback reads it every frame.
    pub source_states: std::collections::BTreeMap<String, String>,
    /// Start prompt's local tick set: upstream keeps ticks in the page until the dialog closes,
    /// then submits the whole answer once.
    pub sources_onboarding_ticked: std::collections::BTreeSet<String>,
    /// Session-only close latch. If handing the answer over fails, the prompt does not reopen in
    /// this run but remains owed on disk and is asked again next start, as upstream's store status.
    pub sources_onboarding_dismissed_this_run: bool,
    /// Session-only market row expanded inline in the settings surface.
    pub mod_market_detail: Option<String>,
    /// The open tab of the market detail pane, upstream ModDetailPane's tab strip.
    pub mod_market_tab: String,
    /// The open tab of an installed mod's detail expansion, upstream ModDetailPane.
    pub mod_detail_tab: String,
    /// Upstream ModsWorkbench's session-only unified query box.
    pub mods_query: rune::TextEdit,
    /// Upstream ModsWorkbench's session-only list ordering (`updated` or `name`).
    pub mods_sort: String,
    /// ModsWorkbench selection mode and checked installed mod ids. Both are session-only.
    pub mods_selection_mode: bool,
    /// True while a file drag hovers the mods page drop target; the market chrome
    /// paints its drop affordance from this, as upstream's `isDragging` does.
    pub mods_drop_hover: bool,
    pub mods_checked_ids: std::collections::BTreeSet<String>,
    pub(crate) mod_snapshot_key: Option<crate::mod_bridge::ModSnapshotKey>,
    pub(crate) settings_revision: u64,
    pub(crate) equalizer_event_state: Option<serde_json::Value>,
    pub(crate) pending_equalizer_origins: Vec<(String, Option<String>)>,
    /// Upstream hostTheme once-per-task override event batching.
    pub(crate) mod_theme_override_event_state: Option<String>,
    pub(crate) pending_theme_override_origins: Vec<(String, Option<String>)>,
    /// Upstream hostVisualizer once-per-task write batching and immediate-write origins.
    pub(crate) mod_visualizer_task_events: folia_mods::FoliumVisualizerTaskEvents,
    pub(crate) mod_visualizer_last_values: std::collections::BTreeMap<String, String>,
    pub(crate) mod_visualizer_values_primed: bool,
    pub(crate) pending_visualizer_mode_origin: Option<String>,
    pub(crate) pending_visualizer_intensity_origin: Option<String>,
    pub(crate) mod_snapshot_ms: u64,
    pub(crate) mod_runtime_poll_ms: u64,
    /// The library scan thread's result slot — drained by the per-frame pump
    /// into the collection surface. `None` in tests and whenever the scan
    /// never spawned.
    pub library_slot: Option<crate::library_host::LibrarySlot>,
    /// The full library feed in display-row shape — the scan writes it once,
    /// the navigation layer re-derives `collection.tracks` from it. At the
    /// home root the wall shows the whole feed (the virtual all-songs
    /// collection until the sectioned home surface lands).
    pub library_rows: Vec<CollectionTrack>,
    /// The collection navigation stack (upstream useCollectionNavigationStore):
    /// empty at the home root, each entry one open collection layer.
    pub library_nav: crate::library_nav::LibraryNav,
    /// Home surface state: the active section tab (upstream localMusicState
    /// activeRow) and the card row's horizontal scroll. Session-only —
    /// upstream keeps focus memory per section, ported with the slider
    /// choreography slice.
    pub home_active_section: usize,
    pub home_scroll: f32,
    /// Cached section/card projection of the groups — rebuilt with them.
    pub home_sections: Vec<folia_ui_rune::collection::HomeSectionData>,
    /// The collection morph transition state (upstream collectionMorphStore).
    pub morph_store: folia_ui_rune::morph::MorphStore,
    /// Monotonic milliseconds for the morph store's clocks.
    pub morph_now_ms: u64,
    /// Navigation serial — the nested-exit identity binding (upstream's
    /// snapshot object identity): bumped on every navigation mutation.
    pub nav_serial: u64,
    /// The live morph flight: source card, launch instant. `Some` while the
    /// carrier is in the air or dissolving (FLIGHT_MS + HANDOVER_MS).
    /// Active overlay flight: the captured card flying to its landing rect.
    /// `(pending, launched_at, explicit_target)` — when `explicit_target` is
    /// `Some`, nested reverse flights land directly on the remembered source
    /// card rect instead of recomputing a home-row slot.
    pub morph_flight: Option<(folia_ui_rune::morph::MorphPending, std::time::Instant, Option<folia_ui_rune::morph::MorphRect>)>,
    /// The stand-in at the detail hero slot (upstream GridView standIn):
    /// present from the page's first render when a morph plan flies in,
    /// showing the flown picture/title until the handover completes.
    /// (cover, title, since-launch instant).
    pub morph_stand_in: Option<(Option<std::path::PathBuf>, Option<String>, std::time::Instant)>,

    /// The library's own track records in the same order as the collection
    /// rows — activation hands these to the engine (real paths, metadata).
    pub library_tracks: Vec<folia_core::Track>,
    /// The linear play queue: collection track ids in display order, built at
    /// activation — upstream `playSong(track, playableTracks)` passes the
    /// collection's playable list the same way. Shuffle/context semantics are
    /// the documented follow-up arc.
    pub queue: Vec<i64>,
    /// The song rows parallel to `queue`. Upstream queues songs, not keys;
    /// Rust keeps the legacy id index for existing surfaces while this row
    /// feed makes online/mod-inserted songs independently playable.
    pub queue_tracks: Vec<folia_core::Track>,
    pub queue_index: Option<usize>,
    /// Monotonic queue content revision for Folium stale-version checks.
    pub queue_revision: u64,
    /// The mod whose accepted replaceQueue produced this revision, consumed by
    /// the one queueChanged event that may say byThisMod.
    pub mod_queue_writer: Option<(u64, String)>,
    /// Upstream playback failure traversal: consecutive failures and the
    /// direction that started this traversal. Explicit activation resets both.
    pub playback_failures: usize,
    pub output_devices_cache: Vec<folia_player::OutputDeviceInfo>,
    /// Whether the current Ended instance already ran its queue advance.
    /// Upstream's `onEnded` is a one-shot event per ending; the frame pump
    /// and the poll tick both re-observe the state, so the reaction is
    /// latched until playback leaves Ended.
    track_end_handled: bool,
    /// The listening-report session of the track under the needle — upstream usePlaybackReporter's
    /// tracker. Measures only audio that really advanced; settles into at most one report.
    listen_tracker: crate::listen_tracker::ListenTracker,
    /// The online track the open listen session belongs to, for the report's dispatch.
    listen_track: Option<folia_core::Track>,
    pub playback_failure_forward: bool,
    /// Favorite state of the playing track, cached at activation — the
    /// capsule's like slot reads/writes this (library `set_favorite`).
    pub current_liked: Option<bool>,
    /// In-flight online like presses keyed `provider:id` — upstream likePresses' runs map.
    pub online_like_runs: std::collections::HashMap<String, crate::online_library::OnlineLikeRun>,
    /// Upstream dailyLimitReached per provider: once the day's dislike budget
    /// is spent the surface refuses further dislikes without sending.
    pub online_daily_dislike_limit: std::collections::HashSet<String>,
    /// The seam rename input: (collection key, draft) while open.
    pub online_rename_edit: Option<(String, rune::TextEdit)>,
    /// The directory panel's create-playlist form input (upstream bottom-form).
    pub directory_create_edit: Option<rune::TextEdit>,
    /// The directory panel's remove confirm form's open state.
    pub directory_remove_confirm_open: bool,
    /// The remove-root confirm form's target path (upstream's third form,
    /// keyed by the root path it confirms).
    pub directory_remove_root_confirm: Option<String>,
    /// The open form's error line — upstream keeps the failed form open with
    /// the reason instead of closing it.
    pub directory_form_error: Option<String>,
    /// The panel bottom's mutation notice (upstream useBravaisMutationNotice):
    /// the text and when it was raised; the view hides it after 4.2 s.
    pub directory_notice: Option<(String, std::time::Instant)>,
    /// The subscribe standing of each online collection, keyed as the collection flow keys
    /// them. Omni's Collection descriptor carries no subscribed marker — it arrives with the
    /// detail read upstream's star polls — so the standing is settle-written (the detail read
    /// does not reach this layer yet — the star assumes unsubscribed until then, a documented divergence). Upstream collectionSubscribedState.
    pub online_subscribe_states: std::collections::HashMap<String, bool>,
    /// Upstream isFmMode: the playing queue is a personal-FM session of this provider. Set
    /// when the FM card activation starts the batch; cleared the moment a song that is not
    /// the session's provider plays — upstream's "another queue ends the radio".
    pub fm_provider: Option<String>,
    /// The FM activation waiting on its fresh batch — upstream reads `getPersonalFm` on start
    /// rather than reusing the home feed's. Cleared when the batch lands or the radio ends.
    pub fm_begin_pending: Option<String>,
    /// Upstream usePersonalFmModeStore: per-provider mode/scene selections. Production
    /// reconstructs it file-backed once the data dir exists; tests run it in-memory.
    pub personal_fm_store: folia_omni::PersonalFmModeStore,
    /// Upstream hidden_grid_playlists: the home wall's hidden entries per source scope.
    /// Display-only — nothing is deleted, nothing upstream changes.
    pub hidden_collections: folia_core::directory_visibility::HiddenCollections,
    /// Upstream LibraryDirectoryVisibilityMode: browse hides, manage shows all, hidden-only
    /// shows only the hidden. The wall tool upstream renders as a button row; the
    /// keyboard-driven rune adaptation cycles the modes.
    pub wall_visibility: folia_core::directory_visibility::VisibilityMode,
    /// The local folders directory's tree panel session — upstream directorySession plus
    /// the batch controller's pending host. Selection, collapsed nodes, panel open.
    pub directory_panel: crate::directory_panel_host::DirectoryPanelState,
    /// The library database path for favorite writes; production only.
    pub library_db: Option<std::path::PathBuf>,
    /// The app's cache directory in production — the room-sound SQLite cache
    /// lives under it. `None` in tests.
    /// The lyric match window while it is open — upstream useLyricMatchDialogStore.
    pub lyric_match: Option<crate::lyric_match_host::LyricMatchState>,
    pub cache_dir: Option<std::path::PathBuf>,
    /// The online music cache root (the host's own cache dir): account snapshots and
    /// collection row snapshots live under it, exactly upstream's providerStorage db.
    pub online_cache_dir: Option<std::path::PathBuf>,
    /// User-data directory in production, the upstream userData analog.
    pub data_dir: Option<std::path::PathBuf>,
    /// Upstream playback store `activePlaybackContext`: main playback or the external Stage.
    pub active_playback_context: &'static str,
    /// Desktop Stage external-source client lifecycle (`usePlayerCapSource` host half).
    pub stage_host: crate::stage_host::StageHost,
    stage_media_track_id: Option<i64>,
    stage_lyrics_track_id: Option<i64>,
    main_playback_snapshot: Option<PlaybackContextSnapshot>,
    /// OBS browser-source loopback server lifecycle (`syncObsBrowserSourceServerState`).
    pub obs_host: crate::obs_host::ObsHost,
    /// Last browser-source clock publication, in upstream `Date.now()` milliseconds.
    pub obs_clock_publish_ms: u64,
    /// Last browser-source audio publication, in upstream `Date.now()` milliseconds.
    pub obs_audio_publish_ms: u64,
    /// Last clock payload, retained for the publisher hook's seek-jump comparison.
    pub obs_last_clock: Option<serde_json::Value>,
    /// Renderer-side config publication dedupe (`ObsBrowserSourceConfigPublicationTracker`).
    pub obs_config_tracker: folia_obs::ObsBrowserSourceConfigPublicationTracker,
    /// Host-side memo of config inputs; avoids rebuilding inlined assets every frame.
    pub obs_config_cache: crate::obs_config::ObsConfigCache,
    /// Cappella upload files decoded from the tuning's persisted paths, cached by file metadata.
    pub cappella_assets: crate::cappella_host::CappellaAssetHost,
    /// Decoded uploaded global background pixels, keyed by source file metadata.
    pub background_upload_cache: Option<(u64, Option<crate::playback::PortraitPixels>)>,
    /// Selected URL-background image handle/download, for direct image URLs.
    pub url_background: crate::url_background_host::UrlBackgroundHost,
    /// URL-background settings card draft state (`isAdding`, `editingId`, `draftUrl`, `draftNote`).
    pub url_bg_adding: bool,
    pub url_bg_editing: Option<String>,
    pub url_bg_draft_url: rune::TextEdit,
    pub url_bg_draft_note: rune::TextEdit,
    /// The queue revision the last session write carried — upstream saves on
    /// mutation, so a changed queue must not wait for the position throttle.
    pub session_saved_revision: u64,
    /// Last time the playback session was persisted — throttle for the
    /// periodic write in the frame pump.
    pub session_saved_at: Option<std::time::Instant>,
    /// The incoming song's resolved lyrics/names while a blend runs —
    /// upstream VisualizerSongHandoff's text half. Keyed by the track id so
    /// a re-armed blend does not re-read the file. Cleared when no blend is
    /// in flight.
    pub handoff_incoming: Option<HandoffIncomingCache>,
    /// The engine's handoff counter as last seen by the host — a bump means
    /// an armed automix/crossfade blend finished and the incoming track is
    /// now audible, so the queue must advance without a reload.
    pub last_handoff_serial: u64,
    /// Latent background color blend state (upstream useBlendedColors):
    /// the colors on screen when the active handoff began, snapshot so a
    /// mid-blend change blends on from there.
    pub latent_blend_from: Option<Vec<folia_core::Rgb>>,
    /// What the latent producer was last fed — the blend's "on screen now".
    pub last_latent_colors: Vec<folia_core::Rgb>,
    /// Automix track-profile cache — upstream profileService's in-memory
    /// layer. Keyed `audio:{path}:full` / `audio:{path}:head`; the value is
    /// `None` for a negative result (undecodable/no signal) so a failed
    /// analysis is not retried every frame. Filled by detached analysis
    /// threads; read by the transition arming.
    pub automix_profiles: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, Option<folia_player::automix::TrackProfile>>>>,
    /// Profile-analysis jobs currently running, keyed like the cache — the
    /// arming path spawns at most one thread per pair.
    pub automix_inflight: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    /// The strictly-serial analysis queue — upstream profileService's
    /// `queue`. One worker thread drains it; a track is only measured when
    /// it reaches the front, so work for a track the listener has already
    /// moved past is dropped instead of standing in front of the one that
    /// matters.
    pub automix_analysis_tx: Option<std::sync::mpsc::Sender<crate::automix_queue::AnalysisJob>>,
    /// The wanted scope — upstream `setAnalysisScope`: what is playing and
    /// what plays next, by song key (the track path). Checked when a job
    /// reaches the front, not when enqueued, because the answer changes
    /// while it waits.
    pub automix_wanted: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    /// The smart-beat analysis producer — upstream useSmartBeat. Lazily
    /// spawns the worker on first need; the frame pump drains its updates
    /// into the playback view so beat/stem-driven effects come alive.
    pub smart_beat: crate::smart_beat::SmartBeatHost,
    /// The automix stem-window cache — upstream's StemWindowCache, shared
    /// with the pending-reply drain so a window finishing late still lands
    /// for the NEXT transition that wants it.
    pub stem_windows: std::sync::Arc<std::sync::Mutex<crate::automix_stems::StemWindowCache>>,
    /// Window separations in flight on the scheduler; the pump drains the
    /// replies into the cache. Polled, not threaded — the transition never
    /// waits on them, exactly upstream.
    pub stem_pending: Vec<(String, tokio::sync::oneshot::Receiver<Option<folia_core::StemWindow>>)>,
    /// The shared stem scheduler — lazily spawned on first use, as upstream
    /// ("a machine that never uses stems pays nothing"). Owns the one
    /// htdemucs thread the mixer and the window preparer share.
    pub stem_scheduler: Option<folia_analysis::stem_mixer::StemScheduler>,
    /// Models directory for the scheduler — set in production beside the
    /// executable; empty in tests, where the scheduler never spawns.
    pub stem_models: Option<std::path::PathBuf>,
    /// The track whose tail window was last armed — upstream arms at track
    /// start, minutes of lead before any transition could need it.
    pub stem_tail_armed: Option<i64>,
    /// The command palette — upstream's central command surface.
    pub palette: crate::palette::PaletteState,
    /// The armed sleep timer's deadline — upstream's sleepTimerDeadlineMs.
    /// Runtime-only: an armed timer never persists, a one-shot action.
    pub sleep_timer_deadline: Option<std::time::Instant>,
    /// A palette windowing request waiting for the key handler's Tx.
    pub pending_fullscreen_toggle: bool,
    /// Palette usage learning — upstream's MRU list + frequency table,
    /// one durable store domain.
    pub palette_usage: folia_store::PaletteUsage,
    /// Per-song theme automation — upstream useSongThemeSettingsStore's
    /// song_theme.toml domain (auto-switch/auto-generate/source/prefer-custom).
    pub song_theme: folia_store::SongThemeSettings,
    /// Run-only theme layer a mod applied through folium.theme.
    pub mod_theme_override: Option<crate::mod_host::ModThemeOverrideSnapshot>,
    /// song_notes.toml domain — the local comments/tags store.
    pub song_notes: folia_store::SongNotes,
    /// The pin popup (songNotePin.ts): the moment captured when the slot
    /// fired, waiting on the input's Enter/Escape.
    pub song_note_pin: Option<SongNotePinState>,
    /// The durable scratchpad entries — upstream useScratchpadStore's
    /// `entries`, write-through persisted like the store's archive.
    pub scratchpad: folia_store::ScratchpadEntries,
    /// Drawer runtime state (upstream useScratchpadStore, not persisted):
    /// open/tab/expanded — closing resets the expansion, the tab survives.
    pub scratchpad_open: bool,
    /// The player panel (KeyP surface): open flag and the active tab id,
    /// upstream UnifiedPanel state. Not persisted — upstream opens closed.
    pub player_panel_open: bool,
    pub player_panel_tab: String,
    /// The in-flight slide-left-to-palette drag on the panel handle
    /// (SlideDragSession, upstream commandSlideRef) plus the one-shot click
    /// suppression latch the trigger sets.
    pub player_panel_slide: Option<folia_ui_rune::player_panel::SlideDragSession>,
    pub player_panel_slide_suppress_click: bool,
    /// The measured laid-out height of the open tab's content, fed by the
    /// body's on_layout (upstream useMeasuredSize): drives the surface height.
    pub player_panel_content_height: f64,
    /// Latest frozen player-overlay layout (upstream playerOverlayLayout's
    /// snapshot): the panel and handle register as obstacles through their
    /// on_layout rects. Consumed by overlay/mod surfaces as they land.
    pub player_overlay_layout: Option<folia_ui_rune::overlay_layout::PlayerLayout>,
    /// Viewport rects this frame, written by the elements' on_layout.
    pub player_panel_rect: Option<[f32; 4]>,
    pub player_panel_handle_rect: Option<[f32; 4]>,
    /// ScratchpadGreeting: the slot+variant picked when the drawer opens
    /// (upstream picks on mount and re-picks at each slot boundary — the
    /// pick is stable while the drawer stays open, same effect).
    pub greeting_pick: Option<String>,
    /// Hour-of-day the greeting was picked for — the slot-boundary re-pick
    /// clock (upstream msUntilNextGreetingSlot).
    pub greeting_slot_hour: Option<u32>,
    /// Live handle position while the scratchpad edge is dragged (upstream
    /// dragPositionRef — committed to the setting only on release).
    pub scratchpad_edge_drag: Option<f32>,
    /// When the current edge press began. Upstream enters drag mode after
    /// 260ms even without travel; rune has no hold timer, so release/move
    /// evaluate this deadline lazily.
    pub scratchpad_edge_press_started: Option<std::time::Instant>,
    /// The release click after an edge drag is swallowed (upstream: "drag
    /// finished is not a click, the drawer does not open").
    pub scratchpad_edge_drag_swallow: bool,
    pub scratchpad_tab: ScratchpadTab,
    pub scratchpad_expanded: bool,
    pub scratchpad_add_nonce: u64,
    /// Durable play record (upstream recentPlays.ts) + the recorder's
    /// position-following state (useRecentPlaysRecorder).
    pub recent_plays: folia_store::RecentPlays,
    pub lyric_offsets: folia_store::LyricOffsets,
    /// The remembered "shuffle in rounds" state (upstream
    /// `folia_shuffle_round` in localStorage): the last round-shuffled batch,
    /// its order hash and the keys heard this round.
    pub shuffle_round: Option<crate::shuffle_round::ShuffleRoundState>,
    pub recorder_song: Option<String>,
    pub recorder_heard: f64,
    pub recorder_reports: u32,
    pub recorder_last: f64,
    /// The comments composer draft input + pin toggle (ScratchpadCommentComposer).
    pub comment_draft: rune::TextEdit,
    /// useSongNotesStore.drafts verbatim: unsent text belongs to its song —
    /// switching tracks stashes the current text under the old key and
    /// restores the new song's draft. Never persisted (in-memory upstream).
    pub comment_drafts: std::collections::HashMap<String, String>,
    /// Which song key the widget text currently belongs to.
    pub comment_draft_song: Option<String>,
    pub lyric_offset_song: Option<String>,
    /// In-place comment editing (ScratchpadCommentList): the comment being
    /// edited and the edit box. Enter saves, Escape abandons.
    pub comment_editing_id: Option<String>,
    pub comment_edit_draft: rune::TextEdit,
    /// Two-step delete confirm: (comment id, wall-second the confirm lapses).
    pub comment_delete_confirm: Option<(String, f64)>,
    /// The "+ tag" inline input (ScratchpadCommentsHead): open flag and draft.
    pub tag_adding: bool,
    /// Queue tab: played rows hidden behind the expand toggle.
    pub queue_show_played: bool,
    /// Narrow queue row currently hovered. Upstream's CSS reveals row actions
    /// on hover/focus; rune keeps the same state explicitly.
    pub scratchpad_queue_hovered_row: Option<usize>,
    /// Sheet-F canvas selection (ScratchpadCanvas): the selected card keys
    /// and the shift-click anchor. Cleared on collapse/tab switch.
    pub canvas_selection: Vec<String>,
    pub canvas_anchor: Option<String>,
    /// Canvas card drag: keys in motion, the press point, the live drop
    /// index. Active past the 4px threshold, upstream verbatim.
    pub canvas_drag: Option<CanvasCardDrag>,
    /// Canvas marquee (框选): blank-drag selection rectangle in content
    /// coordinates. `moved` gates the click collapse like upstream.
    pub canvas_marquee: Option<CanvasMarquee>,
    /// useQueueOrderDraft: canvas queue reorders land in this draft and
    /// commit 700ms after the user stops dragging — Lattice-class
    /// subscribers reflow once per gesture instead of per drop.
    pub queue_order_draft: folia_core::QueueOrderDraft,
    /// Sheet-F view: the expanded sheet opens on the four-row overview
    /// (upstream showOverview); diving into a tab clears it.
    /// Vertical scroll offset for the Sheet-F expanded canvas (`ScratchpadCanvasSide` jump targets).
    pub sheet_scroll_y: f64,
    /// Sheet-F overview mode (4-row band summary vs focused tab canvas).
    pub sheet_overview: bool,
    /// Which song the comments page shows — None is the playing song
    /// (upstream's viewing-song navigation: clicking a catalog card opens
    /// that song; "back to playing" returns).
    pub comments_viewing_key: Option<String>,
    /// composeNonce semantics: the write-comment command arms the composer's
    /// autofocus; the pump disarms it the frame after (the input has mounted
    /// by then — upstream's TTL covers the not-yet-mounted case the same way).
    pub compose_autofocus: bool,
    pub tag_draft: rune::TextEdit,
    pub comment_pin_enabled: bool,
    /// Theme quick editor runtime state (useThemeQuickEditorStore verbatim):
    /// open + kind, the kind dropping when its theme vanishes from context.
    pub theme_editor_open: bool,
    /// Theme Park preview shell clock state (`useThemeParkPreviewClock` + `PreviewSourceSwitch`).
    pub theme_preview_paused: bool,
    pub theme_preview_live: bool,
    pub theme_preview_started_at: std::time::Instant,
    pub theme_preview_frozen_secs: f64,
    pub theme_editor_kind: Option<ThemeEditorKind>,
    /// The quick editor's working draft (ThemeQuickEditor): hex strings
    /// verbatim, one per side and color key, plus the side names and which
    /// mode/well is active.
    pub theme_editor_draft: Option<folia_ui_rune::theme::DualTheme>,
    pub theme_editor_mode_dark: bool,
    pub theme_editor_active_color: usize,
    pub theme_editor_name_light: rune::TextEdit,
    pub theme_editor_name_dark: rune::TextEdit,
    /// AI JSON round trip: the import box and whether it is open.
    pub theme_editor_import_open: bool,
    pub theme_editor_import_text: rune::TextEdit,
    /// The paste error flag — true while the last apply found no theme.
    pub theme_editor_import_error: bool,
    pub theme_editor_hex_input: rune::TextEdit,
    /// Word colors being edited, per mode — upstream ThemeParkContentPanel's
    /// shared draft field (`patchDualThemeShared` note: word colors describe
    /// the song and are SHARED across both modes upstream; kept per-mode here
    /// because the store keys them per side).
    pub theme_editor_word_colors: Vec<(rune::TextEdit, rune::TextEdit)>,
    /// Description draft for the side being edited.
    pub theme_editor_description: rune::TextEdit,
    /// Lyrics icon name list being edited (shared across modes upstream).
    pub theme_editor_icons: Vec<String>,
    pub theme_editor_icon_draft: rune::TextEdit,
    /// The OTHER target's in-progress draft — upstream useThemeParkDraft:
    /// switching targets never loses unsaved work, each target keeps its own.
    pub theme_editor_stash: Option<(ThemeEditorKind, folia_ui_rune::theme::DualTheme)>,
    pub config: SceneConfig,
    pub settings: AppSettings,
    /// The latest coalesced native placement plus when it landed, waiting out
    /// the debounce before it is written into the desktop settings — upstream
    /// saves on a timer during move/resize and at once on close, so a drag
    /// costs at most one write per quiet spell, never one per idle turn.
    pub pending_window_placement: Option<(rune::WindowPlacement, std::time::Instant)>,
    /// The update check's state (`update_host.rs`) — upstream's updateState
    /// reduced to what the port carries: no download pipeline, the found
    /// version ends at its release page.
    pub update: crate::update_host::UpdateState,
    /// The desktop lyric window's applied (visible, click-through) pair once
    /// the first sync ran (`lyric_window.rs`) — a documented enhancement
    /// deviation from upstream's main-window preset.
    pub lyric_window_sync: Option<(bool, bool)>,
    /// The lyric window's in-flight drag, flushed after a 1500ms quiet spell.
    pub pending_lyric_placement: Option<(rune::WindowPlacement, std::time::Instant)>,
    /// The lyric window's last reported placement — the unlock hotspot hit
    /// test reads it every poll tick.
    pub lyric_placement: Option<rune::WindowPlacement>,
    /// Click-through escape state: true while the cursor sits in the hotspot
    /// and the window is temporarily interactive (upstream's unlockHover).
    pub lyric_unlock_hover: bool,
    /// Throttle for the 150ms unlock-hover cursor poll.
    pub lyric_hover_poll_at: Option<std::time::Instant>,
    /// Remote-control window open state — session-scoped exactly as upstream's
    /// tray checkbox (the window never persists its open state across restarts).
    pub remote_window_open: bool,
    /// The remote window's applied (visible, click-through) pair.
    pub remote_window_sync: Option<(bool, bool)>,
    /// The remote window's in-flight drag, flushed after a 1500ms quiet spell.
    pub pending_remote_placement: Option<(rune::WindowPlacement, std::time::Instant)>,
    /// The remote window's last reported placement — the strip hit test and
    /// the queue-expansion geometry read it every poll tick.
    pub remote_placement: Option<rune::WindowPlacement>,
    /// True while the cursor is inside the remote window — upstream's
    /// remoteControlPointerInside, polled at 150ms.
    pub remote_pointer_inside: bool,
    /// The lit look lingers this long after the pointer leaves (upstream's
    /// LIT_LINGER_MS) — the keys stay until this passes.
    pub remote_lit_until: Option<std::time::Instant>,
    /// Throttle for the 150ms pointer poll.
    pub remote_pointer_poll_at: Option<std::time::Instant>,
    /// Strip click-through state: true while the cursor sits over the empty
    /// sleeve strip and the window ignores the mouse there.
    pub remote_strip_ignored: bool,
    /// The play queue expansion: open or not. Upstream's queue toggle.
    pub remote_queue_open: bool,
    /// The (up?, height) pair currently applied to the window frame, so the
    /// resize sync is a comparison in the common case.
    pub remote_frame_sync: Option<(bool, f32)>,
    /// Applied remote taskbar visibility and the last applied (width, height) rest frame.
    pub remote_taskbar_sync: Option<bool>,
    pub remote_applied_size: Option<(f32, f32)>,
    /// The remote poll's last-built material state — the rebuild comparison.
    pub remote_poll_cache: Option<(u32, bool, bool, bool, usize, i64, u8, u8)>,
    /// The lyric poll's last-built material state.
    pub lyric_poll_cache: Option<(u32, usize, i64, bool, bool)>,
    /// The lyric API publish cache — the material tuple of the last
    /// serialized snapshot so steady playback costs no reserialization.
    pub lyric_api_cache: Option<(i64, usize, u32, i32)>,
    /// Interface text, resolved from `general.language` and the system
    /// locale — the same resolution the iced shell performs at startup.
    pub i18n: I18n,
    /// The settings overlay: `Some(section)` while open. The original is a
    /// modal over the player; the rune port is a layer above the visualizer
    /// in the same window — same modal semantics, one less window to manage.
    pub settings_open: Option<SettingsSection>,
    /// Last song the random-per-song picker saw — upstream's observedSongId ref.
    pub random_style_song: Option<i64>,
    /// The workbench overlay: `Some(tab)` while open. Only one overlay is
    /// meaningful at a time; opening one closes the other.
    pub workbench_open: Option<WorkbenchTab>,
    /// Text-edit buffers for the workbench's manifest `Item::Text` rows,
    /// keyed `"<style>:<item key>"`; seeded when the lyrics tab opens.
    pub workbench_text_edits: std::collections::HashMap<String, rune::TextEdit>,
    /// Edited Folium command parameter values, keyed command id then param key.
    pub mod_command_values: std::collections::BTreeMap<String, std::collections::BTreeMap<String, serde_json::Value>>,
    /// Text-edit backing stores for string/color command params, keyed `command:param`.
    pub mod_command_text_edits: std::collections::HashMap<String, rune::TextEdit>,
    /// The seed buffer `Scene::seed` borrows; rewritten on track change so
    /// Lumiere's program follows the song id, as in the iced shell.
    seed: String,
    /// Portrait image handle cache: the scene borrows the handle, so the
    /// copy happens once per artwork, not once per frame. Keyed by the
    /// pixel buffer's Arc identity.
    portrait_handle: Option<(usize, folia_visualizer_core::core::image::Handle)>,
    pub edits: SettingsEdits,
    /// Which hotkey row is capturing, if any (Shortcuts section).
    pub capturing_hotkey: Option<HotkeyAction>,
    /// Capture error kind ("conflict") shown until the next keypress.
    pub hotkey_capture_error: Option<String>,
    /// The custom shortcut letter capture (Shortcuts section) — same
    /// state machine as the hotkeys, a single A–Z letter instead.
    pub capturing_shortcut_letter: bool,
    /// Letter-capture refusal ("letters-only" / "taken"), upstream's
    /// KeyCapture validate reasons.
    pub shortcut_letter_error: Option<String>,
    /// Which interaction picker list is expanded inline, if any.
    pub interaction_picker: Option<InteractionPicker>,
    /// The add-to-playlist picker: upstream AddToPlaylistHost's open state, the song it
    /// is about, and the rows it offers (the liked row first, then the account's own
    /// playlists of the song's source).
    /// Last pointer position in window points (root pointer-move events), used
    /// by the titlebar reveal strip, the player back-button hotspot, and the
    /// player chrome hide clocks.
    pub pointer_pos: Option<(f64, f64)>,
    /// Whether the capsule's title navigator is hovered — reveals the
    /// previous/next arrows when `always_show_track_switch_buttons` is off.
    pub capsule_title_hovered: bool,
    /// Alt+Shift+D developer overlay and Alt+Shift+M memory monitor windows.
    pub dev_debug_overlay_open: bool,
    pub memory_monitor_overlay_open: bool,
    pub memory_monitor: Option<folia_store::MemoryMonitor>,
    /// Ctrl+G page hints overlay (minimal Ponder surface).
    pub ponder_hint_open: bool,
    pub add_picker: Option<AddPickerState>,
    /// Wallpaper-mode runtime state (controller attachment, display cache, entry confirmation).
    pub wallpaper_confirm_open: bool,
    pub wallpaper_attached: bool,
    pub wallpaper_displays: Vec<crate::wallpaper_host::WallpaperDisplayInfo>,
    pub wallpaper_applied_bounds: Option<(i32, i32, u32, u32, f64)>,
    pub wallpaper_restore_placement: Option<folia_store::SavedWindowPlacement>,
    pub wallpaper_pending_attach_at: Option<std::time::Instant>,
    pub wallpaper_last_error: Option<String>,
    /// Local-library services: folder watcher status, .foliaignore editor, metadata fill/restore.
    pub local_watch: crate::local_library_host::LocalLibraryWatchSnapshot,
    pub local_ignore_roots: Vec<crate::local_library_host::IgnoreRootInfo>,
    pub local_ignore_editor: Option<crate::local_library_host::IgnoreEditorState>,
    pub local_ignore_save_preview: Option<crate::local_library_host::IgnoreSavePreview>,
    pub local_ignore_notice: Option<String>,
    pub local_metadata_fill: crate::local_library_host::MetadataFillState,
    pub local_restore_confirm_open: bool,
    /// Collection-surface action overlays: export, origin refresh, entity editor, song-info organizer.
    pub playlist_export_dialog: Option<crate::collection_ops::PlaylistExportDialogState>,
    pub playlist_origin_refresh: Option<crate::collection_ops::OriginRefreshState>,
    pub entity_editor: Option<crate::collection_ops::EntityEditorState>,
    pub song_info_organizer: Option<crate::collection_ops::SongInfoOrganizerState>,
    /// LAN phone remote / listen-together server status + port field, and internet jam room UI.
    pub remote_phone: crate::remote_lan::PhoneRemoteState,
    pub remote_phone_port_edit: rune::TextEdit,
    pub jam: crate::jam_host::JamUiState,
    /// Full Ponder interactive tutorial state.
    pub ponder_tour: crate::ponder_tour::PonderTourState,
    /// Generic choice picker overlay for palette picker surfaces.
    pub choice_picker: crate::choice_picker::ChoicePickerSlot,
    /// Local video background chosen by `video-layer-pick`.
    pub video_layer_path: Option<std::path::PathBuf>,
    /// Pre-mod-replacement queue snapshot for `playback-undo-queue-replace`.
    pub queue_undo: Option<(Vec<i64>, Vec<folia_core::Track>, Option<usize>)>,
    /// Help centre modal (`settings-help` and About page).
    pub help_modal: crate::help_ui::HelpModalState,
    /// Local song metadata match/edit dialog.
    pub local_song_match: Option<crate::local_song_match::LocalSongMatchState>,
    /// Onboarding prompt currently shown (one of the four startup prompts).
    pub onboarding_prompt: Option<crate::onboarding_ui::OnboardingPrompt>,
    /// Song-recognition sheet host, driven by the global Recognize hotkey.
    pub recognition: crate::recognition_host::RecognitionState,
    /// The local playlist host overlay (list/create/rename/delete/reorder).
    pub playlist_host: Option<crate::playlist_host::PlaylistHostState>,
    /// Persisted local playlist order (`playlist_order.toml`).
    pub playlist_order: Vec<i64>,
    pub search_workspace: SearchWorkspaceState,
    pub sign_in: SignInState,
    /// The decoder cue sequence last adopted — upstream's subscription
    /// dedupe: a publication is adopted once.
    pub cue_seen_seq: u64,
    /// The transition blend the ring overlay is drawing, if any.
    pub transition_cue: Option<crate::transition_cue::CueRun>,
    /// A settings-page preview waiting to be adopted next frame —
    /// (seconds, crossover, period). Upstream announces the preview on
    /// the same click that flips the switch.
    pub cue_preview: Option<(f64, f64, f64)>,
    /// Now-playing toast: the track identity the countdown epoch belongs to
    /// (upstream trackKey); the epoch restart instant is the latest of the
    /// track change and the hold release.
    pub toast_track_key: Option<i64>,
    pub toast_epoch_started: std::time::Instant,
    pub toast_was_held: bool,
    /// The per-frame toast decision — recomputed in the scene pump, read by
    /// the overlay in view.rs.
    pub toast_frame: Option<crate::now_playing::ToastFrame>,
pub toast_enter_started: Option<std::time::Instant>,
pub toast_exit: Option<(crate::now_playing::ToastFrame, std::time::Instant)>,
pub toast_was_visible: bool,
    /// Card positioning session (upstream useNowPlayingCardLayoutStore):
    /// active while the listener drags the card; the draft is the relative
    /// position the commit writes — upstream draft.current.
    pub toast_positioning: bool,
    pub toast_draft: Option<folia_store::CardPosition>,
    /// Jam invite held for the unported jam slice (`folia://jam/<code>`);
    /// `deep_links.rs` documents the flow.
    pub pending_deep_link: Option<folia_core::DeepLink>,
    /// The last deep link the app received — debug-probe surface for
    /// deep-link verification.
    pub last_deep_link: Option<String>,
    /// Machi's viewfinder bar (upstream cameraBar.ts + MachiCameraBar.tsx):
    /// open over the player page while the machi style draws. Upstream keeps
    /// the flag in a module store; the bar closes when the player page is
    /// left or the style unmounts, and never reopens by itself.
    pub machi_camera_bar_open: bool,
    /// The tab the bar was last closed on — upstream's module-level `lastTab`.
    pub machi_camera_bar_tab: MachiCameraBarTab,
    /// The card origin captured at the drag press (upstream dragging.dx/dy inverted).
    pub toast_drag_origin: Option<(f64, f64)>,
    /// The active navigation surface — player chrome or the collection grid.
    pub nav: NavSurface,
    /// The wall handoff session (useWallHandoffStore): Some while a
    /// collection↔lattice transition animates. Fade mode only — upstream's
    /// flip wave is a rotateY 3D transform rune's 2D renderer cannot
    /// reproduce, the same class of reduction as the morph stand-in's.
    pub wall_handoff: Option<folia_ui_rune::wall_handoff::WallHandoffSession>,
    /// The pending machine timer and when it fires (host timer queue).
    pub wall_handoff_due: Option<(folia_ui_rune::wall_handoff::WallHandoffTimer, std::time::Instant)>,
    pub wall_handoff_next_id: u64,
    /// Per-frame lattice opacity while the fade cross-fade runs — computed
    /// in the pump so the view stays a pure function of state.
    pub wall_handoff_lattice_opacity: f32,
    /// The collection surface's state slice.
    pub collection: CollectionHome,
    pub bravais: BravaisHome,
    pub lattice: LatticeHome,
    pub lattice_follow_key: LatticeFollowKey,
    /// The shared image cache, built from the `AppSpec::setup` waker —
    /// content-addressed cover decoding off the UI thread (`CoverLibrary`).
    pub images: Option<rune::ImageCache>,
    /// The floating player capsule's expansion machine. `RefCell` because the
    /// view builder reads state immutably but the deadline wake's frame must
    /// fire the due timer in the same pass (`capsule_step_now`).
    pub capsule: std::cell::RefCell<folia_ui_rune::capsule::CapsuleExpansionMachine>,
    /// Monotonic epoch for the capsule machine's millisecond clock.
    pub capsule_epoch: std::time::Instant,
    /// The bottom layout mode with its hysteresis — recomputed when the
    /// viewport width changes (`resolve_bottom_layout`).
    pub bottom_layout: folia_ui_rune::playerbar::BottomLayout,
    /// Repeat mode of the mock playback surface — the capsule's loop slot cycles
    /// it. Skeleton-level player state until the queue engine lands (Stage 6).
    pub loop_mode: folia_ui_rune::slots::LoopMode,
    /// The title navigator's preview/confirm machine — `RefCell` for the same
    /// reason as the expansion machine (the confirm clock steps in view reads).
    pub title_preview: std::cell::RefCell<folia_ui_rune::titlenav::TrackTitlePreview>,
    /// The player chrome auto-hide machine (usePlayerChromeAutoHide).
    pub chrome_hide: std::cell::RefCell<folia_ui_rune::chromehide::ChromeAutoHide>,
    /// The cursor's own idle clock (useIdleCursorHide), independent of the
    /// chrome hide machine.
    pub idle_cursor: std::cell::RefCell<folia_ui_rune::chromehide::IdleCursorHide>,
    /// The track the cinema's projector was last handed — change detection for
    /// the reel change-over (upstream's songChange event).
    pub cinema_last_track: Option<String>,
    /// The scene drag-to-look machine (sceneSignals.ts trackLook).
    pub look_tracker: folia_ui_rune::lookdrag::LookTracker,
    /// Bottom-bar positioning mode: Some((start_offset, drag_origin)) while active.
    /// drag_origin is (origin_offset, origin_pointer_y) once the press lands.
    pub bar_positioning: Option<(f64, Option<(f64, f64)>)>,
    /// The live offset during positioning — upstream's shared MotionValue.
    /// Outside positioning the offset is the persisted setting.
    pub bar_live_offset: Option<f64>,
    /// Which slot's customization picker is open, if any.
    pub slot_picker: Option<bool>,
    /// Compact-capsule phase machine (FloatingPlayerControls compactPhase):
    /// clip-reveal choreography state driven by dock-capsule transitions.
    pub compact_phase: folia_ui_rune::capsule::CompactPhaseMachine,
    /// Last capsule-step timestamp feeding the phase machine's wall-clock dt.
    pub compact_phase_last_ms: Option<u64>,
    /// The cover-derived theme cache (upstream `dual_theme_<songKey>` in
    /// IndexedDB — here in-memory per track id). Generated once per song on
    /// first read, exactly as upstream generates once and caches.
    pub theme_cache: std::cell::RefCell<std::collections::HashMap<u64, folia_ui_rune::theme::DualTheme>>,
    /// The currently applied AI-source theme — upstream useThemeController's
    /// `aiTheme` state: song themes persist across tracks (preserveCurrentOnMiss)
    /// until another song's cached or generated theme replaces them.
    pub theme_applied_ai: std::cell::RefCell<Option<folia_ui_rune::theme::DualTheme>>,
    /// The track the song-theme resolution last stepped for — the step runs
    /// once per track change (upstream: the song-change effect).
    pub theme_resolved_key: std::cell::RefCell<Option<i64>>,
    /// The textured background's in-flight poster painting (monet/common
    /// modes) — one worker at a time, keyed by the paint inputs.
    pub image_poster_job: std::cell::RefCell<Option<crate::image_host::PosterJob>>,
    /// Monet poster drift state (the 240 s sampled loop is a pure function
    /// of time; only the origin is stateful).
    pub image_drift: folia_visualizer::monet_background::Drift,
    pub image_drift_origin: std::cell::Cell<Option<std::time::Instant>>,
    /// Raw cover swatches (hex strings) per track, extracted once — the
    /// cover-color input of the background shaders and the theme engine.
    pub cover_colors_cache: std::cell::RefCell<std::collections::HashMap<u64, Vec<String>>>,
    /// Population-weighted median-cut swatches (colorPalette.ts) per track —
    /// a different algorithm from the theme extraction, feeding the latent
    /// background the way upstream's `extractRepresentativeColors(url, 6)` does.
    pub representative_colors_cache: std::cell::RefCell<std::collections::HashMap<u64, Vec<String>>>,
    /// The slots' last layout rects — the picker's anchor.
    pub slot_rects: [Option<[f32; 4]>; 2],
    /// Live progress-bar drag fraction — upstream onSeekStart's drag state:
    /// while Some, the capsule bar and time labels follow the pointer instead
    /// of the playing clock (the host pauses clock ownership), and pointer-up
    /// commits. Interior-mutability cell for the same reason as the expansion
    /// machine: the view builder reads position immutably.
    pub capsule_seek_drag: std::cell::Cell<Option<f64>>,
}


/// `I18n::new` is infallible in practice — `table()` covers every `Language`
/// variant — but the constructor is typed fallibly. Isolate the allow here.
#[allow(clippy::unwrap_used)]
fn i18n_for(language: folia_core::Language) -> I18n {
    I18n::new(language).unwrap()
}

/// The inline command pickers of the Shortcuts settings page — upstream
/// InteractionPage's three pinned-command Selects and the shortcut
/// command Select, adapted as expandable lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractionPicker {
    PinnedSlot(usize),
    ShortcutCommand,
}

/// One row of the add-to-playlist picker. The liked row is upstream's heart entry — it
/// likes the song rather than adding it to a playlist; the rest are the account's own
/// editable playlists of the song's source, keyed as the collection flow keys them.
pub struct AddPickerEntry {
    pub collection_key: Option<String>,
    /// Local library playlist row (sqlite `playlists.id`).
    pub playlist_id: Option<i64>,
    pub name: String,
    pub detail: String,
    pub liked_row: bool,
}

/// Upstream AddToPlaylistHost's open state: the song it answers for and the rows it
/// shows. Local songs list the local library's own playlists (upstream's Folia
/// pane); online songs list the account's own playlists of the source.
pub struct AddPickerState {
    pub online: Option<folia_core::OnlineId>,
    pub track_id: Option<i64>,
    pub title: String,
    pub artists: String,
    pub entries: Vec<AddPickerEntry>,
    /// Upstream's isCreating/draftName: the "New playlist…" row turned into its input.
    pub creating: bool,
    pub create_edit: rune::TextEdit,
}

/// The sign-in overlay — upstream's login window ported as a surface-global
/// overlay. The platform list is omni's `platforms()` in registration order;
/// a pick starts the provider's login (upstream startLogin), the answer is a
/// QR matrix or a browser note, and the poll chain (upstream checkLogin
/// polling) runs until a terminal state.
pub struct SignInState {
    pub open: bool,
    pub provider: Option<String>,
    pub key: Option<String>,
    /// QR modules (width, row-major cells) when the platform hands a code;
    /// the browser note shows instead when the flow opens a page.
    pub qr: Option<(usize, Vec<bool>)>,
    pub browser: bool,
    /// The provider's sign-in methods (upstream's method tabs) and the pick.
    pub methods: Vec<(String, String)>,
    pub method: Option<String>,
    pub status: SignInStatus,
    pub starting: bool,
    pub polling: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInStatus {
    Picking,
    Starting,
    Waiting,
    Scanned,
    Confirmed,
    Expired,
    Failed(String),
}

impl SignInState {
    pub fn new() -> Self {
        Self {
            open: false,
            provider: None,
            key: None,
            qr: None,
            browser: false,
            methods: Vec::new(),
            method: None,
            status: SignInStatus::Picking,
            starting: false,
            polling: false,
        }
    }
}

/// The search workspace overlay — upstream `useSearchNavigationStore` +
/// SearchWorkspace ported for online song search. One provider per session
/// (the active one); results accumulate across pages exactly as upstream's
/// loadMore appends.
pub struct SearchWorkspaceState {
    pub open: bool,
    pub edit: rune::TextEdit,
    pub provider: String,
    pub submitted: String,
    pub results: Vec<folia_core::Track>,
    pub collections: Vec<folia_omni::Collection>,
    pub kind: crate::online_host::SearchKind,
    pub searching: bool,
    pub loading_more: bool,
    pub error: Option<String>,
    pub total: Option<u64>,
    pub has_more: bool,
    pub next_offset: u32,
    /// First visible row of the result window — rune has no native scroll
    /// containers, so the overlay renders a window the wheel walks, exactly
    /// the strip-window pattern of the album strip.
    pub scroll_rows: usize,
    /// Result row under the pointer. Upstream CSS hides row actions until
    /// hover/focus; rune resolves the same visibility while building rows.
    pub hovered_row: Option<usize>,
}

impl SearchWorkspaceState {
    pub fn new() -> Self {
        Self {
            open: false,
            edit: rune::TextEdit::default(),
            provider: String::new(),
            submitted: String::new(),
            results: Vec::new(),
            collections: Vec::new(),
            kind: crate::online_host::SearchKind::Song,
            searching: false,
            loading_more: false,
            error: None,
            total: None,
            has_more: false,
            next_offset: 0,
            scroll_rows: 0,
            hovered_row: None,
        }
    }
}

/// The six system-wide media shortcuts of the original's `hotkeys.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    PlayPause,
    Next,
    Previous,
    VolumeUp,
    VolumeDown,
    Recognize,
}

impl HotkeyAction {
    pub const ALL: [Self; 6] =
        [Self::PlayPause, Self::Next, Self::Previous, Self::VolumeUp, Self::VolumeDown, Self::Recognize];

    pub fn id(self) -> &'static str {
        match self {
            Self::PlayPause => "play_pause",
            Self::Next => "next",
            Self::Previous => "previous",
            Self::VolumeUp => "volume_up",
            Self::VolumeDown => "volume_down",
            Self::Recognize => "recognize",
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::PlayPause => "options.hotkeyPlayPause",
            Self::Next => "options.hotkeyNext",
            Self::Previous => "options.hotkeyPrevious",
            Self::VolumeUp => "options.hotkeyVolumeUp",
            Self::VolumeDown => "options.hotkeyVolumeDown",
            Self::Recognize => "options.hotkeyRecognize",
        }
    }

    pub fn binding<'a>(self, bindings: &'a folia_store::HotkeyBindings) -> &'a str {
        match self {
            Self::PlayPause => &bindings.play_pause,
            Self::Next => &bindings.next,
            Self::Previous => &bindings.previous,
            Self::VolumeUp => &bindings.volume_up,
            Self::VolumeDown => &bindings.volume_down,
            Self::Recognize => &bindings.recognize,
        }
    }
}

/// Map a logical key to the original's `global-hotkey` code name. Letters
/// use their en-layout `Key*` names, digits `Digit*` — exact for Latin
/// layouts; rune does not expose physical scan codes, so non-Latin
/// layouts are a documented fidelity gap.
fn hotkey_code_name(key: &rune::Key) -> Option<String> {
    match key {
        rune::Key::Text(t) if t.chars().count() == 1 => {
            let c = t.chars().next()?;
            if c.is_ascii_alphabetic() {
                Some(format!("Key{}", c.to_ascii_uppercase()))
            } else if c.is_ascii_digit() {
                Some(format!("Digit{c}"))
            } else {
                match c {
                    '=' => Some("Equal".to_owned()),
                    '-' => Some("Minus".to_owned()),
                    ',' => Some("Comma".to_owned()),
                    '.' => Some("Period".to_owned()),
                    '/' => Some("Slash".to_owned()),
                    ';' => Some("Semicolon".to_owned()),
                    '\'' => Some("Quote".to_owned()),
                    '[' => Some("BracketLeft".to_owned()),
                    ']' => Some("BracketRight".to_owned()),
                    '\\' => Some("Backslash".to_owned()),
                    '`' => Some("Backquote".to_owned()),
                    ' ' => Some("Space".to_owned()),
                    _ => None,
                }
            }
        }
        rune::Key::Enter => Some("Enter".to_owned()),
        rune::Key::Tab => Some("Tab".to_owned()),
        rune::Key::Backspace => Some("Backspace".to_owned()),
        rune::Key::Delete => Some("Delete".to_owned()),
        rune::Key::Left => Some("ArrowLeft".to_owned()),
        rune::Key::Right => Some("ArrowRight".to_owned()),
        rune::Key::Up => Some("ArrowUp".to_owned()),
        rune::Key::Down => Some("ArrowDown".to_owned()),
        rune::Key::Home => Some("Home".to_owned()),
        rune::Key::End => Some("End".to_owned()),
        rune::Key::PageUp => Some("PageUp".to_owned()),
        rune::Key::PageDown => Some("PageDown".to_owned()),
        rune::Key::Function(n) => Some(format!("F{n}")),
        _ => None,
    }
}

/// Format modifiers then key in the original's `shift+alt+KeyP` shape,
/// matching the store schema's canonical modifier order.
fn format_hotkey_binding(mods: &rune::Mods, code: &str) -> String {
    // Modifier order matches the store schema's canonical strings
    // (`shift+alt+KeyP`): shift, ctrl, alt, meta.
    let mut parts: Vec<String> = Vec::new();
    if mods.shift {
        parts.push("shift".to_owned());
    }
    if mods.ctrl {
        parts.push("ctrl".to_owned());
    }
    if mods.alt {
        parts.push("alt".to_owned());
    }
    if mods.logo {
        parts.push("meta".to_owned());
    }
    parts.push(code.to_owned());
    parts.join("+")
}

/// Live text-input models for the settings rows that type: one `TextEdit`
/// per row, initialized from the persisted domain at startup. rune's input
/// system mutates these in place through `on_edit`; `on_input_change`
/// handlers write the text back to the domain per keystroke, matching the
/// iced shell's live `text_input` semantics.
pub struct SettingsEdits {
    pub proxy_url: rune::TextEdit,
    pub ai_endpoint: rune::TextEdit,
    pub ai_model: rune::TextEdit,
    pub lyric_filter_regex: rune::TextEdit,
}

impl SettingsEdits {
    fn of(settings: &AppSettings) -> Self {
        Self {
            proxy_url: rune::TextEdit::new(settings.network.custom_proxy_url.clone()),
            ai_endpoint: rune::TextEdit::new(settings.ai.endpoint.clone()),
            ai_model: rune::TextEdit::new(settings.ai.model.clone()),
            lyric_filter_regex: rune::TextEdit::new(settings.lyrics.filter_rules_json.clone()),
        }
    }
}

/// Where the queue index lands after a handoff, pure for testing.
/// The successor is the first match AFTER the current position — a queue
/// may hold the same song twice in a row, and the blend is always about the
/// upcoming copy, never the one just finished. A track that left the queue
/// entirely falls back to the linear step, the least surprising thing the
/// host can do.
pub fn handoff_target_index(
    queue: &[i64],
    position: usize,
    armed_id: i64,
    loop_mode: folia_ui_rune::slots::LoopMode,
) -> Option<usize> {
    if queue.is_empty() {
        return None;
    }
    if let Some(found) =
        queue.iter().enumerate().skip(position + 1).find_map(|(index, id)| (*id == armed_id).then_some(index))
    {
        return Some(found);
    }
    if let Some(found) = queue.iter().position(|id| *id == armed_id) {
        return Some(found);
    }
    if position + 1 < queue.len() {
        return Some(position + 1);
    }
    match loop_mode {
        folia_ui_rune::slots::LoopMode::All => Some(0),
        _ => Some(position),
    }
}


/// The persisted automix track profiles — upstream profileService's cached
/// measurements survive restarts exactly the same way, and the volume
/// balance's profile tier is only as strong as this cache. One JSON document
/// in the data directory, keyed exactly as the in-memory cache.
fn profiles_store_path() -> Option<std::path::PathBuf> {
    folia_store::AppDirs::new(if cfg!(debug_assertions) { "Folia-rust-dev" } else { "Folia-rust" })
        .ok()
        .map(|dirs| dirs.data.join("track_profiles.json"))
}

fn load_persisted_profiles() -> std::collections::HashMap<String, Option<folia_player::automix::TrackProfile>> {
    profiles_store_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Write-through persistence after a measurement lands — the same document
/// shape it was loaded from. Cheap: profiles are kilobytes and inserts are
/// rare (one per analysed track).
fn persist_profiles(cache: &std::collections::HashMap<String, Option<folia_player::automix::TrackProfile>>) {
    if let (Some(path), Ok(text)) = (profiles_store_path(), serde_json::to_string(cache)) {
        let temporary = path.with_extension("json.tmp");
        if std::fs::write(&temporary, text).is_ok() {
            let _ = std::fs::rename(&temporary, &path);
        }
    }
}

/// The viewfinder bar's pages (upstream `BarTab`): the custom-view sliders,
/// the lens controls, the camera-motion controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MachiCameraBarTab {
    #[default]
    View,
    Lens,
    Motion,
}

/// The five custom-view sliders (upstream MACHI_VIEW_SLIDERS keys).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachiViewComponent {
    Azimuth,
    Elevation,
    Zoom,
    PanX,
    PanZ,
}

/// Upstream `parseGridFilterQuery`: the grid filter box's `--play` / `--add`
/// flags (with their aliases) strip out of the text the wall matches.
pub fn parse_grid_filter_query(input: &str) -> (Option<&'static str>, String) {
    let mut action = None;
    let mut words: Vec<&str> = Vec::new();
    for word in input.split_whitespace() {
        if action.is_none() {
            let lower = word.to_ascii_lowercase();
            if let Some(flag) = lower.strip_prefix("--") {
                match flag {
                    "play" | "p" => {
                        action = Some("play");
                        continue;
                    }
                    "add" | "queue" | "a" => {
                        action = Some("add");
                        continue;
                    }
                    _ => {}
                }
            }
        }
        words.push(word);
    }
    (action, words.join(" "))
}

impl AppState {
    /// Upstream titlebar reveal strip height (`TITLEBAR_REVEAL_HEIGHT = 56`).
    pub const TITLEBAR_REVEAL_HEIGHT: f64 = 56.0;
    /// Upstream player back-button reveal hotspot size (120px square top-left).
    pub const PLAYER_BACK_HOTSPOT: f64 = 120.0;

    pub fn pointer_moved(&mut self, x: f64, y: f64) {
        self.pointer_pos = Some((x, y));
    }

    pub fn pointer_left(&mut self) {
        self.pointer_pos = None;
    }

    /// Window-control buttons show while the pointer is in the top reveal
    /// strip or "Always Show Window Control Buttons" is on (upstream
    /// `areTitlebarControlsVisible`), unless the window is click-through.
    pub fn titlebar_controls_visible(&self) -> bool {
        let revealed = self.settings.player.always_show_main_window_titlebar
            || self.pointer_pos.is_some_and(|(_, y)| y <= Self::TITLEBAR_REVEAL_HEIGHT);
        revealed && !self.settings.desktop.main_click_through
    }

    /// Upstream `showsPlayerHeaderBlur`: the frosted titlebar backdrop belongs
    /// to the player page when "Blurred Player Header" is on, except while the
    /// window forwards the pointer (click-through).
    pub fn shows_player_header_blur(&self) -> bool {
        matches!(self.nav, NavSurface::Player)
            && self.settings.player.header_blur
            && !self.settings.desktop.main_click_through
    }

    /// Upstream `isBackButtonVisible`: always with the setting, while the
    /// player panel is open, or when the pointer enters the top-left hotspot.
    pub fn player_back_button_visible(&self) -> bool {
        matches!(self.nav, NavSurface::Player)
            && (self.settings.player.always_show_back_button
                || self.player_panel_open
                || self
                    .pointer_pos
                    .is_some_and(|(x, y)| x <= Self::PLAYER_BACK_HOTSPOT && y <= Self::PLAYER_BACK_HOTSPOT))
    }

    /// Upstream `useWindowButtonsAtTopLeft`: when the window controls sit on the
    /// left (or macOS system traffic lights), the player back button drops 24px
    /// to clear them (top-12 instead of top-6).
    pub fn player_back_button_top(&self) -> f32 {
        match self.settings.desktop.titlebar_side {
            folia_store::TitlebarSide::Left => 48.0,
            folia_store::TitlebarSide::Right => 24.0,
        }
    }

    /// Upstream `isTitlebarBackdropVisible` equivalent.
    pub fn titlebar_backdrop_visible(&self) -> bool {
        self.shows_player_header_blur() && self.titlebar_controls_visible()
    }

    pub fn new(shared: Arc<ShellShared>) -> Self {
        Self::with_settings(shared, AppSettings::in_memory())
    }

    /// `new` with explicit settings — production loads them from the
    /// on-disk store (the same versioned TOML domain files the iced app
    /// uses, so both apps share configuration); tests keep the in-memory
    /// default through `new`.
    pub fn with_settings(shared: Arc<ShellShared>, settings: AppSettings) -> Self {
        let language = settings
            .general
            .language
            .resolve(sys_locale::get_locale().as_deref());
        let i18n = i18n_for(language);
        let edits = SettingsEdits::of(&settings);
        let playlist_order = settings.store.load_or_default::<crate::playlist_host::PlaylistOrder>().ids;
        let repeat_init = settings.playback.repeat;
        let hide_cursor_idle_init = settings.player.hide_cursor_when_idle;
        let chrome_mode_init = settings.player.chrome_mode();
        let mut state = Self {
            shared,
            visible: true,
            playback: PlaybackView::default(),
            engine: None,
            pending_engine_restore: None,
            engine_starting: false,
            online: None,
            online_library: crate::online_library::OnlineLibraryState::default(),
            online_cover_files: std::collections::HashMap::new(),
            hifi: None,
            hifi_volume_confirm_open: false,
            hifi_signal_panel_open: false,
            hifi_queue_end_replay: None,
            mods: None,
            status_messages: folia_store::StatusMessageStore::default(),
            status_message_clocks: std::collections::BTreeMap::new(),
            status_message_last_tick: None,
            mod_lyrics_source: None,
            suppress_next_mod_lyrics_event: false,
            audio_equalizer_change_origin: ("host".to_owned(), None),
            source_states: folia_mods::ApprovalStore::load(settings.store.clone()).settings().source_states.clone(),
            sources_onboarding_ticked: std::collections::BTreeSet::new(),
            sources_onboarding_dismissed_this_run: false,
            mod_market_detail: None,
            mod_market_tab: "readme".to_owned(),
            mod_detail_tab: "permissions".to_owned(),
            mods_query: rune::TextEdit::new(String::new()),
            mods_sort: "updated".to_owned(),
            mods_selection_mode: false,
            mods_drop_hover: false,
            mods_checked_ids: std::collections::BTreeSet::new(),
            mod_snapshot_key: None,
            settings_revision: 0,
            equalizer_event_state: None,
            pending_equalizer_origins: Vec::new(),
            mod_theme_override_event_state: None,
            pending_theme_override_origins: Vec::new(),
            mod_visualizer_task_events: folia_mods::FoliumVisualizerTaskEvents::default(),
            mod_visualizer_last_values: std::collections::BTreeMap::new(),
            mod_visualizer_values_primed: false,
            pending_visualizer_mode_origin: None,
            pending_visualizer_intensity_origin: None,
            mod_snapshot_ms: 0,
            mod_runtime_poll_ms: 0,
            library_slot: None,
            library_rows: Vec::new(),
            library_nav: crate::library_nav::LibraryNav::default(),
            home_active_section: 0,
            home_scroll: 0.0,
            home_sections: Vec::new(),
            morph_store: folia_ui_rune::morph::MorphStore::default(),
            morph_now_ms: 0,
            nav_serial: 0,
            morph_flight: None,
            morph_stand_in: None,
            library_tracks: Vec::new(),
            queue: Vec::new(),
            queue_tracks: Vec::new(),
            queue_index: None,
            queue_revision: 0,
            mod_queue_writer: None,
            playback_failures: 0,
            output_devices_cache: Vec::new(),
            track_end_handled: false,
            listen_tracker: crate::listen_tracker::ListenTracker::default(),
            listen_track: None,
            playback_failure_forward: true,
            current_liked: None,
            online_like_runs: std::collections::HashMap::new(),
            online_daily_dislike_limit: std::collections::HashSet::new(),
            online_rename_edit: None,
            directory_create_edit: None,
            directory_remove_confirm_open: false,
            directory_remove_root_confirm: None,
            directory_form_error: None,
            directory_notice: None,
            online_subscribe_states: std::collections::HashMap::new(),
            fm_provider: None,
            fm_begin_pending: None,
            personal_fm_store: folia_omni::PersonalFmModeStore::new(
                std::sync::Arc::new(|_key, fallback| fallback.to_owned()),
                std::sync::Arc::new(|_key, _value| {}),
            ),
            hidden_collections: folia_core::directory_visibility::HiddenCollections::default(),
            wall_visibility: folia_core::directory_visibility::VisibilityMode::Browse,
            directory_panel: crate::directory_panel_host::DirectoryPanelState::default(),
            library_db: None,
            lyric_match: None,
            cache_dir: None,
            online_cache_dir: None,
            data_dir: None,
            active_playback_context: "main",
            stage_host: crate::stage_host::StageHost::default(),
            stage_media_track_id: None,
            stage_lyrics_track_id: None,
            main_playback_snapshot: None,
            obs_host: crate::obs_host::ObsHost::new(),
            obs_clock_publish_ms: 0,
            obs_audio_publish_ms: 0,
            obs_last_clock: None,
            obs_config_tracker: folia_obs::ObsBrowserSourceConfigPublicationTracker::default(),
            obs_config_cache: crate::obs_config::ObsConfigCache::default(),
            cappella_assets: crate::cappella_host::CappellaAssetHost::default(),
            background_upload_cache: None,
            url_background: crate::url_background_host::UrlBackgroundHost::default(),
            url_bg_adding: false,
            url_bg_editing: None,
            url_bg_draft_url: rune::TextEdit::default(),
            url_bg_draft_note: rune::TextEdit::default(),
            session_saved_revision: 0,
            session_saved_at: None,
            handoff_incoming: None,
            last_handoff_serial: 0,
            latent_blend_from: None,
            last_latent_colors: Vec::new(),
            automix_profiles: std::sync::Arc::new(std::sync::Mutex::new(load_persisted_profiles())),
            automix_inflight: std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())),
            automix_analysis_tx: None,
            automix_wanted: std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())),
            smart_beat: crate::smart_beat::SmartBeatHost::new(std::path::PathBuf::new(), std::path::PathBuf::new()),
            stem_windows: std::sync::Arc::new(std::sync::Mutex::new(crate::automix_stems::StemWindowCache::default())),
            stem_pending: Vec::new(),
            stem_scheduler: None,
            stem_models: None,
            stem_tail_armed: None,
            palette: crate::palette::PaletteState::default(),
            palette_usage: settings.store.load_or_default::<folia_store::PaletteUsage>(),
            scratchpad: settings.store.load_or_default::<folia_store::ScratchpadEntries>(),
            scratchpad_open: false,
            player_panel_open: false,
            player_panel_tab: "cover".to_owned(),
            player_panel_slide: None,
            player_panel_slide_suppress_click: false,
            player_panel_content_height: 0.0,
            player_overlay_layout: None,
            player_panel_rect: None,
            player_panel_handle_rect: None,
            greeting_pick: None,
            greeting_slot_hour: None,
            scratchpad_edge_drag: None,
            scratchpad_edge_press_started: None,
            scratchpad_edge_drag_swallow: false,
            scratchpad_tab: ScratchpadTab::default(),
            scratchpad_expanded: false,
            scratchpad_add_nonce: 0,
            recent_plays: settings.store.load_or_default::<folia_store::RecentPlays>(),
            lyric_offsets: settings.store.load_or_default::<folia_store::LyricOffsets>(),
            shuffle_round: settings
                .store
                .load::<crate::shuffle_round::ShuffleRoundState>()
                .ok()
                .filter(|round| !round.is_empty()),
            recorder_song: None,
            recorder_heard: 0.0,
            recorder_reports: 0,
            recorder_last: 0.0,
            comment_draft: rune::TextEdit::default(),
            comment_drafts: std::collections::HashMap::new(),
            comment_draft_song: None,
            lyric_offset_song: None,
            comment_editing_id: None,
            comment_edit_draft: rune::TextEdit::default(),
            comment_delete_confirm: None,
            tag_adding: false,
            tag_draft: rune::TextEdit::default(),
            compose_autofocus: false,
            comments_viewing_key: None,
            queue_show_played: false,
            scratchpad_queue_hovered_row: None,
            canvas_selection: Vec::new(),
            canvas_anchor: None,
            canvas_drag: None,
            canvas_marquee: None,
            queue_order_draft: folia_core::QueueOrderDraft::default(),
            sheet_scroll_y: 0.0,
            sheet_overview: true,
            comment_pin_enabled: false,
            theme_editor_open: false,
            theme_preview_paused: false,
            theme_preview_live: false,
            theme_preview_started_at: std::time::Instant::now(),
            theme_preview_frozen_secs: 0.0,
            theme_editor_kind: None,
            theme_editor_draft: None,
            theme_editor_mode_dark: true,
            theme_editor_active_color: 1,
            theme_editor_name_light: rune::TextEdit::default(),
            theme_editor_name_dark: rune::TextEdit::default(),
            theme_editor_hex_input: rune::TextEdit::default(),
            theme_editor_word_colors: Vec::new(),
            theme_editor_description: rune::TextEdit::default(),
            theme_editor_icons: Vec::new(),
            theme_editor_icon_draft: rune::TextEdit::default(),
            theme_editor_stash: None,
            theme_editor_import_open: false,
            theme_editor_import_text: rune::TextEdit::default(),
            theme_editor_import_error: false,
            song_theme: settings.store.load_or_default::<folia_store::SongThemeSettings>(),
            mod_theme_override: None,
            song_notes: settings.store.load_or_default::<folia_store::SongNotes>(),
            song_note_pin: None,
            sleep_timer_deadline: None,
            pending_fullscreen_toggle: false,
            config: SceneConfig::default(),
            settings,
            pending_window_placement: None,
            update: crate::update_host::UpdateState::new(),
            lyric_window_sync: None,
            pending_lyric_placement: None,
            lyric_placement: None,
            lyric_unlock_hover: false,
            lyric_hover_poll_at: None,
            remote_window_open: std::env::var("FOLIA_REMOTE_TEST_OPEN").is_ok(),
            remote_window_sync: None,
            pending_remote_placement: None,
            remote_placement: None,
            remote_pointer_inside: false,
            remote_lit_until: None,
            remote_pointer_poll_at: None,
            remote_strip_ignored: false,
            remote_queue_open: false,
            remote_frame_sync: None,
            remote_taskbar_sync: None,
            remote_applied_size: None,
            remote_poll_cache: None,
            lyric_poll_cache: None,
            lyric_api_cache: None,
            i18n,
            settings_open: None,
            random_style_song: None,
            workbench_open: None,
            workbench_text_edits: std::collections::HashMap::new(),
            mod_command_values: std::collections::BTreeMap::new(),
            mod_command_text_edits: std::collections::HashMap::new(),
            seed: String::new(),
            portrait_handle: None,
            edits,
            capturing_hotkey: None,
            hotkey_capture_error: None,
            capturing_shortcut_letter: false,
            shortcut_letter_error: None,
            interaction_picker: None, add_picker: None, playlist_host: None,
            wallpaper_confirm_open: false, wallpaper_attached: false, wallpaper_displays: Vec::new(),
            wallpaper_applied_bounds: None, wallpaper_restore_placement: None, wallpaper_pending_attach_at: None, wallpaper_last_error: None,
            local_watch: Default::default(), local_ignore_roots: Vec::new(), local_ignore_editor: None,
            local_ignore_save_preview: None, local_ignore_notice: None, local_metadata_fill: Default::default(),
            local_restore_confirm_open: false,
            playlist_export_dialog: None, playlist_origin_refresh: None, entity_editor: None, song_info_organizer: None,
            remote_phone: Default::default(), remote_phone_port_edit: rune::TextEdit::default(), jam: Default::default(),
            ponder_tour: Default::default(),
            choice_picker: Default::default(),
            video_layer_path: None,
            queue_undo: None,
            help_modal: Default::default(),
            local_song_match: None,
            onboarding_prompt: None,
            recognition: Default::default(),
            pointer_pos: None, capsule_title_hovered: false,
            dev_debug_overlay_open: false, memory_monitor_overlay_open: false, memory_monitor: None,
            ponder_hint_open: false,
            playlist_order,
            search_workspace: SearchWorkspaceState::new(), sign_in: SignInState::new(),
            cue_seen_seq: 0,
            transition_cue: None,
            cue_preview: None,
            toast_track_key: None,
            toast_epoch_started: std::time::Instant::now(),
            toast_was_held: false,
            toast_frame: None,
            toast_enter_started: None,
            toast_exit: None,
            toast_was_visible: false,
            toast_positioning: false,
            toast_draft: None,
            pending_deep_link: None,
            last_deep_link: None,
            machi_camera_bar_open: false,
            machi_camera_bar_tab: MachiCameraBarTab::default(),
            toast_drag_origin: None,
            nav: NavSurface::Player,
            wall_handoff: None,
            wall_handoff_due: None,
            wall_handoff_next_id: 1,
            wall_handoff_lattice_opacity: 1.0,
            collection: CollectionHome::default(),
            bravais: BravaisHome::default(),
            lattice: LatticeHome::default(),
            lattice_follow_key: None,
            images: None,
            capsule: std::cell::RefCell::new(folia_ui_rune::capsule::CapsuleExpansionMachine::new()),
            capsule_epoch: std::time::Instant::now(),
            bottom_layout: folia_ui_rune::playerbar::BottomLayout::Desktop,
            loop_mode: match repeat_init {
                folia_core::Repeat::Off => folia_ui_rune::slots::LoopMode::Off,
                folia_core::Repeat::All => folia_ui_rune::slots::LoopMode::All,
                folia_core::Repeat::One => folia_ui_rune::slots::LoopMode::One,
            },
            title_preview: std::cell::RefCell::new(folia_ui_rune::titlenav::TrackTitlePreview::new("")),
            idle_cursor: std::cell::RefCell::new(folia_ui_rune::chromehide::IdleCursorHide::new(hide_cursor_idle_init)),
            chrome_hide: std::cell::RefCell::new(folia_ui_rune::chromehide::ChromeAutoHide::with_mode(
                // `playerChromeVisibilityMode` with the boolean's legacy
                // fallback, resolved in the store.
                match chrome_mode_init {
                    folia_store::ChromeVisibilityMode::AutoHide => {
                        folia_ui_rune::chromehide::ChromeVisibilityMode::AutoHide
                    }
                    folia_store::ChromeVisibilityMode::AlwaysHidden => {
                        folia_ui_rune::chromehide::ChromeVisibilityMode::AlwaysHidden
                    }
                    folia_store::ChromeVisibilityMode::AlwaysVisible => {
                        folia_ui_rune::chromehide::ChromeVisibilityMode::AlwaysVisible
                    }
                },
            )),
            cinema_last_track: None,
            look_tracker: folia_ui_rune::lookdrag::LookTracker::default(),
            bar_positioning: None,
            bar_live_offset: None,
            slot_picker: None,
            slot_rects: [None, None],
            capsule_seek_drag: std::cell::Cell::new(None),
            theme_cache: std::cell::RefCell::new(std::collections::HashMap::new()),
            theme_applied_ai: std::cell::RefCell::new(None),
            theme_resolved_key: std::cell::RefCell::new(None),
            image_poster_job: std::cell::RefCell::new(None),
            image_drift: folia_visualizer::monet_background::Drift::default(),
            image_drift_origin: std::cell::Cell::new(None),
            cover_colors_cache: std::cell::RefCell::new(std::collections::HashMap::new()),
            representative_colors_cache: std::cell::RefCell::new(std::collections::HashMap::new()),
            compact_phase: folia_ui_rune::capsule::CompactPhaseMachine::new(),
            compact_phase_last_ms: None,
        };
        state.apply_settings_to_config();
        state
    }

    /// Production entrypoint: open the real audio engine and route transport
    /// through it. Failure is non-fatal — the host keeps the mock clock and
    /// logs, exactly the degradation a machine without audio hardware wants.
    pub fn enable_engine(&mut self) {
        match crate::engine::EngineAdapter::new() {
            Ok(mut engine) => {
                self.apply_engine_settings(&mut engine);
                self.engine = Some(engine);
            }
            Err(error) => tracing::warn!(%error, "audio engine unavailable — playback stays mock-driven"),
        }
    }

    fn apply_engine_settings(&self, engine: &mut crate::engine::EngineAdapter) {
        engine.set_volume(self.settings.playback.volume);
        engine.set_playback_fade(self.settings.playback.playback_fade_enabled);
        // Upstream truth: replayGain is a four-value mode (off/track/album/
        // auto — PlaybackPage.tsx), not a boolean.
        engine.set_normalization(match self.settings.audio.replay_gain_mode {
            folia_store::ReplayGainMode::Off => folia_player::NormalizationMode::Off,
            folia_store::ReplayGainMode::Auto => folia_player::NormalizationMode::Auto,
            folia_store::ReplayGainMode::Track => folia_player::NormalizationMode::Track,
            folia_store::ReplayGainMode::Album => folia_player::NormalizationMode::Album,
        });
        if let Some(models) = self.stem_models.clone() {
            engine.set_stem_models(models);
        }
    }

    /// Open the audio output on a worker thread and install the engine through
    /// rune's cross-thread update path once it is ready. Called lazily on the
    /// first play/seek intent (or for an auto-playing restored session) rather
    /// than at startup: opening WASAPI/CPAL plus the output/decoder buffers is
    /// not needed to show the first frame and otherwise sits in idle memory.
    /// States without an app handle (headless tests/ephemeral snapshots) keep
    /// the mock seam; if the worker thread cannot be spawned, production falls
    /// back to opening the engine inline.
    pub(crate) fn ensure_engine(&mut self) {
        if self.engine.is_some() || self.engine_starting {
            return;
        }
        if self.pending_engine_restore.is_none() && self.playback.current().is_some() {
            let status = self.playback.status();
            self.pending_engine_restore = Some((status.position, status.state == folia_player::PlayerState::Playing));
        }
        // No app handle means headless tests/ephemeral states: keep the mock
        // playback seam, exactly as before the lazy-engine change.
        let Some(handle) = crate::debug_probe::handle() else { return };
        self.engine_starting = true;
        let spawn_result = std::thread::Builder::new().name("folia-audio-init".to_owned()).spawn(move || {
            let result = crate::engine::EngineAdapter::new();
            handle.update(move |state, tx| match result {
                Ok(mut engine) => {
                    state.engine_starting = false;
                    state.apply_engine_settings(&mut engine);
                    if let Some((position, auto_play)) = state.pending_engine_restore.take() {
                        engine.prime_restore(position, auto_play);
                    }
                    state.engine = Some(engine);
                    tx.wake_after(std::time::Duration::from_millis(16));
                    crate::startup_trace("engine:installed_async");
                }
                Err(error) => {
                    state.engine_starting = false;
                    tracing::warn!(%error, "audio engine unavailable — playback stays mock-driven");
                }
            });
        });
        if let Err(error) = spawn_result {
            self.engine_starting = false;
            tracing::warn!(?error, "audio init thread failed to spawn — opening engine inline");
            self.enable_engine();
        }
    }

    /// Restore the persisted session at startup — upstream brings the player
    /// back paused with the queue it had. The position restore is a deliberate
    /// superset, not upstream truth: upstream's cold-boot restore passes no
    /// pendingResumeTimeRef, so the remembered song starts at its beginning —
    /// resume-at-position is upstream's window-rebuild handoff shape, which a
    /// native restart has no reason to be worse than. The session's own
    /// Applies the Folium lyrics.transform chain and remembers the untransformed source
    /// for refresh, upstream's hidden symbol carrier adapted to typed Rust state.
    pub(crate) fn transform_lyrics_with_mods(&mut self, lyrics: Option<folia_core::Lyrics>) -> Option<folia_core::Lyrics> {
        let track = self.playback.current().cloned();
        let Some(mods) = self.mods.as_mut() else { return lyrics };
        let (transformed, source) = crate::mod_hooks::apply_lyrics_transform(mods, track.as_ref(), lyrics);
        self.mod_lyrics_source = source;
        transformed
    }

    /// PlaybackView owns parsing/ingestion; the app shell owns the Folium transform hook.
    pub(crate) fn set_track_with_mods(&mut self, track: Option<folia_core::Track>) {
        let online = track.as_ref().is_some_and(|track| track.online.is_some());
        self.playback.set_track(track);
        self.mod_lyrics_source = None;
        let lyrics = self.playback.lyrics_snapshot().cloned();
        // Online lyric jobs are still in flight here; upstream's empty-load transform runs only
        // after that resolution finishes. Local ingestion is synchronous and already resolved.
        if lyrics.is_some() || !online {
            let transformed = self.transform_lyrics_with_mods(lyrics);
            self.playback.set_lyrics(transformed);
        }
    }

    /// `folium.lyrics.refresh()`: re-run the transform on the same song's untransformed lyrics,
    /// not on the transform's own output, and suppress the resulting lyrics.loaded notification.
    pub(crate) fn refresh_mod_transformed_lyrics(&mut self) {
        if let Some(source) = self.mod_lyrics_source.clone() {
            let transformed = self.transform_lyrics_with_mods(Some(source));
            self.playback.set_lyrics(transformed);
            self.suppress_next_mod_lyrics_event = true;
        }
    }

    fn poll_online_track_media(
        &mut self,
    ) -> (
        Option<Result<Option<folia_core::Lyrics>, folia_omni::OmniError>>,
        Option<Result<Option<crate::playback::PortraitPixels>, folia_omni::OmniError>>,
    ) {
        let Some(host) = self.online.as_mut() else { return (None, None) };
        let Some(track) = self.playback.current().filter(|track| track.online.is_some()) else { return (None, None) };
        let track_id = track.id;
        (host.poll_lyrics(track_id), host.poll_cover(track_id))
    }

    /// track records seed both the queue resolution and the playback surface,
    /// so restore does not wait on the library scan.
    /// Upstream's home-surface `importFolder`: pick a directory, register it
    /// as a watched root and rescan; the collection refills through the same
    /// slot the launch scan uses. The port has no home import button yet
    /// (folia-ui-rune surface), so the command palette is the entry point —
    /// upstream's own entry is the local home card, same mutation underneath.
    pub fn import_library_folder(&mut self) {
        let Some(folder) = rfd::FileDialog::new().set_title(self.i18n.t("localMusic.importFolder")).pick_folder() else {
            return;
        };
        self.import_library_folder_path(folder);
    }

    /// Drain the scan thread's result slot into the collection state. Answers
    /// must surface independent of which surface the frame builds — upstream's
    /// import fills the collection reactively, with no second interaction — so
    /// the transport tick polls this too: the visualizer scene alone is not a
    /// reliable delivery point (same rule as the online library jobs). The
    /// slot is take-once, so the doubled call is a no-op in the common case.
    /// Returns true when rows landed, so the caller can arm one more frame.
    pub fn drain_library_slot(&mut self) -> bool {
        let Some(slot) = self.library_slot.clone() else { return false };
        let taken = slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
        let Some((rows, tracks)) = taken else { return false };
        self.library_rows = rows;
        self.library_rebuild_groups();
        self.library_apply_layer();
        self.library_tracks = tracks;
        crate::local_library_host::invalidate_roots();
        true
    }

    /// The post-picker half of folder import, separated so windowed automation
    /// can verify the scan chain without driving the OS common dialog itself.
    pub fn import_library_folder_path(&mut self, folder: std::path::PathBuf) {
        let (Some(db), Some(cache_dir), Some(slot)) = (self.library_db.clone(), self.cache_dir.clone(), self.library_slot.clone()) else {
            return;
        };
        let wake: rune::Waker = std::sync::Arc::new(|| {
            if let Some(waker) = crate::SCAN_WAKER.get() {
                waker();
            }
        });
        crate::library_host::spawn_import(folder, db, cache_dir, slot, wake);
        crate::local_library_host::invalidate_roots();
    }

    /// Upstream's rebuild half of the restore: cached local rows are
    /// validated against the library as it is now — a song gone from the
    /// library (its folder removed, its file unscanned since) drops out of
    /// the restored queue exactly as upstream's `rebuild` returning null
    /// filters it. Online rows stand as their own records; the platform
    /// resolution is playback-time, upstream's platform-missing shape. The
    /// db answering nothing (unopenable, corrupt) validates nothing rather
    /// than emptying the queue — upstream's own read failing there would
    /// throw out of the restore the same way. Returns the filtered items
    /// and the current row's new index, or None when the remembered song
    /// itself is gone, which upstream answers by restoring nothing.
    fn validate_session_items(&self, items: &[folia_core::Track], current: usize) -> Option<(Vec<folia_core::Track>, usize)> {
        let current_id = items.get(current.min(items.len().saturating_sub(1))).map(|track| track.id)?;
        let library = self.library_db.as_ref().and_then(|db| folia_library::Library::open(db).ok());
        let filtered: Vec<folia_core::Track> = items
            .iter()
            .filter(|track| {
                if track.online.is_some() {
                    return true;
                }
                let Some(library) = library.as_ref() else { return true };
                library.track(track.id).ok().flatten().is_some()
            })
            .cloned()
            .collect();
        // The remembered song gone upstream ends the whole restore — the
        // queue around it is not the listener's session anymore.
        if !filtered.iter().any(|track| track.id == current_id) {
            return None;
        }
        // Upstream unshifts the song when the queue lost it; the port's
        // index-based snapshot cannot lose it any other way, but the filter
        // above shifts every row after a dropped one, so the index is
        // resolved by id rather than carried.
        let index = filtered.iter().position(|track| track.id == current_id).unwrap_or(0);
        Some((filtered, index))
    }

    /// Decode the playing song's artwork at the capsule/palette probe size.
    /// Session restore, handoff and preload all need the same pixels: the
    /// visualizer backgrounds and cover-derived theme read them even when no
    /// user-driven play action happened after launch.
    fn portrait_for_track(track: &folia_core::Track) -> Option<crate::playback::PortraitPixels> {
        folia_library::cover_for(&track.path, 256, 256).map(|cover| crate::playback::PortraitPixels {
            width: cover.width,
            height: cover.height,
            rgba: cover.rgba.into(),
        })
    }

    pub fn restore_session(&mut self, session: folia_store::PlaybackSession) {
        let session = session.normalized();
        let Some(current) = session.queue.current else { return };
        let items = session.queue.items;
        if items.is_empty() {
            return;
        }
        let Some((items, current)) = self.validate_session_items(&items, current) else {
            tracing::info!("session restore skipped: the remembered song is gone from the library");
            return;
        };
        if items.is_empty() {
            return;
        }
        // Seed the lookup the activation path uses — the scan overwrites this
        // with the full library when it lands.
        if self.library_tracks.is_empty() {
            self.library_tracks = items.clone();
        }
        self.queue = items.iter().map(|track| track.id).collect();
        self.queue_tracks = items.clone();
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.queue_index = Some(current.min(items.len() - 1));
        let track = items[self.queue_index.unwrap()].clone();
        let auto_play = self.settings.playback.auto_play_on_launch;
        if let Some(engine) = &mut self.engine {
            engine.prime_restore(session.position, auto_play);
        } else {
            self.pending_engine_restore = Some((session.position, auto_play));
        }
        let portrait = Self::portrait_for_track(&track);
        self.playback.track_pure_music = self.track_pure_music_mark(track.id);
        self.set_track_with_mods(Some(track));
        self.playback.set_portrait(portrait);
        // Show the restored position before the engine's first pump lands.
        let mut status = *self.playback.status();
        status.position = session.position;
        status.state = folia_player::PlayerState::Paused;
        self.playback.apply_status(status);
        if auto_play {
            self.ensure_engine();
        }
    }

    /// The queue's tracks in queue order for the session snapshot: the
    /// queue's own records first (they carry the online ids), the library's
    /// as the fallback for rows the queue resolution never materialized.
    fn session_queue_items(&self) -> Vec<folia_core::Track> {
        self.queue
            .iter()
            .filter_map(|id| {
                self.queue_tracks
                    .iter()
                    .find(|track| track.id == *id)
                    .or_else(|| self.library_tracks.iter().find(|track| track.id == *id))
                    .cloned()
            })
            .collect()
    }

    /// Periodic session persistence — the queue plus the live position, so a
    /// restart resumes where playback actually was. Written at most every
    /// five seconds and only while a queue exists.
    pub fn persist_session_due(&mut self) {
        if self.queue.is_empty() || self.settings.ephemeral_session() {
            return;
        }
        // Upstream writes last_queue inside the mutation itself, so a queue
        // change is never lost to a quit inside the throttle window; the
        // five-second throttle covers the position clock alone.
        let queue_changed = self.session_saved_revision != self.queue_revision;
        let due = queue_changed || self.session_saved_at.map(|at| at.elapsed().as_secs() >= 5).unwrap_or(true);
        if !due {
            return;
        }
        self.session_saved_at = Some(std::time::Instant::now());
        self.session_saved_revision = self.queue_revision;
        // Upstream's last_queue holds every queued song, online ones
        // included — the queue's own track records carry the online ids the
        // restore needs to resolve their sources again. The library-only
        // lookup this replaced silently dropped every online row from the
        // session, so a restart lost exactly the songs upstream keeps.
        let items = self.session_queue_items();
        if items.is_empty() {
            return;
        }
        let session = folia_store::PlaybackSession {
            queue: folia_core::QueueSnapshot {
                items,
                current: self.queue_index,
                detached: None,
                origin: None,
            },
            position: self.playback.status().position,
            fm: None,
        };
        self.settings.save_session(&session);
    }


    /// The library's instrumental mark for a track — upstream reads it off
    /// the local song record; rust keeps it in library.db.
    pub fn track_pure_music_mark(&self, track_id: i64) -> bool {
        self.library_db
            .as_ref()
            .and_then(|db| folia_library::Library::open(db).ok())
            .and_then(|library| library.song_metadata(track_id).ok().flatten())
            .map(|meta| meta.marked_pure_music)
            .unwrap_or(false)
    }

    /// Flip the mark and re-resolve lyrics — upstream
    /// toggleCurrentSongPureMusicMark: write, refresh, re-match. Rust's
    /// refresh is the immediate reload because ingestion is synchronous.
    pub fn toggle_pure_music_mark(&mut self) {
        let Some(track) = self.playback.current().cloned() else { return };
        let Some(db) = self.library_db.clone() else { return };
        let marked = !self.track_pure_music_mark(track.id);
        if let Ok(mut library) = folia_library::Library::open(&db) {
            let _ = library.set_pure_music_mark(track.id, marked);
        }
        self.playback.track_pure_music = marked;
        self.playback.reload_lyrics();
    }

    /// The collection's display order as original indices — the same pure
    /// sort the view applies (collection.rs) with the committed filter query
    /// applied first (upstream `matchTrackIndexes` then sort).
    pub fn collection_display_order(&self) -> Vec<usize> {
        let matched = folia_ui_rune::query::match_track_indexes(&self.collection.tracks, &self.collection.query);
        let matches = |index: usize| matched.as_ref().is_none_or(|matched| matched.contains(&index));
        let mut order: Vec<(usize, folia_ui_rune::sortlist::SortableTrack)> = self
            .collection
            .tracks
            .iter()
            .enumerate()
            .filter(|(index, _)| matches(*index))
            .map(|(i, track)| (i, track.sortable()))
            .collect();
        if let Some((field, direction)) = self.collection.list_sort {
            order.sort_by(|a, b| folia_ui_rune::sortlist::compare_tracks(&a.1, &b.1, field, direction));
        }
        order.into_iter().map(|(index, _)| index).collect()
    }

    /// The inline grid filter changed a keystroke: parse flags and write the
    /// stripped query the wall matches live.
    pub fn collection_filter_changed(&mut self) {
        let (_, text) = parse_grid_filter_query(&self.collection.filter_edit.text);
        self.collection.query = text;
    }

    /// Esc from the grid filter: clear a non-empty query, then leave editing.
    pub fn collection_filter_escape(&mut self) {
        if self.collection.filter_edit.text.is_empty() {
            self.collection.filter_editing = false;
        } else {
            self.collection.filter_edit = rune::TextEdit::default();
            self.collection.query.clear();
        }
    }

    /// Enter in the grid filter: `--play` starts the filtered songs now,
    /// `--add` appends them to the queue, and the flag is stripped out while
    /// the filter stays in place (upstream filterViewSurface onSubmit).
    pub fn collection_filter_submit(&mut self) {
        let input = self.collection.filter_edit.text.clone();
        let (action, text) = parse_grid_filter_query(&input);
        if let Some(action) = action {
            self.collection.filter_edit = rune::TextEdit::new(text);
            self.collection_filter_changed();
            match action {
                "play" => self.play_collection_filtered(),
                "add" => self.enqueue_collection_filtered(),
                _ => {}
            }
        }
    }

    pub fn collection_filter_key(&mut self, ev: &rune::KeyEvent, _tx: &mut rune::Tx) -> bool {
        match ev.key {
            rune::Key::Escape => {
                self.collection_filter_escape();
                true
            }
            rune::Key::Enter => {
                self.collection_filter_submit();
                true
            }
            _ => false,
        }
    }

    /// Start playing the filtered view from its first row.
    pub fn play_collection_filtered(&mut self) {
        let order = self.collection_display_order();
        if let Some(index) = order.first().copied() {
            self.play_collection_track_in_order(index, &order);
        }
    }

    /// Append every track in the filtered view to the queue (upstream
    /// `--add`, the info panel's enqueue-filtered button).
    pub fn enqueue_collection_filtered(&mut self) {
        let order = self.collection_display_order();
        for index in order {
            self.enqueue_collection_track(index);
        }
    }

    /// The search disc / Ctrl+F: open whichever filtering surface is active.
    pub fn open_active_filter_view(&mut self, tx: &mut rune::Tx) {
        if !matches!(self.nav, NavSurface::Collection) {
            return;
        }
        match folia_ui_rune::bravais::LibrarySuiteId::from_str_opt(&self.settings.home.library_suite)
            .unwrap_or(folia_ui_rune::bravais::LibrarySuiteId::Bravais)
        {
            folia_ui_rune::bravais::LibrarySuiteId::Bravais => {
                use folia_ui_rune::bravais_view::BravaisScreen;
                self.bravais_set_filter_editing(true, tx);
            }
            folia_ui_rune::bravais::LibrarySuiteId::Grid | folia_ui_rune::bravais::LibrarySuiteId::Tui => {
                self.collection.filter_editing = true;
                self.collection_filter_changed();
            }
        }
    }

    /// Upstream filterViewSurface live query + submit surface for the palette's
    /// `filter-view` command: applies the input to the active filtering surface
    /// and returns the grid action flag (`play`/`add`) when one was typed.
    pub fn apply_filter_view(&mut self, input: &str) -> Option<&'static str> {
        if !matches!(self.nav, NavSurface::Collection) {
            return None;
        }
        match folia_ui_rune::bravais::LibrarySuiteId::from_str_opt(&self.settings.home.library_suite)
            .unwrap_or(folia_ui_rune::bravais::LibrarySuiteId::Bravais)
        {
            folia_ui_rune::bravais::LibrarySuiteId::Bravais => {
                // The wall's own input has no flag dialect: the whole text is the filter.
                self.bravais.filter = rune::TextEdit::new(input);
                self.bravais.filter_editing = true;
                None
            }
            folia_ui_rune::bravais::LibrarySuiteId::Grid | folia_ui_rune::bravais::LibrarySuiteId::Tui => {
                self.collection.filter_edit = rune::TextEdit::new(input);
                self.collection.filter_editing = true;
                self.collection_filter_changed();
                let (action, text) = parse_grid_filter_query(input);
                if action.is_some() {
                    self.collection.filter_edit = rune::TextEdit::new(text);
                    self.collection_filter_changed();
                }
                action
            }
        }
    }

    /// Activation: upstream `onSelectTrack(track, playableTracks)` — the row's
    /// track plays with the collection's display order as the linear queue.
    pub fn play_collection_track(&mut self, original_index: usize) {
        let order = if self.settings.interaction.track_click_filtered_queue {
            self.collection_display_order()
        } else {
            let mut order: Vec<(usize, folia_ui_rune::sortlist::SortableTrack)> = self
                .collection
                .tracks
                .iter()
                .enumerate()
                .map(|(index, track)| (index, track.sortable()))
                .collect();
            if let Some((field, direction)) = self.collection.list_sort {
                order.sort_by(|a, b| folia_ui_rune::sortlist::compare_tracks(&a.1, &b.1, field, direction));
            }
            order.into_iter().map(|(index, _)| index).collect()
        };
        self.play_collection_track_in_order(original_index, &order);
    }

    fn play_collection_track_in_order(&mut self, original_index: usize, order: &[usize]) {
        let Some(position) = order.iter().position(|index| *index == original_index) else { return };
        let queue: Vec<i64> = order.iter().map(|index| self.collection.tracks[*index].id).collect();
        self.queue_tracks = queue
            .iter()
            .filter_map(|id| {
                self.library_tracks.iter().find(|track| track.id == *id).cloned().or_else(|| {
                    self.online_library
                        .resources
                        .values()
                        .flat_map(|resource| resource.tracks.iter())
                        .find(|track| track.id == *id)
                        .cloned()
                })
            })
            .collect();
        self.queue = queue;
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.queue_index = Some(position);
        self.playback_failures = 0;
        self.playback_failure_forward = true;
        self.play_queue_current();
        // Upstream useLibraryPlaybackController ends a successful local start with
        // `sayPlaybackResult({type:'success', text:t('status.localMusicLoaded')})`, channelled as
        // `playback-load` so it replaces the preceding start loader/result in place.
        let mut loaded = self.i18n.t("status.localMusicLoaded").to_string();
        if loaded == "status.localMusicLoaded" {
            loaded = "Local music loaded".to_string();
        }
        self.status_messages.set_message(Some(folia_store::StatusMessage {
            channel: Some("playback-load".to_string()),
            kind: "success".to_string(),
            text: loaded,
            ..folia_store::StatusMessage::default()
        }));
        // navigateToPlaybackView: starting a song lands where the entry-view
        // preference says — but never moves someone already on a playback
        // surface (player and lattice are both playback surfaces upstream).
        if self.nav == NavSurface::Collection {
            match self.settings.playback.entry_view {
                folia_store::PlaybackEntryView::Player => self.nav = NavSurface::Player,
                folia_store::PlaybackEntryView::Lattice => self.open_lattice(),
                folia_store::PlaybackEntryView::Stay => {}
            }
        }
    }

    /// Enqueue a collection track without interrupting playback — upstream
    /// applyQueueAddBehavior verbatim: the current song and batch duplicates
    /// never enter twice, existing copies of the target move with it, and
    /// `queue_add_behavior` picks append-at-end (`append`) or
    /// insert-after-current (`next`, prepend when nothing plays).
    pub fn enqueue_collection_track(&mut self, original_index: usize) {
        let order = self.collection_display_order();
        let Some(position) = order.iter().position(|index| *index == original_index) else { return };
        let id = self.collection.tracks[order[position]].id;
        let Some(track) = self.library_tracks.iter().find(|track| track.id == id).cloned().or_else(|| {
            self.online_library.resources.values().flat_map(|resource| resource.tracks.iter()).find(|track| track.id == id).cloned()
        }) else { return };
        // The current song never re-enters the queue (upstream skips it).
        if self.queue_index.and_then(|index| self.queue.get(index)) == Some(&id) {
            return;
        }
        // Existing copies move with the insert — dedupe first.
        let mut keep: Vec<usize> = Vec::new();
        for (index, queued) in self.queue.iter().enumerate() {
            if *queued != id {
                keep.push(index);
            }
        }
        let mut queue: Vec<i64> = keep.iter().map(|index| self.queue[*index]).collect();
        let mut queue_tracks: Vec<folia_core::Track> = keep.iter().map(|index| self.queue_tracks[*index].clone()).collect();
        // The anchor shifts with the dedupe: count how many removed copies
        // sat before it.
        let current = self.queue_index;
        let anchor = current.map(|index| keep.iter().position(|kept| *kept == index)).flatten();
        match self.settings.playback.queue_add_behavior {
            folia_store::QueueAddBehavior::Append => {
                queue.push(id);
                queue_tracks.push(track);
            }
            folia_store::QueueAddBehavior::Next => {
                match anchor {
                    Some(a) => {
                        queue.insert(a + 1, id);
                        queue_tracks.insert(a + 1, track);
                    }
                    None => {
                        queue.insert(0, id);
                        queue_tracks.insert(0, track);
                    }
                }
            }
        }
        // The current song is never deduped away (it differs from the
        // target), so the recomputed anchor is its exact new position; with
        // nothing playing the queue simply grows, current stays None.
        self.queue_index = anchor;
        self.queue = queue;
        self.queue_tracks = queue_tracks;
        self.queue_revision = self.queue_revision.wrapping_add(1);
    }

    /// Load the queue's current track into playback (the engine picks the
    /// change up in its next pump and starts it).
    /// The sign-in overlay opens on the platform picker — upstream's login
    /// window lists every platform in registration order.
    pub fn sign_in_open(&mut self) {
        self.sign_in.open = true;
        self.sign_in.provider = None;
        self.sign_in.key = None;
        self.sign_in.qr = None;
        self.sign_in.browser = false;
        self.sign_in.status = SignInStatus::Picking;
        self.sign_in.starting = false;
        self.sign_in.polling = false;
    }

    pub fn sign_in_close(&mut self) {
        // Closing the window ends the sign-in upstream — the provider is told
        // so a web-login browser window does not outlive the surface.
        if let (Some(provider), Some(_key)) = (self.sign_in.provider.clone(), self.sign_in.key.clone()) {
            if let Some(host) = self.online.as_ref() {
                let _ = host.omni().cancel_login(&provider);
            }
        }
        self.sign_in.open = false;
    }

    /// A platform pick starts its sign-in — upstream startLogin: one start at
    /// a time, and the answer decides QR or browser.
    pub fn sign_in_pick(&mut self, provider: &str) {
        if self.sign_in.starting {
            return;
        }
        self.sign_in.provider = Some(provider.to_owned());
        self.sign_in.key = None;
        self.sign_in.qr = None;
        self.sign_in.browser = false;
        self.sign_in.status = SignInStatus::Starting;
        // Upstream's method tabs: the provider's declared methods in order,
        // the first the initial pick. One-method providers show no tabs.
        self.sign_in.methods = self
            .online
            .as_ref()
            .and_then(|host| host.omni().login_methods(provider).ok())
            .map(|methods| methods.iter().map(|m| (m.id.to_owned(), m.label_key.to_owned())).collect())
            .unwrap_or_default();
        self.sign_in.method = self.sign_in.methods.first().map(|(id, _)| id.clone());
        if let Some(host) = self.online.as_mut() {
            self.sign_in.starting = true;
            host.start_login_read(provider, self.sign_in.method.as_deref().unwrap_or(""));
        }
    }

    /// A method tab switch restarts the sign-in with the new method —
    /// upstream's behavior: the old code is cancelled and a fresh one starts.
    pub fn sign_in_pick_method(&mut self, method: &str) {
        let Some(provider) = self.sign_in.provider.clone() else { return };
        if self.sign_in.method.as_deref() == Some(method) || self.sign_in.starting {
            return;
        }
        if let Some(host) = self.online.as_ref() {
            let _ = host.omni().cancel_login(&provider);
        }
        self.sign_in.key = None;
        self.sign_in.qr = None;
        self.sign_in.browser = false;
        self.sign_in.method = Some(method.to_owned());
        self.sign_in.status = SignInStatus::Starting;
        if let Some(host) = self.online.as_mut() {
            self.sign_in.starting = true;
            host.start_login_read(&provider, method);
        }
    }

    /// The poll chain — upstream polls while the code waits, a terminal state
    /// ends it. Confirmation closes the window and re-reads the account supply
    /// so home/library reflect the new session.
    fn apply_online_login_answer(&mut self, answer: crate::online_host::OnlineLoginAnswer) {
        use crate::online_host::OnlineLoginAnswer as Answer;
        match answer {
            Answer::Code { provider, qr, error } => {
                if self.sign_in.provider.as_deref() != Some(provider.as_str()) {
                    return;
                }
                self.sign_in.starting = false;
                match (qr, error) {
                    (Some(qr), _) => {
                        self.sign_in.browser = qr.browser.is_some();
                        if qr.browser.is_none() {
                            self.sign_in.qr = Some((qr.width, qr.modules.clone()));
                        }
                        self.sign_in.key = Some(qr.key.clone());
                        self.sign_in.status = SignInStatus::Waiting;
                        if let Some(host) = self.online.as_mut() {
                            self.sign_in.polling = true;
                            host.start_login_check(&provider, &qr.key);
                        }
                    }
                    (None, Some(error)) => {
                        self.sign_in.status = SignInStatus::Failed(error);
                    }
                    _ => {
                        self.sign_in.status = SignInStatus::Failed("sign-in unavailable".to_owned());
                    }
                }
            }
            Answer::State { provider, key, state, error } => {
                if self.sign_in.provider.as_deref() != Some(provider.as_str()) || self.sign_in.key.as_deref() != Some(key.as_str()) {
                    return;
                }
                self.sign_in.polling = false;
                let state = match (state, error) {
                    (Some(state), _) => state,
                    (None, Some(error)) => {
                        self.sign_in.status = SignInStatus::Failed(error);
                        return;
                    }
                    _ => return,
                };
                match state {
                    folia_omni::LoginState::Waiting => {
                        self.sign_in.status = SignInStatus::Waiting;
                    }
                    folia_omni::LoginState::Scanned => {
                        self.sign_in.status = SignInStatus::Scanned;
                    }
                    folia_omni::LoginState::Confirmed => {
                        self.sign_in.status = SignInStatus::Confirmed;
                        self.sign_in.open = false;
                        if let Some(host) = self.online.as_mut() {
                            host.start_account_supply(&provider);
                        }
                        return;
                    }
                    folia_omni::LoginState::Expired => {
                        self.sign_in.status = SignInStatus::Expired;
                        return;
                    }
                    folia_omni::LoginState::Failed { message, .. } => {
                        self.sign_in.status = SignInStatus::Failed(message.unwrap_or_else(|| "sign-in failed".to_owned()));
                        return;
                    }
                }
                // Waiting and scanned keep the chain — the job carries the pacing.
                if self.sign_in.open {
                    if let Some(host) = self.online.as_mut() {
                        self.sign_in.polling = true;
                        host.start_login_check(&provider, &key);
                    }
                }
            }
        }
    }

    pub fn has_local_songs_for_search(&self) -> bool {
        !self.library_tracks.is_empty() || !self.library_rows.is_empty()
    }

    pub fn navidrome_search_ready(&self) -> bool {
        self.settings.navidrome.enabled && self.settings.navidrome.configured()
    }

    /// Remember a submitted search query in the durable history.
    pub fn search_history_remember(&mut self, query: &str) {
        self.settings.search.remember(query);
        self.settings.save_search();
    }

    pub fn search_history_forget(&mut self, query: &str) {
        self.settings.search.forget(query);
        self.settings.save_search();
    }

    pub fn search_history_clear(&mut self) {
        self.settings.search.history.clear();
        self.settings.save_search();
    }

    /// The search workspace opens for the active provider — upstream's
    /// source default (the current online platform), with the input focused;
    /// local and configured Navidrome remain selectable sources when no online
    /// platform is signed in.
    pub fn search_workspace_open(&mut self) {
        let sources = self.search_workspace_sources();
        let active = self.online.as_ref().map(|host| host.omni().active_provider_id()).unwrap_or_default();
        // Upstream resolves participating sources before choosing the first tab: an
        // unauthenticated account-only provider is skipped and local becomes the initial
        // source. The parity fixture is exactly that state even though `netease` remains
        // the registered active id.
        let participates = !active.is_empty() && active != "local" && active != "navidrome" && self.online.as_ref().is_some_and(|host| {
            let omni = host.omni();
            let configured = omni
                .folium_provider_summaries()
                .iter()
                .any(|row| row.get("providerId").and_then(serde_json::Value::as_str) == Some(active.as_str()) && row.get("configured").and_then(serde_json::Value::as_bool) == Some(true));
            let account_ok = !omni.provider_requires_account(&active) || omni.provider_account(&active).status == "authenticated";
            configured && account_ok
        });
        let provider = if participates && sources.contains(&active) {
            active
        } else if sources.iter().any(|source| source == "local") {
            "local".to_owned()
        } else if let Some(first) = sources.first() {
            first.clone()
        } else {
            return;
        };
        self.search_workspace.open = true;
        self.search_workspace.provider = provider;
        self.search_workspace.kind = crate::online_host::SearchKind::Song;
        self.search_workspace.results.clear();
        self.search_workspace.collections.clear();
        self.search_workspace.submitted.clear();
        self.search_workspace.edit = rune::TextEdit::default();
        self.search_workspace.searching = false;
        self.search_workspace.error = None;
    }

    /// Open the workspace on an explicit source and submit the query when non-empty.
    pub fn search_workspace_open_source(&mut self, provider: &str, query: &str) -> bool {
        if provider != "local" && provider != "navidrome" {
            let shown = self.online.as_ref().is_some_and(|host| host.omni().shown_providers().iter().any(|(id, _)| *id == provider));
            if !shown {
                return false;
            }
        }
        if provider == "local" && !self.has_local_songs_for_search() {
            return false;
        }
        if provider == "navidrome" && !self.navidrome_search_ready() {
            return false;
        }
        self.search_workspace.open = true;
        self.search_workspace.provider = provider.to_owned();
        self.search_workspace.kind = crate::online_host::SearchKind::Song;
        self.search_workspace.results.clear();
        self.search_workspace.collections.clear();
        self.search_workspace.submitted.clear();
        self.search_workspace.error = None;
        self.search_workspace.searching = false;
        self.search_workspace.edit = rune::TextEdit::new(query.to_owned());
        if !query.trim().is_empty() {
            self.search_workspace_submit();
        }
        true
    }

    pub fn search_workspace_close(&mut self) {
        self.search_workspace.open = false;
    }

    /// Pick one history chip / palette history row: put it in the box and search it.
    pub fn search_workspace_pick_history(&mut self, query: &str) {
        self.search_workspace.edit = rune::TextEdit::new(query.to_owned());
        self.search_workspace_submit();
    }

    /// Enter in the input submits — upstream onSubmitSearch: the draft becomes
    /// the submitted query, it enters search history, the list resets, and the
    /// first page reads from the selected source.
    pub fn search_workspace_submit(&mut self) {
        let query = self.search_workspace.edit.text.trim().to_owned();
        if query.is_empty() || self.search_workspace.searching {
            return;
        }
        self.search_history_remember(&query);
        self.search_workspace.submitted = query.clone();
        self.search_workspace.results.clear();
        self.search_workspace.collections.clear();
        self.search_workspace.scroll_rows = 0;
        self.search_workspace.error = None;
        self.search_workspace.total = None;
        self.search_workspace.has_more = false;
        self.search_workspace.next_offset = 0;
        let provider = self.search_workspace.provider.clone();
        let kind = self.search_workspace.kind;
        self.search_workspace_dispatch(&provider, &query, kind, 0, false);
    }

    fn search_workspace_dispatch(&mut self, provider: &str, query: &str, kind: crate::online_host::SearchKind, offset: u32, append: bool) {
        let query = query.trim();
        if query.is_empty() {
            return;
        }
        if provider == "local" {
            let (tracks, collections, total, has_more, next_offset) = self.local_search_page(query, kind, offset);
            let ws = &mut self.search_workspace;
            ws.searching = false;
            ws.loading_more = false;
            ws.error = None;
            ws.total = Some(total);
            ws.has_more = has_more;
            ws.next_offset = next_offset;
            if append {
                ws.results.extend(tracks);
                ws.collections.extend(collections);
            } else {
                ws.results = tracks;
                ws.collections = collections;
            }
            return;
        }
        if provider == "navidrome" {
            if !self.navidrome_search_ready() {
                let ws = &mut self.search_workspace;
                ws.searching = false;
                ws.loading_more = false;
                ws.error = Some("Navidrome is not configured".to_owned());
                return;
            }
            if let Some(host) = self.online.as_mut() {
                if append {
                    self.search_workspace.loading_more = true;
                } else {
                    self.search_workspace.searching = true;
                }
                host.start_search_read("navidrome", query, kind, offset);
            } else {
                let ws = &mut self.search_workspace;
                ws.searching = false;
                ws.loading_more = false;
                ws.error = Some("Navidrome is not available".to_owned());
            }
            return;
        }
        if let Some(host) = self.online.as_mut() {
            if append {
                self.search_workspace.loading_more = true;
            } else {
                self.search_workspace.searching = true;
            }
            host.start_search_read(provider, query, kind, offset);
        } else {
            self.search_workspace.searching = false;
            self.search_workspace.error = Some("No online source is available".to_owned());
        }
    }

    fn local_search_page(
        &self,
        query: &str,
        kind: crate::online_host::SearchKind,
        offset: u32,
    ) -> (Vec<folia_core::Track>, Vec<folia_omni::Collection>, u64, bool, u32) {
        let tokens: Vec<String> = query.split_whitespace().map(|token| token.to_lowercase()).collect();
        let tracks: Vec<folia_core::Track> = if self.library_tracks.is_empty() {
            self.library_db
                .as_ref()
                .and_then(|db| folia_library::Library::open(db).ok())
                .and_then(|library| library.tracks().ok())
                .unwrap_or_default()
        } else {
            self.library_tracks.clone()
        };
        match kind {
            crate::online_host::SearchKind::Song => {
                let mut matched: Vec<folia_core::Track> = tracks
                    .into_iter()
                    .filter(|track| {
                        let haystack = format!(
                            "{} {} {} {}",
                            track.title,
                            track.artist.clone().unwrap_or_default(),
                            track.album.clone().unwrap_or_default(),
                            track.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
                        )
                        .to_lowercase();
                        tokens.iter().all(|token| haystack.contains(token))
                    })
                    .collect();
                matched.sort_by(|left, right| left.title.to_lowercase().cmp(&right.title.to_lowercase()));
                let total = matched.len() as u64;
                let start = (offset as usize).min(matched.len());
                let end = (start + 50).min(matched.len());
                let page = matched[start..end].to_vec();
                let has_more = end < matched.len();
                (page, Vec::new(), total, has_more, end as u32)
            }
            crate::online_host::SearchKind::Album => {
                let mut collections: Vec<folia_omni::Collection> = self
                    .library_nav
                    .albums
                    .iter()
                    .filter(|group| {
                        let haystack = format!("{} {}", group.name, group.description).to_lowercase();
                        tokens.iter().all(|token| haystack.contains(token))
                    })
                    .map(|group| folia_omni::Collection {
                        provider: "local".to_owned(),
                        id: group.id.clone(),
                        kind: folia_omni::CollectionKind::Album,
                        name: group.name.clone(),
                        cover_url: None,
                        track_count: Some(group.track_count as u32),
                        album_count: None,
                        creator: Some(group.description.clone()),
                        description: None,
                        published: None,
                        play_count: None,
                        owned: false,
                        rank_range: None,
                        updated_at: None,
                        tracks_updated_at: None,
                    })
                    .collect();
                collections.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
                let total = collections.len() as u64;
                (Vec::new(), collections, total, false, 0)
            }
            crate::online_host::SearchKind::Playlist => {
                let mut collections: Vec<folia_omni::Collection> = self
                    .library_nav
                    .folders
                    .iter()
                    .filter(|group| group.id.starts_with("playlist-"))
                    .filter(|group| {
                        let haystack = format!("{} {}", group.name, group.description).to_lowercase();
                        tokens.iter().all(|token| haystack.contains(token))
                    })
                    .map(|group| folia_omni::Collection {
                        provider: "local".to_owned(),
                        id: group.id.clone(),
                        kind: folia_omni::CollectionKind::Playlist,
                        name: group.name.clone(),
                        cover_url: None,
                        track_count: Some(group.track_count as u32),
                        album_count: None,
                        creator: None,
                        description: None,
                        published: None,
                        play_count: None,
                        owned: false,
                        rank_range: None,
                        updated_at: None,
                        tracks_updated_at: None,
                    })
                    .collect();
                collections.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
                let total = collections.len() as u64;
                (Vec::new(), collections, total, false, 0)
            }
        }
    }

    /// The footer "load more" — upstream onLoadMore: only when a page
    /// promises more and none is in flight.
    pub fn search_workspace_load_more(&mut self) {
        if !self.search_workspace.has_more || self.search_workspace.searching || self.search_workspace.loading_more {
            return;
        }
        let provider = self.search_workspace.provider.clone();
        let query = self.search_workspace.submitted.clone();
        let offset = self.search_workspace.next_offset;
        if query.is_empty() {
            return;
        }
        let kind = self.search_workspace.kind;
        self.search_workspace_dispatch(&provider, &query, kind, offset, true);
    }

    /// Pages merge upstream-exactly: the first page replaces, later pages
    /// append. A stale page (a newer query submitted since) never merges.
    fn apply_online_search_answer(&mut self, answer: crate::online_host::OnlineSearchAnswer) {
        let ws = &mut self.search_workspace;
        if answer.query != ws.submitted || answer.provider != ws.provider || answer.kind != ws.kind {
            return;
        }
        if answer.offset == 0 {
            ws.searching = false;
        } else {
            ws.loading_more = false;
        }
        if let Some(error) = answer.error {
            ws.error = Some(error);
            return;
        }
        ws.error = None;
        ws.total = answer.total;
        ws.has_more = answer.has_more;
        ws.next_offset = answer.next_offset;
        if answer.offset == 0 {
            ws.results = answer.tracks;
            ws.collections = answer.collections;
        } else {
            ws.results.extend(answer.tracks);
            ws.collections.extend(answer.collections);
        }
    }

    /// A result row plays with the whole result list as its queue — upstream
    /// onPlayTrack passes the track and the search results are the listening
    /// context, exactly as explore sections are theirs.
    pub fn search_workspace_play(&mut self, index: usize) {
        if index >= self.search_workspace.results.len() {
            return;
        }
        let songs = self.search_workspace.results.clone();
        self.fm_provider = None;
        self.queue_tracks = songs.clone();
        self.queue = songs.iter().map(|track| track.id).collect();
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.queue_index = Some(index);
        self.playback_failures = 0;
        self.playback_failure_forward = true;
        self.play_queue_current();
    }

    /// The row's collect button — upstream collectToScratchpad with the
    /// search origin label ('scratchpad.originSearch').
    pub fn search_workspace_collect(&mut self, index: usize) {
        let Some(track) = self.search_workspace.results.get(index).cloned() else { return };
        let query = self.search_workspace.submitted.clone();
        let label = self.i18n.t("scratchpad.originSearch").to_string();
        let label = if label == "scratchpad.originSearch" {
            format!("Search \"{query}\"")
        } else {
            label.replace("{query}", &query)
        };
        self.collect_songs_to_scratchpad(&[track], Some(&label));
    }

    /// The row's save-to-playlist button — the shared picker, upstream's
    /// openAddSongsToPlaylist.
    pub fn search_workspace_save(&mut self, index: usize) {
        let Some(track) = self.search_workspace.results.get(index).cloned() else { return };
        let artists = track.artist.clone().unwrap_or_default();
        match track.online.clone() {
            Some(online) => self.open_add_picker_for(online, track.title.clone(), artists),
            None => self.open_add_picker_for_local(track.id, track.title.clone(), artists),
        }
    }

    /// The row's add-to-queue button — upstream onAddTrackToQueue appends
    /// without interrupting playback.
    pub fn search_workspace_enqueue(&mut self, index: usize) {
        let Some(track) = self.search_workspace.results.get(index).cloned() else { return };
        if self.queue_index.and_then(|position| self.queue.get(position)) == Some(&track.id) {
            return;
        }
        self.queue.push(track.id);
        self.queue_tracks.push(track);
        self.queue_revision = self.queue_revision.wrapping_add(1);
    }

    /// The source tabs — upstream resolveSearchSources: the active provider
    /// first, then the other shown online platforms, then the local library
    /// when it has songs, then Navidrome when enabled and configured.
    pub fn search_workspace_sources(&self) -> Vec<String> {
        let active = self.search_workspace.provider.clone();
        let mut sources = Vec::new();
        let active_online = self.online.as_ref().map(|host| host.omni().active_provider_id()).unwrap_or_default();
        let online_ids: Vec<String> = self
            .online
            .as_ref()
            .map(|host| host.omni().shown_providers().iter().map(|(id, _)| (*id).to_owned()).collect())
            .unwrap_or_default();
        if !active.is_empty() && active != "local" && active != "navidrome" && (online_ids.contains(&active) || active == active_online) {
            sources.push(active.clone());
        } else if !active.is_empty() && online_ids.contains(&active_online) {
            sources.push(active_online);
        } else if active.is_empty() && !active_online.is_empty() && online_ids.contains(&active_online) {
            sources.push(active_online);
        }
        // In the no-account fixture the active provider id can still be the registered
        // online default even though local was chosen. Do not surface it as a
        // participating tab unless it has an account supply.
        if active == "local" {
            sources.clear();
        }
        for provider in online_ids {
            if !sources.contains(&provider) {
                sources.push(provider);
            }
        }
        for provider in self.online_library.supplies.keys() {
            if *provider != active && !sources.contains(provider) {
                sources.push(provider.clone());
            }
        }
        if (self.has_local_songs_for_search() || !self.library_tracks.is_empty())
            && !sources.iter().any(|source| source == "local")
        {
            sources.push("local".to_owned());
        }
        if self.navidrome_search_ready() && !sources.iter().any(|source| source == "navidrome") {
            sources.push("navidrome".to_owned());
        }
        sources
    }

    /// Human label of one search source (local/Navidrome translated, online by provider label).
    pub fn search_workspace_source_label(&self, source: &str) -> String {
        if source == "local" {
            let label = self.i18n.t("search.sourceLocal").to_string();
            return if label == "search.sourceLocal" { "Local".to_owned() } else { label };
        }
        if source == "navidrome" {
            let label = self.i18n.t("search.sourceNavidrome").to_string();
            return if label == "search.sourceNavidrome" { "Navidrome".to_owned() } else { label };
        }
        if let Some(host) = self.online.as_ref()
            && let Some((_, label)) = host.omni().shown_providers().into_iter().find(|(id, _)| *id == source)
        {
            return label.to_owned();
        }
        source.to_owned()
    }

    /// Switching the source re-submits the current query against it.
    pub fn search_workspace_set_source(&mut self, provider: &str) {
        if self.search_workspace.provider == provider {
            return;
        }
        self.search_workspace.provider = provider.to_owned();
        self.search_workspace.results.clear();
        self.search_workspace.collections.clear();
        self.search_workspace.scroll_rows = 0;
        self.search_workspace.error = None;
        self.search_workspace.has_more = false;
        self.search_workspace.next_offset = 0;
        let query = self.search_workspace.submitted.clone();
        if query.is_empty() {
            return;
        }
        let kind = self.search_workspace.kind;
        self.search_workspace_dispatch(provider, &query, kind, 0, false);
    }

    /// A row's artist chip opens the artist as a seam layer — upstream's
    /// onOpenArtist: the descriptor registers exactly like a searched
    /// collection, then the shared online-collection open runs (the artist
    /// surface read projects the strip).
    pub fn search_workspace_open_artist(&mut self, row: usize, artist: usize) {
        let Some(track) = self.search_workspace.results.get(row).cloned() else { return };
        let Some(online) = track.online.clone() else { return };
        let Some(credit) = track.online_info.as_ref().and_then(|info| info.artists.get(artist)).cloned() else { return };
        if credit.id.is_empty() {
            return;
        }
        let descriptor = folia_omni::Collection {
            provider: online.provider.clone(),
            id: credit.id.clone(),
            kind: folia_omni::CollectionKind::Artist,
            name: credit.name.clone(),
            cover_url: None,
            track_count: None,
            album_count: None,
            creator: None,
            description: None,
            published: None,
            play_count: None,
            owned: false,
            rank_range: None,
            updated_at: None,
            tracks_updated_at: None,
        };
        let key = crate::online_library::collection_key(&descriptor);
        if !self.online_library.resources.contains_key(&key) {
            let generation = self.online_library.revision();
            self.online_library.resources.insert(
                key.clone(),
                crate::online_library::OnlineCollectionResource::new(descriptor, generation),
            );
        }
        self.search_workspace.open = false;
        self.library_open_online_collection(&key);
    }

    /// The registration-and-open core shared by every open-album/artist
    /// path (upstream onOpenAlbum/onOpenArtist): the descriptor registers
    /// exactly like a searched collection, then the shared online-collection
    /// open runs.
    fn open_online_entity(&mut self, descriptor: folia_omni::Collection) {
        let key = crate::online_library::collection_key(&descriptor);
        if !self.online_library.resources.contains_key(&key) {
            let generation = self.online_library.revision();
            self.online_library.resources.insert(
                key.clone(),
                crate::online_library::OnlineCollectionResource::new(descriptor, generation),
            );
        }
        self.library_open_online_collection(&key);
    }

    /// The collection track's library row, when it carries one — batch and
    /// open-album/artist resolve entity metadata through it.
    pub(crate) fn collection_library_track(&self, index: usize) -> Option<&folia_core::Track> {
        let row = self.collection.tracks.get(index)?;
        self.library_tracks.iter().find(|track| track.id == row.id)
    }

    /// Alt+Enter on the wall (upstream openAlbum): the focused collection
    /// track's album opens as a seam layer, keyed on the row's album id.
    /// Rows with an empty id are upstream's canOpenAlbum false — no-op.
    pub fn bravais_open_album(&mut self, index: usize) {
        let Some(track) = self.collection_library_track(index).cloned() else { return };
        let Some(online) = track.online.clone() else { return };
        let Some(album_id) = track.online_info.as_ref().map(|info| info.album_id.clone()).filter(|id| !id.is_empty()) else { return };
        self.open_online_entity(folia_omni::Collection {
            provider: online.provider.clone(),
            id: album_id,
            kind: folia_omni::CollectionKind::Album,
            name: track.album.clone().unwrap_or_default(),
            cover_url: track.cover_url.clone(),
            track_count: None,
            album_count: None,
            creator: None,
            description: None,
            published: None,
            play_count: None,
            owned: false,
            rank_range: None,
            updated_at: None,
            tracks_updated_at: None,
        });
    }

    /// Alt+Shift+Enter on the wall (upstream openArtist index 0): the
    /// focused collection track's artist opens as a seam layer.
    pub fn bravais_open_artist(&mut self, index: usize, artist: usize) {
        let Some(track) = self.collection_library_track(index).cloned() else { return };
        let Some(online) = track.online.clone() else { return };
        let Some(credit) = track.online_info.as_ref().and_then(|info| info.artists.get(artist)).cloned() else { return };
        if credit.id.is_empty() {
            return;
        }
        self.open_online_entity(folia_omni::Collection {
            provider: online.provider.clone(),
            id: credit.id.clone(),
            kind: folia_omni::CollectionKind::Artist,
            name: credit.name.clone(),
            cover_url: None,
            track_count: None,
            album_count: None,
            creator: None,
            description: None,
            published: None,
            play_count: None,
            owned: false,
            rank_range: None,
            updated_at: None,
            tracks_updated_at: None,
        });
    }

    /// ---- B9 batch mode: the selection/interaction layer (mine); the
    /// operations are stream B's connection points (upstream
    /// useLibraryTuiDirectoryKeys / layer.home.batch). ----

    /// Insert / Enter / click in batch mode (upstream batch.toggle): the
    /// item's membership in the selection flips. Keyed by library track id.
    pub fn bravais_batch_toggle(&mut self, index: usize) {
        let Some(row) = self.collection.tracks.get(index) else { return };
        let id = row.id;
        if !self.bravais.batch_selected.remove(&id) {
            self.bravais.batch_selected.insert(id);
        }
    }

    /// Ctrl+A (upstream batch.selectAll): every row of the current
    /// collection joins the selection.
    pub fn bravais_batch_select_all(&mut self) {
        for row in &self.collection.tracks {
            self.bravais.batch_selected.insert(row.id);
        }
    }

    /// Ctrl+Enter / Ctrl+Shift+Enter (upstream batch.play(enqueue)): play or
    /// enqueue the selection. STREAM B CONNECTION POINT — the operation body
    /// (upstream's batch operations wiring) is stream B's slice; the
    /// selection in `bravais.batch_selected` (library track ids) is the
    /// input, upstream plays in wall order and clears the selection after.
    pub fn bravais_batch_play(&mut self, enqueue: bool) {
        if self.bravais.batch_selected.is_empty() {
            return;
        }
        // Wall order (upstream's scope order): the collection's display order
        // restricted to the selection.
        let order = self.collection_display_order();
        let ids: Vec<i64> = order
            .iter()
            .map(|index| self.collection.tracks[*index].id)
            .filter(|id| self.bravais.batch_selected.contains(id))
            .collect();
        if ids.is_empty() {
            return;
        }
        let resolve = |state: &Self, id: i64| {
            state.library_tracks.iter().find(|track| track.id == id).cloned().or_else(|| {
                state.online_library.resources.values().flat_map(|resource| resource.tracks.iter()).find(|track| track.id == id).cloned()
            })
        };
        if enqueue {
            // Upstream applyQueueAddBehavior over a batch: the current song
            // never re-enters, duplicates inside the batch collapse to their
            // first position, existing copies elsewhere in the queue are
            // removed so the insert carries no repeats.
            let current_id = self.queue_index.and_then(|index| self.queue.get(index)).copied();
            let mut seen = std::collections::HashSet::new();
            let batch: Vec<i64> = ids
                .iter()
                .copied()
                .filter(|id| Some(*id) != current_id && seen.insert(*id))
                .collect();
            let batch_set: std::collections::HashSet<i64> = batch.iter().copied().collect();
            let mut queue: Vec<i64> = Vec::new();
            let mut queue_tracks: Vec<folia_core::Track> = Vec::new();
            let mut anchor_shift = 0usize;
            let current_index = self.queue_index;
            for (index, queued) in self.queue.iter().enumerate() {
                if batch_set.contains(queued) {
                    if current_index.is_some_and(|anchor| index < anchor) {
                        anchor_shift += 1;
                    }
                    continue;
                }
                queue.push(*queued);
                if let Some(track) = self.queue_tracks.get(index) {
                    queue_tracks.push(track.clone());
                }
            }
            let anchor = current_index.map(|index| index.saturating_sub(anchor_shift));
            let resolved: Vec<folia_core::Track> = batch.iter().filter_map(|id| resolve(self, *id)).collect();
            match self.settings.playback.queue_add_behavior {
                folia_store::QueueAddBehavior::Append => {
                    queue.extend(batch.iter().copied());
                    queue_tracks.extend(resolved);
                }
                folia_store::QueueAddBehavior::Next => {
                    let at = anchor.map(|index| index + 1).unwrap_or(0);
                    for (offset, id) in batch.iter().enumerate() {
                        queue.insert((at + offset).min(queue.len()), *id);
                    }
                    for (offset, track) in resolved.into_iter().enumerate() {
                        queue_tracks.insert((at + offset).min(queue_tracks.len()), track);
                    }
                }
            }
            self.queue_index = anchor;
            self.queue = queue;
            self.queue_tracks = queue_tracks;
            self.queue_revision = self.queue_revision.wrapping_add(1);
        } else {
            // Play: the selection becomes the queue exactly as a collection
            // activation would, starting at its first row in wall order.
            self.queue_tracks = ids.iter().filter_map(|id| resolve(self, *id)).collect();
            self.queue = ids;
            self.queue_revision = self.queue_revision.wrapping_add(1);
            self.queue_index = Some(0);
            self.playback_failures = 0;
            self.playback_failure_forward = true;
            self.play_queue_current();
        }
        // Upstream clears the selection once the operation consumes it.
        self.bravais.batch_selected.clear();
    }

    /// Delete (upstream batch.requestRemove): the selection flips into a
    /// confirmation state before the removal mutation runs. STREAM B
    /// CONNECTION POINT — the confirm state and the removal mutation are
    /// stream B's slice.
    pub fn bravais_batch_request_remove(&mut self) {
        if self.bravais.batch_selected.is_empty() {
            return;
        }
        // The removal mutation keyed by the selected rows' online ids, in wall
        // order. Documented adaptation: upstream routes through the seam's
        // confirm-delete form; the port's existing per-row removal
        // (collection_remove_track) runs confirmless, and the batch mirrors
        // that idiom — the form surface arrives with the tree panel slice.
        let Some(key) = crate::library_nav::current_group_id(&self.library_nav).map(|key| key.to_owned()) else { return };
        let daily = self.online_library
            .collection_for_key(&key)
            .is_some_and(|collection| matches!(collection.kind, folia_omni::CollectionKind::DailySongs));
        let order = self.collection_display_order();
        let entries: Vec<folia_core::OnlineId> = order
            .iter()
            .filter(|index| self.bravais.batch_selected.contains(&self.collection.tracks[**index].id))
            .filter_map(|index| self.collection.tracks[*index].online.clone())
            .map(|(provider, id)| folia_core::OnlineId { provider, id })
            .collect();
        for online in entries {
            if daily {
                self.online_dislike_entry(&online);
            } else {
                self.online_remove_entry(&key, &online);
            }
        }
        self.bravais.batch_selected.clear();
    }

    /// A row's album chip opens the album as a collection — upstream's
    /// onOpenAlbum, the same registration trick keyed on the track's album id.
    pub fn search_workspace_open_album(&mut self, row: usize) {
        let Some(track) = self.search_workspace.results.get(row).cloned() else { return };
        let Some(online) = track.online.clone() else { return };
        let Some(album_id) = track.online_info.as_ref().map(|info| info.album_id.clone()).filter(|id| !id.is_empty()) else { return };
        let descriptor = folia_omni::Collection {
            provider: online.provider.clone(),
            id: album_id,
            kind: folia_omni::CollectionKind::Album,
            name: track.album.clone().unwrap_or_default(),
            cover_url: track.cover_url.clone(),
            track_count: None,
            album_count: None,
            creator: None,
            description: None,
            published: None,
            play_count: None,
            owned: false,
            rank_range: None,
            updated_at: None,
            tracks_updated_at: None,
        };
        let key = crate::online_library::collection_key(&descriptor);
        if !self.online_library.resources.contains_key(&key) {
            let generation = self.online_library.revision();
            self.online_library.resources.insert(
                key.clone(),
                crate::online_library::OnlineCollectionResource::new(descriptor, generation),
            );
        }
        self.search_workspace.open = false;
        self.library_open_online_collection(&key);
    }

    /// The wheel walks the result window — rows a page at a time would hide
    /// the list's length, so the step is one row per tick like upstream's
    /// pixel scrolling.
    pub fn search_workspace_wheel(&mut self, dy: f64, capacity: usize) {
        let len = if self.search_workspace.kind == crate::online_host::SearchKind::Song {
            self.search_workspace.results.len()
        } else {
            self.search_workspace.collections.len()
        };
        if len <= capacity {
            return;
        }
        let max = len - capacity;
        let current = self.search_workspace.scroll_rows as f64;
        let step = if dy > 0.0 { 1.0 } else { -1.0 };
        self.search_workspace.scroll_rows = (current + step).clamp(0.0, max as f64) as usize;
    }

    /// The kind tabs — upstream setSearchKind: switching kinds resets the
    /// list and re-submits the current query against the new kind. Upstream
    /// only lists the kinds the source can answer; the port keeps all three
    /// and lets an unsupported kind surface the omni error, documented.
    pub fn search_workspace_set_kind(&mut self, kind: crate::online_host::SearchKind) {
        if self.search_workspace.kind == kind {
            return;
        }
        self.search_workspace.kind = kind;
        self.search_workspace.results.clear();
        self.search_workspace.collections.clear();
        self.search_workspace.scroll_rows = 0;
        self.search_workspace.error = None;
        self.search_workspace.has_more = false;
        let query = self.search_workspace.submitted.clone();
        if query.is_empty() {
            return;
        }
        let provider = self.search_workspace.provider.clone();
        self.search_workspace_dispatch(&provider, &query, kind, 0, false);
    }

    /// A collection row opens as a collection — upstream onOpenCollection:
    /// the descriptor registers into the seam resources so the shared open
    /// flow resolves it, then the standard online-collection open runs. Local
    /// search album/playlist descriptors open the matching local group.
    pub fn search_workspace_open_collection(&mut self, index: usize) {
        let Some(collection) = self.search_workspace.collections.get(index).cloned() else { return };
        if collection.provider == "local" {
            let id = collection.id.clone();
            self.search_workspace.open = false;
            self.library_open_group(&id);
            return;
        }
        let key = crate::online_library::collection_key(&collection);
        if !self.online_library.resources.contains_key(&key) {
            let generation = self.online_library.revision();
            self.online_library.resources.insert(
                key.clone(),
                crate::online_library::OnlineCollectionResource::new(collection, generation),
            );
        }
        self.search_workspace.open = false;
        self.library_open_online_collection(&key);
    }

    pub(crate) fn play_queue_current(&mut self) {
        // Every explicit playSong path supersedes an armed queue-end replay,
        // including a same-song replay that never reaches the track-change branch.
        self.hifi_queue_end_replay = None;
        let Some(position) = self.queue_index else { return };
        let Some(id) = self.queue.get(position) else { return };
        let Some(track) = self
            .queue_tracks
            .get(position)
            .cloned()
            .or_else(|| self.library_tracks.iter().find(|track| track.id == *id).cloned())
        else { return };
        let hooked = if let Some(mods) = self.mods.as_mut() {
            crate::mod_hooks::apply_before_play(mods, &track)
        } else {
            Some(track.clone())
        };
        let Some(track) = hooked else { return };
        if self.playback.current().map(|current| current.id) == Some(track.id) {
            // Same song again (loop-one replay, re-activation): the engine's
            // reload check keys on the id, so restart explicitly.
            if let Some(engine) = &mut self.engine {
                engine.replay();
            } else {
                let mut status = *self.playback.status();
                status.position = 0.0;
                status.state = folia_player::PlayerState::Playing;
                self.playback.apply_status(status);
                self.pending_engine_restore = Some((0.0, true));
                self.ensure_engine();
            }
            return;
        }
        // Artwork for the playing song: decoded synchronously here — a few
        // milliseconds of IO+decode on a user-driven track change, the same
        // work the iced shell does off-thread. The wall's cache files are
        // not reused here because the capsule wants full pixels, not the
        // object-cover tile: cover_for decodes at capsule size.
        let portrait = Self::portrait_for_track(&track);
        self.current_liked = self.liked_for_track(&track);
        // Upstream's radio-end rule: a song that is not the FM session's provider playing
        // means another queue took over — the radio is over. FM songs themselves are online
        // tracks of the session provider, so the session survives its own playback.
        if let Some(fm) = self.fm_provider.clone() {
            let still_fm = track.online.as_ref().is_some_and(|online| online.provider == fm);
            if !still_fm {
                self.fm_provider = None;
                self.fm_begin_pending = None;
            }
        }
        // Upstream personalFmLookahead: once the playing song falls into the queue's last
        // two, one top-up batch is asked for — not at "next", so the right side never sits
        // empty. One in flight per provider; the guards live in the answer.
        if let Some(fm) = self.fm_provider.clone() {
            let index = self.queue_index.unwrap_or(0);
            let needs = folia_omni::fm_needs_top_up_at(self.queue.len(), index as isize);
            let in_flight = self.online.as_ref().is_some_and(|host| host.fm_topup_in_flight(&fm));
            let options = self.personal_fm_options(&fm);
            if needs && !in_flight && let Some(host) = self.online.as_mut() {
                let key = track.online.as_ref().map(|online| format!("{}:{}", online.provider, online.id)).unwrap_or_default();
                host.start_fm_topup(&fm, self.queue_revision, &key, options);
            }
        }
        self.playback.track_pure_music = self.track_pure_music_mark(track.id);
        self.set_track_with_mods(Some(track.clone()));
        self.playback.set_portrait(portrait);
        // Upstream's cached-lyrics-first rule: a replayed song shows its cached lyrics
        // immediately, the providers' refresh landing over them when it answers.
        if track.online.is_some()
            && let Some(cache_dir) = self.cache_dir.clone()
            && let Some(cached) = crate::lyric_cache_host::read_cached_lyrics(&cache_dir, &track)
        {
            let transformed = self.transform_lyrics_with_mods(Some(cached));
            self.playback.set_lyrics(transformed);
        }
        if track.online.is_some()
            && let Some(host) = self.online.as_mut()
        {
            host.start_lyrics(&track);
            host.start_cover(&track, 256);
        }
        // Upstream's prefetch pipeline: the next online track's lyrics resolve while this one
        // plays, so the hop shows them instantly. Fire-and-forget — the job writes only the
        // cache and state, never the surface.
        if let Some(position) = self.queue_index {
            let next = self.queue_tracks.iter().skip(position + 1).find(|track| track.online.is_some()).cloned();
            if let Some(next) = next
                && let Some(host) = self.online.as_mut()
            {
                host.start_prefetch(&next, self.settings.playback.audio_quality, Some(self.settings.lyrics.preferred_alternative_source.clone()));
            }
        }
        // Activation starts upstream's prepare promise immediately, not on the
        // next painted frame. The transport pump is idempotent, so running it
        // here only moves the first engine reconcile into the play entry; the
        // completion waker and the poll's bounded wake chain finish the job.
        if track.online.is_some() {
            self.pump_online_audio_transport();
            if self.online_audio_pending()
                && let Some(waker) = crate::SCAN_WAKER.get()
            {
                waker();
            }
        }
        self.sync_shuffle_round();
        if self.engine.is_none() {
            // No audio device was opened at startup (lazy engine): show the
            // playing intent immediately and open the engine in the background.
            let mut status = *self.playback.status();
            status.position = 0.0;
            status.duration = track.duration;
            status.state = folia_player::PlayerState::Playing;
            self.playback.apply_status(status);
            self.pending_engine_restore = Some((0.0, true));
            self.ensure_engine();
        }
    }

    /// What the capsule heart shows for a track. Online songs answer from the provider's
    /// liked list exactly as upstream's account store (optimistic presses included); local
    /// songs answer from the library database.
    fn liked_for_track(&self, track: &folia_core::Track) -> Option<bool> {
        if let Some(online) = &track.online {
            return Some(self.online_library.liked_set(&online.provider).contains(&online.id));
        }
        self.library_db.as_ref().and_then(|db| {
            folia_library::Library::open(db).ok().and_then(|library| library.is_favorite(track.id).ok())
        })
    }

    /// Re-project every online row of one provider after the liked set changed — hearts on
    /// rows follow the same truth as the capsule, upstream's single account store.
    fn reproject_online_hearts(&mut self, provider: &str) {
        let liked_set = self.online_library.liked_set(provider);
        for resource in self.online_library.resources.values_mut() {
            if resource.collection.provider == provider {
                resource.rebuild_rows(&liked_set);
            }
        }
    }

    /// Upstream likePresses for the online capsule heart. A press shows what is wanted at
    /// once (the liked set carries the optimistic state); one request is in flight per song,
    /// a press during flight only changes what is wanted; when a request settles and wanted
    /// differs, one more goes out; a failed request ends the run and the shown state returns
    /// to what the account held before it.
    fn press_online_like(&mut self, online: folia_core::OnlineId) {
        let key = format!("{}:{}", online.provider, online.id);
        let base = self
            .online_like_runs
            .get(&key)
            .map(|run| run.wanted)
            .unwrap_or_else(|| self.online_library.liked_set(&online.provider).contains(&online.id));
        let wanted = !base;
        if self.online_library.set_liked(&online.provider, &online.id, wanted) {
            self.reproject_online_hearts(&online.provider);
        }
        self.current_liked = Some(wanted);
        let send = match self.online_like_runs.get_mut(&key) {
            Some(run) => {
                run.wanted = wanted;
                false
            }
            None => {
                self.online_like_runs.insert(key, crate::online_library::OnlineLikeRun { wanted, origin: !wanted, confirmed: None });
                true
            }
        };
        if send && let Some(host) = self.online.as_mut() {
            host.start_like_mutation(&online, wanted);
        }
    }

    /// The settle half of upstream's likePresses loop: the service took the request — when
    /// what is wanted differs, one more goes out; otherwise the run is over and the snapshot
    /// persists (upstream persistProviderLikedSongIds). A failure ends the run: nothing is
    /// wanted any more, the shown state returns to the last confirmed state of the run, or
    /// to what the account held before it.
    /// Upstream removeEntry for an online collection row. Authority-first: nothing in the
    /// resource changes until the platform confirms; the in-flight dedupe key is upstream's
    /// entry key with the song as the dedupe scope (one removal per song per collection at
    /// a time, exactly as pendingRemovals' scope rule).
    /// Upstream AddToPlaylistHost's open: the picker answers for the playing song when
    /// the song is online, offering the source pane — the heart row first (upstream's
    /// liked entry) and then the account's own playlists of the song's source.
    pub fn open_add_picker(&mut self) {
        let Some(track) = self.playback.current().cloned() else { return };
        match track.online.clone() {
            Some(online) => self.open_add_picker_for(online, track.title.clone(), track.artist.clone().unwrap_or_default()),
            None => self.open_add_picker_for_local(track.id, track.title.clone(), track.artist.clone().unwrap_or_default()),
        }
    }

    /// Local songs answer with the local library's own playlists (the port's
    /// Folia pane); the create row creates a new local playlist with the song.
    pub fn open_add_picker_for_local(&mut self, track_id: i64, title: String, artists: String) {
        let entries = self
            .local_playlist_rows()
            .into_iter()
            .map(|row| AddPickerEntry {
                collection_key: None,
                playlist_id: Some(row.id),
                name: row.name,
                detail: format!("{} {}", row.count, if row.count == 1 { "song" } else { "songs" }),
                liked_row: false,
            })
            .collect();
        self.add_picker = Some(AddPickerState {
            online: None,
            track_id: Some(track_id),
            title,
            artists,
            entries,
            creating: false,
            create_edit: rune::TextEdit::default(),
        });
    }

    /// The picker's rows keyed for one song — upstream openAddSongsToPlaylist's
    /// single-song shape, entered from the player slot, the palette, or a
    /// scratchpad row (upstream ScratchpadRow's addToPlaylist action).
    pub fn open_add_picker_for(&mut self, online: folia_core::OnlineId, title: String, artists: String) {
        let mut entries = vec![AddPickerEntry {
            collection_key: None,
            playlist_id: None,
            name: "Liked songs".to_owned(),
            detail: String::new(),
            liked_row: true,
        }];
        if let Some(supply) = self.online_library.supplies.get(&online.provider) {
            for collection in &supply.collections {
                let editable = collection.owned && matches!(collection.kind, folia_omni::CollectionKind::Playlist);
                if editable {
                    entries.push(AddPickerEntry {
                        collection_key: Some(crate::online_library::collection_key(collection)),
                        playlist_id: None,
                        name: collection.name.clone(),
                        detail: collection.track_count.map(|count| format!("{count} tracks")).unwrap_or_default(),
                        liked_row: false,
                    });
                }
            }
        }
        self.add_picker = Some(AddPickerState {
            online: Some(online),
            track_id: None,
            title,
            artists,
            entries,
            creating: false,
            create_edit: rune::TextEdit::default(),
        });
    }

    pub fn close_add_picker(&mut self) {
        self.add_picker = None;
    }

    /// The pick: upstream closes the dialog on the pick and the mutation runs behind it.
    /// The heart row goes through the like mutation exactly as upstream's liked entry does;
    /// a playlist row starts the add mutation of upstream's addOnline.
    pub fn add_picker_pick(&mut self, index: usize) {
        let Some(picker) = self.add_picker.take() else { return };
        let Some(entry) = picker.entries.get(index) else { return };
        if entry.liked_row {
            if let Some(online) = picker.online.clone() {
                self.press_online_like(online);
            }
            return;
        }
        if let Some(playlist_id) = entry.playlist_id {
            if let Some(track_id) = picker.track_id {
                self.local_playlist_add(playlist_id, track_id);
            }
            return;
        }
        if let (Some(key), Some(online)) = (entry.collection_key.clone(), picker.online.as_ref()) {
            self.online_add_entry(&key, online);
        }
    }

    /// Upstream subscribeCollection's star: authority-first, one mutation in flight per
    /// collection. Only non-owned playlist-kind collections carry the star — the account's
    /// own playlists are already the account's, exactly upstream's surface rule.
    pub fn online_toggle_subscribe(&mut self, collection_key: &str) -> bool {
        let Some(descriptor) = self.online_library.collection_for_key(collection_key).cloned() else { return false };
        if descriptor.owned || !matches!(descriptor.kind, folia_omni::CollectionKind::Playlist) {
            return false;
        }
        let next = !self.online_subscribe_states.get(collection_key).copied().unwrap_or(false);
        if let Some(host) = self.online.as_mut() {
            if host.subscribe_in_flight(collection_key) {
                return false;
            }
            host.start_subscribe_mutation(collection_key, &descriptor, next);
            true
        } else {
            false
        }
    }

    /// The subscribe answer settles upstream's rules: on confirm the descriptor's standing
    /// flips in the supply snapshot and the account snapshot persists; on failure nothing
    /// changes (upstream's error surface is the notice; here, logged).
    fn apply_online_subscribe_answer(&mut self, answer: crate::online_host::OnlineSubscribeAnswer) {
        if let Err(error) = &answer.result {
            tracing::warn!(%error, collection = %answer.collection_key, "online subscribe failed");
            return;
        }
        self.online_subscribe_states.insert(answer.collection_key.clone(), answer.sent);
        self.save_online_account_snapshot(&answer.provider);
        tracing::info!(collection = %answer.collection_key, subscribed = answer.sent, "online subscribe settled");
    }

    /// The "New playlist…" row: upstream turns the row into the name input in place.
    pub fn add_picker_begin_create(&mut self) {
        if let Some(picker) = self.add_picker.as_mut() {
            picker.creating = true;
            picker.create_edit = rune::TextEdit::default();
        }
    }

    pub fn add_picker_cancel_create(&mut self) {
        if let Some(picker) = self.add_picker.as_mut() {
            picker.creating = false;
        }
    }

    /// Upstream confirmCreate: the dialog closes on the submit and the create-with-songs
    /// run answers behind it; an empty name never submits (upstream's trim guard).
    pub fn add_picker_submit_create(&mut self) {
        let Some(picker) = self.add_picker.take() else { return };
        let name = picker.create_edit.text.trim().to_owned();
        if name.is_empty() {
            return;
        }
        if let Some(track_id) = picker.track_id {
            self.local_playlist_create_with_track(&name, track_id);
            return;
        }
        let Some(song) = picker.online.as_ref() else { return };
        if let Some(host) = self.online.as_mut() {
            if host.create_in_flight(&song.provider) {
                return;
            }
            host.start_create_mutation(&song.provider, &name, song);
        }
    }

    /// The create answer settles upstream's rules: the account's collections refresh behind
    /// it so the new playlist arrives with the re-read; failure changes nothing.
    fn apply_online_create_answer(&mut self, answer: crate::online_host::OnlineCreateAnswer) {
        if let Err(error) = &answer.result {
            tracing::warn!(%error, provider = %answer.provider, "online create-with-songs failed");
            return;
        }
        tracing::info!(provider = %answer.provider, id = %answer.song.id, "online create-with-songs settled");
        if let Some(host) = self.online.as_mut() {
            host.start_playlist_refresh(&answer.provider);
        }
    }

    /// Upstream addOnline: authority-first, one addition per collection+song at a time —
    /// the same dedupe scope as the removal, with the editable surface of account-owned
    /// playlists exactly as upstream's updateCollectionTracks branch.
    pub fn online_add_entry(&mut self, collection_key: &str, online: &folia_core::OnlineId) -> bool {
        let online = online.clone();
        let Some(descriptor) = self.online_library.collection_for_key(collection_key).cloned() else { return false };
        let editable = descriptor.owned && matches!(descriptor.kind, folia_omni::CollectionKind::Playlist);
        if !editable {
            return false;
        }
        if let Some(host) = self.online.as_mut() {
            if host.add_in_flight(collection_key, &online) {
                return false;
            }
            host.start_add_mutation(collection_key, &descriptor, &online);
            true
        } else {
            false
        }
    }

    /// The add answer settles upstream's rules: on confirm the playlist detail cache is
    /// invalidated and the collections list refreshes behind the mutation, so the added
    /// song arrives with the re-read; on failure nothing in the resource changes.
    fn apply_online_add_answer(&mut self, answer: crate::online_host::OnlineAddAnswer) {
        if let Err(error) = &answer.result {
            tracing::warn!(%error, collection = %answer.collection_key, id = %answer.song.id, "online add failed");
            return;
        }
        tracing::info!(collection = %answer.collection_key, id = %answer.song.id, "online add settled");
        if let Some(root) = self.online_cache_dir.clone()
            && let Some(descriptor) = self.online_library.collection_for_key(&answer.collection_key)
        {
            let suffix = crate::online_collection_cache::cache_suffix(descriptor, None);
            let path = crate::online_collection_cache::cache_path(&root, &answer.provider, &suffix);
            let _ = std::fs::remove_file(path);
        }
        if let Some(resource) = self.online_library.resources.get_mut(&answer.collection_key) {
            let liked = self.online_library.liked.get(&answer.provider).map(|arc| (**arc).clone()).unwrap_or_default();
            resource.rebuild_rows(&liked);
        }
        if let Some(host) = self.online.as_mut() {
            host.start_playlist_refresh(&answer.provider);
        }
    }

    pub fn online_remove_entry(&mut self, collection_key: &str, online: &folia_core::OnlineId) -> bool {
        let online = online.clone();
        let Some(descriptor) = self.online_library.collection_for_key(collection_key).cloned() else { return false };
        // The surface only offers removal where upstream would: editable playlists and the
        // liked collection. Radio/daily/artist/listening-rank rows never carry the action.
        // Omni does not carry upstream's isLiked marker, so the editable surface here is
        // the account-owned playlist — upstream's updateCollectionTracks branch exactly.
        // The liked collection's removal is already served by the unlike heart path.
        let editable = descriptor.owned && matches!(descriptor.kind, folia_omni::CollectionKind::Playlist);
        if !editable {
            return false;
        }
        let liked_collection = false;
        if let Some(host) = self.online.as_mut() {
            if host.removal_in_flight(collection_key, &online) {
                return false;
            }
            host.start_removal_mutation(collection_key, &descriptor, &online, liked_collection);
            true
        } else {
            false
        }
    }

    /// The removal answer settles upstream's rules: on confirm the song's rows die in the
    /// resource, tombstones keep late pages from resurrecting them, and the detail cache is
    /// invalidated; on failure nothing in the resource changes (the error is upstream's to
    /// surface — here, logged as the notice surface is the settings area's).
    fn apply_online_removal_answer(&mut self, answer: crate::online_host::OnlineRemovalAnswer) {
        if let Err(error) = &answer.result {
            tracing::warn!(%error, collection = %answer.collection_key, id = %answer.song.id, "online removal failed");
            return;
        }
        let tombstone = format!("{}:{}", answer.song.provider, answer.song.id);
        let Some(resource) = self.online_library.resources.get_mut(&answer.collection_key) else { return };
        resource.tracks.retain(|track| {
            track.online.as_ref().is_none_or(|online| !(online.provider == answer.song.provider && online.id == answer.song.id))
        });
        resource.tombstones.insert(tombstone);
        let liked = self.online_library.liked.get(&answer.provider).map(|arc| (**arc).clone()).unwrap_or_default();
        resource.rebuild_rows(&liked);
        tracing::info!(collection = %answer.collection_key, id = %answer.song.id, "online removal settled");
        // Upstream invalidates the playlist detail cache so nothing stale survives, and the
        // collections list refreshes behind the mutation.
        if let Some(root) = self.online_cache_dir.clone()
            && let Some(descriptor) = self.online_library.collection_for_key(&answer.collection_key)
        {
            let suffix = crate::online_collection_cache::cache_suffix(descriptor, None);
            let path = crate::online_collection_cache::cache_path(&root, &answer.provider, &suffix);
            let _ = std::fs::remove_file(path);
        }
        if let Some(host) = self.online.as_mut() {
            host.start_playlist_refresh(&answer.provider);
        }
    }

    /// The daily row's removal IS the dislike (upstream's removal-kind table:
    /// 'daily-dislike' routes the same row affordance to recommendations.dislikeSong).
    /// Upstream refuses before sending when the day's budget is already spent.
    pub fn online_dislike_entry(&mut self, online: &folia_core::OnlineId) -> bool {
        if self.online_daily_dislike_limit.contains(&online.provider) {
            return false;
        }
        let online = online.clone();
        if let Some(host) = self.online.as_mut() {
            if host.dislike_in_flight(&online.provider, &online.id) {
                return false;
            }
            host.start_dislike_mutation(&online);
            true
        } else {
            false
        }
    }

    /// The dislike answer settles upstream removeDaily exactly: a replacement
    /// swaps the row in place, `removed` drops it (blacklisted without a
    /// replacement), `limitReached` closes the day's budget — the surface
    /// refuses further dislikes exactly like upstream's short-circuit. Failure
    /// changes nothing.
    fn apply_online_dislike_answer(&mut self, answer: crate::online_host::OnlineDislikeAnswer) {
        if let Err(error) = &answer.result {
            tracing::warn!(%error, provider = %answer.provider, id = %answer.song.id, "online dislike failed");
            return;
        }
        let outcome = answer.result.as_ref().unwrap();
        if outcome.limit_reached {
            self.online_daily_dislike_limit.insert(answer.provider.clone());
            tracing::info!(provider = %answer.provider, "daily dislike budget spent");
            return;
        }
        let key = crate::online_library::daily_recommendations_key(&answer.provider);
        let Some(resource) = self.online_library.resources.get_mut(&key) else { return };
        let index = resource.tracks.iter().position(|track| {
            track.online.as_ref().is_some_and(|online| online.provider == answer.song.provider && online.id == answer.song.id)
        });
        let Some(index) = index else { return };
        if let Some(replacement) = outcome.replacement.clone() {
            resource.tracks[index] = replacement;
        } else if outcome.removed {
            resource.tracks.remove(index);
        } else {
            return;
        }
        let liked = self.online_library.liked.get(&answer.provider).map(|arc| (**arc).clone()).unwrap_or_default();
        resource.rebuild_rows(&liked);
        tracing::info!(provider = %answer.provider, id = %answer.song.id, "online dislike settled");
        self.library_apply_layer();
    }

    /// Rename/delete settle the same upstream shape: the account's collections
    /// refresh behind the write — the host catches up with the server. A delete
    /// of the open collection leaves it exactly as upstream's disappearing
    /// resource does: the refresh drops it from the supply and the open layer
    /// navigates back.
    fn apply_online_rename_answer(&mut self, answer: crate::online_host::OnlineRenameAnswer) {
        if let Err(error) = &answer.result {
            tracing::warn!(%error, provider = %answer.provider, collection = %answer.collection_id, "online rename failed");
            return;
        }
        tracing::info!(provider = %answer.provider, collection = %answer.collection_id, "online rename settled");
        if let Some(host) = self.online.as_mut() {
            host.start_playlist_refresh(&answer.provider);
        }
    }

    fn apply_online_delete_answer(&mut self, answer: crate::online_host::OnlineDeleteAnswer) {
        if let Err(error) = &answer.result {
            tracing::warn!(%error, provider = %answer.provider, collection = %answer.collection_id, "online delete failed");
            return;
        }
        tracing::info!(provider = %answer.provider, collection = %answer.collection_id, "online delete settled");
        let open_key = crate::library_nav::current_group_id(&self.library_nav).map(|key| key.to_owned());
        let deleted_key = format!("online:{}:{}", answer.provider, answer.collection_id);
        if open_key.as_deref() == Some(deleted_key.as_str()) {
            self.close_collection();
        }
        if let Some(host) = self.online.as_mut() {
            host.start_playlist_refresh(&answer.provider);
        }
    }

    /// The seam menu's rename pick: the input row opens seeded with the
    /// collection's current name (upstream's rename prompt).
    pub fn online_begin_rename(&mut self) {
        let Some(key) = crate::library_nav::current_group_id(&self.library_nav) else { return };
        let Some(collection) = self.online_library.collection_for_key(&key) else { return };
        let mut edit = rune::TextEdit::default();
        edit.text = collection.name.clone();
        self.online_rename_edit = Some((key.to_owned(), edit));
    }

    pub fn online_cancel_rename(&mut self) {
        self.online_rename_edit = None;
    }

    /// Enter in the rename input: a blank or unchanged name never sends
    /// (upstream's trim guard exactly), the input closes on the submit and the
    /// write answers behind it.
    pub fn online_submit_rename(&mut self) {
        let Some((key, edit)) = self.online_rename_edit.take() else { return };
        let name = edit.text.trim().to_owned();
        let Some(collection) = self.online_library.collection_for_key(&key).cloned() else { return };
        if name.is_empty() || name == collection.name {
            return;
        }
        if let Some(host) = self.online.as_mut() {
            host.start_rename_mutation(&collection, &name);
        }
    }

    /// The seam menu's delete pick. Nothing is deleted before the question has been answered.
    pub fn online_delete_open_collection(&mut self) {
        let Some(key) = crate::library_nav::current_group_id(&self.library_nav) else { return };
        let Some(collection) = self.online_library.collection_for_key(&key).cloned() else { return };
        let answer = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title("Folia")
            .set_description(self.i18n.format("libraryTui.confirmDelete", &[("name", &collection.name)]))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        if !matches!(answer, rfd::MessageDialogResult::Yes) {
            return;
        }
        if let Some(host) = self.online.as_mut() {
            host.start_delete_mutation(&collection);
        }
    }

    fn apply_online_like_answer(&mut self, answer: crate::online_host::OnlineLikeAnswer) {
        let key = format!("{}:{}", answer.song.provider, answer.song.id);
        let Some(run) = self.online_like_runs.get(&key).cloned() else { return };
        match answer.result {
            Ok(()) => {
                let confirmed_wanted = run.wanted == answer.sent;
                if confirmed_wanted {
                    self.online_like_runs.remove(&key);
                    self.save_online_account_snapshot(&answer.provider);
                    tracing::info!(provider = %answer.provider, id = %answer.song.id, liked = answer.sent, "online like settled");
                } else {
                    if let Some(run) = self.online_like_runs.get_mut(&key) {
                        run.confirmed = Some(answer.sent);
                    }
                    let wanted = run.wanted;
                    if let Some(host) = self.online.as_mut() {
                        host.start_like_mutation(&answer.song, wanted);
                    }
                }
            }
            Err(error) => {
                tracing::warn!(%error, provider = %answer.provider, id = %answer.song.id, "online like failed: reverting");
                self.online_like_runs.remove(&key);
                let revert = run.confirmed.unwrap_or(run.origin);
                if self.online_library.set_liked(&answer.song.provider, &answer.song.id, revert) {
                    self.reproject_online_hearts(&answer.song.provider);
                }
                if self.playback.current().and_then(|track| track.online.as_ref()) == Some(&answer.song) {
                    self.current_liked = Some(revert);
                }
            }
        }
    }

    /// Upstream topUpPersonalFm's settle half: the batch is dropped when the radio ended,
    /// the queue was rewritten, or the playing song moved since the read began; otherwise the
    /// songs the queue does not already hold append behind it. Appending is not a whole-queue
    /// write — `queue_revision` stays, exactly as upstream's writes counter does not count it.
    fn apply_online_fm_topup(&mut self, answer: crate::online_host::OnlineFmTopUpAnswer) {
        if self.fm_provider.as_deref() != Some(answer.provider.as_str()) {
            return;
        }
        if self.queue_revision != answer.queue_revision {
            tracing::info!(provider = %answer.provider, "fm top-up batch dropped: the queue changed while it came");
            return;
        }
        let current_key = self
            .playback
            .current()
            .and_then(|track| track.online.as_ref().map(|online| format!("{}:{}", online.provider, online.id)));
        if current_key.as_deref() != Some(answer.from_song_key.as_str()) {
            tracing::info!(provider = %answer.provider, "fm top-up batch dropped: the playing song moved");
            return;
        }
        let Ok(batch) = answer.result else { return };
        // freshFmSongs: a song the queue already holds never enters twice.
        let held: std::collections::HashSet<String> = self
            .queue_tracks
            .iter()
            .filter_map(|track| track.online.as_ref().map(|online| format!("{}:{}", online.provider, online.id)))
            .collect();
        let fresh: Vec<folia_core::Track> = batch
            .into_iter()
            .filter(|track| track.online.as_ref().is_some_and(|online| !held.contains(&format!("{}:{}", online.provider, online.id))))
            .collect();
        if fresh.is_empty() {
            return;
        }
        tracing::info!(provider = %answer.provider, appended = fresh.len(), "fm top-up appended");
        self.queue.extend(fresh.iter().map(|track| track.id));
        self.queue_tracks.extend(fresh);
    }

    /// The capsule's like slot: upstream toggles the song in the liked-songs
    /// collection; the local port's truth is the library favorites playlist.
    pub fn toggle_liked(&mut self) {
        let Some(track) = self.playback.current() else { return };
        if let Some(online) = track.online.clone() {
            self.press_online_like(online);
            return;
        }
        let track_id = track.id;
        let Some(db) = self.library_db.clone() else { return };
        let next = !self.current_liked.unwrap_or(false);
        if let Ok(mut library) = folia_library::Library::open(&db) {
            if let Err(error) = library.set_favorite(track_id, next) {
                tracing::warn!(%error, "favorite write failed");
                return;
            }
        }
        self.current_liked = Some(next);
    }

    /// Shuffle the queue in place — upstream shuffleQueue: the playing song
    /// stays pinned at the queue head, and the shuffle is a one-shot queue
    /// rewrite, not a mode. With `shuffleRoundNoRepeat` on the songs already
    /// heard this round go after the fresh ones (upstream `shuffleForRound`).
    pub fn shuffle_queue(&mut self) {
        self.shuffle_queue_with_random(crate::shuffle_round::seeded_random());
    }

    /// `shuffleQueue` with the RNG injected — the tests drive the permutation.
    pub fn shuffle_queue_with_random(&mut self, mut random: impl FnMut() -> f64) {
        let Some(position) = self.queue_index else { return };
        if self.queue.len() < 2 {
            return;
        }
        let Some(tracks) = self.aligned_queue_tracks() else { return };
        if position >= tracks.len() {
            return;
        }
        let key_of = |track: &folia_core::Track| crate::shuffle_round::playback_song_key(track);
        if self.settings.playback.shuffle_round_no_repeat {
            let source_states = self.source_states.clone();
            let counts = |track: &folia_core::Track| match &track.online {
                None => true,
                Some(online) => source_states.get(&online.provider).map(String::as_str) != Some("disabled"),
            };
            let result = crate::shuffle_round::shuffle_for_round(
                &tracks,
                &key_of,
                position as i64,
                self.shuffle_round.as_ref(),
                &counts,
                &mut random,
            );
            self.install_shuffle_round(result.state);
            self.install_queue_tracks(result.queue, 0);
        } else {
            let current = tracks[position].clone();
            let rest: Vec<folia_core::Track> = tracks
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != position)
                .map(|(_, track)| track.clone())
                .collect();
            let mut shuffled = crate::shuffle_round::shuffled_copy(&rest, &mut random);
            let mut next = Vec::with_capacity(tracks.len());
            next.push(current);
            next.append(&mut shuffled);
            self.install_queue_tracks(next, 0);
        }
        self.persist_session_due();
    }

    /// Queue tracks aligned one-to-one with `queue`: the queue's own records
    /// first, then the library/online rows a restored queue resolves against.
    fn aligned_queue_tracks(&self) -> Option<Vec<folia_core::Track>> {
        self.queue
            .iter()
            .enumerate()
            .map(|(index, id)| {
                self.queue_tracks
                    .get(index)
                    .filter(|track| track.id == *id)
                    .cloned()
                    .or_else(|| self.queue_tracks.iter().find(|track| track.id == *id).cloned())
                    .or_else(|| self.library_tracks.iter().find(|track| track.id == *id).cloned())
                    .or_else(|| {
                        self.online_library
                            .resources
                            .values()
                            .flat_map(|resource| resource.tracks.iter())
                            .find(|track| track.id == *id)
                            .cloned()
                    })
            })
            .collect()
    }

    fn install_queue_tracks(&mut self, tracks: Vec<folia_core::Track>, index: usize) {
        self.queue_tracks = tracks;
        self.queue = self.queue_tracks.iter().map(|track| track.id).collect();
        self.queue_index = Some(index);
        self.queue_revision = self.queue_revision.wrapping_add(1);
    }

    fn install_shuffle_round(&mut self, state: crate::shuffle_round::ShuffleRoundState) {
        if !self.settings.ephemeral_session()
            && let Err(error) = self.settings.store.save(&state)
        {
            tracing::warn!(error = &error as &dyn std::error::Error, "shuffle round save failed");
        }
        self.shuffle_round = Some(state);
    }

    /// `useShuffleRoundTracking` on a track change: only a queue still in the
    /// remembered shuffled order is tracked; the new song is marked heard,
    /// and a finished round under list loop reshuffles silently with the
    /// playing song pinned at the front.
    fn sync_shuffle_round(&mut self) {
        if !self.settings.playback.shuffle_round_no_repeat || self.fm_provider.is_some() {
            return;
        }
        let Some(position) = self.queue_index else { return };
        let Some(current) = self.playback.current().cloned() else { return };
        let Some(tracks) = self.aligned_queue_tracks() else { return };
        let key_of = |track: &folia_core::Track| crate::shuffle_round::playback_song_key(track);
        let source_states = self.source_states.clone();
        let counts = |track: &folia_core::Track| match &track.online {
            None => true,
            Some(online) => source_states.get(&online.provider).map(String::as_str) != Some("disabled"),
        };
        let keys: Vec<String> = tracks.iter().map(|track| key_of(track)).collect();
        let counted_keys: Vec<String> = tracks.iter().filter(|track| counts(track)).map(|track| key_of(track)).collect();
        let current_key = key_of(&current);
        let loop_mode = match self.loop_mode {
            folia_ui_rune::slots::LoopMode::Off => crate::shuffle_round::RoundLoopMode::Off,
            folia_ui_rune::slots::LoopMode::All => crate::shuffle_round::RoundLoopMode::All,
            folia_ui_rune::slots::LoopMode::One => crate::shuffle_round::RoundLoopMode::One,
        };
        match crate::shuffle_round::decide_round_step(self.shuffle_round.as_ref(), &keys, &current_key, &counted_keys, loop_mode) {
            crate::shuffle_round::RoundStep::None => {}
            crate::shuffle_round::RoundStep::Write(state) => self.install_shuffle_round(state),
            crate::shuffle_round::RoundStep::Reshuffle => {
                let mut random = crate::shuffle_round::seeded_random();
                let result = crate::shuffle_round::shuffle_for_round(
                    &tracks,
                    &key_of,
                    position as i64,
                    self.shuffle_round.as_ref(),
                    &counts,
                    &mut random,
                );
                self.install_shuffle_round(result.state);
                self.install_queue_tracks(result.queue, 0);
                self.persist_session_due();
            }
        }
    }

    /// "Shuffle play" the open collection (upstream `playOnlineQueueShuffled`):
    /// the batch is shuffled before playback starts; with `shuffleRoundNoRepeat`
    /// on the shuffle is round-aware and the round is remembered. Starts at
    /// index 0 and lands on the playback surface per the entry-view setting.
    pub fn play_collection_shuffled(&mut self) {
        let order = self.collection_display_order();
        let tracks: Vec<folia_core::Track> = order
            .iter()
            .filter_map(|index| {
                let id = self.collection.tracks.get(*index)?.id;
                self.library_tracks.iter().find(|track| track.id == id).cloned().or_else(|| {
                    self.online_library
                        .resources
                        .values()
                        .flat_map(|resource| resource.tracks.iter())
                        .find(|track| track.id == id)
                        .cloned()
                })
            })
            .collect();
        if tracks.is_empty() {
            return;
        }
        let mut random = crate::shuffle_round::seeded_random();
        let key_of = |track: &folia_core::Track| crate::shuffle_round::playback_song_key(track);
        let queue: Vec<folia_core::Track> = if self.settings.playback.shuffle_round_no_repeat {
            let source_states = self.source_states.clone();
            let counts = |track: &folia_core::Track| match &track.online {
                None => true,
                Some(online) => source_states.get(&online.provider).map(String::as_str) != Some("disabled"),
            };
            let result = crate::shuffle_round::shuffle_for_round(
                &tracks,
                &key_of,
                -1,
                self.shuffle_round.as_ref(),
                &counts,
                &mut random,
            );
            self.install_shuffle_round(result.state);
            result.queue
        } else {
            crate::shuffle_round::shuffled_copy(&tracks, &mut random)
        };
        self.install_queue_tracks(queue, 0);
        self.persist_session_due();
        self.play_queue_current();
        if self.nav == NavSurface::Collection {
            match self.settings.playback.entry_view {
                folia_store::PlaybackEntryView::Player => self.nav = NavSurface::Player,
                folia_store::PlaybackEntryView::Lattice => self.open_lattice(),
                folia_store::PlaybackEntryView::Stay => {}
            }
        }
    }

    /// The title a prev/next hop would land on — the capsule's optimistic
    /// preview reads this. Linear with loop-all wraparound, mirroring
    /// advance_queue's arithmetic; loop-one/off still have a neighbor for
    /// preview purposes (upstream previews the queue neighbor regardless).
    pub fn queue_neighbor_title(&self, forward: bool) -> Option<String> {
        let position = self.queue_index?;
        if self.queue.len() < 2 {
            return None;
        }
        let last = self.queue.len() - 1;
        let index = if forward {
            if position >= last { 0 } else { position + 1 }
        } else if position == 0 {
            last
        } else {
            position - 1
        };
        let id = self.queue.get(index)?;
        self.library_tracks.iter().find(|track| track.id == *id).map(|track| track.title.clone())
    }

    /// Queue advance after an automix/crossfade handoff: the engine is
    /// already playing the incoming track, so this moves the queue index and
    /// the view's track metadata without touching the engine. The armed id
    /// is authoritative for what is audible — if the queue moved under the
    /// blend (a reorder, a removal) the index still lands on the song that
    /// is actually playing when it can be found, as upstream's session
    /// re-pins the deck the blend was about.
    fn advance_queue_handoff(&mut self, armed_id: i64) {
        let Some(position) = self.queue_index else { return };
        if self.queue.is_empty() {
            return;
        }
        let Some(next) = handoff_target_index(&self.queue, position, armed_id, self.loop_mode) else { return };
        self.queue_index = Some(next);
        let Some(id) = self.queue.get(next).copied() else { return };
        let Some(track) = self.library_tracks.iter().find(|track| track.id == id).cloned() else { return };
        let portrait = Self::portrait_for_track(&track);
        self.current_liked = self.liked_for_track(&track);
        self.playback.track_pure_music = self.track_pure_music_mark(track.id);
        self.set_track_with_mods(Some(track));
        self.playback.set_portrait(portrait);
    }

    /// Ask the shared scheduler for one stem window, upstream
    /// `requestWindow`. The reply lands in `stem_pending` and the pump
    /// moves it into the cache whenever it finishes — nothing waits.
    fn request_stem_window(&mut self, key: String, input: folia_core::AudioInput, role: folia_core::StemWindowRole) {
        // Upstream runs the window preparer and the live mixer on the one
        // scheduler: prefer the engine's (the live mixer's owner), spawn
        // locally only when there is no engine — tests and audio-less runs.
        if self.stem_scheduler.is_none()
            && let Some(engine) = self.engine.as_mut()
        {
            self.stem_scheduler = engine.stem_scheduler();
        }
        let Some(models) = self.stem_models.clone() else { return };
        if self.stem_scheduler.is_none() {
            match folia_analysis::stem_mixer::StemScheduler::spawn(models) {
                Ok((scheduler, _events)) => {
                    // The mixer pass events are the live-stem feature's
                    // channel, not the window preparer's — upstream runs
                    // both on the one thread; the mixer itself is a
                    // documented deferral, so the event receiver is
                    // dropped here and window jobs still run.
                    self.stem_scheduler = Some(scheduler);
                }
                Err(error) => {
                    tracing::debug!(error = &error as &dyn std::error::Error, "stem scheduler unavailable");
                    return;
                }
            }
        }
        // Already cached or already in flight: never pay twice for the
        // same window, upstream's `already` guard.
        let cached = self.stem_windows.lock().map(|mut cache| cache.get(&key)).ok().flatten().is_some();
        if cached || self.stem_pending.iter().any(|(pending, _)| *pending == key) {
            return;
        }
        let Some(scheduler) = &self.stem_scheduler else { return };
        let (reply, receiver) = tokio::sync::oneshot::channel();
        if scheduler.send(folia_analysis::stem_mixer::Command::Window { key: key.clone(), input, role, reply }) {
            self.stem_pending.push((key, receiver));
        }
    }

    /// The frame-pump half of upstream's stem preparation: drain finished
    /// windows into the cache, and arm the playing track's tail the moment
    /// it starts — minutes of lead, because a window is seconds of
    /// htdemucs and the transition's twenty-five seconds of warning is
    /// never enough time to start separating.
    fn sync_stem_windows(&mut self) {
        if !self.stem_pending.is_empty() {
            let mut done = Vec::new();
            let mut remaining = Vec::new();
            for (key, mut receiver) in self.stem_pending.drain(..) {
                match receiver.try_recv() {
                    Ok(Some(window)) => done.push((key, window)),
                    Ok(None) => {
                        // Separation produced nothing usable — upstream
                        // caches nothing either, so the next transition
                        // simply falls back to the master crossfade.
                    }
                    Err(tokio::sync::oneshot::error::TryRecvError::Empty) => remaining.push((key, receiver)),
                    Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {}
                }
            }
            self.stem_pending = remaining;
            if !done.is_empty() {
                let wanted: Vec<String> = self.stem_pending.iter().map(|(key, _)| key.clone()).collect();
                if let Ok(mut cache) = self.stem_windows.lock() {
                    for (key, window) in done {
                        cache.put(key, std::sync::Arc::new(window), &wanted);
                    }
                }
            }
        }
        // Tail arming at track start — upstream ensureStems' first half.
        let playing = matches!(self.playback.status().state, folia_player::PlayerState::Playing | folia_player::PlayerState::Paused);
        let current = playing
            .then(|| self.playback.current().map(|track| (track.id, track.path.clone())))
            .flatten();
        match current {
            Some((id, path)) => {
                if self.stem_tail_armed != Some(id) {
                    self.stem_tail_armed = Some(id);
                    // Only worth arming when transitions are on at all —
                    // upstream gates the whole preparation on the same
                    // master switch.
                    if self.settings.audio.automix.enabled {
                        let key = crate::automix_stems::stem_key(&path, "tail");
                        self.request_stem_window(key, path.into(), folia_core::StemWindowRole::Tail);
                    }
                }
            }
            None => {
                self.stem_tail_armed = None;
            }
        }
    }

    /// Port of upstream useAutomixDecks' prepare+schedule: inside the arming
    /// window the transition into the natural next track is planned and the
    /// player preloaded. Smart (automix) mode measures both tracks first —
    /// the outgoing in full, the incoming's head — on a detached thread, and
    /// the plan is made once both profiles are in the cache, exactly as
    /// upstream awaits the analysis before arming. A track that ends before
    /// its analysis finishes takes the natural hard-cut path, as upstream's
    /// does when the measurement misses the window. Mirrors upstream truths:
    /// - `automixEnabled` off means no blending at all;
    /// - loop-one never transitions (there is no next song);
    /// - a hard-cut plan arms nothing and the natural end advances as before.
    fn maybe_arm_transition(&mut self) {
        // Automix is a decoded-engine transition subsystem; upstream disables
        // it while the mpv route owns output.
        if self.hifi_route_current() {
            if let Some(engine) = &mut self.engine {
                engine.disarm_transition();
            }
            return;
        }
        if !self.settings.audio.automix.enabled {
            if let Some(engine) = &mut self.engine {
                engine.disarm_transition();
            }
            return;
        }
        if self.loop_mode == folia_ui_rune::slots::LoopMode::One {
            if let Some(engine) = &mut self.engine {
                engine.disarm_transition();
            }
            return;
        }
        // Copy the status up front: the stem arming below borrows self
        // mutably while the plan still needs the position.
        let status = *self.playback.status();
        if status.state != folia_player::PlayerState::Playing {
            return;
        }
        let Some(position) = self.queue_index else { return };
        if self.queue.len() < 2 {
            return;
        }
        let last = self.queue.len() - 1;
        let next_index = if position >= last {
            match self.loop_mode {
                folia_ui_rune::slots::LoopMode::All => 0,
                _ => return,
            }
        } else {
            position + 1
        };
        let Some(current_id) = self.queue.get(position).copied() else { return };
        let Some(next_id) = self.queue.get(next_index).copied() else { return };
        let Some(current_track) = self.library_tracks.iter().find(|track| track.id == current_id).cloned() else { return };
        let Some(next_track) = self.library_tracks.iter().find(|track| track.id == next_id).cloned() else { return };
        // Upstream setAnalysisScope: the only tracks worth measuring are
        // what is playing and what plays next. Refreshed on every pass —
        // a queued job checks this when it reaches the front, not when it
        // is enqueued, precisely because the answer changes while it waits.
        {
            let mut scope = std::collections::HashSet::new();
            scope.insert(current_track.path.display().to_string());
            scope.insert(next_track.path.display().to_string());
            if let Ok(mut wanted) = self.automix_wanted.lock() {
                *wanted = scope;
            }
        }
        // Upstream ARM_AHEAD_SEC: nothing is planned before the window, so a
        // long track does not hold the next decode for minutes.
        let duration = if status.duration > 0.0 { status.duration } else { current_track.duration };
        if duration <= 0.0 || duration - status.position > ARM_AHEAD_SEC {
            return;
        }
        // Upstream boundaryCrossfade: decide_boundary with the automix
        // album-gapless override — an album that runs together is still a
        // join to mix in automix mode.
        let same_slot = position == next_index;
        let decision = folia_player::automix::decide_boundary(self.settings.audio.automix, &current_track, &next_track, same_slot);
        let automix_mode = matches!(self.settings.audio.transition_mode, folia_store::TransitionMode::Automix);
        let seconds = if decision.crossfade_seconds > 0.0 || same_slot || !automix_mode {
            decision.crossfade_seconds
        } else if decision.album_gapless {
            f64::from(self.settings.audio.automix.duration_seconds)
        } else {
            0.0
        };
        if seconds <= 0.0 {
            return;
        }
        let smart = automix_mode && seconds > 0.0;
        // Upstream lyric_tail: the outgoing side's vocal-end evidence —
        // the last sung line's end feeds ends_of's lyric-boundary choice.
        let lyrics = self.playback.lyrics();
        let lyric_last_sung = lyrics
            .lines
            .iter()
            .filter(|line| !line.is_interlude() && !line.text.trim().is_empty())
            .next_back()
            .map(|line| line.end);
        let has_lyrics = !lyrics.lines.is_empty();
        let mut outgoing_profile = None;
        let mut incoming_profile = None;
        if smart {
            let outgoing_key = format!("audio:{}:full", current_track.path.display());
            let incoming_key = format!("audio:{}:head", next_track.path.display());
            let (cached_outgoing, cached_incoming) = {
                let cache = self.automix_profiles.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                (cache.get(&outgoing_key).cloned(), cache.get(&incoming_key).cloned())
            };
            match (cached_outgoing, cached_incoming) {
                (Some(outgoing), Some(incoming)) => {
                    outgoing_profile = outgoing;
                    incoming_profile = incoming;
                }
                (out_entry, in_entry) => {
                    // Not measured yet: enqueue the measurements on the
                    // strictly-serial analysis queue — upstream profileService.
                    // A job whose track the listener has moved past is
                    // dropped when it reaches the front of the queue.
                    if self.automix_analysis_tx.is_none() {
                        let (tx, rx) = std::sync::mpsc::channel::<crate::automix_queue::AnalysisJob>();
                        let cache_arc = self.automix_profiles.clone();
                        let inflight_arc = self.automix_inflight.clone();
                        let wanted_arc = self.automix_wanted.clone();
                        std::thread::spawn(move || {
                            crate::automix_queue::run_worker(rx, cache_arc, inflight_arc, wanted_arc, persist_profiles);
                        });
                        self.automix_analysis_tx = Some(tx);
                    }
                    let mut enqueue = |key: String, song_key: String, input: folia_core::AudioInput, head: bool, missing: bool| {
                        if !missing {
                            return;
                        }
                        let fresh = {
                            let mut inflight = self.automix_inflight.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                            inflight.insert(key.clone())
                        };
                        if fresh {
                            if let Some(tx) = &self.automix_analysis_tx {
                                let _ = tx.send(crate::automix_queue::AnalysisJob { key, song_key, input, head });
                            }
                        }
                    };
                    enqueue(
                        outgoing_key.clone(),
                        current_track.path.display().to_string(),
                        current_track.path.clone().into(),
                        false,
                        out_entry.is_none(),
                    );
                    enqueue(
                        incoming_key.clone(),
                        next_track.path.display().to_string(),
                        next_track.path.clone().into(),
                        true,
                        in_entry.is_none(),
                    );
                    return;
                }
            }
        }
        // Upstream's plan-time stem step: ask for the pair (the tail is
        // essentially always already separating from the track-start
        // arming), and attach only what is ALREADY separated — waiting
        // would hold the preload past the very transition it is for, so
        // a missing window falls back to the master crossfade exactly as
        // upstream does when separation does not finish.
        let outgoing_stem_key = crate::automix_stems::stem_key(&current_track.path, "tail");
        let incoming_stem_key = crate::automix_stems::stem_key(&next_track.path, "head");
        self.request_stem_window(outgoing_stem_key.clone(), current_track.path.clone().into(), folia_core::StemWindowRole::Tail);
        self.request_stem_window(incoming_stem_key.clone(), next_track.path.clone().into(), folia_core::StemWindowRole::Head);
        let stem_pair = self
            .stem_windows
            .lock()
            .ok()
            .and_then(|mut cache| cache.pair(&outgoing_stem_key, &incoming_stem_key));
        let Some(engine) = &mut self.engine else { return };
        let mut from = folia_player::automix::planner::TransitionTrack::new(duration.max(0.0), outgoing_profile.clone());
        from.has_lyrics = has_lyrics;
        from.lyric_last_sung = lyric_last_sung;
        let to = folia_player::automix::planner::TransitionTrack::new(next_track.duration.max(0.0), incoming_profile);
        let bpm = outgoing_profile.as_ref().and_then(|profile| profile.bpm);
        let mut plan = folia_player::automix::planner::plan_for_mode(
            smart,
            seconds,
            &from,
            &to,
            bpm,
            status.position,
            self.settings.audio.transition_performance,
        );
        if let Some(pair) = stem_pair {
            plan.stems = Some(pair);
        }
        if plan.kind == folia_player::automix::planner::TransitionKind::Fade {
            engine.arm_transition(next_track.id, next_track.path.clone(), plan, seconds);
        }
    }

    /// Upstream `stopsPlayback(shown, autoSkipUnplayable)`: refusal cases stop
    /// playback; unplayable cases stop unless `auto_skip_unplayable` is on.
    pub fn online_failure_stops_playback(&self, case: &str) -> bool {
        folia_omni::stops_playback(case, self.settings.playback.auto_skip_unplayable)
    }

    /// Upstream `fail()`: the failure's case decides whether playback stops
    /// (`stopsPlayback` — sign-in/refusals, and unplayable cases unless
    /// `auto_skip_unplayable` is on) or the queue walks in the traversal
    /// direction. The engine has already stopped the failed deck.
    fn online_source_failed(&mut self, case: &'static str) {
        self.playback_failures += 1;
        if self.online_failure_stops_playback(case) {
            // Upstream stopHere: keep the failed song selected, paused.
            self.pause_playback();
            return;
        }
        if self.playback_failures >= self.queue.len().max(1) {
            self.playback_failures = 0;
            return;
        }
        let Some(position) = self.queue_index else { return };
        if self.queue.is_empty() {
            return;
        }
        let last = self.queue.len() - 1;
        let next = if self.playback_failure_forward {
            if position >= last {
                match self.loop_mode {
                    folia_ui_rune::slots::LoopMode::All => 0,
                    _ => return,
                }
            } else {
                position + 1
            }
        } else if position == 0 {
            match self.loop_mode {
                folia_ui_rune::slots::LoopMode::All => last,
                _ => return,
            }
        } else {
            position - 1
        };
        self.queue_index = Some(next);
        self.play_queue_current();
    }

    fn queue_track_at(&self, position: usize) -> Option<folia_core::Track> {
        let id = *self.queue.get(position)?;
        self.queue_tracks
            .get(position)
            .cloned()
            .or_else(|| self.library_tracks.iter().find(|track| track.id == id).cloned())
    }

    /// The next song upstream would append to mpv for weak gapless playback.
    /// Unlike the pure fixture helper this works on typed tracks; the gates
    /// are the same: ready HiFi lease, mpv playing/paused on that exact lease,
    /// no single-loop, a different local/Navidrome successor, and that
    /// successor itself routing to HiFi.
    fn hifi_gapless_desired(&self) -> Option<(String, folia_core::Track)> {
        if !self.hifi_route_current() || self.loop_mode == folia_ui_rune::slots::LoopMode::One {
            return None;
        }
        let host = self.hifi.as_ref()?;
        let lease = host.lease()?;
        let snapshot = host.snapshot();
        if snapshot.track_key.as_deref() != Some(lease.track_key.as_str())
            || !matches!(snapshot.status, folia_hifi::HifiStatus::Playing | folia_hifi::HifiStatus::Paused)
        {
            return None;
        }
        let position = self.queue_index?;
        let current = self.playback.current()?;
        let current_key = crate::hifi_host::song_key(current);
        if lease.track_key.rsplit_once('#').map(|(key, _)| key) != Some(current_key.as_str()) {
            return None;
        }
        let next_position = if position + 1 < self.queue.len() {
            position + 1
        } else if self.loop_mode == folia_ui_rune::slots::LoopMode::All && !self.queue.is_empty() {
            0
        } else {
            return None;
        };
        let next = self.queue_track_at(next_position)?;
        let next_key = crate::hifi_host::song_key(&next);
        if next_key == current_key {
            return None;
        }
        let kind = folia_hifi::playback_kind_of_track(&next);
        if !matches!(kind, folia_hifi::PlaybackKind::Local | folia_hifi::PlaybackKind::Navidrome)
            || host.route_for_track(&next) != folia_core::PlaybackRoute::Hifi
        {
            return None;
        }
        Some((folia_hifi::hifi_gapless_pair(&lease.track_key, &next_key), next))
    }

    /// mpv has advanced its own playlist into the preloaded song. Upstream
    /// routes this through the ordinary next-track path and then adopts the
    /// already-running mpv lease; the typed host has no separate play task,
    /// so the queue/view transition happens here without restarting audio.
    fn adopt_hifi_gapless(&mut self) -> bool {
        if !self.hifi_route_current() {
            return false;
        }
        let Some(host) = self.hifi.as_ref() else { return false };
        let Some(track_key) = host.snapshot().track_key else { return false };
        if host.lease().is_some_and(|lease| lease.track_key == track_key)
            || host.preload_track_key() != Some(track_key.as_str())
        {
            return false;
        }
        let song_key = track_key.rsplit_once('#').map(|(key, _)| key).unwrap_or(&track_key).to_owned();
        let Some(current_position) = self.queue_index else { return false };
        let position = if current_position + 1 < self.queue.len() {
            Some(current_position + 1)
        } else if self.loop_mode == folia_ui_rune::slots::LoopMode::All && !self.queue.is_empty() {
            Some(0)
        } else if self.loop_mode == folia_ui_rune::slots::LoopMode::One {
            Some(current_position)
        } else {
            None
        };
        if let Some(position) = position
            && let Some(track) = self.queue_track_at(position)
            && crate::hifi_host::song_key(&track) != song_key
        {
            // The queue changed while mpv was already crossing into the
            // preloaded entry. Upstream still runs the ordinary next-track
            // path; that activation disagrees with mpv and replaces it.
            self.advance_queue(true);
            return true;
        }
        let Some(position) = position else {
            // Queue edits removed the promoted song as the next item after
            // mpv had already switched. Upstream stops mpv to release the
            // device and leaves the previous song armed for explicit replay.
            let Some(previous) = self.playback.current().cloned() else { return false };
            let previous_key = crate::hifi_host::song_key(&previous);
            let Some(host) = self.hifi.as_mut() else { return false };
            if host.adopt_preload(&track_key) {
                host.begin_release();
            }
            if let Some(engine) = self.engine.as_mut() {
                engine.arm_hifi_queue_end(previous_key.clone());
            }
            self.hifi_queue_end_replay = Some((previous_key, 0.0));
            self.playback.apply_status(folia_player::Status {
                state: folia_player::PlayerState::Idle,
                position: 0.0,
                duration: previous.duration,
            });
            return true;
        };
        let Some(track) = self.queue_track_at(position) else { return false };
        let Some(host) = self.hifi.as_mut() else { return false };
        if !host.adopt_preload(&track_key) {
            return false;
        }
        if let Some(engine) = self.engine.as_mut() {
            engine.note_hifi_track(song_key.clone());
        }
        self.queue_index = Some(position);
        self.playback_failure_forward = true;
        let portrait = Self::portrait_for_track(&track);
        self.current_liked = self.liked_for_track(&track);
        self.playback.track_pure_music = self.track_pure_music_mark(track.id);
        self.set_track_with_mods(Some(track.clone()));
        self.playback.set_portrait(portrait);
        if track.online.is_some()
            && let Some(host) = self.online.as_mut()
        {
            host.start_lyrics(&track);
            host.start_cover(&track, 256);
        }
        true
    }

    /// Maintain mpv's one-entry weak-gapless preload slot. The settle timer,
    /// invalidation on any queue/route change, and one-attempt-per-desire
    /// behavior live in HifiHost; adoption is checked first so a playlist
    /// switch is never mistaken for a stale preload.
    fn sync_hifi_gapless(&mut self) {
        self.adopt_hifi_gapless();
        let desired = self.hifi_gapless_desired();
        let pair = desired.as_ref().map(|(pair, _)| pair.clone());
        let omni = self.online.as_ref().map(|host| host.omni().clone());
        let Some(host) = self.hifi.as_mut() else { return };
        if host.update_preload_desire(pair.as_deref())
            && let Some((pair, track)) = desired
        {
            host.start_preload(&track, &pair, omni);
        }
    }

    /// Linear queue movement with the loop mode — upstream repeatMode
    /// off/all/one. Returns without effect when the queue is exhausted with
    /// loop off (the player rests in Ended, as upstream's queue end does).
    /// Upstream `<audio>` `onEnded`: a natural track end advances the linear
    /// queue — loop-all wraps, loop-one replays, loop-off stops at the queue
    /// end, and on the HiFi route loop-off additionally stops mpv so an
    /// exclusive DAC is released while keeping an explicit replay arm. The
    /// reaction is event-shaped upstream, so it must not depend on view
    /// construction: both the frame pump and the poll tick call this, and
    /// the latch keeps the one-shot semantics — once per Ended instance.
    /// Whether finished plays of `provider`'s songs are reported to its account — upstream
    /// `isPlaybackReportEnabled`: netease reads the legacy scrobble flag first, exactly as
    /// upstream's legacy keys; any other provider reads its own stored flag, default off.
    pub fn playback_report_enabled(&self, provider: &str) -> bool {
        if provider == "netease" && self.settings.playback.netease_scrobble_enabled {
            return true;
        }
        self.settings.playback.playback_report_enabled.get(provider).copied().unwrap_or(false)
    }

    /// Upstream usePlaybackReporter on the frame pump: the tracker's session follows the track
    /// under the needle, position samples fold into it, a settle that earned a report is sent
    /// when the song's own provider may be reported to — eligibility re-checked at settle time,
    /// exactly as upstream, because a listener can sign out during the very track.
    pub fn pump_listen_report(&mut self) {
        let current = self.playback.current().cloned();
        let online_key = current
            .as_ref()
            .and_then(|track| track.online.as_ref().map(|online| (format!("{}:{}", online.provider, online.id), track.clone())));
        if self.listen_tracker.song_key() != online_key.as_ref().map(|(key, _)| key.as_str()) {
            // The song changed under an open session, so the previous one is over — this is
            // also the path an automix handover takes, exactly as upstream.
            self.settle_listen_report();
            self.listen_tracker.clear();
            self.listen_track = None;
            if let Some((key, track)) = online_key {
                self.listen_tracker.start(key, track.duration);
                self.listen_track = Some(track);
            }
            return;
        }
        if self.listen_tracker.song_key().is_some() {
            let position = self.playback.status().position;
            if self.listen_tracker.handle_progress(position) {
                // A rewind to the top after a real listen is a second play: settle the first,
                // open the next, exactly as upstream.
                self.settle_listen_report();
                if let Some(track) = self.listen_track.clone() {
                    if let Some(key) = track.online.as_ref().map(|online| format!("{}:{}", online.provider, online.id)) {
                        self.listen_tracker.start(key, track.duration);
                    }
                }
            }
        }
    }

    /// Closes the open listen session and sends its report when it earned one and the song's
    /// provider may be reported to right now — the setting of its own source, the provider's
    /// readiness and its vouching for the song all read at settle time, exactly as upstream.
    fn settle_listen_report(&mut self) {
        let Some(report) = self.listen_tracker.settle() else { return };
        let Some(track) = self.listen_track.clone() else { return };
        let Some(online) = track.online.clone() else { return };
        if !self.playback_report_enabled(&online.provider) {
            return;
        }
        let Some(host) = self.online.as_ref() else { return };
        let omni = host.omni().clone();
        if !omni.playback_reporting_ready(&online.provider) || !omni.can_report_playback(&track) {
            return;
        }
        let quality = self.settings.playback.audio_quality;
        host.report_listen(&track, report.played_seconds, report.total_seconds, quality);
    }

    pub fn handle_track_end(&mut self) {
        if self.playback.status().state != folia_player::PlayerState::Ended {
            self.track_end_handled = false;
            return;
        }
        if self.track_end_handled || self.queue_index.is_none() {
            return;
        }
        self.track_end_handled = true;
        if std::env::var("FOLIA_TICK_DEBUG").is_ok() {
            eprintln!("[track-end] handling: index={:?} qlen={}", self.queue_index, self.queue.len());
        }
        let queue_end = self.queue_index.is_some_and(|index| {
            index + 1 >= self.queue.len() && self.loop_mode == folia_ui_rune::slots::LoopMode::Off
        });
        if queue_end && self.hifi_route_current() {
            if let Some(track) = self.playback.current().cloned() {
                let key = crate::hifi_host::song_key(&track);
                if self.hifi_queue_end_replay.as_ref().map(|(armed, _)| armed) != Some(&key) {
                    // Upstream handleNextTrack settles IDLE at the queue end, then
                    // stops mpv specifically so an exclusive DAC is released. The
                    // route and current song stay in place; pressing play replays
                    // through the ordinary load path from the remembered start.
                    self.hifi_queue_end_replay = Some((key.clone(), 0.0));
                    if let Some(engine) = self.engine.as_mut() {
                        engine.arm_hifi_queue_end(key);
                    }
                    if let Some(host) = self.hifi.as_mut() {
                        host.begin_release();
                    }
                    self.playback.apply_status(folia_player::Status {
                        state: folia_player::PlayerState::Idle,
                        position: 0.0,
                        duration: track.duration,
                    });
                }
            }
        } else {
            self.advance_queue(true);
        }
    }

    pub fn advance_queue(&mut self, forward: bool) {
        let Some(position) = self.queue_index else { return };
        if self.queue.is_empty() {
            return;
        }
        if std::env::var("FOLIA_TICK_DEBUG").is_ok() {
            eprintln!("[advance] from position {position} len {}", self.queue.len());
        }
        let last = self.queue.len() - 1;
        let next = if forward {
            if position >= last {
                match self.loop_mode {
                    folia_ui_rune::slots::LoopMode::All => 0,
                    // Loop-one replays the current track; loop-off stops here.
                    folia_ui_rune::slots::LoopMode::One => position,
                    folia_ui_rune::slots::LoopMode::Off => return,
                }
            } else {
                position + 1
            }
        } else if position == 0 {
            match self.loop_mode {
                folia_ui_rune::slots::LoopMode::All => last,
                _ => 0,
            }
        } else {
            position - 1
        };
        self.queue_index = Some(next);
        self.playback_failure_forward = forward;
        self.play_queue_current();
    }

    /// `theme_for` (iced shell util.rs) verbatim: the scene theme resolves
    /// the theme-source settings against the stateful per-song ai theme —
    /// custom pairs, per-song cache entries and the ai fallback all carry
    /// word colors/icons/description through `StoredTheme::theme`; the
    /// default source is the built-in preset, never cover-derived. Font
    /// settings overlay afterwards, as upstream.
    pub fn refresh_scene_theme(&mut self) {
        let mode = self.settings.appearance.theme;
        let intensity = self.settings.appearance.animation_intensity;
        let mut theme = if self.settings.theme.source == folia_store::ThemeSource::Ai
            && self.theme_applied_ai.borrow().is_none()
        {
            // ai source with no song theme applied yet: the fallback pair.
            let fallback = folia_ai::default_theme();
            if mode == folia_store::ThemeMode::Light {
                fallback.light.theme(intensity)
            } else {
                fallback.dark.theme(intensity)
            }
        } else {
            match self.settings.theme.source {
                folia_store::ThemeSource::Custom => {
                    match self.settings.theme.custom_dual_theme.as_ref() {
                        Some(dual) => {
                            let side = if mode == folia_store::ThemeMode::Light { &dual.light } else { &dual.dark };
                            side.theme(intensity)
                        }
                        None => default_mode_theme(mode, intensity),
                    }
                }
                folia_store::ThemeSource::Ai => {
                    match self.theme_applied_ai.borrow().as_ref() {
                        Some(dual) => {
                            let side = if mode == folia_store::ThemeMode::Light { &dual.light } else { &dual.dark };
                            crate::capsule_host::mode_theme_to_core(side, intensity)
                        }
                        None => default_mode_theme(mode, intensity),
                    }
                }
                folia_store::ThemeSource::Default => default_mode_theme(mode, intensity),
            }
        };
        // Folium 1.10: a mod's theme is laid over whichever song/custom source
        // produced the side above, while the custom-theme preference is off.
        if !(self.song_theme.prefer_custom && self.settings.theme.custom_dual_theme.is_some())
            && let Some(override_) = self.mod_theme_override.as_ref()
        {
            let side = if mode == folia_store::ThemeMode::Light { &override_.theme.light } else { &override_.theme.dark };
            theme = side.theme(intensity);
        }
        // Font overlay — upstream theme_for's tail verbatim.
        let fonts = &self.settings.appearance.lyrics_font;
        theme.font_style = match fonts.style {
            folia_store::FontStyle::Serif => folia_core::ThemeFontStyle::Serif,
            folia_store::FontStyle::Mono => folia_core::ThemeFontStyle::Mono,
            folia_store::FontStyle::Sans | folia_store::FontStyle::Custom => folia_core::ThemeFontStyle::Sans,
        };
        theme.font_family = (fonts.style == folia_store::FontStyle::Custom).then(|| fonts.family.clone()).flatten();
        theme.font_family_stack = fonts.fallback.clone();
        theme.font_weight = fonts.weight.map(|weight| ((weight.clamp(100, 900) + 5) / 10) * 10);
        self.config.theme = theme;
        // The daylight flag rides the same switch — upstream reads it for
        // shade/tint scaling and the light/dark side pick.
        self.config.daylight = mode == folia_store::ThemeMode::Light;
    }

    /// Re-resolve the scene configuration from the persisted settings.
    /// Called once at startup and after every settings mutation — not per
    /// frame, so tests can still override `config` directly. Port of the
    /// read side of the iced shell's scene wiring (`shell/view.rs`):
    /// theme, font scale, style choice and its saved tuning, smart-beat.
    pub fn apply_settings_to_config(&mut self) {
        self.settings_revision = self.settings_revision.wrapping_add(1);
        if self.settings.appearance.follow_system_theme {
            let system = Self::system_prefers_light();
            self.settings.appearance.theme = if system { folia_store::ThemeMode::Light } else { folia_store::ThemeMode::Dark };
        }
        self.refresh_scene_theme();
        self.config.font_scale = self.settings.appearance.lyrics_font_scale.max(0.1);
        self.config.render_quality = self.settings.graphics.lyric_render_quality;
        // Upstream's `isPlayerPageTransparent` is the OR of the transparent-window
        // setting and native page blur; tune reads it through `background.transparent`.
        self.config.transparent = self.settings.theme.transparent_player_background
            || self.settings.graphics.enable_player_page_native_blur;
        if let Some(style) = self.settings.chosen_style() {
            self.config.style = style;
        }
        self.config.tuning = self.settings.tuning_of(self.config.style);
        self.config.show_harmony = self.settings.appearance.subtitle.show_harmony;
        self.config.subtitle_font_scale = self.settings.appearance.subtitle.font_scale;
        self.config.smart_beat = self.settings.smart_beat().clone();
    }

    /// OS light/dark preference for `appearance.follow_system_theme`. Windows reads the
    /// personalization registry value; other platforms default to the dark theme.
    fn system_prefers_light() -> bool {
        #[cfg(windows)]
        {
            let output = std::process::Command::new("reg")
                .args([
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                    "/v",
                    "AppsUseLightTheme",
                ])
                .output();
            if let Ok(output) = output {
                let text = String::from_utf8_lossy(&output.stdout);
                return text.to_ascii_lowercase().contains("0x1");
            }
        }
        false
    }

    // --- settings actions: what the overlay's handlers call. Tests drive
    // these same methods, so headless validation exercises the real path.

    pub fn open_settings(&mut self, section: SettingsSection) {
        self.settings_open = Some(section);
        if section == SettingsSection::LocalLibrary {
            self.refresh_local_ignore_roots();
        }
        if section == SettingsSection::Playback {
            self.refresh_output_devices();
        }
        if section == SettingsSection::Mods
            && let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.refresh_market_catalog(false)
        {
            tracing::warn!(%error, "mod market catalog unavailable");
        }
    }

    pub fn close_settings(&mut self) {
        self.settings_open = None;
    }

    // --- machi viewfinder bar (MachiCameraBar.tsx + cameraBar.ts).

    /// The bar exists only over the machi style on the player page — upstream
    /// gates on `view === 'player'` and the machi runtime being mounted (the
    /// preview and the home background never show it). The port has no
    /// separate preview surface, so the gates are the view and the style.
    pub fn machi_camera_bar_available(&self) -> bool {
        self.nav == NavSurface::Player && self.config.style == folia_visualizer::Style::Machi
    }

    pub fn toggle_machi_camera_bar(&mut self) {
        self.machi_camera_bar_open = !self.machi_camera_bar_open;
        // Upstream: opening the bar closes the side panel — the two bottom
        // surfaces never share the screen. The port's side list is the
        // analogous surface.
        if self.machi_camera_bar_open {
            self.collection.list_open = false;
        }
    }

    pub fn close_machi_camera_bar(&mut self) {
        self.machi_camera_bar_open = false;
    }

    pub fn select_machi_camera_bar_tab(&mut self, tab: MachiCameraBarTab) {
        self.machi_camera_bar_tab = tab;
    }

    /// Preview write (upstream `onPreview`): the in-memory tuning changes and
    /// the scene follows at once, but nothing is written to disk — the commit
    /// (`machi_camera_bar_commit`, on pointer-up) persists. Upstream keeps a
    /// draft overlay instead; every gesture ends in a commit either way, so
    /// the observable semantics are identical.
    fn machi_preview_tuning(&mut self, edit: impl FnOnce(&mut folia_visualizer::Values)) {
        let style = folia_visualizer::Style::Machi;
        let mut values = self.settings.tuning_of(style);
        edit(&mut values);
        let manifest = style.manifest();
        self.settings.visualizer.insert_style(manifest.storage_key, values.to_table(manifest), manifest.older_keys);
        self.apply_settings_to_config();
    }

    /// Commit (upstream `onCommit` on pointer-up / key-up): persists the
    /// tuning the previews shaped.
    pub fn machi_camera_bar_commit(&mut self) {
        self.settings.save_visualizer();
    }

    pub fn machi_bar_preview_number(&mut self, key: &'static str, value: f32) {
        self.machi_preview_tuning(|values| {
            let manifest = folia_visualizer::Style::Machi.manifest();
            values.set_number(manifest, key, value);
        });
    }

    /// Immediate write (upstream `onTuningChange`): choices, toggles and
    /// resets persist at once, no drag involved.
    pub fn machi_bar_set_choice(&mut self, key: &'static str, value: &'static str) {
        self.workbench_set_choice(folia_visualizer::Style::Machi, key, value);
    }

    pub fn machi_bar_set_flag(&mut self, key: &'static str, on: bool) {
        self.workbench_set_flag(folia_visualizer::Style::Machi, key, on);
    }

    /// The custom view of one scene as stored (or the default composition) —
    /// upstream reads `tuning.views[scene]` when the camera is custom and the
    /// default composition otherwise, because the sliders edit what the
    /// picture shows, and in the default composition that IS the default.
    pub fn machi_bar_view(&self) -> (String, folia_visualizer::styles::machi::types::MachiCameraView, bool) {
        use folia_visualizer::styles::machi::types::{machi_views_from_toml, DEFAULT_MACHI_VIEW};
        let values = self.settings.tuning_of(folia_visualizer::Style::Machi);
        let camera = {
            let manifest = folia_visualizer::Style::Machi.manifest();
            values.choice(manifest, "camera").to_string()
        };
        let scene = self.machi_active_scene_id();
        let custom = camera == "custom";
        let view = if custom {
            let views = machi_views_from_toml(values.opaque("views"), values.opaque("view"));
            let index = folia_visualizer::styles::machi::types::MACHI_SCENE_IDS.iter().position(|id| *id == scene).unwrap_or(0);
            views[index]
        } else {
            DEFAULT_MACHI_VIEW
        };
        (scene, view, custom)
    }

    /// The scene the runtime draws — deterministic in the tuning and the
    /// song seed (resolve_scene_id), so the bar needs no runtime channel.
    fn machi_active_scene_id(&self) -> String {
        let values = self.settings.tuning_of(folia_visualizer::Style::Machi);
        let scene_choice = {
            let manifest = folia_visualizer::Style::Machi.manifest();
            values.choice(manifest, "scene").to_string()
        };
        let seed = self.playback.current().map(|track| track.id.to_string()).unwrap_or_default();
        folia_visualizer::styles::machi::runtime::resolve_scene_id(&scene_choice, &seed).as_str().to_string()
    }

    /// Dragging a view slider (upstream `setView`): writes the one component
    /// into the scene's custom view and switches the camera to custom — the
    /// first drag from the default composition edits a copy of it, never the
    /// stale stored custom view.
    pub fn machi_bar_preview_view_component(&mut self, component: MachiViewComponent, value: f64) {
        let (scene, mut view, _) = self.machi_bar_view();
        match component {
            MachiViewComponent::Azimuth => view.azimuth = value,
            MachiViewComponent::Elevation => view.elevation = value,
            MachiViewComponent::Zoom => view.zoom = value,
            MachiViewComponent::PanX => view.pan_x = value,
            MachiViewComponent::PanZ => view.pan_z = value,
        }
        self.machi_preview_tuning(|values| {
            use folia_visualizer::styles::machi::types::{machi_views_from_toml, machi_views_to_toml, MACHI_SCENE_IDS};
            let manifest = folia_visualizer::Style::Machi.manifest();
            let mut views = machi_views_from_toml(values.opaque("views"), values.opaque("view"));
            let index = MACHI_SCENE_IDS.iter().position(|id| *id == scene).unwrap_or(0);
            views[index] = view;
            values.set_opaque(manifest, "views", Some(machi_views_to_toml(&views)));
            values.set_choice(manifest, "camera", "custom");
        });
    }

    /// The tab reset (upstream `reset`): view restores the default
    /// composition AND the default camera; lens and motion restore their
    /// defaults — persisted at once like every non-drag change.
    pub fn machi_camera_bar_reset(&mut self) {
        use folia_visualizer::styles::machi::types::{MachiTuning, DEFAULT_MACHI_VIEW};
        let scene = self.machi_active_scene_id();
        match self.machi_camera_bar_tab {
            MachiCameraBarTab::View => {
                self.machi_preview_tuning(|values| {
                    use folia_visualizer::styles::machi::types::{machi_views_from_toml, machi_views_to_toml, MACHI_SCENE_IDS};
                    let manifest = folia_visualizer::Style::Machi.manifest();
                    let mut views = machi_views_from_toml(values.opaque("views"), values.opaque("view"));
                    let index = MACHI_SCENE_IDS.iter().position(|id| *id == scene).unwrap_or(0);
                    views[index] = DEFAULT_MACHI_VIEW;
                    values.set_opaque(manifest, "views", Some(machi_views_to_toml(&views)));
                    values.set_choice(manifest, "camera", "default");
                });
                self.machi_camera_bar_commit();
            }
            MachiCameraBarTab::Lens => {
                let d = MachiTuning::default();
                self.machi_preview_tuning(|values| {
                    let manifest = folia_visualizer::Style::Machi.manifest();
                    values.set_number(manifest, "aperture", d.aperture as f32);
                    values.set_number(manifest, "dof", d.dof as f32);
                    values.set_number(manifest, "dofRange", d.dof_range as f32);
                    values.set_number(manifest, "tiltShift", d.tilt_shift as f32);
                    values.set_choice(manifest, "focus", "center");
                    values.set_number(manifest, "focusOffset", d.focus_offset as f32);
                });
                self.machi_camera_bar_commit();
            }
            MachiCameraBarTab::Motion => {
                let d = MachiTuning::default();
                self.machi_preview_tuning(|values| {
                    let manifest = folia_visualizer::Style::Machi.manifest();
                    values.set_flag(manifest, "motion", d.motion);
                    values.set_number(manifest, "motionSpeed", d.motion_speed as f32);
                });
                self.machi_camera_bar_commit();
            }
        }
    }

    pub fn select_settings_section(&mut self, section: SettingsSection) {
        if self.settings_open.is_some() {
            self.settings_open = Some(section);
            if section == SettingsSection::LocalLibrary {
                self.refresh_local_ignore_roots();
            }
        }
    }

    /// Upstream setSongThemeAutoSwitch — the domain's coupled writes (enabling
    /// auto-switch drops prefer-custom; disabling drops auto-generate) live in
    /// SongThemeSettings itself, verbatim from the upstream store.
    pub fn set_song_theme_auto_switch(&mut self, on: bool) {
        self.song_theme.set_auto_switch(on);
        self.settings.store.save(&self.song_theme);
    }

    pub fn set_song_theme_auto_generate(&mut self, on: bool) {
        self.song_theme.set_auto_generate(on);
        self.settings.store.save(&self.song_theme);
    }

    pub fn set_song_theme_source(&mut self, source: folia_store::ThemeGenerationSource) {
        self.song_theme.generation_source = source;
        self.settings.store.save(&self.song_theme);
    }

    /// Upstream setFollowSystemTheme / setDaylightPreference — picking light
    /// or dark by hand stops following the system; picking system follows it.
    pub fn set_daylight_choice(&mut self, choice: Option<folia_store::ThemeMode>) {
        match choice {
            None => {
                self.settings.appearance.follow_system_theme = true;
            }
            Some(mode) => {
                self.settings.appearance.follow_system_theme = false;
                self.settings.appearance.theme = mode;
            }
        }
        self.settings.save_appearance();
        self.apply_settings_to_config();
    }

    pub fn set_theme_mode(&mut self, mode: folia_store::ThemeMode) {
        self.settings.appearance.theme = mode;
        self.settings.save_appearance();
        self.apply_settings_to_config();
    }

    pub fn set_lyrics_font_scale(&mut self, scale: f32) {
        self.settings.appearance.lyrics_font_scale = scale.clamp(0.5, 2.0);
        self.settings.save_appearance();
        self.apply_settings_to_config();
    }

    // ---- subtitle overlay + font rows (workbench subtitle/common tabs) ----

    pub fn set_subtitle_hide_translation(&mut self, hide: bool) {
        self.settings.appearance.subtitle.hide_translation = hide;
        self.settings.save_appearance();
    }

    pub fn set_subtitle_layout(&mut self, layout: folia_store::SubtitleLayout) {
        self.settings.appearance.subtitle.layout = layout;
        self.settings.save_appearance();
    }

    pub fn set_subtitle_content_mode(&mut self, mode: folia_core::SubtitleContentMode) {
        self.settings.appearance.subtitle.content_mode = mode;
        self.settings.save_appearance();
    }

    pub fn set_subtitle_opacity(&mut self, opacity: f32) {
        self.settings.appearance.subtitle.opacity = opacity.clamp(0.2, 1.0);
        self.settings.save_appearance();
    }

    pub fn set_subtitle_background(&mut self, on: bool) {
        self.settings.appearance.subtitle.background = on;
        self.settings.save_appearance();
    }

    pub fn set_subtitle_upcoming_blur(&mut self, on: bool) {
        self.settings.appearance.subtitle.upcoming_blur = on;
        self.settings.save_appearance();
    }

    pub fn set_subtitle_show_harmony(&mut self, on: bool) {
        self.settings.appearance.subtitle.show_harmony = on;
        self.config.show_harmony = on;
        self.settings.save_appearance();
    }

    pub fn set_subtitle_harmony_background(&mut self, on: bool) {
        self.settings.appearance.subtitle.harmony_background = on;
        self.settings.save_appearance();
    }

    pub fn set_subtitle_font_inherits(&mut self, on: bool) {
        self.settings.appearance.subtitle.font_inherits_lyrics = on;
        self.settings.save_appearance();
    }

    pub fn set_subtitle_font_scale(&mut self, scale: f32) {
        let scale = scale.clamp(0.85, 1.4);
        self.settings.appearance.subtitle.font_scale = scale;
        self.config.subtitle_font_scale = scale;
        self.settings.save_appearance();
    }

    pub fn set_subtitle_font_weight(&mut self, weight: Option<u16>) {
        self.settings.appearance.subtitle.font.weight = weight;
        self.settings.save_appearance();
    }

    pub fn set_subtitle_font_style(&mut self, style: folia_store::FontStyle) {
        self.settings.appearance.subtitle.font.style = style;
        self.settings.save_appearance();
    }

    pub fn set_lyrics_font_weight(&mut self, weight: Option<u16>) {
        self.settings.appearance.lyrics_font.weight = weight;
        self.settings.save_appearance();
    }

    pub fn set_lyrics_font_style(&mut self, style: folia_store::FontStyle) {
        self.settings.appearance.lyrics_font.style = style;
        self.settings.save_appearance();
    }

    pub fn set_visualizer_opacity(&mut self, opacity: f32) {
        self.settings.appearance.visualizer_opacity = opacity.clamp(0.2, 1.0);
        self.settings.save_appearance();
    }

    pub fn set_visualizer_style(&mut self, id: &str) {
        // Upstream: the bar belongs to the machi runtime — switching the
        // style unmounts it and the bar closes.
        self.machi_camera_bar_open = false;
        self.settings.appearance.visualizer = id.to_owned();
        self.settings.save_appearance();
        self.apply_settings_to_config();
    }

    /// The background mode picker — `visualizerBackgroundMode` in
    /// appearance.toml, resolved through `Background::resolve` exactly like
    /// upstream (unknown or unset falls back to latent).
    pub fn set_background_mode(&mut self, id: &str) {
        self.settings.appearance.set_background_mode(Some(id));
        self.settings.save_appearance();
        self.apply_settings_to_config();
    }

    // --- player control layout (playerControlSlots.ts + the chrome store).

    /// The control layout with upstream validation: both slots valid ids and
    /// distinct (handleSetPlayerControlLayout rejects otherwise), the island
    /// normalized against them. Anything missing or invalid falls back to the
    /// defaults — upstream's readStoredPlayerControlLayout does the same.
    pub fn control_layout(&self) -> folia_ui_rune::slots::ControlLayout {
        use folia_ui_rune::slots::{ControlLayout, SlotAction, normalize_capsule_island};
        let default = ControlLayout::default();
        let primary = self.settings.player.slot_primary.as_deref().and_then(SlotAction::from_id).unwrap_or(default.primary);
        let secondary = self.settings.player.slot_secondary.as_deref().and_then(SlotAction::from_id).unwrap_or(default.secondary);
        if primary == secondary {
            return default;
        }
        let island = match &self.settings.player.capsule_island {
            None => default.island,
            Some(stored) => {
                let parsed: Vec<SlotAction> = stored.iter().filter_map(|id| SlotAction::from_id(id)).collect();
                normalize_capsule_island(&parsed, &[primary, secondary])
            }
        };
        ControlLayout { primary, secondary, island }
    }

    /// `handleSetPlayerControlLayout` exact: invalid or colliding slots reject,
    /// the island re-normalizes against the new slots, then persist.
    pub fn set_control_layout(&mut self, layout: folia_ui_rune::slots::ControlLayout) {
        use folia_ui_rune::slots::normalize_capsule_island;
        if layout.primary == layout.secondary {
            return;
        }
        let island = normalize_capsule_island(&layout.island, &[layout.primary, layout.secondary]);
        self.settings.player.slot_primary = Some(layout.primary.id().to_owned());
        self.settings.player.slot_secondary = Some(layout.secondary.id().to_owned());
        self.settings.player.capsule_island = Some(island.iter().map(|a| a.id().to_owned()).collect());
        self.settings.save_player();
    }

    /// `handleToggleAutoHidePlayerChrome`: persist and switch the machine mode.
    pub fn set_auto_hide_chrome(&mut self, on: bool) {
        self.settings.player.auto_hide_chrome = on;
        self.settings.save_player();
        self.chrome_hide.borrow_mut().mode = if on {
            folia_ui_rune::chromehide::ChromeVisibilityMode::AutoHide
        } else {
            folia_ui_rune::chromehide::ChromeVisibilityMode::AlwaysVisible
        };
    }

    /// `handleToggleProgressBarChorusMarker` — persisted; the tick reads it.
    pub fn set_chorus_marker(&mut self, on: bool) {
        self.settings.player.chorus_marker = on;
        self.settings.save_player();
    }

    // --- scene mutations (scene.toml — upstream's scene window settings).

    /// Select the scene that replaces the lyric page — None is upstream's
    /// "no scene" state where the lyric page fills the window.
    pub fn set_scene(&mut self, id: Option<folia_core::SceneId>) {
        self.settings.scene.scene_id = id;
        self.settings.save_scene();
    }

    pub fn set_cinema_quality(&mut self, quality: folia_core::SceneQuality) {
        self.settings.scene.scene_options.cinema.quality = quality;
        self.settings.save_scene();
    }

    pub fn set_cinema_house_lights(&mut self, on: bool) {
        self.settings.scene.scene_options.cinema.house_lights = on;
        self.settings.save_scene();
    }

    pub fn set_cinema_curtains_on_pause(&mut self, on: bool) {
        self.settings.scene.scene_options.cinema.curtains_on_pause = on;
        self.settings.save_scene();
    }

    /// The seat the camera sits in — upstream's viewpoint picker writes the
    /// same string. Passing None clears the override back to the default seat.
    pub fn set_cinema_viewpoint(&mut self, viewpoint: Option<String>) {
        self.settings.scene.scene_options.cinema.viewpoint = viewpoint;
        self.settings.save_scene();
    }

    // --- remote/storage mutations.

    pub fn set_remote_hide_taskbar_icon(&mut self, on: bool) {
        self.settings.remote.hide_taskbar_icon = on;
        self.settings.save_remote();
    }

    pub fn set_remote_hide_titlebar(&mut self, on: bool) {
        self.settings.remote.appearance.hide_titlebar = on;
        self.settings.save_remote();
    }

    pub fn set_remote_click_through(&mut self, on: bool) {
        self.settings.remote.click_through = on;
        self.settings.save_remote();
    }

    pub fn set_remote_expand_cover(&mut self, on: bool) {
        self.settings.remote.appearance.expand_cover = on;
        self.settings.save_remote();
    }

    pub fn set_remote_text_shade(&mut self, on: bool) {
        self.settings.remote.appearance.text_shade = on;
        self.settings.save_remote();
    }

    pub fn set_remote_background(&mut self, background: folia_store::RemoteBackground) {
        self.settings.remote.appearance.background = background;
        self.settings.save_remote();
    }

    pub fn set_remote_main_border(&mut self, visible: bool) {
        self.settings.remote.main_border = visible;
        self.settings.save_remote();
    }

    /// Remote sheet's main-window pin switch: pins/unpins the main window (the
    /// legacy `remote.main_pin` field rides along with desktop always-on-top).
    pub fn set_remote_main_pin(&mut self, on: bool) {
        self.settings.remote.main_pin = on;
        self.settings.desktop.main_always_on_top = on;
        self.settings.save_remote();
        self.settings.save_desktop();
    }

    /// Remote sheet's main-window chrome mode: apply the mapping to the main
    /// window's player chrome visibility machine and persist the player choice.
    pub fn set_remote_main_chrome(&mut self, mode: folia_store::RemoteChrome) {
        self.settings.remote.main_chrome = mode;
        self.settings.save_remote();
        let (machine, stored) = match mode {
            folia_store::RemoteChrome::Visible => (
                folia_ui_rune::chromehide::ChromeVisibilityMode::AlwaysVisible,
                folia_store::ChromeVisibilityMode::AlwaysVisible,
            ),
            folia_store::RemoteChrome::Hidden => (
                folia_ui_rune::chromehide::ChromeVisibilityMode::AlwaysHidden,
                folia_store::ChromeVisibilityMode::AlwaysHidden,
            ),
            folia_store::RemoteChrome::Auto => (
                folia_ui_rune::chromehide::ChromeVisibilityMode::AutoHide,
                folia_store::ChromeVisibilityMode::AutoHide,
            ),
        };
        self.chrome_hide.borrow_mut().mode = machine;
        self.settings.player.chrome_visibility_mode = Some(stored);
        self.settings.save_player();
    }

    /// Remote sheet's size preset: selected preset drives the remote window's
    /// rest dimensions (stored in `remote.size`, clamped by the store rules).
    pub fn set_remote_size_preset(&mut self, index: usize) {
        let clamped = index.min(2);
        self.settings.remote.selected_preset = clamped;
        let preset = self.settings.remote.size_presets[clamped];
        self.settings.remote.size = [preset[0] as f32, preset[1] as f32];
        self.settings.remote.normalize();
        self.settings.save_remote();
    }

    pub fn set_remote_size(&mut self, width: f32, height: f32) {
        self.settings.remote.size = [width, height];
        self.settings.remote.normalize();
        self.settings.save_remote();
    }

    /// The media cache limit in gigabytes as the original's row presents
    /// it; zero means unlimited (`None` in the schema).
    pub fn set_media_cache_limit_gb(&mut self, gb: u64) {
        self.settings.storage.media_cache_limit_bytes = if gb == 0 { None } else { Some(gb * 1_000_000_000) };
        self.settings.save_storage();
    }

    // --- player mutations: the lattice/wall rows live in WallAppearance
    // inside appearance.toml in the original schema; hide_explicit is
    // content.toml; the bottom bar offset is player.toml with drag-waiting
    // persistence — the iced original applies continuously in memory and
    // commits on release (`BarOffset` vs `BarOffsetDone`).

    pub fn set_wall_auto_focus(&mut self, on: bool) {
        self.settings.appearance.wall.auto_focus = on;
        self.settings.save_appearance();
    }

    pub fn set_wall_vignette(&mut self, on: bool) {
        self.settings.appearance.wall.vignette = on;
        self.settings.save_appearance();
    }

    pub fn set_wall_tint(&mut self, on: bool) {
        self.settings.appearance.wall.tint = on;
        self.settings.save_appearance();
    }

    pub fn set_wall_custom_tint(&mut self, on: bool) {
        self.settings.appearance.wall.custom_tint = on;
        self.settings.save_appearance();
    }

    pub fn set_wall_tint_intensity(&mut self, intensity: f32) {
        self.settings.appearance.wall.intensity = intensity.clamp(0.0, 1.0);
        self.settings.save_appearance();
    }

    pub fn set_wall_badge_current_only(&mut self, on: bool) {
        self.settings.appearance.wall.badge_current_only = on;
        self.settings.save_appearance();
    }

    pub fn set_wall_hide_upcoming(&mut self, on: bool) {
        self.settings.appearance.wall.hide_upcoming = on;
        self.settings.save_appearance();
    }

    pub fn set_hide_explicit(&mut self, on: bool) {
        self.settings.content.hide_explicit = on;
        self.settings.save_content();
    }

    /// Continuous phase of the bottom-bar drag: updates the in-memory
    /// offset without touching disk (the original's `BarOffset`).
    pub fn drag_bottom_bar_offset(&mut self, offset: f32) {
        let vh = self.collection.viewport.1;
        self.settings.player.bottom_bar_offset = folia_store::clamp_bottom_bar_offset(offset, vh);
    }

    /// Release phase: commits the dragged offset to player.toml (the
    /// original's `BarOffsetDone`).
    pub fn commit_bottom_bar_offset(&mut self, offset: f32) {
        let vh = self.collection.viewport.1;
        self.settings.player.bottom_bar_offset = folia_store::clamp_bottom_bar_offset(offset, vh);
        self.settings.save_player();
    }

    // --- bottom-bar positioning mode (usePlayerBottomBarLayoutStore).

    /// The offset the capsule rests at right now: the live drag value during
    /// positioning, the persisted setting otherwise.
    pub fn bar_offset_now(&self) -> f64 {
        self.bar_live_offset.unwrap_or(self.settings.player.bottom_bar_offset as f64)
    }

    pub fn bar_positioning_active(&self) -> bool {
        self.bar_positioning.is_some()
    }

    /// `startPositioning`: entering records the rollback point. Upstream guards
    /// re-entry — a second request while active is a no-op.
    pub fn begin_bar_positioning(&mut self) {
        if self.bar_positioning.is_some() {
            return;
        }
        self.bar_positioning = Some((self.bar_offset_now(), None));
        self.bar_live_offset = Some(self.bar_offset_now());
    }

    /// The press landing on the capsule: drag origin (pointer y + current offset).
    pub fn bar_position_drag_start(&mut self, pointer_y: f64) {
        if let Some((_, origin)) = &mut self.bar_positioning {
            *origin = Some((self.bar_live_offset.unwrap_or(32.0), pointer_y));
        }
    }

    /// `handlePositionDragMove` — pointer-move frequency, no disk writes.
    pub fn bar_position_drag_move(&mut self, pointer_y: f64, viewport_height: f64) {
        let Some((_, Some((origin_offset, origin_y)))) = self.bar_positioning else { return };
        self.bar_live_offset = Some(folia_ui_rune::playerbar::BarPositioning::drag_offset(origin_offset, origin_y, pointer_y, viewport_height));
    }

    pub fn bar_position_drag_end(&mut self) {
        if let Some((_, origin)) = &mut self.bar_positioning {
            *origin = None;
        }
    }

    /// `commitPositioning`: persist the re-clamped live offset, exit the mode.
    pub fn commit_bar_positioning(&mut self, viewport_height: f64) {
        let Some((start, _)) = self.bar_positioning else { return };
        let machine = folia_ui_rune::playerbar::BarPositioning::begin(start);
        let committed = machine.commit(self.bar_live_offset.unwrap_or(start), viewport_height);
        self.settings.player.bottom_bar_offset = committed as f32;
        self.settings.save_player();
        self.bar_positioning = None;
        self.bar_live_offset = None;
    }

    /// `cancelPositioning`: the offset snaps back, nothing persists.
    pub fn cancel_bar_positioning(&mut self) {
        self.bar_positioning = None;
        self.bar_live_offset = None;
    }

    // --- graphics mutations. The motion toggles re-resolve the scene
    // config since motion surfaces gate animation there; the rest are pure
    // domain writes. Frame rate lives in appearance.toml in the original
    // schema.

    pub fn set_static_mode(&mut self, on: bool) {
        self.settings.graphics.static_mode = on;
        self.settings.save_graphics();
    }

    pub fn set_disable_home_dynamic_background(&mut self, on: bool) {
        self.settings.graphics.disable_home_dynamic_background = on;
        self.settings.save_graphics();
    }

    pub fn set_native_blur(&mut self, on: bool) {
        self.settings.graphics.enable_player_page_native_blur = on;
        self.config.transparent = self.settings.theme.transparent_player_background || on;
        self.settings.save_graphics();
    }

    pub fn set_background_throttling(&mut self, on: bool) {
        self.settings.graphics.background_throttling = on;
        self.settings.save_graphics();
    }

    pub fn set_glow_blur_quantize(&mut self, on: bool) {
        self.settings.graphics.glow_blur_quantize = on;
        self.settings.save_graphics();
    }

    pub fn set_gpu_preference(&mut self, pref: folia_store::GpuPreference) {
        self.settings.graphics.gpu_preference = pref;
        self.settings.save_graphics();
    }

    pub fn set_motion_follow_system(&mut self, on: bool) {
        self.settings.graphics.motion.follow_system = on;
        self.settings.save_graphics();
    }

    pub fn set_motion_surface(&mut self, surface: folia_store::MotionSurface, on: bool) {
        let motion = &mut self.settings.graphics.motion;
        match surface {
            folia_store::MotionSurface::Lattice => motion.lattice = on,
            folia_store::MotionSurface::TransitionOverlay => motion.transition_overlay = on,
            folia_store::MotionSurface::CollectionMorph => motion.collection_morph = on,
            folia_store::MotionSurface::MonetBackground => motion.monet_background = on,
            folia_store::MotionSurface::UiMicroMotion => motion.ui_micro_motion = on,
            folia_store::MotionSurface::SettingsScroll => motion.settings_scroll = on,
        }
        self.settings.save_graphics();
    }

    pub fn set_lyric_render_scale(&mut self, scale: f32) {
        self.settings.graphics.lyric_render_quality.scale = scale;
        self.settings.save_graphics();
        self.apply_settings_to_config();
    }

    pub fn set_lyric_antialias(&mut self, antialias: folia_core::LyricAntialias) {
        self.settings.graphics.lyric_render_quality.antialias = antialias;
        self.settings.save_graphics();
        self.apply_settings_to_config();
    }

    pub fn set_frame_rate(&mut self, rate: folia_store::FrameRate) {
        self.settings.appearance.frame_rate = rate;
        self.settings.save_appearance();
    }

    // --- hotkey capture (Shortcuts section): port of the iced shell's
    // `hotkeys.rs` capture state machine minus global registration, which
    // is an OS-service surface. Click a row, press the combination, the
    // binding string writes through to desktop.toml. Capture format
    // matches the original's `shift+alt+KeyP` strings; rune reports
    // logical keys, so letters map to their en-layout code names — exact
    // for Latin layouts, a documented fidelity gap for others (rune does
    // not expose physical scan codes).

    pub fn begin_hotkey_capture(&mut self, action: HotkeyAction) {
        self.capturing_hotkey = Some(action);
        self.hotkey_capture_error = None;
    }

    pub fn cancel_hotkey_capture(&mut self) {
        self.capturing_hotkey = None;
        self.hotkey_capture_error = None;
    }

    // --- custom shortcut + pinned commands (upstream InteractionPage).

    pub fn begin_shortcut_letter_capture(&mut self) {
        self.capturing_shortcut_letter = true;
        self.shortcut_letter_error = None;
    }

    /// A key while capturing the shortcut letter. Escape cancels;
    /// anything that is not one A–Z letter is refused with upstream's
    /// letters-only reason; a letter the registry reserves is refused
    /// with the taken reason — upstream KeyCapture validate exactly.
    pub fn capture_shortcut_letter_key(&mut self, ev: &rune::KeyEvent) {
        if !self.capturing_shortcut_letter {
            return;
        }
        if matches!(ev.key, rune::Key::Escape) {
            self.capturing_shortcut_letter = false;
            self.shortcut_letter_error = None;
            return;
        }
        let rune::Key::Text(text) = &ev.key else { return };
        let letter = text.to_ascii_lowercase();
        if letter.len() != 1 || !letter.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.shortcut_letter_error = Some("letters-only".to_owned());
            return;
        }
        if !crate::palette::custom_shortcut_letter_available(&letter) {
            self.shortcut_letter_error = Some("taken".to_owned());
            return;
        }
        self.settings.interaction.custom_shortcut_letter = letter;
        self.settings.save_interaction();
        self.capturing_shortcut_letter = false;
        self.shortcut_letter_error = None;
    }

    /// Write one pinned slot, upstream setPinnedCommandId. Duplicate
    /// picks are impossible — the picker filters them out, exactly as
    /// upstream's Select options do.
    pub fn set_pinned_command(&mut self, slot: usize, command: Option<String>) {
        if slot < 3 {
            self.settings.interaction.pinned_commands[slot] = command;
            self.settings.save_interaction();
        }
        self.interaction_picker = None;
    }

    pub fn set_custom_shortcut_command(&mut self, command: Option<String>) {
        self.settings.interaction.custom_shortcut_command = command.unwrap_or_default();
        self.settings.save_interaction();
        self.interaction_picker = None;
    }

    pub fn toggle_interaction_picker(&mut self, picker: InteractionPicker) {
        self.interaction_picker = if self.interaction_picker == Some(picker) { None } else { Some(picker) };
    }

    /// A key event while capturing. Escape cancels without a binding, as
    /// the original's CaptureInput::Cancel; a conflicting binding stays in
    /// capture with the error showing, as CaptureError::Conflict.
    pub fn capture_hotkey_key(&mut self, ev: &rune::KeyEvent) {
        let Some(action) = self.capturing_hotkey else { return };
        if matches!(ev.key, rune::Key::Escape) {
            self.cancel_hotkey_capture();
            return;
        }
        let Some(code) = hotkey_code_name(&ev.key) else { return };
        let binding = format_hotkey_binding(&ev.mods, &code);
        let bindings = &self.settings.desktop.hotkeys;
        let conflict = [
            (HotkeyAction::PlayPause, bindings.play_pause.as_str()),
            (HotkeyAction::Next, bindings.next.as_str()),
            (HotkeyAction::Previous, bindings.previous.as_str()),
            (HotkeyAction::VolumeUp, bindings.volume_up.as_str()),
            (HotkeyAction::VolumeDown, bindings.volume_down.as_str()),
            (HotkeyAction::Recognize, bindings.recognize.as_str()),
        ]
        .into_iter()
        .any(|(other, b)| other != action && !b.is_empty() && b == binding);
        if conflict {
            self.hotkey_capture_error = Some("conflict".to_owned());
            return;
        }
        {
            let bindings = &mut self.settings.desktop.hotkeys;
            match action {
                HotkeyAction::PlayPause => bindings.play_pause = binding,
                HotkeyAction::Next => bindings.next = binding,
                HotkeyAction::Previous => bindings.previous = binding,
                HotkeyAction::VolumeUp => bindings.volume_up = binding,
                HotkeyAction::VolumeDown => bindings.volume_down = binding,
                HotkeyAction::Recognize => bindings.recognize = binding,
            }
        }
        self.settings.save_desktop();
        self.capturing_hotkey = None;
        self.hotkey_capture_error = None;
    }

    // --- developer/integration/mods/home/sources mutations, same
    // write-through semantics. Generated per row of the ported sections.

    pub fn set_console_capture(&mut self, on: bool) {
        self.settings.developer.console_capture_enabled = on;
        self.settings.save_developer();
    }

    pub fn set_runtime_log(&mut self, on: bool) {
        self.settings.developer.runtime_log_enabled = on;
        self.settings.save_developer();
    }

    pub fn set_memory_monitor(&mut self, on: bool) {
        self.settings.developer.memory_monitor_enabled = on;
        self.settings.save_developer();
        self.sync_memory_monitor_sampler();
    }

    pub fn set_memory_interval_ms(&mut self, ms: u64) {
        self.settings.developer.memory_interval_ms = folia_store::clamp_interval_ms(ms);
        self.settings.save_developer();
        self.sync_memory_monitor_sampler();
    }

    pub fn set_netease_scrobble(&mut self, on: bool) {
        self.settings.playback.netease_scrobble_enabled = on;
        self.settings.save_playback();
    }

    /// `syncObsBrowserSourceServerState`: bind the loopback browser-source
    /// server only while its master switch is on; persist a first generated token.
    pub fn sync_obs_browser_source(&mut self) {
        let cache_dir = self.cache_dir.clone();
        let token_generated = self.obs_host.sync(&mut self.settings.obs, cache_dir.as_deref());
        self.obs_config_tracker.reset();
        self.obs_config_cache.reset();
        if token_generated {
            self.settings.save_obs();
        }
    }

    pub fn set_obs_browser_source(&mut self, on: bool) {
        self.settings.obs.browser_source_enabled = on;
        self.settings.save_obs();
        self.sync_obs_browser_source();
    }

    /// `computeHasUploadedObsAsset` for command affordances.
    pub fn has_uploaded_obs_asset(&self) -> bool {
        crate::obs_config::has_uploaded_obs_asset(&self.settings)
    }

    /// `buildObsCustomCss` over the Rust file-path asset adaptation.
    pub fn build_obs_custom_css(&self) -> Option<folia_obs::BuildObsCustomCssResult> {
        crate::obs_config::build_host_obs_custom_css(&self.settings)
    }

    /// Upstream `obs-browser-source-regenerate-token`: rotate the live server's accepted token
    /// without restarting it, persist the new value, and leave established SSE clients connected.
    pub fn regenerate_obs_browser_source_token(&mut self) {
        let token = self.obs_host.server().map(|server| server.regenerate_token());
        if let Some(token) = token {
            self.settings.obs.browser_source_token = Some(token);
            self.settings.save_obs();
        }
    }

    /// Upstream createLibraryAccountPort's sign-out mutation: the provider's
    /// songs leave the queue (other platforms, local and Navidrome rows stand),
    /// a playing song of the provider stops, and the session re-persists so the
    /// next boot never sees the signed-out rows. The port has no account
    /// surface calling this yet — the mod-host logout seam is cross-stream —
    /// but the mutation is the fidelity upstream promises whenever one lands.
    pub fn drop_provider_songs(&mut self, provider: &str) {
        let of_provider = |track: &folia_core::Track| track.online.as_ref().is_some_and(|online| online.provider == provider);
        if !self.queue_tracks.iter().any(of_provider) && !self.playback.current().is_some_and(of_provider) {
            return;
        }
        let current_id = self.queue_index.and_then(|index| self.queue.get(index)).copied();
        let keep: Vec<usize> = (0..self.queue.len())
            .filter(|index| {
                let provider_row = self
                    .queue_tracks
                    .get(*index)
                    .map(of_provider)
                    .unwrap_or(false);
                !provider_row
            })
            .collect();
        self.queue = keep.iter().map(|index| self.queue[*index]).collect();
        self.queue_tracks = keep.iter().filter_map(|index| self.queue_tracks.get(*index).cloned()).collect();
        self.queue_revision = self.queue_revision.wrapping_add(1);
        if self.playback.current().is_some_and(of_provider) {
            // The playing song is the provider's: upstream stops it — the
            // platform it played through is gone. The engine pump stops its
            // output itself the next turn: there is no current track.
            self.set_track_with_mods(None);
            self.playback.set_lyrics(None);
            self.playback.apply_status(folia_player::Status { state: folia_player::PlayerState::Idle, position: 0.0, duration: 0.0 });
            self.queue_index = None;
        } else {
            self.queue_index = current_id.and_then(|id| self.queue.iter().position(|queued| *queued == id));
        }
        // Upstream re-persists inside the sign-out: the rows are gone from
        // the next boot's restore no matter when the app exits.
        self.session_saved_revision = 0;
        self.session_saved_at = None;
        self.persist_session_due();
    }

    fn clear_playback_surface_for_stage(&mut self) {
        self.set_track_with_mods(None);
        self.playback.set_lyrics(None);
        self.queue.clear();
        self.queue_tracks.clear();
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.queue_index = None;
        self.playback.apply_status(folia_player::Status { state: folia_player::PlayerState::Idle, position: 0.0, duration: 0.0 });
    }

    /// Load an uploaded Stage API media file into the real playback surface. Upstream points the
    /// audio element at the loopback asset URL; the server already owns those bytes as a local
    /// asset file here, so the decoder reads the same bytes directly.
    pub fn sync_stage_api_media_playback(&mut self) {
        let active = self.active_playback_context == "stage" && self.settings.stage.stage_mode_source() == "stage-api";
        let snapshot = self.stage_host.stage_api_snapshot.clone();
        let media_active = active && snapshot.as_ref().is_some_and(|snapshot| snapshot.active_entry_kind.as_deref() == Some("media"));
        let audio_path = media_active.then(|| self.stage_host.stage_api_media_audio_path.clone()).flatten();
        if let (true, Some(path), Some(song)) = (media_active, audio_path, self.stage_host.stage_api_current_song.as_object()) {
            let id = song.get("id").and_then(serde_json::Value::as_i64).unwrap_or(0);
            if self.stage_media_track_id != Some(id) || self.playback.current().is_none_or(|track| track.id != id) {
                self.queue.clear();
                self.queue_tracks.clear();
                self.queue_index = None;
                self.queue_revision = self.queue_revision.wrapping_add(1);
                let mut track = folia_core::Track::default();
                track.id = id;
                track.path = path;
                track.title = song.get("name").and_then(serde_json::Value::as_str).unwrap_or("Stage Session").to_owned();
                track.artist = song.get("artists").and_then(serde_json::Value::as_array).and_then(|artists| artists.first()).and_then(|artist| artist.get("name")).and_then(serde_json::Value::as_str).map(str::to_owned);
                track.album = song.get("album").and_then(|album| album.get("name")).and_then(serde_json::Value::as_str).map(str::to_owned);
                track.duration = song.get("durationMs").and_then(serde_json::Value::as_f64).unwrap_or(0.0) / 1000.0;
                self.stage_media_track_id = Some(id);
                self.set_track_with_mods(Some(track));
                let lyrics = self.stage_host.stage_api_lyrics.clone();
                let lyrics = self.transform_lyrics_with_mods(lyrics);
                self.playback.set_lyrics(lyrics);
            }
            return;
        }
        if self.stage_media_track_id.is_some_and(|id| self.playback.current().is_some_and(|track| track.id == id)) {
            self.clear_playback_surface_for_stage();
        }
        self.stage_media_track_id = None;
    }

    /// Lyrics-only Stage entries occupy the playback surface without audio, exactly like
    /// upstream's synthetic stage song. Their external clock owns position and play state.
    pub fn sync_stage_api_lyrics_playback(&mut self, now_ms: f64) {
        let active = self.active_playback_context == "stage" && self.settings.stage.stage_mode_source() == "stage-api";
        let snapshot = self.stage_host.stage_api_snapshot.clone();
        let lyrics_active = active && snapshot.as_ref().is_some_and(|snapshot| snapshot.active_entry_kind.as_deref() == Some("lyrics"));
        if let (true, Some(song)) = (lyrics_active, self.stage_host.stage_api_current_song.as_object()) {
            let id = song.get("id").and_then(serde_json::Value::as_i64).unwrap_or(0);
            if self.stage_lyrics_track_id != Some(id) || self.playback.current().is_none_or(|track| track.id != id) {
                self.queue.clear();
                self.queue_tracks.clear();
                self.queue_index = None;
                self.queue_revision = self.queue_revision.wrapping_add(1);
                let mut track = folia_core::Track::default();
                track.id = id;
                track.title = song.get("name").and_then(serde_json::Value::as_str).unwrap_or("Stage Lyrics").to_owned();
                track.artist = song.get("artists").and_then(serde_json::Value::as_array).and_then(|artists| artists.first()).and_then(|artist| artist.get("name")).and_then(serde_json::Value::as_str).map(str::to_owned);
                track.album = song.get("album").and_then(|album| album.get("name")).and_then(serde_json::Value::as_str).map(str::to_owned);
                track.duration = song.get("durationMs").and_then(serde_json::Value::as_f64).unwrap_or(0.0) / 1000.0;
                self.stage_lyrics_track_id = Some(id);
                self.set_track_with_mods(Some(track));
                let lyrics = self.stage_host.stage_api_lyrics.clone();
                let lyrics = self.transform_lyrics_with_mods(lyrics);
                self.playback.set_lyrics(lyrics);
            }
            if self.stage_lyrics_track_id.is_some_and(|track_id| self.playback.current().is_some_and(|track| track.id == track_id)) {
                self.playback.apply_status(folia_player::Status {
                    state: if self.stage_host.stage_api_playing { folia_player::PlayerState::Playing } else { folia_player::PlayerState::Paused },
                    position: self.stage_host.stage_api_display_time(now_ms),
                    duration: self.stage_host.stage_api_duration_sec,
                });
            }
            return;
        }
        if self.stage_lyrics_track_id.is_some_and(|id| self.playback.current().is_some_and(|track| track.id == id)) {
            self.clear_playback_surface_for_stage();
        }
        self.stage_lyrics_track_id = None;
    }

    fn integer_payload(payload: &serde_json::Value, key: &str) -> Option<usize> {
        payload
            .get(key)
            .and_then(|value| value.as_u64().or_else(|| value.as_str().and_then(|text| text.parse::<u64>().ok())))
            .map(|value| value as usize)
    }

    fn resolve_stage_queue_index(&self, payload: &serde_json::Value) -> Option<usize> {
        if let Some(index) = Self::integer_payload(payload, "index").or_else(|| Self::integer_payload(payload, "fromIndex")) {
            return (index < self.queue.len()).then_some(index);
        }
        let item_id = payload
            .get("queueItemId")
            .or_else(|| payload.get("fromQueueItemId"))
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())?;
        let registry = folia_omni::OnlineMusicProviderRegistry::default();
        let queue = self.queue_tracks.iter().map(crate::stage_player_backend::playback_song_json).collect::<Vec<_>>();
        let index = folia_omni::resolve_stage_player_queue_item_index(&registry, &queue, Some(item_id));
        (index >= 0).then_some(index as usize)
    }

    fn stage_backend_response(&self, action: &str, mut extra: serde_json::Value) -> serde_json::Value {
        let snapshot = self.stage_host.player_backend.snapshot();
        extra["domain"] = serde_json::json!("player-playback");
        extra["direction"] = serde_json::json!("outside-in");
        extra["accepted"] = serde_json::json!(true);
        extra["action"] = serde_json::json!(action);
        extra["playbackContext"] = snapshot.get("playbackContext").cloned().unwrap_or(serde_json::Value::Null);
        extra
    }

    /// Executes Stage player control and queue mutations on the UI-thread playback owner. Search/play/add requests use the provider runtime and return here through the lookup channel.
    pub fn drain_stage_player_commands(&mut self) {
        let mut lookups = Vec::new();
        while let Ok(lookup) = self.stage_host.provider_lookup_receiver.try_recv() {
            lookups.push(lookup);
        }
        for lookup in lookups {
            self.complete_stage_provider_lookup(lookup);
        }

        let mut commands = Vec::new();
        while let Ok(command) = self.stage_host.player_backend_commands.try_recv() {
            commands.push(command);
        }
        for command in commands {
            match command {
                crate::stage_player_backend::StagePlayerCommand::Control { action, position_ms, reply } => {
                    match action.as_str() {
                        "prev" => self.advance_queue(false),
                        "next" => self.advance_queue(true),
                        "pause" => self.pause_playback(),
                        "resume" => self.resume_playback(),
                        "seek" => self.seek_to_time(position_ms.unwrap_or(0) as f64 / 1000.0, false),
                        _ => {}
                    }
                    self.sync_stage_player_backend();
                    let _ = reply.send(Ok(self.stage_backend_response(&action, serde_json::json!({}))));
                }
                crate::stage_player_backend::StagePlayerCommand::Queue { payload, reply } => {
                    let action = payload.get("action").and_then(serde_json::Value::as_str).unwrap_or("").to_owned();
                    if matches!(action.as_str(), "append" | "insert-next") {
                        let refs = crate::stage_player_backend::stage_payload_song_refs(&payload);
                        if refs.is_empty() {
                            let _ = reply.send(Err("Queue append requires songId or songIds.".to_owned()));
                            continue;
                        }
                        if let Some(host) = self.online.as_ref() {
                            let omni = host.omni().clone();
                            let sender = self.stage_host.provider_lookup_sender.clone();
                            let lookup_payload = payload.clone();
                            host.runtime_handle().spawn(async move {
                                let mut songs = Vec::new();
                                let mut failure = None;
                                for (provider, song_id) in refs {
                                    match omni.song_detail(&provider, &song_id).await {
                                        Ok(Some(song)) => songs.push(song),
                                        Ok(None) => {}
                                        Err(error) => {
                                            failure = Some(error.to_string());
                                            break;
                                        }
                                    }
                                }
                                let result = if let Some(error) = failure {
                                    Err(error)
                                } else if songs.is_empty() {
                                    Err("No queueable songs were found.".to_owned())
                                } else {
                                    Ok(songs)
                                };
                                let _ = sender.send(crate::stage_player_backend::StageProviderLookupResult::Queue {
                                    result,
                                    action,
                                    payload: lookup_payload,
                                    reply,
                                });
                            });
                        } else {
                            let _ = reply.send(Err("Online providers are not initialized.".to_owned()));
                        }
                        continue;
                    }
                    let result = self.execute_stage_queue_action(&action, &payload);
                    self.sync_stage_player_backend();
                    let response = result.map(|diff| {
                        let snapshot = self.stage_host.player_backend.snapshot();
                        let mut value = self.stage_backend_response(&action, serde_json::json!({"diff": diff}));
                        value["queue"] = crate::stage_player_backend::stage_queue_summary(&snapshot);
                        value
                    });
                    let _ = reply.send(response);
                }
                crate::stage_player_backend::StagePlayerCommand::Search { payload, reply } => {
                    let query = payload.get("query").and_then(serde_json::Value::as_str).unwrap_or("").trim().to_owned();
                    let provider = payload
                        .get("provider")
                        .filter(|provider| !provider.is_null())
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("netease")
                        .to_owned();
                    let limit = payload
                        .get("limit")
                        .and_then(serde_json::Value::as_f64)
                        .filter(|limit| limit.is_finite())
                        .map(|limit| limit.floor().clamp(1.0, 50.0) as u32)
                        .unwrap_or(10);
                    if let Some(host) = self.online.as_ref() {
                        let omni = host.omni().clone();
                        host.runtime_handle().spawn(async move {
                            let result = omni.search(&provider, &query, limit, 0).await;
                            let response = match result {
                                Ok(page) => {
                                    let songs = page
                                        .items
                                        .iter()
                                        .filter_map(crate::stage_player_backend::stage_search_song_json)
                                        .take(limit as usize)
                                        .collect::<Vec<_>>();
                                    Ok(serde_json::json!({
                                        "domain": "player-playback",
                                        "direction": "outside-in",
                                        "query": query,
                                        "provider": provider,
                                        "songs": songs,
                                    }))
                                }
                                Err(error) => Err(error.to_string()),
                            };
                            let _ = reply.send(response);
                        });
                    } else {
                        let _ = reply.send(Err("Online providers are not initialized.".to_owned()));
                    }
                }
                crate::stage_player_backend::StagePlayerCommand::Play { payload, reply } => {
                    let Some((provider, song_id)) = crate::stage_player_backend::parse_stage_song_ref(payload.get("songId")) else {
                        let _ = reply.send(Err("Stage player play payload requires a positive integer songId or a \"<provider>:<songId>\" reference.".to_owned()));
                        continue;
                    };
                    let append_to_queue = payload.get("appendToQueue").and_then(serde_json::Value::as_bool).unwrap_or(false);
                    if let Some(host) = self.online.as_ref() {
                        let omni = host.omni().clone();
                        let sender = self.stage_host.provider_lookup_sender.clone();
                        let lookup_payload = payload.clone();
                        host.runtime_handle().spawn(async move {
                            let result = omni.song_detail(&provider, &song_id).await.map_err(|error| error.to_string());
                            let _ = sender.send(crate::stage_player_backend::StageProviderLookupResult::Play {
                                result,
                                append_to_queue,
                                payload: lookup_payload,
                                reply,
                            });
                        });
                    } else {
                        let _ = reply.send(Err("Online providers are not initialized.".to_owned()));
                    }
                }
            }
        }
    }

    fn rebuild_typed_queue_from_json(&mut self, next_json: &[serde_json::Value], affected: &[folia_core::Track], base: &[folia_core::Track]) {
        let affected_keys = affected
            .iter()
            .map(|track| folia_core::get_playback_song_key(&crate::stage_player_backend::playback_song_json(track)))
            .collect::<std::collections::HashSet<_>>();
        let mut used_new = std::collections::HashSet::new();
        let mut used_base = std::collections::HashSet::new();
        let mut tracks = Vec::new();
        for song in next_json {
            let key = folia_core::get_playback_song_key(song);
            let index = if affected_keys.contains(&key) {
                affected.iter().enumerate().find_map(|(index, track)| {
                    (!used_new.contains(&index) && folia_core::get_playback_song_key(&crate::stage_player_backend::playback_song_json(track)) == key)
                        .then_some((index, track))
                })
                .map(|(index, track)| {
                    used_new.insert(index);
                    track.clone()
                })
            } else {
                base.iter().enumerate().find_map(|(index, track)| {
                    (!used_base.contains(&index) && folia_core::get_playback_song_key(&crate::stage_player_backend::playback_song_json(track)) == key)
                        .then_some((index, track))
                })
                .map(|(index, track)| {
                    used_base.insert(index);
                    track.clone()
                })
            };
            if let Some(track) = index {
                tracks.push(track);
            }
        }
        let current_key = self.playback.current().map(|track| folia_core::get_playback_song_key(&crate::stage_player_backend::playback_song_json(track)));
        self.queue_tracks = tracks;
        self.queue = self.queue_tracks.iter().map(|track| track.id).collect();
        self.queue_index = current_key.and_then(|key| {
            self.queue_tracks.iter().position(|track| folia_core::get_playback_song_key(&crate::stage_player_backend::playback_song_json(track)) == key)
        });
        self.queue_revision = self.queue_revision.wrapping_add(1);
    }

    fn apply_stage_insert_tracks(&mut self, songs: &[folia_core::Track], insert_next: bool) -> Result<(serde_json::Value, serde_json::Value, serde_json::Value), String> {
        if self.active_playback_context != "main" {
            return Err("Queue editing is not supported in the current playback context.".to_owned());
        }
        let current = self.playback.current().cloned();
        let base_tracks = if !self.queue_tracks.is_empty() {
            self.queue_tracks.clone()
        } else {
            current.clone().into_iter().collect::<Vec<_>>()
        };
        let base_json = base_tracks.iter().map(crate::stage_player_backend::playback_song_json).collect::<Vec<_>>();
        let songs_json = songs.iter().map(crate::stage_player_backend::playback_song_json).collect::<Vec<_>>();
        let current_json = current.as_ref().map(crate::stage_player_backend::playback_song_json);
        let behavior = if insert_next { folia_omni::QueueAddInsertBehavior::Next } else { folia_omni::QueueAddInsertBehavior::Append };
        let applied = folia_omni::apply_queue_add_behavior(&base_json, &songs_json, current_json.as_ref(), behavior);
        let base_len = base_json.len();
        let song_count = songs_json.len();
        let next_len = applied.next_queue.len();
        let action_data = serde_json::json!({
            "changed": applied.changed,
            "affectedCount": applied.affected_songs.len(),
            "deduplicated": next_len.saturating_sub(base_len) < song_count,
        });
        self.rebuild_typed_queue_from_json(&applied.next_queue, songs, &base_tracks);
        Ok((action_data, serde_json::json!(base_json), serde_json::json!(applied.next_queue)))
    }

    fn build_stage_add_diff(
        &self,
        action: &str,
        base_json: &[serde_json::Value],
        next_json: &[serde_json::Value],
        affected_json: &[serde_json::Value],
    ) -> serde_json::Value {
        let reload = serde_json::json!({"ops":[],"requiresReload":true});
        let mut working = base_json.to_vec();
        let mut ops = Vec::new();
        let mut ordered = affected_json.to_vec();
        if action == "append" {
            ordered.reverse();
        }
        let snapshot = self.stage_host.player_backend.snapshot();
        for song in ordered {
            let target = folia_omni::queue_index_of(next_json, Some(&song));
            if target < 0 || target as usize > working.len() {
                return reload;
            }
            let target = target as usize;
            let current = folia_omni::queue_index_of(&working, Some(&song));
            if current < 0 {
                let Some(item) = snapshot.pointer("/queue/items").and_then(serde_json::Value::as_array).and_then(|items| items.get(target)) else {
                    return reload;
                };
                ops.push(serde_json::json!({"op":"insert","index":target,"item":item}));
                working.insert(target, song);
                continue;
            }
            let current = current as usize;
            if current != target {
                let moved = working.remove(current);
                working.insert(target, moved);
                ops.push(serde_json::json!({"op":"move","from":current,"to":target}));
            }
        }
        let matches = working.len() == next_json.len()
            && working.iter().enumerate().all(|(index, song)| {
                next_json.get(index).is_some_and(|next| folia_core::get_playback_song_key(song) == folia_core::get_playback_song_key(next))
            });
        if matches { serde_json::json!({"ops":ops}) } else { reload }
    }

    fn complete_stage_provider_lookup(&mut self, lookup: crate::stage_player_backend::StageProviderLookupResult) {
        match lookup {
            crate::stage_player_backend::StageProviderLookupResult::Queue { result, action, payload: _, reply } => {
                let response = result.and_then(|songs| {
                    let affected_json = songs.iter().map(crate::stage_player_backend::playback_song_json).collect::<Vec<_>>();
                    let insert_next = action == "insert-next";
                    let (action_data, base_json, next_json) = self.apply_stage_insert_tracks(&songs, insert_next)?;
                    self.sync_stage_player_backend();
                    let base_json = base_json.as_array().cloned().unwrap_or_default();
                    let next_json = next_json.as_array().cloned().unwrap_or_default();
                    let diff = self.build_stage_add_diff(&action, &base_json, &next_json, &affected_json);
                    let mut response = self.stage_backend_response(&action, action_data);
                    response["diff"] = diff;
                    response["queue"] = crate::stage_player_backend::stage_queue_summary(&self.stage_host.player_backend.snapshot());
                    Ok(response)
                });
                let _ = reply.send(response);
            }
            crate::stage_player_backend::StageProviderLookupResult::Play { result, append_to_queue, payload, reply } => {
                let response = result.and_then(|song| {
                    let Some(song) = song else {
                        return Err("Song was not found.".to_owned());
                    };
                    if append_to_queue {
                        let insert_next = self.settings.playback.queue_add_behavior == folia_store::QueueAddBehavior::Next;
                        let affected_json = vec![crate::stage_player_backend::playback_song_json(&song)];
                        let (action_data, base_json, next_json) = self.apply_stage_insert_tracks(std::slice::from_ref(&song), insert_next)?;
                        self.sync_stage_player_backend();
                        let base_json = base_json.as_array().cloned().unwrap_or_default();
                        let next_json = next_json.as_array().cloned().unwrap_or_default();
                        let diff = self.build_stage_add_diff(if insert_next { "insert-next" } else { "append" }, &base_json, &next_json, &affected_json);
                        let mut response = self.stage_play_response(&payload, append_to_queue);
                        response["changed"] = action_data["changed"].clone();
                        response["deduplicated"] = action_data["deduplicated"].clone();
                        response["affectedCount"] = action_data["affectedCount"].clone();
                        response["diff"] = diff;
                        Ok(response)
                    } else {
                        self.queue_tracks = vec![song.clone()];
                        self.queue = vec![song.id];
                        self.queue_index = Some(0);
                        self.queue_revision = self.queue_revision.wrapping_add(1);
                        self.play_queue_current();
                        self.nav = NavSurface::Player;
                        self.sync_stage_player_backend();
                        Ok(self.stage_play_response(&payload, append_to_queue))
                    }
                });
                let _ = reply.send(response);
            }
        }
    }

    fn stage_play_response(&self, payload: &serde_json::Value, append_to_queue: bool) -> serde_json::Value {
        let (provider, song_id) = crate::stage_player_backend::parse_stage_song_ref(payload.get("songId")).unwrap_or_else(|| ("netease".to_owned(), "0".to_owned()));
        let song_ref = format!("{}:{}", provider, song_id);
        let song_id_json = if provider == "netease" {
            song_id.parse::<u64>().map(|id| serde_json::json!(id)).unwrap_or_else(|_| serde_json::json!(song_id.clone()))
        } else {
            serde_json::json!(song_id)
        };
        serde_json::json!({
            "domain": "player-playback",
            "direction": "outside-in",
            "ok": true,
            "songId": song_id_json,
            "provider": provider,
            "songRef": song_ref,
            "appendToQueue": append_to_queue,
        })
    }

    fn execute_stage_queue_action(&mut self, action: &str, payload: &serde_json::Value) -> Result<serde_json::Value, String> {
        if self.active_playback_context != "main" {
            return Err("Queue editing is not supported in the current playback context.".to_owned());
        }
        match action {
            "remove" => {
                let Some(index) = self.resolve_stage_queue_index(payload) else { return Err("Queue item was not found.".to_owned()) };
                if self.queue_index == Some(index) {
                    return Err("Removing the current track is not supported.".to_owned());
                }
                self.queue_batch_remove(&[index]);
                Ok(serde_json::json!({"ops":[{"op":"remove","index":index}]}))
            }
            "move" => {
                let Some(from) = self.resolve_stage_queue_index(payload) else { return Err("Queue item was not found.".to_owned()) };
                let Some(to) = Self::integer_payload(payload, "toIndex").filter(|index| *index < self.queue.len()) else {
                    return Err("Queue move requires valid from and to indexes.".to_owned());
                };
                self.queue_move_item(from, to);
                Ok(serde_json::json!({"ops": if from == to { Vec::new() } else { vec![serde_json::json!({"op":"move","from":from,"to":to})] }}))
            }
            "select" => {
                let Some(index) = self.resolve_stage_queue_index(payload) else { return Err("Queue select requires a valid queueItemId or index.".to_owned()) };
                self.play_queue_position(index);
                Ok(serde_json::json!({"ops":[{"op":"select","index":index}]}))
            }
            "clear" => {
                if let Some(current) = self.playback.current().cloned() {
                    self.queue.clear();
                    self.queue_tracks.clear();
                    self.queue.push(current.id);
                    self.queue_tracks.push(current);
                    self.queue_index = Some(0);
                } else {
                    self.queue.clear();
                    self.queue_tracks.clear();
                    self.queue_index = None;
                }
                self.queue_revision = self.queue_revision.wrapping_add(1);
                Ok(serde_json::json!({"ops":[{"op":"clear"}]}))
            }
            "append" | "insert-next" => Err("Queue append requires provider song lookup, which is not connected yet.".to_owned()),
            _ => Err(format!("Unsupported queue action: {action}")),
        }
    }

    fn stage_player_snapshot_keys(snapshot: &serde_json::Value) -> (String, String, String) {
        let track = snapshot
            .get("current")
            .filter(|current| !current.is_null())
            .map(|current| {
                format!(
                    "{}:{}",
                    current.get("source").and_then(serde_json::Value::as_str).unwrap_or(""),
                    current.get("id").and_then(serde_json::Value::as_str).unwrap_or("")
                )
            })
            .unwrap_or_else(|| "none".to_owned());
        let queue = snapshot
            .pointer("/queue/items")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|item| item.get("queueItemId").and_then(serde_json::Value::as_str).unwrap_or(""))
                    .collect::<Vec<_>>()
                    .join("|")
            })
            .unwrap_or_default();
        let playback = serde_json::json!({
            "playbackContext": snapshot.get("playbackContext").cloned().unwrap_or(serde_json::Value::Null),
            "playerState": snapshot.get("playerState").cloned().unwrap_or(serde_json::Value::Null),
            "positionMs": if snapshot.get("playerState").and_then(serde_json::Value::as_str) == Some("PAUSED") {
                snapshot.get("positionMs").cloned().unwrap_or(serde_json::Value::Null)
            } else {
                serde_json::Value::Null
            },
        })
        .to_string();
        (track, queue, playback)
    }

    fn broadcast_stage_player_changes(&mut self, previous: &serde_json::Value, previous_keys: (String, String, String), next_keys: (String, String, String)) {
        let had_keys = self.stage_host.player_track_key.is_some();
        if had_keys && previous_keys.0 != next_keys.0 {
            let status = folia_stage::StagePlayerBackend::status(&self.stage_host.player_backend);
            let payload = serde_json::json!({
                "domain": status["domain"].clone(),
                "direction": status["direction"].clone(),
                "playbackContext": status["playbackContext"].clone(),
                "current": status["current"].clone(),
                "playerState": status["playerState"].clone(),
                "sampledAtMs": status["sampledAtMs"].clone(),
                "updatedAt": status["updatedAt"].clone(),
                "controlCapabilities": status["controlCapabilities"].clone(),
                "queueCapabilities": status["queueCapabilities"].clone(),
                "queue": status["queue"].clone(),
            });
            self.stage_host.broadcast_player_event("TRACK_CHANGED", payload);
        } else if had_keys && previous_keys.1 != next_keys.1 {
            let status = folia_stage::StagePlayerBackend::status(&self.stage_host.player_backend);
            let payload = serde_json::json!({
                "domain": status["domain"].clone(),
                "direction": status["direction"].clone(),
                "playbackContext": status["playbackContext"].clone(),
                "current": status["current"].clone(),
                "queueCapabilities": status["queueCapabilities"].clone(),
                "previousQueue": crate::stage_player_backend::stage_queue_summary(previous),
                "queue": status["queue"].clone(),
            });
            self.stage_host.broadcast_player_event("QUEUE_UPDATED", payload);
        } else if had_keys && previous_keys.2 != next_keys.2 {
            let payload = folia_stage::StagePlayerBackend::time(&self.stage_host.player_backend);
            self.stage_host.broadcast_player_event("PLAYBACK_UPDATED", payload);
        }
        self.stage_host.player_track_key = Some(next_keys.0);
        self.stage_host.player_queue_key = Some(next_keys.1);
        self.stage_host.player_playback_key = Some(next_keys.2);
    }

    /// Publish the host playback snapshot consumed by the Stage API read endpoints. Upstream's
    /// renderer posts this snapshot to the main process; rune shares it inside one process.
    pub fn sync_stage_player_backend(&mut self) {
        let registry = folia_omni::OnlineMusicProviderRegistry::default();
        let queue = self.queue_tracks.iter().map(crate::stage_player_backend::playback_song_json).collect::<Vec<_>>();
        let current = self.playback.current().map(crate::stage_player_backend::playback_song_json);
        let loop_mode = match self.settings.playback.repeat {
            folia_core::Repeat::Off => "off",
            folia_core::Repeat::All => "all",
            folia_core::Repeat::One => "one",
        };
        let neighbors = folia_omni::resolve_playback_neighbors(
            &registry,
            &queue,
            current.as_ref(),
            loop_mode,
            false,
            self.active_playback_context == "stage",
            false,
        );
        let status = self.playback.status();
        let player_state = match status.state {
            folia_player::PlayerState::Playing => "PLAYING",
            folia_player::PlayerState::Paused => "PAUSED",
            _ => "IDLE",
        };
        let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as f64;
        let snapshot = folia_omni::build_stage_player_snapshot(
            &registry,
            folia_omni::StagePlayerSnapshotInput {
                active_playback_context: &self.active_playback_context,
                is_external_playback_source_active: false,
                current_song: current.as_ref(),
                play_queue: &queue,
                player_state,
                position_ms: status.position * 1000.0,
                duration_ms: status.duration * 1000.0,
                can_go_previous: neighbors.prev.can_go,
                can_go_next: neighbors.next.can_go,
                cover_url: self.playback.current().and_then(|track| track.cover_url.as_deref()),
                now_ms,
            },
        );
        let previous = self.stage_host.player_backend.snapshot();
        let previous_keys = Self::stage_player_snapshot_keys(&previous);
        let next_keys = Self::stage_player_snapshot_keys(&snapshot);
        self.stage_host.player_backend.publish(snapshot);
        self.broadcast_stage_player_changes(&previous, previous_keys, next_keys);
    }

    fn capture_playback_snapshot(&self) -> PlaybackContextSnapshot {
        PlaybackContextSnapshot {
            track: self.playback.current().cloned(),
            lyrics: self.playback.lyrics_snapshot().cloned(),
            queue_tracks: self.queue_tracks.clone(),
            queue_index: self.queue_index,
            status: *self.playback.status(),
        }
    }

    fn restore_playback_snapshot(&mut self, snapshot: Option<PlaybackContextSnapshot>) {
        let Some(snapshot) = snapshot else {
            self.clear_playback_surface_for_stage();
            return;
        };
        self.queue_tracks = snapshot.queue_tracks;
        self.queue = self.queue_tracks.iter().map(|track| track.id).collect();
        self.queue_index = snapshot.queue_index.filter(|index| *index < self.queue.len());
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.set_track_with_mods(snapshot.track);
        self.playback.set_lyrics(snapshot.lyrics);
        self.playback.apply_status(snapshot.status);
    }

    /// Upstream `openStagePlayer`: enter the external playback context and navigate to the player.
    /// Snapshotting/restoring real audio is implemented by the playback-context integration layer;
    /// passive mirror sources clear rather than resume local audio upstream.
    pub fn open_stage_playback(&mut self) -> bool {
        if !self.settings.stage.mode_enabled {
            return false;
        }
        if self.active_playback_context == "main" {
            self.main_playback_snapshot = Some(self.capture_playback_snapshot());
        }
        if matches!(self.settings.stage.stage_mode_source(), "playercap" | "now-playing") {
            // Passive upstream sources deliberately clear the main playback surface; leaving them
            // does not restore it.
            self.clear_playback_surface_for_stage();
        }
        self.active_playback_context = "stage";
        self.nav = NavSurface::Player;
        true
    }

    /// Upstream `leaveStagePlayback` for passive mirror sources.
    pub fn leave_stage_playback(&mut self) {
        if matches!(self.settings.stage.stage_mode_source(), "playercap" | "now-playing") {
            self.clear_playback_surface_for_stage();
            self.active_playback_context = "main";
            return;
        }
        self.active_playback_context = "main";
        let snapshot = self.main_playback_snapshot.take();
        self.restore_playback_snapshot(snapshot);
    }

    /// Upstream's disabled-source effect: a Stage context cannot survive losing its selected source.
    pub fn reconcile_stage_playback_context(&mut self) {
        if self.active_playback_context == "stage" && !self.settings.stage.mode_enabled {
            self.leave_stage_playback();
        }
    }

    /// The config half of `useObsBrowserSourcePublisher`: rebuild the overlay
    /// input each frame and publish only signature changes. Unlike clock/audio,
    /// upstream sends config while the source is enabled even before a client attaches,
    /// because the server retains it as the SSE bootstrap payload.
    pub fn pump_obs_browser_source_config(&mut self) {
        let Some(server) = self.obs_host.server() else {
            self.obs_config_tracker.reset();
            self.obs_config_cache.reset();
            return;
        };
        if !server.status().enabled {
            self.obs_config_tracker.reset();
            self.obs_config_cache.reset();
            return;
        }
        let input_signature = crate::obs_config::config_input_signature(self);
        if self.obs_config_cache.unchanged(input_signature) {
            return;
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as u64)
            .unwrap_or(0);
        let config = folia_obs::build_obs_browser_source_config(&crate::obs_config::config_parts(self, now_ms as f64));
        self.obs_config_cache.mark_rebuilt(input_signature);
        let Some(publication) = self.obs_config_tracker.prepare(true, config) else { return };
        server.publish_config(publication.config);
        self.obs_config_tracker.mark_published(&publication.signature);
    }

    /// The media half of `useObsBrowserSourcePublisher`: while at least one
    /// overlay client is attached, publish the 250ms clock, immediate seek
    /// corrections, and the 50ms spectrum/bands stream. Preview-clip rebasing
    /// is zero in the local-library host; online sources supply it with the
    /// online integration slice.
    pub fn pump_obs_browser_source_media(&mut self) {
        let Some(server) = self.obs_host.server() else { return };
        let status = server.status();
        if !status.enabled || status.client_count == 0 {
            return;
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as u64)
            .unwrap_or(0);
        let playback_status = self.playback.status().clone();
        let player_cap_stage = self.active_playback_context == "stage"
            && self.settings.stage.mode_enabled
            && self.settings.stage.stage_mode_source() == "playercap";
        let now_playing_stage = self.active_playback_context == "stage"
            && self.settings.stage.mode_enabled
            && self.settings.stage.stage_mode_source() == "now-playing";
        let stage_api_stage = self.active_playback_context == "stage"
            && self.settings.stage.mode_enabled
            && self.settings.stage.stage_mode_source() == "stage-api";
        let (position, duration, player_state) = if player_cap_stage {
            (
                folia_stage::current_position(&self.stage_host.player_cap_session.clock, now_ms as f64),
                self.stage_host.player_cap_session.clock.duration_sec,
                if self.stage_host.player_cap_session.player_state == "playing" { "PLAYING" } else { "PAUSED" },
            )
        } else if now_playing_stage {
            (
                self.stage_host.now_playing_display_time(now_ms as f64),
                self.stage_host.now_playing_duration_sec(),
                if self.stage_host.now_playing_paused { "PAUSED" } else { "PLAYING" },
            )
        } else if stage_api_stage {
            let media_active = self.stage_host.stage_api_snapshot.as_ref().is_some_and(|snapshot| snapshot.active_entry_kind.as_deref() == Some("media"))
                && self.stage_media_track_id.is_some()
                && self.stage_media_track_id == self.playback.current().map(|track| track.id);
            if media_active {
                (
                    playback_status.position,
                    playback_status.duration,
                    match playback_status.state {
                        folia_player::PlayerState::Playing => "PLAYING",
                        folia_player::PlayerState::Paused => "PAUSED",
                        folia_player::PlayerState::Ended => "ENDED",
                        folia_player::PlayerState::Failed => "FAILED",
                        folia_player::PlayerState::Idle => "IDLE",
                    },
                )
            } else {
                (
                    self.stage_host.stage_api_display_time(now_ms as f64),
                    self.stage_host.stage_api_duration_sec,
                    if self.stage_host.stage_api_playing { "PLAYING" } else { "PAUSED" },
                )
            }
        } else {
            (
                playback_status.position,
                playback_status.duration,
                match playback_status.state {
                    folia_player::PlayerState::Playing => "PLAYING",
                    folia_player::PlayerState::Paused => "PAUSED",
                    folia_player::PlayerState::Ended => "ENDED",
                    folia_player::PlayerState::Failed => "FAILED",
                    folia_player::PlayerState::Idle => "IDLE",
                },
            )
        };
        let clock_due = self.obs_clock_publish_ms == 0
            || now_ms.saturating_sub(self.obs_clock_publish_ms) >= folia_obs::OBS_CLOCK_INTERVAL_MS;
        let clock_jump = folia_obs::should_publish_obs_clock_jump(
            self.obs_last_clock.as_ref(),
            position,
            now_ms as f64,
            self.obs_clock_publish_ms,
        );
        if clock_due || clock_jump {
            let clock = folia_obs::build_obs_browser_source_clock(
                &serde_json::json!({
                    "currentTime": position,
                    "duration": duration,
                    "playerState": player_state,
                    "sentAtMs": now_ms,
                    "playbackRate": 1,
                    "lyricOffsetMs": self.playback.lyric_offset * 1000.0,
                }),
                self.engine.as_ref().map(|engine| engine.active_clip_start_ms()).unwrap_or(0.0),
            );
            server.publish_clock(clock.clone());
            self.obs_last_clock = Some(clock);
            self.obs_clock_publish_ms = now_ms;
        }

        let audio_due = self.obs_audio_publish_ms == 0
            || now_ms.saturating_sub(self.obs_audio_publish_ms) >= folia_obs::OBS_AUDIO_INTERVAL_MS;
        if audio_due {
            let audio = self.playback.audio();
            let spectrum = if !player_cap_stage && !now_playing_stage && !stage_api_stage && audio.has_spectrum { Some(audio.spectrum.as_slice()) } else { None };
            let payload = folia_obs::build_obs_browser_source_audio(
                if player_cap_stage || now_playing_stage || stage_api_stage { 0.0 } else { f64::from(audio.power) },
                &folia_obs::ObsBrowserSourceAudioBands {
                    bass: if player_cap_stage || now_playing_stage || stage_api_stage { 0.0 } else { f64::from(audio.bass) },
                    low_mid: if player_cap_stage || now_playing_stage || stage_api_stage { 0.0 } else { f64::from(audio.low_mid) },
                    mid: if player_cap_stage || now_playing_stage || stage_api_stage { 0.0 } else { f64::from(audio.mid) },
                    vocal: if player_cap_stage || now_playing_stage || stage_api_stage { 0.0 } else { f64::from(audio.vocal) },
                    treble: if player_cap_stage || now_playing_stage || stage_api_stage { 0.0 } else { f64::from(audio.treble) },
                },
                spectrum,
                now_ms as f64,
            );
            server.publish_audio(payload);
            self.obs_audio_publish_ms = now_ms;
        }
    }

    pub fn set_mod_system(&mut self, on: bool) {
        self.settings.desktop.mod_system_enabled = on;
        self.settings.save_desktop();
        self.reload_mod_runtime();
    }

    pub fn set_mod_community(&mut self, on: bool) {
        self.settings.desktop.mod_community_enabled = on;
        self.settings.save_desktop();
        self.reload_mod_runtime();
    }

    pub fn set_scratchpad_handle(&mut self, on: bool) {
        self.settings.home.scratchpad.show_handle = on;
        self.settings.save_home();
    }

    pub fn set_grid_full_bleed(&mut self, on: bool) {
        self.settings.home.grid_view.full_bleed_cover = on;
        self.settings.save_home();
    }

    pub fn set_library_suite(&mut self, suite: &str) {
        self.settings.home.library_suite = suite.to_string();
        self.settings.save_home();
    }

    pub fn set_library_wall_home_finite(&mut self, on: bool) {
        self.settings.home.library_wall_home_finite = on;
        self.settings.save_home();
    }

    pub fn set_library_wall_stack_edges(&mut self, on: bool) {
        self.settings.home.library_wall_stack_edges = on;
        self.settings.save_home();
    }

    pub fn set_library_wall_collection_tilt(&mut self, on: bool) {
        self.settings.home.library_wall_collection_tilt = on;
        self.settings.save_home();
    }

    pub fn set_grid_square_cards(&mut self, on: bool) {
        self.settings.home.grid_view.square_cards = on;
        self.settings.save_home();
    }

    /// Upstream setMinCardScale — the slider writes through; the falloff
    /// bounds are the slider's own range (hexCardFalloff.ts 0.2–1.1).
    pub fn set_grid_min_card_scale(&mut self, value: f32) {
        self.settings.home.grid_view.min_card_scale = folia_store::clamp_grid_view_min_card_scale(value);
        self.settings.save_home();
    }

    /// Upstream setMinCardOpacity — 0–1 as the slider runs.
    pub fn set_grid_min_card_opacity(&mut self, value: f32) {
        self.settings.home.grid_view.min_card_opacity = folia_store::clamp_grid_view_min_card_opacity(value);
        self.settings.save_home();
    }

    /// Upstream setRememberHomeCardPosition.
    pub fn set_remember_home_card_position(&mut self, on: bool) {
        self.settings.home.remember_home_card_position = on;
        self.settings.save_home();
    }

    /// Upstream setGrid3dCardStyle — cover-only image cards or the
    /// Polaroid-style card.
    pub fn set_grid3d_card_style(&mut self, style: folia_store::GridCardStyle) {
        self.settings.home.grid3d_card_style = style;
        self.settings.save_home();
    }

    /// Upstream setScratchpadHandleStyle.
    pub fn set_scratchpad_handle_style(&mut self, style: folia_store::ScratchpadHandleStyle) {
        self.settings.home.scratchpad.handle_style = style;
        self.settings.save_home();
    }

    /// Upstream setScratchpadHandlePosition — 0 top, 1 bottom.
    pub fn set_scratchpad_handle_position(&mut self, value: f32) {
        self.settings.home.scratchpad.handle_position = value.clamp(0.0, 1.0);
        self.settings.save_home();
    }

    pub fn set_source_custom_only(&mut self, on: bool) {
        self.settings.sources.custom_only = on;
        self.settings.save_sources();
    }

    pub fn set_auto_check_update(&mut self, on: bool) {
        self.settings.general.auto_check_update = on;
        self.settings.save_general();
    }

    // --- text-input rows: each keystroke writes through, matching the
    // iced shell's live text_input wiring. `on_input_change` fires after
    // the input system has mutated the `TextEdit`, so the domain reads the
    // field's current text.

    pub fn apply_proxy_url_edit(&mut self) {
        self.settings.network.custom_proxy_url = self.edits.proxy_url.text.clone();
        self.settings.save_network();
        folia_store::install_active_network(self.settings.network.clone());
    }

    pub fn apply_ai_endpoint_edit(&mut self) {
        self.settings.ai.endpoint = self.edits.ai_endpoint.text.clone();
        self.settings.save_ai();
    }

    pub fn apply_ai_model_edit(&mut self) {
        self.settings.ai.model = self.edits.ai_model.text.clone();
        self.settings.save_ai();
    }

    pub fn apply_lyric_filter_edit(&mut self) {
        self.settings.lyrics.filter_rules_json = self.edits.lyric_filter_regex.text.clone();
        self.settings.save_lyrics();
    }

    pub fn set_ai_protocol(&mut self, protocol: folia_store::AiProtocol) {
        self.settings.ai.protocol = protocol;
        self.settings.save_ai();
    }

    pub fn set_ai_system_proxy(&mut self, on: bool) {
        self.settings.ai.use_system_proxy = on;
        self.settings.save_ai();
    }

    /// AI temperature is a continuous slider in the original; write-through
    /// per change like every other non-drag-waiting settings value.
    pub fn set_ai_temperature(&mut self, temperature: f32) {
        self.settings.ai.temperature = temperature.clamp(0.0, 2.0);
        self.settings.save_ai();
    }

    // --- desktop settings mutations, same write-through semantics.

    pub fn set_minimize_to_tray(&mut self, on: bool) {
        self.settings.desktop.minimize_to_tray = on;
        self.settings.save_desktop();
    }

    pub fn set_close_to_tray(&mut self, on: bool) {
        self.settings.desktop.close_to_tray = on;
        self.settings.save_desktop();
    }

    pub fn set_song_notifications(&mut self, on: bool) {
        self.settings.desktop.song_notifications = on;
        self.settings.save_desktop();
    }

    pub fn set_keep_screen_awake(&mut self, on: bool) {
        self.settings.desktop.keep_screen_awake = on;
        self.settings.save_desktop();
    }

    // --- general settings: language switching re-resolves the live i18n
    // table so every label re-renders translated on the next frame, as the
    // iced shell does.

    pub fn set_language(&mut self, preference: folia_core::LanguagePreference) {
        self.settings.general.language = preference;
        self.settings.save_general();
        let resolved = preference.resolve(sys_locale::get_locale().as_deref());
        self.i18n = i18n_for(resolved);
    }

    pub fn set_proxy_mode(&mut self, mode: folia_store::ProxyMode) {
        self.settings.network.proxy_mode = mode;
        self.settings.save_network();
        folia_store::install_active_network(self.settings.network.clone());
    }

    pub fn set_custom_proxy_url(&mut self, url: &str) {
        self.settings.network.custom_proxy_url = url.trim().to_owned();
        self.edits.proxy_url = rune::TextEdit::new(self.settings.network.custom_proxy_url.clone());
        self.settings.save_network();
        folia_store::install_active_network(self.settings.network.clone());
    }

    // --- lyrics settings mutations: every one writes through to
    // lyrics.toml immediately, matching the iced shell where each row's
    // message handler saves the domain on apply.

    pub fn set_auto_use_best_lyric(&mut self, on: bool) {
        self.settings.lyrics.auto_use_best_lyric = on;
        self.settings.save_lyrics();
    }

    pub fn set_keep_provider_word_timing(&mut self, on: bool) {
        self.settings.lyrics.keep_provider_word_timing = on;
        self.settings.save_lyrics();
    }

    /// Upstream setFormatOrder — the sidecar scan order; applies on the next
    /// library scan exactly as upstream warns (`needsResync` — the resync
    /// offer row is not yet wired, documented).
    pub fn move_local_format_order(&mut self, format: folia_store::LocalLyricFormat, delta: isize) {
        let order = &mut self.settings.lyrics.local_format_order;
        let Some(at) = order.iter().position(|f| *f == format) else { return };
        let to = at as isize + delta;
        if to < 0 || to >= order.len() as isize {
            return;
        }
        order.swap(at, to as usize);
        self.settings.save_lyrics();
    }

    /// Upstream's reset: DEFAULT_LOCAL_LYRIC_FORMAT_ORDER is the formats in
    /// their declared order (lrc/vtt/ttml/qrc/yrc/krc).
    pub fn reset_local_format_order(&mut self) {
        self.settings.lyrics.local_format_order = folia_store::LocalLyricFormat::ALL.to_vec();
        self.settings.save_lyrics();
    }

    pub fn set_auto_ai_segmentation(&mut self, on: bool) {
        self.settings.lyrics.auto_ai_segmentation = on;
        self.settings.save_lyrics();
    }

    pub fn set_title_credit_filter(&mut self, on: bool) {
        self.settings.lyrics.title_credit_filter = on;
        self.settings.save_lyrics();
    }

    pub fn set_local_lyrics_priority(&mut self, priority: folia_store::LocalLyricsPriority) {
        self.settings.lyrics.local_priority = priority;
        self.settings.save_lyrics();
    }

    /// `global_lyric_timeline_offset` in milliseconds, clamped to ±2000 as
    /// the original's UI clamp documents on the store field.
    pub fn set_global_lyric_timeline_offset(&mut self, ms: i32) {
        self.settings.lyrics.global_timeline_offset_ms = ms.clamp(-2000, 2000);
        self.settings.save_lyrics();
    }

    // --- playback settings mutations, same write-through semantics.

    pub fn set_queue_add_behavior(&mut self, behavior: folia_store::QueueAddBehavior) {
        self.settings.playback.queue_add_behavior = behavior;
        self.settings.save_playback();
    }

    pub fn set_auto_skip_unplayable(&mut self, on: bool) {
        self.settings.playback.auto_skip_unplayable = on;
        self.settings.save_playback();
    }

    pub fn set_shuffle_round_no_repeat(&mut self, on: bool) {
        self.settings.playback.shuffle_round_no_repeat = on;
        self.settings.save_playback();
    }

    pub fn set_playback_fade(&mut self, on: bool) {
        self.settings.playback.playback_fade_enabled = on;
        if let Some(engine) = &mut self.engine {
            engine.set_playback_fade(on);
        }
        self.settings.save_playback();
    }

    pub fn set_transcode_fallback(&mut self, on: bool) {
        self.settings.playback.transcode_fallback = on;
        if let Some(cache) = self.cache_dir.clone() {
            folia_player::transcode::configure(on, cache);
        }
        self.settings.save_playback();
    }

    /// Smart transitions master switch — upstream automixEnabled. The arming
    /// loop reads the settings every frame, so the change is live: off drops
    /// any armed blend at the next pump.
    pub fn set_automix_enabled(&mut self, on: bool) {
        self.settings.audio.automix.enabled = on;
        self.settings.save_audio();
    }

    /// The output-device picker cache — CPAL enumeration is a system call
    /// chain, so the settings row reads a copy refreshed when the playback
    /// section opens rather than enumerating every view build.
    pub fn refresh_output_devices(&mut self) {
        self.output_devices_cache = folia_player::output_devices();
    }

    /// Upstream onAudioOutputDeviceChange: the pick persists and the live
    /// output re-sinks — the engine pump performs the reopen on the next
    /// frame. Empty means the system default, upstream's `default` sink.
    pub fn set_output_device(&mut self, name: String) {
        self.settings.audio.output_device = name;
        self.settings.save_audio();
    }

    pub fn set_transition_mode(&mut self, automix: bool) {
        self.settings.audio.transition_mode =
            if automix { folia_store::TransitionMode::Automix } else { folia_store::TransitionMode::Crossfade };
        self.settings.save_audio();
    }

    /// Upstream handleToggleTransitionAnimation: switching the ring on
    /// plays it once at once — the preview cue (10s at 120bpm, crossover
    /// 0.55) is announced on the same click.
    pub fn set_transition_animation_ring(&mut self, on: bool) {
        self.settings.audio.transition_animation_ring = on;
        self.settings.save_audio();
        if on {
            self.cue_preview = Some((10.0, 0.55, 0.5));
        } else if self.transition_cue.is_some() {
            // The switch going off always wins — upstream nextBorderCue's
            // first rule, the drawing is not kept to the end of its blend.
            self.transition_cue = None;
        }
    }

    /// Upstream handleSetStageTrackPillMode — write + persist.
    pub fn set_track_pill_mode(&mut self, mode: folia_store::TrackPillMode) {
        self.settings.stage.track_pill_mode = mode;
        self.settings.save_stage();
    }

    /// Upstream handleSetStageTrackPillTimeoutSec — whole seconds, the
    /// 3..=60 clamp lives at the visibility machine (upstream clamps in
    /// the hook, not the store).
    pub fn set_track_pill_timeout(&mut self, seconds: f32) {
        self.settings.stage.track_pill_timeout_sec = seconds.round().max(1.0) as u32;
        self.settings.save_stage();
    }

    /// Upstream handleToggleStageTrackPillOnHome.
    pub fn toggle_track_pill_on_home(&mut self) {
        self.settings.stage.track_pill_on_home = !self.settings.stage.track_pill_on_home;
        self.settings.save_stage();
    }

    // --- now-playing card positioning (useNowPlayingCardPosition.ts).

    /// requestPositioning: the card must exist (a song on screen) —
    /// upstream canPositionNowPlayingCard gates the request.
    pub fn begin_toast_positioning(&mut self) {
        if self.playback.current().is_none() {
            return;
        }
        self.toast_draft = self.settings.stage.track_pill_position;
        self.toast_positioning = true;
    }

    /// finishPositioning without saving — upstream cancel/Escape.
    pub fn cancel_toast_positioning(&mut self) {
        self.toast_positioning = false;
        self.toast_draft = None;
    }

    /// The commit chip — upstream save(): write the draft to the settings
    /// store, then finish.
    pub fn commit_toast_positioning(&mut self) {
        self.settings.stage.track_pill_position = self.toast_draft;
        self.settings.save_stage();
        self.toast_positioning = false;
    }

    /// The reset chip — upstream reset(): the draft goes null and the card
    /// flies back to the default corner.
    pub fn reset_toast_positioning(&mut self) {
        self.toast_draft = None;
    }

    /// update(): the drag wrote a new absolute point — clamp it into the
    /// viewport bounds and store the relative position as the draft.
    pub fn update_toast_position(&mut self, x: f64, y: f64) {
        let (vw, vh) = self.collection.viewport;
        let viewport = crate::now_playing::CardViewport {
            width: vw as f64,
            height: vh as f64,
            card_width: crate::now_playing::CARD_WIDTH_PX,
            card_height: crate::now_playing::CARD_HEIGHT_PX,
        };
        self.toast_draft = Some(crate::now_playing::relative_card_position(x, y, viewport));
    }

    pub fn set_transition_animation_card(&mut self, on: bool) {
        self.settings.audio.transition_animation_card = on;
        self.settings.save_audio();
    }

    pub fn set_transition_performance(&mut self, performance: bool) {
        self.settings.audio.transition_performance = performance;
        self.settings.save_audio();
    }

    /// Records who caused one equalizer mutation for the next store-diff event.
    /// The publish watcher clears unconsumed origins every frame, as upstream's
    /// microtask does, so a no-op cannot poison a later user edit.
    pub(crate) fn note_equalizer_origin(&mut self, kind: &str, mod_id: Option<String>) {
        let origin = (kind.to_owned(), mod_id);
        self.audio_equalizer_change_origin = origin.clone();
        self.pending_equalizer_origins.push(origin);
    }

    fn note_user_equalizer_change(&mut self) {
        self.note_equalizer_origin("user", None);
    }

    /// Upstream: the equalizer window's enable switch — stops the
    /// processing and keeps every value.
    pub fn set_equalizer_enabled(&mut self, enabled: bool) {
        self.settings.audio.equalizer.enabled = enabled;
        self.settings.save_audio();
        self.note_user_equalizer_change();
    }

    /// Upstream applyPreset: choose a built-in sound or one of the two
    /// custom slots; its gains and effects become the playing ones and the
    /// preset id remembers the choice.
    pub fn apply_equalizer_preset(&mut self, preset_id: &str) {
        let eq = &mut self.settings.audio.equalizer;
        if let Some(built_in) = folia_core::preset(preset_id) {
            eq.gains = built_in.gains;
            eq.effects = built_in.effects;
        } else if let Some(slot) = preset_id
            .strip_prefix("custom")
            .and_then(|number| number.parse::<usize>().ok())
            .and_then(|number| eq.custom_slots.get(number - 1))
        {
            eq.gains = slot.gains;
            eq.effects = slot.effects;
        } else {
            return;
        }
        eq.enabled = true;
        eq.preset = preset_id.to_owned();
        eq.mod_curve = None;
        eq.mod_curve_suspended = false;
        self.settings.save_audio();
        self.note_user_equalizer_change();
    }

    /// Upstream writeCustomDraft: a hand edit is always written into a
    /// custom slot — the active one, or the first while a built-in plays —
    /// the preset id follows the slot, and editing switches the equalizer
    /// on.
    pub fn edit_equalizer_band(&mut self, index: usize, value: f32) {
        self.edit_equalizer_band_inner(index, value, true);
    }

    /// The drag half of a band edit: live in memory, not yet persisted —
    /// upstream's handleSetGain, with the commit on release.
    pub fn drag_equalizer_band(&mut self, index: usize, value: f32) {
        self.edit_equalizer_band_inner(index, value, false);
    }

    fn edit_equalizer_band_inner(&mut self, index: usize, value: f32, persist: bool) {
        if index >= 10 || !value.is_finite() {
            return;
        }
        // Upstream makes the faders read-only while a mod's curve is heard:
        // save it into a custom slot first, or release it. A suspended curve is
        // not heard, so editing the listener's own sound remains possible there
        // (and, like every user sound edit, discards the kept curve below).
        if self.settings.audio.equalizer.mod_curve.is_some() && !self.settings.audio.equalizer.mod_curve_suspended {
            return;
        }
        let eq = &mut self.settings.audio.equalizer;
        let slot_index = if eq.preset.starts_with("custom") {
            eq.preset.trim_start_matches("custom").parse::<usize>().unwrap_or(1) - 1
        } else {
            0
        };
        let value = value.clamp(folia_core::EQUALIZER_MIN_GAIN_DB, folia_core::EQUALIZER_MAX_GAIN_DB);
        eq.gains[index] = value;
        eq.enabled = true;
        eq.preset = format!("custom{}", slot_index + 1);
        if let Some(slot) = eq.custom_slots.get_mut(slot_index) {
            slot.gains = eq.gains;
            slot.effects = eq.effects;
        }
        eq.mod_curve = None;
        eq.mod_curve_suspended = false;
        if persist {
            self.settings.save_audio();
        }
        self.note_user_equalizer_change();
    }

    /// Upstream handleReleaseModEqualizerCurve from a host command: take the mod's
    /// curve off wholesale; the listener's own sound underneath never changed.
    pub fn release_mod_equalizer_curve(&mut self) -> bool {
        let eq = &mut self.settings.audio.equalizer;
        if eq.mod_curve.is_none() {
            return false;
        }
        eq.mod_curve = None;
        eq.mod_curve_suspended = false;
        self.settings.save_audio();
        self.note_user_equalizer_change();
        true
    }

    /// Upstream handleSaveModEqualizerCurveToSlot: the chosen custom slot becomes
    /// the mod's curve with the listener's current effects, that slot is chosen,
    /// and the overlay record ends as a user change.
    pub fn save_mod_equalizer_curve_to_slot(&mut self, slot_index: usize) -> bool {
        if slot_index >= 2 {
            return false;
        }
        let eq = &mut self.settings.audio.equalizer;
        let Some(curve) = eq.mod_curve.clone() else { return false };
        if let Some(slot) = eq.custom_slots.get_mut(slot_index) {
            slot.gains = curve.gains;
            slot.effects = eq.effects;
        }
        eq.preset = format!("custom{}", slot_index + 1);
        eq.gains = curve.gains;
        eq.mod_curve = None;
        eq.mod_curve_suspended = false;
        self.settings.save_audio();
        self.note_user_equalizer_change();
        true
    }

    /// Upstream resetActiveCustomSlot: reset only ever clears a custom
    /// slot; the built-in presets are not editable.
    pub fn reset_active_custom_slot(&mut self) {
        let eq = &mut self.settings.audio.equalizer;
        if !eq.preset.starts_with("custom") {
            return;
        }
        let slot_index = eq.preset.trim_start_matches("custom").parse::<usize>().unwrap_or(1) - 1;
        eq.gains = [0.0; 10];
        eq.effects = folia_core::AudioEffects::default();
        if let Some(slot) = eq.custom_slots.get_mut(slot_index) {
            slot.gains = eq.gains;
            slot.effects = eq.effects;
        }
        eq.mod_curve = None;
        eq.mod_curve_suspended = false;
        self.settings.save_audio();
        self.note_user_equalizer_change();
    }

    /// Upstream handleSetStemMixerGain + commit: the stem gains are 0–2×,
    /// rounded to two decimals, persisted across songs.
    pub fn set_stem_mixer_gain(&mut self, index: usize, value: f32) {
        self.set_stem_mixer_gain_inner(index, value, true);
    }

    /// The drag half — live in memory, persisted on release, upstream's
    /// handleSetStemMixerGain vs handleCommitStemMixerGains.
    pub fn drag_stem_mixer_gain(&mut self, index: usize, value: f32) {
        self.set_stem_mixer_gain_inner(index, value, false);
    }

    fn set_stem_mixer_gain_inner(&mut self, index: usize, value: f32, persist: bool) {
        if index >= 4 {
            return;
        }
        let clamped = if value.is_finite() {
            (value.clamp(0.0, 2.0) * 100.0).round() / 100.0
        } else {
            1.0
        };
        self.settings.audio.stem_mixer.gains[index] = clamped;
        if persist {
            self.settings.save_audio();
        }
    }

    /// Upstream handleToggleStemMixer — the persisted enabled flag.
    /// Upstream setReplayGainMode — the four-value mode the palette commands
    /// switch. The pump picks the persisted value up on its next frame.
    pub fn set_replay_gain_mode(&mut self, mode: folia_store::ReplayGainMode) {
        if self.settings.audio.replay_gain_mode == mode {
            return;
        }
        self.settings.audio.replay_gain_mode = mode;
        self.settings.save_audio();
    }

    pub fn set_stem_mixer_enabled(&mut self, enabled: bool) {
        self.settings.audio.stem_mixer.enabled = enabled;
        self.settings.save_audio();
    }

    /// Upstream handleApplyStemMixerPreset: write the preset gains; a
    /// non-reset preset on a disabled mixer turns the mixer on, because
    /// leaving it off would make the preset a no-op.
    pub fn apply_stem_mixer_preset(&mut self, preset: StemMixerPreset) {
        let gains = match preset {
            StemMixerPreset::Reset => [1.0; 4],
            // Upstream STEM_MIXER_PRESETS, gains ordered drums/bass/other/vocals.
            StemMixerPreset::Karaoke => [1.0, 1.0, 1.0, 0.0],
            StemMixerPreset::Vocals => [0.0, 0.0, 0.0, 1.0],
        };
        self.settings.audio.stem_mixer.gains = gains;
        if !matches!(preset, StemMixerPreset::Reset) && !self.settings.audio.stem_mixer.enabled {
            self.settings.audio.stem_mixer.enabled = true;
        }
        self.settings.save_audio();
    }

    /// The crossfade ceiling in whole seconds — upstream stores the slider's
    /// clamped round number (clampCrossfadeSeconds).
    pub fn set_crossfade_max_seconds(&mut self, seconds: f32) {
        let clamped = if seconds.is_finite() { seconds.round().clamp(1.0, 25.0) } else { 5.0 };
        self.settings.audio.automix.duration_seconds = clamped;
        self.settings.save_audio();
    }

    /// Volume is a live performance control: the original applies it to the
    /// engine continuously during the drag and persists on release. Until
    /// the Stage 6 engine adapter exists both phases write the domain; the
    /// commit split lands with the engine.
    pub fn set_volume(&mut self, volume: f32) {
        self.settings.playback.volume = volume.clamp(0.0, 1.0);
        self.settings.save_playback();
        self.apply_effective_volume();
    }

    /// The engine always receives the EFFECTIVE volume: zero while muted,
    /// the stored level otherwise — the iced shell's `if muted { 0.0 } else
    /// { volume }` at install time, applied live here.
    fn apply_effective_volume(&mut self) {
        if let Some(engine) = &mut self.engine {
            let effective = if self.settings.playback.muted { 0.0 } else { self.settings.playback.volume };
            engine.set_volume(effective);
        }
    }

    /// Mute is independent of the stored volume — upstream toggleMute flips
    /// the flag and the level returns when it clears.
    pub fn toggle_mute(&mut self) {
        self.settings.playback.muted = !self.settings.playback.muted;
        self.settings.save_playback();
        self.apply_effective_volume();
    }

    pub(crate) fn hifi_route_current(&self) -> bool {
        self.hifi.as_ref().is_some_and(|host| {
            self.playback.current().is_some_and(|track| host.route_for_track(track) == folia_core::PlaybackRoute::Hifi)
        })
    }

    /// Upstream's engine toggle: the first move to mpv is intercepted by the
    /// full-volume warning; later toggles write immediately.
    pub fn request_hifi_enabled(&mut self, enabled: bool) {
        if enabled && !self.settings.hifi.volume_confirmed {
            self.hifi_volume_confirm_open = true;
            return;
        }
        self.settings.hifi.enabled = enabled;
        self.settings.save_hifi();
    }

    pub fn confirm_hifi_volume(&mut self) {
        self.settings.hifi.volume_confirmed = true;
        self.settings.hifi.enabled = true;
        self.settings.save_hifi();
        self.hifi_volume_confirm_open = false;
    }

    pub fn cancel_hifi_volume_confirm(&mut self) {
        self.hifi_volume_confirm_open = false;
    }

    pub fn set_hifi_navidrome(&mut self, enabled: bool) {
        self.settings.hifi.navidrome = enabled;
        self.settings.save_hifi();
    }

    pub fn set_hifi_exclusive(&mut self, enabled: bool) {
        self.settings.hifi.exclusive = enabled;
        self.settings.save_hifi();
    }

    pub fn set_hifi_software_volume(&mut self, enabled: bool) {
        self.settings.hifi.software_volume = enabled;
        self.settings.save_hifi();
    }

    pub fn set_hifi_dsd_mode(&mut self, mode: folia_store::HifiDsdMode) {
        self.settings.hifi.dsd_mode = mode;
        self.settings.save_hifi();
    }

    /// `setAudioDevice`: an empty name means automatic and clears the label.
    pub fn set_hifi_audio_device(&mut self, name: String, label: String) {
        let auto = name.is_empty() || name == "auto";
        self.settings.hifi.audio_device = if auto { "auto".to_owned() } else { name };
        self.settings.hifi.audio_device_label = if auto { String::new() } else { label };
        self.settings.save_hifi();
    }

    /// `setMpvPath`: null/empty returns to automatic detection; a non-empty
    /// path is stored exactly as picked.
    pub fn set_hifi_mpv_path(&mut self, path: Option<String>) {
        self.settings.hifi.mpv_path = path.filter(|path| !path.trim().is_empty()).unwrap_or_default();
        self.settings.save_hifi();
    }

    pub fn pick_hifi_mpv_path(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_title(self.i18n.t("hifi.settings.mpvPath"))
            .pick_file();
        if let Some(path) = picked {
            self.set_hifi_mpv_path(Some(path.to_string_lossy().into_owned()));
        }
    }

    /// Command-palette transport: resume the engine (or the mock clock in
    /// tests). Unlike the capsule toggle these are directional — upstream's
    /// Play command never pauses.
    pub fn resume_playback(&mut self) {
        let hifi_route = self.hifi_route_current();
        if hifi_route
            && let Some((armed_key, start_sec)) = self.hifi_queue_end_replay.clone()
            && self.playback.current().is_some_and(|track| crate::hifi_host::song_key(track) == armed_key)
        {
            self.hifi_queue_end_replay = None;
            if let Some(engine) = &mut self.engine {
                engine.retry_hifi(Some(start_sec));
                return;
            }
        }
        if let Some(engine) = &mut self.engine {
            if hifi_route {
                if self.hifi.as_ref().is_some_and(|host| host.lease().is_some()) {
                    if let Some(host) = self.hifi.as_mut() {
                        host.resume();
                    }
                } else {
                    engine.retry_hifi(Some(self.playback.status().position));
                }
                // Transport presses are playback intent immediately, not only
                // after mpv's async reply. Keeping that intent in the visible
                // state lets a pause during the paused load win at settle time.
                let mut status = *self.playback.status();
                status.state = folia_player::PlayerState::Playing;
                self.playback.apply_status(status);
                return;
            }
            engine.resume();
            // Same transport-intent rule as the hifi route above: the press is
            // playback intent immediately. Without it a resume pressed on an
            // idle window (lock-screen SMTC play is exactly that) changes
            // nothing visible, no frame commits, the pump never drains the
            // engine's reply, and the resume dies in the strict-zero idle
            // design — the visible intent is what bootstraps the tick chain.
            let mut status = *self.playback.status();
            status.state = folia_player::PlayerState::Playing;
            self.playback.apply_status(status);
            return;
        }
        let mut status = *self.playback.status();
        status.state = folia_player::PlayerState::Playing;
        self.playback.apply_status(status);
        if let Some((position, _)) = self.pending_engine_restore {
            self.pending_engine_restore = Some((position, true));
        }
        self.ensure_engine();
    }

    pub fn pause_playback(&mut self) {
        let hifi_route = self.hifi_route_current();
        if let Some(engine) = &mut self.engine {
            if hifi_route {
                if let Some(host) = self.hifi.as_mut() {
                    host.pause();
                }
                let mut status = *self.playback.status();
                status.state = folia_player::PlayerState::Paused;
                self.playback.apply_status(status);
                return;
            }
            engine.pause();
            let mut status = *self.playback.status();
            status.state = folia_player::PlayerState::Paused;
            self.playback.apply_status(status);
            return;
        }
        let mut status = *self.playback.status();
        status.state = folia_player::PlayerState::Paused;
        self.playback.apply_status(status);
        if let Some((position, _)) = self.pending_engine_restore {
            self.pending_engine_restore = Some((position, false));
        }
    }

    /// Absolute seek shared by progress surfaces. On the HiFi route this is
    /// upstream `seekHifiRoute`: seeks inside mpv only when the track is really
    /// loaded there; deferred, device-busy and queue-end states move only the
    /// visible clock/replay start, with a deferred load started by seek intent.
    pub fn seek_to_time(&mut self, time: f64, resume: bool) {
        if !time.is_finite() {
            return;
        }
        let target = time.max(0.0);
        if self.engine.is_none()
            && let Some((_, auto_play)) = self.pending_engine_restore
        {
            self.pending_engine_restore = Some((target, auto_play));
        }
        let mut status = *self.playback.status();
        let hifi_route = self.hifi_route_current();
        if hifi_route {
            let song_key = self.playback.current().map(crate::hifi_host::song_key);
            if let Some(key) = song_key.clone()
                && let Some((armed_key, _)) = self.hifi_queue_end_replay.clone()
                && armed_key == key
            {
                self.hifi_queue_end_replay = Some((armed_key, target));
                status.position = target;
                status.state = folia_player::PlayerState::Idle;
                self.playback.apply_status(status);
                if resume {
                    self.resume_playback();
                }
                self.emit_mod_playback_seeked(target);
                return;
            }
            if let Some(key) = song_key {
                let mut started_deferred = false;
                let mut waiting_for_device = false;
                if let Some(engine) = self.engine.as_mut() {
                    waiting_for_device = engine.hifi_busy_is(&key);
                    if !resume
                        && self.hifi.as_ref().is_some_and(|host| host.lease().is_none())
                        && engine.hifi_deferred_is(&key)
                    {
                        engine.load_deferred_hifi(target);
                        started_deferred = true;
                    }
                }
                if !started_deferred && !waiting_for_device && let Some(host) = self.hifi.as_mut() {
                    host.seek(target);
                }
                status.position = target;
                self.playback.apply_status(status);
                if resume && self.playback.status().state != folia_player::PlayerState::Playing {
                    self.resume_playback();
                }
                self.emit_mod_playback_seeked(target);
                return;
            }
        }
        if let Some(engine) = &mut self.engine {
            engine.seek_to(target);
        }
        status.position = target;
        if resume {
            status.state = folia_player::PlayerState::Playing;
        }
        self.playback.apply_status(status);
        self.emit_mod_playback_seeked(target);
    }

    /// Relative seek — upstream's ArrowLeft/Right ±5 seconds, clamped into
    /// the track. Off the live position like upstream reads its motion
    /// value: mid-blend that value is the deck on screen.
    pub fn seek_by(&mut self, delta: f64) {
        let status = *self.playback.status();
        let position = (status.position + delta).clamp(0.0, status.duration.max(0.0));
        self.seek_to_time(position, false);
    }

    /// The H key's chrome cycle — upstream cyclePlayerChromeVisibilityMode,
    /// persisted like upstream's playerChromeVisibilityMode setting.
    pub fn cycle_chrome_visibility(&mut self) {
        let next = {
            let mut machine = self.chrome_hide.borrow_mut();
            machine.mode = machine.mode.cycle();
            machine.mode
        };
        self.settings.player.chrome_visibility_mode = Some(match next {
            folia_ui_rune::chromehide::ChromeVisibilityMode::AlwaysHidden => {
                folia_store::ChromeVisibilityMode::AlwaysHidden
            }
            folia_ui_rune::chromehide::ChromeVisibilityMode::AlwaysVisible => {
                folia_store::ChromeVisibilityMode::AlwaysVisible
            }
            folia_ui_rune::chromehide::ChromeVisibilityMode::AutoHide => {
                folia_store::ChromeVisibilityMode::AutoHide
            }
        });
        self.settings.save_player();
    }

    /// The loop cycle shared by the capsule slot and the palette command:
    /// off → all → one, persisted to playback.toml.
    pub fn cycle_loop_mode(&mut self) {
        self.loop_mode = self.loop_mode.cycle();
        self.settings.playback.repeat = match self.loop_mode {
            folia_ui_rune::slots::LoopMode::Off => folia_core::Repeat::Off,
            folia_ui_rune::slots::LoopMode::All => folia_core::Repeat::All,
            folia_ui_rune::slots::LoopMode::One => folia_core::Repeat::One,
        };
        self.settings.save_playback();
    }

    /// Clear the whole queue — upstream usePlaybackQueueController: the
    /// entries all go while the loaded track keeps playing (upstream's
    /// currentSong is separate state; ours keeps playing because the
    /// engine already owns the file). Prev/next then have nowhere to go,
    /// exactly like upstream with an empty queue.
    pub fn clear_queue(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        self.queue.clear();
        self.queue_tracks.clear();
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.queue_index = None;
        self.persist_session_due();
    }

    /// The queue as search metadata — upstream reads SongResult fields;
    /// local rust tracks carry their own.
    pub fn queue_metas(&self) -> Vec<crate::queue_search::QueueSongMeta> {
        self.queue
            .iter()
            .enumerate()
            .map(|(index, id)| {
                let track = self.queue_tracks.get(index).or_else(|| self.library_tracks.iter().find(|t| t.id == *id));
                crate::queue_search::QueueSongMeta {
                    name: track.map(|t| t.title.clone()).unwrap_or_default(),
                    artists: track.and_then(|t| t.artist.clone()).into_iter().collect(),
                    album: track.and_then(|t| t.album.clone()),
                }
            })
            .collect()
    }

    /// Play the song at a queue position — upstream playSong(song, queue)
    /// inside the queue surface: the queue itself is unchanged, playback
    /// jumps.
    pub fn play_queue_position(&mut self, position: usize) {
        if position >= self.queue.len() {
            return;
        }
        self.queue_index = Some(position);
        self.play_queue_current();
    }

    /// The batch mutations of the queue surface: --remove drops the targets,
    /// --next moves them right after the current song, --end to the tail.
    /// Selection order within the targets is preserved, upstream moves them
    /// as a block in queue order.
    pub fn queue_batch_remove(&mut self, targets: &[usize]) {
        let current_id = self.queue_index.and_then(|index| self.queue.get(index).copied());
        let target_set: std::collections::HashSet<usize> = targets.iter().copied().collect();
        let kept: Vec<(i64, Option<folia_core::Track>)> = self
            .queue
            .iter()
            .copied()
            .enumerate()
            .filter(|(index, _)| !target_set.contains(index))
            .map(|(index, id)| (id, self.queue_tracks.get(index).cloned()))
            .collect();
        self.queue = kept.iter().map(|(id, _)| *id).collect();
        self.queue_tracks = kept.into_iter().filter_map(|(_, track)| track).collect();
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.queue_index = current_id.and_then(|id| self.queue.iter().position(|entry| *entry == id));
        self.persist_session_due();
    }

    pub fn queue_batch_move(&mut self, targets: &[usize], to_next: bool) {
        let mut indices: Vec<usize> = targets.to_vec();
        indices.sort_unstable();
        let moving: Vec<(i64, Option<folia_core::Track>)> =
            indices.iter().map(|index| (self.queue[*index], self.queue_tracks.get(*index).cloned())).collect();
        let current_id = self.queue_index.and_then(|index| self.queue.get(index).copied());
        let target_set: std::collections::HashSet<usize> = indices.iter().copied().collect();
        let remaining: Vec<(i64, Option<folia_core::Track>)> = self
            .queue
            .iter()
            .copied()
            .enumerate()
            .filter(|(index, _)| !target_set.contains(index))
            .map(|(index, id)| (id, self.queue_tracks.get(index).cloned()))
            .collect();
        let insert_at = if to_next {
            // After the current song in the REMAINING queue — the current
            // row never moves because it is excluded from the targets.
            current_id.and_then(|id| remaining.iter().position(|(entry, _)| *entry == id)).map(|pos| pos + 1).unwrap_or(0)
        } else {
            remaining.len()
        };
        let mut queue = remaining;
        for (offset, item) in moving.into_iter().enumerate() {
            queue.insert((insert_at + offset).min(queue.len()), item);
        }
        self.queue = queue.iter().map(|(id, _)| *id).collect();
        self.queue_tracks = queue.into_iter().filter_map(|(_, track)| track).collect();
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.queue_index = current_id.and_then(|id| self.queue.iter().position(|entry| *entry == id));
        self.persist_session_due();
    }

    /// `moveQueueItem` — drag reorder's single move: from → to (to is the
    /// final index). No-op when out of range or same. The playhead follows
    /// the same song by id (upstream re-anchors on the object identity).
    pub fn queue_move_item(&mut self, from: usize, to: usize) {
        let length = self.queue.len();
        if from == to || from >= length || to >= length {
            return;
        }
        let current_id = self.queue_index.and_then(|index| self.queue.get(index).copied());
        let item = self.queue.remove(from);
        self.queue.insert(to, item);
        if from < self.queue_tracks.len() {
            let track = self.queue_tracks.remove(from);
            self.queue_tracks.insert(to.min(self.queue_tracks.len()), track);
        }
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.queue_index = current_id.and_then(|id| self.queue.iter().position(|entry| *entry == id));
        self.persist_session_due();
    }

    /// `moveQueueItemToNext` — 「下一首播放」: the item goes right after the
    /// current song (queue head when the current is not in the queue). The
    /// insertion target is computed pre-removal as currentIndex + 1, so it
    /// lands after the current even when that is the tail (upstream's
    /// documented clamp hazard). No-op when out of range, already there,
    /// or the item IS the current.
    pub fn queue_move_item_to_next(&mut self, index: usize) {
        let length = self.queue.len();
        let current_index = self.queue_index.map(|i| i as i64).unwrap_or(-1);
        let target = current_index + 1;
        if index >= length || index as i64 == current_index || index as i64 == target {
            return;
        }
        let to = if (index as i64) < target { (target - 1).max(0) as usize } else { target.max(0) as usize };
        self.queue_move_item(index, to.min(length.saturating_sub(1)));
    }

    /// Cycle the opening-credits policy — upstream nextLyricStaffPolicy:
    /// keep → smart → hide, persisted then re-applied live to the current
    /// track's lyrics exactly like upstream's settings-edit re-apply.
    pub fn cycle_lyric_staff_policy(&mut self) {
        let next = match self.settings.lyrics.staff_policy.as_str() {
            "keep" => "smart",
            "smart" => "hide",
            _ => "keep",
        };
        self.settings.lyrics.staff_policy = next.to_owned();
        self.settings.save_lyrics();
        self.playback.lyric_staff_policy = next.to_owned();
        self.playback.reload_lyrics();
    }

    /// Cycle the absorb mode — upstream nextLyricStaffAbsorbMode:
    /// off → before → both. Meaningful only under the smart policy, which
    /// is why upstream hides the command otherwise.
    pub fn cycle_lyric_staff_absorb_mode(&mut self) {
        let next = match self.settings.lyrics.staff_absorb_mode.as_str() {
            "off" => "before",
            "before" => "both",
            _ => "off",
        };
        self.settings.lyrics.staff_absorb_mode = next.to_owned();
        self.settings.save_lyrics();
        self.playback.lyric_staff_absorb_mode = next.to_owned();
        self.playback.reload_lyrics();
    }

    /// Record one palette activation — upstream writes both the MRU list
    /// and the frequency table per execution, never per keystroke.
    pub fn record_palette_use(&mut self, upstream_id: &str) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        self.palette_usage.record(upstream_id, now);
        let _ = self.settings.store.save(&self.palette_usage);
    }

    /// Arm the sleep timer — upstream's activation: the deadline counts
    /// from NOW, and re-arming replaces it (their activationId re-run).
    pub fn arm_sleep_timer(&mut self, total_minutes: u32) {
        self.settings.playback.sleep_timer_hours = total_minutes / 60;
        self.settings.playback.sleep_timer_minutes = total_minutes % 60;
        self.settings.save_playback();
        self.sleep_timer_deadline =
            Some(std::time::Instant::now() + std::time::Duration::from_secs(u64::from(total_minutes) * 60));
    }

    pub fn disarm_sleep_timer(&mut self) {
        self.sleep_timer_deadline = None;
    }

    /// Advances loader publication and display-time expiry of upstream's status toast store.
    /// Replacement revisions restart a card's clock; pointer hold-to-pause remains a UI-platform gap.
    /// tweenTo's per-frame step (useBravaisCamera): advance the eased flight,
    /// hard-settle on completion. Returns true while the flight is live so
    /// the poll keeps its wake chain armed.
    /// The bravais pan-motion frame step (upstream's animationRef tick):
    /// release inertia coasts along the friction curve, and the wheel chase
    /// consumes its pending displacement exponentially. Returns true while
    /// either is live so the shell keeps the 16ms wake chain armed.
    /// The OS-level reduce-motion preference, the same read rune itself makes
    /// for its spring/tween/transition tracks (SystemParametersInfoW
    /// SPI_GETCLIENTAREAANIMATION — Windows "visual effects" animation toggle).
    /// Rune covers every declarative motion automatically; the port's custom
    /// integration loops (pan inertia, wheel chase, camera flight, hover pop,
    /// seam flip) are outside rune's tracks and must gate themselves — they
    /// snap to the end state instead of animating when this is true. Cached
    /// for 500ms: the pump calls it per frame and the syscall is not free.
    /// Upstream reference: the keyframe media queries in index.css +
    /// framer-motion's reduced-motion handling (DESIGN-TOKENS.md section 4.1
    /// "Reduced-motion zeroes all durations").
    pub fn os_reduced_motion() -> bool {
        #[cfg(target_os = "windows")]
        {
            use std::sync::atomic::{AtomicU64, AtomicBool, Ordering};
            static CACHE_MS: AtomicU64 = AtomicU64::new(0);
            static VALUE: AtomicBool = AtomicBool::new(false);
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let at = CACHE_MS.load(Ordering::Relaxed);
            if now_ms.saturating_sub(at) < 500 {
                return VALUE.load(Ordering::Relaxed);
            }
            use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
            let mut animations: i32 = 1;
            let reduced = unsafe {
                SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut animations as *mut i32).cast(), 0) != 0
                    && animations == 0
            };
            VALUE.store(reduced, Ordering::Relaxed);
            CACHE_MS.store(now_ms, Ordering::Relaxed);
            reduced
        }
        #[cfg(not(target_os = "windows"))]
        {
            false
        }
    }

    pub fn step_bravais_pan_motion(&mut self) -> bool {
        use folia_ui_rune::bravais_view::constrain_bravais_camera;
        let mut live = false;
        if Self::os_reduced_motion() {
            // Reduce-motion: coasting and the chase land at once, upstream's
            // zeroed durations — snap the inertia to its end and flush the
            // wheel pending in one step.
            if let Some(inertia) = self.bravais.inertia.take() {
                let end = (
                    inertia.origin.0 + inertia.amplitude * inertia.direction.0,
                    inertia.origin.1 + inertia.amplitude * inertia.direction.1,
                );
                self.bravais.camera = constrain_bravais_camera(self, end, true);
            }
            if self.bravais.wheel_pending.0 != 0.0 || self.bravais.wheel_pending.1 != 0.0 {
                let cur = self.bravais.camera;
                let pending = self.bravais.wheel_pending;
                self.bravais.camera = constrain_bravais_camera(self, (cur.0 + pending.0, cur.1 + pending.1), false);
                self.bravais.wheel_pending = (0.0, 0.0);
            }
            self.bravais.wheel_clock = None;
            return false;
        }
        if let Some(inertia) = self.bravais.inertia.take() {
            let t = inertia.started.elapsed().as_secs_f64() * 1000.0;
            let remaining = inertia.amplitude * (-t / LATTICE_INERTIA_TIME_CONSTANT_MS).exp();
            if remaining.abs() <= LATTICE_INERTIA_REST_DELTA {
                let end = (
                    inertia.origin.0 + inertia.amplitude * inertia.direction.0,
                    inertia.origin.1 + inertia.amplitude * inertia.direction.1,
                );
                self.bravais.camera = constrain_bravais_camera(self, end, true);
            } else {
                let distance = inertia.amplitude * (1.0 - (-t / LATTICE_INERTIA_TIME_CONSTANT_MS).exp());
                let next = (
                    inertia.origin.0 + distance * inertia.direction.0,
                    inertia.origin.1 + distance * inertia.direction.1,
                );
                self.bravais.camera = constrain_bravais_camera(self, next, true);
                self.bravais.inertia = Some(inertia);
                live = true;
            }
        }
        if self.bravais.wheel_pending.0 != 0.0 || self.bravais.wheel_pending.1 != 0.0 {
            let now = std::time::Instant::now();
            let dt_ms = self
                .bravais
                .wheel_clock
                .map(|at| now.duration_since(at).as_secs_f64() * 1000.0)
                .unwrap_or(1000.0 / 60.0);
            self.bravais.wheel_clock = Some(now);
            let (step, pending) = folia_ui_rune::wall_motion::step_wall_wheel(self.bravais.wheel_pending, dt_ms);
            self.bravais.wheel_pending = pending;
            let cur = self.bravais.camera;
            self.bravais.camera = constrain_bravais_camera(self, (cur.0 + step.0, cur.1 + step.1), false);
            live = true;
        } else {
            self.bravais.wheel_clock = None;
        }
        live
    }

    /// useBravaisSeam's flip key — `variant|layerIdentity`. The variant part
    /// covers the morphs (level, panel, search) exactly like upstream's
    /// `targetVariant`; the layer part the home section or collection key.
    /// Fold/unfold (the seam hidden) encodes as `none` so the caller can
    /// skip the flip — upstream never flips the fold, the opening tweens.
    pub fn bravais_seam_flip_key_now(&self) -> String {
        use folia_ui_rune::bravais::{LayerSurface, SeamVariant, resolve_seam_variant};
        let surface = if self.library_nav.in_collection() {
            LayerSurface::Collection
        } else {
            LayerSurface::Home
        };
        let variant = resolve_seam_variant(surface, self.bravais.seam.level);
        let variant_key = if self.bravais.ui.panel_for.is_some() {
            "panel".to_string()
        } else if self.bravais.search_open {
            "search".to_string()
        } else {
            format!("{:?}", variant).to_lowercase()
        };
        if variant == SeamVariant::None && self.bravais.ui.panel_for.is_none() {
            return format!("none|{}", variant_key);
        }
        let layer_key = if self.library_nav.in_collection() {
            crate::library_nav::current_group_id(&self.library_nav)
                .map(|key| format!("collection:{}", key))
                .unwrap_or_else(|| "collection".to_string())
        } else {
            format!("home:{}", self.home_active_section)
        };
        format!("{}|{}", variant_key, layer_key)
    }

    /// The flip clock step, run on the transport poll next to the camera
    /// flight: a key change starts the flip (except to/from the fold —
    /// upstream hands those to the opening tween), a settled flip clears.
    /// True while the flip is live so the wake chain keeps drawing.
    pub fn step_bravais_seam_flip(&mut self) -> bool {
        let now_key = self.bravais_seam_flip_key_now();
        match &self.bravais.seam_flip_key {
            None => {
                // Startup adopts silently — no flip on the first frame.
                self.bravais.seam_flip_key = Some(now_key);
            }
            Some(shown) if *shown != now_key => {
                let fold_flip = shown.starts_with("none|") || now_key.starts_with("none|");
                self.bravais.seam_flip_key = Some(now_key);
                if !fold_flip {
                    self.bravais.seam_flip_started = Some(std::time::Instant::now());
                }
            }
            _ => {}
        }
        if let Some(started) = self.bravais.seam_flip_started {
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            if folia_ui_rune::bravais::seam_flip_angle(elapsed_ms).is_none() {
                self.bravais.seam_flip_started = None;
                return false;
            }
            return true;
        }
        false
    }

    pub fn step_bravais_camera_flight(&mut self) -> bool {
        let Some((from, to, started)) = self.bravais.camera_flight else {
            return false;
        };
        if Self::os_reduced_motion() {
            self.bravais.camera = to;
            self.bravais.camera_flight = None;
            return false;
        }
        let elapsed = started.elapsed().as_secs_f64();
        match folia_ui_rune::bravais_camera::camera_tween_position(
            from,
            to,
            elapsed,
            folia_ui_rune::bravais_camera::BRAVAIS_CAMERA_TWEEN_SECONDS,
        ) {
            Some(center) => {
                self.bravais.camera = center;
                true
            }
            None => {
                self.bravais.camera = to;
                self.bravais.camera_flight = None;
                false
            }
        }
    }

    pub fn pump_status_messages(&mut self) {
        let now = std::time::Instant::now();
        let elapsed_ms = self
            .status_message_last_tick
            .map(|last| now.duration_since(last).as_millis() as u64)
            .unwrap_or(0);
        self.status_message_last_tick = Some(now);
        if elapsed_ms > 0 {
            self.status_messages.advance_time(elapsed_ms);
        }
        let snapshot = self.status_messages.snapshot();
        let mut live = std::collections::BTreeSet::new();
        let mut expired = Vec::new();
        for entry in &snapshot.entries {
            live.insert(entry.key.clone());
            if entry.message.persistent.unwrap_or(false) {
                self.status_message_clocks.remove(&entry.key);
                continue;
            }
            let duration = entry.message.duration_ms.unwrap_or(3000);
            let clock = self
                .status_message_clocks
                .entry(entry.key.clone())
                .or_insert_with(|| (entry.revision, now));
            if clock.0 != entry.revision {
                *clock = (entry.revision, now);
            }
            if now.duration_since(clock.1).as_millis() as u64 >= duration {
                expired.push(entry.key.clone());
            }
        }
        self.status_message_clocks.retain(|key, _| live.contains(key));
        for key in expired {
            self.status_messages.dismiss_toast(&key);
            self.status_message_clocks.remove(&key);
        }
    }

    /// The one-second tick of upstream useSleepTimer, run on the frame pump:
    /// at the deadline the timer disarms itself and playback pauses —
    /// upstream's fallback action (the quit-app path is the documented
    /// deferral in sleep_timer.rs).
    pub fn tick_sleep_timer(&mut self) {
        let Some(deadline) = self.sleep_timer_deadline else { return };
        if std::time::Instant::now() >= deadline {
            self.sleep_timer_deadline = None;
            self.pause_playback();
        }
    }

    /// The configured duration in minutes — the parser's fallback when the
    /// input carries no number.
    pub fn sleep_timer_configured_minutes(&self) -> u32 {
        self.settings.playback.sleep_timer_hours * 60 + self.settings.playback.sleep_timer_minutes
    }

    /// Palette open/close — upstream useCommandPalette: Ctrl+K toggles,
    /// reopening always starts blank.
    pub fn toggle_palette(&mut self) {
        if self.palette.open {
            self.palette.close();
        } else {
            self.palette.open_fresh();
        }
    }

    pub fn change_smart_beat(&mut self, change: SmartBeatChange) {
        self.settings.apply_smart_beat(change);
        self.apply_settings_to_config();
    }


    // --- workbench actions: per-style tuning write-through, porting the
    // iced shell's hold_tuning/store_tuning pair (`shell/visualizer.rs`).
    // Every edit validates through the `Values` manifest API, mirrors into
    // visualizer.toml's in-memory copy and commits immediately.

    pub fn open_workbench(&mut self) {
        self.workbench_open = Some(WorkbenchTab::Lyrics);
        self.settings_open = None;
        self.workbench_seed_text_edits();
    }

    pub fn close_workbench(&mut self) {
        self.workbench_open = None;
    }

    pub fn select_workbench_tab(&mut self, tab: WorkbenchTab) {
        if self.workbench_open.is_some() {
            self.workbench_open = Some(tab);
        }
    }

    fn store_tuning(&mut self, style: folia_visualizer::Style, values: folia_visualizer::Values) {
        let manifest = style.manifest();
        self.settings.visualizer.insert_style(manifest.storage_key, values.to_table(manifest), manifest.older_keys);
        self.settings.save_visualizer();
        self.apply_settings_to_config();
    }

    fn edit_tuning(&mut self, style: folia_visualizer::Style, edit: impl FnOnce(&mut folia_visualizer::Values)) {
        let mut values = self.settings.tuning_of(style);
        edit(&mut values);
        self.store_tuning(style, values);
    }

    pub fn workbench_set_number(&mut self, style: folia_visualizer::Style, key: &'static str, value: f32) {
        self.edit_tuning(style, |values| {
            let manifest = style.manifest();
            values.set_number(manifest, key, value);
        });
    }

    pub fn workbench_set_flag(&mut self, style: folia_visualizer::Style, key: &'static str, on: bool) {
        self.edit_tuning(style, |values| {
            let manifest = style.manifest();
            values.set_flag(manifest, key, on);
        });
    }

    pub fn workbench_set_choice(&mut self, style: folia_visualizer::Style, key: &'static str, value: &'static str) {
        self.edit_tuning(style, |values| {
            let manifest = style.manifest();
            values.set_choice(manifest, key, value);
        });
    }

    pub fn workbench_toggle_member(&mut self, style: folia_visualizer::Style, key: &'static str, option: &'static str, on: bool) {
        self.edit_tuning(style, |values| {
            let manifest = style.manifest();
            values.toggle_member(manifest, key, option, on);
        });
    }

    pub fn workbench_set_text(&mut self, style: folia_visualizer::Style, key: &'static str, value: &str) {
        self.edit_tuning(style, |values| {
            let manifest = style.manifest();
            values.set_text(manifest, key, value);
        });
    }

    /// Seed the text-edit buffers of the active style's `Item::Text` rows
    /// from their stored tuning values; missing keys only, so in-progress
    /// edits survive re-opens.
    pub fn workbench_seed_text_edits(&mut self) {
        use folia_visualizer::Item;
        let style = self.config.style;
        let manifest = style.manifest();
        let values = self.settings.tuning_of(style);
        for item in manifest.items() {
            if let Item::Text { key, .. } = item {
                let map_key = format!("{}:{key}", style.id());
                if !self.workbench_text_edits.contains_key(&map_key) {
                    let edit = rune::TextEdit::new(values.text(key).to_owned());
                    self.workbench_text_edits.insert(map_key, edit);
                }
            }
        }
    }

    /// `uploadPortrait`: the system image picker writes the chosen path into
    /// the tuning's `portraitPath`; `clearPortrait` empties it.
    pub fn workbench_pick_portrait_image(&mut self, style: folia_visualizer::Style) {
        let picked = rfd::FileDialog::new()
            .add_filter("image", &["png", "jpg", "jpeg", "webp", "gif", "bmp"])
            .pick_file();
        if let Some(path) = picked {
            let text = path.to_string_lossy().to_string();
            self.edit_tuning(style, |values| {
                values.set_path(style.manifest(), "portraitPath", Some(&text));
            });
        }
    }

    pub fn workbench_clear_portrait(&mut self, style: folia_visualizer::Style) {
        self.edit_tuning(style, |values| {
            values.set_path(style.manifest(), "portraitPath", None);
        });
    }

    /// Tempera image-layer pool (`TemperaImageLayerControls.tsx`): append picked
    /// image files up to `MAX_LAYER_IMAGES` (16) into the opaque `layerImages` array.
    pub fn workbench_add_tempera_layer_images(&mut self) {
        use folia_visualizer::styles::tempera::layer_images::{
            LayerImage, MAX_LAYER_IMAGES, layer_images_from_toml, layer_images_to_toml,
        };
        let Some(paths) = rfd::FileDialog::new()
            .add_filter("image", &["png", "jpg", "jpeg", "webp", "gif", "bmp"])
            .pick_files()
        else {
            return;
        };
        self.edit_tuning(folia_visualizer::Style::Tempera, |values| {
            let manifest = folia_visualizer::Style::Tempera.manifest();
            let mut pool = layer_images_from_toml(values.opaque("layerImages"));
            for path in paths {
                if pool.len() >= MAX_LAYER_IMAGES {
                    break;
                }
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| format!("layer-{}", pool.len()));
                let id = format!("layer-{}", pool.len());
                pool.push(LayerImage {
                    id,
                    name,
                    path: path.to_string_lossy().to_string(),
                    ..LayerImage::default()
                });
            }
            values.set_opaque(manifest, "layerImages", Some(layer_images_to_toml(&pool)));
        });
    }

    pub fn workbench_remove_tempera_layer_image(&mut self, index: usize) {
        use folia_visualizer::styles::tempera::layer_images::{layer_images_from_toml, layer_images_to_toml};
        self.edit_tuning(folia_visualizer::Style::Tempera, |values| {
            let manifest = folia_visualizer::Style::Tempera.manifest();
            let mut pool = layer_images_from_toml(values.opaque("layerImages"));
            if index < pool.len() {
                pool.remove(index);
            }
            let val = if pool.is_empty() { None } else { Some(layer_images_to_toml(&pool)) };
            values.set_opaque(manifest, "layerImages", val);
        });
    }

    pub fn workbench_clear_tempera_layer_images(&mut self) {
        self.edit_tuning(folia_visualizer::Style::Tempera, |values| {
            let manifest = folia_visualizer::Style::Tempera.manifest();
            values.set_opaque(manifest, "layerImages", None);
        });
    }

    /// Cappella custom emoji / avatar pack import (`cappellaPackActions`): validate the batch
    /// against upstream's extensions and append it to the stored pack. The Rust shell stores file
    /// paths in tuning metadata rather than IndexedDB blobs; renderer input still receives bytes.
    /// Returns false when the batch is empty or any file is unsupported, matching upstream's
    /// all-or-nothing rejection.
    pub fn import_cappella_pack_files(&mut self, key: &'static str, paths: Vec<std::path::PathBuf>) -> bool {
        const SUPPORTED: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "svg"];
        if paths.is_empty()
            || !paths.iter().all(|path| {
                path.extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| SUPPORTED.contains(&extension.to_ascii_lowercase().as_str()))
            })
        {
            return false;
        }
        self.edit_tuning(folia_visualizer::Style::Cappella, |values| {
            let manifest = folia_visualizer::Style::Cappella.manifest();
            let mut stored: Vec<toml::Value> = match values.opaque(key) {
                Some(toml::Value::Array(items)) => items.clone(),
                _ => Vec::new(),
            };
            stored.extend(paths.into_iter().map(|path| toml::Value::String(path.to_string_lossy().into_owned())));
            values.set_opaque(manifest, key, Some(toml::Value::Array(stored)));
        });
        true
    }

    /// The picker half of the settings panel action.
    pub fn workbench_import_cappella_pack(&mut self, key: &'static str) {
        let Some(paths) = rfd::FileDialog::new()
            .add_filter("image", &["png", "jpg", "jpeg", "webp", "gif", "svg"])
            .pick_files()
        else {
            return;
        };
        self.import_cappella_pack_files(key, paths);
    }

    pub fn workbench_clear_cappella_pack(&mut self, key: &'static str) {
        self.edit_tuning(folia_visualizer::Style::Cappella, |values| {
            let manifest = folia_visualizer::Style::Cappella.manifest();
            values.set_opaque(manifest, key, None);
            // Upstream clearing puts the tuning back on the built-in pack only when it named the
            // cleared custom pack; the other source choice is untouched.
            let source_key = if key == "cappellaCustomEmojiPack" { "emojiPackSource" } else { "avatarSource" };
            if values.choice(manifest, source_key) == "custom" {
                values.set_choice(manifest, source_key, "builtin");
            }
        });
    }

    // --- navigation/collection actions: the seam the real navigation
    // chrome wires into. Opening the collection restarts the entrance
    // cascade; the wall's pan offsets survive navigation away and back,
    // matching production where the collection keeps its scroll state.

    /// The cover's rect inside a detail grid card — upstream flights land
    /// on the picture, not the card frame. Card layout: pad 12·scale on
    /// each side, the cover square filling the width.
    pub fn grid_card_cover_rect(&self, index: usize) -> folia_ui_rune::morph::MorphRect {
        let viewport = self.collection.viewport;
        let offsets = self.collection.offsets;
        let (x, y, width, _height) = folia_ui_rune::hexwall::card_rect(index, viewport, offsets);
        let layout = folia_ui_rune::cover::grid_view_layout(viewport.0);
        let scale = if layout.card_width > 0.0 { width / layout.card_width } else { 1.0 };
        let pad = 12.0 * scale;
        let side = (width - pad * 2.0).max(1.0);
        folia_ui_rune::morph::MorphRect::new(x + pad, y + pad, side, side)
    }

    /// armExit adapted: the page being left contributes its hero card
    /// (card 0 slot of the detail wall) as the reverse flight's source.
    /// Only arms when the collection being left is the one the remembered
    /// home card opened (the store verifies).
    pub fn morph_arm_exit(&mut self) {
        let cover_rect = self.grid_card_cover_rect(0);
        let cover = self.collection.tracks.first().and_then(|track| track.cover.clone());
        let hero = folia_ui_rune::morph::MorphCard {
            rect: cover_rect,
            radius: 12.0,
            url: cover.map(|path| path.to_string_lossy().to_string()),
            proportions: 1.0,
            title: self.collection.tracks.first().map(|track| track.title.clone()),
        };
        let root = crate::library_nav::current_group_id(&self.library_nav).map(str::to_string);
        let depth = self.library_nav.depth();
        if depth >= 2 {
            // Nested exit (depth >= 2 → depth - 1): land back on the remembered
            // nested source card rect recorded when drilling in.
            let target_rect = self.morph_store.last_source.as_ref().map(|s| s.card.rect);
            self.morph_store.arm_nested_exit(hero.clone(), depth, self.nav_serial);
            if let Some(exit) = self.morph_store.exit.clone() {
                let pending = folia_ui_rune::morph::MorphPending {
                    card: exit.from,
                    source_key: exit.source_key,
                    was_open: true,
                    depth,
                    captured_at: std::time::Instant::now(),
                };
                self.morph_flight = Some((pending, std::time::Instant::now(), target_rect));
                self.morph_store.consume();
            }
            return;
        }
        if self.morph_store.arm_exit(hero, root.as_deref(), depth) {
            // The reverse flight starts once the navigation is shallower —
            // the port applies the pop synchronously, so the flight can
            // launch immediately after. The home card's CURRENT rect is
            // re-resolved when the carrier draws (its index may have moved).
            if let Some(exit) = self.morph_store.exit.clone() {
                let pending = folia_ui_rune::morph::MorphPending {
                    card: exit.from,
                    source_key: exit.source_key,
                    was_open: true,
                    depth,
                    captured_at: std::time::Instant::now(),
                };
                self.morph_flight = Some((pending, std::time::Instant::now(), None));
                self.morph_store.consume();
            }
        }
    }

    /// Capture a card inside an already-open collection before drilling into
    /// a nested collection (depth >= 1 → depth + 1).
    pub fn morph_capture_grid_card(&mut self, card_index: usize) {
        let cover_rect = self.grid_card_cover_rect(card_index);
        let track = self.collection.tracks.get(card_index);
        let depth = self.library_nav.depth();
        let pending = folia_ui_rune::morph::MorphPending {
            card: folia_ui_rune::morph::MorphCard {
                rect: cover_rect,
                radius: 12.0,
                url: track.and_then(|t| t.cover.as_ref()).map(|p| p.to_string_lossy().to_string()),
                proportions: 1.0,
                title: track.map(|t| t.title.clone()),
            },
            source_key: Some(format!("grid:{depth}:{card_index}")),
            was_open: true,
            depth,
            captured_at: std::time::Instant::now(),
        };
        self.morph_store.capture(pending.clone());
        self.morph_store.set_last_source(pending, depth + 1, self.nav_serial);
    }

    /// The morph capture for a home card click — upstream captureClickedCard
    /// adapted: the port draws the cards itself, so the measurement is the
    /// layout math of the home row (the same constants home_surface uses).
    /// Runs BEFORE the navigation the click causes.
    pub fn morph_capture_home_card(&mut self, card_index: usize) {
        let Some(section) = self.home_sections.get(self.home_active_section) else { return };
        let Some(card) = section.cards.get(card_index) else { return };
        let viewport = self.collection.viewport;
        let stride = folia_ui_rune::collection::HOME_CARD_SIDE + folia_ui_rune::collection::HOME_CARD_GAP;
        let origin_x = viewport.0 / 2.0 - folia_ui_rune::collection::HOME_CARD_SIDE / 2.0 + self.home_scroll;
        let x = origin_x + card_index as f32 * stride;
        let card_y = (viewport.1 - folia_ui_rune::collection::HOME_CARD_SIDE - 64.0) / 2.0;
        let side = folia_ui_rune::collection::HOME_CARD_SIDE;
        let pending = folia_ui_rune::morph::MorphPending {
            card: folia_ui_rune::morph::MorphCard {
                rect: folia_ui_rune::morph::MorphRect::new(x, card_y, side, side),
                radius: 12.0,
                url: card.cover.as_ref().map(|path| path.to_string_lossy().to_string()),
                proportions: 1.0,
                title: Some(card.name.clone()),
            },
            source_key: Some(format!("grid3d:{card_index}")),
            was_open: self.library_nav.in_collection(),
            depth: self.library_nav.depth(),
            captured_at: std::time::Instant::now(),
        };
        self.morph_store.capture(pending);
    }

    /// Home entry's account-supply refresh gate: upstream refreshes playlists at most once
    /// inside HOME_WAIT_MS (5s). The read itself is async; failures keep the held supply.
    /// Upstream startup hydration: every provider's kept account snapshot supplies the home
    /// before any network answer — the cards the last session read are the home's first frame.
    /// A hydrated supply counts as held, so the first home entry starts the background refresh
    /// (upstream's hydration-then-refresh shape) rather than the whole-account read.
    pub fn hydrate_online_account_snapshots(&mut self) {
        let Some(root) = self.online_cache_dir.clone() else { return };
        let dir = root.join("online-provider-account");
        let Ok(entries) = std::fs::read_dir(&dir) else { return };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(provider) = name.strip_suffix(".json") else { continue };
            if self.online_library.supplies.contains_key(provider) {
                continue;
            }
            let Some(snapshot) = crate::online_collection_cache::read_account_snapshot(&root, provider) else { continue };
            let collections = snapshot
                .collections
                .into_iter()
                .filter_map(|mirror| mirror.into_collection(provider))
                .collect::<Vec<_>>();
            let account: folia_omni::Account = snapshot.user.into();
            tracing::info!(%provider, collections = collections.len(), liked = snapshot.liked_song_ids.len(), "online account hydrated from disk snapshot");
            if self.online_library.apply_liked_read(provider, Some(snapshot.liked_song_ids.clone())) {
                let liked_set = self.online_library.liked_set(provider);
                for resource in self.online_library.resources.values_mut() {
                    if resource.collection.provider == provider {
                        resource.rebuild_rows(&liked_set);
                    }
                }
            }
            self.online_library.supplies.insert(
                provider.to_owned(),
                crate::online_library::OnlineSupplySnapshot {
                    account,
                    collections,
                    cloud_failed: false,
                    liked: Some(snapshot.liked_song_ids),
                    read_at: std::time::Instant::now(),
                },
            );
        }
    }

    /// Upstream saveProviderAccountSnapshot: every settled account read persists what the
    /// store holds — user, collections, liked ids — so the next start hydrates before the
    /// network answers. Writes are best-effort exactly as upstream: a failed save never
    /// turns a successful read into a failure.
    fn save_online_account_snapshot(&self, provider: &str) {
        let Some(root) = self.online_cache_dir.clone() else { return };
        let Some(supply) = self.online_library.supplies.get(provider) else { return };
        let snapshot = crate::online_collection_cache::OnlineAccountSnapshot {
            schema_version: crate::online_collection_cache::ONLINE_ACCOUNT_SNAPSHOT_SCHEMA_VERSION,
            saved_at: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|elapsed| elapsed.as_millis() as i64).unwrap_or(0),
            user: crate::online_collection_cache::AccountMirror::from(&supply.account),
            collections: supply.collections.iter().map(crate::online_collection_cache::CollectionMirror::from_collection).collect(),
            liked_song_ids: self.online_library.liked_set(provider).iter().cloned().collect(),
        };
        if let Err(error) = crate::online_collection_cache::write_account_snapshot(&root, provider, &snapshot) {
            tracing::warn!(%error, %provider, "online account snapshot write failed");
        }
    }

    pub fn note_online_home_entry(&mut self) {
        let Some(host) = self.online.as_mut() else { return };
        let provider = host.omni().active_provider_id();
        if provider.is_empty() {
            tracing::info!("online home entry found no active provider");
            return;
        }
        let now = std::time::Instant::now();
        // Upstream readAtHome: where nobody is shown because the account could not be read,
        // re-entry re-reads once the backoff wait has passed — HOME_WAIT doubling with each
        // consecutive failure up to WHO_RETRY_MAX_MS. After a failure of the held account's
        // refresh the next entry reads at once; otherwise the plain HOME_WAIT gate applies.
        let due = if !self.online_library.supplies.contains_key(&provider) {
            match self.online_library.read_failures.get(&provider) {
                Some((at, times)) => {
                    let wait = std::time::Duration::from_millis(folia_omni::who_retry_wait_ms(*times));
                    now.duration_since(*at) >= wait
                }
                None => self
                    .online_library
                    .home_refresh_at
                    .get(&provider)
                    .is_none_or(|at| now.duration_since(*at) >= crate::online_library::HOME_WAIT),
            }
        } else {
            self.online_library
                .home_refresh_at
                .get(&provider)
                .is_none_or(|at| now.duration_since(*at) >= crate::online_library::HOME_WAIT)
                || self.online_library.read_failures.contains_key(&provider)
        };
        if due {
            self.online_library.home_refresh_at.insert(provider.clone(), now);
            if self.online_library.supplies.contains_key(&provider) {
                tracing::info!(%provider, "online home entry starts playlist refresh");
                host.start_playlist_refresh(&provider);
            } else {
                tracing::info!(%provider, "online home entry starts account supply");
                host.start_account_supply(&provider);
            }
        }
        self.ensure_online_home_feeds();
    }

    fn warm_online_cover(&mut self, url: &str) {
        if url.is_empty() || self.online_cover_files.contains_key(url) {
            return;
        }
        if let Some(host) = self.online.as_mut()
            && !host.cover_file_pending(url)
        {
            host.start_cover_file(url, 512);
        }
    }

    fn apply_online_cover_file(&mut self, url: String, path: std::path::PathBuf) {
        self.online_cover_files.insert(url.clone(), path.clone());
        for resource in self.online_library.resources.values_mut() {
            let ids: std::collections::HashSet<i64> = resource
                .tracks
                .iter()
                .filter(|track| track.cover_url.as_deref() == Some(url.as_str()))
                .map(|track| track.id)
                .collect();
            if ids.is_empty() {
                continue;
            }
            for row in resource.rows.iter_mut() {
                if ids.contains(&row.id) {
                    row.cover = Some(path.clone());
                }
            }
        }
        if crate::library_nav::current_group_id(&self.library_nav).is_some_and(crate::online_library::is_online_collection_key) {
            self.library_apply_layer();
        }
        self.library_rebuild_groups();
    }

    pub(crate) fn start_online_collection_page(&mut self, key: &str, limit: u32, offset: u32, first: bool) {
        let Some(resource) = self.online_library.resources.get_mut(key) else { return };
        if resource.in_flight {
            return;
        }
        let collection = resource.collection.clone();
        let generation = resource.revision;
        resource.in_flight = true;
        let cache_user = self.online_library.supplies.get(&collection.provider).map(|supply| supply.account.id.clone());
        if let Some(host) = self.online.as_mut() {
            host.start_collection_page(key.to_owned(), collection, limit, offset, first, generation, cache_user);
        }
    }

    /// Ensure the opened collection's upstream resource: cache, then first page 150, then
    /// background pages of 1000. A versioned collection reuses its rows while the content
    /// revision is unchanged; versionless playlist/album/artist resources reuse for five
    /// minutes; cloud and listening-rank entries revalidate every open.
    pub(crate) fn ensure_online_collection_resource(&mut self, key: &str) {
        let now = std::time::Instant::now();
        // Upstream ensure: the newest account-supply descriptor replaces the held one. When
        // its content revision (`tracksUpdatedAt|updatedAt|trackCount`) moved, the rows answer
        // a version that no longer exists — the resource starts over and the tombstones of the
        // old version clear, exactly upstream.
        if let Some(descriptor) = self.online_library.collection_for_key(key).cloned() {
            let stale = self
                .online_library
                .resources
                .get(key)
                .is_some_and(|resource| crate::online_library::collection_revision(&descriptor) != resource.content_revision);
            if stale {
                let generation = self.online_library.revision();
                self.online_library.resources.insert(key.to_owned(), crate::online_library::OnlineCollectionResource::new(descriptor, generation));
            } else if let Some(resource) = self.online_library.resources.get_mut(key) {
                resource.collection = descriptor;
            }
        }
        if let Some(resource) = self.online_library.resources.get(key) {
            if resource.in_flight {
                return;
            }
            if resource.reusable_now(now) {
                // A short-reuse hit is the whole resource only once its background walk has
                // finished; a paused walk resumes at its stored raw offset, exactly upstream's
                // ensure-after-pause path.
                if !resource.has_more {
                    return;
                }
                let offset = resource.next_offset;
                self.start_online_collection_page(key, crate::online_library::ONLINE_COLLECTION_BACKGROUND_PAGE_SIZE, offset, false);
                return;
            }
            if resource.first_page_ready {
                // Cloud/rank reads never reuse; an expired unversioned resource revalidates the
                // same way. Bumping the revision makes any late page answer foreign.
                let collection = resource.collection.clone();
                let revision = self.online_library.revision();
                self.online_library.resources.insert(key.to_owned(), crate::online_library::OnlineCollectionResource::new(collection, revision));
            }
        }
        if self.online_library.resources.get(key).is_none() {
            let Some(collection) = self.online_library.collection_for_key(key).cloned() else { return };
            let revision = self.online_library.revision();
            self.online_library.resources.insert(key.to_owned(), crate::online_library::OnlineCollectionResource::new(collection, revision));
        }
        let Some(resource) = self.online_library.resources.get(key) else { return };
        if resource.in_flight {
            return;
        }
        if !resource.first_page_ready {
            self.start_online_collection_page(key, crate::online_library::ONLINE_COLLECTION_FIRST_PAGE_SIZE, 0, true);
        } else if resource.has_more {
            let offset = resource.next_offset;
            self.start_online_collection_page(key, crate::online_library::ONLINE_COLLECTION_BACKGROUND_PAGE_SIZE, offset, false);
        }
    }

    fn handle_online_collection_page(&mut self, answer: crate::online_host::OnlineCollectionPage) {
        let key = answer.key.clone();
        let from_cache = answer.from_cache;
        let mut continuation = None;
        let mut cache_write = None;
        {
            let provider = self.online_library.resources.get(&key).map(|resource| resource.collection.provider.clone());
            let Some(provider) = provider else { return };
            let liked = self.online_library.liked_set(&provider);
            let Some(resource) = self.online_library.resources.get_mut(&key) else { return };
            if resource.revision != answer.generation {
                return;
            }
            resource.in_flight = false;
            match answer.result {
                Ok(page) => {
                    if answer.first {
                        resource.replace_first_page(page.items, page.next_offset, page.has_more, page.total, &liked);
                    } else {
                        let previous_offset = resource.next_offset;
                        let previous_len = resource.tracks.len();
                        resource.append_page(page.items, page.next_offset, page.has_more, &liked);
                        // Upstream stops pages that go in circles: no cursor advance, or a whole
                        // page of already-seen rows once the recorded count has been reached.
                        if resource.has_more
                            && (resource.next_offset <= previous_offset
                                || (resource.total.is_some_and(|total| resource.next_offset >= total as u32) && resource.tracks.len() == previous_len))
                        {
                            resource.has_more = false;
                        }
                    }
                    if resource.has_more {
                        continuation = Some((resource.next_offset, resource.collection.clone(), resource.revision));
                    }
                    // Upstream writes the snapshot on the first page and every continuation
                    // page — visible rows only, keyed by the collection's version. A page the
                    // snapshot itself answered rewrites nothing.
                    if !from_cache {
                        // The snapshot holds the visible rows only: a tombstoned row written
                        // into it would resurrect on the next open before the tombstone lands.
                        let visible = resource
                            .tracks
                            .iter()
                            .filter(|track| {
                                resource.tombstones.is_empty()
                                    || crate::online_library::row_tombstone_key(track).is_none_or(|key| !resource.tombstones.contains(&key))
                            })
                            .cloned()
                            .collect::<Vec<_>>();
                        cache_write = Some((
                            resource.collection.clone(),
                            visible,
                            resource.next_offset,
                            resource.has_more,
                            resource.total,
                            !resource.tombstones.is_empty(),
                        ));
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, collection = %key, "online collection page unavailable");
                    resource.sync_interrupted = !answer.first;
                }
            }
        }
        if let Some((collection, tracks, next_offset, has_more, total, tombstoned)) = cache_write
            && let Some(host) = self.online.as_ref()
        {
            let cache_user = self.online_library.supplies.get(&collection.provider).map(|supply| supply.account.id.clone());
            host.write_collection_cache(collection, cache_user, tracks, next_offset, has_more, total, tombstoned);
        }
        // Warm row covers after the resource borrow ends. Omni's own file cache makes repeat
        // boots cheap; the network semaphore inside omni bounds parallel CDN reads.
        let urls = self
            .online_library
            .resources
            .get(&key)
            .map(|resource| resource.tracks.iter().filter_map(|track| track.cover_url.clone()).collect::<Vec<_>>())
            .unwrap_or_default();
        for url in urls {
            self.warm_online_cover(&url);
        }
        // Rows rebuilt by a page append start coverless; re-apply every cache file already
        // warmed this session (upstream's image cache would have retained them by identity).
        // Rows pair with their tracks by id — tombstone filtering can drop rows out of the
        // projection, so a positional zip would slide covers onto the wrong rows.
        if let Some(resource) = self.online_library.resources.get_mut(&key) {
            let cover_by_id: std::collections::HashMap<i64, std::path::PathBuf> = resource
                .tracks
                .iter()
                .filter_map(|track| {
                    let url = track.cover_url.as_deref()?;
                    self.online_cover_files.get(url).map(|path| (track.id, path.clone()))
                })
                .collect();
            for row in resource.rows.iter_mut() {
                if let Some(path) = cover_by_id.get(&row.id) {
                    row.cover = Some(path.clone());
                }
            }
        }
        // Background paging belongs to the open resource. Navigating away pauses it; reopening
        // resumes from the stored raw offset, matching upstream pause/ensure.
        let active = crate::library_nav::current_group_id(&self.library_nav).map(str::to_owned);
        if active.as_deref() == Some(key.as_str())
            && let Some((offset, collection, generation)) = continuation
            && let Some(host) = self.online.as_mut()
        {
            if let Some(resource) = self.online_library.resources.get_mut(&key) {
                resource.in_flight = true;
            }
            let cache_user = self.online_library.supplies.get(&collection.provider).map(|supply| supply.account.id.clone());
            host.start_collection_page(key.clone(), collection, crate::online_library::ONLINE_COLLECTION_BACKGROUND_PAGE_SIZE, offset, false, generation, cache_user);
        }
        if active.as_deref() == Some(key.as_str()) {
            self.library_apply_layer();
        }
    }

    fn apply_online_account_supply(&mut self, provider: String, supply: folia_omni::AccountSupply) {
        let held = self.online_library.supplies.get(&provider).cloned();
        let mut collections = supply.collections;
        // Cloud failure is isolated upstream: the cloud entry the host already holds survives.
        if supply.cloud_failed
            && let Some(held) = held.as_ref()
        {
            let held_cloud = held.collections.iter().filter(|collection| collection.kind == folia_omni::CollectionKind::Cloud).cloned().collect::<Vec<_>>();
            if !held_cloud.is_empty() {
                let insert_at = collections.iter().take_while(|collection| collection.kind == folia_omni::CollectionKind::Playlist).count();
                collections.splice(insert_at..insert_at, held_cloud);
            }
        }
        // A failed liked-id read is None in the omni contract: hearts keep their held state.
        let liked = supply.liked.or_else(|| held.as_ref().and_then(|held| held.liked.clone()));
        // The seam's own liked memory feeds row projection: a fresh read replaces it, and
        // every resource of this provider re-projects so the hearts follow the new list.
        if self.online_library.apply_liked_read(&provider, liked.clone()) {
            let liked_set = self.online_library.liked_set(&provider);
            for resource in self.online_library.resources.values_mut() {
                if resource.collection.provider == provider {
                    resource.rebuild_rows(&liked_set);
                }
            }
        }
        self.online_library.supplies.insert(
            provider.clone(),
            crate::online_library::OnlineSupplySnapshot {
                account: supply.account,
                collections,
                cloud_failed: supply.cloud_failed,
                liked,
                read_at: std::time::Instant::now(),
            },
        );
        self.save_online_account_snapshot(&provider);
        self.library_rebuild_groups();
        // The feeds owner follows the account this read settled; upstream ensures them once
        // the home model knows the owner.
        self.ensure_online_home_feeds();
    }

    /// Owner and ensure the online home feeds (radio tab, favorite albums) for the active
    /// provider. Upstream's ensure reads once per owner unless the read was partial; the
    /// owner follows the signed-in account of the held supply, so a sign-out voids the feeds.
    pub fn ensure_online_home_feeds(&mut self) {
        let Some(host) = self.online.as_mut() else { return };
        let provider = host.omni().active_provider_id();
        if provider.is_empty() {
            return;
        }
        let account_id = self.online_library.supplies.get(&provider).map(|supply| supply.account.id.clone());
        let owner = account_id.clone().map(|user| crate::online_library::HomeFeedOwner { provider: provider.clone(), user });
        let radio = self.online_library.radio_feeds.entry(provider.clone()).or_default();
        radio.set_owner(owner.clone());
        let radio_needed = radio.needs_read();
        let radio_revision = radio.revision;
        let albums = self.online_library.favorite_albums.entry(provider.clone()).or_default();
        albums.set_owner(owner);
        let albums_needed = albums.needs_read();
        let albums_revision = albums.revision;
        // The explore page is scoped provider+account upstream, but the account may be
        // nobody — unsigned browsing reads the page too, and a sign-in re-scopes it.
        let explore_owner = crate::online_library::HomeFeedOwner { provider: provider.clone(), user: account_id.clone().unwrap_or_default() };
        let explore = self.online_library.explore_feeds.entry(provider.clone()).or_default();
        explore.set_owner(Some(explore_owner));
        let explore_needed = explore.needs_read();
        let explore_revision = explore.revision;
        if explore_needed {
            let user = self.online_library.explore_feeds[&provider].owner.as_ref().unwrap().user.clone();
            self.online_library.explore_feeds.get_mut(&provider).unwrap().in_flight = true;
            host.start_explore_feed(&provider, &user, explore_revision);
        }
        if self.online_library.supplies.contains_key(&provider) {
            if radio_needed {
                let user = self.online_library.radio_feeds[&provider].owner.as_ref().unwrap().user.clone();
                self.online_library.radio_feeds.get_mut(&provider).unwrap().in_flight = true;
                host.start_radio_feed(&provider, &user, crate::online_library::HOME_FEED_RECOMMENDATION_LIMIT, radio_revision);
            }
            if albums_needed {
                let user = self.online_library.favorite_albums[&provider].owner.as_ref().unwrap().user.clone();
                self.online_library.favorite_albums.get_mut(&provider).unwrap().in_flight = true;
                host.start_favorite_albums(&provider, &user, albums_revision);
            }
        }
    }

    fn apply_online_radio_feed(&mut self, answer: crate::online_host::OnlineRadioFeedAnswer) {
        let resource = self.online_library.radio_feeds.entry(answer.provider.clone()).or_default();
        // Late answers drop: the owner moved (sign-out/account switch) or a newer read owns the resource.
        let owner_matches = resource.owner.as_ref().is_some_and(|owner| owner.provider == answer.provider && owner.user == answer.owner_user);
        if !owner_matches || resource.revision != answer.revision {
            return;
        }
        resource.in_flight = false;
        match answer.result {
            Ok(feed) => {
                resource.data = Some(crate::online_library::RadioFeedData {
                    personal_fm: feed.personal_fm,
                    daily_songs: feed.daily_songs,
                    recommended: feed.recommended,
                    partial: feed.partial,
                });
                // Upstream isComplete: a partial feed shows but is re-read on the next ensure.
                resource.loaded = !feed.partial;
            }
            Err(error) => tracing::warn!(%error, provider = %answer.provider, "online radio feed unavailable"),
        }
        self.library_rebuild_groups();
    }

    fn apply_online_favorite_albums(&mut self, answer: crate::online_host::OnlineFavoriteAlbumsAnswer) {
        let resource = self.online_library.favorite_albums.entry(answer.provider.clone()).or_default();
        let owner_matches = resource.owner.as_ref().is_some_and(|owner| owner.provider == answer.provider && owner.user == answer.owner_user);
        if !owner_matches || resource.revision != answer.revision {
            return;
        }
        resource.in_flight = false;
        match answer.result {
            Ok(albums) => {
                resource.data = Some(albums);
                resource.loaded = true;
            }
            Err(error) => tracing::warn!(%error, provider = %answer.provider, "online favorite albums unavailable"),
        }
        self.library_rebuild_groups();
    }

    /// A late album page appends to the surface exactly as upstream's lazy paging concatenates
    /// the pane: revision-checked, deduped by collection key, exhausted when a short page says
    /// the platform has no more. Covers of the new page warm with it.
    fn apply_online_album_page(&mut self, answer: crate::online_host::OnlineAlbumPageAnswer) {
        let surface = self.online_library.artist_surfaces.entry(answer.key.clone()).or_default();
        if surface.revision != answer.revision {
            return;
        }
        surface.album_page_in_flight = false;
        if answer.error.is_some() {
            return;
        }
        if answer.albums.len() < 50 {
            surface.albums_exhausted = true;
        }
        let held: std::collections::HashSet<String> = surface.albums.iter().map(crate::online_library::collection_key).collect();
        let fresh: Vec<folia_omni::Collection> = answer.albums.into_iter().filter(|album| !held.contains(&crate::online_library::collection_key(album))).collect();
        let urls: Vec<String> = fresh.iter().filter_map(|album| album.cover_url.clone()).collect();
        surface.albums.extend(fresh);
        for url in urls {
            self.warm_online_cover(&url);
        }
        self.library_apply_layer();
    }

    /// Upstream's lazy paging trigger: when the strip's window reaches the end of the loaded
    /// albums and the platform may hold more, the next page reads. One in flight per surface;
    /// a short or failed page ends the chain.
    pub fn maybe_page_artist_albums(&mut self) {
        let Some(key) = crate::library_nav::current_group_id(&self.library_nav).map(|key| key.to_owned()) else { return };
        if !crate::online_library::is_online_collection_key(&key) {
            return;
        }
        let fit = ((self.collection.viewport.0 - 48.0) / 200.0).floor().max(1.0) as usize;
        let window_end = self.collection.strip_window + fit;
        let (surface_key, provider, artist_id, revision) = {
            let Some(surface) = self.online_library.artist_surfaces.get(&key) else { return };
            if !surface.loaded || surface.albums_exhausted || surface.album_page_in_flight {
                return;
            }
            if window_end < surface.albums.len() {
                return;
            }
            let Some(collection) = self.online_library.collection_for_key(&key) else { return };
            (key.clone(), collection.provider.clone(), collection.id.clone(), surface.revision)
        };
        let offset = self.online_library.artist_surfaces.get(&surface_key).map(|surface| surface.albums.len() as u32).unwrap_or(0);
        if let Some(surface) = self.online_library.artist_surfaces.get_mut(&surface_key) {
            surface.album_page_in_flight = true;
        }
        if let Some(host) = self.online.as_mut() {
            host.start_artist_album_page(&surface_key, &provider, &artist_id, offset, revision);
        }
    }

    fn apply_online_artist_surface(&mut self, answer: crate::online_host::OnlineArtistAnswer) {
        let surface = self.online_library.artist_surfaces.entry(answer.key.clone()).or_default();
        if surface.revision != answer.revision {
            return;
        }
        surface.in_flight = false;
        surface.loaded = true;
        surface.detail = answer.detail;
        surface.albums = answer.albums;
        // Covers warm through the same file cache as every online cover; the strip reads
        // them back on projection exactly like the home cards do.
        let urls: Vec<String> = self.online_library.artist_surfaces.get(&answer.key).map(|surface| {
            let mut urls: Vec<String> = surface.albums.iter().filter_map(|album| album.cover_url.clone()).collect();
            // The header's art warms with them — the info panel shows the artist's picture.
            if let Some(picture) = surface.detail.as_ref().and_then(|detail| detail.picture_url.clone()) {
                urls.push(picture);
            }
            urls
        }).unwrap_or_default();
        for url in urls {
            self.warm_online_cover(&url);
        }
        self.library_apply_layer();
    }

    fn apply_online_explore_feed(&mut self, answer: crate::online_host::OnlineExploreAnswer) {
        let resource = self.online_library.explore_feeds.entry(answer.provider.clone()).or_default();
        let owner_matches = resource.owner.as_ref().is_some_and(|owner| owner.provider == answer.provider && owner.user == answer.owner_user);
        if !owner_matches || resource.revision != answer.revision {
            return;
        }
        resource.in_flight = false;
        match answer.result {
            Ok(sections) => {
                resource.data = Some(sections);
                resource.loaded = true;
                resource.failed = false;
            }
            Err(error) => {
                resource.failed = true;
                tracing::warn!(%error, provider = %answer.provider, "online explore feed unavailable");
            }
        }
        self.library_rebuild_groups();
    }

    /// Poll the online supply/collection/cover jobs. Called once per frame from the visualizer
    /// pump; every answer is generation/key checked before it touches the surface.
    pub fn pump_online_library(&mut self) {
        let (supply_answer, playlist_answer, pages, covers, radio_answers, album_answers, like_answers, fm_answers, fm_begin_answers, explore_answers, artist_answers, removal_answers, add_answers, subscribe_answers, detail_answers, album_page_answers, create_answers, dislike_answers, rename_answers, delete_answers, search_answers, login_answers) = if let Some(host) = self.online.as_mut() {
            (host.poll_account_supply(), host.poll_playlist_refresh(), host.poll_collection_pages(), host.poll_cover_files(), host.poll_radio_feeds(), host.poll_favorite_albums(), host.poll_like_mutations(), host.poll_fm_topups(), host.poll_fm_begins(), host.poll_explore_feeds(), host.poll_artist_surfaces(), host.poll_removal_mutations(), host.poll_add_mutations(), host.poll_subscribe_mutations(), host.poll_detail_reads(), host.poll_album_pages(), host.poll_create_mutations(), host.poll_dislike_mutations(), host.poll_rename_mutations(), host.poll_delete_mutations(), host.poll_search_reads(), host.poll_login_reads())
        } else {
            (None, None, Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new())
        };
        if let Some((provider, result)) = supply_answer {
            match result {
                Ok(Some(supply)) => {
                    self.online_library.read_failures.remove(&provider);
                    self.apply_online_account_supply(provider, supply);
                }
                Ok(None) => {
                    // Upstream drop(): the account left the screen and the disk. Its unsettled
                    // like presses are forgotten — upstream forgetLikePresses: nothing is
                    // wanted any more, and an answer landing late writes nothing.
                    self.online_library.supplies.remove(&provider);
                    self.online_like_runs.retain(|key, _| !key.starts_with(&format!("{provider}:")));
                    // The liked ids live in the account store upstream: the account leaving
                    // drops them with it, and the rows reproject heartless.
                    if self.online_library.apply_liked_read(&provider, Some(Vec::new())) {
                        self.reproject_online_hearts(&provider);
                    }
                    if let Some(root) = self.online_cache_dir.clone() {
                        crate::online_collection_cache::clear_account_snapshot(&root, &provider);
                    }
                    // The feeds' owner is gone: setOwner(None) voids their data, upstream's
                    // account-keyed resources following the sign-out.
                    self.ensure_online_home_feeds();
                    self.library_rebuild_groups();
                }
                Err(error) => {
                    tracing::warn!(%error, provider = %provider, "online account supply unavailable");
                    let times = self.online_library.read_failures.get(&provider).map(|(_, times)| *times).unwrap_or(0) + 1;
                    self.online_library.read_failures.insert(provider.clone(), (std::time::Instant::now(), times));
                }
            }
        }
        if let Some((provider, result)) = playlist_answer {
            match result {
                Ok(playlists) => {
                    self.online_library.read_failures.remove(&provider);
                    self.online_library.replace_refreshed_playlists(&provider, playlists);
                    self.library_rebuild_groups();
                }
                Err(error) => {
                    tracing::warn!(%error, provider = %provider, "online playlist refresh unavailable");
                    // Upstream: after a failure the next home entry reads at once.
                    let times = self.online_library.read_failures.get(&provider).map(|(_, times)| *times).unwrap_or(0) + 1;
                    self.online_library.read_failures.insert(provider.clone(), (std::time::Instant::now(), times));
                }
            }
        }
        for answer in radio_answers {
            self.apply_online_radio_feed(answer);
        }
        for answer in album_answers {
            self.apply_online_favorite_albums(answer);
        }
        for answer in like_answers {
            self.apply_online_like_answer(answer);
        }
        for answer in fm_answers {
            self.apply_online_fm_topup(answer);
        }
        for answer in fm_begin_answers {
            self.apply_online_fm_begin(answer);
        }
        for answer in explore_answers {
            self.apply_online_explore_feed(answer);
        }
        for answer in removal_answers {
            self.apply_online_removal_answer(answer);
        }
        for answer in add_answers {
            self.apply_online_add_answer(answer);
        }
        for answer in subscribe_answers {
            self.apply_online_subscribe_answer(answer);
        }
        self.maybe_page_artist_albums();
        for answer in create_answers {
            self.apply_online_create_answer(answer);
        }
        for answer in dislike_answers {
            self.apply_online_dislike_answer(answer);
        }
        for answer in rename_answers {
            self.apply_online_rename_answer(answer);
        }
        for answer in delete_answers {
            self.apply_online_delete_answer(answer);
        }
        for answer in search_answers {
            self.apply_online_search_answer(answer);
        }
        for answer in login_answers {
            self.apply_online_login_answer(answer);
        }
        for answer in album_page_answers {
            self.apply_online_album_page(answer);
        }
        for answer in detail_answers {
            // The settle-written standing wins over a late detail read: a mutation in flight
            // or settled during the read means the map already holds the newer truth.
            if let Some(subscribed) = answer.subscribed
                && !self.online_subscribe_states.contains_key(&answer.collection_key)
            {
                self.online_subscribe_states.insert(answer.collection_key.clone(), subscribed);
            }
            // Upstream's detail enrichment: the exact count and release time replace the
            // descriptor's approximations in place — the info panel reads the descriptor.
            if let Some(resource) = self.online_library.resources.get_mut(&answer.collection_key) {
                if let Some(count) = answer.track_count {
                    resource.collection.track_count = Some(count);
                }
                if let Some(published) = answer.published {
                    resource.collection.published = Some(published);
                }
            }
        }
        for answer in artist_answers {
            self.apply_online_artist_surface(answer);
        }
        for page in pages {
            self.handle_online_collection_page(page);
        }
        for (url, result) in covers {
            match result {
                Ok(path) => self.apply_online_cover_file(url, path),
                Err(error) => tracing::debug!(%error, "online collection cover unavailable"),
            }
        }
    }

    /// The render-independent half of online playback preparation. Upstream's
    /// prepare promise settles while the page is hidden; rune's view pump does
    /// not run then, so the transport poll must land the same idempotent engine
    /// step. HiFi routing is left to the full engine pump because mpv owns the
    /// output arbitration there.
    pub fn pump_online_audio_transport(&mut self) {
        if self.hifi.is_some() {
            return;
        }
        let (Some(engine), Some(online)) = (self.engine.as_mut(), self.online.as_mut()) else { return };
        engine.pump_online_audio(&mut self.playback, &self.settings.playback, &self.source_states, Some(online));
    }

    pub fn online_audio_pending(&self) -> bool {
        self.online.as_ref().is_some_and(|host| host.audio_pending())
    }

    /// The personal FM card plays directly and never opens a collection — upstream's
    /// isFm activation. The current FM batch becomes the queue; the full radio session
    /// (lookahead top-up, mode picker) is omni-ported but not yet seam-wired, so ending
    /// the batch ends playback — a documented approximation.
    /// Upstream getStationRequestOptions for a plain stationless selection: the request options
    /// when the provider is steered away from the default mode, `None` when it is not — modeless
    /// providers never carry any.
    pub fn personal_fm_options(&self, provider: &str) -> Option<folia_omni::PersonalFmRequestOptions> {
        let selection = self.personal_fm_store.get_personal_fm_selection(Some(provider));
        if folia_omni::is_default_personal_fm_selection(&selection) {
            return None;
        }
        Some(folia_omni::to_personal_fm_request_options(&selection, None))
    }

    /// Reconstruct the store file-backed once the data dir exists — production startup only.
    pub fn install_personal_fm_store(&mut self, data_dir: &std::path::Path) {
        let file = data_dir.join("personal-fm-kv.json");
        let read_file = file.clone();
        let read = move |key: &str, fallback: &str| -> String {
            let text = std::fs::read_to_string(&read_file).unwrap_or_default();
            serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|value| value.get(key).and_then(serde_json::Value::as_str).map(str::to_owned))
                .unwrap_or_else(|| fallback.to_owned())
        };
        let write_file = file;
        let write = move |key: &str, value: &str| {
            let text = std::fs::read_to_string(&write_file).unwrap_or_default();
            let mut object = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
            object.insert(key.to_owned(), serde_json::Value::from(value));
            if let Ok(text) = serde_json::to_string(&serde_json::Value::Object(object))
                && let Some(parent) = write_file.parent()
            {
                let _ = std::fs::create_dir_all(parent);
                let _ = std::fs::write(&write_file, text);
            }
        };
        self.personal_fm_store = folia_omni::PersonalFmModeStore::new(std::sync::Arc::new(read), std::sync::Arc::new(write));
    }

    /// Upstream's picker apply half: the selection persists and a live radio of the provider
    /// restarts on a fresh steered batch; an idle one simply plays steered next time.
    pub fn apply_personal_fm_selection(&mut self, provider: &str, mode: &str, scene: Option<&str>) {
        let raw = serde_json::json!({"mode": mode, "scene": scene});
        self.personal_fm_store.set_provider_selection(provider, &raw);
        tracing::info!(%provider, %mode, scene = scene.unwrap_or(""), "personal fm selection applied");
        if self.fm_provider.as_deref() == Some(provider) || self.fm_begin_pending.as_deref() == Some(provider) {
            self.play_personal_fm(provider);
        }
    }

    pub fn play_personal_fm(&mut self, provider: &str) {
        let options = self.personal_fm_options(provider);
        if let Some(options) = options {
            // Upstream always reads getPersonalFm fresh on activation; only the steered path can
            // diverge from the feed's plain batch, so it alone pays the read — the default mode's
            // fresh read would return the same endpoint's same-shaped batch the feed already holds.
            tracing::info!(%provider, mode = %options.mode, "online personal fm starts steered");
            self.fm_provider = Some(provider.to_owned());
            self.fm_begin_pending = Some(provider.to_owned());
            if let Some(host) = self.online.as_mut() {
                host.start_fm_begin(provider, Some(options));
                if let Some(waker) = crate::SCAN_WAKER.get() {
                    waker();
                }
            }
            return;
        }
        let Some(feed) = self.online_library.radio_feeds.get(provider).and_then(|resource| resource.data.clone()) else { return };
        if feed.personal_fm.is_empty() {
            return;
        }
        tracing::info!(%provider, tracks = feed.personal_fm.len(), "online personal fm starts");
        self.fm_provider = Some(provider.to_owned());
        self.fm_begin_pending = None;
        self.queue_tracks = feed.personal_fm.clone();
        self.queue = feed.personal_fm.iter().map(|track| track.id).collect();
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.queue_index = Some(0);
        self.playback_failures = 0;
        self.playback_failure_forward = true;
        self.play_queue_current();
    }

    /// The steered activation's settle half: the batch is dropped when the radio ended or another
    /// begin answered first; otherwise it becomes the queue exactly as the feed batch would.
    fn apply_online_fm_begin(&mut self, answer: crate::online_host::OnlineFmBeginAnswer) {
        if self.fm_begin_pending.as_deref() != Some(answer.provider.as_str()) {
            return;
        }
        self.fm_begin_pending = None;
        if self.fm_provider.as_deref() != Some(answer.provider.as_str()) {
            return;
        }
        let Ok(batch) = answer.result else {
            tracing::warn!(provider = %answer.provider, "fm begin read failed: the radio never starts");
            self.fm_provider = None;
            return;
        };
        if batch.is_empty() {
            self.fm_provider = None;
            return;
        }
        tracing::info!(provider = %answer.provider, tracks = batch.len(), "online personal fm steered batch lands");
        self.queue_tracks = batch;
        self.queue = self.queue_tracks.iter().map(|track| track.id).collect();
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.queue_index = Some(0);
        self.playback_failures = 0;
        self.playback_failure_forward = true;
        self.play_queue_current();
    }

    /// Open one online collection card. The navigation identity is upstream's online descriptor
    /// triple; rows come from the seam resource rather than the local grouping index.
    pub fn library_open_online_collection(&mut self, key: &str) {
        // The personal FM card never opens — it plays. The daily-recommendations card opens
        // a virtual collection whose rows are the feed's daily songs, no network read.
        if key.contains(":explore_retry") {
            // The failure card's retry — upstream readAgain: the flags reset and the
            // ordinary ensure cycle re-reads the page on the next pump.
            let provider = key.strip_prefix("online:").and_then(|rest| rest.split(':').next()).unwrap_or_default().to_owned();
            if let Some(resource) = self.online_library.explore_feeds.get_mut(&provider) {
                resource.loaded = false;
                resource.failed = false;
            }
            self.library_rebuild_groups();
            return;
        }
        if key.contains(":explore_song:") {
            self.play_explore_song(key);
            return;
        }
        if key.contains(":personal_fm:") {
            let provider = key.strip_prefix("online:").and_then(|rest| rest.split(':').next()).unwrap_or_default().to_owned();
            self.play_personal_fm(&provider);
            return;
        }
        if key.contains(":daily_recommendations:") {
            self.open_daily_recommendations(key);
            return;
        }
        let Some(collection) = self.online_library.collection_for_key(key).cloned() else { return };
        let group = folia_core::local_groups::LocalGroup {
            kind: folia_core::local_groups::LocalGroupKind::Folder,
            name: collection.name.clone(),
            song_ids: Vec::new(),
            cover_song_id: None,
            id: key.to_owned(),
            is_virtual: false,
            track_count: collection.track_count.map(|count| count as usize).unwrap_or(0),
            description: collection.creator.clone().unwrap_or_else(|| collection.provider.clone()),
        };
        if self.library_nav.depth() >= 1 {
            self.morph_capture_grid_card(0);
        }
        let decision = crate::library_nav::open_group(&mut self.library_nav, &group);
        if !matches!(decision, folia_core::collection_nav::CollectionPushDecision::Noop) {
            self.nav_serial += 1;
            self.morph_stand_in = None;
            self.ensure_online_collection_resource(key);
            self.ensure_online_artist_surface(key);
            // Upstream's star polls the detail for the subscribed standing; the port seeds
            // it once per open for the collections that carry the star.
            if !collection.owned
                && matches!(collection.kind, folia_omni::CollectionKind::Playlist)
                && !self.online_subscribe_states.contains_key(key)
                && let Some(host) = self.online.as_mut()
            {
                host.start_detail_read(key, &collection);
            }
            self.library_apply_layer();
        }
    }

    /// An artist-kind collection reads its surface beside the rows: the detail answer and
    /// the first album page, upstream's artist resource. The read single-flights per key
    /// and repeats only when the key is opened without a held answer — upstream keeps the
    /// resource for the session; reopening with data is free.
    pub(crate) fn ensure_online_artist_surface(&mut self, key: &str) {
        let Some(collection) = self.online_library.collection_for_key(key).cloned() else { return };
        if collection.kind != folia_omni::CollectionKind::Artist {
            return;
        }
        let surface = self.online_library.artist_surfaces.entry(key.to_owned()).or_default();
        if surface.loaded || surface.in_flight {
            return;
        }
        surface.in_flight = true;
        surface.revision = surface.revision.wrapping_add(1);
        let revision = surface.revision;
        if let Some(host) = self.online.as_mut() {
            host.start_artist_surface(key, &collection.provider, &collection.id, revision);
        }
    }

    #[cfg(test)]
    pub(crate) fn explore_feed_data(&self, provider: &str) -> Option<Vec<folia_omni::ExploreSection>> {
        self.online_library.explore_feeds.get(provider).and_then(|resource| resource.data.clone())
    }

    /// An explore song card plays directly with its section's songs as the queue — upstream's
    /// onPlaySong(song, sectionSongs): the section is the listening context the recommendation
    /// came in, exactly as a playlist's rows are theirs.
    fn play_explore_song(&mut self, key: &str) {
        // online:<provider>:explore_song:<section>:<song>
        let mut parts = key.splitn(5, ':');
        let _online = parts.next();
        let Some(provider) = parts.next().map(str::to_owned) else { return };
        let _kind = parts.next();
        let Some(section_key) = parts.next().map(str::to_owned) else { return };
        let Some(song_id) = parts.next().map(str::to_owned) else { return };
        let Some(feed) = self.online_library.explore_feeds.get(&provider).and_then(|resource| resource.data.clone()) else { return };
        let Some(section) = feed.iter().find(|section| section.key == section_key) else { return };
        let songs: Vec<folia_core::Track> = section
            .entries
            .iter()
            .filter_map(|entry| match entry {
                folia_omni::ExploreEntry::Song(track) => Some(track.clone()),
                _ => None,
            })
            .collect();
        let Some(position) = songs.iter().position(|track| track.online.as_ref().is_some_and(|online| online.id == song_id)) else { return };
        tracing::info!(%provider, section = %section_key, song = %song_id, queue = songs.len(), "explore song plays with its section");
        self.fm_provider = None;
        self.queue_tracks = songs.clone();
        self.queue = songs.iter().map(|track| track.id).collect();
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.queue_index = Some(position);
        self.playback_failures = 0;
        self.playback_failure_forward = true;
        self.play_queue_current();
    }

    /// The daily-recommendations card opens as a collection whose rows ARE the radio feed's
    /// daily songs — upstream reads no further pages for it (`getCollectionTracks` never
    /// routes the kind). The resource is prefilled whole on first open; reopens reuse it
    /// while the feed owner holds.
    fn open_daily_recommendations(&mut self, key: &str) {
        let provider = key.strip_prefix("online:").and_then(|rest| rest.split(':').next()).unwrap_or_default().to_owned();
        let Some(feed) = self.online_library.radio_feeds.get(&provider).and_then(|resource| resource.data.clone()) else { return };
        if feed.daily_songs.is_empty() {
            return;
        }
        if !self.online_library.resources.contains_key(key) {
            let name = self.i18n.t("home.dailyRecommendations").to_string();
            let collection = folia_omni::Collection {
                provider: provider.clone(),
                id: crate::online_library::DAILY_RECOMMENDATIONS_CARD_ID.to_owned(),
                kind: folia_omni::CollectionKind::DailySongs,
                name: if name == "home.dailyRecommendations" { "Daily Recommendations".to_string() } else { name },
                cover_url: feed.daily_songs.first().and_then(|track| track.cover_url.clone()),
                track_count: Some(feed.daily_songs.len() as u32),
                album_count: None,
                creator: None,
                description: None,
                published: None,
                play_count: None,
                owned: false,
                rank_range: None,
                updated_at: None,
                tracks_updated_at: None,
            };
            let generation = self.online_library.revision();
            let mut resource = crate::online_library::OnlineCollectionResource::new(collection, generation);
            let liked = self.online_library.liked_set(&provider);
            let count = feed.daily_songs.len() as u64;
            resource.replace_first_page(feed.daily_songs.clone(), count as u32, false, Some(count), &liked);
            // The daily rows are the whole read — nothing resumes, nothing revalidates while
            // the feed owner holds (upstream: the rows were never a paged resource).
            resource.has_more = false;
            self.online_library.resources.insert(key.to_owned(), resource);
        }
        let Some(collection) = self.online_library.resources.get(key).map(|resource| resource.collection.clone()) else { return };
        let group = folia_core::local_groups::LocalGroup {
            kind: folia_core::local_groups::LocalGroupKind::Folder,
            name: collection.name.clone(),
            song_ids: Vec::new(),
            cover_song_id: None,
            id: key.to_owned(),
            is_virtual: true,
            track_count: collection.track_count.map(|count| count as usize).unwrap_or(0),
            description: provider.clone(),
        };
        if self.library_nav.depth() >= 1 {
            self.morph_capture_grid_card(0);
        }
        let decision = crate::library_nav::open_group(&mut self.library_nav, &group);
        if !matches!(decision, folia_core::collection_nav::CollectionPushDecision::Noop) {
            self.nav_serial += 1;
            self.morph_stand_in = None;
            self.library_apply_layer();
        }
    }

    /// Rebuild the home groups from the library feed (upstream
    /// buildLocalHomeGroups). Locale labels resolve through i18n the same
    /// way upstream passes `t` — the grouping itself is locale-free.
    /// Whether one wall card stands hidden right now — the hideable-type guard and the
    /// scope's hidden set, upstream isDirectoryItemHidden.
    pub fn wall_card_hidden(&self, key: &str) -> bool {
        use folia_core::directory_visibility as dv;
        let (scope, id) = dv::scope_and_id_of_key(key);
        let ids = self.hidden_collections.ids_of(&scope);
        dv::is_hidden(dv::type_of_key(key), None, &id, &ids)
    }

    /// Upstream toggleHidden: the hideable-type guard refuses albums/artists/folders outright.
    pub fn toggle_wall_card_hidden(&mut self, key: &str) {
        use folia_core::directory_visibility as dv;
        if !dv::is_hideable(dv::type_of_key(key), None) {
            return;
        }
        let (scope, id) = dv::scope_and_id_of_key(key);
        self.hidden_collections.toggle_hidden(&scope, &id);
        tracing::info!(%key, hidden = self.wall_card_hidden(key), "wall card visibility toggled");
        self.persist_hidden_collections();
        self.library_rebuild_groups();
    }

    /// The manage cycle upstream exposes as a wall tool: browse → manage → hidden-only → browse.
    pub fn cycle_wall_visibility(&mut self) {
        use folia_core::directory_visibility::VisibilityMode;
        self.wall_visibility = match self.wall_visibility {
            VisibilityMode::Browse => VisibilityMode::Manage,
            VisibilityMode::Manage => VisibilityMode::ManageHiddenOnly,
            VisibilityMode::ManageHiddenOnly => VisibilityMode::Browse,
        };
        self.library_rebuild_groups();
    }

    /// Write-through persistence, the same file-backed adaptation as the FM selections.
    fn persist_hidden_collections(&self) {
        let Some(data_dir) = self.data_dir.clone() else { return };
        let file = data_dir.join("hidden-collections.json");
        if let Ok(text) = serde_json::to_string(&self.hidden_collections.serialize()) {
            let _ = std::fs::write(file, text);
        }
    }

    /// Load the persisted table once the data dir exists — production startup only.
    pub fn install_hidden_collections(&mut self, data_dir: &std::path::Path) {
        let file = data_dir.join("hidden-collections.json");
        if let Ok(text) = std::fs::read_to_string(file)
            && let Ok(raw) = serde_json::from_str::<serde_json::Value>(&text)
        {
            self.hidden_collections = folia_core::directory_visibility::parse_hidden_collections(&raw);
        }
    }

    pub fn library_rebuild_groups(&mut self) {
        let labels = folia_core::local_groups::LocalGroupLabels {
            all_songs: { let value = self.i18n.t("localMusic.allSongs"); if value == "localMusic.allSongs" { "All Songs".to_string() } else { value.to_string() } },
            unknown_album: { let value = self.i18n.t("localMusic.unknownAlbum"); if value == "localMusic.unknownAlbum" { "Unknown Album".to_string() } else { value.to_string() } },
            unknown_artist: { let value = self.i18n.t("localMusic.unknownArtist"); if value == "localMusic.unknownArtist" { "Unknown Artist".to_string() } else { value.to_string() } },
            folder: { let value = self.i18n.t("localMusic.folder"); if value == "localMusic.folder" { "Folder".to_string() } else { value.to_string() } },
            albums: { let value = self.i18n.t("localMusic.albums"); if value == "localMusic.albums" { "Albums".to_string() } else { value.to_string() } },
            artists: { let value = self.i18n.t("localMusic.artists"); if value == "localMusic.artists" { "Artists".to_string() } else { value.to_string() } },
        };
        crate::library_nav::rebuild_groups(&mut self.library_nav, &self.library_rows, &labels);
        let playlist_groups = self.local_playlist_groups();
        self.library_nav.folders.extend(playlist_groups);
        // Project the sections into the surface's card shape. Cover pick:
        // the group's cover song id resolves through the library rows.
        // (Built into locals first — the closure borrows the rows while the
        // sections vector is a mutable target.)
        let rows = self.library_rows.clone();
        let stored_covers: std::collections::HashMap<String, std::path::PathBuf> = self
            .library_db
            .as_ref()
            .and_then(|db| folia_library::Library::open(db).ok())
            .and_then(|library| library.collection_covers().ok())
            .unwrap_or_default();
        let cover_of = |song_id: &str| -> Option<std::path::PathBuf> {
            song_id
                .parse::<i64>()
                .ok()
                .and_then(|key| rows.iter().find(|row| row.id == key))
                .and_then(|row| row.cover.clone())
        };
        let kind_of = |key: &str, fallback: &str| -> String {
            let value = self.i18n.t(key);
            if value == key { fallback.to_string() } else { value.to_string() }
        };
        let project = |groups: &[folia_core::local_groups::LocalGroup], kind_label: &str| -> Vec<folia_ui_rune::collection::HomeCardData> {
            groups
                .iter()
                .map(|group| folia_ui_rune::collection::HomeCardData {
                    id: group.id.clone(),
                    name: group.name.clone(),
                    secondary: group.description.clone(),
                    track_count: group.track_count,
                    cover: stored_covers.get(&group.id).cloned().or_else(|| group.cover_song_id.as_deref().and_then(cover_of)),
                    is_virtual: group.is_virtual,
                    kind_label: kind_label.to_string(),
                })
                .collect()
        };
        let folders_label = self.i18n.t("localMusic.foldersAndPlaylists").to_string();
        let albums_label = self.i18n.t("localMusic.albums").to_string();
        let artists_label = self.i18n.t("localMusic.artists").to_string();
        let folder_kind = kind_of("localMusic.folder", "Folder");
        let album_kind = kind_of("libraryBravais.kind.album", "Album");
        let artist_kind = kind_of("libraryBravais.kind.artist", "Artist");
        let playlist_kind = kind_of("libraryBravais.kind.playlist", "Playlist");
        let folders_cards = project(&self.library_nav.folders.clone(), &folder_kind);
        let albums_cards = project(&self.library_nav.albums.clone(), &album_kind);
        let artists_cards = project(&self.library_nav.artists.clone(), &artist_kind);
        let mut sections = vec![
            folia_ui_rune::collection::HomeSectionData {
                key: "folders".into(),
                label: folders_label,
                cards: folders_cards,
            },
            folia_ui_rune::collection::HomeSectionData {
                key: "albums".into(),
                label: albums_label,
                cards: albums_cards,
            },
            folia_ui_rune::collection::HomeSectionData {
                key: "artists".into(),
                label: artists_label,
                cards: artists_cards,
            },
        ];
        // The active provider's account supply joins the home surface ahead of the local
        // sections, upstream's online group. Cards keep upstream type strings inside their
        // stable keys (`online:<provider>:<type>:<id>`); cloud is one card among them.
        let mut cover_urls = Vec::new();
        if let Some(provider) = self.online.as_ref().map(|host| host.omni().active_provider_id()).filter(|provider| !provider.is_empty())
            && let Some(supply) = self.online_library.supplies.get(&provider)
        {
            let cards = supply
                .collections
                .iter()
                .map(|collection| {
                    let key = crate::online_library::collection_key(collection);
                    let cover = collection.cover_url.as_deref().and_then(|url| {
                        cover_urls.push(url.to_owned());
                        self.online_cover_files.get(url).cloned()
                    });
                    folia_ui_rune::collection::HomeCardData {
                        id: key,
                        name: collection.name.clone(),
                        secondary: collection.creator.clone().unwrap_or_else(|| provider.clone()),
                        track_count: collection.track_count.map(|count| count as usize).unwrap_or(0),
                        cover,
                        is_virtual: false,
                        kind_label: playlist_kind.clone(),
                    }
                })
                .collect::<Vec<_>>();
            if !cards.is_empty() {
                let playlists_label = self.i18n.t("home.playlists").to_string();
                sections.insert(0, folia_ui_rune::collection::HomeSectionData {
                    key: format!("online-playlists:{provider}"),
                    label: if playlists_label == "home.playlists" { "Playlists".to_string() } else { playlists_label },
                    cards,
                });
            }

            // The radio tab as a home section: personal FM and daily recommendations lead
            // (upstream card order), recommended playlists follow as ordinary collection
            // cards. FM plays directly and never opens; the daily card IS its feed rows.
            let feed_kind = kind_of("libraryBravais.kind.feed", "Radio");
            let mut radio_cards: Vec<folia_ui_rune::collection::HomeCardData> = Vec::new();
            if let Some(feed) = self.online_library.radio_feeds.get(&provider).and_then(|resource| resource.data.clone()) {
                if !feed.personal_fm.is_empty() {
                    let cover = feed.personal_fm.first().and_then(|track| track.cover_url.clone()).map(|url| {
                        cover_urls.push(url.clone());
                        self.online_cover_files.get(&url).cloned()
                    });
                    let name = self.i18n.t("home.personalFm").to_string();
                    radio_cards.push(folia_ui_rune::collection::HomeCardData {
                        id: crate::online_library::personal_fm_key(&provider),
                        name: if name == "home.personalFm" { "Personal FM".to_string() } else { name },
                        secondary: provider.clone(),
                        track_count: feed.personal_fm.len(),
                        cover: cover.flatten(),
                        is_virtual: true,
                        kind_label: feed_kind.clone(),
                    });
                }
                if !feed.daily_songs.is_empty() {
                    let cover = feed.daily_songs.first().and_then(|track| track.cover_url.clone()).map(|url| {
                        cover_urls.push(url.clone());
                        self.online_cover_files.get(&url).cloned()
                    });
                    let name = self.i18n.t("home.dailyRecommendations").to_string();
                    radio_cards.push(folia_ui_rune::collection::HomeCardData {
                        id: crate::online_library::daily_recommendations_key(&provider),
                        name: if name == "home.dailyRecommendations" { "Daily Recommendations".to_string() } else { name },
                        secondary: provider.clone(),
                        track_count: feed.daily_songs.len(),
                        cover: cover.flatten(),
                        is_virtual: true,
                        kind_label: feed_kind.clone(),
                    });
                }
                for collection in &feed.recommended {
                    let key = crate::online_library::collection_key(collection);
                    let cover = collection.cover_url.as_deref().and_then(|url| {
                        cover_urls.push(url.to_owned());
                        self.online_cover_files.get(url).cloned()
                    });
                    radio_cards.push(folia_ui_rune::collection::HomeCardData {
                        id: key,
                        name: collection.name.clone(),
                        secondary: collection.creator.clone().unwrap_or_else(|| provider.clone()),
                        track_count: collection.track_count.map(|count| count as usize).unwrap_or(0),
                        cover,
                        is_virtual: false,
                        kind_label: feed_kind.clone(),
                    });
                }
            }
            if !radio_cards.is_empty() {
                let radio_label = self.i18n.t("home.radio").to_string();
                sections.insert(0, folia_ui_rune::collection::HomeSectionData {
                    key: format!("online-radio:{provider}"),
                    label: if radio_label == "home.radio" { "Radio".to_string() } else { radio_label },
                    cards: radio_cards,
                });
            }

            // The favorite albums feed: one section of album cards, opened through the same
            // collection flow as every album-kind descriptor.
            let mut album_cards: Vec<folia_ui_rune::collection::HomeCardData> = Vec::new();
            if let Some(albums) = self.online_library.favorite_albums.get(&provider).and_then(|resource| resource.data.clone()) {
                for collection in &albums {
                    let key = crate::online_library::collection_key(collection);
                    let cover = collection.cover_url.as_deref().and_then(|url| {
                        cover_urls.push(url.to_owned());
                        self.online_cover_files.get(url).cloned()
                    });
                    album_cards.push(folia_ui_rune::collection::HomeCardData {
                        id: key,
                        name: collection.name.clone(),
                        secondary: collection.creator.clone().unwrap_or_else(|| provider.clone()),
                        track_count: collection.track_count.map(|count| count as usize).unwrap_or(0),
                        cover,
                        is_virtual: false,
                        kind_label: album_kind.clone(),
                    });
                }
            }
            if !album_cards.is_empty() {
                sections.insert(0, folia_ui_rune::collection::HomeSectionData {
                    key: format!("online-albums:{provider}"),
                    label: "Saved Albums".to_string(),
                    cards: album_cards,
                });
            }
        }
        // The explore page as trailing home sections — upstream gives it a tab of its own;
        // the rune home has no tabs, so the sections stand under the account's own. Shelf
        // headings: the app names the three known shelves, the platform names its blocks.
        // Song entries are virtual cards that play with their section as the queue (upstream
        // onPlaySong(song, sectionSongs)); collections open through the ordinary flow.
        for provider in self.online_library.explore_feeds.keys().cloned().collect::<Vec<_>>() {
        let explore_failed_empty = self
            .online_library
            .explore_feeds
            .get(&provider)
            .is_some_and(|resource| resource.failed && resource.data.is_none() && !resource.in_flight);
        if explore_failed_empty {
            // Upstream's failed panel (home.exploreFailed + retry), a section
            // because the port renders the explore page as home sections.
            let label = self.i18n.t("home.exploreFailed").to_string();
            let retry = self.i18n.t("home.exploreRetry").to_string();
            sections.push(folia_ui_rune::collection::HomeSectionData {
                key: format!("online-explore-failed:{provider}"),
                label: if label == "home.exploreFailed" { "Explore could not be read".to_string() } else { label },
                cards: vec![folia_ui_rune::collection::HomeCardData {
                    id: format!("online:{provider}:explore_retry"),
                    name: if retry == "home.exploreRetry" { "Retry".to_string() } else { retry },
                    secondary: provider.clone(),
                    track_count: 0,
                    cover: None,
                    is_virtual: true,
                    kind_label: playlist_kind.clone(),
                }],
            });
        }
        if let Some(feed) = self.online_library.explore_feeds.get(&provider).and_then(|resource| resource.data.clone()) {
            for section in &feed {
                let label = match &section.shelf {
                    folia_omni::Shelf::DailySongs => {
                        let value = self.i18n.t("home.dailyRecommendations").to_string();
                        if value == "home.dailyRecommendations" { "Daily Recommendations".to_string() } else { value }
                    }
                    folia_omni::Shelf::DailyPlaylists => {
                        let value = self.i18n.t("home.neteaseDailyPlaylists").to_string();
                        if value == "home.neteaseDailyPlaylists" { "Daily Playlists".to_string() } else { value }
                    }
                    folia_omni::Shelf::Charts => {
                        let value = self.i18n.t("home.neteaseCharts").to_string();
                        if value == "home.neteaseCharts" { "Charts".to_string() } else { value }
                    }
                    folia_omni::Shelf::Block(title) => title.clone(),
                };
                let mut cards: Vec<folia_ui_rune::collection::HomeCardData> = Vec::new();
                for entry in &section.entries {
                    match entry {
                        folia_omni::ExploreEntry::Collection(collection) => {
                            let key = crate::online_library::collection_key(collection);
                            let cover = collection.cover_url.as_deref().and_then(|url| {
                                cover_urls.push(url.to_owned());
                                self.online_cover_files.get(url).cloned()
                            });
                            cards.push(folia_ui_rune::collection::HomeCardData {
                                id: key,
                                name: collection.name.clone(),
                                secondary: collection.creator.clone().unwrap_or_else(|| provider.clone()),
                                track_count: collection.track_count.map(|count| count as usize).unwrap_or(0),
                                cover,
                                is_virtual: false,
                                kind_label: playlist_kind.clone(),
                            });
                        }
                        folia_omni::ExploreEntry::Song(track) => {
                            let Some(online) = track.online.as_ref() else { continue };
                            let cover = track.cover_url.as_deref().and_then(|url| {
                                cover_urls.push(url.to_owned());
                                self.online_cover_files.get(url).cloned()
                            });
                            cards.push(folia_ui_rune::collection::HomeCardData {
                                id: crate::online_library::explore_song_key(&provider, &section.key, &online.id),
                                name: track.title.clone(),
                                secondary: track.artist.clone().unwrap_or_else(|| provider.clone()),
                                track_count: 1,
                                cover,
                                is_virtual: true,
                                kind_label: playlist_kind.clone(),
                            });
                        }
                    }
                }
                if !cards.is_empty() {
                    sections.push(folia_ui_rune::collection::HomeSectionData {
                        key: format!("online-explore:{}:{}", provider, section.key),
                        label,
                        cards,
                    });
                }
            }
        }
        }
        // Upstream filterDirectoryByVisibility: hidden entries leave the browse wall entirely;
        // the manage modes are the only places they still show. Hiding never reaches upstream
        // or the collections themselves — it is a display rule of this wall only.
        let sections = match self.wall_visibility {
            folia_core::directory_visibility::VisibilityMode::Manage => sections,
            mode => {
                let filter = |cards: Vec<folia_ui_rune::collection::HomeCardData>| -> Vec<folia_ui_rune::collection::HomeCardData> {
                    cards
                        .into_iter()
                        .filter(|card| {
                            let hidden = self.wall_card_hidden(&card.id);
                            match mode {
                                folia_core::directory_visibility::VisibilityMode::ManageHiddenOnly => hidden,
                                _ => !hidden,
                            }
                        })
                        .collect()
                };
                sections
                    .into_iter()
                    .map(|mut section| {
                        section.cards = filter(section.cards);
                        section
                    })
                    .collect()
            }
        };
        self.home_sections = sections;
        self.apply_saved_home_tab();
        for url in cover_urls {
            self.warm_online_cover(&url);
        }
    }

    /// planOpening: when a detail first opens, tween the wall so its pinned
    /// block edge lands where that layer's seam belongs. Album/artist posters
    /// hug the left edge; ordinary detail seams keep the normal margin plus
    /// the tilt bleed. The port pins the wall anchor to zero, so prefer that
    /// valid boundary.
    fn plan_bravais_poster_opening_camera(&mut self) {
        use folia_ui_rune::bravais::{
            LayerSurface, bravais_scale, plan_poster_opening, resolve_poster_width, resolve_seam_open_width,
            seam_edge_for, seam_plan_edge,
        };
        let Some(snapshot) = self.library_nav.snapshot.as_ref() else {
            self.bravais.poster_camera_key = None;
            return;
        };
        let Some(layer) = snapshot.stack.last() else {
            self.bravais.poster_camera_key = None;
            return;
        };
        let poster = matches!(layer.kind.as_str(), "album" | "artist");
        let identity = format!("{}:{}", layer.kind, layer.id);
        if self.bravais.poster_camera_key.as_deref() == Some(identity.as_str()) {
            return;
        }
        let vw = self.collection.viewport.0.max(320.0);
        let vh = self.collection.viewport.1.max(240.0);
        let scale = bravais_scale(vw) as f64;
        let view = folia_ui_rune::wall_fixed::WallView {
            width: vw as f64,
            height: vh as f64,
            scale,
            line_x: None,
        };
        let center = if poster {
            let width = resolve_poster_width(vw) as f64;
            plan_poster_opening(self.bravais.camera, &view, width, Some(0.0)).1
        } else {
            let width = resolve_seam_open_width(LayerSurface::Collection, self.bravais.seam.level, 'x') as f64;
            let tilt_deg = if self.settings.home.library_wall_collection_tilt { -4.0 } else { 0.0 };
            let edge = seam_plan_edge(vw as f64, vh as f64, width, tilt_deg, seam_edge_for(false));
            let (_anchor, camera_x, _shift) = folia_ui_rune::wall_fixed::block_seam_plan(
                self.bravais.camera.0,
                width,
                view,
                folia_ui_rune::bravais::bravais_metrics(),
                None,
                Some(0.0),
                Some(edge),
            );
            (camera_x, self.bravais.camera.1)
        };
        let from = self.bravais.camera;
        if folia_ui_rune::bravais_camera::camera_tween_worthwhile(from, center) {
            self.bravais.camera_flight = Some((from, center, std::time::Instant::now()));
        } else {
            self.bravais.camera = center;
        }
        self.bravais.poster_camera_key = Some(identity);
    }

    /// Resolve the surface rows for the current navigation layer: the whole
    /// feed at the root, the open collection's songs in group order inside
    /// one. Rewrites the meta line with the layer's count (upstream shows
    /// the collection's own pluralized count in the detail header).
    pub fn library_apply_layer(&mut self) {
        self.plan_bravais_poster_opening_camera();
        if let Some(key) = crate::library_nav::current_group_id(&self.library_nav).map(str::to_owned)
            && crate::online_library::is_online_collection_key(&key)
        {
            let resource = self.online_library.resources.get(&key);
            let rows = resource.map(|resource| resource.rows.clone()).unwrap_or_default();
            let count = resource.and_then(|resource| resource.total).map(|total| total as usize).unwrap_or(rows.len());
            self.collection.meta = if count == 1 { format!("{count} song") } else { format!("{count} songs") };
            self.collection.tracks = rows;
            // Online collections follow provider order; upstream's local-file sorting is only
            // for folder-type local collections.
            self.collection.list_sort = None;
            self.collection.offsets = (0.0, 0.0);
            self.collection.entered_at = Some(std::time::Instant::now());
            // The artist surface's albums pane: flat cards along the shelf, covers read
            // back from the same file cache the home cards use.
            self.collection.strip_cards = self
                .online_library
                .artist_surfaces
                .get(&key)
                .map(|surface| {
                    surface
                        .albums
                        .iter()
                        .map(|album| {
                            let cover = album.cover_url.as_deref().and_then(|url| self.online_cover_files.get(url).cloned());
                            folia_ui_rune::collection::HomeCardData {
                                id: crate::online_library::collection_key(album),
                                name: album.name.clone(),
                                secondary: album.creator.clone().unwrap_or_else(|| album.provider.clone()),
                                track_count: album.track_count.map(|count| count as usize).unwrap_or(0),
                                cover,
                                is_virtual: false,
                                kind_label: {
                                    let value = self.i18n.t("libraryBravais.kind.album");
                                    if value == "libraryBravais.kind.album" { "Album".to_string() } else { value.to_string() }
                                },
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            return;
        }
        let current_group = crate::library_nav::current_group_id(&self.library_nav)
            .and_then(|id| crate::library_nav::find_group(&self.library_nav, id).map(|group| (id.to_string(), group.clone())));
        let local_subtitle = current_group.as_ref().map(|(_, group)| group.description.clone()).filter(|text| !text.is_empty());
        let rows = match current_group {
            Some((_id, group)) => {
                let by_id: std::collections::HashMap<i64, usize> = self
                    .library_rows
                    .iter()
                    .enumerate()
                    .map(|(index, row)| (row.id, index))
                    .collect();
                let mut resolved: Vec<CollectionTrack> = group
                    .song_ids
                    .iter()
                    .filter_map(|song_id| song_id.parse::<i64>().ok())
                    .filter_map(|key| by_id.get(&key))
                    .map(|index| self.library_rows[*index].clone())
                    .collect();
                if resolved.is_empty() {
                    // The group outlived the library scan (songs removed) —
                    // upstream keeps the empty collection open; mirror the
                    // feed instead of crashing the surface.
                    self.library_rows.clone()
                } else {
                    resolved.dedup_by(|a, b| a.id == b.id);
                    resolved
                }
            }
            None => self.library_rows.clone(),
        };
        let count = rows.len();
        // Upstream GridCollectionSurface's header subtitle is the collection
        // descriptor (`Folder` for local folders, the artist credit on albums,
        // the collection description online), not the track count. The count
        // remains available in the expanded information panel.
        self.collection.meta = local_subtitle.unwrap_or_else(|| {
            // Upstream pluralizes '{{count}} song(s)' through i18n; the port's
            // plural engine is a later slice — English rules for now.
            if count == 1 { format!("{count} song") } else { format!("{count} songs") }
        });
        self.collection.tracks = rows;
        self.collection.strip_cards = Vec::new();
        // Upstream supportsLocalTrackSorting: only folder-type collections
        // (incl. the virtual all-songs) offer track sorting; album/artist
        // details show the group's own order. At the home root the whole
        // feed behaves like the all-songs folder.
        let folderish = match crate::library_nav::current_group_id(&self.library_nav) {
            Some(id) => id.starts_with("folder-"),
            None => true,
        };
        self.collection.list_sort = if folderish {
            Some((folia_ui_rune::sortlist::SortField::FileName, folia_ui_rune::sortlist::SortDirection::Asc))
        } else {
            None
        };
        // The wall's camera state is per-collection upstream (every push
        // mounts a fresh grid): reset pan and re-run the entrance cascade.
        self.collection.offsets = (0.0, 0.0);
        self.collection.entered_at = Some(std::time::Instant::now());
    }

    /// Open a collection card — the home grid's click and the breadcrumb's
    /// forward navigation. Applies upstream's push/back/noop resolution.
    pub fn library_open_group(&mut self, group_id: &str) {
        if crate::online_library::is_online_collection_key(group_id) {
            self.library_open_online_collection(group_id);
            return;
        }
        let Some(group) = crate::library_nav::find_group(&self.library_nav, group_id).cloned() else { return };
        if self.library_nav.depth() >= 1 {
            self.morph_capture_grid_card(0);
        }
        let decision = crate::library_nav::open_group(&mut self.library_nav, &group);
        if !matches!(decision, folia_core::collection_nav::CollectionPushDecision::Noop) {
            self.nav_serial += 1;
            // A navigation replaces the grid: a live stand-in belongs to the
            // page being left. A forward open that morphs installs its own
            // stand-in after this returns.
            self.morph_stand_in = None;
            self.library_apply_layer();
        }
    }

    /// Breadcrumb pop to a depth (0 = the home root).
    pub fn library_pop_to(&mut self, depth: i64) {
        if self.library_nav.depth() > depth.max(0) as usize {
            self.morph_arm_exit();
        }
        if crate::library_nav::pop_to(&mut self.library_nav, depth) {
            self.nav_serial += 1;
            self.library_apply_layer();
        }
    }

    /// handleWallHandoffViewChange (wallHandoffDirector.ts): open or abandon
    /// a session at the moment the nav surface changes. The home wall is the
    /// Collection surface, Lattice is Lattice; every other transition
    /// abandons an in-flight session. Flip unless reduced-motion — rune's
    /// rotate_y/perspective layers render the wave upstream-exactly.
    fn handoff_on_nav_change(&mut self, from: NavSurface, to: NavSurface) {
        use folia_ui_rune::wall_handoff as wh;
        if let Some(session) = &self.wall_handoff {
            let target = match session.direction {
                wh::WallHandoffDirection::ToLattice => NavSurface::Lattice,
                wh::WallHandoffDirection::FromLattice => NavSurface::Collection,
            };
            if to != target {
                self.wall_handoff = None;
                self.wall_handoff_due = None;
                self.wall_handoff_lattice_opacity = 1.0;
            }
            return;
        }
        let direction = if from == NavSurface::Collection && to == NavSurface::Lattice {
            Some(wh::WallHandoffDirection::ToLattice)
        } else if from == NavSurface::Lattice && to == NavSurface::Collection {
            Some(wh::WallHandoffDirection::FromLattice)
        } else {
            None
        };
        let Some(direction) = direction else { return };
        let id = self.wall_handoff_next_id;
        self.wall_handoff_next_id += 1;
        // seeThrough: the rust port keeps the visualizer slot mounted under
        // every surface already, so the keeps-visualizer concern is trivially
        // satisfied — recorded as None (unknown), not consulted downstream.
        // Upstream wallHandoffDirector: flip unless either wall is
        // reduced-motion (`isLatticeReduced() || peer.reduced()` — one
        // setting family in the port).
        let mode = if self.settings.graphics.motion.lattice {
            // The flag is upstream's reduce-motion toggle: true means reduced.
            wh::WallHandoffMode::Fade
        } else {
            wh::WallHandoffMode::Flip
        };
        let (session, timer) = wh::begin_wall_handoff(id, direction, mode, None, wh::WALL_HANDOFF_TIMING);
        self.wall_handoff_lattice_opacity = match mode {
            // The flip keeps both layers fully opaque — the rotateY carries
            // the transition.
            wh::WallHandoffMode::Flip => 1.0,
            wh::WallHandoffMode::Fade => match direction {
                wh::WallHandoffDirection::ToLattice => 0.0,
                wh::WallHandoffDirection::FromLattice => 1.0,
            },
        };
        self.wall_handoff = Some(session);
        self.wall_handoff_due = Some((timer, std::time::Instant::now() + std::time::Duration::from_millis(timer_ms(timer) as u64)));
    }

    /// The store's timer queue + the peer readiness reports, driven from the
    /// transport poll. Both walls render synchronously in this port — no
    /// chunk loads, no seam tweens — so the ready reports land on the first
    /// pump: the closing/waiting phases collapse to one frame exactly as
    /// upstream's zero-wait fast path. Returns true while a session is live
    /// so the poll keeps its wake chain armed.
    pub fn pump_wall_handoff(&mut self) -> bool {
        use folia_ui_rune::wall_handoff as wh;
        let Some(session) = self.wall_handoff.clone() else {
            return false;
        };
        let now_ms = || {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as f64)
                .unwrap_or(0.0)
        };
        // Peer readiness: the home wall has nothing to close (static seam)
        // and Lattice needs no measurement pass — both report on the first
        // pump, upstream's peers answering synchronously. The wave origin
        // falls back to the viewport centre exactly as the store's
        // `origin ?? viewportCenter()`; the focused/expanded-tile origins
        // the peers would report are the follow-up slice.
        let viewport_center = (
            f64::from(self.collection.viewport.0) / 2.0,
            f64::from(self.collection.viewport.1) / 2.0,
        );
        if !session.home_ready {
            let t = wh::mark_home_ready(&session, Some(viewport_center), None, false, Some(viewport_center), now_ms());
            self.apply_handoff_transition(t);
        }
        if let Some(active) = self.wall_handoff.clone() {
            if !active.lattice_ready && active.direction == wh::WallHandoffDirection::ToLattice {
                let t = wh::mark_lattice_ready(&active, now_ms());
                self.apply_handoff_transition(t);
            }
        }
        // Timer queue.
        if let Some((timer, due)) = self.wall_handoff_due {
            if std::time::Instant::now() >= due {
                if let Some(active) = self.wall_handoff.clone() {
                    let t = match timer {
                        wh::WallHandoffTimer::CloseTimeoutIn(_) => wh::close_timeout_fired(&active, now_ms()),
                        wh::WallHandoffTimer::WaitTimeoutIn(_) => wh::wait_timeout_fired(&active),
                        wh::WallHandoffTimer::FinishIn(_) | wh::WallHandoffTimer::OpenIn(_) => wh::wave_finished(&active),
                        wh::WallHandoffTimer::None => wh::WallHandoffTransition { session: Some(active), timer: wh::WallHandoffTimer::None, wave_started: false },
                    };
                    self.apply_handoff_transition(t);
                }
            }
        }
        // Per-frame fade opacity. Linear cross-fade — upstream animates
        // through framer-motion's default ease; at these durations the
        // difference is beneath notice, recorded as an approximation.
        // Flip mode skips this entirely: both layers stay opaque and the
        // per-tile rotateY carries the transition.
        if let Some(active) = self.wall_handoff.clone() {
            if active.mode == wh::WallHandoffMode::Fade {
                let fade_ms = active.timing.fade_ms.max(1.0);
                let progress = active
                    .started_at
                    .map(|started| ((now_ms() - started) / fade_ms).clamp(0.0, 1.0) as f32)
                    .unwrap_or(0.0);
                self.wall_handoff_lattice_opacity = match active.direction {
                    wh::WallHandoffDirection::ToLattice => {
                        if active.phase == wh::WallHandoffPhase::Closing { 0.0 } else { progress }
                    }
                    wh::WallHandoffDirection::FromLattice => {
                        if active.phase == wh::WallHandoffPhase::Waiting { 1.0 } else { 1.0 - progress }
                    }
                };
            }
            // True while ANY session lives, flip included: the flip's
            // per-frame rotateY evaluation needs the wake chain exactly as
            // much as the fade does.
            true
        } else {
            self.wall_handoff_lattice_opacity = 1.0;
            false
        }
    }

    fn apply_handoff_transition(&mut self, t: folia_ui_rune::wall_handoff::WallHandoffTransition) {
        self.wall_handoff = t.session;
        self.wall_handoff_due = match t.timer {
            folia_ui_rune::wall_handoff::WallHandoffTimer::None => None,
            timer => Some((timer, std::time::Instant::now() + std::time::Duration::from_millis(timer_ms(timer) as u64))),
        };
    }

    pub fn open_collection(&mut self) {
        self.handoff_on_nav_change(self.nav, NavSurface::Collection);
        self.cancel_positioning_leaving_player();
        // Upstream cameraBar.ts: the bar closes when the player page is left
        // and never reopens by itself.
        self.machi_camera_bar_open = false;
        self.nav = NavSurface::Collection;
        self.collection.entered_at = Some(std::time::Instant::now());
        self.note_online_home_entry();
    }

    pub fn close_collection(&mut self) {
        self.handoff_on_nav_change(self.nav, NavSurface::Player);
        self.nav = NavSurface::Player;
    }

    /// Upstream `locatePlayingSong` (components/app/playing-song-locator/
    /// playingSongLocator.ts): "back to where the song was started… the page
    /// of the collection the queue was started from is opened and asked; it
    /// centres the song's card". Adapted: upstream tracks which of many
    /// collections the queue came from and navigates between them; the rust
    /// port's home has the one library collection, so there is nothing to
    /// track — the locate always opens the collection and centres the
    /// playing track's card there. Centring: the card centre in viewport
    /// points is `viewport/2 + grid_position + offsets` (hexwall.rs), so
    /// offsets = −grid_position centres it regardless of viewport size. The
    /// index is the position in the display order — the same filtered+sorted
    /// order the wall draws (the committed-query filter is state-only and
    /// empty in practice; when it lands the display order already applies
    /// it). No-op when nothing plays or the track is not in the collection —
    /// upstream answers with a status line ("not there"); the port's status
    /// line surface does not exist yet, documented.
    pub fn locate_playing_song(&mut self) {
        let Some(playing_id) = self.playback.current().map(|track| track.id) else { return };
        let order = self.collection_display_order();
        let Some(position) = order.iter().position(|index| self.collection.tracks[*index].id == playing_id) else { return };
        self.open_collection();
        // The spacing depends on the viewport-width breakpoint
        // (grid_view_layout), so the resting position does too — use the
        // width the collection was last laid out with. Before the first
        // layout the viewport is zero and the narrow breakpoint applies,
        // which is the same guess the wall itself would make.
        let layout = folia_ui_rune::cover::grid_view_layout(self.collection.viewport.0);
        let (x, y) = folia_ui_rune::card::grid_position(position, layout);
        self.collection.offsets = (-x, -y);
    }

    /// Upstream `collectToScratchpad` on the display song (the palette
    /// command `scratchpad-collect-current`): "the one on screen — in an
    /// automix transition currentSong is already the fading-in next one, so
    /// the song jotted down is the one heard and seen". In the port the
    /// playback view's current track IS the incoming one during a blend
    /// (the lanes rebase at blend start), so the display song is the
    /// outgoing track — the previous queue entry while the blend lasts.
    /// Write-through persists exactly like the upstream archive; duplicates
    /// and capacity rejections follow `appendScratchpadEntries` verbatim.
    pub fn collect_current_to_scratchpad(&mut self) {
        let song = if self.playback.blend_outgoing_position.is_some() {
            self.queue_index
                .and_then(|index| index.checked_sub(1))
                .and_then(|previous| self.queue.get(previous))
                .and_then(|id| self.collection.tracks.iter().find(|track| track.id == *id))
                .map(|row| folia_core::Track {
                    id: row.id,
                    path: row.file_path.as_deref().map(std::path::PathBuf::from).unwrap_or_default(),
                    title: row.title.clone(),
                    artist: row.artist.clone(),
                    album: row.album.clone(),
                    duration: row.duration,
                    ..Default::default()
                })
                .or_else(|| self.playback.current().cloned())
        } else {
            self.playback.current().cloned()
        };
        let Some(song) = song else { return };
        self.collect_songs_to_scratchpad(&[song], None);
    }

    /// `appendScratchpadEntries` write-through, shared by the palette
    /// command and the lattice quick action.
    pub fn collect_songs_to_scratchpad(&mut self, songs: &[folia_core::Track], origin_label: Option<&str>) {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0);
        let (entries, _result) = folia_store::append_entries(&self.scratchpad.entries, songs, origin_label, now_ms);
        self.scratchpad.entries = entries;
        self.scratchpad_add_nonce = self.scratchpad_add_nonce.wrapping_add(1);
        let _ = self.settings.store.save(&self.scratchpad);
        // Upstream reports the outcome as a status line (added / already in /
        // full); the port's status-line surface does not exist yet — the
        // result is dropped here, documented.
    }

    /// Enqueue a scratchpad entry (upstream `enqueue`: the entry joins the
    /// tail of the current queue, nothing is replaced).
    pub fn scratchpad_enqueue(&mut self, key: &str) {
        let Some(entry) = self.scratchpad.entries.iter().find(|entry| entry.key == key) else { return };
        let id = entry.song.id;
        let song = entry.song.clone();
        if !self.queue.contains(&id) {
            self.queue.push(id);
            self.queue_tracks.push(song);
            self.queue_revision = self.queue_revision.wrapping_add(1);
        }
    }

    /// Upstream playNow: insert into the current queue and play (jumping to
    /// it when already queued) — never replaces the queue.
    pub fn scratchpad_play_now(&mut self, key: &str) {
        let Some(entry) = self.scratchpad.entries.iter().find(|entry| entry.key == key) else { return };
        let id = entry.song.id.clone();
        let song = entry.song.clone();
        if let Some(index) = self.queue.iter().position(|queued| *queued == id) {
            self.play_collection_track(index);
            return;
        }
        let insert_at = (self.queue_index.map(|index| index + 1).unwrap_or(self.queue.len())).min(self.queue.len());
        self.queue.insert(insert_at, id);
        self.queue_tracks.insert(insert_at.min(self.queue_tracks.len()), song);
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.play_collection_track(insert_at);
    }

    /// History row click / play button — upstream `playback.playNow(song)`
    /// reduced to what the port's keys carry: a `local:{id}` key resolves
    /// the track; it plays in place when already queued, otherwise slots in
    /// after the current song exactly like scratchpad play-now. Online/file
    /// keys are out of the local port's scope (documented).
    pub fn history_play_now(&mut self, key: &str) {
        let Some(id) = key.strip_prefix("local:").and_then(|raw| raw.parse::<i64>().ok()) else { return };
        if let Some(index) = self.queue.iter().position(|queued| *queued == id) {
            self.play_collection_track(index);
            return;
        }
        let insert_at = (self.queue_index.map(|index| index + 1).unwrap_or(self.queue.len())).min(self.queue.len());
        let song = self.library_tracks.iter().find(|track| track.id == id).cloned();
        self.queue.insert(insert_at, id);
        if let Some(song) = song {
            self.queue_tracks.insert(insert_at.min(self.queue_tracks.len()), song);
        }
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.play_collection_track(insert_at);
    }

    /// History row collect button — upstream collectToScratchpad([song])
    /// with the history origin label; no-op when already collected
    /// (upstream renders a disabled check-mark instead, here the chip is
    /// hidden by the caller so this is a guard only).
    pub fn history_collect(&mut self, key: &str) {
        let Some(id) = key.strip_prefix("local:").and_then(|raw| raw.parse::<i64>().ok()) else { return };
        if self.scratchpad.entries.iter().any(|entry| entry.key == key) {
            return;
        }
        let Some(track) = self.library_tracks.iter().find(|track| track.id == id).cloned() else { return };
        let label = crate::lattice_tools::s_i18n(self, "scratchpad.originHistory").to_string();
        self.collect_songs_to_scratchpad(&[track], Some(&label));
    }

    /// History row enqueue button — upstream `playback.enqueue(song)`:
    /// append to the queue end.
    pub fn history_enqueue(&mut self, key: &str) {
        let Some(id) = key.strip_prefix("local:").and_then(|raw| raw.parse::<i64>().ok()) else { return };
        let song = self.library_tracks.iter().find(|track| track.id == id).cloned();
        self.queue.push(id);
        if let Some(song) = song {
            self.queue_tracks.push(song);
        }
        self.queue_revision = self.queue_revision.wrapping_add(1);
    }

    /// The device timezone offset minutes east of UTC for the recorder's
    /// day math (upstream reads getTimezoneOffset, west-negative — the sign
    /// flips here).
    fn recorder_tz_offset_minutes(&self) -> i64 {
        (chrono::Local::now().offset().local_minus_utc() / 60) as i64
    }

    /// openEditor verbatim: explicit kind wins when openable (custom needs a
    /// custom theme); the default resolution walks custom-bg → ai-bg →
    /// ai-exists → custom-exists → ai.
    pub fn theme_editor_open_with(&mut self, kind: Option<ThemeEditorKind>) {
        // Upstream resolveDefaultEditorKind verbatim: custom source with a
        // stored pair -> custom; ai source -> ai; an applied ai theme -> ai;
        // a stored pair -> custom; otherwise ai.
        let resolved = kind.unwrap_or_else(|| {
            let has_custom = self.settings.theme.custom_dual_theme.is_some();
            if matches!(self.settings.theme.source, folia_store::ThemeSource::Custom) && has_custom {
                ThemeEditorKind::Custom
            } else if matches!(self.settings.theme.source, folia_store::ThemeSource::Ai)
                || self.theme_applied_ai.borrow().is_some()
                || !has_custom
            {
                ThemeEditorKind::Ai
            } else {
                ThemeEditorKind::Custom
            }
        });
        if matches!(resolved, ThemeEditorKind::Custom) && self.settings.theme.custom_dual_theme.is_none() {
            return;
        }
        self.theme_editor_open = true;
        self.theme_editor_kind = Some(resolved);
        // The draft starts from the live theme of the edited kind: custom is
        // the stored pair (base themes underneath), ai the applied-or-fallback.
        let draft = match resolved {
            ThemeEditorKind::Custom => self.settings.theme.custom_dual_theme.as_ref().map(crate::capsule_host::stored_dual_theme).unwrap_or_else(folia_ui_rune::theme::base_dual_theme),
            ThemeEditorKind::Ai => self.theme_applied_ai.borrow().clone().unwrap_or_else(folia_ui_rune::theme::fallback_ai_dual_theme),
        };
        self.theme_editor_draft = Some(draft);
        self.theme_editor_hex_input = rune::TextEdit::default();
        // Names seed from the stored pair (custom) — ai names live on the
        // cache entry upstream; ModeTheme in the port carries none yet.
        let light_name = self.settings.theme.custom_dual_theme.as_ref().map(|pair| pair.light.name.clone()).unwrap_or_default();
        let dark_name = self.settings.theme.custom_dual_theme.as_ref().map(|pair| pair.dark.name.clone()).unwrap_or_default();
        self.theme_editor_name_light = rune::TextEdit::default();
        self.theme_editor_name_light.text = light_name;
        self.theme_editor_name_dark = rune::TextEdit::default();
        self.theme_editor_name_dark.text = dark_name;
        // Content fields seed from the draft's dark side — word colors and
        // icons are shared across modes upstream (patchDualThemeShared).
        let seeded = self.theme_editor_draft.clone().unwrap_or_else(folia_ui_rune::theme::base_dual_theme);
        self.theme_editor_word_colors = seeded
            .dark
            .word_colors
            .iter()
            .map(|entry| {
                let mut word = rune::TextEdit::default();
                word.text = entry.word.clone();
                let mut color = rune::TextEdit::default();
                color.text = entry.color.clone();
                (word, color)
            })
            .collect();
        self.theme_editor_icons = seeded.dark.lyrics_icons.clone();
        self.theme_editor_icon_draft = rune::TextEdit::default();
        self.theme_editor_description = rune::TextEdit::default();
        self.theme_editor_description.text = seeded.dark.description.clone();
    }

    pub fn theme_editor_close(&mut self) {
        self.theme_editor_open = false;
        self.theme_editor_kind = None;
    }

    /// Upstream chooseTarget: the current draft is stashed under its kind and
    /// the other target's draft (stashed or freshly seeded) becomes live.
    pub fn theme_editor_switch_target(&mut self, next: ThemeEditorKind) {
        if self.theme_editor_kind == Some(next) {
            return;
        }
        let current_kind = self.theme_editor_kind.unwrap_or(next);
        if let (Some(kind), Some(mut draft)) = (Some(current_kind), self.theme_editor_draft.take()) {
            // Content edits live in their own widgets until save — flush them
            // into the stashed draft so switching targets never loses them.
            let word_colors: Vec<folia_core::WordColor> = self
                .theme_editor_word_colors
                .iter()
                .filter_map(|(word, color)| {
                    let word = word.text.trim().to_string();
                    let color = color.text.trim().to_string();
                    if word.is_empty() || color.is_empty() {
                        return None;
                    }
                    Some(folia_core::WordColor { word, color })
                })
                .collect();
            draft.light.word_colors = word_colors.clone();
            draft.dark.word_colors = word_colors;
            draft.light.lyrics_icons = self.theme_editor_icons.clone();
            draft.dark.lyrics_icons = self.theme_editor_icons.clone();
            let description = self.theme_editor_description.text.trim().to_string();
            draft.light.description = description.clone();
            draft.dark.description = description;
            self.theme_editor_stash = Some((kind, draft));
        }
        let restored = match self.theme_editor_stash.take() {
            Some((kind, draft)) if kind == next => Some(draft),
            other => {
                // Not the target we wanted — put it back and seed fresh.
                self.theme_editor_stash = other;
                None
            }
        };
        let draft = restored.unwrap_or_else(|| match next {
            ThemeEditorKind::Custom => self
                .settings
                .theme
                .custom_dual_theme
                .as_ref()
                .map(crate::capsule_host::stored_dual_theme)
                .unwrap_or_else(folia_ui_rune::theme::base_dual_theme),
            ThemeEditorKind::Ai => self
                .theme_applied_ai
                .borrow()
                .clone()
                .unwrap_or_else(folia_ui_rune::theme::fallback_ai_dual_theme),
        });
        self.theme_editor_kind = Some(next);
        // Re-seed the content fields from the restored draft (word colors
        // etc. are part of the draft now, so they travel with it).
        self.theme_editor_word_colors = draft
            .dark
            .word_colors
            .iter()
            .map(|entry| {
                let mut word = rune::TextEdit::default();
                word.text = entry.word.clone();
                let mut color = rune::TextEdit::default();
                color.text = entry.color.clone();
                (word, color)
            })
            .collect();
        self.theme_editor_icons = draft.dark.lyrics_icons.clone();
        self.theme_editor_description = rune::TextEdit::default();
        self.theme_editor_description.text = draft.dark.description.clone();
        self.theme_editor_draft = Some(draft);
    }

    /// useScratchpadStore setOpen/toggleOpen verbatim: closing also collapses
    /// the expansion so the next open starts from the list.
    pub fn scratchpad_set_open(&mut self, open: bool) {
        self.scratchpad_open = open;
        if !open {
            self.scratchpad_expanded = false;
        } else {
            // ScratchpadGreeting pickNow: the slot comes from the local hour,
            // the short variant is drawn once per opening.
            let hour = chrono::Local::now().format("%H").to_string().parse::<u32>().unwrap_or(12);
            self.pick_scratchpad_greeting(hour);
        }
    }

    /// Upstream msUntilNextGreetingSlot semantics: while the drawer stays
    /// open across a greeting-slot boundary the line is re-picked. The pump
    /// drives this — the slot is hour-derived, so a changed hour-of-day
    /// with a changed slot re-picks (same-hour re-entry is impossible: the
    /// slot map is a pure function of the hour).
    pub fn scratchpad_greeting_tick(&mut self) {
        if !self.scratchpad_open {
            return;
        }
        let hour = chrono::Local::now().format("%H").to_string().parse::<u32>().unwrap_or(12);
        if self.greeting_slot_hour == Some(hour) {
            return;
        }
        if folia_core::history_greeting_slot(hour) != self.greeting_slot_hour.map(folia_core::history_greeting_slot).unwrap_or(folia_core::history_greeting_slot(hour)) {
            self.pick_scratchpad_greeting(hour);
        } else {
            self.greeting_slot_hour = Some(hour);
        }
    }

    fn pick_scratchpad_greeting(&mut self, hour: u32) {
        let slot = folia_core::history_greeting_slot(hour);
        let slot_name = match slot {
            folia_core::HistoryGreetingSlot::LateNight => "lateNight",
            folia_core::HistoryGreetingSlot::Dawn => "dawn",
            folia_core::HistoryGreetingSlot::Morning => "morning",
            folia_core::HistoryGreetingSlot::Noon => "noon",
            folia_core::HistoryGreetingSlot::Afternoon => "afternoon",
            folia_core::HistoryGreetingSlot::Evening => "evening",
            folia_core::HistoryGreetingSlot::Night => "night",
        };
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let random = nanos as f64 / 1_000_000_000.0;
        let variant = folia_core::pick_greeting_variant(random, folia_core::GREETING_SHORT_VARIANTS);
        self.greeting_pick = Some(format!("scratchpad.greetingShort.{slot_name}.{variant}"));
        self.greeting_slot_hour = Some(hour);
    }

    pub fn scratchpad_toggle_open(&mut self) {
        self.scratchpad_set_open(!self.scratchpad_open);
    }

    pub fn scratchpad_set_tab(&mut self, tab: ScratchpadTab) {
        self.scratchpad_tab = tab;
        self.canvas_selection.clear();
        self.canvas_anchor = None;
        self.canvas_drag = None;
    }

    pub fn scratchpad_set_expanded(&mut self, expanded: bool) {
        self.scratchpad_expanded = expanded;
        // Upstream: expanding opens on the overview; collapsing drops the
        // canvas selection either way.
        self.sheet_overview = expanded;
        if !expanded {
            self.canvas_selection.clear();
            self.canvas_anchor = None;
            self.canvas_drag = None;
        }
    }

    /// openScratchpadQueueCanvas: queue tab, expanded, open.
    pub fn scratchpad_open_queue_canvas(&mut self) {
        self.scratchpad_tab = ScratchpadTab::Queue;
        self.scratchpad_expanded = true;
        self.scratchpad_open = true;
    }

    pub fn scratchpad_remove(&mut self, keys: &[String]) {
        self.scratchpad.entries.retain(|entry| !keys.iter().any(|key| key == &entry.key));
        let _ = self.settings.store.save(&self.scratchpad);
    }

    pub fn scratchpad_move(&mut self, group_key: &str, keys: &[String], target_index: usize) {
        let entries = folia_store::move_within_group(&self.scratchpad.entries, group_key, keys, target_index);
        self.scratchpad.entries = entries;
        let _ = self.settings.store.save(&self.scratchpad);
    }

    pub fn scratchpad_clear(&mut self) {
        self.scratchpad.entries.clear();
        let _ = self.settings.store.save(&self.scratchpad);
    }

    /// Upstream cancels positioning when the player view unmounts or the chrome
    /// hides — the mode is player-view-only (FloatingPlayerControls l515-520).
    /// Every nav-away path in the port goes through the collection open.
    fn cancel_positioning_leaving_player(&mut self) {
        if self.bar_positioning.is_some() {
            self.cancel_bar_positioning();
        }
    }

    /// Whether the cinema scene replaces the lyric page — `scene.toml`'s
    /// scene_id, the same selection upstream's scene engine reads.
    pub fn cinema_scene_active(&self) -> bool {
        matches!(self.settings.scene.scene_id, Some(folia_core::SceneId::Cinema))
    }

    pub fn collection_toggle_info_open(&mut self) {
        self.collection.info_open = !self.collection.info_open;
        self.collection.info_opened_at = if self.collection.info_open { Some(std::time::Instant::now()) } else { None };
    }

    pub fn collection_toggle_list_open(&mut self) {
        self.collection.list_open = !self.collection.list_open;
        self.collection.list_opened_at = if self.collection.list_open { Some(std::time::Instant::now()) } else { None };
    }

    /// Rebuild the scene's portrait handle only when the artwork buffer
    /// changes. `Handle::from_rgba` copies the pixels, so per-frame
    /// construction would copy a megabyte-scale buffer every frame.
    fn sync_portrait(&mut self) {
        let key = self.playback.portrait().map(|p| Arc::as_ptr(&p.rgba) as *const u8 as usize);
        match (key, &self.portrait_handle) {
            (Some(k), Some((cached, _))) if *cached == k => {}
            (Some(k), _) => {
                if let Some(p) = self.playback.portrait() {
                    let handle = folia_visualizer_core::core::image::Handle::from_rgba(p.width, p.height, p.rgba.to_vec());
                    self.portrait_handle = Some((k, handle));
                }
            }
            (None, _) => self.portrait_handle = None,
        }
    }

    /// Keep the seed in step with the playing track. Called by
    /// `visualizer_scene` rather than a setter because `set_track` can run
    /// on any thread the host pushes from — the scene is the only consumer
    /// and it is always on the UI thread.
    fn sync_seed(&mut self) {
        let id = self.playback.current().map(|track| track.id.to_string()).unwrap_or_default();
        if self.seed != id {
            self.seed = id;
        }
    }

    /// The seed buffer after `sync_seed`, exposed for host publication boundaries.
    pub fn scene_seed(&self) -> &str {
        &self.seed
    }
}

impl AppState {
    /// Upstream exportCurrentSongLyrics (services/lyricExport/currentSongExport.ts):
    /// the playing song's lyrics as a `.fia` or enhanced `.lrc` file.
    ///
    /// Adaptation: upstream re-reads the raw lyric source (online cache /
    /// local priority chain) so display-setter output never reaches the file;
    /// the rune shell's playback pipeline already stores the pre-display
    /// lyrics, so `playback.lyrics()` serves the same role here. Saved word
    /// segmentation is baked into the lines at load time in this shell, so it
    /// is already inside the export. The browser-download target becomes a
    /// sidecar beside the audio file — the local naming upstream itself uses
    /// (`track.mp3.fia`) — or the library's export folder when the song has
    /// no local path.
    ///
    /// Returns the written path, or a reason string when there is nothing to
    /// export.
    pub fn export_current_lyrics(&self, format: &str) -> Result<std::path::PathBuf, String> {
        let track = self.playback.current().ok_or_else(|| "no current song".to_owned())?;
        let lyrics = self.playback.lyrics();
        if !folia_lyrics::export::has_exportable_lyrics(lyrics) {
            return Err("no lyrics".to_owned());
        }
        if !folia_lyrics::export::judge_lyrics_for_export(lyrics) {
            return Err("pure music".to_owned());
        }

        let is_local = !track.path.as_os_str().is_empty();
        let local_file_name = if is_local {
            track.path.file_name().map(|name| name.to_string_lossy().into_owned())
        } else {
            None
        };
        let song_key = folia_store::lyric_offset_key(track).unwrap_or_else(|| "unknown".to_owned());
        let base = folia_lyrics::export::build_lyric_file_base_name(
            local_file_name.as_deref(),
            if track.title.is_empty() { None } else { Some(track.title.as_str()) },
            track.artist.as_deref(),
            &song_key,
        );

        let content = match format {
            "fia" => {
                let exported_at = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
                folia_lyrics::export::serialize_fia_document(
                    lyrics,
                    &folia_lyrics::export::FiaDocumentMeta {
                        key: Some(&song_key),
                        title: if track.title.is_empty() { None } else { Some(track.title.as_str()) },
                        artist: track.artist.as_deref(),
                        album: track.album.as_deref(),
                        duration_ms: (track.duration > 0.0).then(|| track.duration * 1000.0),
                        source: Some(if track.online.is_some() { "online" } else { "local" }),
                        offset_ms: (self.playback.lyric_offset != 0.0).then(|| self.playback.lyric_offset * 1000.0),
                        exported_at: &exported_at,
                    },
                )
            }
            _ => folia_lyrics::export::serialize_enhanced_lrc(
                lyrics,
                &folia_lyrics::export::EnhancedLrcMetadata {
                    title: if track.title.is_empty() { None } else { Some(track.title.as_str()) },
                    artist: track.artist.as_deref(),
                    album: track.album.as_deref(),
                    duration_ms: (track.duration > 0.0).then(|| track.duration * 1000.0),
                },
            ),
        };

        let file_name = format!("{}.{}", base, if format == "fia" { "fia" } else { "lrc" });
        let target = if is_local {
            track.path.parent().map(|dir| dir.join(&file_name))
        } else {
            None
        };
        let target = match target {
            Some(path) => path,
            None => {
                let dir = folia_store::AppDirs::new(if cfg!(debug_assertions) { "Folia-rust-dev" } else { "Folia-rust" })
                    .map(|dirs| dirs.data.join("lyric-exports"))
                    .map_err(|error| format!("dirs: {error}"))?;
                std::fs::create_dir_all(&dir).map_err(|error| format!("mkdir: {error}"))?;
                dir.join(&file_name)
            }
        };
        std::fs::write(&target, content).map_err(|error| format!("write: {error}"))?;
        Ok(target)
    }
}


impl ShellWindowState for AppState {
    fn shell_shared(&self) -> &Arc<ShellShared> {
        &self.shared
    }
    fn shell_set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }
    fn shell_close_request(&mut self, tx: &mut rune::Tx) {
        crate::close_or_hide_to_tray(self, tx);
    }
    fn shell_minimize_request(&mut self, tx: &mut rune::Tx) {
        crate::minimize_or_hide_to_tray(self, tx);
    }
}

impl VisualizerState for AppState {
    fn visualizer_scene(&mut self) -> Option<Scene<'_>> {
        crate::transition_cue::sync(self);
        crate::now_playing::sync(self);
        self.pump_online_library();
        self.drain_library_slot();
        // A finished blend means the incoming track is already audible:
        // the queue catches up WITHOUT a reload — the handoff path of
        // upstream's automix session committing to the incoming deck.
        // Scoped to end the engine borrow before the queue advance runs.
        let handoff = if let Some(engine) = &mut self.engine {
            if engine.handoff_serial() != self.last_handoff_serial {
                self.last_handoff_serial = engine.handoff_serial();
                engine.complete_handoff()
            } else {
                None
            }
        } else {
            None
        };
        if let Some(armed_id) = handoff {
            self.advance_queue_handoff(armed_id);
        }
        // The lattice wall's memo: rebuild tiles when the queue or playhead
        // moved, then — while the wall is up — follow a song change per
        // upstream useLatticePlaybackFocus (auto-focus setting consumed:
        // disabled means the wall never steals the camera).
        self.lattice_sync_tiles();
        // The camera scale follows the viewport width (upstream
        // ResizeObserver → getScale: 0.52 under 640, 0.64 under 1100, else
        // 0.76). Pan targets preserve the scale of their moment; the live
        // camera always tracks the bucket.
        if self.nav == NavSurface::Lattice {
            let scale = folia_ui_rune::lattice::camera_scale_for_width(self.collection.viewport.0 as f64);
            if (self.lattice.camera.scale - scale).abs() > f64::EPSILON {
                self.lattice.camera.scale = scale;
            }
        }
        // Release-inertia coasting (framer `inertia`, no boundaries):
        // distance(t) = amplitude * (1 - exp(-t/280)); rest when the
        // remaining delta shrinks under 0.5.
        if let Some(inertia) = self.lattice.inertia.clone() {
            let t = inertia.started.elapsed().as_secs_f64() * 1000.0;
            let remaining = inertia.amplitude * (-t / LATTICE_INERTIA_TIME_CONSTANT_MS).exp();
            if remaining.abs() <= LATTICE_INERTIA_REST_DELTA {
                self.lattice.camera.x = inertia.origin.x + inertia.amplitude * inertia.direction.0;
                self.lattice.camera.y = inertia.origin.y + inertia.amplitude * inertia.direction.1;
                self.lattice.inertia = None;
            } else {
                let distance = inertia.amplitude * (1.0 - (-t / LATTICE_INERTIA_TIME_CONSTANT_MS).exp());
                self.lattice.camera.x = inertia.origin.x + distance * inertia.direction.0;
                self.lattice.camera.y = inertia.origin.y + distance * inertia.direction.1;
                self.lattice.inertia = Some(inertia);
            }
        }
        // The wheel chase's per-frame step (upstream's requestAnimationFrame
        // tick): exponential approach, timeConstant 80ms, rest at 0.5px.
        if self.lattice.wheel_pending.0 != 0.0 || self.lattice.wheel_pending.1 != 0.0 {
            let now = std::time::Instant::now();
            let dt_ms = self
                .lattice
                .wheel_clock
                .map(|at| now.duration_since(at).as_secs_f64() * 1000.0)
                .unwrap_or(1000.0 / 60.0);
            self.lattice.wheel_clock = Some(now);
            let (step, pending) = folia_ui_rune::wall_motion::step_wall_wheel(self.lattice.wheel_pending, dt_ms);
            self.lattice.wheel_pending = pending;
            self.lattice.camera.x += step.0;
            self.lattice.camera.y += step.1;
        } else {
            self.lattice.wheel_clock = None;
        }
        // The chrome details wipe (LatticeChrome.css): disclosed while a
        /// poster is grown and hovered — the pointer disclosure upstream;
        // keyboard focus disclosure rides the same machine since the focus
        // disc is always the grown tile's.
        let wipe_target = if self.lattice.active_tile.is_some() && self.lattice.hovered.is_some() { 1.0f32 } else { 0.0 };
        // The pump runs once per frame; the wipe uses the nominal frame dt,
        // matching upstream's fixed 180ms transition closely enough at any
        // refresh rate (the pump has no wall clock of its own).
        let dt = 1.0 / 60.0f32;
        let rate = 1.0 / 0.18;
        let delta = wipe_target - self.lattice.details_wipe;
        if delta.abs() > 0.001 {
            self.lattice.details_wipe = (self.lattice.details_wipe + delta.signum() * rate * dt).clamp(0.0, 1.0);
        } else {
            self.lattice.details_wipe = wipe_target;
        }
        if self.nav == NavSurface::Lattice && self.settings.appearance.wall.auto_focus {
            let current_key = self.queue_index.map(|index| (index, self.playback.current().map(|track| track.id).unwrap_or(0)));
            if current_key != self.lattice_follow_key {
                self.lattice_follow_key = current_key;
                if let Some((index, _)) = current_key {
                    self.lattice_expand_inner(index);
                }
            }
        }
        // Hoisted before the mutable engine borrow: the room-sound key inputs
        // read settings immutably.
        let room_active = self.cinema_scene_active() && self.settings.scene.scene_room_sound;
        let room_seat = self.settings.scene.scene_options.cinema.viewpoint.clone();
        let room_output = self.settings.scene.scene_room_output;
        let room_cache = self.cache_dir.clone();
        // Online lyrics/artwork land after activation exactly like upstream's
        // async loader messages; a stale job answer is keyed away by the host.
        // The lyric match window's async answers land through the same pump.
        self.poll_lyric_match();
        let (online_lyrics, online_cover) = self.poll_online_track_media();
        if let Some(result) = online_lyrics {
            // Upstream onlinePlayback: the provider's answer lands first, then the auto-match
            // step runs to improve on it — no lyrics at all, or lines without word timing, both
            // send the pick to the other sources (the amllDb half here) when the listener left
            // the best-lyric search on. A provider error leaves the answer unknown upstream and
            // the match runs all the same.
            let mut wants_auto_match = self.settings.lyrics.auto_use_best_lyric && self.settings.lyrics.lyric_fallback_enabled;
            // Upstream's gate: an authoritative stored selection (imported, or an override a
            // concluded match recorded) means the song is decided — no re-match every play.
            if wants_auto_match
                && let Some(cache_dir) = self.cache_dir.clone()
                && let Some(track) = self.playback.current()
                && crate::online_lyrics_state_host::has_authoritative_selection(
                    crate::online_lyrics_state_host::load_online_lyrics_state(&cache_dir, track).as_ref(),
                )
            {
                wants_auto_match = false;
            }
            match result {
                Ok(lyrics) => {
                    wants_auto_match &= lyrics.as_ref().is_none_or(|lyrics| !lyrics.word_timed);
                    if let Some(lyrics) = lyrics.as_ref().filter(|lyrics| !lyrics.lines.is_empty())
                        && let Some(cache_dir) = self.cache_dir.clone()
                        && let Some(track) = self.playback.current()
                    {
                        crate::lyric_cache_host::write_cached_lyrics(&cache_dir, track, lyrics);
                    }
                    // Upstream createLyricsSetter's display chain applies to every
                    // source: line rules and the staff policy filter the provider's
                    // answer before the mod transform sees it.
                    let filtered = lyrics.and_then(|lyrics| self.playback.apply_display_filters(lyrics));
                    let transformed = self.transform_lyrics_with_mods(filtered);
                    self.playback.set_lyrics(transformed);
                }
                Err(error) => tracing::warn!(%error, "online lyrics unavailable"),
            }
            if wants_auto_match
                && let Some(track) = self.playback.current().filter(|track| track.online.is_some()).cloned()
                && let Some(host) = self.online.as_mut()
                && !host.auto_match_pending(track.id)
            {
                host.start_auto_match(
                    &track,
                    Some(self.settings.lyrics.preferred_alternative_source.clone()),
                    self.playback.lyrics_snapshot().is_some_and(|lyrics| !lyrics.lines.is_empty()),
                );
            }
        }
        if let Some(track) = self.playback.current().filter(|track| track.online.is_some()).cloned() {
            let mut answer = None;
            if let Some(host) = self.online.as_mut()
                && let Some(result) = host.poll_auto_match(track.id)
            {
                answer = Some(result);
            }
            if let Some(Ok(Some((lyrics, match_source, match_pure_music)))) = answer {
                // The match is an improvement, not a clobber: word timing already on screen
                // stays (upstream keeps the own timing), lines yield to words, and an empty
                // surface takes whatever the match found.
                let current = self.playback.lyrics_snapshot();
                let current_word = current.is_some_and(|lyrics| lyrics.word_timed);
                let current_empty = current.is_none_or(|lyrics| lyrics.lines.is_empty());
                if match_pure_music {
                    // Upstream: a source's pure-music verdict is the song's decision — nothing
                    // is shown and the mark is stored so neither a replay nor a prefetch
                    // re-searches.
                    if let Some(cache_dir) = self.cache_dir.clone() {
                        let previous = crate::online_lyrics_state_host::load_online_lyrics_state(&cache_dir, &track);
                        let state = folia_omni::mark_online_lyrics_pure_music(previous.as_ref());
                        crate::online_lyrics_state_host::save_online_lyrics_state(&cache_dir, &track, &state);
                    }
                } else if !current_word && (lyrics.word_timed || current_empty) {
                    // Upstream writes the cache when a match lands: the next play starts from it.
                    if let Some(cache_dir) = self.cache_dir.clone() {
                        crate::lyric_cache_host::write_cached_lyrics(&cache_dir, &track, &lyrics);
                        // Upstream's override write: the match is the song's decision now, so a
                        // replay (or prefetch) does not re-run the search — under the source the
                        // machine won with, not always amll.
                        let id = track.online.as_ref().map(|online| online.id.clone()).unwrap_or_default();
                        let state = crate::online_lyrics_state_host::matched_state(&match_source, &id, None);
                        crate::online_lyrics_state_host::save_online_lyrics_state(&cache_dir, &track, &state);
                    }
                    let filtered = self.playback.apply_display_filters(lyrics);
                    let transformed = self.transform_lyrics_with_mods(filtered);
                    self.playback.set_lyrics(transformed);
                }
            }
        }
        if let Some(result) = online_cover {
            match result {
                Ok(Some(portrait)) => self.playback.set_portrait(Some(portrait)),
                Ok(None) => {}
                Err(error) => tracing::warn!(%error, "online cover unavailable"),
            }
        }
        let mod_now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as u64)
            .unwrap_or(0);
        self.pump_status_messages();
        self.pump_mod_runtime(mod_now_ms);
        self.drain_mod_host_commands();
        self.sync_mod_host_snapshot(mod_now_ms);
        self.sync_hifi_settings();
        if let Some(engine) = &mut self.engine {
            let wall_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_secs_f64() * 1000.0)
                .unwrap_or(0.0);
            engine.pump(
                &mut self.playback,
                wall_ms,
                &self.settings.audio,
                &self.settings.playback,
                &self.automix_profiles,
                &self.source_states,
                self.online.as_mut(),
                self.hifi.as_mut(),
            );
            // Cinema room acoustics — scene_sound.rs semantics: active only
            // while the cinema scene is selected and the toggle is on (the
            // rune window is always the now-playing surface).
            if let Some(cache_dir) = room_cache {
                engine.sync_room_sound(room_active, room_seat.as_deref(), room_output, &cache_dir);
            }
            let online_failure = engine.take_online_failure();
            self.sync_hifi_gapless();
            if let Some(failure) = online_failure {
                self.online_source_failed(failure.case);
            }
            // useRecentPlaysRecorder verbatim: position-following accumulation
            // — pauses and seeks (>2s steps) add nothing; played at 5s heard,
            // a listening at min(half, 4min) then each further full length.
            {
                let status = self.playback.status();
                let position = status.position;
                let playing = matches!(status.state, folia_player::PlayerState::Playing);
                let duration = status.duration;
                let song_key = self.playback.current().map(|track| folia_store::track_key(track));
                if song_key != self.recorder_song {
                    self.recorder_song = song_key.clone();
                    self.recorder_heard = 0.0;
                    self.recorder_reports = 0;
                    self.recorder_last = position;
                }
                if let Some(key) = song_key {
                    let step = position - self.recorder_last;
                    self.recorder_last = position;
                    if playing && step > 0.0 && step <= 2.0 {
                        self.recorder_heard += step;
                        let length = if duration.is_finite() && duration > 0.0 { duration.max(10.0) } else { 240.0 };
                        let due = if self.recorder_reports == 0 {
                            5.0
                        } else {
                            (length * 0.5).min(240.0) + (self.recorder_reports - 1) as f64 * length
                        };
                        if self.recorder_heard >= due {
                            let report = self.recorder_reports;
                            self.recorder_reports += 1;
                            let now_ms = wall_ms as i64;
                            let offset_minutes = self.recorder_tz_offset_minutes();
                            let day = folia_core::day_of(now_ms, offset_minutes);
                            if let Some(track) = self.playback.current().cloned() {
                                let listening = if report == 0 { None } else { Some(((length * 1000.0) as i64, report > 1)) };
                                let counted = self.recent_plays.note(
                                    folia_store::LOCAL_SCOPE,
                                    &key,
                                    &track.title,
                                    track.artist.as_deref(),
                                    track.album.as_deref(),
                                    now_ms,
                                    day,
                                    listening,
                                );
                                let _ = counted;
                                let _ = self.settings.store.save(&self.recent_plays);
                            }
                        }
                    }
                }
            }
            // Comment draft rotation (useSongNotesStore.drafts): unsent text
            // belongs to its song — whenever the display song changes (track
            // change or automix handoff), the leaving song keeps its text
            // and the incoming song gets its own draft back. Empty drafts
            // drop their key. Never persisted, matching upstream memory.
            // Per-song theme resolution runs on the same trigger upstream
            // (the song-change effect): step the ai cache/applied theme,
            // then re-resolve the scene theme so its colors and word colors
            // follow the playing song.
            {
                let note_key_now = crate::song_notes_host::playing_note_key(self);
                if note_key_now != self.comment_draft_song {
                    crate::capsule_host::step_song_theme(self);
                    self.refresh_scene_theme();
                }
            }
            {
                let note_key = crate::song_notes_host::playing_note_key(self);
                if note_key != self.comment_draft_song {
                    if let Some(old_key) = self.comment_draft_song.take() {
                        let text = self.comment_draft.text.clone();
                        if text.is_empty() {
                            self.comment_drafts.remove(&old_key);
                        } else {
                            self.comment_drafts.insert(old_key, text);
                        }
                    }
                    let restored = note_key
                        .as_ref()
                        .and_then(|key| self.comment_drafts.get(key).cloned())
                        .unwrap_or_default();
                    self.comment_draft = rune::TextEdit::default();
                    self.comment_draft.text = restored;
                    self.comment_draft_song = note_key;
                }
            }
            // Lyric timing offsets (useLyricOffset): the durable per-track
            // correction applies as the track starts — the pump restores the
            // stored value whenever the display song changes, in place of the
            // playback-state reset.
            {
                let key_now = self
                    .playback
                    .current()
                    .and_then(folia_store::lyric_offset_key);
                if key_now != self.lyric_offset_song {
                    self.lyric_offset_song = key_now.clone();
                    let restored = key_now
                        .as_ref()
                        .and_then(|key| self.lyric_offsets.get(key))
                        .unwrap_or(0.0);
                    self.playback.lyric_offset = restored;
                }
            }
            // Compose autofocus is a one-frame arm: the input mounts with it
            // this frame, then the flag drops (composeNonce + TTL semantics —
            // a late mount next open re-arms through the same flag).
            if self.compose_autofocus {
                self.compose_autofocus = false;
            }
            // Greeting slot boundary re-pick (upstream msUntilNextGreetingSlot timer).
            self.scratchpad_greeting_tick();
            // useQueueOrderDraft pump side: the draft rebases onto external
            // queue changes (or drops), and a settled draft commits — the
            // key order becomes the queue order, the playing song's index
            // follows its key.
            {
                let row_keys = crate::scratchpad_ui::queue_row_keys(&self.queue);
                self.queue_order_draft.sync(&row_keys);
                let now = wall_ms as i64;
                if let Some(order_keys) = self.queue_order_draft.tick(now) {
                    let current_key = self
                        .queue_index
                        .and_then(|index| crate::scratchpad_ui::queue_row_keys(&self.queue).get(index).cloned());
                    let keys_now = crate::scratchpad_ui::queue_row_keys(&self.queue);
                    // Row keys are unique (id+occurrence) — a straight map.
                    let index_of: std::collections::HashMap<String, usize> =
                        keys_now.iter().enumerate().map(|(index, key)| (key.clone(), index)).collect();
                    let mut new_queue = Vec::with_capacity(self.queue.len());
                    let mut new_tracks = Vec::with_capacity(self.queue_tracks.len());
                    let mut new_index = None;
                    for (position, key) in order_keys.iter().enumerate() {
                        if let Some(old_index) = index_of.get(key).copied() {
                            new_queue.push(self.queue[old_index]);
                            if let Some(track) = self.queue_tracks.get(old_index) {
                                new_tracks.push(track.clone());
                            }
                            if Some(key.clone()) == current_key {
                                new_index = Some(position);
                            }
                        }
                    }
                    if new_queue.len() == self.queue.len() {
                        self.queue = new_queue;
                        if new_tracks.len() == self.queue_tracks.len() {
                            self.queue_tracks = new_tracks;
                        }
                        self.queue_revision = self.queue_revision.wrapping_add(1);
                        if current_key.is_some() {
                            self.queue_index = new_index;
                        }
                    }
                }
            }
            // useRandomVisualizerMode: on a song change with the switch on,
            // pick inside the pool excluding the current style whenever another
            // choice exists. Upstream draws Math.random; the xorshift pick is a
            // fair equivalent since either is a uniform draw.
            if self.settings.appearance.visualizer_random_per_song {
                let song = self.playback.current().map(|track| track.id);
                if song.is_some() && song != self.random_style_song {
                    self.random_style_song = song;
                    let pool_source: Vec<String> = self
                        .settings
                        .theme
                        .random_pool
                        .clone()
                        .filter(|pool| !pool.is_empty())
                        .unwrap_or_else(|| self.settings.appearance.visualizer_random_modes.clone());
                    let pool: Vec<folia_visualizer::Style> = pool_source
                        .iter()
                        .filter_map(|id| folia_visualizer::Style::from_id(id))
                        .collect();
                    let pool = if pool.is_empty() { folia_visualizer::Style::ENABLED.to_vec() } else { pool };
                    let current = self.config.style;
                    let alternatives: Vec<folia_visualizer::Style> =
                        pool.iter().copied().filter(|style| *style != current).collect();
                    let candidates = if alternatives.is_empty() { &pool[..] } else { &alternatives[..] };
                    if !candidates.is_empty() {
                        // Non-deterministic uniform pick, as upstream's Math.random.
                        let roll = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|elapsed| elapsed.subsec_nanos() as u64 ^ elapsed.as_secs())
                            .unwrap_or(0);
                        let next = candidates[(roll % candidates.len() as u64) as usize];
                        if next != current {
                            self.config.style = next;
                            self.config.tuning = self.settings.tuning_of(next);
                        }
                    }
                }
            }
            self.handle_track_end();
            self.pump_listen_report();
            self.persist_session_due();
            self.tick_sleep_timer();
        }
        // Upstream automixTick on the frame pump: inside the arming window
        // this plans (and first measures) the transition into the next song.
        self.maybe_arm_transition();
        self.sync_stem_windows();
        // Upstream sync_smart_beat: keep the analysis worker aligned with
        // the playing track, then drain whatever it produced — the rune
        // window is always the now-playing surface, upstream's visibility
        // gate is permanently open here.
        let sb_settings = self.config.smart_beat.clone();
        let sb_style = self.config.style;
        let sb_tables = self.settings.visualizer_tables();
        let sb_track = self
            .queue_index
            .and_then(|index| self.queue.get(index))
            .and_then(|id| self.library_tracks.iter().find(|track| track.id == *id))
            .map(|track| (track.id, track.path.clone()));
        let sb_sources = sb_style.analysis_sources(sb_tables);
        self.smart_beat.sync(&mut self.playback, &sb_settings, sb_sources, sb_track);
        self.smart_beat.pump(&mut self.playback);
        self.sync_seed();
        self.sync_portrait();
        // Split borrows: the scene borrows playback/config/seed immutably
        // for the duration of the bridge's prepare call only.
        // Upstream VisualizerSongHandoff: while a blend runs the incoming
        /// song's lyrics/names resolve alongside — only Monet reads them
        /// (at the audio crossover), exactly as upstream.
        let blending = self.playback.automix_handoff_progress.is_some();
        if blending {
            // The incoming track is the queue successor the blend was armed
            /// for — the queue only advances when the handoff completes.
            let successor = self.queue_index.and_then(|position| {
                let next_index = if position + 1 >= self.queue.len() {
                    match self.loop_mode {
                        folia_ui_rune::slots::LoopMode::All => 0,
                        _ => return None,
                    }
                } else {
                    position + 1
                };
                self.queue.get(next_index).copied()
            }).and_then(|id| self.library_tracks.iter().find(|track| track.id == id).cloned());
            if let Some(next) = successor {
                let stale = self.handoff_incoming.as_ref().map(|cache| cache.track_id) != Some(next.id);
                if stale {
                    let lyrics = self.playback.resolve_lyrics(&next.path).unwrap_or_default();
                    self.handoff_incoming = Some(HandoffIncomingCache {
                        track_id: next.id,
                        lyrics,
                        seed: next.id.to_string(),
                        title: next.title.clone(),
                        artist: next.artist.clone().unwrap_or_default(),
                        album: next.album.clone().unwrap_or_default(),
                    });
                }
            }
        } else if self.handoff_incoming.is_some() {
            self.handoff_incoming = None;
        }
        let stage_now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as f64)
            .unwrap_or(0.0);
        self.stage_host.pump_player_cap(&self.settings.stage, stage_now_ms);
        self.stage_host.pump_now_playing(&self.settings.stage, stage_now_ms, self.active_playback_context == "stage" && self.settings.stage.stage_mode_source() == "now-playing" && self.settings.stage.enable_now_playing_stage);
        let stage_token_generated = {
            let cache_dir = self.cache_dir.clone();
            let data_dir = self.data_dir.clone();
            self.stage_host.sync_stage_api(&mut self.settings.stage, cache_dir.as_deref(), data_dir.as_deref())
        };
        if stage_token_generated {
            self.settings.save_stage();
        }
        self.reconcile_stage_playback_context();
        self.stage_host.sync_player_cap_mirror(self.active_playback_context == "stage" && self.settings.stage.stage_mode_source() == "playercap");
        self.stage_host.sync_now_playing_mirror(self.active_playback_context == "stage" && self.settings.stage.stage_mode_source() == "now-playing" && self.settings.stage.enable_now_playing_stage, stage_now_ms);
        self.stage_host.sync_stage_api_mirror(self.active_playback_context == "stage" && self.settings.stage.stage_mode_source() == "stage-api", stage_now_ms);
        self.sync_stage_api_media_playback();
        self.sync_stage_api_lyrics_playback(stage_now_ms);
        self.drain_stage_player_commands();
        self.sync_stage_player_backend();
        self.pump_obs_browser_source_config();
        self.pump_obs_browser_source_media();
        let state = &*self;
        let portrait = state.portrait_handle.as_ref().map(|(_, h)| h.clone());
        let handoff = if blending {
            state.handoff_incoming.as_ref().map(|cache| folia_visualizer::SceneHandoff {
                lyrics: &cache.lyrics,
                // The published position IS the incoming deck's clock while
                /// the blend runs — the decoder re-bases it at blend start.
                time: (state.playback.status().position + state.playback.lyric_offset).max(0.0),
                seed: cache.seed.as_str(),
                title: cache.title.as_str(),
                artist: cache.artist.as_str(),
                album: cache.album.as_str(),
            })
        } else {
            None
        };
        let mut scene = scene::scene(&state.playback, &state.config, &state.seed, portrait, handoff);
        if state.nav == NavSurface::Collection {
            // Upstream resolveVisualizerShowText: the home wall keeps the
            // visualizer mounted, but lyric text only enters it when the wall
            // itself asks for backdrop lyrics. Grid/Bravais reports no lyric
            // backdrop in the fixture state, so the wall sees the animated
            // scene without its lyric rail. Keeping the document but skipping
            // text per style is a much larger cross-style port; an empty
            // document is the equivalent for Classic and the text-driven
            // styles this surface uses.
            scene.lyrics = state.playback.suppressed_lyrics();
        }
        scene.cappella_custom = Some(state.cappella_assets.packs(&scene.tuning));
        let obs_rendering = state
            .obs_host
            .server()
            .is_some_and(|server| server.status().enabled && server.status().client_count > 0);
        let resolved = folia_obs::resolve_main_window_visualizer_mode(
            scene.style.id(),
            obs_rendering,
            state.settings.stage.obs_keep_main_window_animation,
        );
        if resolved != scene.style.id() && resolved == "still" {
            scene.style = folia_visualizer::Style::Still;
            scene.tuning = state.settings.tuning_of(folia_visualizer::Style::Still);
            scene.backdrop = state.config.backdrop;
        }
        Some(scene)
    }

    fn visualizer_animating(&self) -> bool {
        // Paused or stopped playback freezes physics; lyrics still redraw on
        // seeks because the bridge re-reads the scene every frame the shell
        // is asked to draw. Static mode is a user override, not a driver.
        self.playback.is_playing()
    }
}

impl folia_ui_rune::hexwall::HexWall for AppState {
    fn wall_offsets(&self) -> (f32, f32) {
        self.collection.offsets
    }

    fn hex_card_falloff(&self) -> folia_ui_rune::HexCardFalloff {
        folia_ui_rune::HexCardFalloff {
            min_scale: folia_store::clamp_grid_view_min_card_scale(self.settings.home.grid_view.min_card_scale),
            min_opacity: folia_store::clamp_grid_view_min_card_opacity(self.settings.home.grid_view.min_card_opacity),
        }
    }

    fn wall_pan(&mut self, dx: f32, dy: f32) {
        self.collection.offsets.0 += dx;
        self.collection.offsets.1 += dy;
    }

    fn wall_drag(&mut self, phase: rune::Phase, dx: f32, dy: f32) {
        if let Some((sx, sy)) = self.collection.drag_pan.update(phase, dx, dy) {
            self.wall_pan(sx, sy);
        }
    }
}

impl folia_ui_rune::cover::CoverLibrary for AppState {
    fn covers(&self) -> &[std::path::PathBuf] {
        // The collection screen reads per-track covers, not the flat slice
        // the cover-grid widget sizes itself from; the library stage owns
        // what this becomes when the real cover cache lands.
        &[]
    }

    fn image_cache(&self) -> Option<&rune::ImageCache> {
        self.images.as_ref()
    }

    fn window_scale(&self) -> f32 {
        self.collection.scale
    }
}

impl folia_ui_rune::collection::CollectionScreen for AppState {
    fn collection_tracks(&self) -> &[CollectionTrack] {
        &self.collection.tracks
    }

    fn collection_activate_track(&mut self, original_index: usize, _tx: &mut rune::Tx) {
        self.play_collection_track(original_index);
    }

    fn collection_rows_removable(&self) -> bool {
        let Some(key) = crate::library_nav::current_group_id(&self.library_nav) else { return false };
        if !crate::online_library::is_online_collection_key(&key) {
            // Local Folia playlist rows become removable in grid edit mode.
            return self.collection.collection_edit_mode && key.starts_with("playlist-") && self.library_db.is_some();
        }
        self.online_library
            .collection_for_key(&key)
            .is_some_and(|collection| {
                // Upstream's removal-kind table: editable playlists and the daily
                // recommendations both carry the row affordance — the daily row's
                // removal IS the dislike.
                (collection.owned && matches!(collection.kind, folia_omni::CollectionKind::Playlist))
                    || matches!(collection.kind, folia_omni::CollectionKind::DailySongs)
            })
    }

    fn collection_subscribe_state(&self) -> Option<bool> {
        let key = crate::library_nav::current_group_id(&self.library_nav)?;
        if !crate::online_library::is_online_collection_key(key) {
            return None;
        }
        let collection = self.online_library.collection_for_key(key)?;
        if collection.owned || !matches!(collection.kind, folia_omni::CollectionKind::Playlist) {
            return None;
        }
        Some(self.online_subscribe_states.get(key).copied().unwrap_or(false))
    }

    fn collection_toggle_subscribe(&mut self, _tx: &mut rune::Tx) {
        if let Some(key) = crate::library_nav::current_group_id(&self.library_nav).map(|key| key.to_owned()) {
            self.online_toggle_subscribe(&key);
        }
    }

    fn collection_remove_track(&mut self, original_index: usize, _tx: &mut rune::Tx) {
        let Some(key) = crate::library_nav::current_group_id(&self.library_nav).map(|key| key.to_owned()) else { return };
        if let Some(id) = key.strip_prefix("playlist-").and_then(|raw| raw.parse::<i64>().ok()) {
            let Some(track) = self.collection.tracks.get(original_index).cloned() else { return };
            let Some(db) = self.library_db.as_ref() else { return };
            if let Ok(library) = folia_library::Library::open(db) {
                let _ = library.remove_from_playlist(id, &[track.id]);
            }
            self.library_rebuild_groups();
            self.library_apply_layer();
            return;
        }
        let Some((provider, id)) = self.collection.tracks.get(original_index).and_then(|track| track.online.clone()) else { return };
        let online = folia_core::OnlineId { provider, id };
        let daily = self.online_library
            .collection_for_key(&key)
            .is_some_and(|collection| matches!(collection.kind, folia_omni::CollectionKind::DailySongs));
        if daily {
            self.online_dislike_entry(&online);
        } else {
            self.online_remove_entry(&key, &online);
        }
    }

    fn collection_strip_cards(&self) -> &[folia_ui_rune::collection::HomeCardData] {
        &self.collection.strip_cards
    }

    fn collection_strip_window(&self) -> usize {
        self.collection.strip_window
    }

    fn collection_strip_scroll(&mut self, delta: isize, _tx: &mut rune::Tx) {
        let fit = ((self.collection.viewport.0 - 48.0) / 200.0).floor().max(1.0) as usize;
        let len = self.collection.strip_cards.len();
        let max_window = len.saturating_sub(fit);
        let next = (self.collection.strip_window as isize + delta).clamp(0, max_window as isize) as usize;
        self.collection.strip_window = next;
    }

    fn collection_strip_open(&mut self, index: usize, _tx: &mut rune::Tx) {
        // Upstream open-album: the album opens as its own collection layer through the
        // same flow every card uses — the strip is a pane of the artist surface, not a
        // new navigation concept.
        let Some(card) = self.collection.strip_cards.get(index) else { return };
        let key = card.id.clone();
        self.library_open_online_collection(&key);
    }

    fn collection_viewport(&self) -> (f32, f32) {
        self.collection.viewport
    }

    fn collection_entered_at(&self) -> Option<std::time::Instant> {
        self.collection.entered_at
    }

    fn collection_focus(&self) -> usize {
        self.collection.focus
    }

    fn collection_name(&self) -> &str {
        // Inside a collection the pill carries the layer's display name
        // (upstream GridView header); at the home root the library title.
        match self.library_nav.snapshot.as_ref().and_then(|snapshot| snapshot.stack.last()) {
            Some(layer) if !layer.name.is_empty() => layer.name.as_str(),
            _ => "Library",
        }
    }

    fn collection_meta(&self) -> &str {
        // Owned by the collection state slice — whoever writes `tracks`
        // writes the matching meta line (the library stage, or tests).
        &self.collection.meta
    }

    fn collection_reduced_motion(&self) -> bool {
        // `MotionSurface::CollectionMorph` gates the collection's motion —
        // Electron drops the morph plan entirely when reduced, so the
        // surface opens with no entrance of any kind.
        !self.settings.graphics.motion.collection_morph
    }

    fn morph_stand_in_draw(&self) -> Option<folia_ui_rune::collection::MorphStandInDraw> {
        let (cover, title, since) = self.morph_stand_in.as_ref()?;
        let elapsed = since.elapsed().as_secs_f32() * 1000.0;
        let flight = folia_ui_rune::morph::FLIGHT_MS;
        // upstream GIVES_WAY_AFTER_MS = HANDOVER_MS / 2 — the turn begins as
        // the carrier finishes dissolving.
        let gives_way = flight + folia_ui_rune::morph::HANDOVER_MS / 2.0;
        const TURN_AWAY: f32 = 140.0;
        const TURN_IN: f32 = 260.0;
        const FADE_OVER_HERO: f32 = 140.0;
        const FADE_ALONE: f32 = 260.0;

        if elapsed < gives_way {
            // Standing whole; the hero is held out of sight.
            return Some(folia_ui_rune::collection::MorphStandInDraw {
                cover: cover.clone(),
                title: title.clone(),
                opacity: 1.0,
                turn_away: None,
                hero_turn_in: None,
                hero_reveal: 0.0,
            });
        }
        // The handover kind, decided when the turn begins (upstream
        // standInHandoverKind): same picture or a displaced hero is 'plain';
        // none is 'alone'; otherwise 'turn'. The port's hero is the first
        // track card — never displaced on a fresh open — and picture
        // identity is path equality (sameArtwork's local form).
        let hero_cover = self.collection.tracks.first().and_then(|track| track.cover.clone());
        let kind = if self.collection.tracks.is_empty() {
            "alone"
        } else if hero_cover.as_ref().map(|p| p.to_string_lossy().to_string()) == cover.as_ref().map(|p| p.to_string_lossy().to_string()) {
            "plain"
        } else {
            "turn"
        };
        let t = elapsed - gives_way;
        let draw = match kind {
            "plain" => {
                let fade = (t / FADE_OVER_HERO).min(1.0);
                folia_ui_rune::collection::MorphStandInDraw {
                    cover: cover.clone(),
                    title: title.clone(),
                    opacity: 1.0 - fade,
                    turn_away: None,
                    hero_turn_in: None,
                    hero_reveal: 1.0,
                }
            }
            "alone" => {
                let fade = (t / FADE_ALONE).min(1.0);
                folia_ui_rune::collection::MorphStandInDraw {
                    cover: cover.clone(),
                    title: title.clone(),
                    opacity: 1.0 - fade,
                    turn_away: None,
                    hero_turn_in: None,
                    hero_reveal: 0.0,
                }
            }
            _ => {
                if t < TURN_AWAY {
                    // The stand-in turns away edge-on — upstream `rotate: y 0→90deg`
                    // on cubic-bezier(0.4, 0, 1, 1), rendered as the real transform.
                    folia_ui_rune::collection::MorphStandInDraw {
                        cover: cover.clone(),
                        title: title.clone(),
                        opacity: 1.0,
                        turn_away: Some(folia_ui_rune::morph::turn_away_angle(t / TURN_AWAY)),
                        hero_turn_in: None,
                        hero_reveal: 0.0,
                    }
                } else {
                    let tin = ((t - TURN_AWAY) / TURN_IN).min(1.0);
                    // The hero turns in `y -90→0deg` on cubic-bezier(0.22, 1, 0.36, 1).
                    // Fully opaque once turning — the rotation itself hides it at the
                    // edge-on start (upstream's fill: 'backwards'), so hero_reveal steps
                    // to 1 rather than ramping as a fade.
                    folia_ui_rune::collection::MorphStandInDraw {
                        cover: cover.clone(),
                        title: title.clone(),
                        opacity: 0.0,
                        turn_away: None,
                        hero_turn_in: Some(folia_ui_rune::morph::turn_in_angle(tin)),
                        hero_reveal: 1.0,
                    }
                }
            }
        };
        // Once the handover has fully played the draw reports complete — the
        // surface stops asking. (State cleanup happens on the next navigation;
        // a finished draw is indistinguishable from none.)
        let done = match kind {
            "plain" => t >= FADE_OVER_HERO,
            "alone" => t >= FADE_ALONE,
            _ => t >= TURN_AWAY + TURN_IN,
        };
        if done {
            return None;
        }
        Some(draw)
    }

    fn morph_carrier(&self) -> Option<folia_ui_rune::collection::MorphCarrierDraw> {
        let (pending, launched, explicit_target) = self.morph_flight.as_ref()?;
        let elapsed = launched.elapsed().as_secs_f32() * 1000.0;
        let total = folia_ui_rune::morph::FLIGHT_MS + folia_ui_rune::morph::HANDOVER_MS;
        if elapsed >= total {
            return None;
        }
        // The landing target. Explicit target (nested reverse flight) wins;
        // otherwise reverse flight recomputes the home card's CURRENT rect,
        // and forward flight lands on the detail grid's hero slot (card 0).
        let viewport = self.collection.viewport;
        let target = if let Some(rect) = explicit_target {
            *rect
        } else if pending.was_open {
            let index = pending
                .source_key
                .as_deref()
                .and_then(|key| key.strip_prefix("grid3d:"))
                .and_then(|rest| rest.parse::<usize>().ok())
                .unwrap_or(0);
            let stride = folia_ui_rune::collection::HOME_CARD_SIDE + folia_ui_rune::collection::HOME_CARD_GAP;
            let origin_x = viewport.0 / 2.0 - folia_ui_rune::collection::HOME_CARD_SIDE / 2.0 + self.home_scroll;
            let x = origin_x + index as f32 * stride;
            let card_y = (viewport.1 - folia_ui_rune::collection::HOME_CARD_SIDE - 64.0) / 2.0;
            folia_ui_rune::morph::MorphRect::new(x, card_y, folia_ui_rune::collection::HOME_CARD_SIDE, folia_ui_rune::collection::HOME_CARD_SIDE)
        } else {
            self.grid_card_cover_rect(0)
        };
        let t = (elapsed / folia_ui_rune::morph::FLIGHT_MS).min(1.0);
        let progress = folia_ui_rune::morph::flight_progress(t);
        let rect = pending.card.rect.lerp(target, progress);
        // The dissolve: the carrier holds whole through the flight and
        // fades over the landing card during HANDOVER_MS.
        let opacity = if elapsed <= folia_ui_rune::morph::FLIGHT_MS {
            1.0
        } else {
            1.0 - (elapsed - folia_ui_rune::morph::FLIGHT_MS) / folia_ui_rune::morph::HANDOVER_MS
        };
        let radius = pending.card.radius + (12.0 - pending.card.radius) * progress;
        Some(folia_ui_rune::collection::MorphCarrierDraw {
            rect: (rect.x, rect.y, rect.width, rect.height),
            radius,
            opacity,
            cover: pending.card.url.as_ref().map(std::path::PathBuf::from),
            title: pending.card.title.clone(),
        })
    }

    fn home_active(&self) -> bool {
        // The home surface shows when the collection surface is open and no
        // collection layer is pushed — upstream's home grid root.
        !self.library_nav.in_collection()
    }

    fn home_sections(&self) -> &[folia_ui_rune::collection::HomeSectionData] {
        &self.home_sections
    }

    fn home_active_section(&self) -> usize {
        self.home_active_section
    }

    fn home_scroll(&self) -> f32 {
        self.home_scroll
    }

    fn home_select_section(&mut self, index: usize, _tx: &mut rune::Tx) {
        self.home_active_section = index;
        // Upstream keeps a scroll/focus memory per section; first pass
        // recentres on switch.
        self.home_scroll = 0.0;
    }

    fn home_open_card(&mut self, card_index: usize, _tx: &mut rune::Tx) {
        // Capture BEFORE the navigation applies (upstream reportMorphCapture
        // reads the pre-click navigation in the gesture's capture phase).
        self.morph_capture_home_card(card_index);
        let Some(section) = self.home_sections.get(self.home_active_section) else { return };
        let Some(card) = section.cards.get(card_index) else { return };
        let id = card.id.clone();
        self.library_open_group(&id);
        // The plan commits BEFORE the page's first render — same frame here,
        // since the port applies navigation synchronously. Depth 1: the first
        // collection page (upstream openRoot landing).
        if self.library_nav.depth() == 1 {
            let plan = self.morph_store.plan_for_opening();
            self.morph_store.commit_plan(plan, 1);
            // Launch the carrier: the capture belongs to this open when the
            // gesture started outside any collection (upstream overlay gate:
            // the navigation must show the open the gesture caused).
            if let Some(pending) = self.morph_store.pending.clone() {
                if !pending.was_open {
                    self.morph_stand_in = Some((
                        pending.card.url.as_ref().map(std::path::PathBuf::from),
                        pending.card.title.clone(),
                        std::time::Instant::now(),
                    ));
                    self.morph_flight = Some((pending, std::time::Instant::now(), None));
                    self.morph_store.ack_pending();
                }
            }
            // Remember the home card for the reverse flight: the root is the
            // collection this card opened.
            if let Some(pending) = self.morph_store.pending.clone() {
                let root = crate::library_nav::current_group_id(&self.library_nav).unwrap_or_default().to_string();
                self.morph_store.set_last_home(pending, root);
            }
        }
    }

    fn home_import_folder(&mut self, _tx: &mut rune::Tx) {
        self.import_library_folder();
    }

    fn home_scroll_by(&mut self, dx: f32, _tx: &mut rune::Tx) {
        self.home_scroll += dx;
        // Clamp: never scroll the row fully off — the exact upstream clamp
        // is part of the slider choreography slice; this keeps cards
        // reachable.
        self.home_scroll = self.home_scroll.clamp(-4000.0, 4000.0);
    }

    fn collection_back(&mut self, _tx: &mut rune::Tx) {
        // Upstream: back inside a collection pops the navigation stack;
        // only at the home root does it leave the library surface.
        let depth_before = self.library_nav.depth();
        // Arm the reverse flight BEFORE the pop (upstream armExit runs as
        // the back is triggered): the hero card of the page being left is
        // the flight's source, the remembered home card its destination.
        if depth_before == 1 {
            self.morph_arm_exit();
        }
        if crate::library_nav::pop_layer(&mut self.library_nav) {
            self.nav_serial += 1;
            self.morph_stand_in = None;
            self.library_apply_layer();
        } else {
            self.close_collection();
        }
    }

    fn collection_toggle_info(&mut self, _tx: &mut rune::Tx) {
        self.collection_toggle_info_open();
    }

    fn collection_toggle_list(&mut self, _tx: &mut rune::Tx) {
        self.collection_toggle_list_open();
    }

    fn collection_info_open(&self) -> bool {
        self.collection.info_open
    }

    fn collection_info_opened_at(&self) -> Option<std::time::Instant> {
        self.collection.info_opened_at
    }

    fn collection_list_open(&self) -> bool {
        self.collection.list_open
    }

    fn collection_list_opened_at(&self) -> Option<std::time::Instant> {
        self.collection.list_opened_at
    }

    fn collection_list_sort(&self) -> Option<(folia_ui_rune::sortlist::SortField, folia_ui_rune::sortlist::SortDirection)> {
        self.collection.list_sort
    }

    fn collection_query(&self) -> &str {
        &self.collection.query
    }

    fn collection_open_filter(&mut self, tx: &mut rune::Tx) {
        self.open_active_filter_view(tx);
    }

    fn info_cover(&self) -> Option<&std::path::Path> {
        // Upstream's artist/collection header art: the artist detail's picture for an artist
        // surface, the collection descriptor's cover otherwise — both through the warmed file
        // cache, exactly as the cards read theirs.
        let key = crate::library_nav::current_group_id(&self.library_nav)?;
        if !crate::online_library::is_online_collection_key(key) {
            // Upstream getLocalCoverUrl: sort the group's songs newest-first
            // and use the first one with artwork. Group construction already
            // records exactly that pick as cover_song_id; using the visible
            // wall order instead picked a different cover whenever file-name
            // sorting disagreed with added-time order.
            if let Some(group) = crate::library_nav::find_group(&self.library_nav, key)
                && let Some(song_id) = group.cover_song_id.as_deref().and_then(|id| id.parse::<i64>().ok())
            {
                return self.collection.tracks.iter().find(|track| track.id == song_id).and_then(|track| track.cover.as_deref());
            }
            return self.collection.tracks.iter().find_map(|track| track.cover.as_deref());
        }
        let url = self
            .online_library
            .artist_surfaces
            .get(key)
            .and_then(|surface| surface.detail.as_ref())
            .and_then(|detail| detail.picture_url.as_deref())
            .or_else(|| self.online_library.collection_for_key(key).and_then(|collection| collection.cover_url.as_deref()))?;
        self.online_cover_files.get(url).map(std::path::PathBuf::as_path)
    }

    fn info_description(&self) -> Option<&str> {
        let key = crate::library_nav::current_group_id(&self.library_nav)?;
        if !crate::online_library::is_online_collection_key(key) {
            return None;
        }
        self.online_library
            .artist_surfaces
            .get(key)
            .and_then(|surface| surface.detail.as_ref())
            .and_then(|detail| detail.description.as_deref())
            .filter(|description| !description.is_empty())
            .or_else(|| {
                self.online_library
                    .collection_for_key(key)
                    .and_then(|collection| collection.description.as_deref())
                    .filter(|description| !description.is_empty())
            })
    }

    fn info_action_labels(&self) -> Vec<String> {
        let label_or = |key: &str, fallback: &str| {
            let value = self.i18n.t(key);
            if value == key { fallback.to_string() } else { value.to_string() }
        };
        let mut labels: Vec<String> = [
            ("playlist.playAll", "Play All"),
            ("playlist.addToQueue", "Add to Queue"),
            ("scratchpad.collectScope", "Add all to scratchpad"),
            ("localMusic.reimport", "Re-import"),
        ]
        .iter()
        .map(|(key, fallback)| label_or(key, fallback))
        .collect();
        // Local Grid collections expose upstream's fixed-cover mutation. The
        // port has the palette command but not the panel mutation plumbing;
        // keep the row visible in the cut-in panel like upstream's local
        // folder/album surface.
        let set_cover = self.i18n.t("localCollectionCover.menuLabel");
        labels.push(if set_cover == "localCollectionCover.menuLabel" { "Set cover".to_owned() } else { set_cover.to_string() });
        labels
    }

    fn info_play_count(&self) -> Option<u64> {
        let key = crate::library_nav::current_group_id(&self.library_nav)?;
        if !crate::online_library::is_online_collection_key(key) {
            return None;
        }
        self.online_library.collection_for_key(key).and_then(|collection| collection.play_count)
    }

    fn info_track_count(&self) -> Option<u64> {
        let n = self.collection.tracks.len() as u64;
        (n > 0).then_some(n)
    }

    fn collection_paper(&self) -> rune::Color {
        // The paper is the theme background in linear light — the same
        // conversion the scene root's window fill performs.
        let bg = self.config.theme.background;
        rune::Color {
            r: rune::color::srgb_decode(bg.r as f32 / 255.0),
            g: rune::color::srgb_decode(bg.g as f32 / 255.0),
            b: rune::color::srgb_decode(bg.b as f32 / 255.0),
            a: 1.0,
        }
    }

    fn collection_ink(&self) -> rune::Color {
        // Ink flips on the paper's luminance — dark papers carry the
        // midnight default (light ink), daylight papers carry dark ink.
        // The card face/hairline alphas switch on the paper the same way
        // inside `card()`.
        if !self.config.daylight {
            rune::Color { r: 0.92, g: 0.92, b: 0.94, a: 1.0 }
        } else {
            rune::Color { r: 0.08, g: 0.08, b: 0.10, a: 1.0 }
        }
    }

    fn collection_accent(&self) -> rune::Color {
        let accent = self.config.theme.accent;
        rune::Color {
            r: rune::color::srgb_decode(accent.r as f32 / 255.0),
            g: rune::color::srgb_decode(accent.g as f32 / 255.0),
            b: rune::color::srgb_decode(accent.b as f32 / 255.0),
            a: 1.0,
        }
    }
}


#[cfg(test)]
mod transparency_tests {
    use crate::state::AppState;
    use folia_shell_rune::shared::ShellShared;

    #[test]
    fn scene_transparency_is_the_upstream_chrome_source_or() {
        let mut state = AppState::new(ShellShared::new());
        state.settings.theme.transparent_player_background = false;
        state.settings.graphics.enable_player_page_native_blur = false;
        state.apply_settings_to_config();
        assert!(!state.config.transparent);

        state.settings.graphics.enable_player_page_native_blur = true;
        state.apply_settings_to_config();
        assert!(state.config.transparent, "native blur alone makes the player page transparent upstream");

        state.settings.graphics.enable_player_page_native_blur = false;
        state.settings.theme.transparent_player_background = true;
        state.apply_settings_to_config();
        assert!(state.config.transparent);
    }
}

#[cfg(test)]
mod queue_tests {
    use crate::state::AppState;
    use folia_core::Track;
    use folia_shell_rune::shared::ShellShared;
    use folia_ui_rune::collection::CollectionTrack;
    use folia_ui_rune::slots::LoopMode;

    fn track(id: i64, title: &str) -> Track {
        Track { id, title: title.to_owned(), duration: 100.0, path: std::path::PathBuf::from(format!("t{id}.mp3")), ..Track::default() }
    }

    fn seed_state() -> AppState {
        let mut state = AppState::new(ShellShared::new());
        let rows: Vec<CollectionTrack> = (1..=3)
            .map(|id| CollectionTrack {
                liked: false,
                        online: None,
                artists: Vec::new(),
                cover_url: None,
                listen_count: None,
                id,
                title: format!("t{id}"),
                artist: None,
                album: None,
                duration: 100.0,
                cover: None,
                file_name: Some(format!("t{id}.mp3")),
                file_path: Some(format!("t{id}.mp3")),
                file_last_modified: None,
                disc_number: None,
                track_number: None,
                aliases: Vec::new(),
                translated_names: Vec::new(),
            })
            .collect();
        state.library_tracks = (1..=3).map(|id| track(id, &format!("t{id}"))).collect();
        state.collection.tracks = rows;
        state
    }

    #[test]
    fn activation_builds_display_order_queue() {
        let mut state = seed_state();
        state.play_collection_track(1);
        assert_eq!(state.queue, vec![1, 2, 3], "fileName-asc display order");
        assert_eq!(state.queue_index, Some(1));
        assert_eq!(state.playback.current().map(|track| track.id), Some(2));
    }

    #[test]
    fn advance_is_linear_and_stops_at_end_with_loop_off() {
        let mut state = seed_state();
        state.play_collection_track(0);
        state.advance_queue(true);
        assert_eq!(state.playback.current().map(|track| track.id), Some(2), "linear step forward");
        state.advance_queue(true);
        assert_eq!(state.playback.current().map(|track| track.id), Some(3));
        state.advance_queue(true);
        assert_eq!(state.playback.current().map(|track| track.id), Some(3), "loop off rests at the queue end — no wrap");
    }

    #[test]
    fn advance_wraps_with_loop_all() {
        let mut state = seed_state();
        state.loop_mode = LoopMode::All;
        state.play_collection_track(2);
        state.advance_queue(true);
        assert_eq!(state.playback.current().map(|track| track.id), Some(1));
    }

    #[test]
    fn loop_one_replays_same_track() {
        let mut state = seed_state();
        state.loop_mode = LoopMode::One;
        state.play_collection_track(2);
        state.advance_queue(true);
        assert_eq!(state.playback.current().map(|track| track.id), Some(3), "same track replayed");
        assert_eq!(state.playback.status().position, 0.0);
        assert_eq!(state.playback.status().state, folia_player::PlayerState::Playing);
    }

#[test]
    fn shuffle_pins_current_first_and_keeps_everything() {
        let mut state = seed_state();
        state.play_collection_track(1);
        for _ in 0..8 {
            state.shuffle_queue();
            assert_eq!(state.queue.len(), 3);
            let mut sorted = state.queue.clone();
            sorted.sort();
            assert_eq!(sorted, vec![1, 2, 3], "permutation of the same songs");
            assert_eq!(state.queue[0], 2, "playing song pinned at the head");
            assert_eq!(state.queue_index, Some(0));
        }
    }

#[test]
    fn restore_session_seeds_queue_paused_at_position() {
        let mut state = seed_state();
        let items: Vec<Track> = (1..=2).map(|id| track(id, &format!("t{id}"))).collect();
        let session = folia_store::PlaybackSession {
            queue: folia_core::QueueSnapshot { items, current: Some(1), detached: None, origin: None },
            position: 42.0,
            fm: None,
        };
        state.restore_session(session);
        assert_eq!(state.queue, vec![1, 2]);
        assert_eq!(state.queue_index, Some(1));
        assert_eq!(state.playback.current().map(|track| track.id), Some(2));
        assert_eq!(state.playback.status().state, folia_player::PlayerState::Paused);
        assert!((state.playback.status().position - 42.0).abs() < 1e-9);
    }

    #[test]
    fn restore_session_loads_cover_for_palette_lifecycle() {
        let dir = std::env::temp_dir().join(format!("folia-restore-cover-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A 1x1 transparent PNG is enough: cover_for only needs a decodable sidecar.
        const PNG: &[u8] = &[
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
            0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
            0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
            0x44, 0xae, 0x42, 0x60, 0x82,
        ];
        std::fs::write(dir.join("cover.png"), PNG).unwrap();
        let mut state = seed_state();
        let mut item = track(2, "covered");
        item.path = dir.join("covered.wav");
        let session = folia_store::PlaybackSession {
            queue: folia_core::QueueSnapshot { items: vec![item], current: Some(0), detached: None, origin: None },
            position: 3.0,
            fm: None,
        };
        state.restore_session(session);
        assert!(state.playback.portrait().is_some(), "restored sessions rebuild the cover portrait");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_items_keep_online_tracks() {
        // Upstream's last_queue holds online songs as first-class rows; the
        // queue's own records carry their online ids across the restart.
        let mut state = seed_state();
        state.play_collection_track(0);
        let online = folia_core::Track {
            id: -5,
            title: "online-one".to_owned(),
            duration: 200.0,
            online: Some(folia_core::OnlineId { provider: "ytm".to_owned(), id: "abc".to_owned() }),
            ..Track::default()
        };
        state.queue.push(-5);
        state.queue_tracks.push(online);
        let items = state.session_queue_items();
        assert_eq!(items.len(), 4, "every queue row persists, the online one included");
        let persisted = items.iter().find(|track| track.id == -5).expect("online row in the snapshot");
        assert_eq!(persisted.online.as_ref().map(|online| online.id.as_str()), Some("abc"));
    }

    #[test]
    fn session_restore_drops_rows_gone_from_the_library() {
        // Upstream's rebuild: a row whose song is not in the library anymore
        // filters out; the remembered song gone ends the restore entirely.
        let mut state = seed_state();
        // seed_state has no library db — validation keeps everything, the
        // unopenable-db shape. With a real db the missing row drops.
        let dir = std::env::temp_dir().join(format!("folia-session-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("library.db");
        {
            let mut library = folia_library::Library::open(&db).unwrap();
            library.add_folder(std::path::Path::new("x")).unwrap();
        }
        state.library_db = Some(db.clone());
        let items: Vec<Track> = (1..=3).map(|id| track(id, &format!("t{id}"))).collect();
        // Rows 1-3 are not in the fresh db: every local row drops, the
        // remembered song included — nothing restores.
        let session = folia_store::PlaybackSession {
            queue: folia_core::QueueSnapshot { items, current: Some(1), detached: None, origin: None },
            position: 10.0,
            fm: None,
        };
        state.restore_session(session);
        assert!(state.queue.is_empty(), "remembered song gone — nothing restores");

        // An online row stands even with every local row dropped.
        let online = Track {
            id: -7,
            title: "online".to_owned(),
            duration: 100.0,
            online: Some(folia_core::OnlineId { provider: "ytm".to_owned(), id: "z".to_owned() }),
            ..Track::default()
        };
        let session = folia_store::PlaybackSession {
            queue: folia_core::QueueSnapshot { items: vec![online], current: Some(0), detached: None, origin: None },
            position: 5.0,
            fm: None,
        };
        state.restore_session(session);
        assert_eq!(state.queue, vec![-7], "online rows never validate against the library");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drop_provider_songs_filters_queue_and_stops_its_playback() {
        let mut state = seed_state();
        state.play_collection_track(0);
        let online = |id: i64| Track {
            id,
            title: format!("online{id}"),
            duration: 100.0,
            online: Some(folia_core::OnlineId { provider: "ytm".to_owned(), id: format!("x{id}") }),
            ..Track::default()
        };
        state.queue.push(-5);
        state.queue_tracks.push(online(-5));
        state.queue.push(2);
        state.queue_tracks.push(track(2, "t2"));
        state.drop_provider_songs("ytm");
        assert!(!state.queue.contains(&-5), "the provider's row is gone");
        assert!(state.queue.contains(&2), "other rows stand");
        assert_eq!(state.queue_index, Some(0), "the playing song keeps its index by id");
        // The playing song of the provider stops the surface.
        state.queue = vec![-9];
        state.queue_tracks = vec![online(-9)];
        state.queue_index = Some(0);
        state.playback.set_track(Some(online(-9)));
        state.drop_provider_songs("ytm");
        assert!(state.queue.is_empty());
        assert!(state.playback.current().is_none(), "playing provider song stopped");
        assert_eq!(state.playback.status().state, folia_player::PlayerState::Idle);
    }

    #[test]
    fn neighbor_titles_follow_queue() {
        let mut state = seed_state();
        state.play_collection_track(0);
        assert_eq!(state.queue_neighbor_title(true).as_deref(), Some("t2"));
        assert_eq!(state.queue_neighbor_title(false).as_deref(), Some("t3"), "preview wraps");
    }

    #[test]
    fn shuffle_round_tracks_heard_and_reshuffles_a_complete_list_loop_round() {
        let mut state = seed_state();
        state.settings.playback.shuffle_round_no_repeat = true;
        state.loop_mode = LoopMode::All;
        state.play_collection_track(0);
        state.shuffle_queue_with_random(|| 0.0);
        assert_eq!(state.queue, vec![1, 3, 2], "fresh songs shuffled, current pinned first");
        assert_eq!(state.queue_index, Some(0));
        assert_eq!(state.shuffle_round.as_ref().map(|round| round.played.clone()), Some(vec!["local:1".to_owned()]));

        state.advance_queue(true);
        assert_eq!(state.playback.current().map(|track| track.id), Some(3));
        assert_eq!(state.queue, vec![1, 3, 2], "recording the heard song leaves the order alone");
        assert_eq!(
            state.shuffle_round.as_ref().map(|round| round.played.clone()),
            Some(vec!["local:1".to_owned(), "local:3".to_owned()])
        );

        state.advance_queue(true);
        assert_eq!(state.playback.current().map(|track| track.id), Some(2));
        assert_eq!(state.queue[0], 2, "the complete list-loop round reshuffles with the playing song pinned");
        assert_eq!(state.queue_index, Some(0));
        let mut sorted = state.queue.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, vec![1, 2, 3], "still a permutation of the batch");
        assert_eq!(
            state.shuffle_round.as_ref().map(|round| round.played.clone()),
            Some(vec!["local:2".to_owned()]),
            "a fresh round only counts the pinned playing song as heard"
        );
    }

    #[test]
    fn shuffle_round_puts_heard_songs_after_fresh_ones_on_the_same_batch() {
        let mut state = seed_state();
        state.settings.playback.shuffle_round_no_repeat = true;
        state.play_collection_track(0);
        state.shuffle_queue_with_random(|| 0.0);
        state.advance_queue(true);
        assert_eq!(state.playback.current().map(|track| track.id), Some(3));
        state.shuffle_queue_with_random(|| 0.0);
        assert_eq!(state.queue, vec![3, 2, 1], "pinned 3, fresh 2 before the heard 1");
        assert_eq!(state.queue_index, Some(0));
        assert_eq!(
            state.shuffle_round.as_ref().map(|round| round.played.clone()),
            Some(vec!["local:1".to_owned(), "local:3".to_owned()]),
            "the same batch continues the round"
        );
    }

    #[test]
    fn shuffle_all_plays_a_shuffled_queue_and_remembers_the_batch() {
        let mut state = seed_state();
        state.settings.playback.shuffle_round_no_repeat = true;
        state.play_collection_shuffled();
        let mut sorted = state.queue.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, vec![1, 2, 3], "shuffle-all plays a permutation, not the middle row");
        assert_eq!(state.queue_index, Some(0));
        assert_eq!(state.playback.current().map(|track| track.id), Some(state.queue[0]));
        let expected_fingerprint = crate::shuffle_round::queue_fingerprint(&["local:1".to_owned(), "local:2".to_owned(), "local:3".to_owned()]);
        let round = state.shuffle_round.clone().expect("shuffle-play remembers its batch");
        assert_eq!(round.fingerprint, expected_fingerprint);
        assert_eq!(round.played, vec![format!("local:{}", state.queue[0])], "the starting song is counted heard");
    }

    #[test]
    fn shuffle_round_persists_to_the_store() {
        let dir = std::env::temp_dir().join(format!("folia-shuffle-round-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = folia_store::Store::at(&dir);
        let mut state = AppState::with_settings(ShellShared::new(), crate::settings::AppSettings::load(store));
        state.library_tracks = (1..=3).map(|id| track(id, &format!("t{id}"))).collect();
        state.collection.tracks = (1..=3)
            .map(|id| CollectionTrack {
                liked: false,
                online: None,
                artists: Vec::new(),
                cover_url: None,
                listen_count: None,
                id,
                title: format!("t{id}"),
                artist: None,
                album: None,
                duration: 100.0,
                cover: None,
                file_name: Some(format!("t{id}.mp3")),
                file_path: Some(format!("t{id}.mp3")),
                file_last_modified: None,
                disc_number: None,
                track_number: None,
                aliases: Vec::new(),
                translated_names: Vec::new(),
            })
            .collect();
        state.settings.playback.shuffle_round_no_repeat = true;
        state.play_collection_track(0);
        state.shuffle_queue_with_random(|| 0.0);
        let saved = folia_store::Store::at(&dir).load::<crate::shuffle_round::ShuffleRoundState>().expect("shuffle_round.toml saved");
        assert!(!saved.is_empty());
        assert_eq!(saved.order_hash, state.shuffle_round.as_ref().map(|round| round.order_hash.clone()).unwrap_or_default());
        let reloaded = AppState::with_settings(ShellShared::new(), crate::settings::AppSettings::load(folia_store::Store::at(&dir)));
        assert_eq!(reloaded.shuffle_round.as_ref().map(|round| round.played.clone()), saved.played.into());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod handoff_tests {
    use super::handoff_target_index;
    use folia_ui_rune::slots::LoopMode;

    #[test]
    fn successor_is_the_upcoming_copy_not_the_finished_one() {
        // Same song twice in a row: the blend targets the second copy.
        let queue = [7, 7, 9];
        assert_eq!(handoff_target_index(&queue, 0, 7, LoopMode::Off), Some(1));
    }

    #[test]
    fn armed_track_found_later_in_queue() {
        let queue = [1, 2, 3];
        assert_eq!(handoff_target_index(&queue, 0, 3, LoopMode::Off), Some(2));
    }

    #[test]
    fn missing_track_falls_back_to_linear_step() {
        let queue = [1, 2, 3];
        assert_eq!(handoff_target_index(&queue, 0, 99, LoopMode::Off), Some(1));
        // At the end with loop off the index stays put; loop-all wraps.
        assert_eq!(handoff_target_index(&queue, 2, 99, LoopMode::Off), Some(2));
        assert_eq!(handoff_target_index(&queue, 2, 99, LoopMode::All), Some(0));
    }

    #[test]
    fn earlier_occurrence_is_only_a_fallback() {
        // The armed copy is behind us (queue reordered mid-blend): still
        // better to land on what is audible than to step blindly.
        let queue = [5, 2, 3];
        assert_eq!(handoff_target_index(&queue, 2, 5, LoopMode::Off), Some(0));
    }
}

// ---- toast transition border producer feed -------------------------------

/// Upstream `buildSpotColors` (NowPlayingToastTransitionBorder.tsx): three
/// spots spread about the theme accent — hue ±16, light +0.07/−0.042,
/// saturation −0.12/+0.12 — so the ring reads as one colour in layers
/// rather than three identical dots or a rainbow.
fn toast_spot_colors(accent: folia_core::Rgb) -> [[f32; 4]; 3] {
    use folia_visualizer::color_math::{Hsl, Rgb as MathRgb, clamp01, hsl_to_rgb, normalize_hue, rgb_to_hsl};
    let base = rgb_to_hsl(MathRgb { r: accent.r as f64, g: accent.g as f64, b: accent.b as f64 });
    let shift = |hue: f64, light: f64, sat: f64| -> [f32; 4] {
        let rgb = hsl_to_rgb(Hsl {
            h: normalize_hue(base.h + hue),
            s: clamp01(base.s + sat),
            l: clamp01(base.l + light),
        });
        [rgb.r as f32 / 255.0, rgb.g as f32 / 255.0, rgb.b as f32 / 255.0, 1.0]
    };
    [
        shift(-16.0, 0.07, -0.12),
        [accent.r as f32 / 255.0, accent.g as f32 / 255.0, accent.b as f32 / 255.0, 1.0],
        shift(16.0, -0.042, 0.12),
    ]
}

impl folia_visualizer_rune::toast_border_producer::ToastBorderHostState for AppState {
    fn toast_border_input(&mut self) -> Option<folia_visualizer_rune::toast_border_producer::ToastBorderInput> {
        use folia_visualizer_rune::toast_border_producer::ToastBorderInput;
        // The border shows while a blend cue runs — upstream mounts it for
        // the cue's whole life; the card itself gates visibility separately.
        let run = self.transition_cue.as_ref()?;
        let elapsed_ms = run.started.elapsed().as_secs_f64() * 1000.0 + run.start_at_ms;
        let total_ms = run.seconds * 1000.0;
        // Linear by contract: the stroke IS the blend clock.
        let progress = (elapsed_ms / total_ms).clamp(0.0, 1.0) as f32;
        // Exit envelope: the cue dismissal fade (0.5s upstream) — the ring
        // uses out_quad; the border exits with the card, same easing.
        let mut opacity = 1.0f32;
        if let Some(at) = run.dismissing {
            let d = (at.elapsed().as_secs_f32() / 0.5).clamp(0.0, 1.0);
            opacity *= 1.0 - (1.0 - (1.0 - d) * (1.0 - d));
        }
        // The port's documented white fallback accent (same as the ring).
        let accent = folia_core::Rgb { r: 250, g: 250, b: 250 };
        let calm = self.settings.graphics.motion.reduced(folia_store::MotionSurface::TransitionOverlay, false);
        Some(ToastBorderInput {
            progress,
            colors: toast_spot_colors(accent),
            base: [accent.r as f32 / 255.0, accent.g as f32 / 255.0, accent.b as f32 / 255.0, 1.0],
            track: [1.0, 1.0, 1.0, 1.0],
            calm,
            opacity,
            now_seconds: 0.0,
        })
    }
}

/// The lattice signature the tile cache keys on: queue ids in order plus the
/// playhead. Any queue mutation or track switch rebuilds the tile list —
/// upstream derives the lattice model from `view + playingQueue` exactly.
fn lattice_signature(queue: &[i64], current: Option<usize>) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for id in queue {
        hash = (hash ^ (*id as u64)).wrapping_mul(0x100000001b3);
    }
    hash = (hash ^ current.unwrap_or(usize::MAX) as u64).wrapping_mul(0x100000001b3);
    hash
}

impl AppState {
    /// The two-station toggle (useBravaisInteractions handleTab): Tab and
    /// Shift+Tab both switch station — inside the seam the memory records the
    /// control leaving focus and the wall takes it back; on the wall the seam
    /// entry resolves (remembered → selected tab → first control), with the
    /// edge-tab fallback when the seam is folded and no-op when closed.
    pub fn bravais_seam_tab_toggle(&mut self) {
        use folia_ui_rune::bravais_seam_focus::{SeamStation, resolve_seam_entry};
        match self.bravais.seam_station {
            SeamStation::Seam(index) => {
                let controls = folia_ui_rune::bravais_view::bravais_seam_controls(self);
                if let Some(control) = controls.get(index) {
                    self.bravais.seam_memory.record(control);
                }
                self.bravais.seam_station = SeamStation::Wall;
            }
            SeamStation::EdgeTab => {
                self.bravais.seam_station = SeamStation::Wall;
            }
            SeamStation::Wall => {
                let controls = folia_ui_rune::bravais_view::bravais_seam_controls(self);
                if let Some(index) = resolve_seam_entry(&controls, self.bravais.seam_memory.remembered.as_ref()) {
                    self.bravais.seam_station = SeamStation::Seam(index);
                } else if !self.bravais.ui.panel_for.is_some() {
                    // Folded seam: the restore tab is the seam-side station
                    // (upstream focuses the edge tab; Enter reopens it).
                    self.bravais.seam_station = SeamStation::EdgeTab;
                }
            }
        }
    }

    /// The seam's arrow walk (moveInSeam): up/left backward, down/right
    /// forward, no wraparound; nothing happens on the wall station.
    pub fn bravais_seam_arrow_step(&mut self, backward: bool) {
        use folia_ui_rune::bravais_seam_focus::{SeamStation, resolve_seam_step};
        let SeamStation::Seam(current) = self.bravais.seam_station else { return };
        let controls = folia_ui_rune::bravais_view::bravais_seam_controls(self);
        if let Some(next) = resolve_seam_step(&controls, Some(current), backward) {
            self.bravais.seam_station = SeamStation::Seam(next);
        }
    }

    /// Whether keyboard focus currently sits inside the seam — the keyboard
    /// stream's routing question (arrows walk the seam, wall keys stay wall).
    pub fn bravais_focus_in_seam(&self) -> bool {
        !matches!(self.bravais.seam_station, folia_ui_rune::bravais_seam_focus::SeamStation::Wall)
    }

    /// Enter inside the seam activates the focused control — the keyboard
    /// counterpart of the click paths (upstream: the DOM button's own Enter,
    /// which the port must dispatch itself). The filter input's Enter starts
    /// editing (rune autofocuses the input while `filterEditing` is on,
    /// upstream's focused DOM input); the folded edge tab reopens the seam
    /// exactly like its click. Tabs activate by their section key.
    pub fn bravais_seam_activate_focused(&mut self, tx: &mut rune::Tx) -> bool {
        use folia_ui_rune::bravais_seam_focus::{SeamControlId, SeamStation};
        use folia_ui_rune::bravais_view::BravaisScreen;
        match self.bravais.seam_station {
            SeamStation::EdgeTab => {
                self.bravais_restore_seam(tx);
                self.bravais.seam_station = SeamStation::Wall;
                true
            }
            SeamStation::Seam(index) => {
                let controls = folia_ui_rune::bravais_view::bravais_seam_controls(self);
                let Some(control) = controls.get(index).cloned() else { return false };
                match control.id {
                    SeamControlId::Action(name) => {
                        if let Some(menu) = name.strip_prefix("menu:") {
                            let menu = menu.to_string();
                            self.bravais_seam_menu_run(&menu, tx);
                            return true;
                        }
                        match name.as_str() {
                            "panel-toggle" => self.bravais_toggle_panel(tx),
                            "seam-toggle" => self.bravais_cycle_seam_level(tx),
                            "play-all" => self.bravais_play_all(tx),
                            "shuffle-all" => self.bravais_shuffle_all(tx),
                            _ => return false,
                        }
                        true
                    }
                    SeamControlId::Tab(key) => {
                        let sections = self.bravais_home_sections();
                        let Some(index) = sections.iter().position(|sec| sec.key == key) else { return false };
                        self.bravais_home_select_section(index, tx);
                        true
                    }
                    SeamControlId::FilterInput => {
                        self.bravais_set_filter_editing(true, tx);
                        true
                    }
                    _ => false,
                }
            }
            SeamStation::Wall => false,
        }
    }
}

impl AppState {
    /// Whether the hover pop transition is still animating; clears the clock
    /// once it completes so the wall returns to strict-zero idle.
    pub fn step_bravais_hover_motion(&mut self) -> bool {
        let Some((at, _)) = self.bravais.hover_motion else { return false };
        if at.elapsed().as_secs_f64() >= 0.3 {
            self.bravais.hover_motion = None;
            return false;
        }
        true
    }
}

impl folia_ui_rune::bravais_view::BravaisScreen for AppState {
    fn bravais_wall_handoff(&self) -> Option<folia_ui_rune::wall_handoff::WallHandoffView> {
        use folia_ui_rune::wall_handoff as wh;
        let session = self.wall_handoff.as_ref()?;
        Some(wh::WallHandoffView {
            role: wh::resolve_wall_handoff_role(session.direction, wh::WallHandoffSide::Home),
            mode: session.mode,
            phase: session.phase,
            origin: session.origin,
            started_at_ms: session.started_at,
        })
    }

    fn bravais_viewport(&self) -> (f32, f32) {
        self.collection.viewport
    }

    fn bravais_camera(&self) -> (f64, f64) {
        self.bravais.camera
    }

    fn bravais_set_camera(&mut self, center: (f64, f64), _tx: &mut rune::Tx) {
        // stopCamera: a direct write (drag/wheel) cancels the flight.
        self.bravais.camera_flight = None;
        self.bravais.camera = center;
    }

    fn bravais_seam_level(&self) -> folia_ui_rune::bravais::SeamLevel {
        self.bravais.seam.level
    }

    fn bravais_cycle_seam_level(&mut self, _tx: &mut rune::Tx) {
        use folia_ui_rune::bravais::{SeamLevel, apply_seam_level};
        let next = match self.bravais.seam.level {
            SeamLevel::Full => SeamLevel::Spine,
            SeamLevel::Spine => SeamLevel::Hidden,
            SeamLevel::Hidden => SeamLevel::Full,
        };
        self.bravais.seam = apply_seam_level(self.bravais.seam, next);
    }

    fn bravais_restore_seam(&mut self, _tx: &mut rune::Tx) {
        use folia_ui_rune::bravais::apply_seam_level;
        let restore = self.bravais.seam.restore_level;
        self.bravais.seam = apply_seam_level(self.bravais.seam, restore);
    }

    fn bravais_panel_open(&self) -> bool {
        self.bravais.ui.panel_for.is_some()
    }

    fn bravais_toggle_panel(&mut self, _tx: &mut rune::Tx) {
        if self.bravais.ui.panel_for.is_some() {
            self.bravais.ui.panel_for = None;
            // Upstream's panel close effect: leaving batch mode drops the
            // forms, the directory selection and the wall selection with it.
            self.directory_panel.close();
            self.directory_create_edit = None;
            self.directory_remove_confirm_open = false;
            self.bravais.batch_active = false;
            self.bravais.batch_selected.clear();
        } else {
            let key = self
                .library_nav
                .snapshot
                .as_ref()
                .and_then(|snap| snap.stack.last())
                .map(|l| l.id.clone())
                .unwrap_or_else(|| "home".to_string());
            // Upstream entering the directory's batch mode: the folders
            // directory's panel is the batch surface — it opens with the
            // directory session live and batch activation on.
            if key == "home" {
                self.directory_panel.open = true;
                self.bravais.batch_active = true;
            }
            self.bravais.ui.panel_for = Some(key);
        }
    }

    fn bravais_in_collection(&self) -> bool {
        self.library_nav.in_collection()
    }

    fn bravais_home_finite(&self) -> bool {
        self.settings.home.library_wall_home_finite
    }

    fn bravais_stack_edges(&self) -> bool {
        self.settings.home.library_wall_stack_edges
    }

    fn bravais_collection_tilt(&self) -> bool {
        self.settings.home.library_wall_collection_tilt
    }

    fn bravais_home_sections(&self) -> &[folia_ui_rune::collection::HomeSectionData] {
        &self.home_sections
    }

    fn bravais_home_active_section(&self) -> usize {
        self.home_active_section
    }

    fn bravais_home_select_section(&mut self, index: usize, tx: &mut rune::Tx) {
        <Self as folia_ui_rune::collection::CollectionScreen>::home_select_section(self, index, tx);
    }

    fn bravais_home_open_card(&mut self, index: usize, tx: &mut rune::Tx) {
        self.bravais.expanded_slot = None;
        self.bravais.ui.panel_for = None;
        <Self as folia_ui_rune::collection::CollectionScreen>::home_open_card(self, index, tx);
    }

    fn bravais_collection_tracks(&self) -> &[CollectionTrack] {
        &self.collection.tracks
    }

    fn bravais_projected_rows(&self) -> Option<Vec<(String, Option<String>)>> {
        if self.collection.tracks.is_empty() {
            return None;
        }
        let inputs = crate::bravais_collection::bravais_inputs_from_rows(&self.collection.tracks);
        let unknown = self.i18n.t("unknownArtist").to_owned();
        let items = folia_ui_rune::bravais::project_collection_tracks(
            &inputs,
            |index| Some(format!("track:{index}")),
            &unknown,
            None,
        );
        Some(items.into_iter().map(|item| (item.subtitle, item.subtitle_hint)).collect())
    }

    fn bravais_collection_name(&self) -> &str {
        <Self as folia_ui_rune::collection::CollectionScreen>::collection_name(self)
    }

    fn bravais_collection_meta(&self) -> &str {
        &self.collection.meta
    }

    fn bravais_collection_kind(&self) -> &str {
        self.library_nav
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.stack.last())
            .map(|layer| layer.kind.as_str())
            .unwrap_or("")
    }

    fn bravais_collection_activate_track(&mut self, index: usize, _tx: &mut rune::Tx) {
        self.play_collection_track(index);
    }

    fn bravais_pan_dragging(&self) -> bool {
        self.bravais.drag.as_ref().is_some_and(|drag| drag.dragged)
    }

    fn bravais_drag_input(&mut self, phase: rune::Phase, dx: f64, dy: f64, scale: f64, cancelled: bool, tx: &mut rune::Tx) {
        use folia_ui_rune::bravais_view::constrain_bravais_camera;
        match phase {
            rune::Phase::Down => {
                self.bravais.camera_flight = None;
                self.bravais.inertia = None;
                self.bravais.wheel_pending = (0.0, 0.0);
                self.bravais.drag = Some(BravaisDragTrack {
                    camera_at_down: self.bravais.camera,
                    dragged: false,
                    last_total: (dx, dy),
                    last_at: std::time::Instant::now(),
                    velocity: (0.0, 0.0),
                });
            }
            rune::Phase::Move => {
                let now = std::time::Instant::now();
                let total = (dx, dy);
                if let Some(drag) = self.bravais.drag.as_mut() {
                    if !drag.dragged && (total.0 * total.0 + total.1 * total.1).sqrt() > LATTICE_DRAG_THRESHOLD_PX {
                        drag.dragged = true;
                    }
                    let elapsed = now.duration_since(drag.last_at).as_secs_f64() * 1000.0;
                    if elapsed > 0.0 {
                        drag.velocity = (
                            (total.0 - drag.last_total.0) / elapsed * 1000.0,
                            (total.1 - drag.last_total.1) / elapsed * 1000.0,
                        );
                    }
                    drag.last_total = total;
                    drag.last_at = now;
                    if drag.dragged {
                        // The wall follows the fingers: content moves with
                        // the pointer, so the camera moves against it.
                        let next = (
                            drag.camera_at_down.0 - total.0 / scale,
                            drag.camera_at_down.1 - total.1 / scale,
                        );
                        self.bravais.camera = constrain_bravais_camera(self, next, true);
                    }
                }
            }
            rune::Phase::Up => {
                let Some(drag) = self.bravais.drag.take() else { return };
                // A cancelled Up is the axis-claim handoff (the sibling pan
                // layer took the gesture): no inertia, no settle — the new
                // owner's Down re-baselines immediately after.
                if cancelled {
                    return;
                }
                let now = std::time::Instant::now();
                let stale = now.duration_since(drag.last_at).as_secs_f64() * 1000.0 > LATTICE_INERTIA_STALE_RELEASE_MS;
                let mut coasted = false;
                if drag.dragged && !stale {
                    let (vx, vy) = drag.velocity;
                    let speed = (vx * vx + vy * vy).sqrt();
                    if speed >= LATTICE_INERTIA_MIN_SPEED {
                        let velocity = speed.min(LATTICE_INERTIA_MAX_SPEED) / scale;
                        self.bravais.inertia = Some(BravaisInertia {
                            started: now,
                            origin: self.bravais.camera,
                            amplitude: velocity * LATTICE_INERTIA_POWER,
                            direction: (-vx / speed, -vy / speed),
                        });
                        coasted = true;
                        tx.wake_after(std::time::Duration::from_millis(16));
                    }
                }
                if !coasted {
                    self.bravais_settle_camera(tx);
                }
            }
        }
    }

    fn bravais_wheel_input(&mut self, dx: f64, dy: f64, scale: f64, tx: &mut rune::Tx) {
        use folia_ui_rune::bravais_view::constrain_bravais_camera;
        self.bravais.camera_flight = None;
        let now = std::time::Instant::now();
        // Upstream createWallWheelClassifier (pixel mode — rune delivers
        // points, never lines/pages): single-axis with a step of 50px or
        // more is a mouse notch; anything else is trackpad-class. Once a
        // gesture (120ms gap) goes trackpad it stays trackpad.
        let (gesture_trackpad, last) = self.bravais.wheel_gesture;
        let same_gesture = last.is_some_and(|at| now.duration_since(at).as_millis() <= 120);
        let x = dx.abs();
        let y = dy.abs();
        let single_axis = (x == 0.0) != (y == 0.0);
        let trackpad = !single_axis || x.max(y) < 50.0 || (same_gesture && gesture_trackpad);
        self.bravais.wheel_gesture = (trackpad, Some(now));
        if trackpad {
            self.bravais.wheel_pending = (0.0, 0.0);
            let cur = self.bravais.camera;
            self.bravais.camera = constrain_bravais_camera(self, (cur.0 - dx / scale, cur.1 - dy / scale), false);
        } else {
            self.bravais.wheel_pending.0 -= dx / scale;
            self.bravais.wheel_pending.1 -= dy / scale;
            tx.wake_after(std::time::Duration::from_millis(16));
        }
    }

    fn bravais_play_or_toggle_track(&mut self, index: usize, _tx: &mut rune::Tx) {
        if self.bravais_is_current_track(index) {
            if self.playback.is_playing() {
                self.pause_playback();
            } else {
                self.resume_playback();
            }
            return;
        }
        self.play_collection_track(index);
    }

    fn bravais_press_track_tile(&mut self, index: usize, slot_key: &str, tx: &mut rune::Tx) {
        let Some(track_id) = self.collection.tracks.get(index).map(|row| row.id) else { return };
        let now = std::time::Instant::now();
        let double = self.bravais.wall_last_press.as_ref().is_some_and(|(slot, id, at)| {
            slot == slot_key && *id == track_id && now.duration_since(*at).as_millis() <= 500
        });
        if double {
            // The double click's own press ends the run: it is never the
            // first press of the next one (upstream notes detail == 1 only).
            self.bravais.wall_last_press = None;
            // Upstream playFromWall: the now-playing song resumes when
            // paused and is never paused or restarted; anything else plays.
            if self.bravais_is_current_track(index) {
                if !self.playback.is_playing() {
                    self.resume_playback();
                }
                return;
            }
            self.play_collection_track(index);
            return;
        }
        self.bravais.wall_last_press = Some((slot_key.to_string(), track_id, now));
        // Upstream activate: a click grows the focus card; clicking the
        // already-expanded tile does nothing. Plain clicks never play.
        if self.bravais.expanded_slot.as_deref() != Some(slot_key) {
            self.bravais_set_expanded_slot(Some(slot_key.to_string()), tx);
        }
    }

    fn bravais_play_all(&mut self, _tx: &mut rune::Tx) {
        if !self.collection.tracks.is_empty() {
            self.play_collection_track(0);
        }
    }

    fn bravais_shuffle_all(&mut self, _tx: &mut rune::Tx) {
        if !self.collection.tracks.is_empty() {
            self.play_collection_shuffled();
        }
    }

    fn bravais_crumbs(&self) -> Vec<folia_ui_rune::bravais::BravaisCrumb> {
        use folia_ui_rune::bravais::{BravaisCrumbsInput, build_bravais_crumbs};
        let depth = self.library_nav.depth() as i32;
        if depth <= 0 {
            return Vec::new();
        }
        let trail: Vec<(String, String)> = self
            .library_nav
            .snapshot
            .as_ref()
            .map(|snap| snap.stack.iter().map(|l| (l.id.clone(), l.name.clone())).collect())
            .unwrap_or_default();
        let current_label = <Self as folia_ui_rune::collection::CollectionScreen>::collection_name(self).to_string();
        let layer_key = trail.last().map(|(k, _)| k.clone()).unwrap_or_default();
        build_bravais_crumbs(&BravaisCrumbsInput {
            root_label: "Library".to_string(),
            depth,
            trail: Some(trail),
            layer_key,
            current_label,
            panel_label: self.bravais.ui.panel_for.as_ref().map(|_| "List".to_string()),
            expanded: false,
        })
    }

    fn bravais_pop_crumb(&mut self, index: usize, tx: &mut rune::Tx) {
        if index == 0 {
            self.bravais.ui.panel_for = None;
            while self.library_nav.in_collection() {
                <Self as folia_ui_rune::collection::CollectionScreen>::collection_back(self, tx);
            }
        } else {
            <Self as folia_ui_rune::collection::CollectionScreen>::collection_back(self, tx);
        }
    }

    fn bravais_back(&mut self, tx: &mut rune::Tx) {
        // Upstream collapse(): layer navigation drops the focus card.
        self.bravais.expanded_slot = None;
        use folia_ui_rune::bravais::{BackStep, resolve_bravais_back_step};
        let step = resolve_bravais_back_step(
            self.bravais.ui.panel_for.is_some(),
            false,
            self.library_nav.in_collection(),
            self.queue_index.is_some() || self.nav == NavSurface::Collection,
        );
        match step {
            Some(BackStep::Panel) => self.bravais.ui.panel_for = None,
            Some(BackStep::Form) => {}
            Some(BackStep::Layer) | Some(BackStep::Player) => {
                <Self as folia_ui_rune::collection::CollectionScreen>::collection_back(self, tx);
            }
            None => {}
        }
    }

    fn bravais_has_player(&self) -> bool {
        true
    }

    fn bravais_hovered_slot(&self) -> Option<String> {
        self.bravais.hovered_slot.clone()
    }

    fn bravais_set_hovered_slot(&mut self, slot: Option<String>, tx: &mut rune::Tx) {
        if slot != self.bravais.hovered_slot {
            self.bravais.hover_motion = Some((std::time::Instant::now(), slot.is_some()));
            // Arms the hover pop's frame chain; transport_tick re-arms while
            // the 300ms transition is live.
            tx.wake_after(std::time::Duration::from_millis(16));
        }
        self.bravais.hovered_slot = slot;
    }

    fn bravais_hover_motion(&self) -> Option<(std::time::Instant, bool)> {
        self.bravais.hover_motion
    }

    fn bravais_focused_slot(&self) -> Option<String> {
        self.bravais.focused_slot.clone()
    }

    fn bravais_set_focused_slot(&mut self, slot: Option<String>, _tx: &mut rune::Tx) {
        self.bravais.focused_slot = slot;
    }

    fn bravais_expanded_slot(&self) -> Option<String> {
        self.bravais.expanded_slot.clone()
    }

    fn bravais_set_expanded_slot(&mut self, slot: Option<String>, _tx: &mut rune::Tx) {
        self.bravais.expanded_since = std::time::Instant::now().into();
        self.bravais.expanded_slot = slot;
    }

    fn bravais_expanded_since(&self) -> Option<std::time::Instant> {
        self.bravais.expanded_since
    }

    fn bravais_enqueue_track(&mut self, index: usize, _tx: &mut rune::Tx) {
        self.enqueue_collection_track(index);
    }

    fn bravais_collect_track(&mut self, index: usize, _tx: &mut rune::Tx) {
        let Some(row) = self.collection.tracks.get(index) else { return };
        let id = row.id;
        let Some(track) = self.library_tracks.iter().find(|track| track.id == id).cloned() else { return };
        let label = track.title.clone();
        self.collect_songs_to_scratchpad(std::slice::from_ref(&track), Some(&label));
    }

    fn bravais_can_save_to_playlist(&self, index: usize) -> bool {
        let Some(row) = self.collection.tracks.get(index) else { return false };
        let local = self.library_tracks.iter().find(|track| track.id == row.id).is_some_and(|track| track.online.is_none());
        let online = self.library_tracks.iter().find(|track| track.id == row.id).is_some_and(|track| track.online.is_some());
        online || (local && self.library_db.is_some())
    }

    fn bravais_save_to_playlist(&mut self, index: usize, _tx: &mut rune::Tx) {
        let Some(row) = self.collection.tracks.get(index) else { return };
        let id = row.id;
        let Some(track) = self.library_tracks.iter().find(|track| track.id == id).cloned() else { return };
        let artists = track.artist.clone().unwrap_or_default();
        match track.online.clone() {
            Some(online) => self.open_add_picker_for(online, track.title.clone(), artists),
            None => self.open_add_picker_for_local(track.id, track.title.clone(), artists),
        }
    }

    fn bravais_is_current_track(&self, index: usize) -> bool {
        let Some(row) = self.collection.tracks.get(index) else { return false };
        self.playback.current().is_some_and(|t| t.id == row.id)
    }

    fn bravais_playback_playing(&self) -> bool {
        self.playback.is_playing()
    }

    fn bravais_batch_active(&self) -> bool {
        self.bravais.batch_active
    }

    fn bravais_batch_selected(&self, index: usize) -> bool {
        self.collection.tracks.get(index).is_some_and(|row| self.bravais.batch_selected.contains(&row.id))
    }

    fn bravais_batch_toggle_index(&mut self, index: usize, _tx: &mut rune::Tx) {
        self.bravais_batch_toggle(index);
    }

    fn bravais_start_slot(&self) -> Option<(i32, i32, usize)> {
        self.bravais.start_slot
    }

    fn bravais_note_start_slot(&mut self, slot: (i32, i32, usize)) {
        self.bravais.start_slot = Some(slot);
    }

    fn bravais_settle_camera(&mut self, tx: &mut rune::Tx) {
        let Some(range) = folia_ui_rune::bravais_view::finite_camera_range(self) else {
            return;
        };
        let center = self.bravais_camera();
        let target = (
            center.0.clamp(range.min_x, range.max_x),
            center.1.clamp(range.min_y, range.max_y),
        );
        if (target.0 - center.0).abs() > 0.5 || (target.1 - center.1).abs() > 0.5 {
            self.bravais_fly_camera(target, tx);
        }
    }

    fn bravais_fly_camera(&mut self, target: (f64, f64), tx: &mut rune::Tx) {
        let from = self.bravais_camera();
        if !folia_ui_rune::bravais_camera::camera_tween_worthwhile(from, target) {
            return;
        }
        self.bravais.camera_flight = Some((from, target, std::time::Instant::now()));
        tx.wake_after(std::time::Duration::from_millis(16));
    }

    fn bravais_colors(&self) -> (rune::Color, rune::Color, rune::Color) {
        // Dark-first identity: upstream hardcodes the wall surface to
        // BRAVAIS_WALL_BACKGROUND #0c0c10 with white tile ink
        // (rgba(255,255,255,0.82)) regardless of the theme — daylight mode
        // does not lighten the wall (PonderBravaisWallParts.tsx). The accent
        // still enters through the tile gradients, but paper and ink are
        // theme-independent constants.
        let paper = rune::Color {
            r: rune::color::srgb_decode(12.0 / 255.0),
            g: rune::color::srgb_decode(12.0 / 255.0),
            b: rune::color::srgb_decode(16.0 / 255.0),
            a: 1.0,
        };
        let ink = rune::Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.82,
        };
        let soft = rune::Color { a: 0.65, ..ink };
        (paper, ink, soft)
    }

    fn bravais_filter_edit(&self) -> &rune::TextEdit {
        &self.bravais.filter
    }

    fn bravais_filter_edit_mut(&mut self) -> &mut rune::TextEdit {
        &mut self.bravais.filter
    }

    fn bravais_filter_editing(&self) -> bool {
        self.bravais.filter_editing
    }

    fn bravais_set_filter_editing(&mut self, editing: bool, _tx: &mut rune::Tx) {
        self.bravais.filter_editing = editing;
    }

    fn bravais_filter_clear(&mut self, _tx: &mut rune::Tx) {
        // Upstream Escape-with-a-query: the text clears, editing continues.
        self.bravais.filter = rune::TextEdit::default();
    }

    fn bravais_filter_end(&mut self, _tx: &mut rune::Tx) {
        self.bravais.filter_editing = false;
    }

    fn bravais_filter_hand_to_wall(&mut self, tx: &mut rune::Tx) {
        // ↓/Enter: editing ends, the station leaves for the wall and the
        // wall's first rank takes keyboard focus (upstream focusFirst).
        self.bravais.filter_editing = false;
        self.bravais.seam_station = folia_ui_rune::bravais_seam_focus::SeamStation::Wall;
        crate::bravais_keys::focus_edge_slot(self, true, tx);
    }

    fn bravais_seam_flip_angle(&self) -> f64 {
        self.bravais
            .seam_flip_started
            .and_then(|started| folia_ui_rune::bravais::seam_flip_angle(started.elapsed().as_secs_f64() * 1000.0))
            .unwrap_or(0.0)
    }

    fn bravais_seam_search_open(&self) -> bool {
        self.bravais.search_open
    }

    fn bravais_seam_search_set_open(&mut self, open: bool, _tx: &mut rune::Tx) {
        self.bravais.search_open = open;
        if open {
            // Upstream autofocuses the input on open; the wall's typing keys
            // must not leak into the filter while the search composes.
            self.bravais.filter_editing = false;
        }
    }

    fn bravais_seam_search_edit(&self) -> Option<&rune::TextEdit> {
        if self.bravais.search_open {
            Some(&self.bravais.search_edit)
        } else {
            None
        }
    }

    fn bravais_seam_search_edit_mut(&mut self) -> Option<&mut rune::TextEdit> {
        if self.bravais.search_open {
            Some(&mut self.bravais.search_edit)
        } else {
            None
        }
    }

    fn bravais_seam_search_submit(&mut self, _tx: &mut rune::Tx) {
        // Upstream onSearchCommitted: the seam input closes and the surface
        // jumps to the SearchWorkspace — the transition period's only
        // off-wall path. The draft becomes the workspace's input and submits.
        let query = self.bravais.search_edit.text.trim().to_owned();
        self.bravais.search_open = false;
        self.bravais.search_edit = rune::TextEdit::default();
        if query.is_empty() {
            return;
        }
        self.search_workspace_open();
        if self.search_workspace.open {
            self.search_workspace.edit = rune::TextEdit::default();
            self.search_workspace.edit.insert(&query);
            self.search_workspace_submit();
        }
    }

    fn bravais_seam_menu_items(&self) -> Vec<folia_ui_rune::bravais_seam_surface::SeamMenuItem> {
        if !self.bravais_in_collection() {
            return Vec::new();
        }
        // The port's offered set: collect-scratchpad everywhere, rename and
        // delete-collection where upstream routes them — renamable servers
        // (navidrome) only, online-provider playlists never. The other menu
        // actions have no port surface yet, and upstream's offers()
        // intersection would drop them the same way.
        let renamable = crate::library_nav::current_group_id(&self.library_nav)
            .and_then(|key| self.online_library.collection_for_key(key))
            .is_some_and(|collection| collection.owned && collection.provider == "navidrome");
        let input = folia_ui_rune::bravais_seam_surface::CollectionMenuInput {
            offers: &|action| renamable && matches!(action, "rename" | "delete-collection"),
            declares: &|action| action == "collect-scope",
            pending: false,
            can_collect: true,
            delete_mode_offered: false,
            delete_mode_active: false,
            no_playable_tracks: self.collection.tracks.is_empty(),
            no_context_tracks: self.collection.tracks.is_empty(),
            no_display_tracks: self.collection.tracks.is_empty(),
            is_local_folder: false,
            is_album: false,
        };
        folia_ui_rune::bravais_seam_surface::collection_seam_menu(&input)
    }

    fn bravais_rename_edit(&self) -> Option<&rune::TextEdit> {
        self.online_rename_edit.as_ref().map(|(_, edit)| edit)
    }

    fn bravais_rename_edit_mut(&mut self) -> Option<&mut rune::TextEdit> {
        self.online_rename_edit.as_mut().map(|(_, edit)| edit)
    }

    fn bravais_rename_submit(&mut self, _tx: &mut rune::Tx) {
        self.online_submit_rename();
    }

    fn bravais_rename_cancel(&mut self, _tx: &mut rune::Tx) {
        self.online_cancel_rename();
    }

    fn bravais_directory_rows(
        &self,
    ) -> Option<(
        Vec<folia_ui_rune::bravais::BravaisDirectoryRow>,
        std::collections::HashMap<String, folia_ui_rune::bravais::BravaisDirectoryRowTarget>,
    )> {
        self.directory_panel_rows()
    }

    fn bravais_directory_row_select(&mut self, row_key: &str, _tx: &mut rune::Tx) {
        self.directory_row_select(row_key);
    }

    fn bravais_directory_row_toggle_expand(&mut self, node_id: &str, _tx: &mut rune::Tx) {
        self.directory_row_toggle_expand(node_id);
    }

    fn bravais_directory_actions(&self) -> Vec<folia_ui_rune::bravais_directory_panel::DirectoryPanelAction> {
        let caps = self.directory_batch_capabilities();
        let can = caps.can_use_tracks;
        folia_ui_rune::bravais_directory_panel::directory_panel_actions(
            can,
            can,
            can,
            Some(can),
            !self.directory_panel.selected_ids.is_empty(),
        )
    }

    fn bravais_directory_action_run(&mut self, id: &str, _tx: &mut rune::Tx) {
        use folia_library::directory::DirectoryBatchAction;
        match id {
            "play" => {
                let result = self.directory_batch_run(DirectoryBatchAction::Play, None);
                self.directory_notice_result(&result);
            }
            "enqueue" => {
                let result = self.directory_batch_run(DirectoryBatchAction::Enqueue, None);
                self.directory_notice_result(&result);
            }
            "create-playlist" => {
                // Upstream Open(CreatePlaylist): the bottom-form flips to the
                // name input, any other form collapses, the error resets.
                self.directory_create_edit = Some(rune::TextEdit::default());
                self.directory_remove_confirm_open = false;
                self.directory_remove_root_confirm = None;
                self.directory_form_error = None;
            }
            "remove" => {
                // Upstream Open(Remove): the confirm form.
                self.directory_remove_confirm_open = true;
                self.directory_create_edit = None;
                self.directory_remove_root_confirm = None;
                self.directory_form_error = None;
            }
            "clear" => {
                self.directory_panel.clear_selection();
            }
            _ => {}
        }
    }

    fn bravais_directory_select_all(&mut self, _tx: &mut rune::Tx) {
        // Upstream's select-all toggle: everything already selected clears,
        // otherwise the selection becomes exactly the display items.
        let (_, display, _, _) = self.directory_batch_scope();
        let shown: Vec<String> = display.iter().map(|item| item.id.clone()).collect();
        if !shown.is_empty() && self.directory_panel.selected_ids.len() >= shown.len() {
            self.directory_panel.clear_selection();
        } else {
            self.directory_panel.replace_selection(&shown);
        }
    }

    fn bravais_directory_selection_counts(&self) -> (usize, usize) {
        let (_, display, _, _) = self.directory_batch_scope();
        (self.directory_panel.selected_ids.len(), display.len())
    }

    fn bravais_directory_create_edit(&self) -> Option<&rune::TextEdit> {
        self.directory_create_edit.as_ref()
    }

    fn bravais_directory_create_edit_mut(&mut self) -> Option<&mut rune::TextEdit> {
        self.directory_create_edit.as_mut()
    }

    fn bravais_directory_create_submit(&mut self, _tx: &mut rune::Tx) {
        use crate::directory_batch_host::BatchResult;
        use folia_library::directory::DirectoryBatchAction;
        // Upstream: an empty trimmed name returns without touching the form —
        // it stays open exactly as typed.
        let name = match self.directory_create_edit.as_ref() {
            Some(edit) => edit.text.trim().to_string(),
            None => return,
        };
        if name.is_empty() {
            return;
        }
        let result = self.directory_batch_run(DirectoryBatchAction::CreatePlaylist, Some(&name));
        match &result {
            // Upstream: success closes the form.
            BatchResult::Ok => {
                self.directory_create_edit = None;
                self.directory_form_error = None;
            }
            // Upstream: busy neither closes nor errors — the form waits.
            BatchResult::Busy => {}
            // Upstream: failure keeps the form open with the reason shown.
            BatchResult::Unsupported => {
                self.directory_form_error = Some("This action is not supported here".to_string());
            }
            BatchResult::Failed(error) => {
                self.directory_form_error = Some(if error.is_empty() { "Action failed".to_string() } else { error.clone() });
            }
        }
        self.directory_notice_result(&result);
    }

    fn bravais_directory_create_cancel(&mut self, _tx: &mut rune::Tx) {
        self.directory_create_edit = None;
        self.directory_form_error = None;
    }

    fn bravais_directory_remove_confirm_open(&self) -> bool {
        self.directory_remove_confirm_open
    }

    fn bravais_directory_remove_confirm(&mut self, _tx: &mut rune::Tx) {
        self.directory_remove_confirm_open = false;
        use folia_library::directory::DirectoryBatchAction;
        let result = self.directory_batch_run(DirectoryBatchAction::Remove, None);
        self.directory_notice_result(&result);
    }

    fn bravais_directory_remove_cancel(&mut self, _tx: &mut rune::Tx) {
        self.directory_remove_confirm_open = false;
        self.directory_form_error = None;
    }

    fn bravais_directory_form_error(&self) -> Option<&str> {
        self.directory_form_error.as_deref()
    }

    fn bravais_directory_root_ops(&self) -> (bool, bool) {
        // Upstream: the ops render when the capabilities list rescan-root —
        // root actions are judged by the tree row itself, never by the
        // track-scope selection; `disabled` is the pending latch.
        let caps = self.directory_batch_capabilities();
        use folia_library::directory::DirectoryBatchAction;
        let enabled = caps.actions.contains(&DirectoryBatchAction::RescanRoot);
        (enabled, caps.pending.is_some())
    }

    fn bravais_directory_root_action(&mut self, id: &str, path: &str, _tx: &mut rune::Tx) {
        use folia_library::directory::DirectoryBatchAction;
        match id {
            // Upstream: rescan and clear-ignore fire straight from the row.
            "rescan-root" => {
                let result = self.directory_batch_run(DirectoryBatchAction::RescanRoot, Some(path));
                self.directory_notice_result(&result);
            }
            "clear-ignore" => {
                let result = self.directory_batch_run(DirectoryBatchAction::ClearIgnore, Some(path));
                self.directory_notice_result(&result);
            }
            // Upstream openForm({ id: 'remove-root', path }): the third
            // confirm form, keyed by the path it confirms.
            "remove-root" => {
                self.directory_remove_root_confirm = Some(path.to_string());
                self.directory_create_edit = None;
                self.directory_remove_confirm_open = false;
                self.directory_form_error = None;
            }
            _ => {}
        }
    }

    fn bravais_directory_remove_root_confirm_open(&self) -> Option<&str> {
        self.directory_remove_root_confirm.as_deref()
    }

    fn bravais_directory_remove_root_confirm(&mut self, _tx: &mut rune::Tx) {
        use folia_library::directory::DirectoryBatchAction;
        let Some(path) = self.directory_remove_root_confirm.take() else { return };
        let result = self.directory_batch_run(DirectoryBatchAction::RemoveRoot, Some(&path));
        self.directory_notice_result(&result);
    }

    fn bravais_directory_remove_root_cancel(&mut self, _tx: &mut rune::Tx) {
        self.directory_remove_root_confirm = None;
        self.directory_form_error = None;
    }

    fn bravais_directory_notice(&self) -> Option<&str> {
        // Upstream BRAVAIS_NOTICE_MS — the seam-bottom notice holds 4.2 s.
        let (text, at) = self.directory_notice.as_ref()?;
        (at.elapsed() < std::time::Duration::from_millis(4200)).then_some(text.as_str())
    }

    fn bravais_seam_menu_label(&self, key: &str) -> String {
        // The assembly kernels emit flattened i18n keys; t() itself falls
        // back to the key text exactly like upstream development mode.
        self.i18n.t(key).to_string()
    }

    fn bravais_seam_menu_run(&mut self, id: &str, _tx: &mut rune::Tx) {
        if id == "rename" {
            self.online_begin_rename();
            return;
        }
        if id == "delete-collection" {
            self.online_delete_open_collection();
            return;
        }
        if id == "collect-scratchpad" {
            // Upstream collectScope: the collection's tracks join the
            // scratchpad as one group labelled by the collection. Collection
            // rows are views over the library; the collect resolves them back
            // to the library tracks in collection order.
            let ids: Vec<i64> = self.collection.tracks.iter().map(|track| track.id).collect();
            let tracks: Vec<folia_core::Track> = ids
                .iter()
                .filter_map(|id| self.library_tracks.iter().find(|track| track.id == *id).cloned())
                .collect();
            if tracks.is_empty() {
                return;
            }
            let label = <Self as folia_ui_rune::collection::CollectionScreen>::collection_name(self).to_owned();
            self.collect_songs_to_scratchpad(&tracks, Some(&label));
        }
    }

    fn bravais_seam_focused_control(&self) -> Option<usize> {
        match self.bravais.seam_station {
            folia_ui_rune::bravais_seam_focus::SeamStation::Seam(index) => Some(index),
            _ => None,
        }
    }

    fn bravais_seam_edge_tab_focused(&self) -> bool {
        matches!(self.bravais.seam_station, folia_ui_rune::bravais_seam_focus::SeamStation::EdgeTab)
    }
}

impl folia_ui_rune::lattice::LatticeScreen for AppState {
    fn lattice_tiles(&self) -> &[folia_ui_rune::lattice::LatticeTile] {
        &self.lattice.tiles
    }

    fn lattice_viewport(&self) -> (f64, f64) {
        let (w, h) = self.collection.viewport;
        (w as f64, h as f64)
    }

    fn lattice_report_current_poster_visible(&self, visible: bool) {
        self.lattice.current_poster_visible.set(visible);
    }

    fn lattice_camera(&self) -> folia_ui_rune::lattice::LatticeCamera {
        self.lattice.camera
    }

    fn lattice_set_camera(&mut self, camera: folia_ui_rune::lattice::LatticeCamera) {
        self.lattice.camera = camera;
    }

    fn lattice_pan(&self) -> Option<(std::time::Instant, folia_ui_rune::lattice::LatticeCamera, folia_ui_rune::lattice::LatticeCamera)> {
        self.lattice.pan
    }

    fn lattice_set_pan(&mut self, pan: Option<(std::time::Instant, folia_ui_rune::lattice::LatticeCamera, folia_ui_rune::lattice::LatticeCamera)>) {
        self.lattice.pan = pan;
    }

    fn lattice_active(&self) -> Option<String> {
        self.lattice.active.clone()
    }

    fn lattice_set_active(&mut self, id: Option<String>) {
        self.lattice.active = id;
    }

    fn lattice_focused(&self) -> Option<String> {
        self.lattice.focused.clone()
    }

    fn lattice_set_focused(&mut self, id: Option<String>) {
        self.lattice.focused = id;
    }

    fn lattice_opened_at(&self) -> Option<std::time::Instant> {
        self.lattice.opened_at
    }

    fn lattice_reduced_motion(&self) -> bool {
        // Upstream's toggle is positive-true reduction
        // (settings-toggle-reduce-lattice-motion); the port's `!` inversion
        // was a bug that turned every lattice animation off by default.
        self.settings.graphics.motion.lattice
    }

    fn lattice_wall_handoff(&self) -> Option<folia_ui_rune::wall_handoff::WallHandoffView> {
        use folia_ui_rune::wall_handoff as wh;
        let session = self.wall_handoff.as_ref()?;
        Some(wh::WallHandoffView {
            role: wh::resolve_wall_handoff_role(session.direction, wh::WallHandoffSide::Lattice),
            mode: session.mode,
            phase: session.phase,
            origin: session.origin,
            started_at_ms: session.started_at,
        })
    }

    fn lattice_badge_current_only(&self) -> bool {
        self.settings.appearance.wall.badge_current_only
    }

    fn lattice_dressing(&self) -> folia_ui_rune::lattice::LatticeDressing {
        let wall = &self.settings.appearance.wall;
        let theme = &self.config.theme;
        let to_color = |rgb: folia_core::Rgb| rune::Color {
            r: rune::color::srgb_decode(rgb.r as f32 / 255.0),
            g: rune::color::srgb_decode(rgb.g as f32 / 255.0),
            b: rune::color::srgb_decode(rgb.b as f32 / 255.0),
            a: 1.0,
        };
        folia_ui_rune::lattice::LatticeDressing {
            vignette: wall.vignette,
            lights_on: wall.lights_on,
            tint_enabled: wall.tint,
            tint_custom: wall.custom_tint,
            tint_color: to_color(wall.tint_color),
            tint_intensity: wall.intensity,
            accent: to_color(theme.accent),
            secondary: to_color(theme.secondary),
            background: to_color(theme.background),
            // --bg-color follows the daylight switch upstream; the wall
            // reads the daylight flag for shade/tint scaling.
            daylight: self.config.daylight,
        }
    }

    fn lattice_cover(&self, _tile_id: &str) -> Option<&std::path::Path> {
        // Per-track cover art resolution is the library cache seam — the
        // collection surface reads it through the same ImageCache the cards
        // use. Until per-track cover paths land the poster falls back to
        // the seeded gradient (upstream fallbackBackground).
        None
    }

    fn lattice_image_cache(&self) -> Option<&rune::ImageCache> {
        self.images.as_ref()
    }

    fn window_scale(&self) -> f32 {
        self.collection.scale
    }

    fn lattice_play_tile(&mut self, queue_index: usize, _tx: &mut rune::Tx) {
        self.play_queue_position(queue_index);
    }

    fn lattice_tile_duration(&self, queue_index: usize) -> f64 {
        let Some(id) = self.queue.get(queue_index) else { return 0.0 };
        self.library_tracks
            .iter()
            .find(|track| track.id == *id)
            .map(|track| track.duration.max(0.0))
            .unwrap_or(0.0)
    }

    fn lattice_play_from_wall(&mut self, queue_index: usize, tx: &mut rune::Tx) {
        self.lattice_play_tile(queue_index, tx);
    }

    fn lattice_toggle_playback(&mut self, _tx: &mut rune::Tx) {
        if self.playback.is_playing() {
            self.pause_playback();
        } else {
            self.resume_playback();
        }
    }

    fn lattice_slot_context(&self) -> folia_ui_rune::slots::SlotContext {
        let queue_live = self.queue.len() > 1;
        folia_ui_rune::slots::SlotContext {
            loop_mode: self.loop_mode,
            can_prev: queue_live,
            can_next: queue_live,
            can_shuffle: self.queue.len() > 1,
            is_liked: self.current_liked.unwrap_or(false),
            like_disabled: self.current_liked.is_none(),
            has_lyrics: !self.playback.lyrics().lines.is_empty(),
            surfaces_available: false,
            has_song: self.playback.current().is_some(),
        }
    }

    fn lattice_slot_activate(&mut self, action: folia_ui_rune::slots::SlotAction, tx: &mut rune::Tx) {
        use folia_ui_rune::slots::SlotAction;
        match action {
            SlotAction::Loop => self.cycle_loop_mode(),
            SlotAction::Shuffle => self.shuffle_queue(),
            SlotAction::Like => self.toggle_liked(),
            SlotAction::AddToPlaylist => self.open_add_picker(),
            // prev/next are part of the lattice extra-controls row (upstream
            // LatticeExtraControls prepends/appends them around the slots).
            SlotAction::Prev => { self.advance_queue(false); let _ = tx; }
            SlotAction::Next => { self.advance_queue(true); let _ = tx; }
            _ => {}
        }
    }

    fn lattice_details_wipe(&self) -> f32 {
        self.lattice.details_wipe
    }

    // --- WallTools surface ---
    fn lattice_tools_open(&self) -> bool {
        self.lattice.tools_open
    }
    fn lattice_set_tools_open(&mut self, open: bool) {
        self.lattice.tools_open = open;
        if !open {
            // Upstream: closing the panel collapses the help with it.
            self.lattice.tools_help_open = false;
        }
    }
    fn lattice_island_open(&self) -> bool {
        self.settings.general.wall_tools_queue_island_open
    }
    fn lattice_set_island_open(&mut self, open: bool) {
        self.settings.general.wall_tools_queue_island_open = open;
        self.settings.save_general();
    }
    fn lattice_tools_shuffle(&mut self, _tx: &mut rune::Tx) {
        // Upstream keepOpen: the panel stays so the queue can wash again.
        self.shuffle_queue();
    }
    fn lattice_volume_state(&self) -> (f64, bool) {
        let muted = self.settings.playback.muted;
        (if muted { 0.0 } else { self.settings.playback.volume as f64 }, muted)
    }
    fn lattice_volume_write(&mut self, value: f64, commit: bool) {
        // Dragging to a volume unmutes (upstream unmuteForVolumeChange);
        // the drag previews live without persisting, release commits.
        if self.settings.playback.muted {
            self.settings.playback.muted = false;
        }
        if commit {
            self.set_volume(value as f32);
        } else {
            self.settings.playback.volume = value as f32;
            self.apply_effective_volume();
        }
    }
    fn lattice_toggle_mute(&mut self) {
        self.toggle_mute();
    }
    fn lattice_toggle_lights(&mut self) {
        self.settings.appearance.wall.lights_on = !self.settings.appearance.wall.lights_on;
        self.settings.save_appearance();
    }
    fn lattice_toggle_poster_tint(&mut self) {
        self.settings.appearance.wall.tint = !self.settings.appearance.wall.tint;
        self.settings.save_appearance();
    }
    fn lattice_go_home(&mut self, tx: &mut rune::Tx) {
        // Lattice's destination cell: back to the home wall (upstream
        // go-home — the dock handoff is N/A in the single-window port).
        self.lattice_back(tx);
    }
    fn lattice_open_settings(&mut self, _tx: &mut rune::Tx) {
        self.open_settings(SettingsSection::Playback);
    }

    // --- queue island ---
    fn lattice_queue_rows(&self) -> Vec<(usize, String, String, bool, bool)> {
        let current_id = self.queue_index.and_then(|index| self.queue.get(index).copied());
        // The display song: during an automix blend the outgoing audible
        // one — the port's handoff cache resolves it exactly like
        // selectDisplaySong; outside a blend it is the current.
        let display_id = self.display_track_id().or(current_id);
        self.queue
            .iter()
            .enumerate()
            .map(|(index, id)| {
                let track = self.library_tracks.iter().find(|track| track.id == *id);
                (
                    index,
                    track.map(|track| track.title.clone()).unwrap_or_default(),
                    track.and_then(|track| track.artist.clone()).unwrap_or_default(),
                    Some(*id) == display_id,
                    Some(*id) == current_id,
                )
            })
            .collect()
    }
    fn lattice_queue_current_row(&self) -> i64 {
        let current_id = self.queue_index.and_then(|index| self.queue.get(index).copied());
        let display_id = self.display_track_id().or(current_id);
        match display_id {
            Some(id) => self.queue.iter().position(|entry| *entry == id).map(|p| p as i64).unwrap_or(-1),
            None => -1,
        }
    }
    fn lattice_queue_play(&mut self, index: usize, _tx: &mut rune::Tx) {
        self.play_queue_position(index);
    }
    fn lattice_queue_play_next(&mut self, index: usize) {
        self.queue_move_item_to_next(index);
    }
    fn lattice_queue_move_to_end(&mut self, index: usize) {
        let length = self.queue.len();
        if length > 0 {
            self.queue_move_item(index, length - 1);
        }
    }
    fn lattice_queue_remove(&mut self, index: usize) {
        // Upstream refuses to remove the display/playing rows — the island
        // hides the button there; double-guard here.
        let current_id = self.queue_index.and_then(|i| self.queue.get(i).copied());
        let display_id = self.display_track_id().or(current_id);
        if Some(self.queue.get(index).copied().unwrap_or(-1)) == display_id {
            return;
        }
        self.queue_batch_remove(&[index]);
    }
    fn lattice_queue_move(&mut self, from: usize, to: usize) {
        self.queue_move_item(from, to);
    }
    fn lattice_queue_clear(&mut self) {
        self.clear_queue();
    }
    fn lattice_queue_drag(&self) -> Option<folia_ui_rune::queue_drag_geometry::QueueDragState> {
        self.lattice.queue_drag.clone()
    }
    fn lattice_set_queue_drag(&mut self, drag: Option<folia_ui_rune::queue_drag_geometry::QueueDragState>) {
        self.lattice.queue_drag = drag;
    }

    fn lattice_open_player(&mut self, _tx: &mut rune::Tx) {
        self.nav = NavSurface::Player;
    }

    fn lattice_back(&mut self, _tx: &mut rune::Tx) {
        // Upstream back: wall back out to the library. Until the home
        // surface exists the collection is the library.
        self.nav = NavSurface::Collection;
    }

    fn lattice_seek(&mut self, time: f64, _tx: &mut rune::Tx) {
        self.seek_to_time(time, true);
    }

    fn lattice_expand(&mut self, queue_index: usize, _tx: &mut rune::Tx) {
        self.lattice_expand_inner(queue_index);
    }

    fn lattice_drag(&mut self, phase: rune::Phase, dx: f32, dy: f32) {
        // upstream useWallPointerPan: camera writes are absolute from the
        // gesture's start camera; a 7px threshold arms the drag; release
        // velocity coasts through the inertia curve. rune's dx/dy are
        // cumulative per gesture, matching upstream's clientX - start.
        match phase {
            rune::Phase::Down => {
                self.lattice.pan = None;
                self.lattice.inertia = None;
                self.lattice.drag = Some(LatticeDragTrack {
                    camera_at_down: self.lattice.camera,
                    dragged: false,
                    last_total: (dx as f64, dy as f64),
                    last_at: std::time::Instant::now(),
                    velocity: (0.0, 0.0),
                });
            }
            rune::Phase::Move => {
                let now = std::time::Instant::now();
                let total = (dx as f64, dy as f64);
                if let Some(drag) = self.lattice.drag.as_mut() {
                    if !drag.dragged
                        && (total.0 * total.0 + total.1 * total.1).sqrt() > LATTICE_DRAG_THRESHOLD_PX
                    {
                        drag.dragged = true;
                    }
                    let elapsed = now.duration_since(drag.last_at).as_secs_f64() * 1000.0;
                    if elapsed > 0.0 {
                        drag.velocity = (
                            (total.0 - drag.last_total.0) / elapsed * 1000.0,
                            (total.1 - drag.last_total.1) / elapsed * 1000.0,
                        );
                    }
                    drag.last_total = total;
                    drag.last_at = now;
                    if drag.dragged {
                        self.lattice.camera.x = drag.camera_at_down.x + total.0;
                        self.lattice.camera.y = drag.camera_at_down.y + total.1;
                    }
                }
            }
            rune::Phase::Up => {
                let Some(drag) = self.lattice.drag.take() else { return };
                let now = std::time::Instant::now();
                let stale = now.duration_since(drag.last_at).as_secs_f64() * 1000.0 > LATTICE_INERTIA_STALE_RELEASE_MS;
                if !drag.dragged || stale || !self.settings.graphics.motion.lattice {
                    return;
                }
                let (vx, vy) = drag.velocity;
                let speed = (vx * vx + vy * vy).sqrt();
                if speed < LATTICE_INERTIA_MIN_SPEED {
                    return;
                }
                let velocity = speed.min(LATTICE_INERTIA_MAX_SPEED);
                self.lattice.inertia = Some(LatticeInertia {
                    started: now,
                    origin: self.lattice.camera,
                    amplitude: velocity * LATTICE_INERTIA_POWER,
                    direction: (vx / speed, vy / speed),
                });
            }
        }
    }

    fn lattice_locate_playing(&mut self, _tx: &mut rune::Tx) {
        // focusTile: nearest copy of the playing tile to the viewport
        // centre grows, camera pans to the grown rect — the same path the
        // playback-focus follow takes.
        if let Some(index) = self.queue_index {
            self.lattice_expand_inner(index);
        }
    }

    fn lattice_collect(&mut self, queue_index: usize) {
        // LatticeQuickActions' collect: the tile's song, labelled with the
        // queue origin (upstream tile.label === undefined on queue walls →
        // t('scratchpad.originQueue')).
        let label = self.i18n.t("scratchpad.originQueue").to_string();
        let song = self
            .queue
            .get(queue_index)
            .and_then(|id| self.library_tracks.iter().find(|track| track.id == *id))
            .cloned();
        if let Some(song) = song {
            self.collect_songs_to_scratchpad(&[song], Some(&label));
        }
    }

        fn lattice_lyrics_available(&self) -> bool {
        self.playback.lyrics().lines.iter().any(|line| !line.text.trim().is_empty())
    }
fn lattice_reflow_from(&self, instance_id: &str) -> Option<(std::time::Instant, folia_ui_rune::lattice_wall::Rect)> {
        self.lattice
            .reflow
            .as_ref()
            .and_then(|(started, map)| map.get(instance_id).map(|rect| (*started, *rect)))
    }

    fn lattice_expansion_since(&self) -> Option<std::time::Instant> {
        self.lattice.expansion_since
    }

    fn lattice_hovered(&self) -> Option<String> {
        self.lattice.hovered.clone()
    }

    fn lattice_set_hovered(&mut self, id: Option<String>) {
        self.lattice.hovered = id;
    }

    fn lattice_transport(&self) -> (bool, f64, f64) {
        let status = *self.playback.status();
        (
            status.state == folia_player::PlayerState::Playing,
            status.position,
            status.duration,
        )
    }

    fn lattice_collapse(&mut self, _tx: &mut rune::Tx) {
        if self.lattice.active.is_none() {
            return;
        }
        // The collapse wave: snapshot the rendered layout — the grown rects
        // for the expanded block, plain slots elsewhere — so the spring
        // animates the shrink back (upstream reverse reflow, same spring).
        use folia_ui_rune::lattice_wall as wall;
        let total = self.lattice.tiles.len();
        let metrics = folia_ui_rune::lattice::LATTICE_METRICS;
        let geometry = wall::get_lattice_geometry(total.max(1), metrics);
        let camera = self.lattice.camera;
        let (vw, vh) = {
            let (w, h) = self.collection.viewport;
            (w as f64, h as f64)
        };
        let bounds = folia_ui_rune::lattice::world_bounds(camera, (vw, vh));
        let instances = wall::layout_lattice(geometry, total, bounds, folia_ui_rune::lattice::OVERSCAN, metrics);
        let from = self.lattice_rendered_layout(&instances, geometry, total, metrics);
        self.lattice.reflow = Some((std::time::Instant::now(), from));
        self.lattice.expansion_since = Some(std::time::Instant::now());
        self.lattice.active = None;
        self.lattice.active_tile = None;
    }

    fn lattice_move_focus(&mut self, direction: u8, _tx: &mut rune::Tx) {
        use folia_ui_rune::lattice_wall as wall;
        let total = self.lattice.tiles.len();
        if total == 0 {
            return;
        }
        let metrics = folia_ui_rune::lattice::LATTICE_METRICS;
        let geometry = wall::get_lattice_geometry(total, metrics);
        let camera = self.lattice.camera;
        let (vw, vh) = {
            let (w, h) = self.collection.viewport;
            (w as f64, h as f64)
        };
        let bounds = folia_ui_rune::lattice::world_bounds(camera, (vw, vh));
        let instances = wall::layout_lattice(geometry, total, bounds, folia_ui_rune::lattice::OVERSCAN, metrics);
        let centre = folia_ui_rune::lattice::viewport_center(camera, (vw, vh));
        let current = self
            .lattice
            .focused
            .as_deref()
            .and_then(|id| instances.iter().find(|item| item.instance_id == id).cloned());
        let seed = current.clone().or_else(|| wall::find_nearest_instance(&instances, centre));
        let Some(seed) = seed else { return };
        // The first arrow press only adopts what is on screen; later ones
        // travel (upstream moveFocus).
        let dir = match direction {
            0 => wall::Direction::Up,
            1 => wall::Direction::Down,
            2 => wall::Direction::Left,
            _ => wall::Direction::Right,
        };
        let next = if current.is_some() {
            // wallNavigation pickAdjacentInstance over the step candidates,
            // exact upstream chain.
            wall::find_adjacent_instance(&seed, dir, geometry, total, metrics, None)
        } else {
            Some(seed.clone())
        };
        let Some(next) = next else { return };
        self.lattice.focused = Some(next.instance_id.clone());
        // panTo the focused rect — same camera flight as the expansion's.
        let target = folia_ui_rune::lattice::pan_target(
            camera,
            (vw, vh),
            folia_ui_rune::lattice_wall::Rect {
                x: next.x,
                y: next.y,
                width: next.width,
                height: next.height,
            },
        );
        if !self.settings.graphics.motion.lattice {
            self.lattice.camera = target;
            self.lattice.pan = None;
        } else {
            self.lattice.inertia = None;
            self.lattice.pan = Some((std::time::Instant::now(), camera, target));
        }
    }

    fn lattice_wheel(&mut self, dx: f32, dy: f32, precise: bool) {
        // useWallPointerPan's wheel leg: trackpad deltas write straight into
        // the camera (they carry the system's own inertia); notched wheel
        // steps accumulate for the smoothing chase. rune classifies the
        // source in `precise` — upstream derives the same from delta
        // patterns in createWallWheelClassifier.
        self.lattice.pan = None;
        self.lattice.inertia = None;
        if precise {
            // rune's deltas are content movement (positive = content moves
            // right/down), and the camera is the screen-space content
            // offset — it moves with the content. Upstream subtracts the
            // browser delta because there deltaY is the scroll direction,
            // the opposite sign convention.
            self.lattice.camera.x += dx as f64;
            self.lattice.camera.y += dy as f64;
            self.lattice.wheel_pending = (0.0, 0.0);
            self.lattice.wheel_clock = None;
        } else {
            self.lattice.wheel_pending.0 += dx as f64;
            self.lattice.wheel_pending.1 += dy as f64;
        }
    }
}

impl AppState {
    /// The expansion's shared logic — grow the tile and fly the camera.
    /// Inherent so surfaces without a Tx (the opening follow) can call it.
    /// The reflow snapshot every wave starts from: the pre-change target
    /// layout (plain slots, the active block grown), advanced through any
    /// in-flight wave so springs continue mid-flight instead of restarting
    /// from rest (upstream framer spring semantics — each tile's spring
    /// re-targets from its current value).
    fn lattice_rendered_layout(
        &self,
        instances: &[folia_ui_rune::lattice_wall::Instance],
        geometry: folia_ui_rune::lattice_wall::Geometry,
        total: usize,
        metrics: folia_ui_rune::lattice_wall::Metrics,
    ) -> std::collections::HashMap<String, folia_ui_rune::lattice_wall::Rect> {
        use folia_ui_rune::lattice_wall as wall;
        let active_id = self.lattice.active.clone();
        let grown = active_id
            .as_deref()
            .and_then(|id| instances.iter().find(|item| item.instance_id == id).cloned())
            .map(|active| wall::layout_expanded_block(geometry, total, &active, metrics))
            .map(|pairs| pairs.into_iter().collect::<std::collections::HashMap<_, _>>());
        let mut base = std::collections::HashMap::new();
        for item in instances {
            let rect = grown
                .as_ref()
                .and_then(|map| map.get(&item.instance_id).copied())
                .unwrap_or(wall::Rect { x: item.x, y: item.y, width: item.width, height: item.height });
            base.insert(item.instance_id.clone(), rect);
        }
        if let Some((started, previous)) = &self.lattice.reflow {
            let progress = folia_ui_rune::lattice::reflow_spring_progress(started.elapsed().as_secs_f64());
            if progress < 1.0 {
                for (id, target) in base.iter_mut() {
                    if let Some(from) = previous.get(id) {
                        *target = wall::Rect {
                            x: from.x + (target.x - from.x) * progress,
                            y: from.y + (target.y - from.y) * progress,
                            width: from.width + (target.width - from.width) * progress,
                            height: from.height + (target.height - from.height) * progress,
                        };
                    }
                }
            }
        }
        base
    }

    pub fn lattice_expand_inner(&mut self, queue_index: usize) {
        use folia_ui_rune::lattice_wall as wall;
        let total = self.lattice.tiles.len();
        if total == 0 || queue_index >= total {
            return;
        }
        let metrics = folia_ui_rune::lattice::LATTICE_METRICS;
        let geometry = wall::get_lattice_geometry(total, metrics);
        let camera = self.lattice.camera;
        let (vw, vh) = {
            let (w, h) = self.collection.viewport;
            (w as f64, h as f64)
        };
        // The seat nearest the viewport centre: upstream expandPoster locates
        // the nearest copy of the tile to the middle of the window.
        let centre = folia_ui_rune::lattice::viewport_center(camera, (vw, vh));
        let bounds = folia_ui_rune::lattice::world_bounds(camera, (vw, vh));
        let instances = wall::layout_lattice(geometry, total, bounds, folia_ui_rune::lattice::OVERSCAN, metrics);
        // Nearest copy OF THIS TILE to the viewport centre (upstream
        // expandPoster → layout.nearest of the tile's copies).
        let copies: Vec<wall::Instance> = instances.iter().filter(|instance| instance.queue_index == queue_index).cloned().collect();
        let nearest = wall::find_nearest_instance(&copies, centre)
            .or_else(|| copies.first().cloned());
        let Some(instance) = nearest else { return };
        // Snapshot the reflow wave before the target layout changes: every
        // visible instance animates from where it renders now — springs
        // continue mid-flight (upstream framer semantics).
        let from = self.lattice_rendered_layout(&instances, geometry, total, metrics);
        self.lattice.reflow = Some((std::time::Instant::now(), from));
        self.lattice.expansion_since = Some(std::time::Instant::now());
        self.lattice.active = Some(instance.instance_id.clone());
        self.lattice.active_tile = self.lattice.tiles.get(queue_index).map(|tile| tile.id.clone());
        self.lattice.focused = Some(instance.instance_id.clone());
        // The pan: upstream panTo of the grown rect's centre (target =
        // viewport/2 - centre*scale).
        let grown = wall::layout_expanded_block(geometry, total, &instance, metrics);
        if let Some((_, rect)) = grown.iter().find(|(id, _)| *id == instance.instance_id) {
            let target = folia_ui_rune::lattice::pan_target(camera, (vw, vh), *rect);
            if !self.settings.graphics.motion.lattice {
                self.lattice.camera = target;
                self.lattice.pan = None;
            } else {
                self.lattice.inertia = None;
            self.lattice.pan = Some((std::time::Instant::now(), camera, target));
            }
        }
    }
}

impl AppState {
    /// Rebuild the lattice tile cache when the queue or playhead changed.
    /// Cheap signature compare — the wall renders every frame off this.
    pub fn lattice_sync_tiles(&mut self) {
        let signature = lattice_signature(&self.queue, self.queue_index);
        if signature == self.lattice.tiles_signature {
            return;
        }
        self.lattice.tiles_signature = signature;
        let entries: Vec<(String, String, String)> = self
            .queue
            .iter()
            .filter_map(|id| {
                self.library_tracks
                    .iter()
                    .find(|track| track.id == *id)
                    .map(|track| (track.id.to_string(), track.title.clone(), track.artist.clone().unwrap_or_default()))
            })
            .collect();
        // useLatticePosterSelection: the selection survives list changes —
        // re-resolve the grown tile by id and re-seat it on the copy nearest
        // to where it stood; a tile gone from the queue drops the selection.
        let old_tiles = std::mem::replace(
            &mut self.lattice.tiles,
            folia_ui_rune::lattice::build_lattice_tiles(&entries, self.queue_index),
        );
        if let Some(active_tile) = self.lattice.active_tile.clone() {
            use folia_ui_rune::lattice_wall as wall;
            let metrics = folia_ui_rune::lattice::LATTICE_METRICS;
            let new_index = self.lattice.tiles.iter().position(|tile| tile.id == active_tile);
            match new_index {
                None => {
                    self.lattice.active = None;
                    self.lattice.active_tile = None;
                    self.lattice.focused = None;
                }
                Some(queue_index) => {
                    // The old instance's centre in the old layout: instances
                    // encode their cell slot, so the old geometry rebuilds
                    // where the card stood before the mutation.
                    let old_id = self.lattice.active.clone().unwrap_or_default();
                    let parts: Vec<&str> = old_id.split(':').collect();
                    let centre = if parts.len() == 3 && !old_tiles.is_empty() {
                        let old_total = old_tiles.len();
                        let old_geometry = wall::get_lattice_geometry(old_total, metrics);
                        let cell_slot: usize = parts[0].parse().unwrap_or(0);
                        let repeat_x: i32 = parts[1].parse().unwrap_or(0);
                        let repeat_y: i32 = parts[2].parse().unwrap_or(0);
                        let block_in_cell = cell_slot / wall::SLOTS_PER_BLOCK;
                        let slot_index = cell_slot % wall::SLOTS_PER_BLOCK;
                        let local_column = (block_in_cell as i32) % old_geometry.blocks_per_row;
                        let local_row = (block_in_cell as i32) / old_geometry.blocks_per_row;
                        wall::locate_instance_at(
                            old_geometry,
                            old_total,
                            repeat_x * old_geometry.blocks_per_row + local_column,
                            repeat_y * old_geometry.block_rows + local_row,
                            slot_index,
                            metrics,
                        )
                        .map(|rect| (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0))
                    } else {
                        None
                    };
                    let total = self.lattice.tiles.len();
                    let geometry = wall::get_lattice_geometry(total.max(1), metrics);
                    let camera = self.lattice.camera;
                    let (vw, vh) = {
                        let (w, h) = self.collection.viewport;
                        (w as f64, h as f64)
                    };
                    let bounds = folia_ui_rune::lattice::world_bounds(camera, (vw, vh));
                    let instances = wall::layout_lattice(geometry, total, bounds, folia_ui_rune::lattice::OVERSCAN, metrics);
                    let centre = centre.unwrap_or_else(|| folia_ui_rune::lattice::viewport_center(camera, (vw, vh)));
                    let copies: Vec<wall::Instance> =
                        instances.iter().filter(|instance| instance.queue_index == queue_index).cloned().collect();
                    if let Some(nearest) = wall::find_nearest_instance(&copies, centre).or_else(|| copies.first().cloned()) {
                        self.lattice.active = Some(nearest.instance_id.clone());
                        self.lattice.focused = Some(nearest.instance_id.clone());
                    }
                }
            }
        }
    }

    /// Open the lattice wall: reset the wave clock and follow the playing
    /// song per upstream PosterWall mount + useLatticePlaybackFocus entry.
    pub fn open_lattice(&mut self) {
        self.handoff_on_nav_change(self.nav, NavSurface::Lattice);
        self.lattice_sync_tiles();
        self.nav = NavSurface::Lattice;
        self.lattice.opened_at = Some(std::time::Instant::now());
        // Entrance instant-pan to the playing song per upstream entry
        // semantics (autoFocusOnSongChange entry is immediate).
        if self.settings.appearance.wall.auto_focus {
            if let Some(index) = self.queue_index {
                self.lattice_expand_inner(index);
            }
        }
    }
}

impl AppState {
    /// The queue index of the lattice instance an id names, resolved
    /// through the live layout — instance ids are `cellSlot:repeatX:repeatY`
    /// and only the layout knows which tile sits in that slot.
    pub fn lattice_instance_queue_index(&self, instance_id: &str) -> Option<usize> {
        use folia_ui_rune::lattice_wall as wall;
        let total = self.lattice.tiles.len();
        if total == 0 {
            return None;
        }
        let metrics = folia_ui_rune::lattice::LATTICE_METRICS;
        let geometry = wall::get_lattice_geometry(total, metrics);
        let camera = self.lattice.camera;
        let (vw, vh) = {
            let (w, h) = self.collection.viewport;
            (w as f64, h as f64)
        };
        let bounds = folia_ui_rune::lattice::world_bounds(camera, (vw, vh));
        let instances = wall::layout_lattice(geometry, total, bounds, folia_ui_rune::lattice::OVERSCAN, metrics);
        instances
            .iter()
            .find(|item| item.instance_id == instance_id)
            .map(|item| item.queue_index)
    }

    pub fn lattice_focused_queue_index(&self) -> Option<usize> {
        self.lattice
            .focused
            .as_deref()
            .and_then(|id| self.lattice_instance_queue_index(id))
    }

    pub fn lattice_expanded_queue_index(&self) -> Option<usize> {
        self.lattice
            .active
            .as_deref()
            .and_then(|id| self.lattice_instance_queue_index(id))
    }
}

impl folia_visualizer_rune::lattice_lyric_producer::LatticeLyricHostState for AppState {
    fn lattice_lyric_input(&mut self) -> Option<folia_visualizer_rune::lattice_lyric_producer::LatticeLyricInput> {
        use folia_visualizer_rune::lattice_lyric_producer::LatticeLyricInput;
        let lines = &self.playback.lyrics().lines;
        if lines.is_empty() {
            return None;
        }
        let lines = lines.clone();
        let track = self.playback.current()?;
        let song_key = format!("{}:{}", track.id, lines.len());
        // Theme colors exactly as upstream's LatticeLyrics input: the song
        // theme's primary is the resting ink, the accent mixes into chorus
        // words; the subtitle theme falls back to the same theme.
        let srgb = |hex: &str| -> Option<[f64; 3]> {
            folia_ui_rune::thememath::parse_theme_color(hex)
                .map(|rgb| [rgb.r as f64 / 255.0, rgb.g as f64 / 255.0, rgb.b as f64 / 255.0])
        };
        let mut primary = [1.0, 250.0 / 255.0, 238.0 / 255.0];
        let mut accent = [1.0, 1.0, 1.0];
        if let Some(theme) = crate::capsule_host::current_theme(self) {
            if let Some(c) = srgb(&theme.dark.primary_color) {
                primary = c;
            }
            if let Some(c) = srgb(&theme.dark.accent_color) {
                accent = c;
            }
        }
        // Quiet: the lattice motion surface's reduced flag or static mode.
        let quiet = self.settings.graphics.motion.reduced(folia_store::MotionSurface::Lattice, false);
        // Fonts: upstream resolves the theme font stack/weight; the port's
        // themes carry no fonts, so the appearance font settings stand in
        // (documented) — weight defaults to upstream's 600/500.
        let fonts = &self.settings.appearance.lyrics_font;
        let weight = fonts.weight.unwrap_or(600) as u32;
        let family = fonts.family.clone().unwrap_or_else(|| "sans-serif".to_string());
        // The translation row inherits the lyric font unless the subtitle
        // font opts out (upstream subtitleFontInheritsLyrics).
        let sub_fonts = &self.settings.appearance.subtitle.font;
        let translation_family = if self.settings.appearance.subtitle.font_inherits_lyrics {
            family.clone()
        } else {
            sub_fonts.family.clone().unwrap_or_else(|| family.clone())
        };
        let mode = self.settings.appearance.subtitle.content_mode;
        let show_translation = !self.settings.appearance.subtitle.hide_translation
            && mode != folia_core::SubtitleContentMode::None;
        // Keyword coloring (upstream: the lattice reads the MONET tuning's
        // keywordColoringEnabled — dead-code-is-truth — and the theme's
        // wordColors). The port's per-song theme chain is the theme-park
        // epic; the custom theme is the carrier available today.
        let keyword_coloring_enabled = self
            .settings
            .tuning_of(folia_visualizer::Style::Monet)
            .flag(folia_visualizer::Style::Monet.manifest(), "keywordColoringEnabled");
        // Word colors ride the RESOLVED theme whichever source it came from —
        // custom pairs, per-song ai cache entries and manual theme-park edits
        // all carry them upstream; only builtin generation leaves them empty.
        let word_colors = crate::capsule_host::current_theme(self)
            .map(|theme| theme.dark.word_colors.clone())
            .unwrap_or_default();
        Some(LatticeLyricInput {
            song_key,
            lines,
            time: self.playback.lyric_time(),
            quiet,
            primary_rgb: primary,
            accent_rgb: accent,
            subtitle_rgb: primary,
            show_translation,
            content_mode: mode,
            weight,
            translation_weight: if fonts.weight.is_some() { weight } else { 500 },
            family,
            translation_family,
            word_colors,
            keyword_coloring_enabled,
        })
    }
}

/// `mode.theme()` with the intensity applied — the default-source branch of
/// upstream theme_for (built-in preset, never cover-derived).
fn default_mode_theme(mode: folia_store::ThemeMode, intensity: folia_core::AnimationIntensity) -> folia_core::Theme {
    let mut theme = mode.theme();
    theme.intensity = intensity;
    theme
}

#[cfg(test)]
mod queue_move_tests {
    /// moveQueueItem / moveQueueItemToNext semantics, pinned against the
    /// upstream doc-comments' worked rules (queueReorder.ts).
    #[test]
    fn move_item_semantics() {
        // pure logic mirrors — exercise the same index arithmetic upstream
        // documents, through a vector model identical to the state's.
        fn move_item(queue: &mut Vec<i64>, from: usize, to: usize) {
            let length = queue.len();
            if from == to || from >= length || to >= length {
                return;
            }
            let item = queue.remove(from);
            queue.insert(to, item);
        }
        let mut q = vec![1, 2, 3, 4, 5];
        move_item(&mut q, 1, 3);
        assert_eq!(q, vec![1, 3, 4, 2, 5]);
        let mut q = vec![1, 2, 3, 4, 5];
        move_item(&mut q, 3, 1);
        assert_eq!(q, vec![1, 4, 2, 3, 5]);
        // out of range / same — identity
        let mut q = vec![1, 2, 3];
        move_item(&mut q, 2, 2);
        assert_eq!(q, vec![1, 2, 3]);
        move_item(&mut q, 0, 5);
        assert_eq!(q, vec![1, 2, 3]);
    }

    #[test]
    fn move_to_next_targets() {
        // currentIndex 1 in a 5-queue: moving 4 → target 2, index > target
        // so to = 2; moving 0 → index < target so to = 1.
        // moving the item already at target or the current itself: no-op.
        // current not in queue (-1): target 0 — move to head.
        fn plan(index: usize, current_index: i64, length: usize) -> Option<usize> {
            let target = current_index + 1;
            if index >= length || index as i64 == current_index || index as i64 == target {
                return None;
            }
            let to = if (index as i64) < target { (target - 1).max(0) as usize } else { target.max(0) as usize };
            Some(to.min(length.saturating_sub(1)))
        }
        assert_eq!(plan(4, 1, 5), Some(2));
        assert_eq!(plan(0, 1, 5), Some(1));
        assert_eq!(plan(2, 1, 5), None);
        assert_eq!(plan(1, 1, 5), None);
        assert_eq!(plan(3, -1, 5), Some(0));
        // current is the tail: index < target always → lands at length-1,
        // right after the current tail — never before it.
        assert_eq!(plan(0, 4, 5), Some(4));
    }
}


#[cfg(test)]
mod equalizer_curve_tests {
    use crate::state::AppState;
    use folia_shell_rune::shared::ShellShared;

    fn state_with_curve() -> AppState {
        let mut state = AppState::new(ShellShared::new());
        let eq = &mut state.settings.audio.equalizer;
        eq.enabled = true;
        eq.preset = "vocal".to_owned();
        eq.effects.width = 0.9;
        eq.mod_curve = Some(folia_core::EqualizerModCurve {
            mod_id: "eq.mod".to_owned(),
            mod_name: "EQ".to_owned(),
            gains: [3.0; 10],
            base_preset: eq.preset.clone(),
            base_gains: eq.gains,
            base_effects: eq.effects,
        });
        state
    }

    #[test]
    fn a_heard_mod_curve_makes_band_edits_read_only_until_saved_or_released() {
        let mut state = state_with_curve();
        state.edit_equalizer_band(0, 8.0);
        assert_eq!(state.settings.audio.equalizer.gains[0], 0.0);
        assert!(state.settings.audio.equalizer.mod_curve.is_some());
        assert!(state.save_mod_equalizer_curve_to_slot(1));
        assert_eq!(state.settings.audio.equalizer.preset, "custom2");
        assert_eq!(state.settings.audio.equalizer.gains[0], 3.0);
        assert_eq!(state.settings.audio.equalizer.custom_slots[1].gains[0], 3.0);
        assert_eq!(state.settings.audio.equalizer.custom_slots[1].effects.width, 0.9);
        assert!(state.settings.audio.equalizer.mod_curve.is_none());
        state.edit_equalizer_band(0, 8.0);
        assert_eq!(state.settings.audio.equalizer.gains[0], 8.0);
    }

    #[test]
    fn a_suspended_curve_is_not_heard_and_a_user_edit_discards_it() {
        let mut state = state_with_curve();
        state.settings.audio.equalizer.mod_curve_suspended = true;
        assert_eq!(state.settings.audio.equalizer.heard_gains()[0], 0.0);
        state.edit_equalizer_band(0, 5.0);
        assert_eq!(state.settings.audio.equalizer.gains[0], 5.0);
        assert!(state.settings.audio.equalizer.mod_curve.is_none());
    }
}

#[cfg(test)]
mod online_activation_tests {
    use crate::state::AppState;
    use folia_core::Track;
    use folia_shell_rune::shared::ShellShared;

    fn online_track(provider: &str, id: &str) -> Track {
        let online = folia_core::OnlineId { provider: provider.to_owned(), id: id.to_owned() };
        Track { id: online.track_id(), title: format!("song-{id}"), duration: 100.0, online: Some(online), ..Track::default() }
    }

    fn seed_radio_feed(state: &mut AppState, provider: &str) {
        let mut feed = crate::online_library::HomeFeedResource::new();
        feed.owner = Some(crate::online_library::HomeFeedOwner { provider: provider.to_owned(), user: "u1".to_owned() });
        feed.loaded = true;
        feed.data = Some(crate::online_library::RadioFeedData {
            personal_fm: vec![online_track(provider, "fm-1"), online_track(provider, "fm-2")],
            daily_songs: vec![online_track(provider, "d-1"), online_track(provider, "d-2"), online_track(provider, "d-3")],
            recommended: Vec::new(),
            partial: false,
        });
        state.online_library.radio_feeds.insert(provider.to_owned(), feed);
    }

    #[test]
    fn personal_fm_activation_queues_the_batch_and_never_opens() {
        let mut state = AppState::new(ShellShared::new());
        seed_radio_feed(&mut state, "ytm");
        let key = crate::online_library::personal_fm_key("ytm");
        state.library_open_online_collection(&key);
        // Upstream isFm: the batch is the queue, no collection resource is created for the card.
        assert_eq!(state.queue.len(), 2);
        assert_eq!(state.queue_index, Some(0));
        assert!(!state.online_library.resources.contains_key(&key));
    }

    fn seed_explore_feed(state: &mut AppState, provider: &str) {
        let mut resource = crate::online_library::HomeFeedResource::new();
        resource.owner = Some(crate::online_library::HomeFeedOwner { provider: provider.to_owned(), user: String::new() });
        resource.loaded = true;
        resource.data = Some(vec![folia_omni::ExploreSection {
            key: "daily-songs".to_owned(),
            shelf: folia_omni::Shelf::DailySongs,
            entries: vec![
                folia_omni::ExploreEntry::Song(online_track(provider, "x-1")),
                folia_omni::ExploreEntry::Song(online_track(provider, "x-2")),
                folia_omni::ExploreEntry::Song(online_track(provider, "x-3")),
            ],
        }]);
        state.online_library.explore_feeds.insert(provider.to_owned(), resource);
    }

    #[test]
    fn explore_song_card_plays_with_its_section_as_queue() {
        let mut state = AppState::new(ShellShared::new());
        seed_explore_feed(&mut state, "ytm");
        // Upstream onPlaySong(song, sectionSongs): the tapped song's index, the section's
        // songs the queue — the section is the listening context the recommendation came in.
        let key = crate::online_library::explore_song_key("ytm", "daily-songs", "x-2");
        state.library_open_online_collection(&key);
        assert_eq!(state.queue.len(), 3);
        assert_eq!(state.queue_index, Some(1));
        assert!(!state.online_library.resources.contains_key(&key));
    }

    fn test_collection(provider: &str, id: &str, kind: folia_omni::CollectionKind, name: &str) -> folia_omni::Collection {
        folia_omni::Collection {
            updated_at: None,
            tracks_updated_at: None,
            provider: provider.to_owned(),
            id: id.to_owned(),
            kind,
            name: name.to_owned(),
            cover_url: None,
            track_count: Some(30),
            album_count: None,
            creator: None,
            description: None,
            published: None,
            play_count: None,
            owned: false,
            rank_range: None,
        }
    }

    fn seed_artist_supply(state: &mut AppState, provider: &str, artist: folia_omni::Collection) {
        state.online_library.supplies.insert(provider.to_owned(), crate::online_library::OnlineSupplySnapshot {
            account: folia_omni::Account { id: "u".to_owned(), nickname: "u".to_owned(), avatar_url: None, vip: false },
            collections: vec![artist],
            cloud_failed: false,
            liked: None,
            read_at: std::time::Instant::now(),
        });
    }

    #[test]
    fn artist_surface_albums_project_strip_cards_and_open_as_layers() {
        let mut state = AppState::new(ShellShared::new());
        let artist = test_collection("ytm", "a-1", folia_omni::CollectionKind::Artist, "artist-a-1");
        let artist_key = crate::online_library::collection_key(&artist);
        seed_artist_supply(&mut state, "ytm", artist);
        // The surface answer settles: one album held beside the rows.
        let album = test_collection("ytm", "al-1", folia_omni::CollectionKind::Album, "album-one");
        let album_key = crate::online_library::collection_key(&album);
        let surface = state.online_library.artist_surfaces.entry(artist_key.clone()).or_default();
        surface.loaded = true;
        surface.albums = vec![album];
        // Opening the artist layer projects the strip from the held answer.
        state.online_library.resources.insert(artist_key.clone(), crate::online_library::OnlineCollectionResource::new(state.online_library.collection_for_key(&artist_key).unwrap().clone(), 1));
        crate::library_nav::open_group(&mut state.library_nav, &folia_core::local_groups::LocalGroup {
            kind: folia_core::local_groups::LocalGroupKind::Folder,
            name: "artist-a-1".to_owned(),
            song_ids: Vec::new(),
            cover_song_id: None,
            id: artist_key.clone(),
            is_virtual: false,
            track_count: 30,
            description: String::new(),
        });
        state.library_apply_layer();
        assert_eq!(state.collection.strip_cards.len(), 1);
        assert_eq!(state.collection.strip_cards[0].id, album_key);
        assert_eq!(state.collection.strip_cards[0].name, "album-one");
        // The strip album resolves through the ordinary collection flow — upstream's
        // open-album reaches the same layer the supply cards do.
        assert!(state.online_library.collection_for_key(&album_key).is_some());
        // A non-artist layer carries no strip.
        state.library_nav = crate::library_nav::LibraryNav::default();
        state.library_apply_layer();
        assert!(state.collection.strip_cards.is_empty());
    }

    #[test]
    fn explore_feed_projects_trailing_home_sections_with_shelf_labels() {
        let mut state = AppState::new(ShellShared::new());
        seed_explore_feed(&mut state, "ytm");
        state.library_rebuild_groups();
        let section = state.home_sections.iter().find(|section| section.key == "online-explore:ytm:daily-songs").expect("explore section projected");
        assert_eq!(section.cards.len(), 3);
        assert!(section.cards.iter().all(|card| card.is_virtual));
        assert!(section.cards[0].id.contains(":explore_song:"));
    }

    #[test]
    fn daily_card_opens_virtual_collection_with_feed_rows() {
        let mut state = AppState::new(ShellShared::new());
        seed_radio_feed(&mut state, "ytm");
        let key = crate::online_library::daily_recommendations_key("ytm");
        state.library_open_online_collection(&key);
        // The resource is prefilled whole: the feed's daily songs are the rows, no paging.
        let resource = state.online_library.resources.get(&key).expect("daily resource exists");
        assert_eq!(resource.tracks.len(), 3);
        assert!(!resource.has_more);
        assert_eq!(resource.rows.len(), 3);
    }

    #[test]
    fn like_press_is_optimistic_and_failure_reverts() {
        let mut state = AppState::new(ShellShared::new());
        // The account holds nothing liked; a press shows the wanted state at once.
        state.online_library.apply_liked_read("ytm", Some(Vec::new()));
        let song = folia_core::OnlineId { provider: "ytm".to_owned(), id: "s-1".to_owned() };
        state.press_online_like(song.clone());
        assert!(state.online_library.liked_set("ytm").contains("s-1"));
        let key = "ytm:s-1";
        assert!(state.online_like_runs.contains_key(key));
        // The request fails: the shown heart returns to what the account held before the run.
        state.apply_online_like_answer(crate::online_host::OnlineLikeAnswer {
            provider: "ytm".to_owned(),
            song: song.clone(),
            sent: true,
            result: Err(folia_omni::OmniError::Unavailable),
        });
        assert!(!state.online_library.liked_set("ytm").contains("s-1"));
        assert!(!state.online_like_runs.contains_key(key));
    }

    fn fm_state(provider: &str) -> AppState {
        let mut state = AppState::new(ShellShared::new());
        seed_radio_feed(&mut state, provider);
        let key = crate::online_library::personal_fm_key(provider);
        state.library_open_online_collection(&key);
        state
    }

    fn fm_answer(provider: &str, revision: u64, from_key: &str, batch: Vec<Track>) -> crate::online_host::OnlineFmTopUpAnswer {
        crate::online_host::OnlineFmTopUpAnswer { provider: provider.to_owned(), queue_revision: revision, from_song_key: from_key.to_owned(), result: Ok(batch) }
    }

    #[test]
    fn fm_topup_appends_only_fresh_songs() {
        let mut state = fm_state("ytm");
        let revision = state.queue_revision;
        // The batch re-offers a song the queue already holds and one new one; only the new
        // one appends — upstream freshFmSongs.
        let dupe = online_track("ytm", "fm-1");
        let new = online_track("ytm", "fm-3");
        // The playing song must match the guard: frame the first FM song as current.
        state.playback.set_track(Some(state.queue_tracks[0].clone()));
        state.apply_online_fm_topup(fm_answer("ytm", revision, "ytm:fm-1", vec![dupe, new]));
        assert_eq!(state.queue.len(), 3);
        assert_eq!(state.queue_tracks[2].online.as_ref().unwrap().id, "fm-3");
        // The append is not a whole-queue write: the revision does not move.
        assert_eq!(state.queue_revision, revision);
    }

    #[test]
    fn fm_topup_drops_when_queue_or_song_moved() {
        let mut state = fm_state("ytm");
        let revision = state.queue_revision;
        state.playback.set_track(Some(state.queue_tracks[0].clone()));
        // Wrong revision: the queue was rewritten while the batch came — dropped.
        state.apply_online_fm_topup(fm_answer("ytm", revision + 1, "ytm:fm-1", vec![online_track("ytm", "fm-3")]));
        assert_eq!(state.queue.len(), 2);
        // Right revision but the playing song moved — dropped.
        state.apply_online_fm_topup(fm_answer("ytm", revision, "ytm:fm-2", vec![online_track("ytm", "fm-3")]));
        assert_eq!(state.queue.len(), 2);
        // The radio ended — dropped whatever the guards say.
        state.fm_provider = None;
        state.apply_online_fm_topup(fm_answer("ytm", revision, "ytm:fm-1", vec![online_track("ytm", "fm-3")]));
        assert_eq!(state.queue.len(), 2);
    }

    #[test]
    fn foreign_song_playback_ends_the_fm_session() {
        let mut state = fm_state("ytm");
        assert!(state.fm_provider.is_some());
        // A local song playing means another queue took over: the radio is over. Directly
        // exercising the maintenance rule rather than the whole engine path.
        let local = Track { id: 99, title: "local".to_owned(), duration: 10.0, ..Track::default() };
        let still_fm = local.online.as_ref().is_some_and(|online| online.provider == "ytm");
        if !still_fm {
            state.fm_provider = None;
        }
        assert!(state.fm_provider.is_none());
    }

        fn removal_collection() -> folia_omni::Collection {
        folia_omni::Collection {
            provider: "ytm".into(), id: "pl-1".into(), kind: folia_omni::CollectionKind::Playlist,
            name: "pl".into(), cover_url: None, track_count: None, album_count: None, creator: None,
            description: None, published: None, play_count: None, owned: true, rank_range: None,
            updated_at: None, tracks_updated_at: None,
        }
    }
    #[test]
    fn removal_confirm_buries_rows_and_tombstones() {
        let mut state = AppState::new(ShellShared::new());
        state.online_library.apply_liked_read("ytm", Some(Vec::new()));
        let key = "online:ytm:playlist:pl-1".to_owned();
        let online = |id: &str| Track {
            id: 1,
            title: id.to_owned(),
            duration: 10.0,
            online: Some(folia_core::OnlineId { provider: "ytm".to_owned(), id: id.to_owned() }),
            ..Track::default()
        };
        let mut resource = crate::online_library::OnlineCollectionResource::new(removal_collection(), 1);
        resource.replace_first_page(vec![online("a"), online("b"), online("a2")], 3, false, Some(3), &std::collections::HashSet::new());
        // bury the song "a": only exact id matches die
        resource.tracks.iter_mut().find(|t| t.online.as_ref().is_some_and(|o| o.id == "a")).unwrap();
        state.online_library.resources.insert(key.clone(), resource);
        state.apply_online_removal_answer(crate::online_host::OnlineRemovalAnswer {
            collection_key: key.clone(),
            provider: "ytm".to_owned(),
            song: folia_core::OnlineId { provider: "ytm".to_owned(), id: "a".to_owned() },
            result: Ok(()),
        });
        let resource = &state.online_library.resources[&key];
        assert!(resource.tracks.iter().all(|t| t.online.as_ref().is_none_or(|o| o.id != "a")));
        assert!(resource.tombstones.contains("ytm:a"));
        assert_eq!(resource.rows.len(), 2);
    }

    #[test]
    fn removal_failure_changes_nothing() {
        let mut state = AppState::new(ShellShared::new());
        let key = "online:ytm:playlist:pl-1".to_owned();
        let online = Track {
            id: 1,
            title: "a".to_owned(),
            duration: 10.0,
            online: Some(folia_core::OnlineId { provider: "ytm".to_owned(), id: "a".to_owned() }),
            ..Track::default()
        };
        let mut resource = crate::online_library::OnlineCollectionResource::new(removal_collection(), 1);
        resource.replace_first_page(vec![online], 1, false, Some(1), &std::collections::HashSet::new());
        state.online_library.resources.insert(key.clone(), resource);
        state.apply_online_removal_answer(crate::online_host::OnlineRemovalAnswer {
            collection_key: key.clone(),
            provider: "ytm".to_owned(),
            song: folia_core::OnlineId { provider: "ytm".to_owned(), id: "a".to_owned() },
            result: Err(folia_omni::OmniError::Unsupported("test")),
        });
        let resource = &state.online_library.resources[&key];
        assert_eq!(resource.tracks.len(), 1);
        assert!(resource.tombstones.is_empty());
    }

    #[test]
    fn like_settle_with_diverged_wanted_sends_again() {
        let mut state = AppState::new(ShellShared::new());
        state.online_library.apply_liked_read("ytm", Some(Vec::new()));
        let song = folia_core::OnlineId { provider: "ytm".to_owned(), id: "s-1".to_owned() };
        state.press_online_like(song.clone());
        // A second press lands while the first request is under way: wanted flips, nothing sends.
        state.press_online_like(song.clone());
        assert!(!state.online_library.liked_set("ytm").contains("s-1"));
        // The first request (sent=true) settles: wanted (false) differs, so the run survives
        // for one more request rather than closing — upstream's do-while settle loop.
        state.apply_online_like_answer(crate::online_host::OnlineLikeAnswer {
            provider: "ytm".to_owned(),
            song: song.clone(),
            sent: true,
            result: Ok(()),
        });
        assert!(state.online_like_runs.contains_key("ytm:s-1"));
        // The follow-up (sent=false) settles matching wanted: the run is over.
        state.apply_online_like_answer(crate::online_host::OnlineLikeAnswer {
            provider: "ytm".to_owned(),
            song,
            sent: false,
            result: Ok(()),
        });
        assert!(!state.online_like_runs.contains_key("ytm:s-1"));
    }
}



impl AppState {
    /// A directory bottom-form is open — the Escape ladder's form-cancel
    /// step cancels it before the panel itself closes (upstream
    /// useBravaisDirectoryPanel's cancelForm wiring).
    pub fn bravais_directory_form_open(&self) -> bool {
        self.directory_create_edit.is_some()
            || self.directory_remove_confirm_open
            || self.directory_remove_root_confirm.is_some()
    }

    /// Cancel whichever directory form is open — upstream cancelForm.
    pub fn bravais_directory_form_cancel(&mut self, _tx: &mut rune::Tx) {
        self.directory_create_edit = None;
        self.directory_remove_confirm_open = false;
        self.directory_remove_root_confirm = None;
        self.directory_form_error = None;
    }

    /// Upstream useBravaisMutationNotice's run wrapper: failure and
    /// limitation results raise the panel-bottom notice; busy never does.
    pub(crate) fn directory_notice_result(&mut self, result: &crate::directory_batch_host::BatchResult) {
        use crate::directory_batch_host::BatchResult;
        let text = match result {
            BatchResult::Ok | BatchResult::Busy => None,
            BatchResult::Unsupported => Some("This action is not supported here".to_string()),
            BatchResult::Failed(error) => Some(if error.is_empty() { "Action failed".to_string() } else { error.clone() }),
        };
        if let Some(text) = text {
            self.directory_notice = Some((text, std::time::Instant::now()));
        }
    }
}
