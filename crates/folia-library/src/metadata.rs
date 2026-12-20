// Local entity writes and song-metadata match persistence used by the library dialogs.

use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::{Library, LibraryError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityKind {
    Artist,
    Album,
}

impl EntityKind {
    fn column(self) -> &'static str {
        match self {
            Self::Artist => "artist",
            Self::Album => "album",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetadataName {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
}

/// The provider candidate stored on a local song (`onlineMetadata` upstream).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StoredOnlineMetadata {
    pub source: String,
    pub song_id: String,
    #[serde(default)]
    pub album_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub artists: Vec<MetadataName>,
    #[serde(default)]
    pub album: Option<MetadataName>,
    #[serde(default)]
    pub cover_url: Option<String>,
    pub match_mode: String,
    pub matched_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedMetadata {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
}

/// Sidecar state the canonical track row cannot represent: import snapshot, stored online
/// candidate, local-info pin and instrumental mark.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LocalSongMetadata {
    pub track_id: i64,
    pub imported: ImportedMetadata,
    pub online: Option<StoredOnlineMetadata>,
    pub title_origin: String,
    pub no_auto_match: bool,
    pub marked_pure_music: bool,
    pub use_online_cover: Option<bool>,
    /// 'online' | 'local' | 'embedded' when the user pinned a lyrics source; None = automatic
    /// priority order (upstream `lyricsSource`, absent unless chosen).
    pub lyrics_source: Option<String>,
    /// upstream `hasManualLyricSelection` — a hand-picked lyrics source the legacy-record
    /// refresh must not re-match away.
    pub has_manual_lyric_selection: bool,
    /// upstream `matchedIsPureMusic` — the stored online verdict.
    pub matched_is_pure_music: bool,
    pub matched_lyrics_source: Option<String>,
    pub matched_lyrics_provider_platform: Option<String>,
    pub matched_lyrics_song_id: Option<String>,
    /// upstream `lyricSearchMisses` — the search-stop record as JSON (shape of
    /// folia-core's local_lyric_search_stop).
    pub lyric_search_misses_json: Option<String>,
}

impl LocalSongMetadata {
    /// Upstream automatic matching skips both explicit "use imported metadata" pins and songs the
    /// listener marked as instrumental; the instrumental mark is a lyric verdict, not a search target.
    pub fn automatic_match_excluded(&self) -> bool {
        self.no_auto_match || self.marked_pure_music
    }
}

pub(crate) fn ensure_schema(conn: &rusqlite::Connection) -> Result<(), rusqlite::Error> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS local_song_metadata (
            track_id INTEGER PRIMARY KEY,
            imported_title TEXT NOT NULL,
            imported_artist TEXT,
            imported_album TEXT,
            online_json TEXT,
            title_origin TEXT NOT NULL DEFAULT 'import',
            no_auto_match INTEGER NOT NULL DEFAULT 0,
            marked_pure_music INTEGER NOT NULL DEFAULT 0,
            use_online_cover INTEGER
        );",
    )?;
    for (column, definition) in [
        ("lyrics_source", "TEXT"),
        ("has_manual_lyric_selection", "INTEGER NOT NULL DEFAULT 0"),
        ("matched_is_pure_music", "INTEGER NOT NULL DEFAULT 0"),
        ("matched_lyrics_source", "TEXT"),
        ("matched_lyrics_provider_platform", "TEXT"),
        ("matched_lyrics_song_id", "TEXT"),
        ("lyric_search_misses_json", "TEXT"),
    ] {
        let present: bool = conn
            .prepare("SELECT 1 FROM pragma_table_info('local_song_metadata') WHERE name = ?1")?
            .query_row([column], |_| Ok(true))
            .optional()?
            .unwrap_or(false);
        if !present {
            conn.execute_batch(&format!("ALTER TABLE local_song_metadata ADD COLUMN {column} {definition};"))?;
        }
    }
    Ok(())
}

pub(crate) fn backfill_imported(conn: &rusqlite::Connection) -> Result<(), rusqlite::Error> {
    conn.execute_batch(
        "INSERT OR IGNORE INTO local_song_metadata (track_id, imported_title, imported_artist, imported_album)
         SELECT id, title, artist, album FROM tracks;",
    )
}

pub(crate) fn forget_tracks(tx: &Transaction<'_>, ids: &[i64]) -> Result<(), rusqlite::Error> {
    let mut delete = tx.prepare("DELETE FROM local_song_metadata WHERE track_id = ?1")?;
    for id in ids {
        delete.execute([id])?;
    }
    Ok(())
}

fn read_metadata(row: &rusqlite::Row<'_>) -> rusqlite::Result<LocalSongMetadata> {
    let online_json: Option<String> = row.get(5)?;
    Ok(LocalSongMetadata {
        track_id: row.get(0)?,
        imported: ImportedMetadata { title: row.get(1)?, artist: row.get(2)?, album: row.get(3)? },
        title_origin: row.get(4)?,
        online: online_json.and_then(|json| serde_json::from_str(&json).ok()),
        no_auto_match: row.get::<_, i64>(6)? != 0,
        marked_pure_music: row.get::<_, i64>(7)? != 0,
        use_online_cover: row.get::<_, Option<i64>>(8)?.map(|value| value != 0),
        lyrics_source: row.get(9)?,
        has_manual_lyric_selection: row.get::<_, i64>(10)? != 0,
        matched_is_pure_music: row.get::<_, i64>(11)? != 0,
        matched_lyrics_source: row.get(12)?,
        matched_lyrics_provider_platform: row.get(13)?,
        matched_lyrics_song_id: row.get(14)?,
        lyric_search_misses_json: row.get(15)?,
    })
}

const METADATA_COLUMNS: &str = "SELECT track_id, imported_title, imported_artist, imported_album, title_origin,
    online_json, no_auto_match, marked_pure_music, use_online_cover, lyrics_source, has_manual_lyric_selection,
    matched_is_pure_music, matched_lyrics_source, matched_lyrics_provider_platform, matched_lyrics_song_id,
    lyric_search_misses_json FROM local_song_metadata";

impl Library {
    /// Moves exact text memberships to another display name. `None` means every member (rename or
    /// merge); a slice is the member selection used by split. Rust's index stores one display credit
    /// string per song, so exact text equality is the membership relation currently representable.
    pub fn move_entity_members(
        &mut self,
        kind: EntityKind,
        source: &str,
        target: &str,
        track_ids: Option<&[i64]>,
    ) -> Result<usize, LibraryError> {
        let column = kind.column();
        let changed = if let Some(ids) = track_ids {
            if ids.is_empty() {
                return Ok(0);
            }
            let marks = std::iter::repeat_n("?", ids.len()).collect::<Vec<_>>().join(",");
            let sql = format!("UPDATE tracks SET {column} = ?1 WHERE {column} = ?2 AND id IN ({marks})");
            let mut values: Vec<rusqlite::types::Value> = vec![target.to_owned().into(), source.to_owned().into()];
            values.extend(ids.iter().map(|id| rusqlite::types::Value::from(*id)));
            self.conn.prepare(&sql)?.execute(rusqlite::params_from_iter(values))?
        } else {
            self.conn
                .execute(&format!("UPDATE tracks SET {column} = ?1 WHERE {column} = ?2"), params![target, source])?
        };
        Ok(changed)
    }

    pub fn song_metadata(&self, track_id: i64) -> Result<Option<LocalSongMetadata>, LibraryError> {
        Ok(self
            .conn
            .query_row(&format!("{METADATA_COLUMNS} WHERE track_id = ?1"), [track_id], read_metadata)
            .optional()?)
    }

    pub fn song_metadata_many(
        &self,
        track_ids: &[i64],
    ) -> Result<std::collections::HashMap<i64, LocalSongMetadata>, LibraryError> {
        let mut out = std::collections::HashMap::new();
        for id in track_ids {
            if let Some(metadata) = self.song_metadata(*id)? {
                out.insert(*id, metadata);
            }
        }
        Ok(out)
    }

    fn ensure_imported_snapshot(&self, track_id: i64) -> Result<(), LibraryError> {
        self.conn.execute(
            "INSERT OR IGNORE INTO local_song_metadata
             (track_id, imported_title, imported_artist, imported_album, title_origin)
             SELECT id, title, artist, album, 'import' FROM tracks WHERE id = ?1",
            [track_id],
        )?;
        Ok(())
    }

    /// Stores the candidate and applies the independently selected metadata bundle and cover source.
    /// Title, artist and album move together exactly as upstream's metadata bundle switch.
    pub fn apply_online_metadata(
        &mut self,
        track_id: i64,
        online: &StoredOnlineMetadata,
        use_online_metadata: bool,
        use_online_cover: bool,
    ) -> Result<(), LibraryError> {
        self.ensure_imported_snapshot(track_id)?;
        let json = serde_json::to_string(online)?;
        self.conn.execute(
            "UPDATE local_song_metadata SET online_json = ?2, use_online_cover = ?3,
             no_auto_match = CASE WHEN ?4 OR ?5 THEN 0 ELSE no_auto_match END
             WHERE track_id = ?1",
            params![track_id, json, use_online_cover as i64, use_online_metadata, use_online_cover],
        )?;
        if use_online_metadata {
            let artist = online.artists.iter().map(|artist| artist.name.as_str()).collect::<Vec<_>>().join(", ");
            self.conn.execute(
                "UPDATE tracks SET title = ?2, artist = ?3, album = ?4 WHERE id = ?1",
                params![
                    track_id,
                    online.title,
                    (!artist.is_empty()).then_some(artist),
                    online.album.as_ref().map(|album| album.name.clone())
                ],
            )?;
            self.conn
                .execute("UPDATE local_song_metadata SET title_origin = 'online' WHERE track_id = ?1", [track_id])?;
        } else if let Some(metadata) = self.song_metadata(track_id)? {
            self.conn.execute(
                "UPDATE tracks SET title = ?2, artist = ?3, album = ?4 WHERE id = ?1",
                params![track_id, metadata.imported.title, metadata.imported.artist, metadata.imported.album],
            )?;
            self.conn
                .execute("UPDATE local_song_metadata SET title_origin = 'import' WHERE track_id = ?1", [track_id])?;
        }
        if use_online_cover {
            self.conn.execute("UPDATE tracks SET cover_url = ?2 WHERE id = ?1", params![track_id, online.cover_url])?;
        } else {
            self.conn.execute("UPDATE tracks SET cover_url = NULL WHERE id = ?1", [track_id])?;
        }
        Ok(())
    }

    /// Stores a strict automatic metadata match and fills only the switched-on,
    /// currently missing fields. Title/artist/album/cover are independent; the
    /// imported snapshot captured on first metadata write is left untouched so
    /// restoring to file metadata puts the scan's values back.
    pub fn apply_auto_matched_metadata(
        &mut self,
        track_id: i64,
        online: &StoredOnlineMetadata,
        fill_title: bool,
        fill_artists: bool,
        fill_album: bool,
        fill_cover: bool,
    ) -> Result<bool, LibraryError> {
        self.ensure_imported_snapshot(track_id)?;
        let Some(metadata) = self.song_metadata(track_id)? else { return Ok(false) };
        if metadata.no_auto_match || metadata.marked_pure_music {
            return Ok(false);
        }
        let mut candidate = online.clone();
        candidate.match_mode = "strict".to_owned();
        let mut changed = false;
        let artist_text = online.artists.iter().map(|artist| artist.name.as_str()).filter(|name| !name.trim().is_empty()).collect::<Vec<_>>().join(", ");
        if fill_title && !online.title.trim().is_empty() {
            self.conn.execute("UPDATE tracks SET title = ?2 WHERE id = ?1", params![track_id, online.title.trim()])?;
            self.conn.execute("UPDATE local_song_metadata SET title_origin = 'online' WHERE track_id = ?1", [track_id])?;
            changed = true;
        }
        if fill_artists && !artist_text.is_empty() {
            self.conn.execute("UPDATE tracks SET artist = ?2 WHERE id = ?1", params![track_id, artist_text])?;
            changed = true;
        }
        if fill_album
            && let Some(album) = online.album.as_ref().map(|album| album.name.trim()).filter(|name| !name.is_empty())
        {
            self.conn.execute("UPDATE tracks SET album = ?2 WHERE id = ?1", params![track_id, album])?;
            changed = true;
        }
        if fill_cover
            && let Some(url) = online.cover_url.as_deref().filter(|url| !url.trim().is_empty())
        {
            self.conn.execute("UPDATE tracks SET cover_url = ?2 WHERE id = ?1", params![track_id, url])?;
            self.conn.execute("UPDATE local_song_metadata SET use_online_cover = 1 WHERE track_id = ?1", [track_id])?;
            changed = true;
        }
        if changed {
            let json = serde_json::to_string(&candidate)?;
            self.conn.execute(
                "UPDATE local_song_metadata SET online_json = ?2 WHERE track_id = ?1",
                params![track_id, json],
            )?;
        }
        Ok(changed)
    }

    /// Restores every song whose metadata came from an automatic online match
    /// back to its imported file snapshot, forgetting strict/auto matches and
    /// dropping online covers. Hand-picked (`manual`) matches are left alone.
    pub fn restore_all_auto_matched_metadata(&mut self) -> Result<Vec<i64>, LibraryError> {
        let rows: Vec<(i64, String, Option<String>, Option<String>, Option<String>, String, Option<i64>)> = {
            let mut stmt = self.conn.prepare(
                "SELECT track_id, imported_title, imported_artist, imported_album, online_json,
                        title_origin, use_online_cover
                 FROM local_song_metadata",
            )?;
            let mapped = stmt.query_map([], |row| {
                Ok((
                    row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?,
                    row.get(5)?, row.get(6)?,
                ))
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };
        let mut changed_ids = Vec::new();
        for (track_id, imported_title, imported_artist, imported_album, online_json, title_origin, use_online_cover) in rows {
            let Some(online_json) = online_json else {
                let clear_cover = use_online_cover == Some(1);
                if title_origin != "online" && !clear_cover {
                    continue;
                }
                // Cover-only auto fills may not have stored metadata; fall through to restore.
                self.conn.execute(
                    "UPDATE tracks SET title = ?2, artist = ?3, album = ?4, cover_url = CASE WHEN ?5 THEN NULL ELSE cover_url END WHERE id = ?1",
                    params![track_id, imported_title, imported_artist, imported_album, clear_cover as i64],
                )?;
                self.conn.execute(
                    "UPDATE local_song_metadata SET title_origin = 'import', use_online_cover = 0 WHERE track_id = ?1",
                    [track_id],
                )?;
                changed_ids.push(track_id);
                continue;
            };
            let Ok(online) = serde_json::from_str::<StoredOnlineMetadata>(&online_json) else { continue };
            if online.match_mode == "manual" {
                continue;
            }
            let auto_matched = matches!(online.match_mode.as_str(), "strict" | "auto" | "legacy") || title_origin == "online";
            let clear_cover = use_online_cover == Some(1);
            if !auto_matched && !clear_cover {
                continue;
            }
            self.conn.execute(
                "UPDATE tracks SET title = ?2, artist = ?3, album = ?4, cover_url = CASE WHEN ?5 THEN NULL ELSE cover_url END WHERE id = ?1",
                params![track_id, imported_title, imported_artist, imported_album, clear_cover as i64],
            )?;
            self.conn.execute(
                "UPDATE local_song_metadata SET online_json = NULL, title_origin = 'import', use_online_cover = 0 WHERE track_id = ?1",
                [track_id],
            )?;
            changed_ids.push(track_id);
        }
        Ok(changed_ids)
    }

    /// Hand-edited title/artist/album: writes the canonical track row and pins the
    /// song away from automatic fills, keeping the imported snapshot for later restore.
    pub fn edit_local_song_metadata(
        &mut self,
        track_id: i64,
        title: &str,
        artist: Option<&str>,
        album: Option<&str>,
    ) -> Result<bool, LibraryError> {
        self.ensure_imported_snapshot(track_id)?;
        let changed = self.conn.execute(
            "UPDATE tracks SET title = ?2, artist = ?3, album = ?4 WHERE id = ?1",
            params![track_id, title, artist, album],
        )?;
        if changed > 0 {
            self.conn.execute(
                "UPDATE local_song_metadata SET title_origin = 'manual-match', no_auto_match = 1 WHERE track_id = ?1",
                [track_id],
            )?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// `dontUseOnlineMetadata`: restores the complete import snapshot and pins the song away from
    /// future automatic matching.
    pub fn restore_imported_metadata(&mut self, track_id: i64) -> Result<bool, LibraryError> {
        self.ensure_imported_snapshot(track_id)?;
        let Some(metadata) = self.song_metadata(track_id)? else { return Ok(false) };
        self.conn.execute(
            "UPDATE tracks SET title = ?2, artist = ?3, album = ?4, cover_url = NULL WHERE id = ?1",
            params![track_id, metadata.imported.title, metadata.imported.artist, metadata.imported.album],
        )?;
        self.conn.execute(
            "UPDATE local_song_metadata SET title_origin = 'import', no_auto_match = 1, use_online_cover = 0 WHERE track_id = ?1",
            [track_id],
        )?;
        Ok(true)
    }

    pub fn set_pure_music_mark(&mut self, track_id: i64, marked: bool) -> Result<(), LibraryError> {
        self.ensure_imported_snapshot(track_id)?;
        self.conn.execute(
            "UPDATE local_song_metadata SET marked_pure_music = ?2 WHERE track_id = ?1",
            params![track_id, marked as i64],
        )?;
        Ok(())
    }

    /// Applies a `MatchSelectionPatch` (folia-core's local_song_match_selection) — the write
    /// half of upstream `applyLocalSongMatchSelection`'s song patch. `PatchField::Clear` maps
    /// to upstream's present-but-undefined (column cleared), `Untouched` leaves the column.
    /// `matched_lyrics_json` is the lyrics document payload when the patch says it is written;
    /// the document itself is stored in the lyrics cache by the caller, only its provenance
    /// fields land here. The candidate-metadata write (`applyMatchedMetadata` /
    /// `restoreImportedMetadata`) stays in the existing host methods — upstream splits it the
    /// same way.
    pub fn apply_match_selection_patch(
        &mut self,
        track_id: i64,
        patch: &folia_core::local_song_match_selection::MatchSelectionPatch,
    ) -> Result<(), LibraryError> {
        use folia_core::local_song_match_selection::PatchField;
        self.ensure_imported_snapshot(track_id)?;
        // Every patch clears the search misses: the user's word restarts the count.
        let mut sets = vec!["lyric_search_misses_json = NULL".to_owned()];
        let mut values: Vec<rusqlite::types::Value> = Vec::new();
        let mut push_bool = |column: &str, field: PatchField<bool>, sets: &mut Vec<String>, values: &mut Vec<rusqlite::types::Value>| {
            match field {
                PatchField::Untouched => {}
                PatchField::Clear => sets.push(format!("{column} = 0")),
                PatchField::Set(v) => {
                    sets.push(format!("{column} = ?{}", values.len() + 2));
                    values.push((v as i64).into());
                }
            }
        };
        push_bool("no_auto_match", patch.no_auto_match, &mut sets, &mut values);
        push_bool("use_online_cover", patch.use_online_cover, &mut sets, &mut values);
        push_bool("matched_is_pure_music", patch.matched_is_pure_music, &mut sets, &mut values);
        push_bool("has_manual_lyric_selection", patch.has_manual_lyric_selection, &mut sets, &mut values);
        push_bool("marked_pure_music", patch.marked_pure_music, &mut sets, &mut values);
        let mut push_text = |column: &str, field: &PatchField<String>, sets: &mut Vec<String>, values: &mut Vec<rusqlite::types::Value>| {
            match field {
                PatchField::Untouched => {}
                PatchField::Clear => sets.push(format!("{column} = NULL")),
                PatchField::Set(v) => {
                    sets.push(format!("{column} = ?{}", values.len() + 2));
                    values.push(v.clone().into());
                }
            }
        };
        push_text("matched_lyrics_source", &patch.matched_lyrics_source, &mut sets, &mut values);
        push_text("matched_lyrics_provider_platform", &patch.matched_lyrics_provider_platform, &mut sets, &mut values);
        push_text("matched_lyrics_song_id", &patch.matched_lyrics_song_id, &mut sets, &mut values);
        push_text("lyrics_source", &patch.lyrics_source, &mut sets, &mut values);
        if patch.matched_lyrics_cleared {
            sets.push("matched_lyrics_song_id = NULL".into());
            sets.push("matched_lyrics_source = NULL".into());
            sets.push("matched_lyrics_provider_platform = NULL".into());
        }
        let sql = format!("UPDATE local_song_metadata SET {} WHERE track_id = ?1", sets.join(", "));
        let mut all: Vec<rusqlite::types::Value> = vec![track_id.into()];
        all.extend(values);
        self.conn.execute(&sql, rusqlite::params_from_iter(all))?;
        Ok(())
    }

    /// Records one automatic-search miss (upstream recordLocalSongLyricSearchMiss's write) or
    /// clears the record (`None` — forgetLocalSongLyricSearchMisses). The counting decision is
    /// folia-core's local_lyric_search_stop; this is only the durable write.
    pub fn write_lyric_search_misses(&mut self, track_id: i64, misses_json: Option<&str>) -> Result<(), LibraryError> {
        self.ensure_imported_snapshot(track_id)?;
        self.conn.execute(
            "UPDATE local_song_metadata SET lyric_search_misses_json = ?2 WHERE track_id = ?1",
            params![track_id, misses_json],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_library() -> (tempfile::TempDir, Library, i64) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Music");
        std::fs::create_dir_all(&root).unwrap();
        // Embed nothing; the filename gives a title/artist fallback and no album.
        std::fs::write(root.join("Artist - Song.mp3"), b"not-audio").unwrap();
        let mut library = Library::open(&temp.path().join("library.db")).unwrap();
        library.add_folder(&root).unwrap();
        library.scan().unwrap();
        let id = library.tracks().unwrap()[0].id;
        (temp, library, id)
    }

    fn candidate(match_mode: &str) -> StoredOnlineMetadata {
        StoredOnlineMetadata {
            source: "netease".to_owned(),
            song_id: "42".to_owned(),
            album_id: Some("7".to_owned()),
            title: "Online Title".to_owned(),
            artists: vec![MetadataName { id: Some("1".to_owned()), name: "Online Artist".to_owned() }],
            album: Some(MetadataName { id: Some("7".to_owned()), name: "Online Album".to_owned() }),
            cover_url: Some("https://example/cover.jpg".to_owned()),
            match_mode: match_mode.to_owned(),
            matched_at: 1,
        }
    }

    #[test]
    fn auto_match_fills_only_switched_fields_and_restore_returns_file_metadata() {
        let (_temp, mut library, id) = temp_library();
        let before = library.track(id).unwrap().unwrap();
        assert_eq!(before.title, "Song");
        assert_eq!(before.artist.as_deref(), Some("Artist"));
        assert!(before.album.is_none());
        // Artist already came from the file so it is not missing; title was
        // filename-derived and album is missing.
        let changed = library.apply_auto_matched_metadata(id, &candidate("auto"), true, false, true, true).unwrap();
        assert!(changed);
        let after = library.track(id).unwrap().unwrap();
        assert_eq!(after.title, "Online Title");
        assert_eq!(after.artist, before.artist, "switched-off artist is untouched");
        assert_eq!(after.album.as_deref(), Some("Online Album"));
        assert_eq!(after.cover_url.as_deref(), Some("https://example/cover.jpg"));
        let metadata = library.song_metadata(id).unwrap().unwrap();
        assert_eq!(metadata.title_origin, "online");
        assert_eq!(metadata.online.unwrap().match_mode, "strict");

        let restored = library.restore_all_auto_matched_metadata().unwrap();
        assert_eq!(restored, vec![id]);
        let back = library.track(id).unwrap().unwrap();
        assert_eq!(back.title, before.title);
        assert_eq!(back.artist, before.artist);
        assert_eq!(back.album, before.album);
        assert_eq!(back.cover_url, None);
        assert!(library.song_metadata(id).unwrap().unwrap().online.is_none());
    }

    #[test]
    fn restore_all_leaves_manual_matches_alone() {
        let (_temp, mut library, id) = temp_library();
        library.apply_online_metadata(id, &candidate("manual"), true, true).unwrap();
        let restored = library.restore_all_auto_matched_metadata().unwrap();
        assert!(restored.is_empty());
        assert_eq!(library.track(id).unwrap().unwrap().title, "Online Title");
        assert_eq!(library.song_metadata(id).unwrap().unwrap().online.unwrap().match_mode, "manual");
    }

    #[test]
    fn manual_metadata_edit_pins_against_auto_fill_and_keeps_import_snapshot() {
        let (_temp, mut library, id) = temp_library();
        let before = library.track(id).unwrap().unwrap();
        assert!(library.edit_local_song_metadata(id, "Edited", Some("Edited Artist"), Some("Edited Album")).unwrap());
        let after = library.track(id).unwrap().unwrap();
        assert_eq!(after.title, "Edited");
        assert_eq!(after.artist.as_deref(), Some("Edited Artist"));
        assert_eq!(after.album.as_deref(), Some("Edited Album"));
        assert!(!library.apply_auto_matched_metadata(id, &candidate("auto"), true, true, true, true).unwrap());
        // Restoring to file metadata still puts the scan values back.
        assert!(library.restore_imported_metadata(id).unwrap());
        let back = library.track(id).unwrap().unwrap();
        assert_eq!(back.title, before.title);
        assert_eq!(back.artist, before.artist);
        assert_eq!(back.album, before.album);
    }
}
