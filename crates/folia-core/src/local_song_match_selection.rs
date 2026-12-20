//! Port of the decision half of `services/localSongMatchSelectionService.ts`: what the user
//! picked in a match dialog becomes one song patch. The writes themselves (catalog apply,
//! cover cache, the search-stop's epoch note) are the host's; everything that decides which
//! fields move — the switch resolution, the AMLL metadata refusal, the pure-music mark
//! reusing the online verdict's machinery — is here and pure.
//!
//! Upstream patches are `Partial<LocalSong>` where a present key set to `undefined` clears
//! the column and an absent key leaves it — that distinction is typed here as `PatchField`.

/// A patch field: upstream's absent-key vs present-undefined distinction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchField<T> {
    /// Key absent: leave the stored value alone.
    Untouched,
    /// Key present, undefined: clear the stored value.
    Clear,
    /// Key present with a value.
    Set(T),
}

impl<T> Default for PatchField<T> {
    fn default() -> Self {
        Self::Untouched
    }
}

/// `LocalSongMetadataSelection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataSelection {
    Online,
    Imported,
    Keep,
}

/// `LocalSongCoverSelection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverSelection {
    Online,
    Embedded,
    Keep,
}

/// `LocalSongLyricsSelection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LyricsSelection {
    Online,
    Local,
    Embedded,
    Automatic,
    Keep,
}

/// `LocalSongMatchSwitches` — the metadata and cover switches of a match dialog as the
/// person left them. None: not touched, so that part of the song stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MatchSwitches {
    pub use_online_metadata: Option<bool>,
    pub use_online_cover: Option<bool>,
}

/// The candidate as the resolution reads it (upstream `OnlineMetadataCandidate`).
pub struct MatchCandidate<'a> {
    pub source: &'a str,
    pub cover_url: Option<&'a str>,
}

/// `resolveMatchSwitchSelection`'s output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwitchResolution {
    /// Whether the candidate is handed on at all: it is handed on only where something of
    /// it is used — stored whole, it would replace the stored match.
    pub hand_on_candidate: bool,
    pub metadata: MetadataSelection,
    pub cover: CoverSelection,
}

/// `resolveMatchSwitchSelection` verbatim.
pub fn resolve_match_switch_selection(candidate: &MatchCandidate<'_>, switches: MatchSwitches) -> SwitchResolution {
    let metadata = match switches.use_online_metadata {
        None => MetadataSelection::Keep,
        Some(true) => MetadataSelection::Online,
        Some(false) => MetadataSelection::Imported,
    };
    let cover = match switches.use_online_cover {
        None => CoverSelection::Keep,
        Some(false) => CoverSelection::Embedded,
        Some(true) => {
            if candidate.cover_url.is_some() { CoverSelection::Online } else { CoverSelection::Keep }
        }
    };
    SwitchResolution {
        hand_on_candidate: metadata != MetadataSelection::Keep || cover == CoverSelection::Online,
        metadata,
        cover,
    }
}

/// `resolveLyricMatchMetadataSelection` verbatim: a source with no song metadata of its own
/// (AMLL — its artists are one singer's aliases in several languages, not collaborators, and
/// it has no cover or real album id) only writes lyrics: no candidate handed on, metadata
/// and cover stay as they are; otherwise the plain switch resolution.
pub fn resolve_lyric_match_metadata_selection(
    source: &str,
    candidate: &MatchCandidate<'_>,
    switches: MatchSwitches,
) -> SwitchResolution {
    // sourceProvidesSongMetadata: every source but 'amll'.
    if source == "amll" {
        return SwitchResolution {
            hand_on_candidate: false,
            metadata: MetadataSelection::Keep,
            cover: CoverSelection::Keep,
        };
    }
    resolve_match_switch_selection(candidate, switches)
}

/// The online lyrics write of `buildSongPatch` (`input.onlineLyrics`).
pub struct OnlineLyricsWrite {
    /// The lyrics document payload — opaque here, written as stored.
    pub is_pure_music: bool,
    pub song_id: String,
    pub source: String,
    pub provider_platform: Option<String>,
}

/// `buildSongPatch`'s output, typed. Every choice made here is the user's word on the song:
/// its automatic lyric search, if stopped after misses in a row, counts from none again —
/// `lyric_search_misses` clears in every patch.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MatchSelectionPatch {
    /// Always `Clear` — upstream clears `lyricSearchMisses` unconditionally.
    pub lyric_search_misses_cleared: bool,
    pub no_auto_match: PatchField<bool>,
    pub use_online_cover: PatchField<bool>,
    /// Write the online metadata snapshot for the cover-only imported-metadata case.
    pub write_online_metadata_for_cover: bool,
    pub matched_is_pure_music: PatchField<bool>,
    pub matched_lyrics_cleared: bool,
    pub matched_lyrics_song_id: PatchField<String>,
    pub matched_lyrics_source: PatchField<String>,
    pub matched_lyrics_provider_platform: PatchField<String>,
    /// 'online' | 'local' | 'embedded', or cleared back to automatic.
    pub lyrics_source: PatchField<String>,
    pub has_manual_lyric_selection: PatchField<bool>,
    pub marked_pure_music: PatchField<bool>,
    /// True when the online lyrics payload itself must be written (the lyrics document is
    /// the host's; the decision that it is written is here).
    pub write_matched_lyrics: bool,
}

/// The inputs of `buildSongPatch` minus the host payloads.
pub struct MatchSelectionInput<'a> {
    pub metadata: MetadataSelection,
    pub cover: CoverSelection,
    pub lyrics: LyricsSelection,
    pub candidate_cover_url: Option<&'a str>,
    pub online_lyrics: Option<&'a OnlineLyricsWrite>,
    pub set_no_auto_match: Option<bool>,
    pub set_pure_music_mark: Option<bool>,
}

/// `buildSongPatch` verbatim.
pub fn build_song_patch(input: &MatchSelectionInput<'_>) -> MatchSelectionPatch {
    let mut patch = MatchSelectionPatch {
        // Every choice made here is the user's word on the song: its automatic lyric
        // search, if stopped after misses in a row, counts from none again.
        lyric_search_misses_cleared: true,
        ..MatchSelectionPatch::default()
    };
    if let Some(no_auto_match) = input.set_no_auto_match {
        patch.no_auto_match = PatchField::Set(no_auto_match);
    }
    if input.cover == CoverSelection::Online {
        patch.use_online_cover = PatchField::Set(input.candidate_cover_url.is_some());
        if input.candidate_cover_url.is_some() && input.metadata == MetadataSelection::Imported {
            // The online match is stored for the cover even as the names go back to the
            // file's ("don't use online data" keeps the cover it asked for).
            patch.write_online_metadata_for_cover = true;
        }
    }
    if input.cover == CoverSelection::Embedded {
        patch.use_online_cover = PatchField::Set(false);
    }
    if input.lyrics == LyricsSelection::Online && input.online_lyrics.is_some() {
        let online = input.online_lyrics.unwrap();
        patch.write_matched_lyrics = true;
        patch.matched_is_pure_music = PatchField::Set(online.is_pure_music);
        patch.matched_lyrics_song_id = PatchField::Set(online.song_id.clone());
        patch.matched_lyrics_source = PatchField::Set(online.source.clone());
        patch.matched_lyrics_provider_platform = match &online.provider_platform {
            Some(platform) => PatchField::Set(platform.clone()),
            None => PatchField::Clear,
        };
        patch.lyrics_source = PatchField::Set("online".to_owned());
        patch.has_manual_lyric_selection = PatchField::Set(true);
        // Having picked online lyrics by hand, the song is no longer user-marked pure music.
        patch.marked_pure_music = PatchField::Clear;
    } else if input.lyrics == LyricsSelection::Local || input.lyrics == LyricsSelection::Embedded {
        patch.lyrics_source = PatchField::Set(
            match input.lyrics {
                LyricsSelection::Local => "local",
                LyricsSelection::Embedded => "embedded",
                _ => unreachable!(),
            }
            .to_owned(),
        );
        patch.has_manual_lyric_selection = PatchField::Set(true);
    } else if input.lyrics == LyricsSelection::Automatic {
        patch.lyrics_source = PatchField::Clear;
        patch.has_manual_lyric_selection = PatchField::Set(false);
    }
    if input.set_pure_music_mark == Some(true) {
        // The pure-music mark reuses the online verdict's machinery: at play the lyrics are
        // empty, isPureMusic, the export skips, the automatic match skips — all existing.
        // lyricsSource pins online or the priority order would fall back to local/embedded
        // lyrics; hasManualLyricSelection keeps the legacy-record refresh from re-matching.
        patch.marked_pure_music = PatchField::Set(true);
        patch.matched_is_pure_music = PatchField::Set(true);
        patch.matched_lyrics_cleared = true;
        patch.write_matched_lyrics = false;
        patch.matched_lyrics_song_id = PatchField::Clear;
        patch.matched_lyrics_source = PatchField::Clear;
        patch.matched_lyrics_provider_platform = PatchField::Clear;
        patch.lyrics_source = PatchField::Set("online".to_owned());
        patch.has_manual_lyric_selection = PatchField::Set(true);
    } else if input.set_pure_music_mark == Some(false) {
        // Unmarking returns to automatic: no online lyrics and no pure-music verdict, the
        // next play matches as usual.
        patch.marked_pure_music = PatchField::Clear;
        patch.matched_is_pure_music = PatchField::Clear;
        patch.lyrics_source = PatchField::Clear;
        patch.has_manual_lyric_selection = PatchField::Set(false);
    }
    patch
}

/// The result flags of `applyLocalSongMatchSelection` that are pure decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApplyOutcomeFlags {
    pub cover_attempted: bool,
    pub lyrics_applied: bool,
    pub partial_lyrics_failure: bool,
}

/// The flag arithmetic of `applyLocalSongMatchSelection` verbatim (the cover cache write
/// itself is the host's; `cover_cached` comes back from it).
pub fn apply_outcome_flags(
    cover: CoverSelection,
    candidate_cover_url: Option<&str>,
    lyrics: LyricsSelection,
    online_lyrics_present: bool,
    pure_music_marked: bool,
    lyrics_failed: bool,
) -> ApplyOutcomeFlags {
    ApplyOutcomeFlags {
        cover_attempted: cover == CoverSelection::Online && candidate_cover_url.is_some(),
        lyrics_applied: lyrics != LyricsSelection::Online || online_lyrics_present || pure_music_marked,
        partial_lyrics_failure: lyrics_failed && !online_lyrics_present,
    }
}

/// `localSongMatch.ts`'s protected-entity detection, verbatim: the save asks for confirmation
/// when the result's metadata would replace an artist or an album the person set by hand
/// (origins 'manual' or 'split'). Only consulted when the metadata selection is 'online'.
pub fn replaces_protected_entity(candidate_has_value: bool, assignment_origin: Option<&str>) -> bool {
    candidate_has_value && matches!(assignment_origin, Some("manual") | Some("split"))
}

/// The save path's lyric-outcome decisions of `saveLocalSongMatch`, verbatim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LyricOutcome {
    /// `lyricsFailed`: a lyric that cannot be fetched does not stop the rest from being stored.
    pub lyrics_failed: bool,
    /// `pickedPureMusic`: a chosen result that is itself instrumental (no lyric lines) is
    /// stored as the instrumental mark.
    pub picked_pure_music: bool,
    /// Whether the online-lyrics write goes with the save (upstream `processed?.lyrics` truthy).
    pub write_online_lyrics: bool,
}

/// `lyrics_source_online`: the person's lyrics switch is 'online'. `fetch_succeeded`: the host's
/// fetchLyricsForMatchSource returned at all (a throw counts as failed). `is_pure_music` and
/// `has_renderable_lyrics` read the fetched result.
pub fn lyric_outcome(
    lyrics_source_online: bool,
    fetch_succeeded: bool,
    is_pure_music: bool,
    has_renderable_lyrics: bool,
    lyrics_present: bool,
) -> LyricOutcome {
    if !lyrics_source_online {
        return LyricOutcome { lyrics_failed: false, picked_pure_music: false, write_online_lyrics: false };
    }
    let lyrics_failed = if fetch_succeeded { !is_pure_music && !has_renderable_lyrics } else { true };
    LyricOutcome {
        lyrics_failed,
        picked_pure_music: is_pure_music && !lyrics_present,
        write_online_lyrics: lyrics_present,
    }
}

/// `saveLocalSongNoMatch`'s fixed input shape, as a documentation constant: the file's own
/// metadata, cover and lyrics, and no automatic matching again; the stored online match is
/// forgotten, or its identity would still drive the lyric match and lend the song its cover.
pub const NO_MATCH_SELECTION: (MetadataSelection, CoverSelection, LyricsSelection, bool) =
    (MetadataSelection::Imported, CoverSelection::Embedded, LyricsSelection::Automatic, true);

/// `getLocalSongMatchFailureKey` verbatim: what of a saved choice could not be applied, as the
/// key of the text that goes with the hand-over; None when all of it was applied.
pub fn local_song_match_failure_key(partial_lyrics_failure: bool, cover_attempted: bool, cover_cached: bool) -> Option<&'static str> {
    if partial_lyrics_failure {
        return Some("localMusic.lyricsNotAppliedOtherSaved");
    }
    if cover_attempted && !cover_cached {
        return Some("localMusic.coverCacheFailed");
    }
    None
}
