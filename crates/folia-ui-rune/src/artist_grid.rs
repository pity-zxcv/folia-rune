//! Pure artist-detail grid rules from Electron
//! `library/suites/grid/artist/ArtistGridView.tsx` and
//! `library/suites/grid/shared/gridCardLayout.ts`.
//!
//! Fixture-pinned by `tests/artistGridFixture.json`, captured through upstream
//! vitest. The coordinate order is part of the semantic surface: popular songs
//! pack the upper half (`z <= -1`), albums the lower half (`z >= 1`), and the
//! avatar/biography cards stay at indices 0/1 around the origin.

pub const ARTIST_GRID_STATE_STORAGE_PREFIX: &str = "folia_artist_grid_state:v2:";
pub const COMES_UP_FOR_MS: u64 = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ArtistCubeCoord {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ArtistGridCoord {
    pub index: usize,
    pub cube: ArtistCubeCoord,
    pub base_x: f64,
    pub base_y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArtistGridCardBox {
    pub card_width: f64,
    pub card_height: f64,
    pub spacing_x: f64,
    pub spacing_y: f64,
    pub max_distance: f64,
    pub lod_start: f64,
    pub lod_end: f64,
    pub avatar_size: f64,
    pub bio_width: f64,
    pub bio_height: f64,
}

impl ArtistGridCardBox {
    /// Upstream `squareGridCardBox`: square at constant card area, then scale
    /// each axis' spacing by that axis' own size change.
    pub fn squared(self) -> Self {
        let (card_width, card_height, spacing_x, spacing_y) =
            square_grid_card_box_values(self.card_width, self.card_height, self.spacing_x, self.spacing_y);
        Self { card_width, card_height, spacing_x, spacing_y, ..self }
    }
}

/// Shared upstream `squareGridCardBox` arithmetic for any grid card box.
pub fn square_grid_card_box_values(
    card_width: f64,
    card_height: f64,
    spacing_x: f64,
    spacing_y: f64,
) -> (f64, f64, f64, f64) {
    let side = (card_width * card_height).sqrt().round();
    (side, side, (spacing_x * (side / card_width)).round(), (spacing_y * (side / card_height)).round())
}

/// Upstream `artistGridStateStorageKey`.
pub fn artist_grid_state_storage_key(session_key: &str) -> String {
    format!("{ARTIST_GRID_STATE_STORAGE_PREFIX}{session_key}")
}

/// Upstream `resolveArtistGridCardBox`: the artist wall's breakpoint table.
pub fn resolve_artist_grid_card_box(width: f64) -> ArtistGridCardBox {
    if width < 768.0 {
        ArtistGridCardBox {
            card_width: 180.0,
            card_height: 280.0,
            spacing_x: 205.0,
            spacing_y: 270.0,
            max_distance: 420.0,
            lod_start: 280.0,
            lod_end: 320.0,
            avatar_size: 200.0,
            bio_width: 360.0,
            bio_height: 200.0,
        }
    } else if width < 1440.0 {
        ArtistGridCardBox {
            card_width: 220.0,
            card_height: 330.0,
            spacing_x: 250.0,
            spacing_y: 320.0,
            max_distance: 500.0,
            lod_start: 340.0,
            lod_end: 385.0,
            avatar_size: 280.0,
            bio_width: 480.0,
            bio_height: 260.0,
        }
    } else if width < 2000.0 {
        ArtistGridCardBox {
            card_width: 250.0,
            card_height: 375.0,
            spacing_x: 285.0,
            spacing_y: 365.0,
            max_distance: 580.0,
            lod_start: 400.0,
            lod_end: 450.0,
            avatar_size: 320.0,
            bio_width: 540.0,
            bio_height: 280.0,
        }
    } else {
        ArtistGridCardBox {
            card_width: 280.0,
            card_height: 420.0,
            spacing_x: 320.0,
            spacing_y: 410.0,
            max_distance: 660.0,
            lod_start: 450.0,
            lod_end: 510.0,
            avatar_size: 360.0,
            bio_width: 600.0,
            bio_height: 300.0,
        }
    }
}

/// Upstream `buildArtistGridCoords` verbatim. Candidate ordering is stable:
/// equal-distance hexes retain scan order exactly as modern ECMAScript's
/// stable `Array.prototype.sort` does.
pub fn build_artist_grid_coords(
    song_count: usize,
    album_count: usize,
    spacing_x: f64,
    spacing_y: f64,
) -> Vec<ArtistGridCoord> {
    let mut coords = Vec::with_capacity(2 + song_count + album_count);

    coords.push(ArtistGridCoord {
        index: 0,
        cube: ArtistCubeCoord { x: -1, y: 1, z: 0 },
        base_x: -spacing_x * 0.95,
        base_y: 0.0,
    });
    coords.push(ArtistGridCoord {
        index: 1,
        cube: ArtistCubeCoord { x: 0, y: 0, z: 0 },
        base_x: spacing_x * 0.65,
        base_y: 0.0,
    });

    let mut upper_candidates = Vec::new();
    for z in (-10..=-1).rev() {
        for x in -20..=20 {
            let y = -x - z;
            let base_x = x as f64 * spacing_x + (z as f64 * spacing_x) / 2.0;
            let base_y = z as f64 * spacing_y;
            upper_candidates.push((ArtistCubeCoord { x, y, z }, base_x, base_y, base_x * base_x + base_y * base_y));
        }
    }
    upper_candidates.sort_by(|a, b| a.3.total_cmp(&b.3));

    for i in 0..song_count {
        let (cube, base_x, base_y, _) = upper_candidates[i];
        coords.push(ArtistGridCoord { index: 2 + i, cube, base_x, base_y });
    }

    let mut lower_candidates = Vec::new();
    let max_z = 10.max((album_count as i32 / 2) + 5);
    for z in 1..=max_z {
        for x in -20..=20 {
            let y = -x - z;
            let base_x = x as f64 * spacing_x + (z as f64 * spacing_x) / 2.0;
            let base_y = z as f64 * spacing_y;
            lower_candidates.push((ArtistCubeCoord { x, y, z }, base_x, base_y, base_x * base_x + base_y * base_y));
        }
    }
    lower_candidates.sort_by(|a, b| a.3.total_cmp(&b.3));

    let start_index = 2 + song_count;
    for i in 0..album_count {
        let (cube, base_x, base_y, _) = lower_candidates[i];
        coords.push(ArtistGridCoord { index: start_index + i, cube, base_x, base_y });
    }

    coords
}

use serde_json::Value;

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64().is_some_and(|number| number != 0.0 && !number.is_nan()),
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

fn string_or_empty(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Null) | None => String::new(),
        Some(value) => folia_core::js_string(Some(value)),
    }
}

/// The grid item kinds in the upstream mapping order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtistGridItemKind {
    Avatar,
    Bio,
    Song,
    Album,
}

/// The suite's `GridItem` after the upstream `useMemo` mappings. Raw song /
/// collection JSON stays attached because activation and entry keys inspect
/// the provider-shaped object upstream passes through.
#[derive(Debug, Clone, PartialEq)]
pub struct ArtistGridItem {
    pub kind: ArtistGridItemKind,
    pub id: Value,
    pub name: String,
    pub cover_url: Option<String>,
    pub subtitle: Option<String>,
    pub description: Option<String>,
    pub raw_track: Option<Value>,
    pub raw_track_index: Option<usize>,
    pub raw_collection: Option<Value>,
}

impl ArtistGridItem {
    fn cover_url(value: Option<&Value>) -> Option<String> {
        value.and_then(Value::as_str).filter(|url| !url.is_empty()).map(str::to_owned)
    }
}

/// Upstream `gridItemEntryKey`: tracks win before collections; avatar and
/// biography deliberately have no browsing-session entry key.
pub fn artist_grid_item_entry_key(item: Option<&ArtistGridItem>) -> Option<String> {
    let item = item?;
    if let Some(track) = item.raw_track.as_ref() {
        return Some(crate::artist_surface::artist_song_entry_key(track));
    }
    if let Some(collection) = item.raw_collection.as_ref() {
        return Some(crate::artist_surface::artist_album_entry_key(collection));
    }
    None
}

/// The album description's year. JavaScript reads `new Date(ms).getFullYear()`
/// in the user's local timezone; chrono `Local` is the same clock on the host.
pub fn artist_album_year_description(published_at: Option<f64>) -> String {
    let Some(ms) = published_at else { return String::new() };
    if ms == 0.0 || ms.is_nan() {
        return String::new();
    }
    if !ms.is_finite() {
        return "NaN".to_owned();
    }
    use chrono::{Datelike, TimeZone};
    chrono::Local
        .timestamp_millis_opt(ms as i64)
        .single()
        .map(|date| date.year().to_string())
        .unwrap_or_else(|| "NaN".to_owned())
}

/// Upstream `albumGridItems` mapping: link hint through `artistAlbumLink`,
/// cover through `artistAlbumCoverUrl`, description the local year.
pub fn build_artist_album_grid_items(filtered_albums: &[Value], collection: &Value) -> Vec<ArtistGridItem> {
    filtered_albums
        .iter()
        .map(|album| {
            let raw_collection = crate::artist_surface::artist_album_link(album, collection);
            ArtistGridItem {
                kind: ArtistGridItemKind::Album,
                id: album.get("id").cloned().unwrap_or(Value::Null),
                name: string_or_empty(album.get("name")),
                cover_url: crate::artist_surface::artist_album_cover_url(album),
                subtitle: None,
                description: Some(artist_album_year_description(album.get("publishedAt").and_then(Value::as_f64))),
                raw_track: None,
                raw_track_index: None,
                raw_collection: Some(raw_collection),
            }
        })
        .collect()
}

fn song_artists_joined(song: &Value) -> String {
    let Some(artists) = song.get("artists").and_then(Value::as_array) else { return String::new() };
    artists
        .iter()
        .map(|artist| match artist.get("name") {
            Some(Value::String(name)) => name.clone(),
            Some(Value::Null) | None => String::new(),
            Some(value) => folia_core::js_string(Some(value)),
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Upstream `gridItems` construction verbatim, with cover resolution injected
/// because Electron calls the provider-boundary `getSongCoverUrl` service.
/// Ordering is semantic: avatar 0, biography 1, top songs, then albums.
pub fn build_artist_grid_items(
    artist_info: Option<&Value>,
    loading: bool,
    top_songs: &[Value],
    album_grid_items: &[ArtistGridItem],
    mut resolve_song_cover_url: impl FnMut(&Value) -> Option<String>,
) -> Vec<ArtistGridItem> {
    if artist_info.is_none() && !loading {
        return Vec::new();
    }

    let mut items = Vec::with_capacity(2 + top_songs.len() + album_grid_items.len());
    items.push(ArtistGridItem {
        kind: ArtistGridItemKind::Avatar,
        id: Value::String("__artist_avatar__".to_owned()),
        name: String::new(),
        cover_url: artist_info.and_then(|info| ArtistGridItem::cover_url(info.get("coverUrl"))),
        subtitle: None,
        description: None,
        raw_track: None,
        raw_track_index: None,
        raw_collection: None,
    });
    let Some(artist_info) = artist_info else { return items };

    let subtitle = artist_info
        .get("aliases")
        .and_then(Value::as_array)
        .and_then(|aliases| aliases.first())
        .filter(|alias| truthy(Some(alias)))
        .map(|alias| string_or_empty(Some(alias)))
        .unwrap_or_default();
    items.push(ArtistGridItem {
        kind: ArtistGridItemKind::Bio,
        id: Value::String("__artist_bio__".to_owned()),
        name: string_or_empty(artist_info.get("name")),
        cover_url: ArtistGridItem::cover_url(artist_info.get("coverUrl")),
        description: artist_info.get("description").and_then(Value::as_str).map(str::to_owned),
        subtitle: Some(subtitle),
        raw_track: None,
        raw_track_index: None,
        raw_collection: None,
    });

    for (index, song) in top_songs.iter().enumerate() {
        items.push(ArtistGridItem {
            kind: ArtistGridItemKind::Song,
            id: song.get("id").cloned().unwrap_or(Value::Null),
            name: string_or_empty(song.get("name")),
            cover_url: resolve_song_cover_url(song),
            subtitle: Some((index + 1).to_string()),
            description: Some(song_artists_joined(song)),
            raw_track: Some(song.clone()),
            raw_track_index: Some(index),
            raw_collection: None,
        });
    }

    items.extend(album_grid_items.iter().cloned());
    items
}

/// The artist grid's own persisted camera/focus record. Missing fields take
/// upstream's defaults: focus on the biography card (index 1), camera NaN.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StoredArtistGridNavigationState {
    pub focused_index: f64,
    pub drag_x: f64,
    pub drag_y: f64,
}

impl Default for StoredArtistGridNavigationState {
    fn default() -> Self {
        Self { focused_index: 1.0, drag_x: f64::NAN, drag_y: f64::NAN }
    }
}

/// Upstream `readStoredArtistGridState` without touching storage itself.
pub fn parse_stored_artist_grid_state(raw: Option<&str>) -> Option<StoredArtistGridNavigationState> {
    let raw = raw?;
    let value: Value = serde_json::from_str(raw).ok()?;
    let object = value.as_object()?;
    let number = |key: &str| object.get(key).and_then(Value::as_f64).filter(|value| value.is_finite());
    Some(StoredArtistGridNavigationState {
        focused_index: number("focusedIndex").unwrap_or(1.0),
        drag_x: object.get("dragX").and_then(Value::as_f64).unwrap_or(f64::NAN),
        drag_y: object.get("dragY").and_then(Value::as_f64).unwrap_or(f64::NAN),
    })
}

/// The target fixed once at mount: semantic session key plus the grid's own
/// layout record.
#[derive(Debug, Clone, PartialEq)]
pub struct ArtistGridRestoreTarget {
    pub entry_key: Option<String>,
    pub stored: Option<StoredArtistGridNavigationState>,
}

pub fn resolve_artist_grid_restore_target(
    stored: Option<StoredArtistGridNavigationState>,
    session_entry_key: Option<&str>,
) -> Option<ArtistGridRestoreTarget> {
    if stored.is_none() && session_entry_key.is_none() {
        return None;
    }
    Some(ArtistGridRestoreTarget { entry_key: session_entry_key.map(str::to_owned), stored })
}

/// Upstream `cameraAtOpen`: finite stored camera wins; otherwise the
/// biography coordinate is centred for the first paint.
pub fn initial_artist_camera(stored: Option<StoredArtistGridNavigationState>, spacing_x: f64, spacing_y: f64) -> (f64, f64) {
    if let Some(stored) = stored {
        if stored.drag_x.is_finite() && stored.drag_y.is_finite() {
            return (stored.drag_x, stored.drag_y);
        }
    }
    let coords = build_artist_grid_coords(0, 0, spacing_x, spacing_y);
    (-coords[1].base_x, -coords[1].base_y)
}

/// The applied restore result upstream writes into focus state, camera and
/// wheel target in one effect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArtistGridRestoreResolution {
    pub restored_index: usize,
    pub camera_x: f64,
    pub camera_y: f64,
    pub keeps_stored_camera: bool,
}

/// Upstream artist restore effect. The caller applies it only when artist
/// info exists, the pending target exists, and coordinates are non-empty.
pub fn resolve_artist_grid_restore(
    target: &ArtistGridRestoreTarget,
    items: &[ArtistGridItem],
    coords: &[ArtistGridCoord],
) -> Option<ArtistGridRestoreResolution> {
    if items.is_empty() || coords.is_empty() {
        return None;
    }
    let entry_index = target.entry_key.as_deref().and_then(|entry_key| {
        items.iter().position(|item| artist_grid_item_entry_key(Some(item)).as_deref() == Some(entry_key))
    });
    let stored_index = target.stored.map(|stored| stored.focused_index).unwrap_or(1.0);
    let chosen = entry_index.map(|index| index as f64).unwrap_or(stored_index);
    let restored_index = chosen.max(0.0).min(items.len().saturating_sub(1) as f64) as usize;
    let stored = target.stored;
    let keeps_stored_camera = stored.is_some_and(|stored| stored.focused_index == restored_index as f64);
    let coord = coords.get(restored_index)?;
    let camera_x = if keeps_stored_camera && stored.is_some_and(|stored| stored.drag_x.is_finite()) {
        stored.map(|stored| stored.drag_x).unwrap_or(-coord.base_x)
    } else {
        -coord.base_x
    };
    let camera_y = if keeps_stored_camera && stored.is_some_and(|stored| stored.drag_y.is_finite()) {
        stored.map(|stored| stored.drag_y).unwrap_or(-coord.base_y)
    } else {
        -coord.base_y
    };
    Some(ArtistGridRestoreResolution { restored_index, camera_x, camera_y, keeps_stored_camera })
}

/// Upstream `persistNavigationState`'s clamped index.
pub fn artist_grid_persisted_index(index: isize, item_count: usize) -> usize {
    index.clamp(0, item_count.saturating_sub(1) as isize) as usize
}

/// Serialize the grid-owned layout record in upstream key order/shape.
pub fn stored_artist_grid_state_json(focused_index: usize, drag_x: f64, drag_y: f64) -> String {
    serde_json::json!({
        "focusedIndex": focused_index,
        "dragX": drag_x,
        "dragY": drag_y,
    })
    .to_string()
}
