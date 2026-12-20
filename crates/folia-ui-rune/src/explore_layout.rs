//! Explore-wall lot layout, ported from upstream
//! `src/components/app/lattice/exploreLayout.ts` together with its pure
//! `lotTables.ts` / `lotSeats.ts` dependencies.

use std::collections::HashMap;

use crate::lattice_wall::{Bounds, Instance, MAX_RENDERED_INSTANCES, Metrics, Rect, Slot, overlaps};

pub const LOT_COLS: i32 = 12;
pub const LOT_ROWS: i32 = 8;
pub const LOT_CAPACITY: usize = 13;

type Seat = (i32, i32, i32, i32);

const HEADING_STRIP: Seat = (0, 0, 6, 2);
const LEFT_SQUARE: Seat = (0, 2, 6, 6);
const RIGHT_SQUARE: Seat = (6, 0, 6, 6);
const RIGHT_STRIP: Seat = (6, 6, 6, 2);
const HEADING_HALF: Seat = (0, 0, 6, 8);

const RIGHT_HALF_SEATS: [&[Seat]; 3] = [
    &[],
    &[(6, 0, 6, 8)],
    &[(6, 0, 6, 4), (6, 4, 6, 4)],
];

const SQUARE_SEATS: [&[Seat]; 10] = [
    &[],
    &[(0, 0, 6, 6)],
    &[(0, 0, 6, 3), (0, 3, 6, 3)],
    &[(0, 0, 6, 4), (0, 4, 3, 2), (3, 4, 3, 2)],
    &[(0, 0, 4, 4), (4, 0, 2, 4), (0, 4, 4, 2), (4, 4, 2, 2)],
    &[(0, 0, 4, 4), (4, 0, 2, 2), (4, 2, 2, 2), (0, 4, 4, 2), (4, 4, 2, 2)],
    &[(0, 0, 4, 4), (4, 0, 2, 2), (4, 2, 2, 2), (0, 4, 2, 2), (2, 4, 2, 2), (4, 4, 2, 2)],
    &[(0, 0, 3, 2), (3, 0, 3, 2), (0, 2, 3, 2), (3, 2, 3, 2), (0, 4, 2, 2), (2, 4, 2, 2), (4, 4, 2, 2)],
    &[
        (0, 0, 3, 2),
        (3, 0, 3, 2),
        (0, 2, 2, 2),
        (2, 2, 2, 2),
        (4, 2, 2, 2),
        (0, 4, 2, 2),
        (2, 4, 2, 2),
        (4, 4, 2, 2),
    ],
    &[
        (0, 0, 2, 2),
        (2, 0, 2, 2),
        (4, 0, 2, 2),
        (0, 2, 2, 2),
        (2, 2, 2, 2),
        (4, 2, 2, 2),
        (0, 4, 2, 2),
        (2, 4, 2, 2),
        (4, 4, 2, 2),
    ],
];

const STRIP_SEATS: [&[Seat]; 4] = [
    &[],
    &[(0, 0, 6, 2)],
    &[(0, 0, 3, 2), (3, 0, 3, 2)],
    &[(0, 0, 2, 2), (2, 0, 2, 2), (4, 0, 2, 2)],
];

fn slot(seat: Seat) -> Slot {
    Slot { x: seat.0, y: seat.1, cols: seat.2, rows: seat.3 }
}

fn strip_seats_of(count: usize) -> usize {
    if count <= 3 {
        1
    } else if count == LOT_CAPACITY {
        3
    } else {
        2
    }
}

fn grown_strip_seats_of(others: usize) -> usize {
    3.min(others.saturating_sub(9).max(if others > 2 { 2 } else { 1 }))
}

pub type LotMirrors = u32;

/// `mirrorsOf` — FNV-1a over Unicode code points with JS 32-bit wrapping.
pub fn mirrors_of(section_key: &str, part: usize) -> LotMirrors {
    let mut hash: u32 = 0x811c_9dc5;
    for character in format!("{section_key}#{part}").chars() {
        hash = (hash ^ u32::from(character)).wrapping_mul(0x0100_0193);
    }
    hash = (hash ^ (hash >> 15)).wrapping_mul(0x2c1b_3c6d);
    hash ^= hash >> 12;
    hash % 16
}

fn seats_in(field: Seat, table: &[Seat], mirror: u32) -> Vec<Seat> {
    table
        .iter()
        .map(|&(x, y, cols, rows)| {
            let x = if mirror & 1 != 0 { field.2 - x - cols } else { x };
            let y = if mirror & 2 != 0 { field.3 - y - rows } else { y };
            (field.0 + x, field.1 + y, cols, rows)
        })
        .collect()
}

fn seat_order(first: &Seat, second: &Seat) -> std::cmp::Ordering {
    (second.2 * second.3).cmp(&(first.2 * first.3)).then(first.1.cmp(&second.1)).then(first.0.cmp(&second.0))
}

/// `cutLot` — the heading seat and entry seats of one lot, largest first,
/// then top-to-bottom and left-to-right.
pub fn cut_lot(count: usize, mirrors: LotMirrors) -> (Slot, Vec<Slot>) {
    if count <= 2 {
        let index = count.min(RIGHT_HALF_SEATS.len() - 1);
        return (slot(HEADING_HALF), RIGHT_HALF_SEATS[index].iter().map(|&seat| slot(seat)).collect());
    }
    let strip = strip_seats_of(count);
    let left = (count - strip) / 2;
    let right = count - strip - left;
    let mut seats: Vec<Seat> = seats_in(LEFT_SQUARE, SQUARE_SEATS[left.min(9)], mirrors & 3)
        .into_iter()
        .chain(seats_in(RIGHT_SQUARE, SQUARE_SEATS[right.min(9)], (mirrors >> 2) & 3))
        .chain(seats_in(RIGHT_STRIP, STRIP_SEATS[strip], 0))
        .collect();
    seats.sort_by(seat_order);
    (slot(HEADING_STRIP), seats.into_iter().map(slot).collect())
}

fn seat_with_least_travel(from: &[Seat], to: &[Seat]) -> Vec<usize> {
    let count = from.len();
    let travel: Vec<Vec<i64>> = from
        .iter()
        .map(|tile| {
            to.iter()
                .map(|seat| {
                    (2_i64 * i64::from(tile.0) + i64::from(tile.2) - 2_i64 * i64::from(seat.0) - i64::from(seat.2)).pow(2)
                        + (2_i64 * i64::from(tile.1) + i64::from(tile.3) - 2_i64 * i64::from(seat.1) - i64::from(seat.3)).pow(2)
                })
                .collect()
        })
        .collect();
    let width = 1_usize << count;
    let mut best = vec![f64::INFINITY; width];
    let mut last_seat = vec![0_i8; width];
    best[0] = 0.0;
    for mask in 0..width {
        let tile = mask.count_ones() as usize;
        if tile >= count {
            continue;
        }
        for seat in 0..count {
            if mask & (1 << seat) != 0 {
                continue;
            }
            let sum = best[mask] + travel[tile][seat] as f64;
            let next = mask | (1 << seat);
            if sum < best[next] {
                best[next] = sum;
                last_seat[next] = seat as i8;
            }
        }
    }
    let mut taken = vec![0_usize; count];
    let mut mask = width - 1;
    for tile in (0..count).rev() {
        let seat = last_seat[mask] as usize;
        taken[tile] = seat;
        mask &= !(1 << seat);
    }
    taken
}

/// `cutGrownLot` — seat assignment while one tile is grown over its square.
pub fn cut_grown_lot(count: usize, mirrors: LotMirrors, grown_seat: usize) -> Vec<Slot> {
    let base: Vec<Seat> = cut_lot(count, mirrors).1.into_iter().map(|slot| (slot.x, slot.y, slot.cols, slot.rows)).collect();
    let Some(&grown) = base.get(grown_seat) else {
        return base.into_iter().map(slot).collect();
    };
    if count <= 2 {
        return (0..count)
            .map(|seat| slot(if seat == grown_seat { RIGHT_SQUARE } else { RIGHT_STRIP }))
            .collect();
    }

    let is_in_left = f64::from(grown.0) + f64::from(grown.2) / 2.0 < f64::from(LEFT_SQUARE.0 + LEFT_SQUARE.2);
    let others = count - 1;
    let strip = grown_strip_seats_of(others);
    let free_table = if is_in_left { (RIGHT_SQUARE, (mirrors >> 2) & 3) } else { (LEFT_SQUARE, mirrors & 3) };
    let free: Vec<Seat> = seats_in(free_table.0, SQUARE_SEATS[(others - strip).min(9)], free_table.1)
        .into_iter()
        .chain(seats_in(RIGHT_STRIP, STRIP_SEATS[strip], 0))
        .collect();
    let movers: Vec<usize> = (0..count).filter(|&seat| seat != grown_seat).collect();
    let taken = seat_with_least_travel(&movers.iter().map(|&seat| base[seat]).collect::<Vec<_>>(), &free);
    let mut result = base.clone();
    result[grown_seat] = if is_in_left { LEFT_SQUARE } else { RIGHT_SQUARE };
    for (index, &seat) in movers.iter().enumerate() {
        result[seat] = free[taken[index]];
    }
    result.into_iter().map(slot).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WallEntryKind {
    Album,
    Playlist,
    Mix,
    Artist,
    Song,
}

fn kind_rank(kind: WallEntryKind) -> u8 {
    match kind {
        WallEntryKind::Album => 0,
        WallEntryKind::Playlist | WallEntryKind::Mix => 1,
        WallEntryKind::Artist => 2,
        WallEntryKind::Song => 3,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallSectionEntry {
    pub index: usize,
    pub kind: WallEntryKind,
}

/// `WallSection` — one explore-page section as the wall lays it out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallSection {
    pub key: String,
    pub heading: String,
    pub entries: Vec<WallSectionEntry>,
}

/// One lot of the strip: a section, or one part of a longer section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lot {
    pub section: usize,
    pub part: usize,
    pub parts: usize,
    pub tiles: Vec<usize>,
    pub seats: Vec<Slot>,
    pub heading: Slot,
    pub mirrors: LotMirrors,
}

/// `buildStrip` — every section's lots in page order, entries dealt evenly
/// in order and then sorted by kind on each lot.
pub fn build_strip(sections: &[WallSection]) -> Vec<Lot> {
    let mut lots = Vec::new();
    for (section_index, section) in sections.iter().enumerate() {
        let total = section.entries.len();
        let parts = total.div_ceil(LOT_CAPACITY);
        let mut from = 0;
        for part in 0..parts {
            let size = total / parts + usize::from(part < total % parts);
            let mut entries = section.entries[from..from + size].to_vec();
            entries.sort_by_key(|entry| kind_rank(entry.kind));
            from += size;
            let mirrors = mirrors_of(&section.key, part);
            let (heading, seats) = cut_lot(size, mirrors);
            lots.push(Lot {
                section: section_index,
                part,
                parts,
                tiles: entries.iter().map(|entry| entry.index).collect(),
                seats,
                heading,
                mirrors,
            });
        }
    }
    lots
}

/// `strideOf` — how many lots further on each column begins the strip.
pub fn stride_of(lot_count: usize) -> i32 {
    if lot_count >= 7 {
        3
    } else if lot_count >= 4 {
        2
    } else {
        1
    }
}

/// `lotIndexAt` — the lot the plane place `(column,row)` holds.
pub fn lot_index_at(column: i32, row: i32, lot_count: usize) -> usize {
    let count = lot_count.max(1) as i32;
    (row + column * stride_of(lot_count)).rem_euclid(count) as usize
}

fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

fn rect_bounds(rect: Rect) -> Bounds {
    Bounds { left: rect.x, right: rect.x + rect.width, top: rect.y, bottom: rect.y + rect.height }
}

fn instance_bounds(instance: &Instance) -> Bounds {
    Bounds {
        left: instance.x,
        right: instance.x + instance.width,
        top: instance.y,
        bottom: instance.y + instance.height,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WallHeading {
    pub instance_id: String,
    pub section: usize,
    pub part: usize,
    pub parts: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExploreNear {
    pub posters: Vec<Instance>,
    pub headings: Vec<WallHeading>,
}

/// `WallLayout` for the explore wall. Methods mirror the upstream layout
/// closures; `sections` are the non-empty sections in page order.
#[derive(Debug, Clone)]
pub struct ExploreLayout {
    pub sections: Vec<WallSection>,
    lots: Vec<Lot>,
    metrics: Metrics,
    pitch: f64,
    pitch_x: f64,
    pitch_y: f64,
    pub lot_size: (f64, f64),
    seat_of: HashMap<usize, (usize, usize)>,
    first_lot_of: Vec<isize>,
}

impl ExploreLayout {
    fn lot_at(&self, column: i32, row: i32) -> &Lot {
        &self.lots[lot_index_at(column, row, self.lots.len())]
    }

    fn rect_of(&self, slot: Slot, column: i32, row: i32) -> Rect {
        Rect {
            x: f64::from(column) * self.pitch_x + f64::from(slot.x) * self.pitch,
            y: f64::from(row) * self.pitch_y + f64::from(slot.y) * self.pitch,
            width: f64::from(slot.cols) * self.pitch - self.metrics.gap,
            height: f64::from(slot.rows) * self.pitch - self.metrics.gap,
        }
    }

    fn poster_at(&self, column: i32, row: i32, seat: usize) -> Instance {
        let lot = self.lot_at(column, row);
        let rect = self.rect_of(lot.seats[seat], column, row);
        Instance {
            instance_id: format!("{seat}:{column}:{row}"),
            queue_index: lot.tiles[seat],
            cell_slot: seat,
            repeat_x: column,
            repeat_y: row,
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
        }
    }

    fn nearest_place(&self, index: usize, offset: (f64, f64), point: (f64, f64)) -> (i32, i32) {
        let column = (point.0 - offset.0) / self.pitch_x;
        let row = (point.1 - offset.1) / self.pitch_y;
        let middle = js_round(column) as i32;
        let lot_count = self.lots.len() as i32;
        let reach = ((lot_count as f64 * self.pitch_y) / (2.0 * self.pitch_x)).ceil() as i32 + 1;
        let mut best = (middle, 0);
        let mut best_distance = f64::INFINITY;
        for candidate in (middle - reach)..=(middle + reach) {
            let first = (index as i32 - candidate * stride_of(self.lots.len())).rem_euclid(lot_count);
            let candidate_row = first + lot_count * js_round((row - f64::from(first)) / f64::from(lot_count)) as i32;
            let distance = ((f64::from(candidate) - column) * self.pitch_x).powi(2)
                + ((f64::from(candidate_row) - row) * self.pitch_y).powi(2);
            if distance < best_distance {
                best_distance = distance;
                best = (candidate, candidate_row);
            }
        }
        best
    }

    /// `near` — posters and headings intersecting `bounds` widened by
    /// `overscan`, capped at `MAX_RENDERED_INSTANCES` together.
    pub fn near(&self, bounds: Bounds, overscan: f64) -> ExploreNear {
        let mut posters = Vec::new();
        let mut headings = Vec::new();
        if self.lots.is_empty() {
            return ExploreNear { posters, headings };
        }
        let view = Bounds {
            left: bounds.left - overscan,
            right: bounds.right + overscan,
            top: bounds.top - overscan,
            bottom: bounds.bottom + overscan,
        };
        let is_full = |posters: &Vec<Instance>, headings: &Vec<WallHeading>| posters.len() + headings.len() >= MAX_RENDERED_INSTANCES;
        for row in ((view.top / self.pitch_y).floor() as i32)..=((view.bottom / self.pitch_y).floor() as i32) {
            for column in ((view.left / self.pitch_x).floor() as i32)..=((view.right / self.pitch_x).floor() as i32) {
                let lot = self.lot_at(column, row);
                let heading = self.rect_of(lot.heading, column, row);
                if overlaps(rect_bounds(heading), view) {
                    headings.push(WallHeading {
                        instance_id: format!("heading:{column}:{row}"),
                        section: lot.section,
                        part: lot.part,
                        parts: lot.parts,
                        x: heading.x,
                        y: heading.y,
                        width: heading.width,
                        height: heading.height,
                    });
                    if is_full(&posters, &headings) {
                        return ExploreNear { posters, headings };
                    }
                }
                for seat in 0..lot.seats.len() {
                    let poster = self.poster_at(column, row, seat);
                    if !overlaps(instance_bounds(&poster), view) {
                        continue;
                    }
                    posters.push(poster);
                    if is_full(&posters, &headings) {
                        return ExploreNear { posters, headings };
                    }
                }
            }
        }
        ExploreNear { posters, headings }
    }

    /// `nearest` — copy of one entry's poster nearest to a point.
    pub fn nearest(&self, queue_index: usize, point: (f64, f64)) -> Option<Instance> {
        let &(lot_index, seat_index) = self.seat_of.get(&queue_index)?;
        let slot = self.lots[lot_index].seats[seat_index];
        let place = self.nearest_place(
            lot_index,
            (
                f64::from(slot.x) * self.pitch + (f64::from(slot.cols) * self.pitch - self.metrics.gap) / 2.0,
                f64::from(slot.y) * self.pitch + (f64::from(slot.rows) * self.pitch - self.metrics.gap) / 2.0,
            ),
            point,
        );
        Some(self.poster_at(place.0, place.1, seat_index))
    }

    /// `grown` — where the posters of the active lot stand while one is
    /// grown, in the upstream Map's insertion order.
    pub fn grown(&self, active: &Instance) -> Vec<(String, Rect)> {
        let mut result = Vec::new();
        if self.lots.is_empty() {
            return result;
        }
        let column = active.repeat_x;
        let row = active.repeat_y;
        let seat = active.cell_slot;
        let lot = self.lot_at(column, row);
        if seat >= lot.seats.len() {
            return result;
        }
        for (index, slot) in cut_grown_lot(lot.seats.len(), lot.mirrors, seat).into_iter().enumerate() {
            result.push((format!("{index}:{column}:{row}"), self.rect_of(slot, column, row)));
        }
        result
    }

    /// `stepCandidates` — posters of the lot `from` stands on and the eight
    /// lots around it.
    pub fn step_candidates(&self, from: &Instance) -> Vec<Instance> {
        let mut candidates = Vec::new();
        if self.lots.is_empty() {
            return candidates;
        }
        for row in (from.repeat_y - 1)..=(from.repeat_y + 1) {
            for column in (from.repeat_x - 1)..=(from.repeat_x + 1) {
                let seats = self.lot_at(column, row).seats.len();
                for seat in 0..seats {
                    candidates.push(self.poster_at(column, row, seat));
                }
            }
        }
        candidates
    }

    /// `sectionAt` — the section a point stands in, or None on a street.
    pub fn section_at(&self, point: (f64, f64)) -> Option<usize> {
        if self.lots.is_empty() {
            return None;
        }
        let column = (point.0 / self.pitch_x).floor() as i32;
        let row = (point.1 / self.pitch_y).floor() as i32;
        if point.0 - f64::from(column) * self.pitch_x > self.lot_size.0
            || point.1 - f64::from(row) * self.pitch_y > self.lot_size.1
        {
            return None;
        }
        Some(self.lot_at(column, row).section)
    }

    /// `sectionStart` — the nearest copy's lot top-left for a section.
    pub fn section_start(&self, section: usize, point: (f64, f64)) -> Option<(f64, f64)> {
        let index = (*self.first_lot_of.get(section)?) as isize;
        if index < 0 {
            return None;
        }
        let place = self.nearest_place(index as usize, (0.0, 0.0), point);
        Some((f64::from(place.0) * self.pitch_x, f64::from(place.1) * self.pitch_y))
    }
}

/// `createExploreLayout` — filter empty sections, build the strip, and
/// capture the plane geometry.
pub fn create_explore_layout(page_sections: &[WallSection], metrics: Metrics) -> ExploreLayout {
    let sections: Vec<WallSection> = page_sections
        .iter()
        .filter(|section| !section.entries.is_empty())
        .cloned()
        .collect();
    let lots = build_strip(&sections);
    let pitch = metrics.cell_size + metrics.gap;
    let street = metrics.cell_size / 2.0;
    let pitch_x = f64::from(LOT_COLS) * pitch + street;
    let pitch_y = f64::from(LOT_ROWS) * pitch + street;
    let lot_size = (f64::from(LOT_COLS) * pitch - metrics.gap, f64::from(LOT_ROWS) * pitch - metrics.gap);
    let mut seat_of = HashMap::new();
    for (lot_index, lot) in lots.iter().enumerate() {
        for (seat, tile) in lot.tiles.iter().enumerate() {
            seat_of.insert(*tile, (lot_index, seat));
        }
    }
    let first_lot_of = sections
        .iter()
        .enumerate()
        .map(|(section_index, _)| lots.iter().position(|lot| lot.section == section_index).map(|index| index as isize).unwrap_or(-1))
        .collect();
    ExploreLayout { sections, lots, metrics, pitch, pitch_x, pitch_y, lot_size, seat_of, first_lot_of }
}
