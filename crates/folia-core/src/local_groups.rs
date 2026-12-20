//! Port of upstream `library/core/home/localHomeModel.ts` — the local-library
//! grouping that builds the home surface's folder/album/artist collections.
//!
//! Scope note: upstream has two paths — the legacy raw-tag grouping and the
//! entity-catalog grouping (merged/split albums and artists maintained in the
//! catalog). The port has no catalog subsystem (it exists to support online
//! metadata matching, which is out of scope), so this module implements the
//! legacy path verbatim. The catalog path's *visible extras* that are not
//! catalog-specific — the virtual `album-__unknown__` / `artist-__unknown__`
//! buckets — only exist upstream when a catalog is present; on the legacy
//! path the unknown album/artist groups arise naturally from the tag
//! fallback, so there is nothing extra to port.

use std::collections::BTreeMap;

/// One song as the grouping reads it — a projection of the library track.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupableSong {
    pub id: String,
    /// `folderName` upstream — the containing folder display name.
    pub folder_name: Option<String>,
    /// `importedMetadata.albumName` upstream.
    pub album_name: Option<String>,
    /// `importedMetadata.artistNames` upstream — already split.
    pub artist_names: Vec<String>,
    /// `addedAt` upstream — ms epoch; drives the automatic group cover pick.
    pub added_at: i64,
    /// Whether the embedded/local cover asset resolves (cover art exists).
    pub has_cover: bool,
    /// Disc/track for in-album ordering.
    pub disc_number: Option<u32>,
    pub track_number: Option<u32>,
    /// `title` upstream — `getSongName` prefers it over the file name.
    pub title: Option<String>,
    pub file_name: String,
    pub file_path: String,
}

/// A local collection card as upstream `LocalLibraryGroup` shapes it.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalGroup {
    pub kind: LocalGroupKind,
    pub name: String,
    /// Song ids in the group, sorted per the group's ordering rules.
    pub song_ids: Vec<String>,
    /// The automatic cover pick: the newest song that has cover art
    /// (`getLocalCoverUrl` — most recently added first, first with a cover).
    pub cover_song_id: Option<String>,
    pub id: String,
    pub is_virtual: bool,
    pub track_count: usize,
    pub description: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalGroupKind {
    Folder,
    Album,
    Artist,
}

pub const LOCAL_ALL_SONGS_ID: &str = "folder-__all-songs__";

/// `localMusic.unknownAlbum` / `localMusic.unknownArtist` — the caller passes
/// the localized strings; grouping itself is locale-free.
pub struct LocalGroupLabels {
    pub all_songs: String,
    pub unknown_album: String,
    pub unknown_artist: String,
    pub folder: String,
    pub albums: String,
    pub artists: String,
}

use crate::natural::natural_compare;
use std::cmp::Ordering;

/// `compareLocalSongsByFileName` — natural compare of fileName, then filePath.
pub fn compare_by_file_name(left: &GroupableSong, right: &GroupableSong) -> Ordering {
    natural_compare(&left.file_name, &right.file_name).then_with(|| natural_compare(&left.file_path, &right.file_path))
}

/// `getSongName` — the trimmed title when present, else the file name.
pub fn song_name(song: &GroupableSong) -> &str {
    match &song.title {
        Some(title) if !title.trim().is_empty() => title.trim(),
        _ => &song.file_name,
    }
}

/// `compareTrackPosition` — disc (defaulting 1), then track (defaulting 0).
fn compare_track_position(left: &GroupableSong, right: &GroupableSong) -> Ordering {
    left.disc_number
        .unwrap_or(1)
        .cmp(&right.disc_number.unwrap_or(1))
        .then_with(|| left.track_number.unwrap_or(0).cmp(&right.track_number.unwrap_or(0)))
}

/// `compareLocalAlbumSongs` verbatim: numbered-before-unnumbered, position
/// inside the numbered tier, then the song name and file name as tiebreaks.
pub fn compare_album_songs(left: &GroupableSong, right: &GroupableSong) -> Ordering {
    match (left.track_number.is_some(), right.track_number.is_some()) {
        (true, false) => return Ordering::Less,
        (false, true) => return Ordering::Greater,
        (true, true) => {
            let position = compare_track_position(left, right);
            if position != Ordering::Equal {
                return position;
            }
        }
        (false, false) => {}
    }
    natural_compare(song_name(left), song_name(right)).then_with(|| compare_by_file_name(left, right))
}

fn sort_album_songs(songs: &[GroupableSong]) -> Vec<String> {
    let mut keyed: Vec<&GroupableSong> = songs.iter().collect();
    keyed.sort_by(|a, b| compare_album_songs(a, b));
    keyed.into_iter().map(|song| song.id.clone()).collect()
}

/// `getLocalCoverUrl`: sort by addedAt descending, first song with a cover.
fn cover_pick(songs: &[GroupableSong]) -> Option<String> {
    let mut sorted: Vec<&GroupableSong> = songs.iter().collect();
    sorted.sort_by_key(|song| -song.added_at);
    sorted.iter().find(|song| song.has_cover).map(|song| song.id.clone())
}

fn album_display_name(song: &GroupableSong, unknown: &str) -> String {
    song.album_name.clone().filter(|name| !name.is_empty()).unwrap_or_else(|| unknown.to_string())
}

fn artist_display_name(song: &GroupableSong, unknown: &str) -> String {
    if song.artist_names.is_empty() { unknown.to_string() } else { song.artist_names.join(", ") }
}

/// `buildLocalHomeGroups` legacy path — folders (virtual all-songs card
/// first), albums keyed by display name, artists keyed by the joined artist
/// credit. All three lists sort by `localeCompare` of the display name —
/// approximated with a case-insensitive byte ordering plus a stable exact
/// tiebreak (documented approximation: full ICU collation is not available
/// in the port; CJK names order identically under both for the common case).
pub fn build_local_home_groups(
    songs: &[GroupableSong],
    labels: &LocalGroupLabels,
) -> (Vec<LocalGroup>, Vec<LocalGroup>, Vec<LocalGroup>) {
    let mut folders: BTreeMap<String, Vec<GroupableSong>> = BTreeMap::new();
    let mut albums: BTreeMap<String, Vec<GroupableSong>> = BTreeMap::new();
    let mut artists: BTreeMap<String, Vec<GroupableSong>> = BTreeMap::new();

    for song in songs {
        if let Some(folder) = &song.folder_name {
            folders.entry(folder.clone()).or_default().push(song.clone());
        }
        let album_key = album_display_name(song, &labels.unknown_album);
        albums.entry(album_key).or_default().push(song.clone());
        let artist_key = artist_display_name(song, &labels.unknown_artist);
        artists.entry(artist_key).or_default().push(song.clone());
    }

    // Upstream sorts group names with plain `localeCompare` — NO numeric
    // collation (fixture-verified: "Album 10" sorts before "Album 2"). The
    // port approximates ICU root order with a case-folded byte compare and
    // the original as tiebreak; digit runs therefore compare character by
    // character exactly as upstream does.
    let locale_sort = |list: &mut Vec<LocalGroup>| {
        list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.name.cmp(&b.name)));
    };

    let mut folder_list: Vec<LocalGroup> = folders
        .iter()
        .map(|(name, group_songs)| LocalGroup {
            kind: LocalGroupKind::Folder,
            name: name.clone(),
            // Folder ordering defaults upstream to fileName asc — the ids
            // carry the input order here; the detail surface re-sorts with
            // the full comparator (sortlist), so grouping keeps the natural
            // file-name order for parity with the default view.
            song_ids: {
                let mut keyed: Vec<&GroupableSong> = group_songs.iter().collect();
                keyed.sort_by(|a, b| compare_by_file_name(a, b));
                keyed.into_iter().map(|song| song.id.clone()).collect()
            },
            cover_song_id: cover_pick(group_songs),
            id: format!("folder-{name}"),
            is_virtual: false,
            track_count: group_songs.len(),
            description: labels.folder.clone(),
        })
        .collect();
    locale_sort(&mut folder_list);

    if !songs.is_empty() {
        folder_list.insert(
            0,
            LocalGroup {
                kind: LocalGroupKind::Folder,
                name: labels.all_songs.clone(),
                song_ids: {
                    let mut keyed: Vec<&GroupableSong> = songs.iter().collect();
                    keyed.sort_by(|a, b| compare_by_file_name(a, b));
                    keyed.into_iter().map(|song| song.id.clone()).collect()
                },
                cover_song_id: cover_pick(songs),
                id: LOCAL_ALL_SONGS_ID.to_string(),
                is_virtual: true,
                track_count: songs.len(),
                description: labels.folder.clone(),
            },
        );
    }

    let mut album_list: Vec<LocalGroup> = albums
        .iter()
        .map(|(key, group_songs)| {
            let first = &group_songs[0];
            LocalGroup {
                kind: LocalGroupKind::Album,
                name: key.clone(),
                song_ids: sort_album_songs(group_songs),
                cover_song_id: cover_pick(group_songs),
                id: format!("album-{key}"),
                is_virtual: false,
                track_count: group_songs.len(),
                description: artist_display_name(first, &labels.unknown_artist),
            }
        })
        .collect();
    locale_sort(&mut album_list);

    let mut artist_list: Vec<LocalGroup> = artists
        .iter()
        .map(|(name, group_songs)| LocalGroup {
            kind: LocalGroupKind::Artist,
            name: name.clone(),
            // Upstream artist groups keep the songs unsorted (insertion
            // order) — the detail surface applies its own ordering.
            song_ids: group_songs.iter().map(|song| song.id.clone()).collect(),
            cover_song_id: cover_pick(group_songs),
            id: format!("artist-{name}"),
            is_virtual: false,
            track_count: group_songs.len(),
            description: labels.artists.clone(),
        })
        .collect();
    locale_sort(&mut artist_list);

    (folder_list, album_list, artist_list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels() -> LocalGroupLabels {
        LocalGroupLabels {
            all_songs: "All Songs".into(),
            unknown_album: "Unknown Album".into(),
            unknown_artist: "Unknown Artist".into(),
            folder: "Folder".into(),
            albums: "Albums".into(),
            artists: "Artists".into(),
        }
    }

    fn song(id: &str, folder: Option<&str>, album: Option<&str>, artists: &[&str]) -> GroupableSong {
        GroupableSong {
            id: id.into(),
            folder_name: folder.map(str::to_string),
            album_name: album.map(str::to_string),
            artist_names: artists.iter().map(|name| name.to_string()).collect(),
            added_at: 0,
            has_cover: false,
            disc_number: None,
            track_number: None,
            title: None,
            file_name: format!("{id}.flac"),
            file_path: format!("/music/{id}.flac"),
        }
    }

    #[test]
    fn virtual_all_songs_card_leads_folders() {
        let songs = vec![song("a", Some("Music"), Some("X"), &["A"]), song("b", Some("Music"), Some("X"), &["A"])];
        let (folders, _, _) = build_local_home_groups(&songs, &labels());
        assert_eq!(folders[0].id, LOCAL_ALL_SONGS_ID);
        assert!(folders[0].is_virtual);
        assert_eq!(folders[0].track_count, 2);
        assert_eq!(folders.len(), 2);
        assert_eq!(folders[1].name, "Music");
    }

    #[test]
    fn album_key_falls_back_to_unknown() {
        let songs = vec![song("a", None, None, &[]), song("b", None, Some("Real"), &[])];
        let (_, albums, artists) = build_local_home_groups(&songs, &labels());
        assert!(albums.iter().any(|group| group.name == "Unknown Album"));
        assert!(albums.iter().any(|group| group.name == "Real"));
        assert!(artists.iter().any(|group| group.name == "Unknown Artist"));
    }

    #[test]
    fn album_description_is_first_song_artist_credit() {
        let mut s1 = song("a", None, Some("X"), &["One", "Two"]);
        s1.file_name = "a.flac".into();
        let (_, albums, _) = build_local_home_groups(&[s1], &labels());
        assert_eq!(albums[0].description, "One, Two");
    }

    #[test]
    fn cover_pick_prefers_newest_with_cover() {
        let mut old = song("old", None, Some("X"), &[]);
        old.added_at = 100;
        old.has_cover = true;
        let mut new_no_cover = song("new", None, Some("X"), &[]);
        new_no_cover.added_at = 200;
        new_no_cover.has_cover = false;
        let (_, albums, _) = build_local_home_groups(&[new_no_cover, old], &labels());
        assert_eq!(albums[0].cover_song_id.as_deref(), Some("old"));
    }

    #[test]
    fn album_songs_order_by_disc_track() {
        let mut t2 = song("t2", None, Some("X"), &[]);
        t2.track_number = Some(2);
        let mut t1 = song("t1", None, Some("X"), &[]);
        t1.track_number = Some(1);
        let mut t10_d2 = song("t10d2", None, Some("X"), &[]);
        t10_d2.disc_number = Some(2);
        t10_d2.track_number = Some(1);
        let (_, albums, _) = build_local_home_groups(&[t10_d2, t2, t1], &labels());
        assert_eq!(albums[0].song_ids, vec!["t1", "t2", "t10d2"]);
    }

    #[test]
    fn groups_sort_by_name() {
        let songs = vec![song("a", Some("Zeta"), Some("X"), &[]), song("b", Some("alpha"), Some("X"), &[])];
        let (folders, _, _) = build_local_home_groups(&songs, &labels());
        // after the virtual card: alpha before Zeta (case-insensitive).
        assert_eq!(folders[1].name, "alpha");
        assert_eq!(folders[2].name, "Zeta");
    }
}
