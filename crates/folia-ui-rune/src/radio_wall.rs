//! Pure radio-wall card layout math, ported from upstream
//! `src/components/app/lattice/radio/radioWallModel.ts`.

use std::collections::{HashMap, HashSet};

use crate::lattice::{LatticeTile, LatticeTileKind, Section};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioCardRole {
    Played,
    Now,
    Upcoming,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RadioCard {
    pub key: String,
    pub tile: LatticeTile,
    pub role: RadioCardRole,
    pub offset: i32,
}

pub const RADIO_PLAYED_CARDS: usize = 2;
pub const RADIO_UPCOMING_CARDS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioPrefer {
    Played,
    Upcoming,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RadioCardsOptions {
    pub played: usize,
    pub upcoming: usize,
    pub wrap: bool,
    pub prefer: RadioPrefer,
}

impl Default for RadioCardsOptions {
    fn default() -> Self {
        Self { played: RADIO_PLAYED_CARDS, upcoming: RADIO_UPCOMING_CARDS, wrap: false, prefer: RadioPrefer::Upcoming }
    }
}

/// `buildRadioCards` — pick the played/now/upcoming row out of the queue
/// tiles, with optional list-wrap at both ends.
pub fn build_radio_cards(tiles: &[LatticeTile], options: RadioCardsOptions) -> Vec<RadioCard> {
    let songs: Vec<&LatticeTile> = tiles.iter().filter(|tile| tile.kind == LatticeTileKind::Song).collect();
    let current_index = songs.iter().position(|tile| tile.section == Section::Now);
    let anchor = current_index.map(|index| index as isize).unwrap_or(-1);
    let mut used: HashSet<usize> = HashSet::new();
    if let Some(index) = current_index {
        used.insert(index);
    }

    let mut upcoming_indices: Vec<usize> = Vec::new();
    let take_upcoming = |upcoming_indices: &mut Vec<usize>, used: &mut HashSet<usize>| {
        for step in 1..=songs.len() {
            if upcoming_indices.len() >= options.upcoming {
                break;
            }
            let raw = anchor + step as isize;
            if raw >= songs.len() as isize && !(options.wrap && anchor >= 0) {
                break;
            }
            if songs.is_empty() {
                break;
            }
            let index = (raw as usize) % songs.len();
            if used.contains(&index) {
                break;
            }
            upcoming_indices.push(index);
            used.insert(index);
        }
    };
    let mut played_indices: Vec<usize> = Vec::new();
    let take_played = |played_indices: &mut Vec<usize>, used: &mut HashSet<usize>| {
        for step in 1..=songs.len() {
            if played_indices.len() >= options.played {
                break;
            }
            let raw = anchor - step as isize;
            if raw < 0 && !(options.wrap && anchor >= 0) {
                break;
            }
            if songs.is_empty() {
                break;
            }
            let index = ((raw + songs.len() as isize) as usize) % songs.len();
            if used.contains(&index) {
                break;
            }
            played_indices.insert(0, index);
            used.insert(index);
        }
    };

    if options.prefer == RadioPrefer::Played {
        take_played(&mut played_indices, &mut used);
        take_upcoming(&mut upcoming_indices, &mut used);
    } else {
        take_upcoming(&mut upcoming_indices, &mut used);
        take_played(&mut played_indices, &mut used);
    }

    let played_len = played_indices.len() as i32;
    let mut cards = Vec::new();
    for (position, index) in played_indices.into_iter().enumerate() {
        let tile = songs[index];
        cards.push(RadioCard {
            key: tile.id.clone(),
            tile: tile.clone(),
            role: RadioCardRole::Played,
            offset: position as i32 - played_len,
        });
    }
    if let Some(index) = current_index {
        let tile = songs[index];
        cards.push(RadioCard { key: tile.id.clone(), tile: tile.clone(), role: RadioCardRole::Now, offset: 0 });
    }
    for (position, index) in upcoming_indices.into_iter().enumerate() {
        let tile = songs[index];
        cards.push(RadioCard {
            key: tile.id.clone(),
            tile: tile.clone(),
            role: RadioCardRole::Upcoming,
            offset: position as i32 + 1,
        });
    }
    cards
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadioRowPlacement {
    pub anchor: i32,
    pub positions: HashMap<String, i32>,
}

/// `placeRadioRow` — keep cards already on the rail at their old positions
/// and infer the row anchor from the playing card when possible.
pub fn place_radio_row(cards: &[RadioCard], previous: Option<&RadioRowPlacement>) -> RadioRowPlacement {
    let reference = previous.and_then(|placement| {
        cards
            .iter()
            .find(|card| card.role == RadioCardRole::Now && placement.positions.contains_key(&card.key))
            .or_else(|| cards.iter().find(|card| placement.positions.contains_key(&card.key)))
            .map(|card| (card, placement))
    });
    let anchor = if let Some((card, placement)) = reference {
        placement.positions.get(&card.key).copied().unwrap_or(0) - card.offset
    } else {
        previous.map(|placement| placement.anchor).unwrap_or(0)
    };
    RadioRowPlacement {
        anchor,
        positions: cards.iter().map(|card| (card.key.clone(), anchor + card.offset)).collect(),
    }
}

fn text_units(text: &str) -> f64 {
    text.chars()
        .map(|char| {
            let wide = ('\u{2e80}'..='\u{9fff}').contains(&char)
                || ('\u{ac00}'..='\u{d7af}').contains(&char)
                || ('\u{f900}'..='\u{faff}').contains(&char)
                || ('\u{ff00}'..='\u{ffef}').contains(&char);
            if wide { 1.0 } else { 0.55 }
        })
        .sum()
}

/// `radioRedactionWidths` — title/artist redaction bar widths as percentages.
pub fn radio_redaction_widths(title: &str, artist: &str) -> (i32, i32) {
    (
        (12.0 + text_units(title) * 6.5).clamp(24.0, 72.0).round() as i32,
        (8.0 + text_units(artist) * 4.0).clamp(14.0, 46.0).round() as i32,
    )
}

const BROWSE_REACH: i32 = 3;

/// `radioBrowseRange` — furthest browse offsets available in the queue.
pub fn radio_browse_range(tiles: &[LatticeTile], wrap: bool) -> (i32, i32) {
    let right = build_radio_cards(tiles, RadioCardsOptions { played: 0, upcoming: usize::MAX, wrap, prefer: RadioPrefer::Upcoming });
    let left = build_radio_cards(tiles, RadioCardsOptions { played: usize::MAX, upcoming: 0, wrap, prefer: RadioPrefer::Played });
    (left.first().map(|card| card.offset).unwrap_or(0).min(0), right.last().map(|card| card.offset).unwrap_or(0).max(0))
}

/// `buildRadioBrowseCards` — the normal row plus whichever side browsing
/// reaches, including wrapped lap keys (`id@lap`) beyond one full circuit.
pub fn build_radio_browse_cards(tiles: &[LatticeTile], from: i32, to: i32, wrap: bool) -> Vec<RadioCard> {
    let played = if from < 0 { RADIO_PLAYED_CARDS.max((BROWSE_REACH - from) as usize) } else { RADIO_PLAYED_CARDS };
    let upcoming = if to > 0 { RADIO_UPCOMING_CARDS.max((BROWSE_REACH + to) as usize) } else { RADIO_UPCOMING_CARDS };
    let row = build_radio_cards(tiles, RadioCardsOptions { wrap, ..RadioCardsOptions::default() });
    let Some(now) = row.iter().find(|card| card.role == RadioCardRole::Now) else {
        return build_radio_cards(tiles, RadioCardsOptions { played, upcoming, wrap, prefer: RadioPrefer::Upcoming });
    };
    if !wrap {
        return build_radio_cards(tiles, RadioCardsOptions { played, upcoming, wrap, prefer: RadioPrefer::Upcoming });
    }

    let songs: Vec<&LatticeTile> = tiles.iter().filter(|tile| tile.kind == LatticeTileKind::Song).collect();
    if songs.is_empty() {
        return Vec::new();
    }
    let count = songs.len() as i32;
    let Some(current) = songs.iter().position(|tile| tile.id == now.tile.id).map(|index| index as i32) else {
        return Vec::new();
    };
    let low = row.first().map(|card| card.offset).unwrap_or(0);
    let high = row.last().map(|card| card.offset).unwrap_or(0);
    let first = if from < 0 { low.min(-(played as i32)) } else { low };
    let last = if to > 0 { high.max(upcoming as i32) } else { high };
    let first_of_lap = high - count + 1;
    let by_offset: HashMap<i32, &RadioCard> = row.iter().map(|card| (card.offset, card)).collect();
    let mut cards = Vec::new();
    for offset in first..=last {
        if let Some(kept) = by_offset.get(&offset) {
            cards.push((*kept).clone());
            continue;
        }
        let index = (current + offset).rem_euclid(count) as usize;
        let tile = songs[index];
        let lap = (offset - first_of_lap).div_euclid(count);
        let home = offset - lap * count;
        cards.push(RadioCard {
            key: if lap == 0 { tile.id.clone() } else { format!("{}@{}", tile.id, lap) },
            tile: tile.clone(),
            role: if offset > 0 || home > 0 { RadioCardRole::Upcoming } else { RadioCardRole::Played },
            offset,
        });
    }
    cards
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadioRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub rotate: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadioMetrics {
    pub now_size: f64,
    pub card_size: f64,
    pub gap: f64,
    pub center_x: f64,
    pub center_y: f64,
    pub width: f64,
    pub radius: f64,
    pub side_drop: f64,
}

pub const RADIO_COMPACT_WIDTH: f64 = 640.0;
pub const RADIO_CARD_TAPER: f64 = 0.9;
pub const RADIO_CARD_TILT_DEG: f64 = 1.6;
pub const RADIO_CENTER_HEIGHT: f64 = 0.55;

/// `resolveRadioMetrics` — derive card sizes and arc metrics from the
/// container size.
pub fn resolve_radio_metrics(width: f64, height: f64) -> RadioMetrics {
    let compact = width < RADIO_COMPACT_WIDTH;
    let now_size = if compact { (width - 48.0).min(height * 0.62) } else { (height * 0.56).min(width * 0.46).min(760.0) }
        .round()
        .max(160.0);
    let card_size = (now_size * if compact { 0.4 } else { 0.58 }).round().max(88.0);
    let gap = if compact { 12.0 } else { (now_size * 0.06).clamp(16.0, 36.0).round() };
    let radius = (width * if compact { 1.6 } else { 1.5 }).max(900.0);
    let side_drop = (now_size * 0.12).round();
    RadioMetrics { now_size, card_size, gap, center_x: width / 2.0, center_y: height * RADIO_CENTER_HEIGHT, width, radius, side_drop }
}

fn side_card_size(steps: u32, metrics: RadioMetrics) -> f64 {
    (metrics.card_size * RADIO_CARD_TAPER.powi(steps.saturating_sub(1) as i32)).round().max(56.0)
}

fn slot_rect(offset: i32, metrics: RadioMetrics) -> RadioRect {
    if offset == 0 {
        return RadioRect {
            x: metrics.center_x - metrics.now_size / 2.0,
            y: metrics.center_y - metrics.now_size / 2.0,
            width: metrics.now_size,
            height: metrics.now_size,
            rotate: 0.0,
        };
    }
    let steps = offset.unsigned_abs();
    let sign = offset.signum() as f64;
    let mut along = 0.0;
    let mut size = 0.0;
    for step in 1..=steps {
        let next = side_card_size(step, metrics);
        along += size / 2.0 + metrics.gap + next / 2.0;
        size = next;
    }
    let angle = along / metrics.radius;
    let card_center_x = metrics.center_x + sign * (metrics.now_size / 2.0 + metrics.radius * libm::sin(angle));
    let card_center_y = metrics.center_y + metrics.radius * (1.0 - libm::cos(angle)) + metrics.side_drop;
    RadioRect {
        x: card_center_x - size / 2.0,
        y: card_center_y - size / 2.0,
        width: size,
        height: size,
        rotate: sign * steps as f64 * RADIO_CARD_TILT_DEG,
    }
}

const MAX_SLOT: f64 = 6.0;

/// `radioCardRect` — interpolated card rectangle on the continuous rail.
pub fn radio_card_rect(offset: f64, metrics: RadioMetrics) -> RadioRect {
    let clamped = offset.clamp(-MAX_SLOT, MAX_SLOT);
    let low = clamped.floor();
    let t = clamped - low;
    let from = slot_rect(low as i32, metrics);
    if t == 0.0 {
        return from;
    }
    let to = slot_rect(low as i32 + 1, metrics);
    let mix = |a: f64, b: f64| a + (b - a) * t;
    RadioRect {
        x: mix(from.x, to.x),
        y: mix(from.y, to.y),
        width: mix(from.width, to.width),
        height: mix(from.height, to.height),
        rotate: mix(from.rotate, to.rotate),
    }
}

pub fn radio_step_px(metrics: RadioMetrics) -> f64 {
    metrics.now_size / 2.0 + metrics.gap + metrics.card_size / 2.0
}

pub fn radio_wave_center(metrics: RadioMetrics) -> (f64, f64) {
    (metrics.center_x, metrics.center_y + metrics.radius + metrics.side_drop)
}

pub const RADIO_STATION_TICK_PX: f64 = 14.0;

fn card_bottom(rect: RadioRect) -> (f64, f64, f64, f64) {
    let theta = rect.rotate * std::f64::consts::PI / 180.0;
    let down_x = -libm::sin(theta);
    let down_y = libm::cos(theta);
    (
        rect.x + rect.width / 2.0 + down_x * rect.height / 2.0,
        rect.y + rect.height / 2.0 + down_y * rect.height / 2.0,
        down_x,
        down_y,
    )
}

/// `radioStationRadius` — the station band radius, 14px below the first
/// side card's rotated bottom edge.
fn js_hypot(x: f64, y: f64) -> f64 {
    let x = x.abs();
    let y = y.abs();
    let scale = x.max(y);
    if scale == 0.0 {
        return 0.0;
    }
    let x = x / scale;
    let y = y / scale;
    scale * (x * x + y * y).sqrt()
}

pub fn radio_station_radius(metrics: RadioMetrics) -> f64 {
    let center = radio_wave_center(metrics);
    let bottom = card_bottom(slot_rect(1, metrics));
    js_hypot(bottom.0 - center.0, bottom.1 - center.1) - RADIO_STATION_TICK_PX
}

/// `radioStationDrop` — length of the tick from a card bottom to the
/// station band along the card's own rotated down direction.
pub fn radio_station_drop(rect: RadioRect, metrics: RadioMetrics) -> f64 {
    let center = radio_wave_center(metrics);
    let radius = radio_station_radius(metrics);
    let (x, y, down_x, down_y) = card_bottom(rect);
    let px = x - center.0;
    let py = y - center.1;
    let b = down_x * px + down_y * py;
    let c = px * px + py * py - radius * radius;
    if c <= 0.0 {
        return 0.0;
    }
    let disc = b * b - c;
    if disc < 0.0 {
        return 0.0;
    }
    (-b - disc.sqrt()).max(0.0)
}

pub const RADIO_WAVE_TURN_DEG: f64 = 3.0;
const UPPER_RING_TOPS: [f64; 3] = [0.2, 0.45, 0.7];

pub fn radio_upper_rings(metrics: RadioMetrics) -> Vec<f64> {
    let center = radio_wave_center(metrics);
    let card_top = metrics.center_y - metrics.now_size / 2.0;
    UPPER_RING_TOPS.iter().map(|top| center.1 - card_top * top).collect()
}

/// `radioCardInView` — horizontal visibility with half a small card of
/// margin on both sides.
pub fn radio_card_in_view(rect: RadioRect, metrics: RadioMetrics) -> bool {
    let margin = metrics.card_size / 2.0;
    rect.x + rect.width > -margin && rect.x < metrics.width + margin
}
