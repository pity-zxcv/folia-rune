//! Playing-song locator + now-playing toast + chorus marker pure kernels,
//! ported from Electron `components/app/playing-song-locator/*`,
//! `components/app/overlays/now-playing-toast/*` and
//! `components/progressChorusMarker.ts`. Store coupling stays with the host;
//! the decisions are here.

/// `resolveLocateStep` verbatim: how a page asked "where is the song that is
/// playing" answers, from what it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocateStep {
    /// Answer now: true once the page has shown the card; false: not here;
    /// Unread: cannot tell because the list is not whole.
    AnswerYes,
    AnswerNo,
    AnswerUnread,
    /// A filter may be what hides the song: clear it, look again.
    Unfilter,
    /// Cards are still to come, and the request waits for them.
    Wait,
}

pub fn resolve_locate_step(
    is_here: bool,
    is_filtered: bool,
    waits: bool,
    cards_still_arriving: bool,
    has_read_failed: bool,
) -> LocateStep {
    if is_here {
        return LocateStep::AnswerYes;
    }
    if is_filtered {
        return LocateStep::Unfilter;
    }
    if waits && cards_still_arriving {
        return LocateStep::Wait;
    }
    if !cards_still_arriving && !has_read_failed { LocateStep::AnswerNo } else { LocateStep::AnswerUnread }
}

/// `playbackSourceOf` verbatim: the collection the queue is of, for as long as
/// every song in it (and the playing song) is one of the songs the queue was
/// started with. Keys are compared as strings; returns whether the source
/// still holds (the host maps that back to its collection descriptor).
pub fn playback_source_holds<'a>(
    source_song_keys: &std::collections::HashSet<&'a str>,
    queue_keys: impl Iterator<Item = &'a str>,
    song_key: Option<&'a str>,
    has_source: bool,
) -> bool {
    if !has_source {
        return false;
    }
    let Some(song_key) = song_key else { return false };
    std::iter::once(song_key).chain(queue_keys).all(|key| source_song_keys.contains(key))
}

/// The take-asked-queue reducer of `playingSongLocator.ts`: a queue that was
/// asked for becomes the source once the player plays a song of it with a
/// queue of its songs. Verbatim rules:
/// - not when the playing song is not one of it — and forgotten when another
///   song than the one playing when asked begins;
/// - not while the player's queue is still exactly the one it had when asked
///   (host compares identity — pass `queue_unchanged`), nor when the queue
///   holds a song from elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakeAskedOutcome {
    /// Nothing changed; keep waiting.
    Pending,
    /// The asked queue became the source.
    Adopted,
    /// Forgotten: the play was refused or overtaken.
    Dropped,
    /// No current song: nothing to decide.
    NoSong,
}

pub fn take_asked_queue_step(
    playing_key: Option<&str>,
    asked_playing_key: Option<&str>,
    playing_in_asked: bool,
    queue_unchanged: bool,
    queue_all_in_asked: bool,
) -> TakeAskedOutcome {
    let Some(playing) = playing_key else { return TakeAskedOutcome::NoSong };
    if !playing_in_asked {
        if Some(playing) != asked_playing_key {
            return TakeAskedOutcome::Dropped;
        }
        return TakeAskedOutcome::Pending;
    }
    if queue_unchanged || !queue_all_in_asked {
        return TakeAskedOutcome::Pending;
    }
    TakeAskedOutcome::Adopted
}

/// The navigation decision of `locatePlayingSong`: where the request goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocateNavigation {
    /// No source or no navigator: status line `status.playingSongNoSource`.
    NoSource,
    /// The page is open already: navigate home unless already there.
    ShowOpenPage,
    /// Home with another collection open: push this one.
    PushCollection,
    /// Elsewhere: navigate to the collection, replacing player or home.
    NavigateToCollection { from_player: bool },
}

pub fn locate_playing_song_navigation(
    has_source: bool,
    has_navigator: bool,
    view: &str,
    open_collection_is_source: bool,
    any_collection_open: bool,
) -> LocateNavigation {
    if !has_source || !has_navigator {
        return LocateNavigation::NoSource;
    }
    if open_collection_is_source {
        return LocateNavigation::ShowOpenPage;
    }
    if view == "home" && any_collection_open {
        return LocateNavigation::PushCollection;
    }
    LocateNavigation::NavigateToCollection { from_player: view == "player" }
}

/// `answerLocateRequest`'s status-line decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocateAnswerStatus {
    /// `status.playingSongListUnread`
    ListUnread,
    /// `status.playingSongNotHere`
    NotHere,
    /// answered yes: no message.
    None,
}

pub fn locate_answer_status(answer_yes: bool, answer_unread: bool) -> LocateAnswerStatus {
    if answer_unread {
        LocateAnswerStatus::ListUnread
    } else if !answer_yes {
        LocateAnswerStatus::NotHere
    } else {
        LocateAnswerStatus::None
    }
}

// --- now-playing toast ---

/// `shouldShowNowPlayingToast` verbatim: the card and its countdown live on
/// exactly the same set of app surfaces. Home is opt-in, except when the
/// library there is a wall like Lattice (bravais).
pub fn should_show_now_playing_toast(mode: &str, view: &str, show_on_home: bool, home_is_wall: bool) -> bool {
    mode != "never"
        && (view == "player" || view == "lattice" || (view == "home" && (show_on_home || home_is_wall)))
}

/// `resolveNextUpTrack` as an index kernel: which queue index a natural
/// track-end would advance to, or none. The host maps the index back to its
/// song. All queue primitives are inputs so this crate does not duplicate
/// `playbackNeighbors` (canonically in folia-omni):
/// - `current_index`: queueIndexOf(playQueue, song) — negative when absent;
/// - `fm_next_unfetched`: fmNextIsUnfetchedAt(len, current_index);
/// - `next_index`: nextQueueIndex(len, current_index, loopMode).
/// Verbatim short-circuits: no song/empty queue/stage active/loop-one → null;
/// FM at the tail → null; absent song without fallbackToQueueHead → null.
pub fn resolve_next_up_index(
    queue_len: usize,
    has_song: bool,
    is_stage_active: bool,
    loop_mode_is_one: bool,
    is_fm_mode: bool,
    current_index: i64,
    fm_next_unfetched: bool,
    fallback_to_queue_head: bool,
    next_index: i64,
) -> Option<usize> {
    if !has_song || queue_len == 0 || is_stage_active || loop_mode_is_one {
        return None;
    }
    if is_fm_mode && fm_next_unfetched {
        return None;
    }
    if current_index < 0 && !fallback_to_queue_head {
        return None;
    }
    if next_index >= 0 { Some(next_index as usize) } else { None }
}

// --- progressChorusMarker ---

/// A tick this close to either end says nothing the ends do not already say.
pub const CHORUS_MARKER_EDGE_MARGIN: f64 = 0.01;

/// `getChorusMarkerFraction` verbatim: the chorus start as a fraction of the
/// bar, or null for no tick. Lyric time runs `offset_ms` behind the audio, so
/// the audio position of a lyric time adds the offset back.
pub fn chorus_marker_fraction(chorus_start_sec: Option<f64>, offset_ms: f64, duration_sec: f64) -> Option<f64> {
    let chorus_start_sec = chorus_start_sec?;
    if !(duration_sec > 0.0) {
        return None;
    }
    let fraction = (chorus_start_sec + offset_ms / 1000.0) / duration_sec;
    if !fraction.is_finite() || fraction <= CHORUS_MARKER_EDGE_MARGIN || fraction >= 1.0 - CHORUS_MARKER_EDGE_MARGIN {
        return None;
    }
    Some(fraction)
}
