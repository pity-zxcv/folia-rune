//! Port of the pure assembly kernels of `useBravaisCollectionSeam.ts`,
//! `useBravaisArtistSeam.ts` and `useBravaisHomeChrome.ts`: which seam menu
//! items exist in which order given the declared/offered action set, their
//! disabled/danger/busy flags, the daily-recommendation date stepper, the
//! artist stats line and seam-artist block, the home chrome app tools and
//! online sections. Callbacks, i18n resolution and host stores stay host
//! wiring; labels here are i18n keys (with the same interpolation inputs).

/// One seam menu entry: id, i18n label key, ordering priority (from
/// `quickPriority`), and presentation flags.
#[derive(Clone, Debug, PartialEq)]
pub struct SeamMenuItem {
    pub id: String,
    pub label_key: String,
    pub priority: Option<f64>,
    pub disabled: bool,
    pub danger: bool,
    pub busy: bool,
}

fn item(id: &str, label_key: &str) -> SeamMenuItem {
    SeamMenuItem {
        id: id.to_string(),
        label_key: label_key.to_string(),
        priority: crate::bravais::quick_priority(id),
        disabled: false,
        danger: false,
        busy: false,
    }
}

/// Inputs the collection menu assembly branches on (`useBravaisCollectionSeam`).
pub struct CollectionMenuInput<'a> {
    /// `offers(action)` — declared ∩ capable.
    pub offers: &'a dyn Fn(&str) -> bool,
    /// `declares(action)` — suite declaration only.
    pub declares: &'a dyn Fn(&str) -> bool,
    /// `mutation.sourceActionPending`.
    pub pending: bool,
    /// Collect capability exists (`actions.capabilities.collect`).
    pub can_collect: bool,
    /// Whether the delete-mode entry is offered at all, and whether it is on.
    pub delete_mode_offered: bool,
    pub delete_mode_active: bool,
    /// `view.playableTracks.is_empty()`.
    pub no_playable_tracks: bool,
    /// `view.contextTracks.is_empty()`.
    pub no_context_tracks: bool,
    /// `view.displayTracks.is_empty()`.
    pub no_display_tracks: bool,
    /// Local folder collection (delete label differs).
    pub is_local_folder: bool,
    /// `collection.type === 'album'` (edit-entity label kind).
    pub is_album: bool,
}

/// The menu items in upstream push order. Delete-mode sits right after
/// reorder-playlist; delete-collection is last, never quick (no priority).
pub fn collection_seam_menu(input: &CollectionMenuInput) -> Vec<SeamMenuItem> {
    let mut items = Vec::new();
    let offers = input.offers;
    let declares = input.declares;
    if offers("rename") {
        let mut it = item("rename", "libraryBravaisCollection.rename");
        it.disabled = input.pending;
        items.push(it);
    }
    if offers("add-to-playlist") {
        let mut it = item("add-to-playlist", "localMusic.addToPlaylist");
        it.disabled = input.pending || input.no_playable_tracks;
        items.push(it);
    }
    if declares("collect-scope") && input.can_collect {
        let mut it = item("collect-scratchpad", "scratchpad.collectScope");
        it.disabled = input.no_context_tracks;
        items.push(it);
    }
    if offers("save-to-folia") {
        items.push(item("save-to-folia", "foliaTransfer.saveAction"));
    }
    if offers("refresh-from-origin") {
        items.push(item("refresh-from-origin", "foliaTransfer.refreshAction"));
    }
    if offers("resync-folder") {
        let mut it = item("resync-folder", "localMusic.reimport");
        it.disabled = input.pending;
        items.push(it);
    }
    if offers("resync-all-folders") {
        let mut it = item("resync-all-folders", "localMusic.reimport");
        it.disabled = input.pending;
        items.push(it);
    }
    if offers("organize-song-info") {
        items.push(item("organize-song-info", "localMusic.organizeSongInfo"));
    }
    if offers("reorder-playlist") {
        items.push(item("reorder-playlist", "localPlaylistOrder.edit"));
    }
    if input.delete_mode_offered {
        let mut it = item(
            "delete-mode",
            if input.delete_mode_active {
                "libraryBravaisCollection.deleteModeDone"
            } else {
                "libraryBravaisCollection.deleteMode"
            },
        );
        it.disabled = !input.delete_mode_active && (input.pending || input.no_display_tracks);
        items.push(it);
    }
    if offers("export-playlist") {
        let mut it = item("export-playlist", "localMusic.exportPlaylist");
        it.disabled = input.pending;
        items.push(it);
    }
    if offers("edit-entity") {
        // Interpolation input: kind = album | artist label.
        items.push(item(
            "edit-entity",
            if input.is_album { "localMusic.entityInfo:album" } else { "localMusic.entityInfo:artist" },
        ));
    }
    if offers("set-cover") {
        items.push(item("set-cover", "localCollectionCover.menuLabel"));
    }
    if offers("delete-collection") {
        items.push(SeamMenuItem {
            id: "delete-collection".to_string(),
            label_key: if input.is_local_folder {
                "localMusic.delete".to_string()
            } else {
                "localMusic.deletePlaylist".to_string()
            },
            priority: None,
            disabled: input.pending,
            danger: true,
            busy: false,
        });
    }
    items
}

/// One row of the focused-card 「⋯」 entry menu.
#[derive(Clone, Debug, PartialEq)]
pub struct EntryMenuItem {
    pub id: &'static str,
    pub label_key: &'static str,
    pub danger: bool,
}

/// `menuFor(key)` of the collection entries panel: remove-entry (a dislike
/// for daily recommendations, a danger removal otherwise), match-song only
/// for local files, add-to-playlist.
pub fn collection_entry_menu(
    offers: &dyn Fn(&str) -> bool,
    is_daily: bool,
    is_local_song: bool,
) -> Vec<EntryMenuItem> {
    let mut menu = Vec::new();
    if offers("remove-entry") {
        menu.push(if is_daily {
            EntryMenuItem { id: "remove-entry", label_key: "libraryBravaisCollection.dislike", danger: false }
        } else {
            EntryMenuItem { id: "remove-entry", label_key: "libraryBravaisCollection.removeEntry", danger: true }
        });
    }
    if offers("match-song") && is_local_song {
        menu.push(EntryMenuItem { id: "match-song", label_key: "localMusic.matchMetadataAction", danger: false });
    }
    if offers("add-to-playlist") {
        menu.push(EntryMenuItem { id: "add-to-playlist", label_key: "localMusic.addToPlaylist", danger: false });
    }
    menu
}

/// The daily-recommendations date stepper. `history_dates` are the platform's
/// past dates; `daily_date` the date being viewed ('' = today); a shown style
/// replaces stepping entirely.
#[derive(Clone, Debug, PartialEq)]
pub struct DailyStepper {
    /// Index into `['', ...historyDates]` of the current date.
    pub index: usize,
    /// Step to an earlier (further past) date exists.
    pub can_previous: bool,
    /// Step towards today exists.
    pub can_next: bool,
    /// 「刷新今天」 only when looking at today in the default feed.
    pub can_refresh: bool,
    /// Target dates for the two steps.
    pub previous_date: Option<String>,
    pub next_date: Option<String>,
}

pub fn daily_stepper(history_dates: &[String], daily_date: &str, style_shown: bool) -> DailyStepper {
    let mut dates: Vec<String> = Vec::with_capacity(history_dates.len() + 1);
    dates.push(String::new());
    dates.extend(history_dates.iter().cloned());
    // Math.max(0, dates.indexOf(dailyDate)): a missing date indexes as 0.
    let index = dates.iter().position(|d| d == daily_date).unwrap_or(0);
    let can_previous = !style_shown && index + 1 < dates.len();
    let can_next = !style_shown && index > 0;
    DailyStepper {
        index,
        can_previous,
        can_next,
        can_refresh: daily_date.is_empty() && !style_shown,
        previous_date: if can_previous { Some(dates[index + 1].clone()) } else { None },
        next_date: if can_next { Some(dates[index - 1].clone()) } else { None },
    }
}

/// The confirm-delete form for a local folder: a path with a separator is a
/// subfolder, otherwise a root folder (upstream tests the forward-slashed
/// name).
pub fn delete_folder_message_key(collection_name: &str) -> &'static str {
    if collection_name.replace('\\', "/").contains('/') {
        "localMusic.deleteSubfolderMessage"
    } else {
        "localMusic.deleteRootFolderMessage"
    }
}

/// `useBravaisArtistSeam.ts`: the one-line stats 「N 首歌 · M 张专辑」.
/// Returns which pieces exist (song count, album count); the host renders
/// and joins them with 「 · 」.
pub fn artist_stats_pieces(detail_track_count: usize, stats_album_count: usize) -> (bool, bool) {
    let songs = detail_track_count > 0;
    let albums = stats_album_count > 0 || detail_track_count == 0;
    (songs, albums)
}

/// The stats album count input: detail total, else loaded count.
pub fn artist_stats_album_count(album_total: Option<usize>, loaded_album_count: usize) -> usize {
    album_total.unwrap_or(loaded_album_count)
}

/// Album total input upstream: detail.albumCount only when positive.
pub fn artist_album_total(detail_album_count: Option<usize>) -> Option<usize> {
    detail_album_count.filter(|count| *count > 0)
}

/// Aliases shown in the seam artist block: trimmed, empties dropped, joined
/// with 「 / 」 — absent entirely when nothing survives.
pub fn artist_aliases(aliases: &[String]) -> Option<String> {
    let cleaned: Vec<String> = aliases
        .iter()
        .map(|alias| alias.trim().to_string())
        .filter(|alias| !alias.is_empty())
        .collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.join(" / "))
    }
}

/// The artist seam menu: reload first (busy while pending, disabled when not
/// enabled), then edit-entity.
pub fn artist_seam_menu(
    declares: &dyn Fn(&str) -> bool,
    reload_enabled: bool,
    reload_pending: bool,
) -> Vec<SeamMenuItem> {
    let mut items = Vec::new();
    if declares("reload") {
        let mut it = item("reload", "playlist.reload");
        it.disabled = !reload_enabled;
        it.busy = reload_pending;
        items.push(it);
    }
    if declares("edit-entity") {
        items.push(item("edit-entity", "localMusic.entityInfo:artist"));
    }
    items
}

/// Artist meta line: while filtering, the album match count; otherwise the
/// stats line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArtistMeta {
    MatchLabel,
    Stats,
}

pub fn artist_meta(is_filter_active: bool) -> ArtistMeta {
    if is_filter_active { ArtistMeta::MatchLabel } else { ArtistMeta::Stats }
}

/// `useBravaisHomeChrome.ts`: the online group's secondary section tabs.
/// Nothing when there is no online group, when no source is enabled, or when
/// the group holds fewer than two pages; nothing is active while an extra
/// (mod) tab is open.
#[derive(Clone, Debug, PartialEq)]
pub struct OnlineSection {
    pub key: String,
    pub label: String,
    pub active: bool,
    pub disabled: bool,
    pub title: Option<String>,
}

pub struct HomeTabPage {
    pub key: String,
    pub label: String,
    pub disabled_reason: Option<String>,
}

pub fn online_sections(
    online_group_pages: Option<&[HomeTabPage]>,
    no_online_sources: bool,
    extra_open: bool,
    current_tab: &str,
) -> Option<Vec<OnlineSection>> {
    let pages = online_group_pages?;
    if no_online_sources || pages.len() < 2 {
        return None;
    }
    Some(
        pages
            .iter()
            .map(|page| OnlineSection {
                key: page.key.clone(),
                label: page.label.clone(),
                active: !extra_open && page.key == current_tab,
                disabled: page.disabled_reason.is_some(),
                title: page.disabled_reason.clone(),
            })
            .collect(),
    )
}

/// The app-level tool cells, in order: queue (lattice), back-to-player,
/// stage, settings — each only when the host offers it, player only with a
/// current song, settings carrying the update badge.
#[derive(Clone, Debug, PartialEq)]
pub struct AppTool {
    pub id: &'static str,
    pub label_key: &'static str,
    pub short_label_key: Option<&'static str>,
    pub active: bool,
    pub badge_key: Option<&'static str>,
}

pub struct AppToolsInput {
    pub has_lattice: bool,
    pub has_back_to_player: bool,
    pub has_current_song: bool,
    pub has_stage: bool,
    pub stage_active: bool,
    pub has_settings: bool,
    pub update_available: bool,
}

pub fn home_app_tools(input: &AppToolsInput) -> Vec<AppTool> {
    let mut tools = Vec::new();
    if input.has_lattice {
        tools.push(AppTool { id: "queue", label_key: "home.lattice", short_label_key: None, active: false, badge_key: None });
    }
    if input.has_back_to_player && input.has_current_song {
        tools.push(AppTool { id: "player", label_key: "libraryBravaisHome.backToPlayer", short_label_key: None, active: false, badge_key: None });
    }
    if input.has_stage {
        tools.push(AppTool {
            id: "stage",
            label_key: "libraryBravaisHome.stagePlayer",
            short_label_key: Some("libraryBravaisHome.stageShort"),
            active: input.stage_active,
            badge_key: None,
        });
    }
    if input.has_settings {
        tools.push(AppTool {
            id: "settings",
            label_key: "libraryBravaisHome.settings",
            short_label_key: None,
            active: false,
            badge_key: if input.update_available { Some("options.updateAvailable") } else { None },
        });
    }
    tools
}

/// `selectSeamTab`: extra (mod) tabs are handed to the host; native keys go
/// through `selectTab`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SeamTabSelect {
    /// A native tab key for `selectTab`.
    Native(String),
    /// An extra tab: the host invokes its own select.
    Extra(String),
}

pub fn resolve_seam_tab_select<'a>(
    key: &str,
    extra_tab_ids: impl IntoIterator<Item = &'a str>,
) -> SeamTabSelect {
    if extra_tab_ids.into_iter().any(|id| id == key) {
        SeamTabSelect::Extra(key.to_string())
    } else {
        SeamTabSelect::Native(key.to_string())
    }
}

/// `onSelectTab` at the group row: a group goes to its remembered target
/// page (when it has one); anything else is selected directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupTabSelect {
    /// Nothing to do (group without a remembered target).
    Nothing,
    /// Select this tab key (then resolve native/extra with
    /// `resolve_seam_tab_select`).
    Select(String),
}

pub fn resolve_group_tab_select(key: &str, group_targets: &[(String, Option<String>)]) -> GroupTabSelect {
    for (group_key, target) in group_targets {
        if group_key == key {
            return match target {
                Some(target) => GroupTabSelect::Select(target.clone()),
                None => GroupTabSelect::Nothing,
            };
        }
    }
    GroupTabSelect::Select(key.to_string())
}
