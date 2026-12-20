//! Port of `src/library/core/suite/librarySuites.ts`, `suiteChrome.ts`,
//! `libraryBackdrop.ts` and the pure half of `useLibrarySuiteStore.ts`
//! (upstream folia-major rev 72aba91d).
//!
//! Suite switching semantics: manifests declare which surfaces/actions they
//! implement; surfaces the selected suite does not implement fall back to the
//! default suite (`grid`) as a whole. Validation failures are startup errors,
//! never silent fallbacks. Components are host rendering by design: this
//! module carries declarations and resolution only, so a manifest is pure data.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

pub const DEFAULT_LIBRARY_SUITE_ID: &str = "grid";
pub const LIBRARY_SUITE_INITIAL_CHOICE_FALLBACK: &str = "bravais";
pub const LIBRARY_SUITE_STORAGE_KEY: &str = "library_suite";

/// `resolveLibrarySuiteInitialChoice`: a non-empty trimmed override wins,
/// anything else (missing, empty, whitespace, non-string upstream) is bravais.
pub fn resolve_library_suite_initial_choice(override_value: Option<&str>) -> String {
    match override_value {
        Some(raw) if !raw.trim().is_empty() => raw.trim().to_string(),
        _ => LIBRARY_SUITE_INITIAL_CHOICE_FALLBACK.to_string(),
    }
}

/// `isLibrarySuiteChoiceAvailable`: there is something to choose only when
/// more than one suite is available. Upstream takes the suites array; the
/// count is the same information.
pub fn is_library_suite_choice_available(suite_count: usize) -> bool {
    suite_count > 1
}

/// The pure read/hydrate decision of `useLibrarySuiteStore`: a stored record
/// (even one this build does not have) is kept verbatim; no record means the
/// initial choice. Storage IO, write-on-choose-only and the zustand store are
/// host concerns; validity is never judged here (registry resolves at render).
pub fn resolve_stored_suite_choice(stored: Option<&str>, initial_choice: &str) -> String {
    match stored {
        Some(value) if !value.is_empty() => value.to_string(),
        _ => initial_choice.to_string(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LibrarySurfaceId {
    Home,
    Collection,
    Artist,
    Account,
}

impl LibrarySurfaceId {
    pub const ALL: [LibrarySurfaceId; 4] = [
        LibrarySurfaceId::Home,
        LibrarySurfaceId::Collection,
        LibrarySurfaceId::Artist,
        LibrarySurfaceId::Account,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Collection => "collection",
            Self::Artist => "artist",
            Self::Account => "account",
        }
    }
}

pub const LIBRARY_ACTION_IDS: [&str; 31] = [
    "play", "enqueue", "play-scope", "shuffle-scope", "enqueue-scope", "collect", "collect-scope",
    "save-to-playlist", "filter", "sort", "reload", "resume-sync", "remove-entry", "subscribe",
    "rename", "delete-collection", "resync-folder", "resync-all-folders", "reorder-playlist",
    "export-playlist", "save-to-folia", "refresh-from-origin", "edit-entity", "set-cover",
    "organize-song-info", "match-song", "add-to-playlist", "create-playlist", "daily-date",
    "open-album", "open-artist",
];

pub const LIBRARY_HOME_ACTION_IDS: [&str; 17] = [
    "directory-filter", "directory-select", "directory-play-selection", "directory-enqueue-selection",
    "directory-create-playlist", "directory-remove-selection", "directory-rescan-root",
    "directory-remove-root", "directory-clear-ignore", "directory-manage-hidden",
    "directory-toggle-hidden", "home-import-folder", "home-refresh-folders",
    "home-import-playlist", "home-refresh-navidrome", "explore-collect", "explore-save-to-playlist",
];

pub const LIBRARY_ARTIST_ACTION_IDS: [&str; 11] = [
    "play", "enqueue", "play-scope", "shuffle-scope", "enqueue-scope", "filter", "reload",
    "resume-sync", "edit-entity", "open-album", "open-artist",
];

pub const LIBRARY_ACCOUNT_ACTION_IDS: [&str; 7] = [
    "account-login", "account-login-method", "account-switch-confirm", "account-select",
    "account-logout", "account-login-diagnostics", "account-backend-restart",
];

pub const LIBRARY_ACCOUNT_REQUIRED_ACTION_IDS: [&str; 3] =
    ["account-login", "account-login-method", "account-switch-confirm"];

fn known_actions(surface: LibrarySurfaceId) -> &'static [&'static str] {
    match surface {
        LibrarySurfaceId::Home => &LIBRARY_HOME_ACTION_IDS,
        LibrarySurfaceId::Collection => &LIBRARY_ACTION_IDS,
        LibrarySurfaceId::Artist => &LIBRARY_ARTIST_ACTION_IDS,
        LibrarySurfaceId::Account => &LIBRARY_ACCOUNT_ACTION_IDS,
    }
}

/// `LIBRARY_ACTION_MUTATION_CAPABILITY`: mutation-controller-judged action →
/// capability key. Actions not listed draw capability from the resource and
/// collection actions; `editCollection` is renderer-owned, not an action.
pub const LIBRARY_ACTION_MUTATION_CAPABILITY: [(&str, &str); 17] = [
    ("remove-entry", "removeEntry"),
    ("subscribe", "subscribe"),
    ("rename", "rename"),
    ("delete-collection", "deleteCollection"),
    ("resync-folder", "resyncFolder"),
    ("resync-all-folders", "resyncAllFolders"),
    ("reorder-playlist", "reorderPlaylist"),
    ("export-playlist", "exportPlaylist"),
    ("save-to-folia", "saveToFolia"),
    ("refresh-from-origin", "refreshFromOrigin"),
    ("edit-entity", "editEntity"),
    ("set-cover", "setCover"),
    ("organize-song-info", "organizeSongInfo"),
    ("match-song", "matchSong"),
    ("add-to-playlist", "addToPlaylist"),
    ("create-playlist", "createPlaylist"),
    ("daily-date", "dailyDate"),
];

/// The `supported` half of `CollectionMutationCapabilities` (upstream entries
/// also carry `enabled`/`pending`, which never gate whether an action appears).
/// Keys exactly mirror upstream minus the renderer-owned `editCollection`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MutationCapabilities {
    pub remove_entry: bool,
    pub subscribe: bool,
    pub rename: bool,
    pub delete_collection: bool,
    pub resync_folder: bool,
    pub resync_all_folders: bool,
    pub reorder_playlist: bool,
    pub export_playlist: bool,
    pub save_to_folia: bool,
    pub refresh_from_origin: bool,
    pub edit_entity: bool,
    pub set_cover: bool,
    pub organize_song_info: bool,
    pub match_song: bool,
    pub add_to_playlist: bool,
    pub create_playlist: bool,
    pub daily_date: bool,
}

impl MutationCapabilities {
    pub fn supported(&self, capability_key: &str) -> bool {
        match capability_key {
            "removeEntry" => self.remove_entry,
            "subscribe" => self.subscribe,
            "rename" => self.rename,
            "deleteCollection" => self.delete_collection,
            "resyncFolder" => self.resync_folder,
            "resyncAllFolders" => self.resync_all_folders,
            "reorderPlaylist" => self.reorder_playlist,
            "exportPlaylist" => self.export_playlist,
            "saveToFolia" => self.save_to_folia,
            "refreshFromOrigin" => self.refresh_from_origin,
            "editEntity" => self.edit_entity,
            "setCover" => self.set_cover,
            "organizeSongInfo" => self.organize_song_info,
            "matchSong" => self.match_song,
            "addToPlaylist" => self.add_to_playlist,
            "createPlaylist" => self.create_playlist,
            "dailyDate" => self.daily_date,
            _ => false,
        }
    }
}

pub fn mutation_capability_key(action: &str) -> Option<&'static str> {
    LIBRARY_ACTION_MUTATION_CAPABILITY
        .iter()
        .find(|(a, _)| *a == action)
        .map(|(_, k)| *k)
}

/// `suiteChrome.contract.ts`: `LibrarySuiteChromeActionMeta` minus i18n keys
/// (host concern); fallback title/description travel with the declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeActionMeta {
    pub id: String,
    pub title: String,
    pub description: String,
    pub execute_shortcut: Option<String>,
}

/// `libraryChromeCommandId`: the one place the `<suiteId>-<actionId>` spelling lives.
pub fn library_chrome_command_id(suite_id: &str, action_id: &str) -> String {
    format!("{}-{}", suite_id, action_id)
}

/// `^[a-z0-9]+(?:-[a-z0-9]+)*$`
fn is_kebab_case(id: &str) -> bool {
    if id.is_empty() {
        return false;
    }
    id.split('-').all(|part| {
        !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuiteRegistryError(pub String);

impl fmt::Display for SuiteRegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SuiteRegistryError {}

fn err(message: String) -> SuiteRegistryError {
    SuiteRegistryError(format!("[LibrarySuites] {}", message))
}

/// `assertLibrarySuiteChromeActions`, verbatim error messages.
pub fn assert_library_suite_chrome_actions(
    suite_id: &str,
    actions: &[ChromeActionMeta],
) -> Result<(), SuiteRegistryError> {
    let mut seen = HashSet::new();
    for action in actions {
        if !is_kebab_case(&action.id) {
            return Err(err(format!(
                "Suite \"{}\" declares chrome action \"{}\"; ids must be lowercase kebab-case",
                suite_id, action.id
            )));
        }
        if !seen.insert(action.id.clone()) {
            return Err(err(format!(
                "Suite \"{}\" declares chrome action \"{}\" twice",
                suite_id, action.id
            )));
        }
        if action.title.trim().is_empty() || action.description.trim().is_empty() {
            return Err(err(format!(
                "Suite \"{}\" chrome action \"{}\" needs a fallback title and description",
                suite_id, action.id
            )));
        }
        if let Some(shortcut) = &action.execute_shortcut {
            if shortcut.trim().is_empty() {
                return Err(err(format!(
                    "Suite \"{}\" chrome action \"{}\" declares an empty executeShortcut",
                    suite_id, action.id
                )));
            }
        }
    }
    Ok(())
}

/// `libraryBackdrop.ts`: the neutral backdrop for suites that do not declare
/// their own. Host rendering animates with these constants.
pub const NEUTRAL_LIBRARY_BACKDROP_ENABLED: bool = true;
pub const NEUTRAL_LIBRARY_BACKDROP_DURATION_S: f64 = 0.18;
pub const NEUTRAL_LIBRARY_BACKDROP_EASE: [f64; 4] = [0.16, 1.0, 0.3, 1.0];

/// One surface declaration inside a manifest: which actions this suite's UI
/// implements. The component itself is host rendering and not modeled here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SurfaceDeclaration {
    pub actions: Vec<String>,
    pub extra_actions: Vec<String>,
}

/// `LibrarySuiteManifest` as pure data (component handles dropped by design:
/// the host keys its renderer lookup off `SuiteManifest::id` + surface).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SuiteManifest {
    pub id: String,
    pub label_key: String,
    pub surfaces: BTreeMap<LibrarySurfaceId, SurfaceDeclaration>,
    pub chrome_actions: Vec<ChromeActionMeta>,
    pub has_stage: bool,
    pub available: bool,
}

impl SuiteManifest {
    pub fn new(id: &str) -> Self {
        SuiteManifest {
            id: id.to_string(),
            available: true,
            ..Default::default()
        }
    }
}

/// The memoized answer for one (selected suite, surface) pair. Fallback
/// resolutions reuse the default suite's declaration values verbatim, matching
/// upstream's shared-declaration semantics; repeated queries return the same
/// reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSuiteSurface {
    pub renderer_suite_id: String,
    pub actions: Vec<String>,
    pub extra_actions: Vec<String>,
    pub is_fallback: bool,
}

#[derive(Debug)]
pub struct LibrarySuiteIndex {
    suite_ids: Vec<String>,
    default_suite_id: String,
    available: HashSet<String>,
    resolutions: HashMap<(String, LibrarySurfaceId), ResolvedSuiteSurface>,
    stages: HashSet<String>,
}

impl LibrarySuiteIndex {
    /// Default suite first, the rest sorted by id.
    pub fn suites(&self) -> &[String] {
        &self.suite_ids
    }
    pub fn default_suite_id(&self) -> &str {
        &self.default_suite_id
    }
    pub fn has(&self, suite_id: &str) -> bool {
        self.available.contains(suite_id)
    }
    /// `resolveId`: unknown or unavailable ids are the default suite.
    pub fn resolve_id<'a>(&'a self, suite_id: &'a str) -> &'a str {
        if self.available.contains(suite_id) {
            suite_id
        } else {
            &self.default_suite_id
        }
    }
    /// `resolve`: the memoized resolution object. Unknown or unavailable ids
    /// resolve as the default suite, exactly like upstream.
    pub fn resolve(&self, surface: LibrarySurfaceId, suite_id: &str) -> &ResolvedSuiteSurface {
        let effective = self.resolve_id(suite_id).to_string();
        self.resolutions
            .get(&(effective, surface))
            .expect("resolution table covers every available suite and surface")
    }
    /// `resolveStage`: only the effective suite's own stage; never borrowed
    /// from the default suite. Returns the effective suite id when it has one.
    pub fn resolve_stage<'a>(&'a self, suite_id: &'a str) -> Option<&'a str> {
        let effective = self.resolve_id(suite_id);
        if self.stages.contains(effective) {
            Some(effective)
        } else {
            None
        }
    }
}

/// `buildLibrarySuiteIndex`: validates every manifest up front (duplicate ids,
/// unknown actions per surface, account required actions, chrome actions),
/// drops `available == false` suites, requires the default suite to implement
/// every surface, then precomputes resolution so repeated queries are stable.
///
/// Upstream also rejects unknown *surface* keys at runtime; in Rust the
/// surface type is closed, so that failure is impossible by construction.
pub fn build_library_suite_index(
    manifests: &[SuiteManifest],
) -> Result<LibrarySuiteIndex, SuiteRegistryError> {
    build_library_suite_index_with_default(manifests, DEFAULT_LIBRARY_SUITE_ID)
}

pub fn build_library_suite_index_with_default(
    manifests: &[SuiteManifest],
    default_suite_id: &str,
) -> Result<LibrarySuiteIndex, SuiteRegistryError> {
    let mut by_id: HashMap<String, &SuiteManifest> = HashMap::new();
    for manifest in manifests {
        if by_id.contains_key(&manifest.id) {
            return Err(err(format!("Duplicate suite id \"{}\"", manifest.id)));
        }
        for (surface, declaration) in &manifest.surfaces {
            let known = known_actions(*surface);
            for action in &declaration.actions {
                if !known.contains(&action.as_str()) {
                    return Err(err(format!(
                        "Suite \"{}\" declares unknown action \"{}\" on {}",
                        manifest.id,
                        action,
                        surface.as_str()
                    )));
                }
            }
            if *surface == LibrarySurfaceId::Account {
                let missing: Vec<&str> = LIBRARY_ACCOUNT_REQUIRED_ACTION_IDS
                    .iter()
                    .copied()
                    .filter(|required| !declaration.actions.iter().any(|a| a == required))
                    .collect();
                if !missing.is_empty() {
                    return Err(err(format!(
                        "Suite \"{}\" declares the account surface without the required action(s) {}",
                        manifest.id,
                        missing.join(", ")
                    )));
                }
            }
        }
        assert_library_suite_chrome_actions(&manifest.id, &manifest.chrome_actions)?;
        if manifest.available {
            by_id.insert(manifest.id.clone(), manifest);
        }
    }

    let default_suite = by_id
        .get(default_suite_id)
        .ok_or_else(|| err(format!("Default suite \"{}\" is missing", default_suite_id)))?;
    let missing: Vec<&str> = LibrarySurfaceId::ALL
        .iter()
        .filter(|surface| !default_suite.surfaces.contains_key(surface))
        .map(|surface| surface.as_str())
        .collect();
    if !missing.is_empty() {
        return Err(err(format!(
            "Default suite \"{}\" must implement every surface; missing {}",
            default_suite_id,
            missing.join(", ")
        )));
    }

    let mut rest: Vec<&String> = by_id
        .keys()
        .filter(|id| id.as_str() != default_suite_id)
        .collect();
    rest.sort();
    let mut suite_ids: Vec<String> = vec![default_suite_id.to_string()];
    suite_ids.extend(rest.into_iter().cloned());

    let mut resolutions: HashMap<(String, LibrarySurfaceId), ResolvedSuiteSurface> = HashMap::new();
    let mut stages = HashSet::new();
    for id in &suite_ids {
        let manifest = by_id[id];
        if manifest.has_stage {
            stages.insert(id.clone());
        }
        for surface in LibrarySurfaceId::ALL {
            let own = manifest.surfaces.get(&surface);
            let (renderer_id, declaration) = match own {
                Some(declaration) => (id.clone(), declaration),
                None => (
                    default_suite_id.to_string(),
                    by_id[default_suite_id]
                        .surfaces
                        .get(&surface)
                        .expect("default suite implements every surface"),
                ),
            };
            resolutions.insert(
                (id.clone(), surface),
                ResolvedSuiteSurface {
                    renderer_suite_id: renderer_id,
                    actions: declaration.actions.clone(),
                    extra_actions: declaration.extra_actions.clone(),
                    is_fallback: own.is_none(),
                },
            );
        }
    }

    Ok(LibrarySuiteIndex {
        suite_ids,
        default_suite_id: default_suite_id.to_string(),
        available: by_id.keys().cloned().collect(),
        resolutions,
        stages,
    })
}

/// `intersectDeclaredActions`: keep what the suite declared, in the order
/// core reports availability.
pub fn intersect_declared_actions<'a>(
    declared_actions: &[String],
    available: &'a [&'a str],
) -> Vec<&'a str> {
    available
        .iter()
        .copied()
        .filter(|action| declared_actions.iter().any(|d| d == action))
        .collect()
}

/// `resolveDeclaredMutationActions`: declared AND supported (enabled/pending
/// never gate appearance), in declaration order.
pub fn resolve_declared_mutation_actions<'a>(
    declared_actions: &'a [String],
    capabilities: &MutationCapabilities,
) -> Vec<&'a str> {
    declared_actions
        .iter()
        .map(String::as_str)
        .filter(|action| {
            mutation_capability_key(action)
                .map(|key| capabilities.supported(key))
                .unwrap_or(false)
        })
        .collect()
}
