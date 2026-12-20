//! Port of the data half of `library/suites/bravais/entry.ts` — the suite
//! manifest's action declarations, chrome actions, storage prefix and the
//! transition-hook contract. React.lazy components are host rendering.

/// BRAVAIS_LAYOUT_STORAGE_PREFIX — per-layer layout memory (camera, seam
/// anchor, start slot) keys in session storage, followed by the session key.
/// `layout.forget` removes exactly `prefix + sessionKey`.
pub const BRAVAIS_LAYOUT_STORAGE_PREFIX: &str = "folia_bravais_layout:v1:";

/// COLLECTION_ACTIONS — the collection surface's 30 declared actions.
pub const BRAVAIS_COLLECTION_ACTIONS: &[&str] = &[
    "play",
    "enqueue",
    "play-scope",
    "shuffle-scope",
    "enqueue-scope",
    "collect",
    "collect-scope",
    "save-to-playlist",
    "filter",
    "sort",
    "reload",
    "resume-sync",
    "remove-entry",
    "subscribe",
    "rename",
    "delete-collection",
    "resync-folder",
    "resync-all-folders",
    "reorder-playlist",
    "export-playlist",
    "save-to-folia",
    "refresh-from-origin",
    "edit-entity",
    "set-cover",
    "organize-song-info",
    "match-song",
    "add-to-playlist",
    "create-playlist",
    "daily-date",
    "open-album",
    "open-artist",
];

/// HOME_ACTIONS — the home surface's 17 declared actions.
pub const BRAVAIS_HOME_ACTIONS: &[&str] = &[
    "directory-filter",
    "directory-select",
    "directory-play-selection",
    "directory-enqueue-selection",
    "directory-create-playlist",
    "directory-remove-selection",
    "directory-rescan-root",
    "directory-remove-root",
    "directory-clear-ignore",
    "directory-manage-hidden",
    "directory-toggle-hidden",
    "home-import-folder",
    "home-refresh-folders",
    "home-import-playlist",
    "home-refresh-navidrome",
    "explore-collect",
    "explore-save-to-playlist",
];

/// ARTIST_ACTIONS — the artist surface's 12 declared actions.
pub const BRAVAIS_ARTIST_ACTIONS: &[&str] = &[
    "play",
    "enqueue",
    "play-scope",
    "shuffle-scope",
    "enqueue-scope",
    "filter",
    "reload",
    "resume-sync",
    "edit-entity",
    "open-album",
    "open-artist",
    "open-all-songs",
];

/// The collection surface's extra (local) actions: edit mode is bravais's
/// delete mode for Folia playlists.
pub const BRAVAIS_COLLECTION_EXTRA_ACTIONS: &[&str] = &["toggle-edit-mode"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BravaisChromeAction {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub keywords: &'static [&'static str],
    pub execute_shortcut: Option<char>,
}

/// CHROME_ACTIONS — appearance actions, command palette only. Titles and
/// descriptions are the English fallbacks for missing translations; keywords
/// carry English and Chinese (pinyin is generated at build time). Only
/// locate-playing takes `c`; `l` belongs to the global loop toggle.
pub const BRAVAIS_CHROME_ACTIONS: &[BravaisChromeAction] = &[
    BravaisChromeAction {
        id: "seam-full",
        title: "Expand the info strip",
        description: "Open the seam on the library wall to its full info strip",
        keywords: &["seam", "wall strip", "展开信息条", "缝"],
        execute_shortcut: None,
    },
    BravaisChromeAction {
        id: "seam-spine",
        title: "Collapse the info strip",
        description: "Narrow the seam on the library wall to a book spine",
        keywords: &["spine", "narrow seam", "书脊", "收起信息条"],
        execute_shortcut: None,
    },
    BravaisChromeAction {
        id: "seam-hide",
        title: "Fold the info strip",
        description: "Close the seam and keep only a tab at the screen edge",
        keywords: &["fold seam", "hide strip", "折叠信息条", "隐藏缝"],
        execute_shortcut: None,
    },
    BravaisChromeAction {
        id: "seam-here",
        title: "Split the wall here",
        description: "Open a new seam in the current view after the old one slid off screen",
        keywords: &["reopen seam", "split", "裂开", "重新裂开缝"],
        execute_shortcut: None,
    },
    BravaisChromeAction {
        id: "list",
        title: "Open the track list",
        description: "Widen the seam on the library wall into this collection's track list",
        keywords: &["track list", "list panel", "歌曲列表", "打开列表"],
        execute_shortcut: None,
    },
    BravaisChromeAction {
        id: "directory",
        title: "Open the directory",
        description: "Widen the seam on the library home into the local folder tree and select in batches",
        keywords: &["folder tree", "batch select", "目录树", "批量选择"],
        execute_shortcut: None,
    },
    BravaisChromeAction {
        id: "locate-playing",
        title: "Locate the playing song",
        description: "Move the wall focus to the song that is playing now",
        keywords: &["now playing", "current song", "定位正在播放", "当前歌曲"],
        execute_shortcut: Some('c'),
    },
    BravaisChromeAction {
        id: "wall-look",
        title: "Cycle wall see-through",
        description: "Switch the library wall between solid, partly see-through and see-through",
        keywords: &["see-through", "transparency", "windows", "透光", "透明", "实色"],
        execute_shortcut: Some('p'),
    },
    BravaisChromeAction {
        id: "more-windows",
        title: "Open more wall windows",
        description: "Add one see-through window to every block of the library wall",
        keywords: &["more windows", "window count", "多开窗", "窗数"],
        execute_shortcut: None,
    },
    BravaisChromeAction {
        id: "fewer-windows",
        title: "Open fewer wall windows",
        description: "Close one see-through window in every block of the library wall",
        keywords: &["fewer windows", "window count", "少开窗", "窗数"],
        execute_shortcut: None,
    },
];

/// The suite id and its stage flags.
pub const BRAVAIS_SUITE_ID: &str = "bravais";
pub const BRAVAIS_SUITE_LABEL_KEY: &str = "libraryBravais.suiteName";
/// stageWallHandoff — the library wall joins the flip handoff with Lattice.
pub const BRAVAIS_STAGE_WALL_HANDOFF: bool = true;

/// Which surfaces bravais declares — account is absent: the switch
/// confirmation falls back to grid wholesale (registry fallback rules).
pub const BRAVAIS_DECLARES_HOME: bool = true;
pub const BRAVAIS_DECLARES_COLLECTION: bool = true;
pub const BRAVAIS_DECLARES_ARTIST: bool = true;
pub const BRAVAIS_DECLARES_ACCOUNT: bool = false;

/// layout.forget — the exact storage key a session's layout memory lives
/// under; forgetting removes it.
pub fn bravais_layout_storage_key(session_key: &str) -> String {
    format!("{BRAVAIS_LAYOUT_STORAGE_PREFIX}{session_key}")
}
