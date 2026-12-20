//! Sort comparators for the collection track list — ported from Electron
//! `src/utils/localSongSorting.ts` constant-for-constant.
//!
//! ## Evidence (Electron truth)
//!
//! - `naturalCollator = Intl.Collator(undefined, { numeric: true, sensitivity: 'base' })`
//!   — numeric-aware, case/diacritic-insensitive natural ordering.
//! - `compareLocalSongsByFileName`: fileName, tiebreak filePath.
//! - `compareLocalSongsByLastModified`: ms diff, tiebreak the fileName order.
//! - `compareLocalSongsByAlbumTrack`:
//!   - numbered-before-unnumbered, and unnumbered sink to the bottom in BOTH
//!     directions (the partition is direction-invariant — only the order
//!     inside each partition flips with `desc`);
//!   - inside numbered tracks: album-group name (entity id tiebreak), then
//!     disc `?? 1`, then track `?? 0`, then fileName order;
//!   - inside unnumbered: plain fileName order.
//! - `desc` negates the intra-partition result, never the partition itself.

use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortField {
    FileName,
    FileLastModified,
    AlbumTrack,
}

impl Default for SortField {
    fn default() -> Self {
        // Electron `compareLocalFolderSongs` defaults `field` to 'fileName'.
        Self::FileName
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    Asc,
    Desc,
}

impl Default for SortDirection {
    fn default() -> Self {
        Self::Asc
    }
}

impl SortDirection {
    pub fn flipped(self) -> Self {
        match self {
            Self::Asc => Self::Desc,
            Self::Desc => Self::Asc,
        }
    }
}

/// One sortable row — the fields Electron's comparators read. The album
/// group is `(entity id, display name)`: identity vs ordering, exactly like
/// Electron's `LocalAlbumGroupKey`.
#[derive(Debug, Clone)]
pub struct SortableTrack {
    pub file_name: String,
    pub file_path: String,
    pub file_last_modified: Option<i64>,
    pub disc_number: Option<u32>,
    pub track_number: Option<u32>,
    pub album_name: Option<String>,
    pub album_entity: Option<String>,
}

impl SortableTrack {
    pub fn named(file_name: &str) -> Self {
        Self {
            file_name: file_name.to_owned(),
            file_path: file_name.to_owned(),
            file_last_modified: None,
            disc_number: None,
            track_number: None,
            album_name: None,
            album_entity: None,
        }
    }
}

pub use folia_core::natural::natural_compare;

fn compare_file_name(left: &SortableTrack, right: &SortableTrack) -> Ordering {
    natural_compare(&left.file_name, &right.file_name)
        .then_with(|| natural_compare(&left.file_path, &right.file_path))
}

fn compare_last_modified(left: &SortableTrack, right: &SortableTrack) -> Ordering {
    // Electron: `(left.fileLastModified ?? 0) - (right.fileLastModified ?? 0)`.
    left.file_last_modified
        .unwrap_or(0)
        .cmp(&right.file_last_modified.unwrap_or(0))
        .then_with(|| compare_file_name(left, right))
}

fn compare_track_position(left: &SortableTrack, right: &SortableTrack) -> Ordering {
    // Electron: disc `?? 1`, track `?? 0`.
    left.disc_number
        .unwrap_or(1)
        .cmp(&right.disc_number.unwrap_or(1))
        .then_with(|| left.track_number.unwrap_or(0).cmp(&right.track_number.unwrap_or(0)))
}

fn compare_album_group(left: &SortableTrack, right: &SortableTrack) -> Ordering {
    natural_compare(
        left.album_name.as_deref().unwrap_or(""),
        right.album_name.as_deref().unwrap_or(""),
    )
    .then_with(|| {
        natural_compare(
            left.album_entity.as_deref().unwrap_or(""),
            right.album_entity.as_deref().unwrap_or(""),
        )
    })
}

fn compare_album_track(
    left: &SortableTrack,
    right: &SortableTrack,
    direction: SortDirection,
) -> Ordering {
    // Direction-invariant partition: numbered before unnumbered in BOTH
    // directions (Electron returns before ever applying the desc sign).
    let left_numbered = left.track_number.is_some();
    let right_numbered = right.track_number.is_some();
    if left_numbered != right_numbered {
        return if left_numbered {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    if !left_numbered {
        let unnumbered = compare_file_name(left, right);
        return if direction == SortDirection::Desc {
            unnumbered.reverse()
        } else {
            unnumbered
        };
    }
    // Presence-of-album partition — also direction-invariant in Electron
    // (the `? -1 : 1` runs before the desc sign applies to `result`).
    let left_has_album = left.album_name.as_deref().is_some_and(|n| !n.is_empty());
    let right_has_album = right.album_name.as_deref().is_some_and(|n| !n.is_empty());
    if left_has_album != right_has_album {
        return if left_has_album {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    let result = compare_album_group(left, right)
        .then_with(|| compare_track_position(left, right))
        .then_with(|| compare_file_name(left, right));
    if direction == SortDirection::Desc {
        result.reverse()
    } else {
        result
    }
}

/// Electron `compareLocalFolderSongs`.
pub fn compare_tracks(
    left: &SortableTrack,
    right: &SortableTrack,
    field: SortField,
    direction: SortDirection,
) -> Ordering {
    if field == SortField::AlbumTrack {
        return compare_album_track(left, right, direction);
    }
    let result = if field == SortField::FileLastModified {
        compare_last_modified(left, right)
    } else {
        compare_file_name(left, right)
    };
    if direction == SortDirection::Desc {
        result.reverse()
    } else {
        result
    }
}

/// Sort in place, stably — Electron's Array.prototype.sort is stable since
/// ES2019, so equal rows keep library order in both implementations.
pub fn sort_tracks(tracks: &mut [SortableTrack], field: SortField, direction: SortDirection) {
    tracks.sort_by(|a, b| compare_tracks(a, b, field, direction));
}
