//! The command palette, slice 1: open/close semantics, ranked matching, and
//! the first command set (volume + transport), ported from upstream's
//! `src/components/command-palette/`. What this slice deliberately leaves out
//! is documented in RUNE-MIGRATION.md: the pinyin search index, recents and
//! frequency tracking, queue search, `:` execute mode, custom shortcuts, and
//! the remaining ~20 command groups. The ranking tiers and the open/hotkey
//! semantics are upstream-exact for what is included.

use crate::state::AppState;

/// Upstream caps the list at ten rows.
const MAX_MATCHES: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteCommandId {
    Queue,
    ImportLibraryFolder,
    NavigateHome,
    HomePlaylists,
    HomeFolia,
    LocatePlayingSong,
    ScratchpadToggle,
    ScratchpadCollectCurrent,
    MachiCameraBar,
    NavigatePlayer,
    OpenStagePlayer,
    NavigateLattice,
    LyricStaffPolicyCycle,
    LyricStaffAbsorbCycle,
    ToggleFullscreen,
    ClearQueue,
    SleepTimer,
    FmMode,
    OpenSettings(crate::settings_ui::SettingsSection),
    /// Settings navigation with an upstream anchor id: the section opens
    /// today; the anchor is recorded for the settings surface to scroll to
    /// once its rows carry anchor groups (upstream settingsAnchorModel.ts).
    OpenSettingsAnchor(crate::settings_ui::SettingsSection, Option<&'static str>),
    AutomixToggle,
    StemMixerToggle,
    StemMixerKaraoke,
    StemMixerVocals,
    StemMixerReset,
    TransitionModeCrossfade,
    TransitionModeAutomix,
    Volume,
    Play,
    Pause,
    Next,
    Previous,
    ToggleLoop,
    TogglePureMusic,
    MatchLyrics,
    AddToPlaylist,
    SearchOnline,
    FilterView,
    SignInOnline,
    SongNotesMarkMoment,
    SongNotesWrite,
    ThemeGenerateCurrent,
    ThemeQuickEditor,
    ThemeSourceAi,
    ThemeSourceCover,
    VolumeUp,
    VolumeDown,
    QueueKeepOpen,
    SwitchVisualizer(&'static str),
    BackgroundMode(&'static str),
    LatentVariant(&'static str),
    MonetLayout(bool),
    RandomPerSong,
    ExportLyricsFia,
    ExportLyricsLrc,
    CopyObsCss,
    ToggleNeteaseScrobble,
    ToggleAutoAiSegmentation,
    ToggleKeepProviderWordTiming,
    ToggleUiZoom,
    ToggleBackgroundThrottling,
    ToggleCloseToTray,
    ToggleFollowSystemReducedMotion,
    ToggleTitlebarSide,
    ToggleFullscreenButton,
    ToggleReduceLatticeMotion,
    ToggleHomeCardPosition,
    ToggleTranscodeFallback,
    ToggleSubtitleBackground,
    ToggleBottomSubtitleOverlay,
    CycleSubtitleContentMode,
    TogglePlayerBackButton,
    ToggleTrackSwitchButtons,
    ToggleMainWindowTitlebar,
    TogglePlayerHeaderBlur,
    ToggleHifiExclusive,
    ToggleHifiNavidrome,
    TogglePonderTouchButton,
    ToggleRemoteHideTitlebar,
    ToggleRemoteExpandCover,
    ToggleRemoteTextShade,
    ToggleRemoteLyricPairs,
    ToggleGlowBlurQuantize,
    ToggleLibraryWallHomeFinite,
    ToggleLibraryWallStackEdges,
    ToggleLibraryWallCollectionTilt,
    LibrarySuitePicker,
    LibrarySuiteBravais,
    LibrarySuiteGrid,
    ToggleLocalLibraryAutoScan,
    ToggleScratchpadHandle,
    LanguageSystem,
    LanguageEn,
    LanguageZhCn,
    LanguageZhTw,
    LanguageIn,
    LanguageVi,
    EntryViewPlayer,
    EntryViewLattice,
    EntryViewStay,
    PonderHintsAlways,
    PonderHintsUnseen,
    PonderHintsOff,
    ToggleVoiceInputPause,
    TogglePreventDisplaySleep,
    ToggleCommunityMods,
    UiZoomIn,
    UiZoomOut,
    ToggleTransitionPerformance,
    ToggleNativeMacFullscreen,
    ToggleNativeMacTrafficLights,
    PlayPauseToggle,
    ToggleDaylight,
    TogglePlaybackFade,
    ToggleAutoPlayOnLaunch,
    ToggleShuffleRoundNoRepeat,
    ToggleChorusMarker,
    ToggleAutoSkipUnplayable,
    ToggleTransparent,
    ToggleCursorAutoHide,
    ToggleCursorIdleHide,
    WallSeamClear,
    WallBackdropLyrics,
    WallBackdropBlur,
    GridFullBleed,
    GridSquareCards,
    WallForm,
    WallHideUpcoming,
    WallVignette,
    WallBadgeCurrentOnly,
    WallAutoFocus,
    NebbiaBehindCycle,
    NebbiaGlassCycle,
    SceneCinema,
    SceneExit,
    SceneRoomSound,
    SceneRoomHeadphones,
    SceneRoomSpeakers,
    SmartBeatToggle,
    SmartBeatOff,
    SmartBeatCached,
    SmartBeatOn,
    ReplayGainOff,
    ReplayGainTrack,
    ReplayGainAlbum,
    ReplayGainAuto,
    OpenEqualizer,
    SoundMode(&'static str),
    ReleaseModEqualizerCurve,
    Shuffle,
    ToggleLike,
    ToggleMute,
    /// Commands from the upstream surface groups whose execution and
    /// availability live in `surface_commands` / `surface_catalog`.
    SurfaceAction(&'static str),
    /// A command mirrored from `folium.registries.commands`; the string is
    /// the registry id `mod-id:command-name`, interned for the process.
    FoliumCommand(&'static str),
}

/// Interned renderer representation of one registered Folium command. Upstream
/// mutates `COMMAND_PALETTE_COMMANDS`; the rune palette instead interns the
/// immutable command rows and appends them at ranking time. Registration count
/// is bounded by the mods the user enables, so leaking the interned rows is the
/// price of keeping the existing `'static` command registry representation.
fn interned_folium_command(command: &crate::mod_runtime::ModCommandSummary, language: &str) -> &'static PaletteCommand {
    static INTERNED: std::sync::OnceLock<std::sync::Mutex<std::collections::BTreeMap<String, &'static PaletteCommand>>> = std::sync::OnceLock::new();
    let cache_key = format!("{}|{}|{}|{}|{:?}|{}", command.id, language, command.label, command.description, command.keywords, command.params.len());
    let cache = INTERNED.get_or_init(|| std::sync::Mutex::new(std::collections::BTreeMap::new()));
    if let Some(command) = cache.lock().unwrap_or_else(|error| error.into_inner()).get(&cache_key) {
        return command;
    }
    let name = command.id.rsplit_once(':').map(|(_, name)| name).unwrap_or(&command.id);
    let title = folia_mods::resolve_folium_label(Some(&command.label), language, name);
    let description = folia_mods::resolve_folium_label(Some(&command.description), language, &command.mod_id);
    let palette_id = format!("folium:{}", command.id);
    let mut keyword_texts: Vec<String> = Vec::new();
    if let Some(object) = command.label.as_object() {
        keyword_texts.extend(object.values().filter_map(serde_json::Value::as_str).map(str::to_owned));
    }
    keyword_texts.extend(command.keywords.iter().cloned());
    keyword_texts.push(name.to_owned());
    keyword_texts.push(command.mod_id.clone());
    let keywords: Vec<&'static str> = keyword_texts
        .into_iter()
        .map(|keyword| &*Box::leak(keyword.into_boxed_str()))
        .collect();
    let interned = Box::leak(Box::new(PaletteCommand {
        id: PaletteCommandId::FoliumCommand(Box::leak(command.id.clone().into_boxed_str())),
        upstream_id: Box::leak(palette_id.into_boxed_str()),
        title: Box::leak(title.into_boxed_str()),
        description: Box::leak(description.into_boxed_str()),
        keywords: Box::leak(keywords.into_boxed_slice()),
        execute_shortcut: None,
        requires_input: !command.params.is_empty(),
    }));
    cache.lock().unwrap_or_else(|error| error.into_inner()).insert(cache_key, interned);
    interned
}

/// The static registry plus the currently registered Folium commands, appended
/// in registry order exactly as upstream's palette sync pushes them.
pub fn available_commands(state: &AppState) -> Vec<&'static PaletteCommand> {
    let mut out: Vec<&'static PaletteCommand> = COMMANDS.iter().collect();
    if state.settings.desktop.mod_system_enabled
        && let Some(mods) = state.mods.as_ref()
    {
        let language = state.i18n.language().code();
        out.extend(mods.snapshot().commands.iter().map(|command| interned_folium_command(command, language)));
    }
    out
}

impl PaletteCommandId {
    /// Upstream command group label (settingsCommands.ts / playbackCommands.ts
    /// `group` field): shown uppercase on the row, 10px tracking-widest.
    /// Assignments follow the upstream file each command was ported from.
    pub fn group(&self) -> &'static str {
        use PaletteCommandId as P;
        match self {
            P::Play | P::Pause | P::PlayPauseToggle | P::Next | P::Previous | P::Volume
            | P::VolumeUp | P::VolumeDown | P::ToggleLoop | P::TogglePureMusic | P::ClearQueue
            | P::Queue | P::QueueKeepOpen | P::SleepTimer | P::FmMode | P::AutomixToggle
            | P::StemMixerToggle | P::StemMixerKaraoke | P::StemMixerVocals | P::StemMixerReset
            | P::TransitionModeCrossfade | P::TransitionModeAutomix | P::TogglePlaybackFade
            | P::ToggleAutoPlayOnLaunch | P::ToggleShuffleRoundNoRepeat | P::ToggleChorusMarker
            | P::ToggleAutoSkipUnplayable => "playback",
            P::NavigateHome | P::NavigatePlayer | P::OpenStagePlayer | P::NavigateLattice
            | P::HomePlaylists | P::HomeFolia
            | P::LocatePlayingSong | P::ToggleFullscreen | P::ImportLibraryFolder => "navigation",
            P::SurfaceAction(id) => crate::surface_commands::group(id),
            P::SwitchVisualizer(..) | P::BackgroundMode(..) | P::LatentVariant(..) | P::MonetLayout(..)
            | P::RandomPerSong | P::LyricStaffPolicyCycle | P::LyricStaffAbsorbCycle
            | P::WallBackdropLyrics | P::WallBackdropBlur => "visualizer",
            P::SearchOnline | P::FilterView | P::SignInOnline | P::AddToPlaylist | P::MatchLyrics => "search",
            P::ScratchpadToggle | P::ScratchpadCollectCurrent | P::MachiCameraBar
            | P::SongNotesMarkMoment | P::SongNotesWrite | P::ThemeGenerateCurrent
            | P::ThemeQuickEditor | P::ExportLyricsFia | P::ExportLyricsLrc | P::CopyObsCss => "panel",
            _ => "settings",
        }
    }
}

#[derive(Clone, Copy)]
pub struct PaletteCommand {
    pub id: PaletteCommandId,
    /// Upstream command id, kept for the audit trail.
    pub upstream_id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub keywords: &'static [&'static str],
    pub execute_shortcut: Option<char>,
    pub requires_input: bool,
}

/// The registry order follows upstream's playbackCommands.ts for the included
/// entries; titles and keywords are the upstream strings verbatim.
macro_rules! settings_command {
    ($section:expr, $upstream:literal, $title:literal, $desc:literal, $keywords:expr) => {
        settings_command!($section, $upstream, $title, $desc, $keywords, None)
    };
    ($section:expr, $upstream:literal, $title:literal, $desc:literal, $keywords:expr, $shortcut:expr) => {
        PaletteCommand {
            id: PaletteCommandId::OpenSettings($section),
            upstream_id: $upstream,
            title: $title,
            description: $desc,
            keywords: $keywords,
            execute_shortcut: $shortcut,
            requires_input: false,
        }
    };
}

use crate::settings_ui::SettingsSection as Sec;

/// The settings-navigation commands of upstream settingsCommands.ts, one per
/// settings subview — titles and keywords verbatim, the `options` hub entry
/// opening the General page as the settings landing.
const CORE_COMMANDS: &[PaletteCommand] = &[
    PaletteCommand {
        id: PaletteCommandId::Queue,
        upstream_id: "queue",
        title: "Queue",
        description: "Search the current play queue",
        keywords: &["播放队列", "队列搜索"],
        execute_shortcut: Some('q'),
        requires_input: true,
    },
    PaletteCommand {
        id: PaletteCommandId::LyricStaffPolicyCycle,
        upstream_id: "lyric-staff-policy-cycle",
        title: "Opening credits handling",
        description: "Cycle how the credit block at the start of the lyrics is handled",
        keywords: &["opening credits", "staff credits", "lyric credits", "credits", "制作人员", "署名", "开头署名", "前奏署名"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::LyricStaffAbsorbCycle,
        upstream_id: "lyric-staff-absorb-cycle",
        title: "Opening credits absorb mode",
        description: "Cycle whether neighbouring lines are folded into the credit block",
        keywords: &["absorb", "absorb neighbouring lines", "lyric credits absorb", "吸收相邻行", "吸收", "署名吸收", "前奏吸收", "xsh"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleFullscreen,
        upstream_id: "browser-fullscreen",
        title: "Fullscreen",
        description: "Toggle fullscreen",
        keywords: &["full screen", "f11", "fullscreen", "全屏"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ClearQueue,
        upstream_id: "playback-clear-queue",
        title: "Clear queue",
        description: "Remove all songs from the current play queue",
        keywords: &["empty queue", "clear playlist", "remove all songs", "清空队列", "清空播放队列", "清除队列"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SleepTimer,
        upstream_id: "sleep-timer",
        title: "Sleep timer",
        description: "Pause playback after a chosen duration",
        keywords: &["auto close", "auto quit", "shutdown timer", "定时关闭", "睡眠定时", "自动关闭", "到时关闭", "倒计时退出"],
        execute_shortcut: None,
        requires_input: true,
    },
    // Upstream fmModeCommand.ts verbatim: the row shows the in-effect selection and the
    // input phase is the mode/scene picker.
    PaletteCommand {
        id: PaletteCommandId::FmMode,
        upstream_id: "playback-fm-mode",
        title: "Personal FM mode",
        description: "Switch the Personal FM mode or scene",
        keywords: &["fm mode", "fm scene", "radio mode", "私人 fm 模式", "私人fm模式", "fm 模式", "fm模式", "私人电台", "电台模式", "场景电台", "sirenfmmoshi", "sirenfm", "fmmoshi", "srfmms", "srfm", "fmms"],
        execute_shortcut: None,
        requires_input: true,
    },
    settings_command!(Sec::General, "settings-options", "Open Options", "Open the options center", &["settings", "options", "设置", "选项"], Some('o')),
    settings_command!(Sec::Appearance, "settings-appearance", "Appearance settings", "Open visual and appearance settings", &["appearance", "visual settings", "外观", "视觉"]),
    settings_command!(Sec::General, "settings-general", "General settings", "Open general app preferences", &["general", "language settings", "locale", "通用", "语言"]),
    settings_command!(Sec::Playback, "settings-playback", "Playback settings", "Open playback behavior settings", &["playback", "播放", "播放设置"]),
    settings_command!(Sec::Lyrics, "settings-lyrics", "Lyrics settings", "Open lyrics settings", &["lyrics", "lyric settings", "歌词", "歌词设置"]),
    settings_command!(Sec::Player, "settings-player", "Player settings", "Open player window settings", &["player", "player window", "播放器", "播放器设置"]),
    settings_command!(Sec::Desktop, "settings-desktop", "Desktop settings", "Open desktop app settings", &["desktop", "electron", "桌面", "桌面端"]),
    settings_command!(Sec::Shortcuts, "settings-interaction", "Interaction settings", "Open keyboard, shortcut and grid interaction settings", &["interaction", "keyboard", "hotkey", "交互", "快捷键设置"]),
    settings_command!(Sec::Storage, "settings-storage", "Storage settings", "Open cache and storage settings", &["storage", "cache", "存储", "缓存"]),
    settings_command!(Sec::Integration, "settings-integration", "Integration settings", "Open Stage, Now Playing, and Navidrome settings", &["integration", "stage", "now playing", "navidrome settings", "集成", "连接"]),
    settings_command!(Sec::Sources, "settings-sources", "Sources settings", "Open the online sources settings", &["sources", "online sources", "providers", "音源", "音源设置"]),
    settings_command!(Sec::Remote, "settings-remote", "Remote Control settings", "Open the Remote Control window settings", &["remote control", "remote window", "mini player", "遥控窗口", "遥控窗口设置", "妙控窗", "迷你播放器"]),
    settings_command!(Sec::Graphics, "settings-graphics", "Graphics settings", "Open graphics and rendering settings", &["graphics", "rendering", "gpu", "图形", "图形设置"]),
    settings_command!(Sec::Ai, "settings-ai", "AI settings", "Open AI settings", &["ai", "llm", "人工智能"]),
    settings_command!(Sec::About, "settings-about", "About", "Open the about page", &["about", "version", "关于"]),
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Playback, Some("hifiEngine")),
        upstream_id: "hifi-settings",
        title: "Playback engine settings",
        description: "Open the playback engine settings: Web Audio or mpv, and mpv\\'s output device, exclusive mode and DSD",
        keywords: &["hifi", "mpv", "playback engine", "web audio", "bit perfect", "dsd", "dop", "exclusive mode", "audio device", "播放引擎", "原生直通", "独占模式", "输出设备", "直通设置"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Ai, Some("electronSettings")),
        upstream_id: "settings-ai-provider",
        title: "AI provider settings",
        description: "Choose an AI provider and model",
        keywords: &["model connection", "api key", "模型设置", "供应商", "密钥", "deepseek", "kimi", "glm", "qwen", "通义", "智谱"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Storage, Some("allSettingsTitle")),
        upstream_id: "settings-all-settings",
        title: "All settings",
        description: "Save every portable setting as one file, or take one",
        keywords: &["export settings", "import settings", "settings file", "backup settings", "导出设置", "导入设置", "设置备份", "全部设置"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Remote, Some("alphaVideoExport")),
        upstream_id: "settings-alpha-video-export",
        title: "Transparent video export",
        description: "Choose the ffmpeg the transparent video export uses and see which formats it can write",
        keywords: &["ffmpeg", "transparent video", "alpha", "prores", "vp9", "export video", "透明视频导出", "透明导出", "选择 ffmpeg", "带透明通道"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Playback, Some("audioOutputSettings")),
        upstream_id: "settings-audio-output",
        title: "Audio output",
        description: "Jump to the audio output device and format settings",
        keywords: &["output device", "audio device", "sound card", "输出设备"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Home, Some("bravaisSettings")),
        upstream_id: "settings-bravais",
        title: "Bravais wall settings",
        description: "Jump to the settings that only apply to the Bravais wall",
        keywords: &["bravais settings", "wall settings", "bravais", "Bravais 墙面", "墙面分组"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Shortcuts, Some("customShortcut")),
        upstream_id: "settings-custom-shortcut",
        title: "Custom shortcuts",
        description: "Jump to the custom keyboard shortcut bindings",
        keywords: &["keybinding", "rebind", "hotkey", "自定义快捷键"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Integration, Some("discordRichPresence")),
        upstream_id: "settings-discord-presence",
        title: "Discord playback status",
        description: "Open Discord Rich Presence settings",
        keywords: &["discord", "rich presence", "discord presence", "playing status", "播放状态", "discord状态", "discordzhuangtai", "dc"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Lyrics, None),
        upstream_id: "settings-global-lyric-offset",
        title: "Global timing offset",
        description: "Calibrate lyric timing against Bluetooth or device audio latency",
        keywords: &["lyric delay", "audio latency", "bluetooth delay", "sync lyrics", "全局时间偏移", "歌词延迟", "音画同步", "蓝牙延迟"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Shortcuts, Some("globalShortcuts")),
        upstream_id: "settings-global-shortcuts",
        title: "Global shortcuts",
        description: "Jump to the system-wide shortcuts for playback and mod commands",
        keywords: &["global hotkey", "system shortcut", "media keys", "全局快捷键", "系统快捷键"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Graphics, Some("gpuPreference")),
        upstream_id: "settings-gpu-preference",
        title: "Render GPU settings",
        description: "Jump to the choice of graphics card the app renders on",
        keywords: &["render gpu", "graphics card", "discrete gpu", "integrated gpu", "dual gpu", "渲染显卡", "显卡", "独显", "核显", "双显卡"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Shortcuts, Some("gridActionButton")),
        upstream_id: "settings-grid-action-button",
        title: "Grid action button",
        description: "Jump to what the grid action button slides to",
        keywords: &["grid button", "action button", "海报墙按钮"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Home, Some("grid3dCardStyle")),
        upstream_id: "settings-grid-card-style",
        title: "Grid card style",
        description: "Jump to how the home grid draws its cards",
        keywords: &["card style", "polaroid", "grid style", "卡片样式"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::About, None),
        upstream_id: "settings-help",
        title: "Open Help",
        description: "Open help and shortcuts",
        keywords: &["help", "帮助"],
        execute_shortcut: Some('h'),
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Home, Some("homeTabsVisibility")),
        upstream_id: "settings-home-tabs",
        title: "Home tab visibility",
        description: "Choose which tabs the home screen shows",
        keywords: &["hide tabs", "home tabs", "首页标签"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Player, Some("labPlayerUi")),
        upstream_id: "settings-lab",
        title: "Player page interface",
        description: "Jump to the switches that hide or pin parts of the player page",
        keywords: &["player interface", "hide player controls", "lab", "experimental", "播放页界面", "实验", "实验室"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Home, Some("librarySuite")),
        upstream_id: "settings-library-suite",
        title: "Library interface",
        description: "Jump to which interface the library uses",
        keywords: &["library ui", "library suite", "library view", "资料库界面", "集合界面", "界面套件"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::LibrarySuitePicker,
        upstream_id: "library-suite-picker",
        title: "Pick a library interface",
        description: "Switch the interface the library is browsed in",
        keywords: &["library ui picker", "switch library suite", "library suite", "切换资料库界面", "选择资料库界面"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::LibrarySuiteBravais,
        upstream_id: "library-suite-bravais",
        title: "Library interface: Bravais",
        description: "Switch the library interface to the Bravais infinite wall",
        keywords: &["bravais", "library suite bravais", "资料库界面", "bravais wall"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::LibrarySuiteGrid,
        upstream_id: "library-suite-grid",
        title: "Library interface: Grid",
        description: "Switch the library interface to the Grid view",
        keywords: &["grid", "library suite grid", "资料库界面", "网格"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::LocalLibrary, Some("localLibraryWatch")),
        upstream_id: "settings-local-library-watch",
        title: "Local folder watch settings",
        description: "Open the auto scan settings for imported local folders",
        keywords: &["local folder watch", "auto scan", "watch folder", "本地文件夹监视", "自动扫描"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Lyrics, Some("localLyricFormatOrder")),
        upstream_id: "settings-local-lyric-format-order",
        title: "Local lyric file format priority",
        description: "Choose which format wins when a track has several lyric files",
        keywords: &["lyric format priority", "lyric file order", "lrc ttml priority", "本地歌词文件格式优先级", "歌词格式", "格式优先级", "geciwenjiangeshi", "gcgsyxj"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Lyrics, Some("lyrics")),
        upstream_id: "settings-local-lyrics-priority",
        title: "Local song lyrics priority",
        description: "Choose whether local songs prefer local or online lyrics",
        keywords: &["local lyrics priority", "online lyrics first", "local song lyrics", "本地歌曲歌词优先级", "在线优先", "本地歌词", "bendigeciyouxianji", "bdgcyxj"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Lyrics, None),
        upstream_id: "settings-lyric-filter",
        title: "Lyric filter",
        description: "Open lyric filter settings",
        keywords: &["lyrics filter", "歌词过滤", "过滤"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Graphics, Some("lyricRenderScale")),
        upstream_id: "settings-lyric-render-quality",
        title: "Lyric canvas resolution and anti-aliasing",
        description: "Jump to the resolution and anti-aliasing every canvas / WebGL lyric style follows by default",
        keywords: &["render quality", "resolution", "supersampling", "anti-aliasing", "msaa", "dpr", "pixel ratio", "分辨率", "超采样", "抗锯齿", "渲染倍率", "画质"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Appearance, Some("lyricsRenderer")),
        upstream_id: "settings-lyrics-renderer",
        title: "Lyrics renderer",
        description: "Jump to how lyrics are drawn on the player",
        keywords: &["lyric renderer", "lyric engine", "歌词渲染"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Storage, Some("mediaCache")),
        upstream_id: "settings-media-cache",
        title: "Media cache",
        description: "Jump to the downloaded audio cache",
        keywords: &["audio cache", "downloads", "offline songs", "音频缓存"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Mods, None),
        upstream_id: "settings-mods",
        title: "Mod settings",
        description: "Open the mod system switch and the installed mods",
        keywords: &["mod manager", "mod system", "plugins", "模组设置", "模组系统", "插件"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Integration, Some("navidrome")),
        upstream_id: "settings-navidrome",
        title: "Navidrome server",
        description: "Jump to the Navidrome server connection",
        keywords: &["navidrome", "subsonic", "music server", "音乐服务器"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Integration, Some("scrobbleSettings")),
        upstream_id: "settings-netease-scrobble",
        title: "NetEase listening report",
        description: "Jump to whether finished plays are reported to NetEase Cloud Music",
        keywords: &["scrobble", "netease scrobble", "listening report", "play count", "听歌打卡", "打卡", "听歌排行"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Integration, Some("obsBrowserSource")),
        upstream_id: "settings-obs-browser-source",
        title: "OBS browser source",
        description: "Open OBS browser source settings",
        keywords: &["obs", "browser source", "live source", "直播源", "浏览器源"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Shortcuts, Some("pinnedCommands")),
        upstream_id: "settings-pinned-commands",
        title: "Pinned command slots",
        description: "Choose the three commands pinned in the palette",
        keywords: &["pinned commands", "quick slots", "固定命令"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Player, Some("playbackEntryView")),
        upstream_id: "settings-playback-entry-view",
        title: "Play opens",
        description: "Jump to which view pressing play opens",
        keywords: &["entry view", "open on play", "default view", "播放进入视图", "默认视图"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Player, Some("bottomUiSettings")),
        upstream_id: "settings-player-control-slots",
        title: "Player button slots",
        description: "Arrange the two buttons beside the progress bar and the button island",
        keywords: &["progress bar buttons", "customize player buttons", "进度条按钮", "播放按钮自定义", "按钮槽位"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::General, Some("ponderHints")),
        upstream_id: "settings-ponder-hints",
        title: "Ponder tutorial hints",
        description: "Choose when the hold-G tutorial hint appears",
        keywords: &["ponder", "tutorial hint", "思索", "教程提示"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Playback, Some("queueSettings")),
        upstream_id: "settings-queue-behavior",
        title: "Queue behavior",
        description: "Jump to how the play queue is built and kept",
        keywords: &["queue settings", "queue behaviour", "队列行为"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Integration, Some("r2Sync")),
        upstream_id: "settings-r2-sync",
        title: "Sync server settings",
        description: "Open sync server settings",
        keywords: &["sync server", "d1 sync", "cloud sync", "sync settings", "同步", "云同步", "d1同步"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Graphics, None),
        upstream_id: "settings-scene",
        title: "Scene settings",
        description: "Open the scene window",
        keywords: &["scene", "cinema", "场景", "影厅", "场景设置"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Home, Some("scratchpadSettings")),
        upstream_id: "settings-scratchpad",
        title: "Scratchpad settings",
        description: "Whether the side tab shows, and how high it sits",
        keywords: &["scratchpad", "side tab height", "edge handle", "速记簿", "悬浮标签高度", "把手位置"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Integration, Some("stageMode")),
        upstream_id: "settings-stage-mode",
        title: "Stage mode",
        description: "Jump to the Stage external player settings",
        keywords: &["stage", "external player", "舞台模式"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Appearance, None),
        upstream_id: "settings-theme-park",
        title: "Color",
        description: "Open theme editor",
        keywords: &["theme park", "theme", "配色", "主题", "主题公园", "主题乐园"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Appearance, Some("themePresets")),
        upstream_id: "settings-theme-presets",
        title: "Theme presets",
        description: "Jump to the built-in and saved theme presets",
        keywords: &["preset theme", "color preset", "预设主题"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Playback, Some("transitionSettings")),
        upstream_id: "settings-transition",
        title: "Smart transition",
        description: "Jump to the FOLIA transition settings",
        keywords: &["automix", "crossfade", "transition", "智能过渡", "转场"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Desktop, Some("uiZoom")),
        upstream_id: "settings-ui-zoom",
        title: "Interface zoom settings",
        description: "Jump to the zoom of the whole main window",
        keywords: &["interface zoom", "ui scale", "page zoom", "interface size", "界面缩放", "界面大小", "缩放"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::General, Some("updateCheck")),
        upstream_id: "settings-update-channel",
        title: "Update channel",
        description: "Choose the desktop app release channel",
        keywords: &["release channel", "realeco", "limo", "cielo", "更新通道", "发布通道"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Graphics, None),
        upstream_id: "settings-visualizer",
        title: "Visualizer settings",
        description: "Open lyrics animation workbench",
        keywords: &["visualizer workbench", "可视化", "歌词动画", "donghua"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Desktop, None),
        upstream_id: "settings-wallpaper-mode",
        title: "Wallpaper mode settings",
        description: "Open wallpaper mode settings",
        keywords: &["wallpaper mode", "desktop wallpaper", "lyrics wallpaper", "壁纸模式", "桌面壁纸", "歌词壁纸"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::AutomixToggle,
        upstream_id: "automix-toggle",
        title: "Smart transition",
        description: "Turn FOLIA smart transitions on or off",
        keywords: &["automix", "blend", "auto mix", "transition", "智能过渡", "自动混音", "过渡", "开启过渡", "znguodu"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::TransitionModeCrossfade,
        upstream_id: "transition-mode-crossfade",
        title: "Transition mode: Folia Crossfade",
        description: "Use the simple one-out one-in crossfade",
        keywords: &["crossfade", "folia crossfade", "transition mode crossfade", "交叉淡化", "过渡模式交叉淡化", "gdmscf"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::TransitionModeAutomix,
        upstream_id: "transition-mode-automix",
        title: "Transition mode: Folia Automix",
        description: "Analyse both tracks and mix them automatically",
        keywords: &["automix", "folia automix", "transition mode automix", "自动混音", "过渡模式自动混音", "gdmsauto"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("cadenza"),
        upstream_id: "visualizer-cadenza",
        title: "Visualizer: Mindscape",
        description: "Switch to cadenza visualizer",
        keywords: &["visualizer cadenza", "cadenza", "mindscape", "心象"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("cappella"),
        upstream_id: "visualizer-cappella",
        title: "Visualizer: Cappella",
        description: "Switch to cappella visualizer",
        keywords: &["cappella", "群唱"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("claddagh"),
        upstream_id: "visualizer-claddagh",
        title: "Visualizer: Claddagh",
        description: "Switch to Claddagh visualizer",
        keywords: &["claddagh", "回环"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("classic"),
        upstream_id: "visualizer-classic",
        title: "Visualizer: Luminous",
        description: "Switch to classic visualizer",
        keywords: &["visualizer classic", "classic", "流光"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("diorama"),
        upstream_id: "visualizer-diorama",
        title: "Visualizer: Diorama",
        description: "Switch to Diorama visualizer",
        keywords: &["diorama", "镜台", "切换到可视化：镜台", "切换到可视化镜台"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("fume"),
        upstream_id: "visualizer-fume",
        title: "Visualizer: Fume",
        description: "Switch to fume visualizer",
        keywords: &["fume", "浮名"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("hanabi"),
        upstream_id: "visualizer-hanabi",
        title: "Visualizer: Hanabi",
        description: "Switch to Hanabi visualizer",
        keywords: &["hanabi", "花火", "烟花", "fireworks", "lyric pv", "anime pv"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("lumiere"),
        upstream_id: "visualizer-lumiere",
        title: "Visualizer: Lumiere",
        description: "Switch to Lumiere visualizer",
        keywords: &["lumiere", "绘光", "光束", "舞台光", "stage light", "light pv"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("machi"),
        upstream_id: "visualizer-machi",
        title: "Visualizer: Machi",
        description: "Switch to the Machi town dioramas",
        keywords: &["machi", "konbini", "convenience store", "town", "street corner", "diorama 3d", "rain", "町景", "便利店", "街角", "雨夜"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("monet"),
        upstream_id: "visualizer-monet",
        title: "Visualizer: Monet",
        description: "Switch to Monet visualizer",
        keywords: &["monet", "莫奈", "切换到可视化：莫奈", "切换到可视化莫奈"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("nebbia"),
        upstream_id: "visualizer-nebbia",
        title: "Visualizer: Nebbia",
        description: "Switch to the Nebbia fogged-window writing",
        keywords: &["nebbia", "rain window", "fog", "bus window", "writing on glass", "raindrops", "雾笺", "起雾", "玻璃写字", "公交车", "雨夜"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("partita"),
        upstream_id: "visualizer-partita",
        title: "Visualizer: Partita",
        description: "Switch to partita visualizer",
        keywords: &["partita", "云阶"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("pendolo"),
        upstream_id: "visualizer-pendolo",
        title: "Visualizer: Pendolo",
        description: "Switch to Pendolo visualizer",
        keywords: &["pendolo", "擒纵", "摆轮", "pd", "切换到可视化：擒纵", "切换到可视化擒纵"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("sonnet"),
        upstream_id: "visualizer-sonnet",
        title: "Visualizer: Sonnet",
        description: "Switch to Sonnet visualizer",
        keywords: &["sonnet", "商籁", "文字 pv", "mg pv", "vocaloid"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("still"),
        upstream_id: "visualizer-still",
        title: "Visualizer: Still",
        description: "Switch to the static low-resource visualizer",
        keywords: &["still", "static", "low resource", "静止", "静态", "低占用"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("tempera"),
        upstream_id: "visualizer-tempera",
        title: "Visualizer: Tempera",
        description: "Switch to Tempera visualizer",
        keywords: &["tempera", "凝彩", "dancai", "dc", "色块 pv", "block pv"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("tilt"),
        upstream_id: "visualizer-tilt",
        title: "Visualizer: Tilt",
        description: "Switch to tilt visualizer",
        keywords: &["tilt", "倾诉"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("metaphor"),
        upstream_id: "visualizer-metaphor",
        title: "Visualizer: Metaphor",
        description: "Switch to the Metaphor ink, halftone and hard-cut visualizer",
        keywords: &["metaphor", "metaball", "halftone", "grain", "fluid ink", "experimental", "hard cut", "隐喻", "融球", "半调", "颗粒", "实验", "硬切"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SwitchVisualizer("tune"),
        upstream_id: "visualizer-tune",
        title: "Visualizer: Tune",
        description: "Switch to Tune: pixel lyrics drifting over ASCII scenes, with a little character listening along",
        keywords: &["tune", "调谐", "ascii", "pixel", "lofi", "像素", "字符画"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::BackgroundMode("common"),
        upstream_id: "background-common",
        title: "Background: Common",
        description: "Switch background to general layout",
        keywords: &["background general", "common", "general", "通用背景", "ty", "背景切换到 通用", "背景切换到通用"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::BackgroundMode("latent"),
        upstream_id: "background-latent",
        title: "Background: Latent",
        description: "Switch background to cover-colored audio-reactive shaders",
        keywords: &["latent", "latent background", "shader background", "隐现", "隐现背景", "音频响应背景"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::BackgroundMode("nomand"),
        upstream_id: "background-nomand",
        title: "Background: Nomand",
        description: "Switch background to theme-colored image dithering",
        keywords: &["nomand", "dithering", "dither", "shader background", "漫游", "像素画", "像素画背景", "抖动背景", "网点背景", "主题色背景"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::BackgroundMode("sora"),
        upstream_id: "background-sora",
        title: "Background: Sora",
        description: "Switch background to Sora (starry sky) layout",
        keywords: &["sora", "starry sky", "star", "星空", "空", "背景切换到 空", "背景切换到空", "背景切换到Sora", "背景切换到星空"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::BackgroundMode("url"),
        upstream_id: "background-url",
        title: "Background: Embedded Background",
        description: "Switch background to embedded webpage mode",
        keywords: &["embedded background", "embed background", "background embed", "background url", "url background", "url", "webpage", "嵌入背景", "网页背景", "背景切换到 嵌入背景", "背景切换到嵌入背景"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::LatentVariant("dithering"),
        upstream_id: "background-latent-dithering",
        title: "Latent: Pixel",
        description: "Show only the Dithering layer in Latent background",
        keywords: &["latent dithering", "隐现像素", "像素层"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::LatentVariant("mesh"),
        upstream_id: "background-latent-mesh",
        title: "Latent: Fluid",
        description: "Show only the MeshGradient layer in Latent background",
        keywords: &["latent mesh", "mesh gradient", "隐现流体", "流体层"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::LatentVariant("both"),
        upstream_id: "background-latent-both",
        title: "Latent: Mixed",
        description: "Show both shader layers in Latent background",
        keywords: &["latent both", "隐现混合", "双层背景"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::MonetLayout(false),
        upstream_id: "background-monet-full-overlay",
        title: "Background: Monet Full Screen Overlay",
        description: "Switch background to Monet full screen overlay layout",
        keywords: &["monet full screen", "monet full", "overlay", "莫奈全屏叠色", "全屏叠色", "莫奈", "背景切换到 莫奈: 全屏叠色", "背景切换到莫奈全屏叠色"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::MonetLayout(true),
        upstream_id: "background-monet-half-gradient",
        title: "Background: Monet Half Screen Gradient",
        description: "Switch background to Monet half screen gradient layout",
        keywords: &["monet half screen", "monet half", "gradient", "莫奈半屏渐变", "半屏渐变", "莫奈", "背景切换到 莫奈: 半屏渐变", "背景切换到莫奈半屏渐变"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::RandomPerSong,
        upstream_id: "visualizer-toggle-random-per-song",
        title: "Random visualizer for every song",
        description: "Toggle a random lyric animation mode whenever the song changes",
        keywords: &["random visualizer", "random animation", "per song", "随机歌词动画", "每首歌随机动画"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ExportLyricsFia,
        upstream_id: "export-current-lyrics-fia",
        title: "Export current lyrics as .fia",
        description: "Save this song’s lyrics in Folia’s lossless format, saved word segmentation included",
        keywords: &["save lyrics", "folia lyrics file", "fia file", "导出当前歌词", "保存歌词"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ExportLyricsLrc,
        upstream_id: "export-current-lyrics-lrc",
        title: "Export current lyrics as LRC",
        description: "Save this song’s lyrics as an enhanced LRC other players can read",
        keywords: &["save lrc", "lrc file", "enhanced lrc", "导出 lrc", "保存 lrc"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::CopyObsCss,
        upstream_id: "settings-obs-copy-css",
        title: "Copy OBS CSS",
        description: "Copy the OBS Browser Source Custom CSS carrying uploaded assets",
        keywords: &["obs css", "obs custom css", "obs assets", "browser source css", "复制 obs css", "obs 自定义 css", "obs 资产", "fuzhiobscss", "obszidingyicss", "obszichan", "fzobscss", "obszdycss", "obszc"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleNeteaseScrobble,
        upstream_id: "netease-scrobble-toggle",
        title: "NetEase listening report",
        description: "Turn reporting of finished NetEase plays on or off",
        keywords: &["scrobble toggle", "netease scrobble", "report plays", "听歌打卡", "打卡", "听歌排行"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleAutoAiSegmentation,
        upstream_id: "auto-ai-lyric-segmentation-toggle",
        title: "Automatic AI lyric segmentation",
        description: "Turn on or off segmenting each new song’s lyrics into words with AI by itself",
        keywords: &["auto segmentation", "ai word split", "auto ai segmentation", "自动分词", "自动AI分词", "AI分词"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleKeepProviderWordTiming,
        upstream_id: "keep-provider-word-timing-toggle",
        title: "Keep platform word-timed lyrics",
        description: "Turn on or off keeping the word-timed lyrics a song’s own platform comes with",
        keywords: &["platform lyrics", "own lyrics", "word timing", "lyric source", "自带歌词", "逐字歌词", "歌词源", "平台歌词"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleUiZoom,
        upstream_id: "ui-zoom-toggle",
        title: "Interface zoom",
        description: "Turn zooming the whole main window to the chosen size on or off",
        keywords: &["ui scale", "page zoom", "interface size", "界面缩放", "界面大小", "缩放"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleBackgroundThrottling,
        upstream_id: "desktop-toggle-background-throttling",
        title: "Background throttling",
        description: "Toggle throttling rendering and holding the lyric animation while Folia is minimised or hidden",
        keywords: &["throttle when hidden", "pause lyrics when minimized", "stop animation in background", "power saving", "后台节流", "后台暂停歌词", "最小化停止动画", "省电"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleCloseToTray,
        upstream_id: "desktop-toggle-close-to-tray",
        title: "Close window to tray",
        description: "Keep the app running in the tray when the main window is closed",
        keywords: &["close to tray", "hide on close", "minimize on close", "tray on close", "quit on close", "关闭到托盘", "关闭窗口隐藏到托盘", "关闭按钮", "退出到托盘"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleFollowSystemReducedMotion,
        upstream_id: "settings-toggle-follow-system-reduced-motion",
        title: "Follow system reduced motion",
        description: "Toggle whether the system animation setting is allowed to reduce motion in the app",
        keywords: &["system animation setting", "os reduced motion", "system motion preference", "跟随系统动画设置", "跟随系统减少动画", "系统动效偏好"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleTitlebarSide,
        upstream_id: "settings-toggle-titlebar-side",
        title: "Switch window controls side",
        description: "Move window controls between left and right",
        keywords: &["window buttons placement", "titlebar side", "窗口按钮位置", "左右切换"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleFullscreenButton,
        upstream_id: "settings-toggle-fullscreen-titlebar-button",
        title: "Toggle fullscreen button visibility",
        description: "Show or hide the fullscreen button in the desktop window controls",
        keywords: &["fullscreen button", "titlebar fullscreen", "window fullscreen button", "show fullscreen control", "hide fullscreen button", "fullscreen button visibility", "全屏按钮", "标题栏全屏按钮", "显示全屏按钮", "隐藏全屏按钮", "窗口全屏控制", "quanping annniu", "biaotilan quanping"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleReduceLatticeMotion,
        upstream_id: "settings-toggle-reduce-lattice-motion",
        title: "Reduce queue collage motion",
        description: "Turn the queue collage expansion, camera flight and entrance wave down to instant",
        keywords: &["reduce lattice motion", "lattice animation", "queue collage animation", "collage motion", "poster wall animation", "队列拼贴动画", "拼贴动效", "降低拼贴动态效果", "海报墙动画"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleHomeCardPosition,
        upstream_id: "home-card-position-toggle",
        title: "Remember home card position",
        description: "Toggle restoring each home section to its last card",
        keywords: &["restore card", "tab position", "卡片定位", "返回首页"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleTranscodeFallback,
        upstream_id: "settings-toggle-transcode-fallback",
        title: "Transcode unsupported audio",
        description: "Toggle Electron recovery for local and Navidrome audio Chromium cannot decode",
        keywords: &["ffmpeg", "unsupported audio", "decode fallback", "无法解码", "转码恢复"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleSubtitleBackground,
        upstream_id: "settings-toggle-subtitle-background",
        title: "Toggle subtitle background",
        description: "Show or hide the readability background behind visualizer subtitles",
        keywords: &["subtitle background", "subtitle readability background", "caption background", "show subtitle background", "hide subtitle background", "字幕背景", "切换字幕背景", "显示字幕背景", "隐藏字幕背景", "字幕底色"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleBottomSubtitleOverlay,
        upstream_id: "settings-toggle-bottom-subtitle-overlay",
        title: "Toggle bottom subtitle overlay",
        description: "Show or hide the whole bottom subtitle overlay",
        keywords: &["bottom subtitle overlay", "subtitle overlay", "hide subtitle overlay", "show subtitle overlay", "bottom subtitles", "hide bottom subtitles", "底部字幕层", "隐藏底部字幕层", "显示底部字幕层", "底部字幕", "隐藏底部字幕", "显示底部字幕", "zimu ceng"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::CycleSubtitleContentMode,
        upstream_id: "settings-cycle-subtitle-content-mode",
        title: "Cycle subtitle content mode",
        description: "Cycle subtitle content between translation, romanization, and romanization plus translation",
        keywords: &["subtitle translation", "translation subtitle", "show subtitle translation", "lyrics translation", "caption translation", "subtitle romanization", "romanized lyrics", "romaji", "dual subtitle", "bilingual subtitle", "字幕翻译", "显示翻译", "翻译字幕", "歌词翻译", "切换翻译字幕", "罗马音", "罗马字", "双行字幕", "副字幕"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::TogglePlayerBackButton,
        upstream_id: "settings-toggle-player-back-button",
        title: "Always show player back button",
        description: "Toggle whether the player page back button stays visible",
        keywords: &["always show back button", "player back button", "back button", "返回按钮", "始终显示返回按钮", "播放页返回按钮", "fanhui annniu", "bofangye fanhui annniu", "fh", "bfyfh"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleTrackSwitchButtons,
        upstream_id: "settings-toggle-track-switch-buttons",
        title: "Always show track switch arrows",
        description: "Toggle whether the progress bar track switch arrows stay visible beside the title",
        keywords: &["track switch buttons", "previous next arrows", "progress bar arrows", "song switch buttons", "切歌箭头", "切换箭头", "始终显示切歌按钮", "进度条切歌按钮", "上一首下一首按钮", "jinduting qiege", "sysqgan"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleMainWindowTitlebar,
        upstream_id: "settings-toggle-main-window-titlebar",
        title: "Always show window control buttons",
        description: "Toggle whether the main window control buttons stay visible",
        keywords: &["always show window controls", "window control buttons", "always show titlebar", "main window titlebar", "titlebar", "标题栏", "控制按钮", "始终显示标题栏", "始终显示控制按钮", "主窗口标题栏", "kongzhi annniu", "bt", "zckbt"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::TogglePlayerHeaderBlur,
        upstream_id: "settings-toggle-player-header-blur",
        title: "Blurred player header",
        description: "Toggle a frosted bar behind the window titlebar on the player page so its buttons stay readable",
        keywords: &["player header blur", "titlebar blur", "frosted titlebar", "header background", "window controls visibility", "播放页顶栏模糊背景", "顶栏模糊", "标题栏模糊", "标题栏背景", "磨砂标题栏"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleHifiExclusive,
        upstream_id: "hifi-exclusive-toggle",
        title: "HiFi exclusive mode",
        description: "Turn on or off whether HiFi takes the output device for itself, so the system mixer stays out of the way",
        keywords: &["exclusive", "wasapi exclusive", "hog mode", "device busy", "system mixer", "独占", "系统混音器", "设备被占用", "独占设备"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleHifiNavidrome,
        upstream_id: "hifi-navidrome-toggle",
        title: "Navidrome through HiFi",
        description: "Turn on or off playing Navidrome songs through HiFi, as the original file without transcoding",
        keywords: &["navidrome", "subsonic", "original file", "no transcoding", "raw stream", "原文件", "不转码", "音乐服务器", "服务器原文件"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::TogglePonderTouchButton,
        upstream_id: "ponder-touch-button-toggle",
        title: "Ponder button on touch",
        description: "Show or hide the lightbulb in the top-right corner on touch devices",
        keywords: &["ponder touch button", "lightbulb", "触屏思索按钮", "灯泡按钮"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleRemoteHideTitlebar,
        upstream_id: "desktop-toggle-remote-control-hide-titlebar",
        title: "Remote control: hide top floating bar",
        description: "Toggle the remote control window top floating window-control bar",
        keywords: &["remote control titlebar", "remote window titlebar", "hide remote titlebar", "遥控窗口悬浮栏", "隐藏遥控悬浮栏", "隐藏顶部悬浮栏"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleRemoteExpandCover,
        upstream_id: "desktop-toggle-remote-control-expand-cover",
        title: "Remote control: expand cover",
        description: "Toggle whether the remote control window expands the cover into a large image when idle",
        keywords: &["remote control cover", "remote window cover", "expand cover", "album sleeve", "large cover", "遥控窗口封面", "展开封面", "封面大图"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleRemoteTextShade,
        upstream_id: "desktop-toggle-remote-control-text-shade",
        title: "Remote control: text shade",
        description: "Toggle the soft dark shade under idle text on the transparent background of the remote control window",
        keywords: &["remote control text shade", "remote window shade", "text backdrop", "transparent background readability", "遥控窗口文字黑底", "文字黑底", "透明背景黑底"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleRemoteLyricPairs,
        upstream_id: "desktop-toggle-remote-control-lyric-pairs",
        title: "Remote control: two lyric pairs",
        description: "Toggle whether the remote control window also shows the next line at the bottom right when idle",
        keywords: &["remote control lyrics", "remote window lyrics", "two lyric pairs", "next line", "four rows", "遥控窗口歌词", "两对歌词", "下一句", "四行歌词"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleGlowBlurQuantize,
        upstream_id: "visualizer-toggle-glow-blur-quantize",
        title: "Fix lyric animation freeze on Linux",
        description: "Change how some lyric animations draw their glow, fixing occasional freezes after long playback on Linux",
        keywords: &["lyric freeze", "freeze fix", "linux", "glow", "fd leak", "stepped glow", "歌词卡死", "动画卡死", "画面定格", "发光半径分档", "发光", "faguangbanjing", "fgbj"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleLibraryWallHomeFinite,
        upstream_id: "library-wall-home-finite-toggle",
        title: "Finite home wall",
        description: "Lay the home wall out once without repeating, so dragging stops at its edges",
        keywords: &["finite wall", "no repeat", "no loop", "home wall", "bravais", "有限墙", "不重复", "不循环", "首页墙"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleLibraryWallStackEdges,
        upstream_id: "library-wall-stack-edges-toggle",
        title: "Collection stack edges",
        description: "Show or hide the page edges on album, playlist and folder tiles",
        keywords: &["stack edges", "page edges", "collection tiles", "bravais", "叠页边", "集合磁贴", "页边"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleLibraryWallCollectionTilt,
        upstream_id: "library-wall-collection-tilt-toggle",
        title: "Collection tilt",
        description: "Tilt or straighten the wall on playlist, album and artist pages",
        keywords: &["tilt", "lean", "rotate", "collection page", "bravais", "倾斜", "集合页", "歪"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleLocalLibraryAutoScan,
        upstream_id: "local-library-auto-scan-toggle",
        title: "Auto scan local folders",
        description: "Turn automatic rescanning of imported local folders on or off",
        keywords: &["auto scan local", "watch local folders", "rescan folders", "自动扫描本地", "监视文件夹"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleScratchpadHandle,
        upstream_id: "scratchpad-handle-toggle",
        title: "Show or hide the scratchpad side tab",
        description: "The tab on the left edge that opens the scratchpad",
        keywords: &["scratchpad tab", "side tab", "edge handle", "hide tab", "速记簿", "悬浮标签", "左侧标签", "把手"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::LanguageSystem,
        upstream_id: "settings-language-system",
        title: "Follow system language",
        description: "Use the browser or system language",
        keywords: &["system language", "follow system", "auto language", "跟随系统", "系统语言"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::LanguageZhCn,
        upstream_id: "settings-language-zh-CN",
        title: "Switch language to Simplified Chinese",
        description: "Use Simplified Chinese in the interface",
        keywords: &["chinese", "simplified chinese", "中文", "简体中文"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::LanguageZhTw,
        upstream_id: "settings-language-zh-TW",
        title: "Switch language to Traditional Chinese",
        description: "Use Traditional Chinese in the interface",
        keywords: &["traditional chinese", "taiwan region", "chinese traditional", "繁體中文", "繁体中文", "正體中文"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::LanguageEn,
        upstream_id: "settings-language-en",
        title: "Switch language to English",
        description: "Use English in the interface",
        keywords: &["english", "interface english", "英文"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::LanguageIn,
        upstream_id: "settings-language-in",
        title: "Switch language to Indonesian",
        description: "Use Bahasa Indonesia in the interface",
        keywords: &["indonesian", "bahasa indonesia", "indonesia", "印尼语", "bhs"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::LanguageVi,
        upstream_id: "settings-language-vi",
        title: "Switch language to Vietnamese",
        description: "Use Vietnamese in the interface",
        keywords: &["vietnamese", "tieng viet", "tiếng việt", "viet nam", "việt nam", "越南语"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::EntryViewPlayer,
        upstream_id: "playback-entry-view-player",
        title: "Play opens: Visualizer",
        description: "Pressing play opens the player and its visualizer",
        keywords: &["entry view player", "open player on play", "visualizer", "播放进入播放器", "播放进入可视化"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::EntryViewLattice,
        upstream_id: "playback-entry-view-lattice",
        title: "Play opens: Lattice",
        description: "Pressing play opens the queue collage",
        keywords: &["entry view lattice", "open lattice on play", "queue collage", "播放进入队列拼贴", "播放进入海报墙"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::EntryViewStay,
        upstream_id: "playback-entry-view-stay",
        title: "Play opens: Stay here",
        description: "Pressing play only starts the song and leaves you where you are",
        keywords: &["entry view stay", "stay on play", "play in place", "do not navigate", "播放后留在原处", "原地播放", "不跳转"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::PonderHintsAlways,
        upstream_id: "ponder-hints-always",
        title: "Ponder hints: always show",
        description: "Show the hold-G hint on every teachable control",
        keywords: &["ponder hints always", "思索提示 始终显示"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::PonderHintsUnseen,
        upstream_id: "ponder-hints-unseen",
        title: "Ponder hints: only where I have not looked",
        description: "Stop hinting a control once its tutorial has been watched",
        keywords: &["ponder hints unseen", "思索提示 仅未看过"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::PonderHintsOff,
        upstream_id: "ponder-hints-off",
        title: "Ponder hints: off",
        description: "Never show the hold-G hint",
        keywords: &["ponder hints off", "思索提示 关闭"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleVoiceInputPause,
        upstream_id: "desktop-toggle-voice-input-pause",
        title: "Voice input pause",
        description: "Toggle pausing playback while system voice input uses the microphone",
        keywords: &["voice input", "dictation", "voice typing", "microphone pause", "语音输入", "语音键入", "语音转文字", "麦克风", "yyzw"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::TogglePreventDisplaySleep,
        upstream_id: "desktop-toggle-prevent-display-sleep",
        title: "Prevent display sleep during playback",
        description: "Toggle keeping the display awake while music is playing",
        keywords: &["prevent display sleep", "keep display awake", "keep screen on", "播放时阻止休眠", "保持屏幕唤醒", "屏幕常亮", "bfzzxm"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleCommunityMods,
        upstream_id: "desktop-toggle-community-mods",
        title: "Community mods",
        description: "Toggle installing and running mods that are not official source mods",
        keywords: &["third party mods", "unofficial mods", "allow mods", "第三方模组", "非官方模组"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::UiZoomIn,
        upstream_id: "ui-zoom-in",
        title: "Zoom interface in",
        description: "Make the whole main window one step larger",
        keywords: &["zoom in", "larger interface", "bigger ui", "interface zoom", "放大界面", "界面变大", "界面缩放"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::UiZoomOut,
        upstream_id: "ui-zoom-out",
        title: "Zoom interface out",
        description: "Make the whole main window one step smaller",
        keywords: &["zoom out", "smaller interface", "smaller ui", "interface zoom", "缩小界面", "界面变小", "界面缩放"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleTransitionPerformance,
        upstream_id: "transition-performance-toggle",
        title: "Transition performance mode",
        description: "Toggle the more aggressive transition (needs the stem model)",
        keywords: &["performance mode", "transition performance", "aggressive transition", "表现模式", "过渡表现", "性能模式"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::General, None),
        upstream_id: "settings-options",
        title: "Open Options",
        description: "Open the options center",
        keywords: &["settings", "options", "设置", "选项"],
        execute_shortcut: Some('o'),
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Appearance, None),
        upstream_id: "settings-appearance",
        title: "Appearance settings",
        description: "Open visual and appearance settings",
        keywords: &["appearance", "visual settings", "外观", "视觉"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::General, None),
        upstream_id: "settings-general",
        title: "General settings",
        description: "Open general app preferences",
        keywords: &["general", "language settings", "locale", "通用", "语言"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Shortcuts, None),
        upstream_id: "settings-interaction",
        title: "Interaction settings",
        description: "Open keyboard, shortcut and grid interaction settings",
        keywords: &["interaction", "keyboard", "hotkey", "交互", "快捷键设置"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Playback, None),
        upstream_id: "settings-playback",
        title: "Playback settings",
        description: "Open playback behavior settings",
        keywords: &["playback", "播放", "播放设置"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Integration, None),
        upstream_id: "settings-integration",
        title: "Integration settings",
        description: "Open Stage, Now Playing, and Navidrome settings",
        keywords: &["integration", "stage", "now playing", "navidrome settings", "集成", "连接"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Storage, None),
        upstream_id: "settings-storage",
        title: "Storage settings",
        description: "Open cache and storage settings",
        keywords: &["storage", "cache", "存储", "缓存"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Desktop, None),
        upstream_id: "settings-desktop",
        title: "Desktop settings",
        description: "Open desktop app settings",
        keywords: &["desktop", "electron", "桌面", "桌面端"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Sources, None),
        upstream_id: "settings-sources",
        title: "Sources settings",
        description: "Open the online sources: enable each, use it only for matching, or disable it",
        keywords: &["sources", "online sources", "providers", "platforms", "disable source", "matching only", "音源", "音源设置", "平台", "停用音源", "只用于匹配"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Remote, None),
        upstream_id: "settings-remote",
        title: "Remote Control settings",
        description: "Open the Remote Control window settings: its switches and lyric rows",
        keywords: &["remote control", "remote window", "mini player", "remote lyrics", "遥控窗口", "遥控窗口设置", "妙控窗", "迷你播放器", "遥控歌词"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenSettingsAnchor(Sec::Graphics, None),
        upstream_id: "settings-graphics",
        title: "Graphics settings",
        description: "Open static mode, frame rate cap, Linux glow fix and reduced motion",
        keywords: &["graphics", "performance", "frame rate", "fps", "rendering", "图形", "图形设置", "性能", "帧率", "渲染"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleNativeMacFullscreen,
        upstream_id: "settings-toggle-native-mac-fullscreen-button",
        title: "Native macOS fullscreen button",
        description: "Toggle whether the macOS window control enters native fullscreen instead of maximizing",
        keywords: &["mac window control", "native fullscreen", "maximize button", "macOS 全屏", "原生全屏", "窗口按钮"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleNativeMacTrafficLights,
        upstream_id: "settings-toggle-native-mac-traffic-lights",
        title: "Native macOS traffic lights",
        description: "Toggle the system traffic lights in place of the drawn minimize, maximize and close buttons (after a restart)",
        keywords: &["mac window control", "traffic lights", "window buttons", "macOS 红绿灯", "原生红绿灯", "窗口按钮"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::NebbiaBehindCycle,
        upstream_id: "visualizer-nebbia-behind-cycle",
        title: "Nebbia: Switch window scene",
        description: "Switch what Nebbia's window looks out on",
        keywords: &["nebbia behind", "window scene", "window view", "雾笺", "窗外", "切换窗外", "夜景", "水族箱"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::NebbiaGlassCycle,
        upstream_id: "visualizer-nebbia-glass-cycle",
        title: "Nebbia: Switch front glass",
        description: "Switch the glass in front of Nebbia's window between rain and dew",
        keywords: &["nebbia glass", "front glass", "glass style", "rain glass", "dew", "condensation", "雾笺", "玻璃", "切换玻璃", "玻璃样式", "雨窗", "凝露"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::PlayPauseToggle,
        upstream_id: "playback-toggle",
        title: "Play / Pause",
        description: "Pause when playing, play when paused",
        keywords: &["play pause", "toggle playback", "resume", "播放暂停", "暂停播放", "继续播放"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::MachiCameraBar,
        upstream_id: "visualizer-machi-camera-bar",
        title: "Machi: Viewfinder",
        description: "Show or hide Machi's viewfinder bar on the player page to set the view, focus, aperture and drift",
        keywords: &["viewfinder", "photo mode", "camera", "aperture", "bokeh", "depth of field", "focus", "machi camera", "取景", "取景控制条", "拍照模式", "摄影机", "镜头", "光圈", "景深", "对焦", "町景"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ScratchpadToggle,
        upstream_id: "scratchpad-toggle",
        title: "Open or close the scratchpad",
        description: "Slide out the scratchpad: songs to hear or sort out later",
        keywords: &["scratchpad", "later", "listen later", "notebook", "速记簿", "稍后再听", "暂存", "记事本"],
        execute_shortcut: Some('j'),
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ScratchpadCollectCurrent,
        upstream_id: "scratchpad-collect-current",
        title: "Jot the current song into the scratchpad",
        description: "Keep this song for later without touching the queue",
        keywords: &["scratchpad", "later", "jot", "save for later", "速记簿", "稍后再听", "记下", "暂存"],
        execute_shortcut: Some('s'),
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::LocatePlayingSong,
        upstream_id: "locate-playing-song",
        title: "Locate the playing song",
        description: "Open the album or playlist it is in and centre its card",
        keywords: &["locate", "find playing song", "now playing", "where is this song", "定位", "定位当前歌曲", "正在播放的歌", "所在歌单"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        // No upstream palette twin: upstream's import entry is the local
        // home card button (libraryHomeActions.service.ts importFolder).
        // The port's home surface has no button yet, so the import mutation
        // is reachable here — same picker, same scan underneath.
        id: PaletteCommandId::ImportLibraryFolder,
        upstream_id: "local-library-import-folder",
        title: "Import local folder",
        description: "Add a music folder to the local library and scan it",
        keywords: &["import folder", "local library", "scan folder", "add music", "local files", "导入文件夹", "本地曲库", "添加音乐", "スキャン", "フォルダ"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::NavigateHome,
        upstream_id: "navigate-home",
        title: "Go home",
        description: "Return to home view",
        keywords: &["home", "首页", "主页"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::HomePlaylists,
        upstream_id: "home-playlist",
        title: "Open playlists",
        description: "Open playlist home tab",
        keywords: &["playlist", "playlists", "歌单"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::HomeFolia,
        upstream_id: "home-folia",
        title: "Open Folia playlists",
        description: "Open the Folia home tab",
        keywords: &["folia", "folia playlists", "scratchpad", "聚合歌单", "Folia 歌单"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::NavigatePlayer,
        upstream_id: "navigate-player",
        title: "Go player",
        description: "Return to player view",
        keywords: &["player", "播放页", "播放器"],
        execute_shortcut: None,
        requires_input: false,
    },
    // navigationCommands.ts: createToggleCommand('navigate-lattice', …) — the
    // play queue as a queue collage.
    PaletteCommand {
        id: PaletteCommandId::OpenStagePlayer,
        upstream_id: "open-stage-player",
        title: "Open Stage player",
        description: "Enter the external Stage playback context",
        keywords: &["stage player", "external player", "now playing", "playercap", "舞台播放器"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::NavigateLattice,
        upstream_id: "navigate-lattice",
        title: "Lattice open",
        description: "Show the play queue as a queue collage",
        keywords: &["lattice", "queue collage", "song wall", "poster wall", "队列拼贴", "歌曲墙", "海报墙"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleDaylight,
        upstream_id: "settings-toggle-daylight",
        title: "Toggle light/dark",
        description: "Toggle theme daylight/midnight mode",
        keywords: &["daylight", "midnight", "light", "dark", "明暗", "切换明暗", "日夜", "日间", "夜间"],
        execute_shortcut: Some('d'),
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::TogglePlaybackFade,
        upstream_id: "settings-toggle-playback-fade",
        title: "Fade on pause and resume",
        description: "Toggle short fades around pause, resume and seeks",
        keywords: &["fade", "fade in", "fade out", "pause fade", "smooth pause", "crossfade pause", "淡入淡出", "暂停淡入"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleAutoPlayOnLaunch,
        upstream_id: "settings-toggle-auto-play-on-launch",
        title: "Auto-play on launch",
        description: "Resume the restored session by itself after launch",
        keywords: &["autoplay", "auto play", "resume on open", "play on startup", "自动播放", "启动自动播放", "进入应用自动播放"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleShuffleRoundNoRepeat,
        upstream_id: "settings-toggle-shuffle-round-no-repeat",
        title: "Shuffle in rounds",
        description: "Shuffled queues finish one round before repeating songs",
        keywords: &["shuffle round", "no repeat", "shuffle without repeats", "一轮不重复", "洗牌不重复", "随机不重复", "打乱不重复"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleChorusMarker,
        upstream_id: "settings-toggle-progress-chorus-marker",
        title: "Chorus marker on progress bar",
        description: "Show the chorus start marker on the progress bar",
        keywords: &["chorus marker", "progress bar chorus", "chorus start", "highlight marker", "seek bar tick", "副歌标记", "进度条副歌"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleAutoSkipUnplayable,
        upstream_id: "settings-toggle-auto-skip-unplayable",
        title: "Skip unplayable songs",
        description: "Count down and skip songs that cannot be played",
        keywords: &["auto skip", "skip unavailable", "skip restricted songs", "cannot play", "unplayable", "自动跳过", "跳过无法播放"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleTransparent,
        upstream_id: "settings-toggle-transparent",
        title: "Toggle transparency",
        description: "Toggle transparent player background",
        keywords: &["transparent", "transparency", "透明", "透明化"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleCursorAutoHide,
        upstream_id: "settings-toggle-cursor-auto-hide",
        title: "Hide cursor with player controls",
        description: "Hide the cursor together with the player chrome",
        keywords: &["cursor", "mouse pointer", "hide cursor", "hide mouse", "pointer", "鼠标", "鼠标指针", "隐藏鼠标"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleCursorIdleHide,
        upstream_id: "settings-toggle-cursor-idle-hide",
        title: "Hide cursor when idle",
        description: "Hide the mouse pointer after a moment without movement",
        keywords: &["idle cursor", "auto hide cursor", "hide mouse pointer", "cursor idle", "鼠标空闲隐藏", "空闲隐藏鼠标"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::WallSeamClear,
        upstream_id: "library-wall-seam-clear-toggle",
        title: "See-through info strip",
        description: "Let the info strip show the visualizer behind the wall",
        keywords: &["translucent strip", "transparent seam", "clear strip", "bravais", "信息条透明", "透明信息条", "缝透明"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::WallBackdropLyrics,
        upstream_id: "library-wall-backdrop-lyrics-toggle",
        title: "Lyrics behind the wall",
        description: "Draw lyrics in the visualizer that shows through the wall",
        keywords: &["backdrop lyrics", "lyrics behind wall", "bravais", "墙后歌词", "背景歌词", "透出歌词"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::WallBackdropBlur,
        upstream_id: "library-wall-backdrop-blur-toggle",
        title: "Blur behind the wall",
        description: "Blur the visualizer that shows through the wall",
        keywords: &["backdrop blur", "blur behind wall", "bravais", "墙后模糊", "背景模糊", "透出模糊"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::GridFullBleed,
        upstream_id: "settings-toggle-gridview-full-bleed-cover",
        title: "Full-bleed grid covers",
        description: "Toggle whether grid card artwork fills the whole card",
        keywords: &["full bleed cover", "edge to edge cover", "grid cover art", "cover fills card", "全画幅封面", "封面铺满", "网格卡片封面"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::GridSquareCards,
        upstream_id: "settings-toggle-gridview-square-cards",
        title: "Square grid cards",
        description: "Toggle square grid cards with uncropped covers",
        keywords: &["square cards", "square grid card", "uncropped cover", "card aspect ratio", "正方形卡片", "方形卡片"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::WallForm,
        upstream_id: "settings-toggle-lattice-wall-form",
        title: "Lattice radio wall",
        description: "Switch the queue collage (Lattice) between the poster wall and the radio wall; Personal FM always uses the radio wall",
        keywords: &["lattice", "radio wall", "poster wall", "lattice radio", "wall form", "queue collage", "card ring", "电台墙", "海报墙", "墙面形态", "队列拼贴", "卡牌", "切换墙面"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::WallHideUpcoming,
        upstream_id: "settings-toggle-lattice-radio-hide-upcoming",
        title: "Radio wall question marks",
        description: "Show the songs not played yet on the radio wall of a plain queue face down, as question marks; Personal FM always does",
        keywords: &["lattice", "radio wall", "question mark", "hide upcoming", "face down", "card back", "queue collage", "电台墙", "问号", "问号卡", "隐藏接下来", "背面朝上", "翻牌", "队列拼贴"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::WallVignette,
        upstream_id: "settings-toggle-lattice-vignette",
        title: "Poster wall vignette",
        description: "Turn the edge vignette on the queue collage (Lattice) and the library wall on or off",
        keywords: &["lattice", "vignette", "lattice vignette", "queue collage vignette", "collage vignette", "暗角", "海报墙暗角"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::WallBadgeCurrentOnly,
        upstream_id: "settings-toggle-lattice-badge-current-only",
        title: "Number only the playing song",
        description: "Hide the corner numbers on the song cards of the queue collage (Lattice) and the Bravais wall except the playing one",
        keywords: &["lattice", "bravais", "badge", "number badge", "track number", "now playing badge", "hide badge", "编号", "只显示当前编号"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::WallAutoFocus,
        upstream_id: "settings-toggle-lattice-auto-focus",
        title: "Lattice auto-focus",
        description: "Toggle whether the queue collage follows the playing song when tracks change",
        keywords: &["lattice", "lattice auto focus", "queue collage", "follow playing song", "follow track change", "自动聚焦", "跟随播放"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SceneCinema,
        upstream_id: "scene-cinema",
        title: "Scene: Cinema",
        description: "Make the player page this scene",
        keywords: &["scene", "场景", "影厅", "cinema"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SceneExit,
        upstream_id: "scene-exit",
        title: "Leave the scene",
        description: "Back to the lyric style and background on the player page",
        keywords: &["scene off", "exit scene", "场景", "退出场景", "关闭场景"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SceneRoomSound,
        upstream_id: "scene-room-sound",
        title: "Sound tracing on or off",
        description: "Hear the music as in the scene's room, or as on the plain player page",
        keywords: &["sound tracing", "room sound", "scene sound", "声线追踪", "房间声音", "场景声音", "回声"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SceneRoomHeadphones,
        upstream_id: "scene-room-headphones",
        title: "Sound tracing for headphones",
        description: "Make the scene's sound for listening on headphones",
        keywords: &["headphones", "sound tracing", "耳机", "声线追踪"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SceneRoomSpeakers,
        upstream_id: "scene-room-speakers",
        title: "Sound tracing for speakers",
        description: "Make the scene's sound for listening on speakers",
        keywords: &["speakers", "sound tracing", "音箱", "扬声器", "声线追踪"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SmartBeatToggle,
        upstream_id: "smart-beat-toggle",
        title: "Smart beat mode on / off",
        description: "Turn the beat effects (Sonnet and Diorama on the beats, Pendolo on the drums) on or off",
        keywords: &["smart beat", "beat fx", "beat this", "sonnet beat", "diorama beat", "pendolo drums", "智能动感模式", "动感", "节拍", "鼓点", "推镜裂光", "水镜涟漪", "仿真鼓面", "商籁动感", "镜台涟漪", "时计"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SmartBeatOff,
        upstream_id: "smart-beat-off",
        title: "Smart beat mode: Off",
        description: "Turn the beat effects off; every picture as it was",
        keywords: &["smart beat", "beat fx", "beat this", "sonnet beat", "diorama beat", "pendolo drums", "智能动感模式", "动感", "节拍", "鼓点", "推镜裂光", "水镜涟漪", "仿真鼓面", "商籁动感", "镜台涟漪", "时计", "off", "关闭", "关"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SmartBeatCached,
        upstream_id: "smart-beat-cached",
        title: "Smart beat mode: Analysed only",
        description: "Play the beat effects from tracks already analysed only; smart beat itself analyses nothing new and leaves the GPU alone (automix is not affected)",
        keywords: &["smart beat", "beat fx", "beat this", "sonnet beat", "diorama beat", "pendolo drums", "智能动感模式", "动感", "节拍", "鼓点", "推镜裂光", "水镜涟漪", "仿真鼓面", "商籁动感", "镜台涟漪", "时计", "cached", "cache only", "analysed only", "只用已分析", "缓存", "半开"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SmartBeatOn,
        upstream_id: "smart-beat-on",
        title: "Smart beat mode: On",
        description: "Play the beat effects, analysing a track not analysed yet on the GPU",
        keywords: &["smart beat", "beat fx", "beat this", "sonnet beat", "diorama beat", "pendolo drums", "智能动感模式", "动感", "节拍", "鼓点", "推镜裂光", "水镜涟漪", "仿真鼓面", "商籁动感", "镜台涟漪", "时计", "on", "开启", "开", "全开"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::QueueKeepOpen,
        upstream_id: "queue-keep-open",
        title: "Keep queue palette open",
        description: "Toggle keeping the command palette open after choosing a queue song",
        keywords: &["stay open", "keep queue open", "切歌不关闭", "队列保持打开"],
        execute_shortcut: None,
        requires_input: false,
    },
    // Upstream playbackCommands' ReplayGain block, verbatim titles/keywords —
    // the only surface upstream exposes the mode on.
    PaletteCommand {
        id: PaletteCommandId::ReplayGainOff,
        upstream_id: "playback-replaygain-off",
        title: "Disable ReplayGain",
        description: "Play audio without ReplayGain adjustment",
        keywords: &["replaygain off", "audio gain off", "关闭音频增益", "关闭 replaygain", "gbyyzy"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ReplayGainTrack,
        upstream_id: "playback-replaygain-track",
        title: "ReplayGain: Track mode",
        description: "Apply per-track ReplayGain adjustment",
        keywords: &["replaygain track", "track gain", "single track gain", "单曲增益", "单曲 replaygain"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ReplayGainAlbum,
        upstream_id: "playback-replaygain-album",
        title: "ReplayGain: Album mode",
        description: "Apply album ReplayGain adjustment",
        keywords: &["replaygain album", "album gain", "专辑增益", "专辑 replaygain"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ReplayGainAuto,
        upstream_id: "playback-replaygain-auto",
        title: "ReplayGain: Smart balance",
        description: "Measure each song’s loudness and turn the loud ones down to match",
        keywords: &["volume balance", "loudness normalization", "replaygain auto", "智能平衡", "音量平衡", "响度平衡"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::OpenEqualizer,
        upstream_id: "playback-equalizer",
        title: "Audio effects",
        description: "Open the equalizer and effect chain",
        keywords: &["equalizer", "audio equalizer", "eq", "10 band eq", "effect chain", "均衡器", "音频均衡器", "十段均衡器", "音效", "效果器", "jhh", "ypjhh"],
        execute_shortcut: Some('e'),
        requires_input: false,
    },
    PaletteCommand { id: PaletteCommandId::SoundMode("flat"), upstream_id: "playback-sound-preset-flat", title: "Sound: Level", description: "Clear the equalizer and every effect", keywords: &["flat", "reset audio effects", "水平", "关闭音效", "sound preset", "audio preset", "音效预设"], execute_shortcut: None, requires_input: false },
    PaletteCommand { id: PaletteCommandId::SoundMode("lofi"), upstream_id: "playback-sound-preset-lofi", title: "Sound: Lo-Fi", description: "Filtered, crushed and wobbly with vinyl noise", keywords: &["lofi", "lo-fi", "low fidelity", "低保真", "sound preset", "audio preset", "音效预设"], execute_shortcut: None, requires_input: false },
    PaletteCommand { id: PaletteCommandId::SoundMode("radio"), upstream_id: "playback-sound-preset-radio", title: "Sound: Radio", description: "Narrow band, nearly mono broadcast tone", keywords: &["radio", "am radio", "telephone", "收音机", "广播", "sound preset", "audio preset", "音效预设"], execute_shortcut: None, requires_input: false },
    PaletteCommand { id: PaletteCommandId::SoundMode("hall"), upstream_id: "playback-sound-preset-hall", title: "Sound: Hall", description: "Wide stereo image with reverb space", keywords: &["hall", "reverb", "space", "大厅", "混响", "空间", "daating", "sound preset", "audio preset", "音效预设"], execute_shortcut: None, requires_input: false },
    PaletteCommand { id: PaletteCommandId::SoundMode("vocal"), upstream_id: "playback-sound-preset-vocal", title: "Sound: Vocal", description: "Lift the voice range and tighten dynamics", keywords: &["vocal", "voice", "人声", "sound preset", "audio preset", "音效预设"], execute_shortcut: None, requires_input: false },
    PaletteCommand { id: PaletteCommandId::SoundMode("bass"), upstream_id: "playback-sound-preset-bass", title: "Sound: Bass boost", description: "Heavier low end with extra punch", keywords: &["bass boost", "bass", "低音增强", "重低音", "sound preset", "audio preset", "音效预设"], execute_shortcut: None, requires_input: false },
    PaletteCommand { id: PaletteCommandId::SoundMode("custom1"), upstream_id: "playback-sound-preset-custom1", title: "Sound: Custom 1", description: "Apply the first saved custom sound", keywords: &["custom 1", "custom sound 1", "自定义 1", "自定义音效1", "zidingyi1", "zdy1", "sound preset", "audio preset", "音效预设"], execute_shortcut: None, requires_input: false },
    PaletteCommand { id: PaletteCommandId::SoundMode("custom2"), upstream_id: "playback-sound-preset-custom2", title: "Sound: Custom 2", description: "Apply the second saved custom sound", keywords: &["custom 2", "custom sound 2", "自定义 2", "自定义音效2", "zidingyi2", "zdy2", "sound preset", "audio preset", "音效预设"], execute_shortcut: None, requires_input: false },
    PaletteCommand {
        id: PaletteCommandId::ReleaseModEqualizerCurve,
        upstream_id: "playback-sound-mod-curve-release",
        title: "Sound: Back to my own",
        description: "Take off the equalizer curve a mod put in place",
        keywords: &["mod curve", "restore sound", "my sound", "模组曲线", "换回音效", "我的音效"],
        execute_shortcut: None,
        requires_input: false,
    },
    // The stem mixer section of upstream settingsCommands: the toggle and
    // the three presets. `canUseStemMixer` is a device check upstream; the
    // rust controller discovers GPU/model absence at runtime and reports it
    // as its own status, so the commands always list.
    PaletteCommand {
        id: PaletteCommandId::StemMixerToggle,
        upstream_id: "stem-mixer-toggle",
        title: "Stem mixer",
        description: "Turn the live four-stem mixer on or off",
        keywords: &["stems", "stem separation", "demucs", "remix", "分轨", "调音台", "音轨分离"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::StemMixerKaraoke,
        upstream_id: "stem-mixer-karaoke",
        title: "Stem mixer: karaoke",
        description: "Take the vocals out of the playing song",
        keywords: &["karaoke", "instrumental", "no vocals", "stem mixer", "伴奏", "去人声", "分轨调音台"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::StemMixerVocals,
        upstream_id: "stem-mixer-vocals",
        title: "Stem mixer: vocals only",
        description: "Keep only the vocals of the playing song",
        keywords: &["vocals only", "acapella", "voice", "stem mixer", "只听人声", "清唱", "人声", "分轨调音台"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::StemMixerReset,
        upstream_id: "stem-mixer-reset",
        title: "Stem mixer: as recorded",
        description: "Put all four stems back to 1.0x",
        keywords: &["reset stems", "as recorded", "stem mixer", "恢复原始", "分轨调音台"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::Volume,
        upstream_id: "playback-volume",
        title: "Volume",
        description: "Adjust playback volume",
        keywords: &["volume slider", "音量", "音量条"],
        execute_shortcut: Some('v'),
        requires_input: true,
    },
    PaletteCommand {
        id: PaletteCommandId::Play,
        upstream_id: "playback-play",
        title: "Play",
        description: "Resume playback",
        keywords: &["播放"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::Pause,
        upstream_id: "playback-pause",
        title: "Pause",
        description: "Pause playback",
        keywords: &["暂停"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::Next,
        upstream_id: "playback-next",
        title: "Next track",
        description: "Play the next track",
        keywords: &["next", "下一首"],
        execute_shortcut: Some('n'),
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::Previous,
        upstream_id: "playback-prev",
        title: "Previous track",
        description: "Play the previous track",
        keywords: &["prev", "previous", "上一首"],
        execute_shortcut: Some('b'),
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleLoop,
        upstream_id: "playback-loop",
        title: "Toggle loop",
        description: "Change loop mode",
        keywords: &["loop", "循环"],
        execute_shortcut: Some('l'),
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::TogglePureMusic,
        upstream_id: "playback-toggle-pure-music",
        title: "Mark or unmark as instrumental",
        description: "Mark the current local song as instrumental so its lyrics are no longer matched automatically; run again to unmark",
        keywords: &["instrumental", "pure music", "no lyrics", "纯音乐", "标记纯音乐", "取消纯音乐", "无歌词"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::MatchLyrics,
        upstream_id: "playback-match-lyrics",
        title: "Match lyrics",
        description: "Open the lyric match window for the current song: search the sources by hand, pick a candidate, save the match",
        keywords: &["lyrics", "match", "lyric match", "ttml", "amll", "匹配歌词", "歌词匹配"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::AddToPlaylist,
        upstream_id: "playback-add-to-playlist",
        title: "Add to a playlist",
        description: "Put the current song in one of your playlists",
        keywords: &["add to playlist", "playlist", "collect", "添加到歌单", "收藏到歌单", "加入歌单"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SignInOnline,
        upstream_id: "account-sign-in",
        title: "Sign in to an online platform",
        description: "Open the sign-in window: pick a platform, scan its code or finish in the browser",
        keywords: &["sign in", "login", "account", "登录", "扫码", "账号"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SearchOnline,
        upstream_id: "search-current",
        title: "Search songs",
        description: "Search songs in the current source",
        keywords: &["search", "find", "song", "搜索", "搜歌"],
        execute_shortcut: Some('f'),
        requires_input: true,
    },
    PaletteCommand {
        id: PaletteCommandId::FilterView,
        upstream_id: "filter-view",
        title: "Filter this view",
        description: "Narrow the cards on screen by name",
        keywords: &["filter", "filter view", "narrow", "筛选", "过滤", "筛选视图"],
        execute_shortcut: None,
        requires_input: true,
    },
    PaletteCommand {
        id: PaletteCommandId::SongNotesWrite,
        upstream_id: "song-notes-write",
        title: "Write a comment",
        description: "Open the Moments page of the scratchpad for the current song",
        keywords: &["comment", "note", "tag", "review", "评论", "笔记", "标签", "写评论", "速记簿"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ThemeGenerateCurrent,
        upstream_id: "theme-generate-current",
        title: "Generate AI theme",
        description: "Generate an AI theme for the current song",
        keywords: &["ai theme", "theme generation", "generate theme", "生成AI主题", "生成主题", "主题生成", "aizhuti", "aizt"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ThemeQuickEditor,
        upstream_id: "theme-quick-editor",
        title: "Quick theme editor",
        description: "Quickly edit the current AI or custom theme",
        keywords: &["theme editor", "ai theme editor", "custom theme editor", "快速主题编辑器", "主题编辑器", "自定义主题编辑器"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ThemeSourceAi,
        upstream_id: "theme-source-ai",
        title: "Theme source: AI inference",
        description: "Generate song themes by having AI read the lyrics",
        keywords: &["theme source ai", "ai theme source", "theme generation source", "主题来源AI", "主题生成来源", "AI推断", "aituiduan", "ztsclly", "aitd"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ThemeSourceCover,
        upstream_id: "theme-source-cover",
        title: "Theme source: cover colors",
        description: "Generate song themes from the cover artwork palette",
        keywords: &["theme source cover", "cover theme source", "cover colors", "theme generation source", "主题来源封面", "封面取色", "主题生成来源", "fengmianqvse", "zhutilaiyuan"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::SongNotesMarkMoment,
        upstream_id: "song-notes-mark-moment",
        title: "Mark this moment",
        description: "Leave a timeline mark on the current song at this position",
        keywords: &["mark", "pin", "bookmark", "timestamp", "comment", "标记", "时刻", "书签", "时间轴", "评论", "图钉"],
        execute_shortcut: Some('k'),
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::VolumeUp,
        upstream_id: "playback-volume-up",
        title: "Volume up",
        description: "Raise the volume by 5%",
        keywords: &["louder", "increase volume", "音量加", "调大音量", "大声"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::VolumeDown,
        upstream_id: "playback-volume-down",
        title: "Volume down",
        description: "Lower the volume by 5%",
        keywords: &["quieter", "decrease volume", "音量减", "调小音量", "小声"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::Shuffle,
        upstream_id: "playback-shuffle",
        title: "Shuffle queue",
        description: "Shuffle the play queue",
        keywords: &["shuffle", "随机"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleLike,
        upstream_id: "playback-like",
        title: "Toggle like",
        description: "Like or unlike the playing song",
        keywords: &["like", "favorite", "喜欢"],
        execute_shortcut: None,
        requires_input: false,
    },
    PaletteCommand {
        id: PaletteCommandId::ToggleMute,
        upstream_id: "playback-mute",
        title: "Toggle mute",
        description: "Mute or unmute",
        keywords: &["mute", "静音"],
        execute_shortcut: Some('m'),
        requires_input: false,
    },
];

pub static COMMANDS: std::sync::LazyLock<Vec<PaletteCommand>> = std::sync::LazyLock::new(|| {
    let mut commands = CORE_COMMANDS.to_vec();
    commands.extend(crate::surface_catalog::surface_commands());
    commands
});

/// One command the query matched, in display order.
pub struct PaletteMatch {
    pub command: &'static PaletteCommand,
    /// The argument tail after an `input`-tier hit — upstream slices the
    /// words after the matched term as the command's input.
    pub input: String,
}

/// Upstream normalizeSearchText: lowercase, fold whitespace.
fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn split_words(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

/// The tiered matcher of upstream scoreEntry, simplified only where the
/// missing pieces (pinyin index, initials, fuzzy tier, frequency bonus) are
/// documented follow-ups: exact → input → prefix → contains, tier ordering
/// upstream-exact, terms are the title plus the declared keywords.
/// Upstream isAvailable for the commands that have one: the current
/// transition mode's own command is unlisted (already there, nothing to do).
pub fn is_available_pub(state: &AppState, command: &PaletteCommand) -> bool {
    is_available(state, command)
}

fn is_available(state: &AppState, command: &PaletteCommand) -> bool {
    let automix_mode = matches!(state.settings.audio.transition_mode, folia_store::TransitionMode::Automix);
    match command.id {
        PaletteCommandId::LyricStaffAbsorbCycle => state.settings.lyrics.staff_policy == "smart",
        PaletteCommandId::TogglePureMusic => state.playback.current().is_some(),
PaletteCommandId::SongNotesMarkMoment => state.playback.current().is_some(),
        // Upstream: "there whenever that button is (a song plays)".
        PaletteCommandId::LocatePlayingSong => state.playback.current().is_some(),
        PaletteCommandId::MachiCameraBar => state.machi_camera_bar_available(),
        // Upstream App.tsx:1681 — lyrics loaded or the song is marked instrumental.
        PaletteCommandId::ThemeGenerateCurrent => {
            !state.playback.lyrics().lines.is_empty() || state.playback.track_pure_music
        }
        PaletteCommandId::ThemeSourceAi => state.song_theme.generation_source != folia_store::ThemeGenerationSource::Ai,
        PaletteCommandId::ThemeSourceCover => state.song_theme.generation_source != folia_store::ThemeGenerationSource::Cover,
        PaletteCommandId::ClearQueue => !state.queue.is_empty(),
        // Upstream isAvailable: hidden when the provider has no FM modes. The port has no
        // station extra-radios yet, so the second half of upstream's guard is vacant.
        PaletteCommandId::FmMode => fm_mode_provider(state).is_some(),
        PaletteCommandId::FilterView => matches!(state.nav, crate::state::NavSurface::Collection),
        PaletteCommandId::TransitionModeCrossfade => automix_mode,
        PaletteCommandId::TransitionModeAutomix => !automix_mode,
        PaletteCommandId::ReleaseModEqualizerCurve => state.settings.audio.equalizer.mod_curve.is_some(),
        PaletteCommandId::SurfaceAction(id) => crate::surface_commands::available(state, id),
        PaletteCommandId::ToggleVoiceInputPause
        | PaletteCommandId::ToggleNativeMacFullscreen
        | PaletteCommandId::ToggleNativeMacTrafficLights => false,
        _ => true,
    }
}

/// The provider the FM mode command steers: the live radio's provider first, then the first
/// shown provider with mode support — upstream's active-provider rule adapted to the port's
/// multi-provider home.
pub fn fm_mode_provider(state: &AppState) -> Option<String> {
    let host = state.online.as_ref()?;
    let omni = host.omni();
    if let Some(fm) = state.fm_provider.as_deref().or(state.fm_begin_pending.as_deref())
        && omni.personal_fm_modes_supported(fm)
    {
        return Some(fm.to_owned());
    }
    omni.shown_providers()
        .into_iter()
        .map(|(id, _)| id)
        .find(|id| omni.personal_fm_modes_supported(id))
        .map(str::to_owned)
}

/// The picker rows `(command id, label)` in upstream ranking — fed by the omni-ported
/// build_personal_fm_matches, labels falling back to the catalogue's English fallbacks where
/// the port i18n has no entry yet.
fn fm_mode_rows_with_query(state: &AppState, query: &str) -> Vec<(String, String)> {
    let Some(provider) = fm_mode_provider(state) else { return Vec::new() };
    let Some(host) = state.online.as_ref() else { return Vec::new() };
    let catalog = host.omni().personal_fm_catalog(&provider);
    let current = state.personal_fm_store.get_personal_fm_selection(Some(&provider));
    let translate = |_key: &str, fallback: Option<&str>| fallback.unwrap_or(_key).to_owned();
    folia_omni::build_personal_fm_matches(&catalog, &current, query, translate)
        .into_iter()
        .filter_map(|row| Some((row.get("id")?.as_str()?.to_owned(), row.get("title")?.as_str()?.to_owned())))
        .collect()
}

pub fn fm_mode_rows(state: &AppState) -> Vec<(String, String)> {
    fm_mode_rows_with_query(state, &state.palette.query_text())
}

pub const VISUALIZER_PICKER_MODES: [&str; 19] = [
    "cadenza", "cappella", "claddagh", "classic", "diorama", "fume", "hanabi", "lumiere", "machi",
    "metaphor", "monet", "nebbia", "partita", "pendolo", "sonnet", "still", "tempera", "tilt", "tune",
];
pub const BACKGROUND_PICKER_MODES: [&str; 6] = ["common", "latent", "monet", "nomand", "sora", "url"];
pub const NATIVE_SMTC_COVER_SIZES: [&str; 4] = ["original", "1024", "512", "300"];
pub const GPU_PREFERENCE_COMMANDS: [&str; 3] = ["auto", "high-performance", "low-power"];

fn dynamic_command(
    upstream_id: String,
    title: String,
    description: String,
    keywords: Vec<String>,
    requires_input: bool,
) -> &'static PaletteCommand {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<String, &'static PaletteCommand>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(command) = guard.get(&upstream_id) {
        return command;
    }
    let id_static: &'static str = Box::leak(upstream_id.clone().into_boxed_str());
    let title_static: &'static str = Box::leak(title.into_boxed_str());
    let description_static: &'static str = Box::leak(description.into_boxed_str());
    let keywords_static: &'static [&'static str] = Box::leak(
        keywords.into_iter().map(|keyword| Box::leak(keyword.into_boxed_str()) as &'static str).collect::<Vec<_>>().into_boxed_slice(),
    );
    let command: &'static PaletteCommand = Box::leak(Box::new(PaletteCommand {
        id: PaletteCommandId::SurfaceAction(id_static),
        upstream_id: id_static,
        title: title_static,
        description: description_static,
        keywords: keywords_static,
        execute_shortcut: None,
        requires_input,
    }));
    guard.insert(upstream_id, command);
    command
}

/// All state-dependent palette families: `fm-mode-pick-*`, `fm-scene-pick-*`,
/// `search-history-<index>`, `search-<provider>`, per-source switches,
/// `gpu-preference-<preference>`, `native-smtc-cover-size-<size>` and the
/// visualizer/background picker rows.
pub fn dynamic_commands(state: &AppState) -> Vec<&'static PaletteCommand> {
    let mut out = Vec::new();
    for (command_id, label) in fm_mode_rows_with_query(state, "") {
        let option = folia_omni::read_personal_fm_option(&command_id);
        let kind = option.get("kind").and_then(serde_json::Value::as_str).unwrap_or("mode");
        out.push(dynamic_command(
            command_id,
            label.clone(),
            format!("Radio {kind}: {label}"),
            vec![label, kind.to_owned(), "fm".to_owned(), "radio".to_owned()],
            false,
        ));
    }
    for (index, query) in state.settings.search.history.iter().enumerate() {
        out.push(dynamic_command(
            format!("search-history-{index}"),
            query.clone(),
            "Recent search · search again".to_owned(),
            vec![query.clone(), "search history".to_owned(), "recent search".to_owned()],
            false,
        ));
    }
    if let Some(host) = state.online.as_ref() {
        for (provider_id, label) in host.omni().shown_providers() {
            out.push(provider_search_command(provider_id, label));
        }
        for (provider_id, label) in host.omni().providers() {
            let current = host.omni().source_state(provider_id);
            let current = current.as_str();
            for (target, command_suffix, verb) in [
                ("enabled", "enable", "Enable"),
                ("matching", "matching", "Use only for matching"),
                ("disabled", "disable", "Disable"),
            ] {
                if target == current {
                    continue;
                }
                out.push(dynamic_command(
                    format!("source-{command_suffix}-{provider_id}"),
                    format!("{verb}: {label}"),
                    format!("{verb} the {label} source"),
                    vec![
                        provider_id.to_owned(),
                        label.to_owned(),
                        "source".to_owned(),
                        target.to_owned(),
                        "matching".to_owned(),
                    ],
                    false,
                ));
            }
        }
    }
    if cfg!(windows) {
        let current = match state.settings.graphics.gpu_preference {
            folia_store::GpuPreference::Auto => "auto",
            folia_store::GpuPreference::HighPerformance => "high-performance",
            folia_store::GpuPreference::LowPower => "low-power",
        };
        for (pref, label) in [
            ("auto", "Render GPU: Auto"),
            ("high-performance", "Render GPU: High performance"),
            ("low-power", "Render GPU: Power saving"),
        ] {
            if pref == current {
                continue;
            }
            out.push(dynamic_command(
                format!("gpu-preference-{pref}"),
                label.to_owned(),
                "Choose the graphics card the app renders on; applies after a restart".to_owned(),
                vec![pref.to_owned(), "render gpu".to_owned(), "graphics card".to_owned(), "gpu".to_owned()],
                false,
            ));
        }
        if state.settings.desktop.native_smtc_enabled {
            let current = state.settings.desktop.native_smtc_cover_size.as_str();
            for size in NATIVE_SMTC_COVER_SIZES {
                if size == current {
                    continue;
                }
                let label = if size == "original" { "Original".to_owned() } else { format!("{size} px") };
                out.push(dynamic_command(
                    format!("native-smtc-cover-size-{size}"),
                    format!("System media controls cover: {label}"),
                    "Choose the cover size handed to Windows system media controls".to_owned(),
                    vec!["smtc cover".to_owned(), "native smtc".to_owned(), size.to_owned(), "system media controls".to_owned()],
                    false,
                ));
            }
        }
    }
    for mode in VISUALIZER_PICKER_MODES {
        let mut chars = mode.chars();
        let label = chars.next().map(|c| format!("{}{}", c.to_ascii_uppercase(), chars.as_str())).unwrap_or_else(|| mode.to_owned());
        out.push(dynamic_command(
            format!("visualizer-pick-{mode}"),
            label.clone(),
            format!("Switch the lyric animation to {label}"),
            vec![mode.to_owned(), "visualizer".to_owned(), "picker".to_owned(), label],
            false,
        ));
    }
    for mode in BACKGROUND_PICKER_MODES {
        let mut chars = mode.chars();
        let label = chars.next().map(|c| format!("{}{}", c.to_ascii_uppercase(), chars.as_str())).unwrap_or_else(|| mode.to_owned());
        out.push(dynamic_command(
            format!("background-pick-{mode}"),
            label.clone(),
            format!("Switch the visualizer background to {label}"),
            vec![mode.to_owned(), "background".to_owned(), "picker".to_owned(), label],
            false,
        ));
    }
    out
}

pub fn rank_commands(query: &str) -> Vec<PaletteMatch> {
    rank_commands_filtered(query, |_| true)
}

pub fn rank_commands_for(state: &AppState, query: &str) -> Vec<PaletteMatch> {
    rank_commands_filtered(query, |command| is_available(state, command))
}

fn rank_commands_filtered(query: &str, available: impl Fn(&PaletteCommand) -> bool) -> Vec<PaletteMatch> {
    let normalized = normalize(query);
    if normalized.is_empty() {
        // The landing list: upstream leads with recents then the declared
        // landing set; neither exists yet — registry order, same cap.
        return COMMANDS
            .iter()
            .filter(|command| available(command))
            .take(MAX_MATCHES)
            .map(|command| PaletteMatch { command, input: String::new() })
            .collect();
    }
    let mut exact: Vec<&PaletteCommand> = Vec::new();
    let mut input: Vec<(&PaletteCommand, String)> = Vec::new();
    let mut prefix: Vec<&PaletteCommand> = Vec::new();
    let mut contains: Vec<&PaletteCommand> = Vec::new();
    for command in COMMANDS.iter().filter(|command| available(command)) {
        let mut terms: Vec<String> = std::iter::once(normalize(command.title))
            .chain(command.keywords.iter().map(|keyword| normalize(keyword)))
            .collect();
        terms.dedup();
        let haystack = terms.join(" ");
        let mut placed = false;
        for term in &terms {
            if *term == normalized {
                exact.push(command);
                placed = true;
                break;
            }
            // input tier: the query starts with the term and the rest is the
            // argument — upstream slices by WORD COUNT, immune to folded
            // whitespace inside either side.
            if command.requires_input && normalized.starts_with(term.as_str()) {
                let rest = &normalized[term.len()..];
                if rest.is_empty() || rest.starts_with(' ') {
                    let term_word_count = split_words(term).len();
                    let argument =
                        query.trim().split_whitespace().skip(term_word_count).collect::<Vec<_>>().join(" ");
                    input.push((command, argument));
                    placed = true;
                    break;
                }
            }
        }
        if placed {
            continue;
        }
        if terms.iter().any(|term| term.starts_with(normalized.as_str())) {
            prefix.push(command);
        } else if haystack.contains(normalized.as_str()) {
            contains.push(command);
        }
    }
    let mut out: Vec<PaletteMatch> = Vec::new();
    out.extend(exact.into_iter().map(|command| PaletteMatch { command, input: String::new() }));
    out.extend(input.into_iter().map(|(command, argument)| PaletteMatch { command, input: argument }));
    out.extend(prefix.into_iter().map(|command| PaletteMatch { command, input: String::new() }));
    out.extend(contains.into_iter().map(|command| PaletteMatch { command, input: String::new() }));
    out.truncate(MAX_MATCHES);
    out
}

/// The volume command's parser, verbatim from upstream volumeCommand.ts:
/// finite, 0..=100 after trimming, anything else rejects.
pub fn parse_volume_percent(input: &str) -> Option<f64> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let value: f64 = trimmed.parse().ok()?;
    (value.is_finite() && (0.0..=100.0).contains(&value)).then_some(value)
}

/// Palette state: open/closed, the query text, the highlighted row, and the
/// input mode a `requiresInput` command puts the palette into once activated
/// (upstream: the command's input phase with its own preview line).
pub struct PaletteState {
    pub open: bool,
    pub query: rune::TextEdit,
    pub active_index: usize,
    /// The command currently collecting its argument, if any.
    pub input_command: Option<PaletteCommandId>,
    /// Execute mode — upstream's `:` surface: the input is a vim-style key
    /// buffer, not a search; an exact shortcut fires without Enter.
    pub execute_mode: bool,
    pub execute_buffer: String,
}

impl Default for PaletteState {
    fn default() -> Self {
        Self { open: false, query: rune::TextEdit::default(), active_index: 0, input_command: None, execute_mode: false, execute_buffer: String::new() }
    }
}

impl PaletteState {
    /// Upstream close(): query, composition, selection and the active command
    /// all reset — reopening starts blank.
    pub fn close(&mut self) {
        self.execute_mode = false;
        self.execute_buffer.clear();
        self.open = false;
        self.query = rune::TextEdit::default();
        self.active_index = 0;
        self.input_command = None;
    }

    pub fn open_fresh(&mut self) {
        self.close();
        self.open = true;
    }

    pub fn query_text(&self) -> String {
        self.query.text.clone()
    }

    pub fn matches(&self, state: &AppState) -> Vec<PaletteMatch> {
        let query = self.query_text();
        let mut commands: Vec<&'static PaletteCommand> = available_commands(state).into_iter().filter(|c| is_available(state, c)).collect();
        for command in dynamic_commands(state) {
            if is_available(state, command) && !commands.iter().any(|existing| existing.upstream_id == command.upstream_id) {
                commands.push(command);
            }
        }
        let frequency: std::collections::HashMap<String, f64> =
            state.palette_usage.commands.iter().map(|(id, use_)| (id.clone(), use_.count)).collect();
        let mut ranked: Vec<PaletteMatch> = crate::palette_search::rank_commands_upstream(&query, &commands, &state.palette_usage.recent, "en", &frequency)
            .into_iter()
            .map(|m| PaletteMatch { command: m.command, input: m.input })
            .collect();
        ranked
    }
}

fn provider_search_command(provider_id: &'static str, label: &'static str) -> &'static PaletteCommand {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<&'static str, &'static PaletteCommand>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(command) = guard.get(provider_id) {
        return command;
    }
    let upstream_id: &'static str = Box::leak(format!("search-{provider_id}").into_boxed_str());
    let title: &'static str = Box::leak(format!("Search {label} songs").into_boxed_str());
    let description: &'static str = Box::leak(format!("Search songs on {label}").into_boxed_str());
    let keywords: &'static [&'static str] = Box::leak(vec![provider_id, label, "search"].into_boxed_slice());
    let command: &'static PaletteCommand = Box::leak(Box::new(PaletteCommand {
        id: PaletteCommandId::SurfaceAction(upstream_id),
        upstream_id,
        title,
        description,
        keywords,
        execute_shortcut: None,
        requires_input: true,
    }));
    guard.insert(provider_id, command);
    command
}

// ---------------------------------------------------------------------------
// The custom shortcut — upstream customShortcut.ts: Alt plus one letter runs
// one command, defined by the listener. The picker surface does not exist in
// the rune port yet (the binding is edited in interaction.toml), but the
// resolution discipline is upstream's exactly: a binding the picker would
// refuse cannot fire either.

/// Upstream BUILT_IN_STROKES: the palette's own entries, not in the registry.
const BUILT_IN_STROKES: [&str; 2] = ["s", "ctrl+k"];

/// Every stroke that already opens something. The rune registry carries no
/// openHotkey fields — the open hotkeys live in the key router (ctrl+k the
/// palette, ctrl+p the queue surface) — so they are listed beside the
/// built-ins exactly as upstream's collection would produce them.
fn reserved_shortcut_strokes() -> [&'static str; 4] {
    ["s", "ctrl+k", "ctrl+p", "ctrl+shift+f"]
}

/// `isCustomShortcutLetterAvailable` — a letter the registry has claimed
/// goes quiet rather than fighting whatever took it.
pub fn custom_shortcut_letter_available(letter: &str) -> bool {
    // Upstream's check is exactly `alt+<letter>` absent from the reserved
    // strokes — nothing claims Alt today, so every letter a–z is available.
    // (The bare BUILT_IN strokes never match an `alt+` lookup upstream
    // either; that is upstream's own truth, not a bug to fix here.)
    let letter = letter.to_ascii_lowercase();
    letter.len() == 1
        && letter.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && !reserved_shortcut_strokes().contains(&format!("alt+{letter}").as_str())
}

/// `resolveCustomShortcutCommand` — the command a stored binding actually
/// runs, or none. Upstream additionally requires the command to be
/// scope-independent; the rune registry has no scoped commands (every
/// command here executes globally), so a known id resolves, an unknown or
/// since-removed one goes quiet exactly as upstream.
pub fn resolve_custom_shortcut(letter: &str, command_id: &str) -> Option<PaletteCommandId> {
    if letter.is_empty() || command_id.is_empty() || !custom_shortcut_letter_available(letter) {
        return None;
    }
    COMMANDS.iter().find(|command| command.upstream_id == command_id).map(|command| command.id)
}

/// Upstream `resolvePinnedCommandSlots`: the three pinned ids resolved against
/// the AVAILABLE registry — an unknown, unavailable or since-removed id yields
/// an empty slot rather than a dead button.
pub fn pinned_commands(state: &AppState) -> [Option<&'static PaletteCommand>; 3] {
    let ids = &state.settings.interaction.pinned_commands;
    let mut out: [Option<&'static PaletteCommand>; 3] = [None, None, None];
    for (index, slot) in ids.iter().enumerate() {
        if let Some(id) = slot.as_deref() {
            out[index] = COMMANDS
                .iter()
                .find(|command| command.upstream_id == id && is_available(state, command));
        }
    }
    out
}

/// Execute a command against the app state. Returns false when the execution
/// rejected its input (upstream: the palette stays open with the invalid
/// input intact).
pub fn execute(state: &mut AppState, id: PaletteCommandId, input: &str) -> bool {
    let handled = execute_inner(state, id, input);
    if handled {
        if let PaletteCommandId::FoliumCommand(command_id) = id {
            state.record_palette_use(&format!("folium:{command_id}"));
        } else if let Some(command) = COMMANDS.iter().find(|c| c.id == id) {
            state.record_palette_use(command.upstream_id);
        }
    }
    handled
}

fn execute_inner(state: &mut AppState, id: PaletteCommandId, input: &str) -> bool {
    match id {
        PaletteCommandId::SurfaceAction(surface_id) => crate::surface_commands::execute(state, surface_id, input),
        // Upstream: the queue command carries no action of its own — it is
        // a mode whose surface owns the search, and plain execute rejects.
        PaletteCommandId::Queue => false,
        // The FM mode command is a mode whose picker surface owns the rows — plain execute
        // rejects exactly as the queue command does.
        PaletteCommandId::FmMode => false,
        PaletteCommandId::FoliumCommand(command_id) => {
            let Some((command_id, params)) = state
                .mods
                .as_ref()
                .and_then(|mods| mods.snapshot().commands.iter().find(|command| command.id == command_id))
                .map(|command| (command.id.clone(), command.params.clone()))
            else {
                return false;
            };
            if params.is_empty() {
                state.mod_command_run(&command_id, &params);
                true
            } else {
                // Upstream gives parameterized commands a form surface and an
                // execute function that deliberately never runs directly.
                false
            }
        }
        PaletteCommandId::LyricStaffPolicyCycle => {
            state.cycle_lyric_staff_policy();
            true
        }
        PaletteCommandId::LyricStaffAbsorbCycle => {
            state.cycle_lyric_staff_absorb_mode();
            true
        }
        PaletteCommandId::ToggleFullscreen => {
            // The windowing request belongs to the event layer — the key
            // handler owns the Tx, so execution raises a flag it applies.
            state.pending_fullscreen_toggle = true;
            true
        }
        PaletteCommandId::ClearQueue => {
            if state.queue.is_empty() {
                return false;
            }
            state.clear_queue();
            true
        }
        PaletteCommandId::SleepTimer => {
            let configured = state.sleep_timer_configured_minutes();
            match crate::sleep_timer::parse_sleep_timer_query(input, configured) {
                crate::sleep_timer::SleepTimerQuery::Enable { total_minutes } => {
                    state.arm_sleep_timer(total_minutes);
                    true
                }
                crate::sleep_timer::SleepTimerQuery::Disable => {
                    state.disarm_sleep_timer();
                    true
                }
                crate::sleep_timer::SleepTimerQuery::Error { .. } => false,
            }
        }
        PaletteCommandId::OpenSettings(section) => {
            state.open_settings(section);
            true
        }
        PaletteCommandId::OpenSettingsAnchor(section, _anchor) => {
            if section == crate::settings_ui::SettingsSection::About && _anchor.is_none() {
                state.open_help_modal(crate::help_ui::HelpTab::Guide);
                return true;
            }
            state.open_settings(section);
            true
        }
        PaletteCommandId::AutomixToggle => {
            let next = !state.settings.audio.automix.enabled;
            state.set_automix_enabled(next);
            true
        }
        PaletteCommandId::TransitionModeCrossfade => {
            // Upstream: already there is a rejection, the palette stays open.
            if matches!(state.settings.audio.transition_mode, folia_store::TransitionMode::Crossfade) {
                return false;
            }
            state.set_transition_mode(false);
            true
        }
        PaletteCommandId::TransitionModeAutomix => {
            if matches!(state.settings.audio.transition_mode, folia_store::TransitionMode::Automix) {
                return false;
            }
            state.set_transition_mode(true);
            true
        }
        PaletteCommandId::SwitchVisualizer(mode) => {
            state.set_visualizer_style(mode);
            true
        }
        PaletteCommandId::BackgroundMode(mode) => {
            state.set_background_mode(mode);
            true
        }
        PaletteCommandId::LatentVariant(variant) => {
            // Upstream: switch the mode AND rewrite displayMode in one go.
            state.set_background_mode("latent");
            let mut tuning = folia_visualizer::LatentTuning::read(state.settings.visualizer.tables.get("latent_background_tuning"));
            tuning.layers = match variant {
                "dithering" => folia_visualizer::LatentLayers::Dither,
                "mesh" => folia_visualizer::LatentLayers::Mesh,
                _ => folia_visualizer::LatentLayers::Both,
            };
            state.settings.set_background_tuning("latent_background_tuning", tuning.table());
            state.apply_settings_to_config();
            true
        }
        PaletteCommandId::MonetLayout(half) => {
            state.set_background_mode("monet");
            let mut tuning = folia_visualizer::monet_background::Tuning::read(state.settings.visualizer.tables.get("monet_background_tuning"));
            tuning.half = half;
            state.settings.set_background_tuning("monet_background_tuning", tuning.table());
            state.apply_settings_to_config();
            true
        }
        PaletteCommandId::RandomPerSong => {
            state.settings.appearance.visualizer_random_per_song = !state.settings.appearance.visualizer_random_per_song;
            state.settings.save_appearance();
            true
        }
        PaletteCommandId::ExportLyricsFia | PaletteCommandId::ExportLyricsLrc => {
            // Upstream reports through setStatusMsg; the rune shell has no
            // status surface yet, so the outcome is logged.
            let format = if matches!(id, PaletteCommandId::ExportLyricsFia) { "fia" } else { "lrc" };
            match state.export_current_lyrics(format) {
                Ok(path) => tracing::info!(path = %path.display(), "lyrics exported"),
                Err(reason) => tracing::warn!(%reason, "lyric export skipped"),
            }
            true
        }
        PaletteCommandId::CopyObsCss => {
            if !state.has_uploaded_obs_asset() {
                tracing::info!("OBS CSS copy skipped: no uploaded OBS assets are in use");
                return true;
            }
            match state.build_obs_custom_css() {
                Some(result) => {
                    let copied = arboard::Clipboard::new()
                        .and_then(|mut clipboard| clipboard.set_text(result.css))
                        .is_ok();
                    if copied {
                        tracing::info!(degraded_gif_count = result.degraded_gif_count, "OBS CSS copied");
                    } else {
                        tracing::warn!("OBS CSS clipboard write failed");
                    }
                }
                None => tracing::warn!("OBS CSS production failed"),
            }
            true
        }
        PaletteCommandId::ToggleNeteaseScrobble => {
            state.settings.playback.netease_scrobble_enabled = !state.settings.playback.netease_scrobble_enabled;
            state.settings.save_playback();
            true
        }
        PaletteCommandId::ToggleAutoAiSegmentation => {
            state.settings.lyrics.auto_ai_segmentation = !state.settings.lyrics.auto_ai_segmentation;
            state.settings.save_lyrics();
            true
        }
        PaletteCommandId::ToggleKeepProviderWordTiming => {
            state.settings.lyrics.keep_provider_word_timing = !state.settings.lyrics.keep_provider_word_timing;
            state.settings.save_lyrics();
            true
        }
        PaletteCommandId::ToggleUiZoom => {
            state.settings.desktop.ui_zoom_enabled = !state.settings.desktop.ui_zoom_enabled;
            state.settings.save_desktop();
            true
        }
        PaletteCommandId::ToggleBackgroundThrottling => {
            state.settings.graphics.background_throttling = !state.settings.graphics.background_throttling;
            state.settings.save_graphics();
            true
        }
        PaletteCommandId::ToggleCloseToTray => {
            state.settings.desktop.close_to_tray = !state.settings.desktop.close_to_tray;
            state.settings.save_desktop();
            true
        }
        PaletteCommandId::ToggleFollowSystemReducedMotion => {
            state.settings.graphics.motion.follow_system = !state.settings.graphics.motion.follow_system;
            state.settings.save_graphics();
            true
        }
        PaletteCommandId::ToggleTitlebarSide => {
            state.settings.desktop.titlebar_side = match state.settings.desktop.titlebar_side {
                folia_store::TitlebarSide::Left => folia_store::TitlebarSide::Right,
                folia_store::TitlebarSide::Right => folia_store::TitlebarSide::Left,
            };
            state.settings.save_desktop();
            true
        }
        PaletteCommandId::ToggleFullscreenButton => {
            state.settings.desktop.hide_fullscreen_button = !state.settings.desktop.hide_fullscreen_button;
            state.settings.save_desktop();
            true
        }
        PaletteCommandId::ToggleReduceLatticeMotion => {
            state.settings.graphics.motion.lattice = !state.settings.graphics.motion.lattice;
            state.settings.save_graphics();
            true
        }
        PaletteCommandId::ToggleHomeCardPosition => {
            state.settings.home.remember_home_card_position = !state.settings.home.remember_home_card_position;
            state.settings.save_home();
            true
        }
        PaletteCommandId::ToggleTranscodeFallback => {
            state.settings.playback.transcode_fallback = !state.settings.playback.transcode_fallback;
            state.settings.save_playback();
            true
        }
        PaletteCommandId::ToggleSubtitleBackground => {
            state.settings.appearance.subtitle.background = !state.settings.appearance.subtitle.background;
            state.settings.save_appearance();
            true
        }
        PaletteCommandId::ToggleBottomSubtitleOverlay => {
            state.settings.appearance.subtitle.hide_translation = !state.settings.appearance.subtitle.hide_translation;
            state.settings.save_appearance();
            true
        }
        PaletteCommandId::CycleSubtitleContentMode => {
            // Upstream cycleSubtitleContentMode: translation -> romanization -> both -> translation.
            state.settings.appearance.subtitle.content_mode = match state.settings.appearance.subtitle.content_mode {
                folia_core::SubtitleContentMode::Translation => folia_core::SubtitleContentMode::Romanization,
                folia_core::SubtitleContentMode::Romanization => folia_core::SubtitleContentMode::Both,
                _ => folia_core::SubtitleContentMode::Translation,
            };
            state.settings.save_appearance();
            true
        }
        PaletteCommandId::TogglePlayerBackButton => {
            state.settings.player.always_show_back_button = !state.settings.player.always_show_back_button;
            state.settings.save_player();
            true
        }
        PaletteCommandId::ToggleTrackSwitchButtons => {
            state.settings.player.always_show_track_switch_buttons = !state.settings.player.always_show_track_switch_buttons;
            state.settings.save_player();
            true
        }
        PaletteCommandId::ToggleMainWindowTitlebar => {
            state.settings.player.always_show_main_window_titlebar = !state.settings.player.always_show_main_window_titlebar;
            state.settings.save_player();
            true
        }
        PaletteCommandId::TogglePlayerHeaderBlur => {
            state.settings.player.header_blur = !state.settings.player.header_blur;
            state.settings.save_player();
            true
        }
        PaletteCommandId::ToggleHifiExclusive => {
            state.settings.hifi.exclusive = !state.settings.hifi.exclusive;
            state.settings.save_hifi();
            true
        }
        PaletteCommandId::ToggleHifiNavidrome => {
            state.settings.hifi.navidrome = !state.settings.hifi.navidrome;
            state.settings.save_hifi();
            true
        }
        PaletteCommandId::TogglePonderTouchButton => {
            state.settings.ponder.touch_button = !state.settings.ponder.touch_button;
            state.settings.save_ponder();
            true
        }
        PaletteCommandId::ToggleRemoteHideTitlebar => {
            state.settings.remote.appearance.hide_titlebar = !state.settings.remote.appearance.hide_titlebar;
            state.settings.save_remote();
            true
        }
        PaletteCommandId::ToggleRemoteExpandCover => {
            state.settings.remote.appearance.expand_cover = !state.settings.remote.appearance.expand_cover;
            state.settings.save_remote();
            true
        }
        PaletteCommandId::ToggleRemoteTextShade => {
            state.settings.remote.appearance.text_shade = !state.settings.remote.appearance.text_shade;
            state.settings.save_remote();
            true
        }
        PaletteCommandId::ToggleRemoteLyricPairs => {
            // Upstream withRemoteLyricPairs: pairs flips 1 <-> 2.
            state.settings.remote.appearance.lyric_pairs = if state.settings.remote.appearance.lyric_pairs == 2 { 1 } else { 2 };
            state.settings.save_remote();
            true
        }
        PaletteCommandId::ToggleGlowBlurQuantize => {
            state.settings.graphics.glow_blur_quantize = !state.settings.graphics.glow_blur_quantize;
            state.settings.save_graphics();
            true
        }
        PaletteCommandId::ToggleLibraryWallHomeFinite => {
            state.settings.home.library_wall_home_finite = !state.settings.home.library_wall_home_finite;
            state.settings.save_home();
            true
        }
        PaletteCommandId::ToggleLibraryWallStackEdges => {
            state.settings.home.library_wall_stack_edges = !state.settings.home.library_wall_stack_edges;
            state.settings.save_home();
            true
        }
        PaletteCommandId::ToggleLibraryWallCollectionTilt => {
            state.settings.home.library_wall_collection_tilt = !state.settings.home.library_wall_collection_tilt;
            state.settings.save_home();
            true
        }
        PaletteCommandId::LibrarySuitePicker => {
            let current = folia_ui_rune::bravais::LibrarySuiteId::from_str_opt(&state.settings.home.library_suite)
                .unwrap_or(folia_ui_rune::bravais::LibrarySuiteId::Bravais);
            let next = match current {
                folia_ui_rune::bravais::LibrarySuiteId::Bravais => folia_ui_rune::bravais::LibrarySuiteId::Grid,
                folia_ui_rune::bravais::LibrarySuiteId::Grid | folia_ui_rune::bravais::LibrarySuiteId::Tui => {
                    folia_ui_rune::bravais::LibrarySuiteId::Bravais
                }
            };
            state.set_library_suite(next.as_str());
            true
        }
        PaletteCommandId::LibrarySuiteBravais => {
            state.set_library_suite("bravais");
            true
        }
        PaletteCommandId::LibrarySuiteGrid => {
            state.set_library_suite("grid");
            true
        }
        PaletteCommandId::ToggleLocalLibraryAutoScan => {
            state.settings.home.local_library_auto_scan = !state.settings.home.local_library_auto_scan;
            state.settings.save_home();
            true
        }
        PaletteCommandId::ToggleScratchpadHandle => {
            state.settings.home.scratchpad.show_handle = !state.settings.home.scratchpad.show_handle;
            state.settings.save_home();
            true
        }
        PaletteCommandId::LanguageSystem
        | PaletteCommandId::LanguageEn
        | PaletteCommandId::LanguageZhCn
        | PaletteCommandId::LanguageZhTw
        | PaletteCommandId::LanguageIn
        | PaletteCommandId::LanguageVi => {
            // Upstream createAppLanguageCommand: write the preference; the
            // resolved locale re-renders through the settings watcher.
            use folia_core::LanguagePreference;
            use folia_core::Language;
            state.settings.general.language = match id {
                PaletteCommandId::LanguageSystem => LanguagePreference::System,
                PaletteCommandId::LanguageEn => LanguagePreference::Fixed(Language::En),
                PaletteCommandId::LanguageZhCn => LanguagePreference::Fixed(Language::ZhCn),
                PaletteCommandId::LanguageZhTw => LanguagePreference::Fixed(Language::ZhTw),
                PaletteCommandId::LanguageIn => LanguagePreference::Fixed(Language::In),
                _ => LanguagePreference::Fixed(Language::Vi),
            };
            state.settings.save_general();
            true
        }
        PaletteCommandId::EntryViewPlayer | PaletteCommandId::EntryViewLattice | PaletteCommandId::EntryViewStay => {
            state.settings.playback.entry_view = match id {
                PaletteCommandId::EntryViewPlayer => folia_store::PlaybackEntryView::Player,
                PaletteCommandId::EntryViewLattice => folia_store::PlaybackEntryView::Lattice,
                _ => folia_store::PlaybackEntryView::Stay,
            };
            state.settings.save_playback();
            true
        }
        PaletteCommandId::PonderHintsAlways | PaletteCommandId::PonderHintsUnseen | PaletteCommandId::PonderHintsOff => {
            state.settings.ponder.hint_visibility = match id {
                PaletteCommandId::PonderHintsAlways => folia_store::PonderHintVisibility::Always,
                PaletteCommandId::PonderHintsUnseen => folia_store::PonderHintVisibility::Unseen,
                _ => folia_store::PonderHintVisibility::Off,
            };
            state.settings.save_ponder();
            true
        }
        PaletteCommandId::ToggleVoiceInputPause => {
            state.settings.desktop.voice_input_pause = !state.settings.desktop.voice_input_pause;
            state.settings.save_desktop();
            true
        }
        PaletteCommandId::TogglePreventDisplaySleep => {
            state.settings.desktop.keep_screen_awake = !state.settings.desktop.keep_screen_awake;
            state.settings.save_desktop();
            true
        }
        PaletteCommandId::ToggleCommunityMods => {
            // Upstream's main process asks for confirmation before enabling;
            // the stored flip is the portable core and there is no mod
            // loader in this port yet — the key is stored for parity.
            state.settings.desktop.mod_community_enabled = !state.settings.desktop.mod_community_enabled;
            state.settings.save_desktop();
            true
        }
        PaletteCommandId::UiZoomIn | PaletteCommandId::UiZoomOut => {
            // Upstream stepUiZoom: ladder [50,67,75,80,90,100,110,125,150],
            // 100 is the disabled state; hitting it turns zoom off while the
            // step stays so re-enabling returns to it. Ends of the ladder
            // are a no-op (upstream returns false).
            const LADDER: [u16; 9] = [50, 67, 75, 80, 90, 100, 110, 125, 150];
            let cur = if state.settings.desktop.ui_zoom_enabled { state.settings.desktop.ui_zoom_step } else { 100 };
            let Some(pos) = LADDER.iter().position(|&v| v == cur) else { return false };
            let dir: i32 = if matches!(id, PaletteCommandId::UiZoomIn) { 1 } else { -1 };
            let next_idx = pos as i32 + dir;
            if next_idx < 0 || next_idx >= LADDER.len() as i32 { return false }
            let next = LADDER[next_idx as usize];
            if next == 100 {
                state.settings.desktop.ui_zoom_enabled = false;
            } else {
                state.settings.desktop.ui_zoom_enabled = true;
                state.settings.desktop.ui_zoom_step = next;
            }
            state.settings.save_desktop();
            true
        }
        PaletteCommandId::ToggleTransitionPerformance => {
            state.settings.audio.transition_performance = !state.settings.audio.transition_performance;
            state.settings.save_audio();
            true
        }
        PaletteCommandId::ToggleNativeMacFullscreen => {
            state.settings.desktop.use_native_mac_fullscreen_button = !state.settings.desktop.use_native_mac_fullscreen_button;
            state.settings.save_desktop();
            true
        }
        PaletteCommandId::ToggleNativeMacTrafficLights => {
            state.settings.desktop.use_native_mac_traffic_lights = !state.settings.desktop.use_native_mac_traffic_lights;
            state.settings.save_desktop();
            true
        }
        PaletteCommandId::NebbiaBehindCycle | PaletteCommandId::NebbiaGlassCycle => {
            // Upstream cycles the choice list by index — behind: night/aquarium/backdrop,
            // glass: rain/dew/snow — writing the tuning table only.
            let (key, choices) = if matches!(id, PaletteCommandId::NebbiaBehindCycle) {
                ("behind", ["night", "aquarium", "backdrop"])
            } else {
                ("glass", ["rain", "dew", "snow"])
            };
            let style = folia_visualizer::Style::Nebbia;
            let values = state.settings.tuning_of(style);
            let current = values.choice(style.manifest(), key);
            let index = choices.iter().position(|choice| *choice == current).unwrap_or(0);
            let next = choices[(index + 1) % choices.len()];
            state.workbench_set_choice(style, key, next);
            true
        }
        PaletteCommandId::MachiCameraBar => {
            state.toggle_machi_camera_bar();
            true
        }
        PaletteCommandId::ScratchpadToggle => {
            state.scratchpad_toggle_open();
            true
        }
        PaletteCommandId::ScratchpadCollectCurrent => {
            state.collect_current_to_scratchpad();
            true
        }
        PaletteCommandId::LocatePlayingSong => {
            state.locate_playing_song();
            true
        }
        PaletteCommandId::ImportLibraryFolder => {
            state.import_library_folder();
            true
        }
        PaletteCommandId::NavigateHome => {
            // navigateToHome: the collection grid is the ported home surface.
            state.open_collection();
            true
        }
        PaletteCommandId::HomePlaylists | PaletteCommandId::HomeFolia => {
            if state.nav != crate::state::NavSurface::Collection {
                state.open_collection();
            }
            state.open_playlist_host();
            true
        }
        PaletteCommandId::NavigatePlayer => {
            state.close_collection();
            true
        }
        PaletteCommandId::OpenStagePlayer => state.open_stage_playback(),
        PaletteCommandId::NavigateLattice => {
            // navigateToLattice: hidden search overlay aside (N/A), every way
            // in but the explore pill shows the play queue.
            state.open_lattice();
            true
        }
        PaletteCommandId::ToggleDaylight => {
            // toggleDaylightMode: flips the theme mode, system-follow aside.
            state.settings.appearance.theme = match state.settings.appearance.theme {
                folia_store::ThemeMode::Dark => folia_store::ThemeMode::Light,
                folia_store::ThemeMode::Light => folia_store::ThemeMode::Dark,
            };
            state.settings.save_appearance();
            state.apply_settings_to_config();
            true
        }
        PaletteCommandId::TogglePlaybackFade => {
            state.settings.playback.playback_fade_enabled = !state.settings.playback.playback_fade_enabled;
            state.settings.save_playback();
            true
        }
        PaletteCommandId::ToggleAutoPlayOnLaunch => {
            state.settings.playback.auto_play_on_launch = !state.settings.playback.auto_play_on_launch;
            state.settings.save_playback();
            true
        }
        PaletteCommandId::ToggleShuffleRoundNoRepeat => {
            state.settings.playback.shuffle_round_no_repeat = !state.settings.playback.shuffle_round_no_repeat;
            state.settings.save_playback();
            true
        }
        PaletteCommandId::ToggleChorusMarker => {
            state.settings.player.chorus_marker = !state.settings.player.chorus_marker;
            state.settings.save_player();
            true
        }
        PaletteCommandId::ToggleAutoSkipUnplayable => {
            state.settings.playback.auto_skip_unplayable = !state.settings.playback.auto_skip_unplayable;
            state.settings.save_playback();
            true
        }
        PaletteCommandId::ToggleTransparent => {
            state.settings.theme.transparent_player_background = !state.settings.theme.transparent_player_background;
            state.config.transparent = state.settings.theme.transparent_player_background
                || state.settings.graphics.enable_player_page_native_blur;
            state.settings.save_theme();
            true
        }
        PaletteCommandId::ToggleCursorAutoHide => {
            state.settings.player.auto_hide_cursor_with_chrome = !state.settings.player.auto_hide_cursor_with_chrome;
            state.settings.save_player();
            true
        }
        PaletteCommandId::ToggleCursorIdleHide => {
            state.settings.player.hide_cursor_when_idle = !state.settings.player.hide_cursor_when_idle;
            state.settings.save_player();
            true
        }
        PaletteCommandId::WallSeamClear => {
            state.settings.appearance.wall.seam_clear = !state.settings.appearance.wall.seam_clear;
            state.settings.save_appearance();
            state.apply_settings_to_config();
            true
        }
        PaletteCommandId::WallBackdropLyrics => {
            state.settings.appearance.wall.backdrop_lyrics = !state.settings.appearance.wall.backdrop_lyrics;
            state.settings.save_appearance();
            state.apply_settings_to_config();
            true
        }
        PaletteCommandId::WallBackdropBlur => {
            state.settings.appearance.wall.backdrop_blur = !state.settings.appearance.wall.backdrop_blur;
            state.settings.save_appearance();
            state.apply_settings_to_config();
            true
        }
        PaletteCommandId::GridFullBleed => {
            state.settings.home.grid_view.full_bleed_cover = !state.settings.home.grid_view.full_bleed_cover;
            state.settings.save_home();
            true
        }
        PaletteCommandId::GridSquareCards => {
            state.settings.home.grid_view.square_cards = !state.settings.home.grid_view.square_cards;
            state.settings.save_home();
            true
        }
        PaletteCommandId::WallForm => {
            state.settings.appearance.wall.radio = !state.settings.appearance.wall.radio;
            state.settings.save_appearance();
            state.apply_settings_to_config();
            true
        }
        PaletteCommandId::WallHideUpcoming => {
            state.settings.appearance.wall.hide_upcoming = !state.settings.appearance.wall.hide_upcoming;
            state.settings.save_appearance();
            state.apply_settings_to_config();
            true
        }
        PaletteCommandId::WallVignette => {
            state.settings.appearance.wall.vignette = !state.settings.appearance.wall.vignette;
            state.settings.save_appearance();
            state.apply_settings_to_config();
            true
        }
        PaletteCommandId::WallBadgeCurrentOnly => {
            state.settings.appearance.wall.badge_current_only = !state.settings.appearance.wall.badge_current_only;
            state.settings.save_appearance();
            state.apply_settings_to_config();
            true
        }
        PaletteCommandId::WallAutoFocus => {
            state.settings.appearance.wall.auto_focus = !state.settings.appearance.wall.auto_focus;
            state.settings.save_appearance();
            state.apply_settings_to_config();
            true
        }
        PaletteCommandId::SceneCinema => {
            state.set_scene(Some(folia_core::SceneId::Cinema));
            true
        }
        PaletteCommandId::SceneExit => {
            state.set_scene(None);
            true
        }
        PaletteCommandId::SceneRoomSound => {
            state.settings.scene.scene_room_sound = !state.settings.scene.scene_room_sound;
            state.settings.save_scene();
            true
        }
        PaletteCommandId::SceneRoomHeadphones => {
            state.settings.scene.scene_room_output = folia_core::RoomOutput::Headphones;
            state.settings.save_scene();
            true
        }
        PaletteCommandId::SceneRoomSpeakers => {
            state.settings.scene.scene_room_output = folia_core::RoomOutput::Speakers;
            state.settings.save_scene();
            true
        }
        PaletteCommandId::SmartBeatToggle => {
            // Upstream toggleSmartBeat: on -> off, otherwise -> on.
            let next = if state.config.smart_beat.mode.active() {
                folia_store::SmartBeatMode::Off
            } else {
                folia_store::SmartBeatMode::On
            };
            state.change_smart_beat(crate::settings::SmartBeatChange::Mode(next));
            true
        }
        PaletteCommandId::SmartBeatOff => {
            state.change_smart_beat(crate::settings::SmartBeatChange::Mode(folia_store::SmartBeatMode::Off));
            true
        }
        PaletteCommandId::SmartBeatCached => {
            state.change_smart_beat(crate::settings::SmartBeatChange::Mode(folia_store::SmartBeatMode::Cached));
            true
        }
        PaletteCommandId::SmartBeatOn => {
            state.change_smart_beat(crate::settings::SmartBeatChange::Mode(folia_store::SmartBeatMode::On));
            true
        }
        PaletteCommandId::QueueKeepOpen => {
            // Upstream handleToggleQueueKeepOpen flips the persisted flag.
            state.settings.interaction.queue_palette_keep_open = !state.settings.interaction.queue_palette_keep_open;
            state.settings.store.save(&state.settings.interaction).ok();
            true
        }
        PaletteCommandId::ReplayGainOff => {
            state.set_replay_gain_mode(folia_store::ReplayGainMode::Off);
            true
        }
        PaletteCommandId::ReplayGainTrack => {
            state.set_replay_gain_mode(folia_store::ReplayGainMode::Track);
            true
        }
        PaletteCommandId::ReplayGainAlbum => {
            state.set_replay_gain_mode(folia_store::ReplayGainMode::Album);
            true
        }
        PaletteCommandId::ReplayGainAuto => {
            state.set_replay_gain_mode(folia_store::ReplayGainMode::Auto);
            true
        }
        PaletteCommandId::OpenEqualizer => {
            // Upstream opens the player panel's controls tab. The rune port owns
            // the same equalizer controls inside Playback settings, so that is
            // the corresponding surface until the tabbed panel itself is ported.
            state.open_settings(crate::settings_ui::SettingsSection::Playback);
            true
        }
        PaletteCommandId::SoundMode(id) => {
            state.note_equalizer_origin("command", None);
            state.apply_equalizer_preset(id);
            true
        }
        PaletteCommandId::ReleaseModEqualizerCurve => {
            state.note_equalizer_origin("command", None);
            state.release_mod_equalizer_curve()
        }
        PaletteCommandId::StemMixerToggle => {
            // Upstream handleToggleStemMixer flips the persisted flag.
            let next = !state.settings.audio.stem_mixer.enabled;
            state.set_stem_mixer_enabled(next);
            true
        }
        PaletteCommandId::StemMixerKaraoke => {
            state.apply_stem_mixer_preset(crate::state::StemMixerPreset::Karaoke);
            true
        }
        PaletteCommandId::StemMixerVocals => {
            state.apply_stem_mixer_preset(crate::state::StemMixerPreset::Vocals);
            true
        }
        PaletteCommandId::StemMixerReset => {
            state.apply_stem_mixer_preset(crate::state::StemMixerPreset::Reset);
            true
        }
        PaletteCommandId::Volume => {
            let Some(value) = parse_volume_percent(input) else { return false };
            state.set_volume((value / 100.0) as f32);
            true
        }
        PaletteCommandId::Play => {
            state.resume_playback();
            true
        }
        PaletteCommandId::PlayPauseToggle => {
            if matches!(state.playback.status().state, folia_player::PlayerState::Playing) {
                state.pause_playback();
            } else {
                state.resume_playback();
            }
            true
        }
        PaletteCommandId::Pause => {
            state.pause_playback();
            true
        }
        PaletteCommandId::Next => {
            state.advance_queue(true);
            true
        }
        PaletteCommandId::Previous => {
            state.advance_queue(false);
            true
        }
        PaletteCommandId::ToggleLoop => {
            state.cycle_loop_mode();
            true
        }
        PaletteCommandId::TogglePureMusic => {
            state.toggle_pure_music_mark();
            true
        }
        PaletteCommandId::MatchLyrics => {
            state.open_lyric_match();
            true
        }
        PaletteCommandId::AddToPlaylist => {
            state.open_add_picker();
            true
        }
        PaletteCommandId::SearchOnline => {
            // Upstream runSearch: empty input rejects (the palette stays open);
            // otherwise the search workspace opens and submits the query.
            let query = input.trim();
            if query.is_empty() {
                return false;
            }
            state.search_workspace_open();
            if !state.search_workspace.open {
                return false;
            }
            state.search_workspace.edit = rune::TextEdit::new(query);
            state.search_workspace_submit();
            true
        }
        PaletteCommandId::FilterView => {
            if !matches!(state.nav, crate::state::NavSurface::Collection) {
                return false;
            }
            let action = state.apply_filter_view(input.trim());
            match action {
                Some("play") => state.play_collection_filtered(),
                Some("add") => state.enqueue_collection_filtered(),
                _ => {}
            }
            true
        }
        PaletteCommandId::SignInOnline => {
            state.sign_in_open();
            true
        }
        PaletteCommandId::SongNotesWrite => {
            // Upstream: comments tab, list form, drawer open (compose focus
            // lands with the composer surface).
            state.scratchpad_set_tab(crate::state::ScratchpadTab::Comments);
            state.scratchpad_set_expanded(false);
            state.scratchpad_set_open(true);
            state.compose_autofocus = true;
            true
        }
        PaletteCommandId::ThemeGenerateCurrent => {
            crate::capsule_host::generate_theme_for_current(state);
            state.refresh_scene_theme();
            true
        }
        PaletteCommandId::ThemeQuickEditor => {
            state.theme_editor_open_with(None);
            true
        }
        PaletteCommandId::ThemeSourceAi => {
            if state.song_theme.generation_source == folia_store::ThemeGenerationSource::Ai {
                return false;
            }
            state.set_song_theme_source(folia_store::ThemeGenerationSource::Ai);
            true
        }
        PaletteCommandId::ThemeSourceCover => {
            if state.song_theme.generation_source == folia_store::ThemeGenerationSource::Cover {
                return false;
            }
            state.set_song_theme_source(folia_store::ThemeGenerationSource::Cover);
            true
        }

        PaletteCommandId::SongNotesMarkMoment => {
            crate::song_notes_host::mark_song_moment(state);
            true
        }
        PaletteCommandId::VolumeUp => {
            state.set_volume(state.settings.playback.volume + 0.05);
            true
        }
        PaletteCommandId::VolumeDown => {
            state.set_volume(state.settings.playback.volume - 0.05);
            true
        }
        PaletteCommandId::Shuffle => {
            state.shuffle_queue();
            true
        }
        PaletteCommandId::ToggleLike => {
            state.toggle_liked();
            true
        }
        PaletteCommandId::ToggleMute => {
            state.toggle_mute();
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_query_lands_in_registry_order_capped_at_ten() {
        let matches = rank_commands("");
        assert_eq!(matches.len(), COMMANDS.len().min(10));
        assert_eq!(matches[0].command.upstream_id, COMMANDS[0].upstream_id);
    }

    #[test]
    fn exact_beats_prefix_beats_contains() {
        // "volume" is the exact title of playback-volume and a prefix of nothing else.
        let matches = rank_commands("volume");
        assert_eq!(matches[0].command.upstream_id, "playback-volume");
        // "next" is a keyword of playback-next.
        let matches = rank_commands("next");
        assert_eq!(matches[0].command.upstream_id, "playback-next");
    }

    #[test]
    fn input_tier_slices_the_argument_by_word_count() {
        let matches = rank_commands("volume 50");
        assert_eq!(matches[0].command.upstream_id, "playback-volume");
        assert_eq!(matches[0].input, "50");
    }

    #[test]
    fn matching_is_case_and_whitespace_insensitive() {
        let matches = rank_commands("  VOLUME   30 ");
        assert_eq!(matches[0].command.upstream_id, "playback-volume");
        assert_eq!(matches[0].input, "30");
    }

    #[test]
    #[test]
    fn folium_commands_intern_with_runtime_labels_and_keywords() {
        let summary = crate::mod_runtime::ModCommandSummary {
            id: "sample-mod:hello".to_owned(),
            mod_id: "sample-mod".to_owned(),
            token: "token".to_owned(),
            label: serde_json::json!({"en":"Hello Mod","zh-CN":"你好模组"}),
            description: serde_json::json!({"en":"Runs the sample"}),
            params: Vec::new(),
            keywords: vec!["custom".to_owned()],
            global_shortcut: false,
        };
        let command = interned_folium_command(&summary, "en");
        assert_eq!(command.upstream_id, "folium:sample-mod:hello");
        assert_eq!(command.title, "Hello Mod");
        assert_eq!(command.description, "Runs the sample");
        assert!(command.keywords.contains(&"你好模组"));
        assert!(command.keywords.contains(&"custom"));
        assert!(command.keywords.contains(&"hello"));
        assert!(command.keywords.contains(&"sample-mod"));
        assert!(!command.requires_input);
        let matches = crate::palette_search::rank_commands_upstream("hello mod", &[command], &[], "en", &std::collections::HashMap::new());
        assert_eq!(matches.first().map(|hit| hit.command.upstream_id), Some("folium:sample-mod:hello"));
    }

    fn non_input_commands_do_not_take_arguments() {
        // "next track" is the title itself — exact, not an input hit.
        let matches = rank_commands("next track");
        assert_eq!(matches[0].command.upstream_id, "playback-next");
        assert_eq!(matches[0].input, "");
    }

    #[test]
    fn sound_commands_apply_presets_and_release_a_mod_curve() {
        use folia_shell_rune::shared::ShellShared;
        let mut state = AppState::new(ShellShared::new());
        assert!(!state.settings.audio.equalizer.enabled);
        assert!(execute(&mut state, PaletteCommandId::SoundMode("lofi"), ""));
        assert!(state.settings.audio.equalizer.enabled);
        assert_eq!(state.settings.audio.equalizer.preset, "lofi");
        assert_eq!(state.settings.audio.equalizer.gains[0], -4.0);
        assert_eq!(state.settings.audio.equalizer.effects.drive, 0.28);
        state.settings.audio.equalizer.mod_curve = Some(folia_core::EqualizerModCurve {
            mod_id: "eq.mod".to_owned(),
            mod_name: "EQ".to_owned(),
            gains: [1.0; 10],
            base_preset: state.settings.audio.equalizer.preset.clone(),
            base_gains: state.settings.audio.equalizer.gains,
            base_effects: state.settings.audio.equalizer.effects,
        });
        assert!(is_available_pub(&state, COMMANDS.iter().find(|command| command.upstream_id == "playback-sound-mod-curve-release").unwrap()));
        assert!(execute(&mut state, PaletteCommandId::ReleaseModEqualizerCurve, ""));
        assert!(state.settings.audio.equalizer.mod_curve.is_none());
        assert!(!execute(&mut state, PaletteCommandId::ReleaseModEqualizerCurve, ""));
    }

    #[test]
    fn volume_parser_is_upstream_exact() {
        assert_eq!(parse_volume_percent("50"), Some(50.0));
        assert_eq!(parse_volume_percent(" 0 "), Some(0.0));
        assert_eq!(parse_volume_percent("100"), Some(100.0));
        assert_eq!(parse_volume_percent("101"), None);
        assert_eq!(parse_volume_percent("-1"), None);
        assert_eq!(parse_volume_percent(""), None);
        assert_eq!(parse_volume_percent("abc"), None);
        assert_eq!(parse_volume_percent("5.5"), Some(5.5));
    }
}

/// The queue surface's row set for the current query — evaluated by keys,
/// view and the highlight mover alike so they can never disagree.
/// The batch-action preview of the queue surface — upstream's explicit
/// preview line: how many songs the action would take, or that it needs a
/// filter, plus the skipped-current note. `None` without a batch flag.
pub fn queue_batch_preview(state: &AppState) -> Option<(String, usize, usize, bool)> {
    let metas = state.queue_metas();
    let index = crate::queue_search::build_queue_search_index(&metas);
    let current_facets: Vec<(String, String)> = state
        .queue_index
        .and_then(|position| index.get(position))
        .map(|entry| entry.facets.iter().map(|(kind, normalized, _)| (kind.clone(), normalized.clone())).collect())
        .unwrap_or_default();
    let eval = crate::queue_search::evaluate_queue_search(&index, state.queue_index, &current_facets, &state.palette.query_text());
    eval.parsed.flag.as_ref()?;
    Some((eval.parsed.flag.clone().unwrap_or_default(), eval.eligible_target_indices.len(), eval.skipped_current_count, eval.has_meaningful_filter))
}

/// The queue surface's facet suggestions for the current query — upstream's
/// suggestion rows, evaluated with the same inputs as the rows so the two
/// can never disagree. (kind, label, count, is_preferred, replacement)
pub fn queue_suggestions(state: &AppState) -> Vec<(String, String, usize, bool, String)> {
    let metas = state.queue_metas();
    let index = crate::queue_search::build_queue_search_index(&metas);
    let current_facets: Vec<(String, String)> = state
        .queue_index
        .and_then(|position| index.get(position))
        .map(|entry| entry.facets.iter().map(|(kind, normalized, _)| (kind.clone(), normalized.clone())).collect())
        .unwrap_or_default();
    let eval = crate::queue_search::evaluate_queue_search(&index, state.queue_index, &current_facets, &state.palette.query_text());
    eval.suggestions
        .into_iter()
        .map(|suggestion| {
            (
                suggestion.facet_kind.unwrap_or_default(),
                suggestion.label.unwrap_or_default(),
                suggestion.count.unwrap_or(0),
                suggestion.is_preferred,
                suggestion.replacement,
            )
        })
        .collect()
}

pub fn queue_rows(state: &AppState) -> Vec<(usize, String, String)> {
    let metas = state.queue_metas();
    let index = crate::queue_search::build_queue_search_index(&metas);
    let current_facets: Vec<(String, String)> = state
        .queue_index
        .and_then(|position| index.get(position))
        .map(|entry| entry.facets.iter().map(|(kind, normalized, _)| (kind.clone(), normalized.clone())).collect())
        .unwrap_or_default();
    let eval = crate::queue_search::evaluate_queue_search(&index, state.queue_index, &current_facets, &state.palette.query_text());
    eval.matches
        .iter()
        .map(|m| {
            let meta = &metas[m.queue_index];
            let detail = [meta.artists.join(", "), meta.album.clone().unwrap_or_default()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            (m.queue_index, meta.name.clone(), detail)
        })
        .collect()
}
