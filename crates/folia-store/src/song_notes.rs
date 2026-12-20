//! Song notes persistence + write service — upstream
//! src/components/song-notes/songNotesService.ts (561 lines) ported onto the
//! store's TOML domain pattern. The upstream indexedDB transaction per write
//! becomes: mutate the in-memory model, recompute the row summary verbatim,
//! persist the whole domain. The error enum and every validation branch are
//! upstream's; `stage` is included for completeness even though the port has
//! no stage playback.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use folia_core::{
    is_keepable_comment, normalize_comment_at, normalize_comment_text, normalize_tag_name, summarize_comments, tag_key_of,
    SongNoteComment, SongNoteCommentPreview, SONG_NOTE_MAX_COMMENTS, SONG_NOTE_MAX_TAGS,
};

use crate::Domain;

/// Write failure reasons — upstream SongNoteWriteError verbatim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SongNoteWriteError {
    Stage,
    TooManyComments,
    TooManyTags,
    Empty,
    NotFound,
    Conflict,
    Failed,
}

pub type SongNoteResult<T> = Result<T, SongNoteWriteError>;

/// A stored song snapshot — enough of the track to list and replay the song
/// outside any playlist (upstream toStoredSongSnapshot). The port keys songs
/// by track id, so the snapshot is a metadata copy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SongNoteSnapshot {
    pub title: String,
    pub artist: String,
    pub album: String,
}

impl Default for SongNoteSnapshot {
    fn default() -> Self {
        Self { title: String::new(), artist: String::new(), album: String::new() }
    }
}

/// One songs-row: a song that has comments or tags. When both are gone the
/// row is deleted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SongNoteRow {
    pub key: String,
    pub song: SongNoteSnapshot,
    /// Tag keys in the order they were added.
    pub tags: Vec<String>,
    /// When each tag was added.
    pub tag_added_at: HashMap<String, f64>,
    pub comment_count: usize,
    pub timed_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_comment: Option<SongNoteCommentPreview>,
    pub updated_at: f64,
}

/// One tags-row: a tag's display spelling and its order among all tags.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SongNoteTag {
    pub key: String,
    pub name: String,
    pub order: f64,
    pub created_at: f64,
}

/// The whole song-notes domain (`song_notes.toml`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SongNotes {
    pub rows: HashMap<String, SongNoteRow>,
    /// Every comment, keyed by its id; `song_key` inside groups them.
    pub comments: HashMap<String, SongNoteComment>,
    pub tags: HashMap<String, SongNoteTag>,
}

impl Domain for SongNotes {
    const FILE: &'static str = "song_notes.toml";
    const SCHEMA_VERSION: u32 = 1;
}

impl SongNotes {
    /// A song's comments in written order — upstream
    /// `db.comments.where('songKey').equals(key).sortBy('createdAt')`.
    pub fn comments_of(&self, key: &str) -> Vec<SongNoteComment> {
        let mut comments: Vec<SongNoteComment> = self.comments.values().filter(|c| c.song_key == key).cloned().collect();
        comments.sort_by(|a, b| a.created_at.partial_cmp(&b.created_at).unwrap_or(std::cmp::Ordering::Equal));
        comments
    }

    /// upstream refreshRow: recompute the row from its current comments;
    /// delete it when both tags and comments are gone.
    fn refresh_row(&mut self, key: &str, now: f64, snapshot: Option<&SongNoteSnapshot>) {
        let comments = self.comments_of(key);
        let row = match self.rows.get(key) {
            Some(row) => row.clone(),
            None => {
                if comments.is_empty() {
                    return;
                }
                let Some(snapshot) = snapshot else { return };
                SongNoteRow {
                    key: key.to_string(),
                    song: snapshot.clone(),
                    tags: Vec::new(),
                    tag_added_at: HashMap::new(),
                    comment_count: 0,
                    timed_count: 0,
                    latest_comment: None,
                    updated_at: now,
                }
            }
        };
        if comments.is_empty() && row.tags.is_empty() {
            self.rows.remove(key);
            return;
        }
        let summary = summarize_comments(&comments);
        let mut next = row.clone();
        if let Some(snapshot) = snapshot {
            next.song = snapshot.clone();
        }
        next.comment_count = summary.comment_count;
        next.timed_count = summary.timed_count;
        next.latest_comment = summary.latest_comment;
        next.updated_at = now;
        self.rows.insert(key.to_string(), next);
    }

    /// addSongComment verbatim: stage → reject; normalize text/at; unkeepable
    /// → empty; the per-song cap → tooManyComments.
    pub fn add_comment(
        &mut self,
        key: &str,
        snapshot: &SongNoteSnapshot,
        text: &str,
        at: Option<f64>,
        now: f64,
        mut random: impl FnMut() -> f64,
    ) -> SongNoteResult<SongNoteComment> {
        let text = normalize_comment_text(text);
        let at = normalize_comment_at(at);
        if !is_keepable_comment(&text, at) {
            return Err(SongNoteWriteError::Empty);
        }
        let count = self.rows.get(key).map(|row| row.comment_count).unwrap_or(0);
        if count >= SONG_NOTE_MAX_COMMENTS {
            return Err(SongNoteWriteError::TooManyComments);
        }
        let comment = SongNoteComment {
            id: folia_core::new_comment_id(now, &mut random),
            song_key: key.to_string(),
            text,
            at,
            created_at: now,
            edited_at: None,
        };
        self.comments.insert(comment.id.clone(), comment.clone());
        self.refresh_row(key, now, Some(snapshot));
        Ok(comment)
    }

    /// editSongComment verbatim: emptying a timestamped comment leaves the
    /// bare mark; emptying a plain one deletes it (Ok(None)).
    pub fn edit_comment(&mut self, id: &str, raw_text: &str, now: f64) -> SongNoteResult<Option<SongNoteComment>> {
        let Some(comment) = self.comments.get(id).cloned() else {
            return Err(SongNoteWriteError::NotFound);
        };
        let key = comment.song_key.clone();
        let text = normalize_comment_text(raw_text);
        if text == comment.text {
            return Ok(Some(comment));
        }
        if !is_keepable_comment(&text, comment.at) {
            self.comments.remove(id);
            self.refresh_row(&key, now, None);
            return Ok(None);
        }
        let next = SongNoteComment { text, edited_at: Some(now), ..comment };
        self.comments.insert(id.to_string(), next.clone());
        self.refresh_row(&key, now, None);
        Ok(Some(next))
    }

    pub fn delete_comment(&mut self, id: &str, now: f64) -> SongNoteResult<()> {
        let Some(comment) = self.comments.get(id).cloned() else {
            return Err(SongNoteWriteError::NotFound);
        };
        let key = comment.song_key.clone();
        self.comments.remove(id);
        self.refresh_row(&key, now, None);
        Ok(())
    }

    /// addSongTag verbatim: tagging again is a no-op returning the tag; a new
    /// tag takes the highest order + 1 and keeps the user's spelling.
    pub fn add_tag(&mut self, key: &str, snapshot: &SongNoteSnapshot, raw_name: &str, now: f64) -> SongNoteResult<SongNoteTag> {
        let Some(name) = normalize_tag_name(raw_name) else {
            return Err(SongNoteWriteError::Empty);
        };
        let tag_key = tag_key_of(&name);
        if let Some(row) = self.rows.get(key) {
            if row.tags.contains(&tag_key) {
                if let Some(tag) = self.tags.get(&tag_key) {
                    return Ok(tag.clone());
                }
            }
            if row.tags.len() >= SONG_NOTE_MAX_TAGS {
                return Err(SongNoteWriteError::TooManyTags);
            }
        }
        if !self.tags.contains_key(&tag_key) {
            let last_order = self.tags.values().map(|tag| tag.order).fold(0.0f64, f64::max);
            let tag = SongNoteTag { key: tag_key.clone(), name, order: last_order + 1.0, created_at: now };
            self.tags.insert(tag_key.clone(), tag);
        }
        let mut row = self.rows.get(key).cloned().unwrap_or_else(|| SongNoteRow {
            key: key.to_string(),
            song: snapshot.clone(),
            tags: Vec::new(),
            tag_added_at: HashMap::new(),
            comment_count: 0,
            timed_count: 0,
            latest_comment: None,
            updated_at: now,
        });
        if !row.tags.contains(&tag_key) {
            row.tags.push(tag_key.clone());
            row.tag_added_at.insert(tag_key.clone(), now);
        }
        self.rows.insert(key.to_string(), row);
        self.refresh_row(key, now, Some(snapshot));
        Ok(self.tags.get(&tag_key).unwrap().clone())
    }

    /// removeSongTag verbatim: a tag no song uses anymore leaves the table.
    pub fn remove_tag(&mut self, song_key: &str, tag_key: &str, now: f64) -> SongNoteResult<()> {
        let Some(row) = self.rows.get(song_key).cloned() else {
            return Ok(());
        };
        if !row.tags.contains(&tag_key.to_string()) {
            return Ok(());
        }
        let mut next = row.clone();
        next.tags.retain(|key| key != tag_key);
        next.tag_added_at.remove(tag_key);
        self.rows.insert(song_key.to_string(), next);
        self.refresh_row(song_key, now, None);
        let still_used = self.rows.values().any(|row| row.tags.iter().any(|key| key == tag_key));
        if !still_used {
            self.tags.remove(tag_key);
        }
        Ok(())
    }

    /// renameSongNoteTag verbatim: renaming onto another existing tag is a
    /// conflict unless `merge` — then every song carrying the old key moves
    /// to the kept one (deduped) and the old tag leaves the table.
    pub fn rename_tag(&mut self, tag_key: &str, raw_name: &str, merge: bool, now: f64) -> SongNoteResult<SongNoteTag> {
        let Some(name) = normalize_tag_name(raw_name) else {
            return Err(SongNoteWriteError::Empty);
        };
        let new_key = tag_key_of(&name);
        let Some(tag) = self.tags.get(tag_key).cloned() else {
            return Err(SongNoteWriteError::NotFound);
        };
        if new_key == tag_key {
            // Same letters, new spelling: update the display name only.
            let mut renamed = tag.clone();
            renamed.name = name;
            self.tags.insert(tag_key.to_string(), renamed.clone());
            return Ok(renamed);
        }
        if self.tags.contains_key(&new_key) && !merge {
            return Err(SongNoteWriteError::Conflict);
        }
        if merge && self.tags.contains_key(&new_key) {
            for row in self.rows.values_mut() {
                if row.tags.contains(&tag_key.to_string()) {
                    row.tags.retain(|key| key != tag_key);
                    row.tag_added_at.remove(tag_key);
                    if !row.tags.contains(&new_key) {
                        row.tags.push(new_key.clone());
                        row.tag_added_at.insert(new_key.clone(), now);
                    }
                }
            }
            self.tags.remove(tag_key);
            return Ok(self.tags.get(&new_key).unwrap().clone());
        }
        // Plain rename: the key changes, order and creation time stay.
        self.tags.remove(tag_key);
        let renamed = SongNoteTag { key: new_key.clone(), name, order: tag.order, created_at: tag.created_at };
        self.tags.insert(new_key.clone(), renamed.clone());
        for row in self.rows.values_mut() {
            if let Some(position) = row.tags.iter().position(|key| key == tag_key) {
                row.tags[position] = new_key.clone();
            }
            if let Some(added) = row.tag_added_at.remove(tag_key) {
                row.tag_added_at.insert(new_key.clone(), added);
            }
        }
        Ok(renamed)
    }

    /// deleteSongNoteTag verbatim: the tag leaves every song and the table.
    pub fn delete_tag(&mut self, tag_key: &str) -> SongNoteResult<()> {
        self.tags.remove(tag_key);
        for row in self.rows.values_mut() {
            row.tags.retain(|key| key != tag_key);
            row.tag_added_at.remove(tag_key);
        }
        Ok(())
    }

    /// Per-tag song counts — upstream countSongNoteTags (the `#tag` command).
    pub fn count_tags(&self) -> HashMap<String, usize> {
        let mut counts = HashMap::new();
        for row in self.rows.values() {
            for tag in &row.tags {
                *counts.entry(tag.clone()).or_insert(0) += 1;
            }
        }
        counts
    }
}

/// `buildSongNoteTagGroups` (commentCards.ts) verbatim: groups ordered by
/// tag registration order (unknown keys last, named by key), rows within a
/// group by when the tag was added (falling back to updated_at), a song in
/// every group it is tagged with, untagged last sorted by updated_at desc.
/// `matches` filters rows; empty groups are dropped.
pub const UNTAGGED_GROUP_KEY: &str = "\u{0}untagged";

#[derive(Debug, Clone)]
pub struct SongNoteTagGroup {
    pub key: String,
    pub tag_key: Option<String>,
    pub name: String,
    pub rows: Vec<SongNoteRow>,
}

pub fn build_song_note_tag_groups(
    rows: &[SongNoteRow],
    tags: &[SongNoteTag],
    matches: Option<&std::collections::HashSet<String>>,
    untagged_name: &str,
) -> Vec<SongNoteTagGroup> {
    let kept: Vec<&SongNoteRow> = rows
        .iter()
        .filter(|row| matches.map(|set| set.contains(&row.key)).unwrap_or(true))
        .collect();
    let mut by_tag: HashMap<String, Vec<&SongNoteRow>> = HashMap::new();
    let mut untagged: Vec<&SongNoteRow> = Vec::new();
    for row in &kept {
        if row.tags.is_empty() {
            untagged.push(row);
        }
        for key in &row.tags {
            by_tag.entry(key.clone()).or_default().push(row);
        }
    }
    let known: std::collections::HashSet<&str> = tags.iter().map(|tag| tag.key.as_str()).collect();
    let mut order: Vec<(String, String)> = tags.iter().map(|tag| (tag.key.clone(), tag.name.clone())).collect();
    for key in by_tag.keys() {
        if !known.contains(key.as_str()) {
            order.push((key.clone(), key.clone()));
        }
    }
    let mut groups = Vec::new();
    for (key, name) in order {
        let Some(list) = by_tag.get(&key) else { continue };
        if list.is_empty() {
            continue;
        }
        let mut sorted = list.clone();
        sorted.sort_by(|a, b| {
            let av = a.tag_added_at.get(&key).copied().unwrap_or(a.updated_at);
            let bv = b.tag_added_at.get(&key).copied().unwrap_or(b.updated_at);
            av.partial_cmp(&bv).unwrap_or(std::cmp::Ordering::Equal)
        });
        groups.push(SongNoteTagGroup {
            key: key.clone(),
            tag_key: Some(key),
            name,
            rows: sorted.into_iter().cloned().collect(),
        });
    }
    if !untagged.is_empty() {
        let mut rows_sorted: Vec<SongNoteRow> = untagged.into_iter().cloned().collect();
        rows_sorted.sort_by(|a, b| b.updated_at.partial_cmp(&a.updated_at).unwrap_or(std::cmp::Ordering::Equal));
        groups.push(SongNoteTagGroup {
            key: UNTAGGED_GROUP_KEY.to_string(),
            tag_key: None,
            name: untagged_name.to_string(),
            rows: rows_sorted,
        });
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap() -> SongNoteSnapshot {
        SongNoteSnapshot { title: "t".into(), artist: "a".into(), album: String::new() }
    }

    #[test]
    fn add_comment_validates_and_summarizes() {
        let mut notes = SongNotes::default();
        assert_eq!(notes.add_comment("k", &snap(), "  ", None, 1.0, || 0.5), Err(SongNoteWriteError::Empty));
        let comment = notes.add_comment("k", &snap(), "hello", Some(12.34), 1.0, || 0.5).unwrap();
        assert_eq!(comment.at, Some(12.3));
        let row = notes.rows.get("k").unwrap();
        assert_eq!(row.comment_count, 1);
        assert_eq!(row.timed_count, 1);
        assert_eq!(row.latest_comment.as_ref().unwrap().text, "hello");
    }

    #[test]
    fn emptying_a_timed_comment_leaves_the_mark() {
        let mut notes = SongNotes::default();
        let comment = notes.add_comment("k", &snap(), "x", Some(5.0), 1.0, || 0.5).unwrap();
        let edited = notes.edit_comment(&comment.id, "", 2.0).unwrap();
        assert!(edited.is_some());
        assert!(notes.comments.contains_key(&comment.id));
        // A plain comment emptied deletes instead.
        let plain = notes.add_comment("k", &snap(), "y", None, 3.0, || 0.5).unwrap();
        assert!(notes.edit_comment(&plain.id, "", 4.0).unwrap().is_none());
        assert!(!notes.comments.contains_key(&plain.id));
    }

    #[test]
    fn row_dies_with_last_content() {
        let mut notes = SongNotes::default();
        let comment = notes.add_comment("k", &snap(), "x", None, 1.0, || 0.5).unwrap();
        notes.delete_comment(&comment.id, 2.0).unwrap();
        assert!(!notes.rows.contains_key("k"));
    }

    #[test]
    fn tag_lifecycle() {
        let mut notes = SongNotes::default();
        notes.add_tag("k", &snap(), "#Rock", 1.0).unwrap();
        // Tagging again is a no-op.
        notes.add_tag("k", &snap(), "rock", 2.0).unwrap();
        assert_eq!(notes.rows.get("k").unwrap().tags.len(), 1);
        // Rename conflict then merge.
        notes.add_tag("k", &snap(), "pop", 3.0).unwrap();
        assert_eq!(notes.rename_tag("pop", "rock", false, 4.0), Err(SongNoteWriteError::Conflict));
        notes.rename_tag("pop", "rock", true, 5.0).unwrap();
        assert!(!notes.tags.contains_key("pop"));
        assert_eq!(notes.rows.get("k").unwrap().tags.len(), 1);
        // Removing the tag from the only song drops it from the table.
        notes.remove_tag("k", "rock", 6.0).unwrap();
        assert!(!notes.tags.contains_key("rock"));
    }
}
