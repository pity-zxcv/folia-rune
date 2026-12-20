//! Port of the pure decisions of the lyric match window's assembly —
//! `LyricMatchWindow.tsx`, `useLyricMatchSearch.ts` and `LocalSongLyricMatch.tsx`.
//! The window chrome, the search state machine, the dot-switch derivation, the preview
//! name resolution and the source fallback chain are here; the IO (provider search,
//! lyric fetch, the durable writes) is the host's.

/// `resultKeyOf` verbatim: one row's identity within the window — the source it came
/// from, the AMLL platform when it carries one, and its id.
pub fn lyric_match_result_key(source: &str, amll_db_platform: Option<&str>, id: &str) -> String {
    format!("{}-{}-{}", source, amll_db_platform.unwrap_or("base"), id)
}

/// `useLyricMatchSourceChoice`'s fallback verbatim: the chosen source while it is still
/// offered (an account can sign out under the open window — its tab goes, and the window
/// is then on the default again), else the first platform on offer, else the first source
/// on offer, else AMLL DB.
pub fn resolve_match_source_choice<'a>(chosen: Option<&str>, sources: &'a [String], is_platform: impl Fn(&str) -> bool) -> &'a str {
    if let Some(chosen) = chosen {
        if sources.iter().any(|id| id.as_str() == chosen) {
            // Lifetime note: chosen is one of `sources` here — reborrowed from the slice.
            return sources.iter().find(|id| id.as_str() == chosen).map(String::as_str).unwrap();
        }
    }
    if let Some(platform) = sources.iter().find(|id| is_platform(id)) {
        return platform;
    }
    if let Some(first) = sources.first() {
        return first;
    }
    // The caller substitutes "amll" — a static outliving any slice.
    "amll"
}

/// The search box's submit decision of `useLyricMatchSearch`: what the window's own first
/// search, a tab turn and a hand search share — and what they do not. `anew` is upstream's
/// flag: the song or the tab changed, so what the search before found is not this one's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchKick {
    /// True when the box has text to search (after trim); an empty box clears only on anew.
    pub has_text: bool,
    pub anew: bool,
    /// True for a hand search (the person submits the box) — not for the window's own first
    /// search nor a tab turn, which only look. Drives `onSearchByHand`.
    pub by_hand: bool,
}

/// What a search starting resets, verbatim: results, aliases and the selection always go
/// when there is text to search; with an empty box they go only on anew.
pub fn search_clears_results(kick: SearchKick) -> bool {
    kick.has_text || kick.anew
}

/// The request-overtaking rule verbatim: an answer that a later search has overtaken is
/// dropped. The host compares the request id it stamped when the search began.
pub fn answer_is_live(answer_request: u64, current_request: u64) -> bool {
    answer_request == current_request
}

/// Whether choosing a result flips the lyrics switch to the match — upstream LocalSongLyricMatch's
/// effect on selectedResult.
pub fn selection_turns_lyrics_online(selected: bool) -> bool {
    selected
}

/// The local kind's dot-switch derivation, verbatim. Cover and metadata are None while the
/// person has not touched them: saving then leaves that part as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DotSwitches {
    pub use_online_cover: bool,
    pub use_online_metadata: bool,
}

/// `useOnlineCover`/`useOnlineMetadata` verbatim:
/// cover: the touched switch, else the song's stored flag.
/// metadata: the touched switch, else what the song is shown by, else the title's origin.
pub fn resolve_dot_switches(
    cover_switch: Option<bool>,
    metadata_switch: Option<bool>,
    song_use_online_cover: bool,
    shown_uses_online_metadata: Option<bool>,
    title_origin_is_import: bool,
) -> DotSwitches {
    DotSwitches {
        use_online_cover: cover_switch.unwrap_or(song_use_online_cover),
        use_online_metadata: metadata_switch
            .or(shown_uses_online_metadata)
            .unwrap_or(!title_origin_is_import),
    }
}

/// The preview names resolution verbatim: the result's names when the metadata switch is
/// turned on and the result provides them; the file's when the switch is turned off; the
/// names shown now while untouched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewNames {
    Result,
    File,
    Shown,
}

pub fn resolve_preview_names(metadata_switch: Option<bool>, result_has_metadata: bool, has_selection: bool) -> PreviewNames {
    if metadata_switch == Some(true) && result_has_metadata && has_selection {
        return PreviewNames::Result;
    }
    if metadata_switch == Some(false) {
        return PreviewNames::File;
    }
    PreviewNames::Shown
}

/// The lyrics-source label resolution verbatim (the status pill under the preview).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LyricSourceLabel {
    /// The match's source label (online) — the host formats platform detail.
    Online,
    Embedded,
    Local,
    /// Pure-music mark with no selection: upstream shows statusPureMusic.
    PureMusic,
    /// Untouched automatic priority: whichever of local/embedded the song has, else none.
    HasLocal,
    HasEmbedded,
    None,
}

pub fn resolve_lyrics_source_label(
    lyrics_source: Option<&str>,
    has_selection_or_match: bool,
    marked_pure_music: bool,
    has_local_lyrics: bool,
    has_embedded_lyrics: bool,
) -> LyricSourceLabel {
    match lyrics_source {
        Some("online") => {
            if !has_selection_or_match && marked_pure_music {
                LyricSourceLabel::PureMusic
            } else {
                LyricSourceLabel::Online
            }
        }
        Some("embedded") => LyricSourceLabel::Embedded,
        Some("local") => LyricSourceLabel::Local,
        _ => {
            if has_local_lyrics {
                LyricSourceLabel::HasLocal
            } else if has_embedded_lyrics {
                LyricSourceLabel::HasEmbedded
            } else {
                LyricSourceLabel::None
            }
        }
    }
}

/// The status pill's tone verbatim: blue for online, green where the song has its own
/// lyrics, muted otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Blue,
    Green,
    Muted,
}

pub fn resolve_status_tone(lyrics_source: Option<&str>, has_local_or_embedded: bool) -> StatusTone {
    if lyrics_source == Some("online") {
        StatusTone::Blue
    } else if has_local_or_embedded {
        StatusTone::Green
    } else {
        StatusTone::Muted
    }
}

/// The save button's enablement verbatim.
pub fn save_enabled(has_selection: bool, is_saving: bool) -> bool {
    has_selection && !is_saving
}
