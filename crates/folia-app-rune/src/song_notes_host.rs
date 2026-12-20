//! Song notes host wiring — upstream songNotePin.ts + songNoteActions.ts:
//! the "mark this moment" action (bare timestamp comment, no popup), the pin
//! popup state machine (Enter saves with text, Escape leaves the bare mark,
//! cancel drops everything), and the progress-bar mark reads.

use crate::state::AppState;

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

fn entropy() -> f64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    (nanos % 1_000_000_000) as f64 / 1_000_000_000.0
}

/// The display song's note key — upstream playingNoteSong: the audible
/// (outgoing-during-blend) song, stage songs excluded (the port has none).
pub fn playing_note_key(s: &AppState) -> Option<String> {
    s.display_track_id().map(|id| id.to_string())
}

/// The song the comments page writes to: the viewed song when one is
/// open, else the playing song (upstream's songKey of the head).
pub fn viewing_note_key(s: &AppState) -> Option<String> {
    s.comments_viewing_key.clone().or_else(|| playing_note_key(s))
}

fn snapshot_for(s: &AppState, key: &str) -> folia_store::SongNoteSnapshot {
    let id: i64 = key.parse().unwrap_or(0);
    let track = s.library_tracks.iter().find(|track| track.id == id);
    folia_store::SongNoteSnapshot {
        title: track.map(|track| track.title.clone()).unwrap_or_default(),
        artist: track.and_then(|track| track.artist.clone()).unwrap_or_default(),
        album: track.and_then(|track| track.album.clone()).unwrap_or_default(),
    }
}

fn save_notes(s: &AppState) {
    s.settings.store.save(&s.song_notes);
}

/// 记下这个时刻 without the popup (upstream markSongMoment — the palette
/// command): a bare timestamp comment at the current position.
pub fn mark_song_moment(s: &mut AppState) {
    let Some(key) = playing_note_key(s) else { return };
    let at = s.playback.status().position;
    let snapshot = snapshot_for(s, &key);
    let now = now_ms();
    let _ = s.song_notes.add_comment(&key, &snapshot, "", Some(at), now, entropy);
    save_notes(s);
}

/// The slot action (upstream openSongNotePin): with the popup already open
/// the click does nothing; a blur-cancel within 400ms swallows the reopen.
pub fn open_song_note_pin(s: &mut AppState) {
    if s.song_note_pin.is_some() {
        return;
    }
    let Some(key) = playing_note_key(s) else { return };
    let at = s.playback.status().position;
    s.song_note_pin = Some(crate::state::SongNotePinState {
        song_key: key,
        at,
        input: rune::TextEdit::default(),
        blur_closed_ms: 0,
    });
}

/// Enter in the pin input: write the comment with the typed text (bare mark
/// when empty — upstream keeps it, the text is optional) and close.
pub fn commit_song_note_pin(s: &mut AppState) {
    let Some(pin) = s.song_note_pin.take() else { return };
    let text = pin.input.text.clone();
    let snapshot = snapshot_for(s, &pin.song_key);
    let now = now_ms();
    let _ = s.song_notes.add_comment(&pin.song_key, &snapshot, &text, Some(pin.at), now, entropy);
    save_notes(s);
}

/// Escape in the pin input: leave the bare mark, discard the text — upstream
/// 「Esc 不写字，只留一道刻痕」.
pub fn escape_song_note_pin(s: &mut AppState) {
    let Some(pin) = s.song_note_pin.take() else { return };
    let snapshot = snapshot_for(s, &pin.song_key);
    let now = now_ms();
    let _ = s.song_notes.add_comment(&pin.song_key, &snapshot, "", Some(pin.at), now, entropy);
    save_notes(s);
}

/// × or clicking outside: cancel, nothing is kept.
pub fn cancel_song_note_pin(s: &mut AppState) {
    s.song_note_pin = None;
}

/// The current song's timeline marks for the progress bar — upstream
/// timelineMarks over the display song's comments.
pub fn progress_marks(s: &AppState) -> Vec<folia_core::TimelineMark> {
    let Some(key) = playing_note_key(s) else { return Vec::new() };
    let comments = s.song_notes.comments_of(&key);
    let duration = s.playback.status().duration;
    folia_core::timeline_marks(&comments, duration)
}

/// Clicking a mark seeks to its position.
pub fn seek_to_mark(s: &mut AppState, at: f64) {
    if let Some(engine) = &mut s.engine {
        engine.seek_to(at);
    }
}

/// ScratchpadCommentComposer submit verbatim: empty text without a pin is a
/// no-op; a pinned comment attaches the current position. Drafts are
/// per-song upstream — the port keeps one input while the drawer is open
/// (documented divergence until per-song draft storage lands).
pub fn submit_comment(s: &mut AppState) {
    let text = s.comment_draft.text.trim().to_string();
    let pinned = s.comment_pin_enabled;
    let at = if pinned { Some(s.playback.status().position) } else { None };
    if text.is_empty() && at.is_none() {
        return;
    }
    let viewing = viewing_note_key(s);
    let playing = playing_note_key(s);
    let Some(key) = viewing.clone() else { return };
    // canPin upstream: only while viewing the playing song — a pin on
    // another song drops its timestamp.
    let at = if pinned && viewing == playing { at } else { None };
    let snapshot = snapshot_for(s, &key);
    let now = now_ms();
    if s.song_notes.add_comment(&key, &snapshot, &text, at, now, entropy).is_ok() {
        save_notes(s);
        s.comment_draft = rune::TextEdit::default();
        s.comment_pin_enabled = false;
    }
}

/// rewriteSongComment verbatim: emptying an untimed comment abandons the
/// edit (no silent delete — deletion belongs to the two-step button); a
/// text unchanged is a no-op. `editedAt` is stamped by the store.
pub fn rewrite_comment(s: &mut AppState, id: &str) {
    let next = s.comment_edit_draft.text.trim().to_string();
    let at = s.song_notes.comments.get(id).and_then(|comment| comment.at);
    if next.is_empty() && at.is_none() {
        s.comment_editing_id = None;
        return;
    }
    if s.song_notes.edit_comment(id, &next, now_ms()).is_ok() {
        save_notes(s);
    }
    s.comment_editing_id = None;
}

/// eraseSongComment — the second press of the two-step delete.
pub fn erase_comment(s: &mut AppState, id: &str) {
    if s.song_notes.delete_comment(id, now_ms()).is_ok() {
        save_notes(s);
    }
    s.comment_delete_confirm = None;
}

/// tagSong verbatim: the normalized name lands on the playing song's row;
/// an existing tag is a no-op inside the store.
pub fn add_tag_to_playing(s: &mut AppState) {
    let raw = s.tag_draft.text.trim().to_string();
    s.tag_draft = rune::TextEdit::default();
    s.tag_adding = false;
    if raw.is_empty() {
        return;
    }
    let Some(key) = viewing_note_key(s) else { return };
    let snapshot = snapshot_for(s, &key);
    if s.song_notes.add_tag(&key, &snapshot, &raw, now_ms()).is_ok() {
        save_notes(s);
    }
}

/// untagSong verbatim.
pub fn remove_tag_from_playing(s: &mut AppState, tag_key: &str) {
    let Some(key) = viewing_note_key(s) else { return };
    if s.song_notes.remove_tag(&key, tag_key, now_ms()).is_ok() {
        save_notes(s);
    }
}
