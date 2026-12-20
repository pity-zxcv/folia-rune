//! Song notes — upstream src/components/song-notes/songNotesModel.ts ported
//! verbatim: local comments and tags attached to a song. A comment carrying
//! `at` (seconds) is a timeline annotation drawn as a mark on the progress
//! bar. These are the pure functions — no database.

/// Per-song limits: at most this many tags / comments, and the length caps
/// of one comment / one tag.
pub const SONG_NOTE_MAX_TAGS: usize = 32;
pub const SONG_NOTE_MAX_COMMENTS: usize = 1000;
pub const SONG_NOTE_MAX_TEXT: usize = 10_000;
pub const SONG_NOTE_MAX_TAG_LENGTH: usize = 64;

/// One comment. `at` is the position in the song in seconds; a comment
/// without it is plain text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SongNoteComment {
    pub id: String,
    /// getPlaybackSongKey.
    pub song_key: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    pub created_at: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_at: Option<f64>,
}

/// The comment shown on a card (no songKey).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SongNoteCommentPreview {
    pub id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    pub created_at: f64,
}

use serde::{Deserialize, Serialize};

/// Normalize a tag: strip leading `#`/whitespace, collapse inner whitespace
/// to single spaces, truncate to the cap. Empty after normalizing is null.
pub fn normalize_tag_name(raw: &str) -> Option<String> {
    let stripped = raw.trim_start_matches(|c: char| c == '#' || c == '\u{ff03}' || c.is_whitespace());
    let mut out = String::new();
    let mut pending_space = false;
    for c in stripped.chars() {
        if c.is_whitespace() {
            pending_space = true;
        } else {
            if pending_space && !out.is_empty() {
                out.push(' ');
            }
            pending_space = false;
            out.push(c);
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(SONG_NOTE_MAX_TAG_LENGTH).collect())
}

/// The tag key: the normalized name lowercased ("Rock" and "rock" are the
/// same tag). Upstream uses toLocaleLowerCase — rust's lowercase is the
/// unicode default, matching for the scripts involved.
pub fn tag_key_of(name: &str) -> String {
    name.to_lowercase()
}

/// Normalize comment text: trim the ends (inner newlines stay), truncate to
/// the cap. Upstream counts in UTF-16 code units via Array.from — actually
/// Array.from counts code POINTS, matching rust's chars().
pub fn normalize_comment_text(raw: &str) -> String {
    raw.trim().chars().take(SONG_NOTE_MAX_TEXT).collect()
}

/// Normalize a timestamp: non-finite or negative counts as none; one
/// decimal place kept.
pub fn normalize_comment_at(at: Option<f64>) -> Option<f64> {
    match at {
        Some(at) if at.is_finite() && at >= 0.0 => Some((at * 10.0).round() / 10.0),
        _ => None,
    }
}

/// Whether a comment may be kept: it has text, or it carries a timestamp
/// (pressing Escape with the pin leaves a bare mark without text).
pub fn is_keepable_comment(text: &str, at: Option<f64>) -> bool {
    !text.is_empty() || at.is_some()
}

/// The per-song summary recomputed from its comments: how many, how many
/// carry a timestamp, the latest one (preferring one with text).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CommentSummary {
    pub comment_count: usize,
    pub timed_count: usize,
    pub latest_comment: Option<SongNoteCommentPreview>,
}

pub fn summarize_comments(comments: &[SongNoteComment]) -> CommentSummary {
    let mut timed_count = 0;
    let mut latest: Option<&SongNoteComment> = None;
    let mut latest_with_text: Option<&SongNoteComment> = None;
    for comment in comments {
        if comment.at.is_some() {
            timed_count += 1;
        }
        if latest.is_none_or(|l| comment.created_at >= l.created_at) {
            latest = Some(comment);
        }
        if !comment.text.is_empty() && latest_with_text.is_none_or(|l| comment.created_at >= l.created_at) {
            latest_with_text = Some(comment);
        }
    }
    let pick = latest_with_text.or(latest);
    CommentSummary {
        comment_count: comments.len(),
        timed_count,
        latest_comment: pick.map(|pick| SongNoteCommentPreview {
            id: pick.id.clone(),
            text: pick.text.clone(),
            at: pick.at,
            created_at: pick.created_at,
        }),
    }
}

/// The two orderings: by time written (oldest first, the newest next to the
/// input box); by timeline (timestamped ones by timestamp, the rest last by
/// time written).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SongNoteSort {
    Written,
    Timeline,
}

pub fn sort_comments(comments: &[SongNoteComment], sort: SongNoteSort) -> Vec<SongNoteComment> {
    fn by_written(a: &SongNoteComment, b: &SongNoteComment) -> std::cmp::Ordering {
        a.created_at.partial_cmp(&b.created_at).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.id.cmp(&b.id))
    }
    let mut sorted = comments.to_vec();
    match sort {
        SongNoteSort::Written => sorted.sort_by(by_written),
        SongNoteSort::Timeline => sorted.sort_by(|a, b| match (a.at, b.at) {
            (Some(at_a), Some(at_b)) => {
                at_a.partial_cmp(&at_b).unwrap_or(std::cmp::Ordering::Equal).then_with(|| by_written(a, b))
            }
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => by_written(a, b),
        }),
    }
    sorted
}

/// A timestamp written mm:ss (h:mm:ss past an hour), the same shape the
/// progress bar times use.
pub fn format_note_at(seconds: f64) -> String {
    let total = seconds.max(0.0).floor() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let rest = total % 60;
    if hours > 0 { format!("{}:{:02}:{:02}", hours, minutes, rest) } else { format!("{:02}:{:02}", minutes, rest) }
}

/// A timeline mark on the progress bar.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineMark {
    pub id: String,
    pub at: f64,
    pub ratio: f64,
    pub text: String,
}

/// The marks' positions (0–1): they depend only on the song length and the
/// comments, never on playback position. Unknown length or timestamps past
/// the end do not draw.
pub fn timeline_marks(comments: &[SongNoteComment], duration: f64) -> Vec<TimelineMark> {
    if !duration.is_finite() || duration <= 0.0 {
        return Vec::new();
    }
    let mut timed: Vec<&SongNoteComment> =
        comments.iter().filter(|comment| comment.at.is_some_and(|at| at <= duration)).collect();
    timed.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
    timed
        .into_iter()
        .map(|comment| {
            let at = comment.at.unwrap();
            TimelineMark { id: comment.id.clone(), at, ratio: at / duration, text: comment.text.clone() }
        })
        .collect()
}

/// A new comment id: time plus randomness, so two in the same millisecond
/// do not collide. Upstream: base36 time + randomUUID slice.
pub fn new_comment_id(now_ms: f64, random: &mut dyn FnMut() -> f64) -> String {
    let time = base36(now_ms as u64);
    let mut suffix = String::new();
    while suffix.len() < 12 {
        suffix.push_str(&base36((random() * 36f64.powi(6)) as u64));
    }
    format!("{}-{}", time, &suffix[..12])
}

fn base36(mut value: u64) -> String {
    if value == 0 {
        return "0".to_string();
    }
    let mut out = Vec::new();
    while value > 0 {
        let digit = (value % 36) as u8;
        out.push(if digit < 10 { b'0' + digit } else { b'a' + digit - 10 });
        value /= 36;
    }
    out.iter().rev().map(|c| *c as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(id: &str, text: &str, at: Option<f64>, created_at: f64) -> SongNoteComment {
        SongNoteComment {
            id: id.to_string(),
            song_key: "song".to_string(),
            text: text.to_string(),
            at,
            created_at,
            edited_at: None,
        }
    }

    #[test]
    fn normalize_tag_matches_upstream() {
        assert_eq!(normalize_tag_name("#rock"), Some("rock".to_string()));
        assert_eq!(normalize_tag_name("  #  my  tag  "), Some("my tag".to_string()));
        assert_eq!(normalize_tag_name("##"), None);
        assert_eq!(normalize_tag_name("   "), None);
        assert_eq!(normalize_tag_name("\u{ff03}fullwidth"), Some("fullwidth".to_string()));
        let long = "x".repeat(100);
        assert_eq!(normalize_tag_name(&long).unwrap().chars().count(), 64);
    }

    #[test]
    fn normalize_at_rounds_to_one_decimal() {
        assert_eq!(normalize_comment_at(Some(12.34)), Some(12.3));
        assert_eq!(normalize_comment_at(Some(12.35)), Some(12.4));
        assert_eq!(normalize_comment_at(Some(-1.0)), None);
        assert_eq!(normalize_comment_at(Some(f64::NAN)), None);
        assert_eq!(normalize_comment_at(None), None);
    }

    #[test]
    fn summary_prefers_latest_with_text() {
        let comments = vec![
            comment("a", "first", None, 1.0),
            comment("b", "", Some(10.0), 2.0),
            comment("c", "third", Some(20.0), 3.0),
        ];
        let summary = summarize_comments(&comments);
        assert_eq!(summary.comment_count, 3);
        assert_eq!(summary.timed_count, 2);
        assert_eq!(summary.latest_comment.as_ref().unwrap().id, "c");
        let bare = vec![comment("x", "", Some(5.0), 1.0)];
        assert_eq!(summarize_comments(&bare).latest_comment.unwrap().id, "x");
    }

    #[test]
    fn timeline_sort_places_untimed_last() {
        let comments =
            vec![comment("a", "", None, 1.0), comment("b", "", Some(30.0), 2.0), comment("c", "", Some(10.0), 3.0)];
        let sorted = sort_comments(&comments, SongNoteSort::Timeline);
        let ids: Vec<&str> = sorted.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["c", "b", "a"]);
    }

    #[test]
    fn format_at_matches_progress_shape() {
        assert_eq!(format_note_at(65.0), "01:05");
        assert_eq!(format_note_at(3725.0), "1:02:05");
        assert_eq!(format_note_at(0.0), "00:00");
    }

    #[test]
    fn marks_skip_past_the_end() {
        let comments = vec![comment("a", "", Some(10.0), 1.0), comment("b", "", Some(200.0), 2.0)];
        let marks = timeline_marks(&comments, 100.0);
        assert_eq!(marks.len(), 1);
        assert!((marks[0].ratio - 0.1).abs() < 1e-9);
        assert!(timeline_marks(&comments, 0.0).is_empty());
    }
}
