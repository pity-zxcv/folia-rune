//! The album wall (`bravaisAlbumWall`): cover identity, Mosaic/Shards/Plain
//! assignment, shard spots and the duotone/dot-screen treatment.
//!
//! This is a verbatim port of production `folia-ui/src/album_wall.rs` (itself
//! a port of the Electron `bravais` wall), lifted off iced types: pixel
//! outputs are raw RGBA vectors instead of iced `Handle`, rectangles are the
//! crate's own [`Rect`]/[`Dim`]. Every constant and branch is unchanged, so
//! the numeric behaviour is bit-identical to production — the tests pin that.

use rune::Color;

/// `SHARD_ZOOM`: a shard zooms its cover 2–3.5× past the tile's longer side.
pub const SHARD_ZOOM: (f32, f32) = (2.0, 3.5);
/// `SPOT_COUNT`: at most six detail windows per cover.
pub const SPOT_COUNT: usize = 6;
/// `FALLBACK_SPOTS`: the spots a flat picture falls back to.
pub const FALLBACK_SPOTS: [(f32, f32); 5] = [(0.5, 0.5), (0.35, 0.4), (0.65, 0.6), (0.4, 0.65), (0.6, 0.35)];
/// `.bravais-tile-art[data-bravais-art="shard"]::after`: black dots at 24%,
/// 1.1px, every 6px; baked once into a tile this many pixels square.
pub const DOTS_SIDE: u32 = 240;

/// Width/height pair (production `iced::Size`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dim {
    pub width: f32,
    pub height: f32,
}

impl Dim {
    pub fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// Positioned rectangle (production `iced::Rectangle`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub use crate::cover_url::cover_identity;

/// `assignAlbumCoverArt`: how each song of the album is drawn.
#[derive(Debug, Clone, PartialEq)]
pub enum Assignment {
    /// Every song shares one cover (or none): that cover laid across each block.
    Mosaic(String),
    /// Some songs have their own cover: each first appearance whole, the rest
    /// shards of their cover (or the album's).
    Shards(Vec<Option<String>>),
    Plain,
}

/// Production `assign` takes `&[Track]`; the logic only reads
/// `track.cover_url`, so the port takes the cover urls directly — same
/// branches, same order dependence.
pub fn assign(track_covers: &[Option<String>], album: Option<&str>) -> Assignment {
    let album_id = album.map(cover_identity).filter(|id| !id.is_empty());
    let mut covers: Vec<String> = track_covers.iter().flatten().map(|url| cover_identity(url)).collect();
    covers.sort();
    covers.dedup();
    let single = covers.is_empty() || (covers.len() == 1 && album_id.as_ref().is_none_or(|id| covers.contains(id)));
    if single {
        let url = album.map(str::to_owned).or_else(|| track_covers.iter().find_map(|cover| cover.clone()));
        return url.map_or(Assignment::Plain, Assignment::Mosaic);
    }
    let mut seen = std::collections::HashSet::new();
    Assignment::Shards(
        track_covers
            .iter()
            .map(|cover| match cover.as_deref() {
                None => album.map(str::to_owned),
                Some(url) if seen.insert(cover_identity(url)) => None,
                Some(url) => Some(url.to_owned()),
            })
            .collect(),
    )
}

/// `findCoverSpots`: the windows of a square picture with the most edge
/// detail, at least a window apart.
pub fn find_spots(rgba: &[u8], side: usize) -> Vec<(f32, f32)> {
    if side < 3 || rgba.len() < side * side * 4 {
        return FALLBACK_SPOTS.to_vec();
    }
    let lum: Vec<f32> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .take(side * side)
        .map(|p| 0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]))
        .collect();
    let mut energy = vec![0.0f32; side * side];
    for y in 1..side - 1 {
        for x in 1..side - 1 {
            let i = y * side + x;
            energy[i] = (lum[i + 1] - lum[i - 1]).abs() + (lum[i + side] - lum[i - side]).abs();
        }
    }
    let window = ((side as f32 / 5.0).round() as usize).max(4);
    let step = ((window as f32 / 2.0).round() as usize).max(2);
    let mut candidates = Vec::new();
    let mut top = 0;
    while top + window <= side {
        let mut left = 0;
        while left + window <= side {
            let score: f32 = (top..top + window)
                .flat_map(|y| (left..left + window).map(move |x| (x, y)))
                .map(|(x, y)| energy[y * side + x])
                .sum();
            candidates.push((
                (left as f32 + window as f32 / 2.0) / side as f32,
                (top as f32 + window as f32 / 2.0) / side as f32,
                score,
            ));
            left += step;
        }
        top += step;
    }
    candidates.sort_by(|a, b| b.2.total_cmp(&a.2));
    if candidates.first().is_none_or(|first| first.2 <= 0.0) {
        return FALLBACK_SPOTS.to_vec();
    }
    let gap = window as f32 / side as f32;
    let mut spots: Vec<(f32, f32)> = Vec::new();
    for (x, y, score) in candidates {
        if score <= 0.0 {
            break;
        }
        if spots.iter().any(|spot| (spot.0 - x).abs().max((spot.1 - y).abs()) < gap) {
            continue;
        }
        spots.push((x, y));
        if spots.len() >= SPOT_COUNT {
            break;
        }
    }
    spots
}

/// `mosaicPlacement`: the square cover centred on its block, as large as the
/// block's longer side.
pub fn mosaic_square(column: i64, row: i64, block: Dim, pitch: Dim) -> Rect {
    let side = block.width.max(block.height);
    Rect {
        x: column as f32 * pitch.width + (block.width - side) / 2.0,
        y: row as f32 * pitch.height + (block.height - side) / 2.0,
        width: side,
        height: side,
    }
}

/// `poster::seeded` verbatim — the mulberry32-class hash stream every
/// deterministic placement in production seeds from.
pub fn seeded(seed: &str) -> impl FnMut() -> f64 {
    let mut state =
        seed.encode_utf16().fold(2_166_136_261u32, |hash, unit| (hash ^ u32::from(unit)).wrapping_mul(16_777_619));
    move || {
        state = state.wrapping_add(0x6d2b_79f5);
        let mut value = state;
        value = (value ^ (value >> 15)).wrapping_mul(value | 1);
        value ^= value.wrapping_add((value ^ (value >> 7)).wrapping_mul(value | 61));
        f64::from(value ^ (value >> 14)) / 4_294_967_296.0
    }
}

/// `shardPlacement`: a spot picked by the song's key, the cover zoomed 2–3.5
/// times its tile's longer side with the spot in the tile's middle, never
/// past the cover's edge. Offsets are relative to the tile.
pub fn shard_placement(spots: &[(f32, f32)], seed: &str, tile: Dim) -> Rect {
    let key = format!("shard:{seed}");
    let mut random = seeded(&key);
    let list: &[(f32, f32)] = if spots.is_empty() { &FALLBACK_SPOTS } else { spots };
    let spot = list[((random() * list.len() as f64) as usize) % list.len()];
    let size = tile.width.max(tile.height) * (SHARD_ZOOM.0 + (SHARD_ZOOM.1 - SHARD_ZOOM.0) * random() as f32);
    let clamp = |value: f32, extent: f32| value.max(extent - size).min(0.0);
    Rect {
        x: clamp(tile.width / 2.0 - spot.0 * size, tile.width),
        y: clamp(tile.height / 2.0 - spot.1 * size, tile.height),
        width: size,
        height: size,
    }
}

/// The shard's duotone (`filter: grayscale(1) contrast(2.2) brightness(1.3)`
/// multiplied onto the accent, then lightened by the block). Production bakes
/// it into the picture once because iced draws no blend modes; rune could
/// blend, but the bake stays verbatim so pixels match production exactly.
pub fn duotone(rgba: &[u8], accent: Color, block: Color) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for p in rgba.as_chunks::<4>().0 {
        let gray = (0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])) / 255.0;
        let shaped = (((gray - 0.5) * 2.2 + 0.5).clamp(0.0, 1.0) * 1.3).min(1.0);
        let channel = |a: f32, b: f32| ((a * shaped).max(b) * 255.0).round() as u8;
        out.extend_from_slice(&[channel(accent.r, block.r), channel(accent.g, block.g), channel(accent.b, block.b), 255]);
    }
    out
}

/// The dot screen laid over shards as raw RGBA pixels, `DOTS_SIDE` square:
/// `radial-gradient(rgb(0 0 0 / 24%) 1.1px, transparent 1.5px)` every 6px,
/// from each cell's middle. Upload once into a texture/atlas entry.
pub fn dots_pixels() -> Vec<u8> {
    let side = DOTS_SIDE as usize;
    let mut pixels = vec![0u8; side * side * 4];
    for y in 0..side {
        for x in 0..side {
            let (dx, dy) = ((x % 6) as f32 + 0.5 - 3.0, (y % 6) as f32 + 0.5 - 3.0);
            let reach = (dx * dx + dy * dy).sqrt();
            let alpha = if reach <= 1.1 {
                0.24
            } else if reach >= 1.5 {
                0.0
            } else {
                0.24 * (1.5 - reach) / 0.4
            };
            pixels[(y * side + x) * 4 + 3] = (alpha * 255.0).round() as u8;
        }
    }
    pixels
}
