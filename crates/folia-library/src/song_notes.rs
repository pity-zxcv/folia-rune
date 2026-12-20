// Local per-song notes: tags, written comments and timeline marks in their own SQLite database.

use std::path::Path;

use folia_core::Track;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

pub const SONG_NOTE_MAX_TAGS: usize = 32;
pub const SONG_NOTE_MAX_COMMENTS: usize = 1000;
pub const SONG_NOTE_MAX_TEXT: usize = 10_000;
pub const SONG_NOTE_MAX_TAG_LENGTH: usize = 64;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS songs (
  key TEXT PRIMARY KEY,
  song_json TEXT NOT NULL,
  comment_count INTEGER NOT NULL,
  timed_count INTEGER NOT NULL,
  latest_comment_json TEXT,
  updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS song_tags (
  song_key TEXT NOT NULL,
  tag_key TEXT NOT NULL,
  added_at INTEGER NOT NULL,
  PRIMARY KEY (song_key, tag_key)
);
CREATE TABLE IF NOT EXISTS comments (
  id TEXT PRIMARY KEY,
  song_key TEXT NOT NULL,
  text TEXT NOT NULL,
  at REAL,
  created_at INTEGER NOT NULL,
  edited_at INTEGER
);
CREATE TABLE IF NOT EXISTS tags (
  key TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  order_index INTEGER NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS comments_song_created ON comments(song_key, created_at);
CREATE INDEX IF NOT EXISTS song_tags_tag ON song_tags(tag_key);
CREATE INDEX IF NOT EXISTS songs_updated ON songs(updated_at);";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SongNoteComment {
    pub id: String,
    pub song_key: String,
    pub text: String,
    pub at: Option<f64>,
    pub created_at: i64,
    pub edited_at: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SongNoteRow {
    pub key: String,
    pub song: Track,
    pub tags: Vec<String>,
    pub comment_count: usize,
    pub timed_count: usize,
    pub latest_comment: Option<SongNoteComment>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SongNoteTag {
    pub key: String,
    pub name: String,
    pub order: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Default)]
pub struct SongNoteDetail {
    pub row: Option<SongNoteRow>,
    pub comments: Vec<SongNoteComment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SongNoteWriteError {
    TooManyComments,
    TooManyTags,
    Empty,
    NotFound,
    Failed,
}

pub struct SongNotes {
    conn: Connection,
}

/// Removes leading # characters, collapses whitespace and applies the 64-character limit.
pub fn normalize_tag_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim_start_matches(['#', '＃', ' ', '\t', '\r', '\n']);
    let name = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() { None } else { Some(name.chars().take(SONG_NOTE_MAX_TAG_LENGTH).collect()) }
}

pub fn tag_key_of(name: &str) -> String {
    name.to_lowercase()
}

/// Trims the ends, keeps interior newlines and applies the 10,000-character limit.
pub fn normalize_comment_text(raw: &str) -> String {
    raw.trim().chars().take(SONG_NOTE_MAX_TEXT).collect()
}

/// Negative and non-finite moments are absent; valid moments are rounded to 0.1s.
pub fn normalize_comment_at(at: Option<f64>) -> Option<f64> {
    let at = at?;
    (at.is_finite() && at >= 0.0).then(|| (at * 10.0).round() / 10.0)
}

pub fn keepable_comment(text: &str, at: Option<f64>) -> bool {
    !text.is_empty() || at.is_some()
}

/// mm:ss, or h:mm:ss after one hour.
pub fn format_note_at(seconds: f64) -> String {
    let total = seconds.max(0.0).floor() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let rest = total % 60;
    if hours > 0 { format!("{hours}:{minutes:02}:{rest:02}") } else { format!("{minutes:02}:{rest:02}") }
}

fn new_comment_id(now: i64) -> String {
    let random =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.subsec_nanos() as u64);
    format!("{now:x}-{random:x}")
}

impl SongNotes {
    pub fn open(path: &Path) -> Result<Self, rusqlite::Error> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    /// Writes one comment and recomputes the song summary inside the same transaction.
    pub fn add_comment(
        &mut self,
        key: &str,
        song: &Track,
        text: &str,
        at: Option<f64>,
        now: i64,
    ) -> Result<SongNoteComment, SongNoteWriteError> {
        let text = normalize_comment_text(text);
        let at = normalize_comment_at(at);
        if !keepable_comment(&text, at) {
            return Err(SongNoteWriteError::Empty);
        }
        let tx = self.conn.transaction().map_err(|_| SongNoteWriteError::Failed)?;
        let count: i64 = tx
            .query_row("SELECT COUNT(*) FROM comments WHERE song_key = ?1", [key], |row| row.get(0))
            .map_err(|_| SongNoteWriteError::Failed)?;
        if count as usize >= SONG_NOTE_MAX_COMMENTS {
            return Err(SongNoteWriteError::TooManyComments);
        }
        let comment = SongNoteComment {
            id: new_comment_id(now),
            song_key: key.to_owned(),
            text,
            at,
            created_at: now,
            edited_at: None,
        };
        tx.execute(
            "INSERT INTO comments (id, song_key, text, at, created_at, edited_at) VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
            params![comment.id, comment.song_key, comment.text, comment.at, comment.created_at],
        )
        .map_err(|_| SongNoteWriteError::Failed)?;
        refresh_row(&tx, key, song, now).map_err(|_| SongNoteWriteError::Failed)?;
        tx.commit().map_err(|_| SongNoteWriteError::Failed)?;
        Ok(comment)
    }

    pub fn delete_comment(&mut self, id: &str, now: i64) -> Result<(), SongNoteWriteError> {
        let tx = self.conn.transaction().map_err(|_| SongNoteWriteError::Failed)?;
        let key: Option<String> = tx
            .query_row("SELECT song_key FROM comments WHERE id = ?1", [id], |row| row.get(0))
            .optional()
            .map_err(|_| SongNoteWriteError::Failed)?;
        let Some(key) = key else { return Err(SongNoteWriteError::NotFound) };
        tx.execute("DELETE FROM comments WHERE id = ?1", [id]).map_err(|_| SongNoteWriteError::Failed)?;
        refresh_row_keep_song(&tx, &key, now).map_err(|_| SongNoteWriteError::Failed)?;
        tx.commit().map_err(|_| SongNoteWriteError::Failed)?;
        Ok(())
    }

    /// Adds a tag, creating its global spelling and order on first use.
    pub fn add_tag(
        &mut self,
        key: &str,
        song: &Track,
        raw_name: &str,
        now: i64,
    ) -> Result<SongNoteTag, SongNoteWriteError> {
        let Some(name) = normalize_tag_name(raw_name) else { return Err(SongNoteWriteError::Empty) };
        let tag_key = tag_key_of(&name);
        let tx = self.conn.transaction().map_err(|_| SongNoteWriteError::Failed)?;
        let existing: Option<SongNoteTag> = tx
            .query_row("SELECT key, name, order_index, created_at FROM tags WHERE key = ?1", [&tag_key], map_tag)
            .optional()
            .map_err(|_| SongNoteWriteError::Failed)?;
        let tag = match existing {
            Some(tag) => tag,
            None => {
                let order: i64 = tx
                    .query_row("SELECT COALESCE(MAX(order_index) + 1, 1) FROM tags", [], |row| row.get(0))
                    .map_err(|_| SongNoteWriteError::Failed)?;
                let tag = SongNoteTag { key: tag_key.clone(), name, order, created_at: now };
                tx.execute(
                    "INSERT INTO tags (key, name, order_index, created_at) VALUES (?1, ?2, ?3, ?4)",
                    params![tag.key, tag.name, tag.order, tag.created_at],
                )
                .map_err(|_| SongNoteWriteError::Failed)?;
                tag
            }
        };
        let count: i64 = tx
            .query_row("SELECT COUNT(*) FROM song_tags WHERE song_key = ?1", [key], |row| row.get(0))
            .map_err(|_| SongNoteWriteError::Failed)?;
        let already: bool = tx
            .query_row("SELECT 1 FROM song_tags WHERE song_key = ?1 AND tag_key = ?2", params![key, tag_key], |_| {
                Ok(true)
            })
            .optional()
            .map_err(|_| SongNoteWriteError::Failed)?
            .unwrap_or(false);
        if !already && count as usize >= SONG_NOTE_MAX_TAGS {
            return Err(SongNoteWriteError::TooManyTags);
        }
        if !already {
            tx.execute(
                "INSERT INTO song_tags (song_key, tag_key, added_at) VALUES (?1, ?2, ?3)",
                params![key, tag_key, now],
            )
            .map_err(|_| SongNoteWriteError::Failed)?;
        }
        refresh_row(&tx, key, song, now).map_err(|_| SongNoteWriteError::Failed)?;
        tx.commit().map_err(|_| SongNoteWriteError::Failed)?;
        Ok(tag)
    }

    pub fn detail(&self, key: &str) -> Result<SongNoteDetail, rusqlite::Error> {
        Ok(SongNoteDetail { row: self.row(key)?, comments: self.comments(key)? })
    }

    pub fn row(&self, key: &str) -> Result<Option<SongNoteRow>, rusqlite::Error> {
        row_for(&self.conn, key)
    }

    pub fn comments(&self, key: &str) -> Result<Vec<SongNoteComment>, rusqlite::Error> {
        comments_for(&self.conn, key)
    }

    /// Songs with notes or tags, most recently changed first.
    pub fn recent(&self, limit: usize) -> Result<Vec<SongNoteRow>, rusqlite::Error> {
        let mut stmt = self.conn.prepare("SELECT key FROM songs ORDER BY updated_at DESC LIMIT ?1")?;
        let keys = stmt.query_map([limit as i64], |row| row.get::<_, String>(0))?;
        let mut rows = Vec::new();
        for key in keys {
            if let Some(row) = row_for(&self.conn, &key?)? {
                rows.push(row);
            }
        }
        Ok(rows)
    }

    pub fn count(&self) -> usize {
        self.conn.query_row("SELECT COUNT(*) FROM songs", [], |row| row.get::<_, i64>(0)).unwrap_or(0).max(0) as usize
    }

    pub fn tags(&self) -> Result<Vec<SongNoteTag>, rusqlite::Error> {
        let mut stmt = self.conn.prepare("SELECT key, name, order_index, created_at FROM tags ORDER BY order_index")?;
        let rows = stmt.query_map([], map_tag)?;
        rows.collect()
    }
}

fn map_tag(row: &rusqlite::Row<'_>) -> rusqlite::Result<SongNoteTag> {
    Ok(SongNoteTag { key: row.get(0)?, name: row.get(1)?, order: row.get(2)?, created_at: row.get(3)? })
}

fn map_comment(row: &rusqlite::Row<'_>) -> rusqlite::Result<SongNoteComment> {
    Ok(SongNoteComment {
        id: row.get(0)?,
        song_key: row.get(1)?,
        text: row.get(2)?,
        at: row.get(3)?,
        created_at: row.get(4)?,
        edited_at: row.get(5)?,
    })
}

fn comments_for(conn: &Connection, key: &str) -> Result<Vec<SongNoteComment>, rusqlite::Error> {
    let mut stmt =
        conn.prepare("SELECT id, song_key, text, at, created_at, edited_at FROM comments WHERE song_key = ?1 ORDER BY created_at, id")?;
    let rows = stmt.query_map([key], map_comment)?;
    rows.collect()
}

fn row_for(conn: &Connection, key: &str) -> Result<Option<SongNoteRow>, rusqlite::Error> {
    let base: Option<(String, usize, usize, Option<String>, i64)> = conn
        .query_row(
            "SELECT song_json, comment_count, timed_count, latest_comment_json, updated_at FROM songs WHERE key = ?1",
            [key],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get::<_, i64>(1)? as usize,
                    row.get::<_, i64>(2)? as usize,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let Some((song_json, comment_count, timed_count, latest_json, updated_at)) = base else { return Ok(None) };
    let song = serde_json::from_str(&song_json).unwrap_or_default();
    let latest_comment = latest_json.and_then(|json| serde_json::from_str(&json).ok());
    let mut tag_stmt = conn.prepare("SELECT tag_key FROM song_tags WHERE song_key = ?1 ORDER BY added_at, tag_key")?;
    let tags = tag_stmt.query_map([key], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    Ok(Some(SongNoteRow { key: key.to_owned(), song, tags, comment_count, timed_count, latest_comment, updated_at }))
}

fn refresh_row(conn: &Connection, key: &str, song: &Track, now: i64) -> Result<(), rusqlite::Error> {
    upsert_row(conn, key, Some(song), now)
}

fn refresh_row_keep_song(conn: &Connection, key: &str, now: i64) -> Result<(), rusqlite::Error> {
    upsert_row(conn, key, None, now)
}

/// Recomputes the denormalized song row; when neither comments nor tags remain the row disappears.
fn upsert_row(conn: &Connection, key: &str, song: Option<&Track>, now: i64) -> Result<(), rusqlite::Error> {
    let comments = comments_for(conn, key)?;
    let tag_count: i64 =
        conn.query_row("SELECT COUNT(*) FROM song_tags WHERE song_key = ?1", [key], |row| row.get(0))?;
    if comments.is_empty() && tag_count == 0 {
        conn.execute("DELETE FROM songs WHERE key = ?1", [key])?;
        return Ok(());
    }
    let existing = row_for(conn, key)?;
    let song = song.cloned().or(existing.map(|row| row.song)).unwrap_or_default();
    let timed_count = comments.iter().filter(|comment| comment.at.is_some()).count();
    let latest = comments
        .iter()
        .filter(|comment| !comment.text.is_empty())
        .chain(comments.iter())
        .max_by_key(|comment| comment.created_at)
        .cloned();
    conn.execute(
        "INSERT INTO songs (key, song_json, comment_count, timed_count, latest_comment_json, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(key) DO UPDATE SET song_json = ?2, comment_count = ?3, timed_count = ?4,
             latest_comment_json = ?5, updated_at = ?6",
        params![
            key,
            serde_json::to_string(&song).unwrap_or_else(|_| "{}".to_owned()),
            comments.len() as i64,
            timed_count as i64,
            latest.as_ref().and_then(|comment| serde_json::to_string(comment).ok()),
            now
        ],
    )?;
    Ok(())
}
