//! Local song field plan, ported verbatim from Electron `utils/localSongFieldPlan.ts`:
//! which layer each shown field of a local song comes from — manual > the file's
//! tags > an online match (only where its switch is on) > a value read off the
//! file name > nothing. Pure; the writes are the host's. The song shape is the
//! exact set of fields the plan reads.

/// 8: the imported snapshot records where the artist came from.
pub const EMBEDDED_METADATA_VERSION: u32 = 8;
/// The oldest scan whose reading of the tags is still trusted: 7 decodes GBK
/// text read as Latin-1. A version-7 record has no artistSource; its artist
/// names count as tags then.
pub const OLDEST_TRUSTED_EMBEDDED_METADATA_VERSION: u32 = 7;

/// `hasReadEmbeddedMetadata` verbatim.
pub fn has_read_embedded_metadata(embedded_metadata_version: Option<u32>) -> bool {
    embedded_metadata_version.is_some_and(|version| version >= OLDEST_TRUSTED_EMBEDDED_METADATA_VERSION)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldSource {
    Manual,
    Import,
    Online,
    Filename,
    Empty,
}

impl FieldSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Import => "import",
            Self::Online => "online",
            Self::Filename => "filename",
            Self::Empty => "empty",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldPlan {
    pub title: FieldSource,
    pub artists: FieldSource,
    pub album: FieldSource,
    pub cover: FieldSource,
}

/// The auto-match switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldPlanSettings {
    pub auto_match_title: bool,
    pub auto_match_artists: bool,
    pub auto_match_album: bool,
    pub auto_match_cover: bool,
}

impl FieldPlanSettings {
    pub const ALL_OFF: Self = Self { auto_match_title: false, auto_match_artists: false, auto_match_album: false, auto_match_cover: false };
    pub const ALL_ON: Self = Self { auto_match_title: true, auto_match_artists: true, auto_match_album: true, auto_match_cover: true };

    /// Any of the four on: with all four off nothing of a song's tags is filled online.
    pub fn any_on(self) -> bool {
        self.auto_match_title || self.auto_match_artists || self.auto_match_album || self.auto_match_cover
    }
}

/// The imported-metadata snapshot as the plan reads it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedMetadata {
    pub title: String,
    /// 'embedded' | 'filename' | other upstream strings.
    pub title_source: String,
    pub artist_names: Vec<String>,
    /// absent on records scanned before it existed.
    pub artist_source: Option<String>,
    pub album_name: String,
}

/// The stored online match as the plan reads it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OnlineMetadata {
    pub title: Option<String>,
    pub artist_names: Vec<String>,
    pub album_name: Option<String>,
    pub cover_url: Option<String>,
    /// 'strict' | 'auto' | 'legacy' | 'manual'.
    pub match_mode: String,
    pub file_signature: Option<String>,
}

/// The song record as the plan reads it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FieldPlanSong {
    pub title: String,
    /// 'import' | 'manual-match' | 'auto-match' | other upstream strings.
    pub title_origin: String,
    pub imported_metadata: ImportedMetadata,
    pub online_metadata: Option<OnlineMetadata>,
    pub file_signature: Option<String>,
    pub embedded_metadata_version: Option<u32>,
    pub no_auto_match: bool,
    pub marked_pure_music: bool,
    pub use_online_cover: bool,
    pub local_cover_asset_id: Option<String>,
    pub local_cover_needs_asset_migration: bool,
}

/// The assignment as the plan reads it (origins only).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FieldPlanAssignment {
    pub artist_origin: Option<&'static str>,
    pub album_origin: Option<&'static str>,
}

const MANUAL_ORIGINS: [&str; 3] = ["manual", "manual-match", "split"];

/// `isManualAssignmentOrigin` verbatim.
pub fn is_manual_assignment_origin(origin: Option<&str>) -> bool {
    origin.is_some_and(|origin| MANUAL_ORIGINS.contains(&origin))
}

/// A song never matched automatically: set not to be, marked instrumental, or
/// matched by hand.
pub fn is_local_song_excluded_from_auto_match(song: &FieldPlanSong) -> bool {
    song.no_auto_match
        || song.marked_pure_music
        || song.online_metadata.as_ref().is_some_and(|online| online.match_mode == "manual")
}

/// `canFillFromOnlineMetadata` verbatim: only a match the strict automatic
/// acceptance took, and only for the file it was taken for.
pub fn can_fill_from_online_metadata(song: &FieldPlanSong) -> bool {
    !song.no_auto_match
        && song.online_metadata.as_ref().is_some_and(|online| {
            // upstream: onlineMetadata.fileSignature === song.fileSignature —
            // both-absent compares equal there and here (None == None).
            online.match_mode == "strict" && online.file_signature == song.file_signature
        })
}

/// `isLocalSongReadyForFieldPlan` verbatim.
pub fn is_local_song_ready_for_field_plan(song: &FieldPlanSong) -> bool {
    has_read_embedded_metadata(song.embedded_metadata_version)
}

/// A cover still being moved into the asset store counts as there.
pub fn has_local_cover_for_plan(song: &FieldPlanSong) -> bool {
    song.local_cover_asset_id.is_some() || song.local_cover_needs_asset_migration
}

fn clean_name(value: Option<&str>) -> Option<String> {
    crate::local_library_catalog::clean_local_library_name(value)
}

fn online_title(song: &FieldPlanSong) -> Option<String> {
    clean_name(song.online_metadata.as_ref()?.title.as_deref())
}

fn online_album_name(song: &FieldPlanSong) -> Option<String> {
    clean_name(song.online_metadata.as_ref()?.album_name.as_deref())
}

/// `getMatchedArtistNames` verbatim: each stored name may hold several artists
/// separated by ; or / — split and cleaned exactly as the catalog helpers do.
fn matched_artist_names(song: &FieldPlanSong) -> Vec<String> {
    song.online_metadata
        .as_ref()
        .map(|online| {
            online.artist_names.iter().flat_map(|name| crate::local_library_catalog::split_local_library_artist_names(Some(name))).collect()
        })
        .unwrap_or_default()
}

/// `getImportedArtistNames` verbatim (same splitting).
fn imported_artist_names(song: &FieldPlanSong) -> Vec<String> {
    song.imported_metadata.artist_names.iter().flat_map(|name| crate::local_library_catalog::split_local_library_artist_names(Some(name))).collect()
}

fn resolve_title(song: &FieldPlanSong, online: bool) -> FieldSource {
    if song.title_origin == "manual-match" {
        return FieldSource::Manual;
    }
    if song.imported_metadata.title_source == "embedded" {
        return FieldSource::Import;
    }
    if online && online_title(song).is_some() {
        return FieldSource::Online;
    }
    FieldSource::Filename
}

fn resolve_artists(song: &FieldPlanSong, assignment: Option<&FieldPlanAssignment>, online: bool) -> FieldSource {
    if is_manual_assignment_origin(assignment.and_then(|a| a.artist_origin)) {
        return FieldSource::Manual;
    }
    let has_imported = !imported_artist_names(song).is_empty();
    // A record scanned before artistSource existed: its names may be tags, so
    // they are kept (conservative).
    let source = song
        .imported_metadata
        .artist_source
        .clone()
        .unwrap_or_else(|| if has_imported { "embedded".to_owned() } else { "none".to_owned() });
    if source == "embedded" && has_imported {
        return FieldSource::Import;
    }
    if online && !matched_artist_names(song).is_empty() {
        return FieldSource::Online;
    }
    if source == "filename" && has_imported { FieldSource::Filename } else { FieldSource::Empty }
}

fn resolve_album(song: &FieldPlanSong, assignment: Option<&FieldPlanAssignment>, online: bool) -> FieldSource {
    if is_manual_assignment_origin(assignment.and_then(|a| a.album_origin)) {
        return FieldSource::Manual;
    }
    if clean_name(Some(song.imported_metadata.album_name.as_str())).is_some() {
        return FieldSource::Import;
    }
    if online && online_album_name(song).is_some() {
        return FieldSource::Online;
    }
    FieldSource::Empty
}

fn resolve_cover(song: &FieldPlanSong, online: bool) -> FieldSource {
    // Picked in the match dialog: the user's choice stands.
    if song.online_metadata.as_ref().is_some_and(|meta| meta.match_mode == "manual") {
        return FieldSource::Manual;
    }
    // An online cover shown since before the v8 migration may have been picked
    // by hand: it is kept like one.
    if song.online_metadata.as_ref().is_some_and(|meta| meta.match_mode == "legacy") && song.use_online_cover {
        return FieldSource::Manual;
    }
    if has_local_cover_for_plan(song) {
        return FieldSource::Import;
    }
    if online && song.online_metadata.as_ref().and_then(|meta| meta.cover_url.as_ref()).is_some() {
        return FieldSource::Online;
    }
    FieldSource::Empty
}

/// `resolveLocalSongFieldPlan` verbatim.
pub fn resolve_local_song_field_plan(
    song: &FieldPlanSong,
    assignment: Option<&FieldPlanAssignment>,
    settings: FieldPlanSettings,
) -> FieldPlan {
    let online_usable = can_fill_from_online_metadata(song);
    FieldPlan {
        title: resolve_title(song, online_usable && settings.auto_match_title),
        artists: resolve_artists(song, assignment, online_usable && settings.auto_match_artists),
        album: resolve_album(song, assignment, online_usable && settings.auto_match_album),
        cover: resolve_cover(song, online_usable && settings.auto_match_cover),
    }
}

/// Whether a field is something an online match could fill: missing, or only
/// read off the file name.
pub fn is_fillable_field_source(source: FieldSource) -> bool {
    source == FieldSource::Filename || source == FieldSource::Empty
}

/// `getLocalSongFieldsToFill` verbatim: switched on, and missing or file-name
/// once what the song already has is counted. Empty for a song that must not be
/// matched automatically, and for a record whose tags are not read yet.
pub fn local_song_fields_to_fill(
    song: &FieldPlanSong,
    assignment: Option<&FieldPlanAssignment>,
    settings: FieldPlanSettings,
) -> Vec<&'static str> {
    if is_local_song_excluded_from_auto_match(song) || !is_local_song_ready_for_field_plan(song) {
        return Vec::new();
    }
    let plan = resolve_local_song_field_plan(song, assignment, settings);
    let mut fields = Vec::new();
    if settings.auto_match_title && is_fillable_field_source(plan.title) {
        fields.push("title");
    }
    if settings.auto_match_artists && is_fillable_field_source(plan.artists) {
        fields.push("artists");
    }
    if settings.auto_match_album && is_fillable_field_source(plan.album) {
        fields.push("album");
    }
    if settings.auto_match_cover && is_fillable_field_source(plan.cover) {
        fields.push("cover");
    }
    fields
}

/// What a field should be set to; manual fields are never in it. The origin
/// written is the layer in force: 'auto-match' for online, 'import' for the file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FieldTargets {
    /// (value, origin)
    pub title: Option<(String, &'static str)>,
    /// (names, origin)
    pub artists: Option<(Vec<String>, &'static str)>,
    /// (name, origin) — name may be absent (import with no tag album).
    pub album: Option<(Option<String>, &'static str)>,
    pub use_online_cover: Option<bool>,
}

/// `buildLocalSongFieldTargets` verbatim, all four fields wanted.
pub fn build_local_song_field_targets(song: &FieldPlanSong, plan: FieldPlan) -> FieldTargets {
    build_local_song_field_targets_for(song, plan, &["title", "artists", "album", "cover"])
}

/// `buildLocalSongFieldTargets` with upstream's `fields` selection.
pub fn build_local_song_field_targets_for(song: &FieldPlanSong, plan: FieldPlan, fields: &[&str]) -> FieldTargets {
    let wanted = |field: &str| fields.contains(&field);
    let mut targets = FieldTargets::default();
    if wanted("title") && plan.title != FieldSource::Manual {
        targets.title = Some(if plan.title == FieldSource::Online {
            (online_title(song).unwrap_or_else(|| song.imported_metadata.title.clone()), "auto-match")
        } else {
            (song.imported_metadata.title.clone(), "import")
        });
    }
    if wanted("artists") && plan.artists != FieldSource::Manual {
        targets.artists = Some(if plan.artists == FieldSource::Online {
            (matched_artist_names(song), "auto-match")
        } else {
            (imported_artist_names(song), "import")
        });
    }
    if wanted("album") && plan.album != FieldSource::Manual {
        targets.album = Some(if plan.album == FieldSource::Online {
            (online_album_name(song), "auto-match")
        } else {
            (clean_name(Some(song.imported_metadata.album_name.as_str())), "import")
        });
    }
    if wanted("cover") && plan.cover != FieldSource::Manual {
        targets.use_online_cover = Some(plan.cover == FieldSource::Online);
    }
    targets
}

/// `keepFillingTargets` verbatim: only the targets that fill from the online
/// match — where a write may only add, never take back.
pub fn keep_filling_targets(targets: &FieldTargets) -> FieldTargets {
    FieldTargets {
        title: targets.title.clone().filter(|(_, origin)| *origin == "auto-match"),
        artists: targets.artists.clone().filter(|(_, origin)| *origin == "auto-match"),
        album: targets.album.clone().filter(|(_, origin)| *origin == "auto-match"),
        use_online_cover: targets.use_online_cover.filter(|use_online| *use_online),
    }
}

/// `completeTargetsFromFile` verbatim: for a song that has no assignment yet —
/// the artist and album the targets leave out, from the file.
pub fn complete_targets_from_file(song: &FieldPlanSong, targets: &FieldTargets) -> FieldTargets {
    let mut completed = targets.clone();
    if completed.artists.is_none() {
        completed.artists = Some((imported_artist_names(song), "import"));
    }
    if completed.album.is_none() {
        completed.album = Some((clean_name(Some(song.imported_metadata.album_name.as_str())), "import"));
    }
    completed
}

/// `getChangedFieldTargets` verbatim: the title by value and origin, the cover
/// by which one is shown, artists/album by origin, everything when there is no
/// assignment yet, an 'auto-match' field again when the match was just replaced.
pub fn changed_field_targets(
    song: &FieldPlanSong,
    assignment: Option<&FieldPlanAssignment>,
    targets: &FieldTargets,
    online_changed: bool,
) -> Vec<&'static str> {
    let resolves = |origin: &str, current_origin: Option<&str>| {
        assignment.is_none() || current_origin != Some(origin) || (origin == "auto-match" && online_changed)
    };
    let mut fields = Vec::new();
    if let Some((value, origin)) = &targets.title {
        if song.title != *value || song.title_origin != *origin {
            fields.push("title");
        }
    }
    if let Some((_, origin)) = &targets.artists {
        if resolves(origin, assignment.and_then(|a| a.artist_origin)) {
            fields.push("artists");
        }
    }
    if let Some((_, origin)) = &targets.album {
        if resolves(origin, assignment.and_then(|a| a.album_origin)) {
            fields.push("album");
        }
    }
    if let Some(use_online) = targets.use_online_cover {
        if song.use_online_cover != use_online {
            fields.push("cover");
        }
    }
    fields
}

/// `getFileMetadataRestoreTargets` verbatim: the plan with every switch off,
/// completed from the file without an assignment.
pub fn file_metadata_restore_targets(song: &FieldPlanSong, assignment: Option<&FieldPlanAssignment>) -> FieldTargets {
    let targets = build_local_song_field_targets(song, resolve_local_song_field_plan(song, assignment, FieldPlanSettings::ALL_OFF));
    if assignment.is_some() { targets } else { complete_targets_from_file(song, &targets) }
}

/// `getAutoMatchedFieldsToRestore` verbatim.
pub fn auto_matched_fields_to_restore(song: &FieldPlanSong, assignment: Option<&FieldPlanAssignment>) -> Vec<&'static str> {
    if is_local_song_ready_for_field_plan(song) {
        changed_field_targets(song, assignment, &file_metadata_restore_targets(song, assignment), false)
    } else {
        Vec::new()
    }
}

/// `isLegacyMatchInUse` verbatim: the migrated match is still what something
/// shown stands on, so a restore must keep it.
fn is_legacy_match_in_use(song: &FieldPlanSong, assignment: Option<&FieldPlanAssignment>) -> bool {
    song.use_online_cover
        || song.title_origin == "manual-match"
        || assignment.and_then(|a| a.artist_origin) == Some("manual-match")
        || assignment.and_then(|a| a.album_origin) == Some("manual-match")
        || (song.local_cover_asset_id.is_none()
            && song.online_metadata.as_ref().and_then(|meta| meta.cover_url.as_ref()).is_some())
}

/// `hasAutoMatchToForget` verbatim: a strict or loose automatic match; a legacy
/// one nothing shown stands on any more. A manual pick stays.
pub fn has_auto_match_to_forget(song: &FieldPlanSong, assignment: Option<&FieldPlanAssignment>) -> bool {
    if !is_local_song_ready_for_field_plan(song) {
        return false;
    }
    let Some(match_mode) = song.online_metadata.as_ref().map(|meta| meta.match_mode.as_str()) else { return false };
    if match_mode == "legacy" {
        return !is_legacy_match_in_use(song, assignment);
    }
    match_mode == "strict" || match_mode == "auto"
}

/// `isLocalSongRestorableToFile` verbatim: a field to take back, or only a
/// stored match to forget.
pub fn is_local_song_restorable_to_file(song: &FieldPlanSong, assignment: Option<&FieldPlanAssignment>) -> bool {
    !auto_matched_fields_to_restore(song, assignment).is_empty() || has_auto_match_to_forget(song, assignment)
}
