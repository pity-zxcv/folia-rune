// Pixel lyrics: the bitmap font, line wrapping, lane planning and where each banner sits at a given time.

use folia_core::Line;
use folia_lyrics::grapheme_timeline;
use icu_properties::{CodePointMapData, props::GeneralCategory};
use unicode_normalization::UnicodeNormalization;

use super::grid::Grid;

pub type Pixel = (i32, i32, u32);

#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub width: f64,
    pub pixels: Vec<Pixel>,
}

pub struct FallbackGlyph {
    pub width: usize,
    pub rows: Vec<u16>,
}

pub struct PixelFont {
    bytes: Vec<u8>,
    rows: usize,
    baseline: usize,
    count: usize,
    pub height: i32,
    fallback: Option<std::cell::RefCell<Box<dyn FnMut(char, usize, usize) -> Option<FallbackGlyph> + Send>>>,
    cache: std::cell::RefCell<std::collections::HashMap<u32, Glyph>>,
}

impl PixelFont {
    pub fn new(bytes: &[u8]) -> Result<Self, String> {
        let magic = bytes.get(0..4).map(|part| part == b"FPX1").unwrap_or(false);
        let rows = bytes.get(4).copied().unwrap_or(0) as usize;
        let baseline = bytes.get(5).copied().unwrap_or(0) as usize;
        let count = if bytes.len() >= 12 { u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize } else { 0 };
        if !magic || bytes.len() < 12 + count * (5 + rows * 2) {
            return Err("Tune: not a pixel font".to_string());
        }
        Ok(Self {
            bytes: bytes.to_vec(),
            rows,
            baseline,
            count,
            height: rows.div_ceil(2) as i32,
            fallback: None,
            cache: std::cell::RefCell::new(std::collections::HashMap::new()),
        })
    }

    pub fn with_fallback(
        bytes: &[u8],
        fallback: impl FnMut(char, usize, usize) -> Option<FallbackGlyph> + Send + 'static,
    ) -> Result<Self, String> {
        let mut font = Self::new(bytes)?;
        font.fallback = Some(std::cell::RefCell::new(Box::new(fallback)));
        Ok(font)
    }

    fn u32_at(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.bytes[at..at + 4].try_into().unwrap())
    }

    fn u16_at(&self, at: usize) -> u16 {
        u16::from_le_bytes(self.bytes[at..at + 2].try_into().unwrap())
    }

    pub fn glyph(&self, ch: char) -> Glyph {
        let code = ch as u32;
        if let Some(glyph) = self.cache.borrow().get(&code) {
            return glyph.clone();
        }
        let mut lo = 0usize;
        let mut hi = self.count;
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.u32_at(12 + mid * 4) < code { lo = mid + 1 } else { hi = mid }
        }
        let found = lo < self.count && self.u32_at(12 + lo * 4) == code;
        let category = CodePointMapData::<GeneralCategory>::new().get(ch);
        let blank = !found
            && (ch.is_whitespace()
                || matches!(
                    category,
                    GeneralCategory::NonspacingMark | GeneralCategory::SpacingMark | GeneralCategory::EnclosingMark | GeneralCategory::Format
                ));
        let drawn = if found || blank {
            None
        } else {
            self.fallback.as_ref().and_then(|fallback| (fallback.borrow_mut())(ch, self.rows, self.baseline))
        };
        let width = if found {
            f64::from(self.bytes[12 + self.count * 4 + lo])
        } else if blank {
            if ch.is_whitespace() { 4.0 } else { 0.0 }
        } else if let Some(drawn) = &drawn {
            drawn.width as f64
        } else {
            10.0
        };
        let bits = |y: usize| -> u16 {
            if y >= self.rows {
                return 0;
            }
            if found {
                return self.u16_at(12 + self.count * 5 + (lo * self.rows + y) * 2);
            }
            if let Some(drawn) = &drawn {
                return drawn.rows.get(y).copied().unwrap_or(0);
            }
            if blank || y < 3 || y + 3 > self.rows {
                return 0;
            }
            if y == 3 || y == self.rows - 3 { 0xff00 } else { 0x8100 }
        };
        let mut pixels = Vec::new();
        for y in (0..self.rows).step_by(2) {
            let top = bits(y);
            let bottom = bits(y + 1);
            for x in 0..width as i32 {
                let mask = if x < 16 { 0x8000u16 >> x } else { 0 };
                let block = u32::from(top & mask != 0) + 2 * u32::from(bottom & mask != 0);
                if block != 0 {
                    pixels.push((x, (y / 2) as i32, 252 + block));
                }
            }
        }
        let glyph = Glyph { width, pixels };
        self.cache.borrow_mut().insert(code, glyph.clone());
        glyph
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Letter {
    pub char: String,
    pub offset: f64,
    pub glyph: Glyph,
    pub start_time: f64,
    pub at: isize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prepared {
    pub index: usize,
    pub start: f64,
    pub end: f64,
    pub width: f64,
    pub letters: Vec<Letter>,
}

fn utf16_find(text: &str, needle: &str, from: usize) -> isize {
    let text: Vec<u16> = text.encode_utf16().collect();
    let needle: Vec<u16> = needle.encode_utf16().collect();
    if needle.is_empty() || needle.len() > text.len() {
        return -1;
    }
    for index in from..=text.len() - needle.len() {
        if text[index..index + needle.len()] == needle[..] {
            return index as isize;
        }
    }
    -1
}

fn placeholder_line(text: &str) -> bool {
    text.chars().all(|ch| ch.is_whitespace() || matches!(ch, '.' | '…' | '。'))
}

pub fn prepare_lyrics(lines: &[Line], font: &PixelFont) -> Vec<Prepared> {
    let mut out = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if placeholder_line(&line.text) {
            continue;
        }
        let mut width = 0.0;
        let mut cursor = 0usize;
        let mut letters = Vec::new();
        let graphemes = folia_lyrics::graphemes(&line.text);
        let timings = grapheme_timeline(line);
        for (range, timing) in graphemes.into_iter().zip(timings) {
            let cluster = &line.text[range];
            let found = utf16_find(&line.text, cluster, cursor);
            if found >= 0 {
                cursor = found as usize + cluster.encode_utf16().count();
            }
            let normalized: String = cluster.nfc().collect();
            for ch in normalized.chars() {
                let glyph = font.glyph(ch);
                let offset = width;
                width += glyph.width;
                letters.push(Letter { char: ch.to_string(), offset, glyph, start_time: timing.start, at: found });
            }
        }
        out.push(Prepared { index, start: line.start, end: line.end, width, letters });
    }
    out
}

fn is_closing(ch: char) -> bool {
    matches!(
        ch,
        '，' | '。' | '、' | '！' | '？' | '：' | '；' | ',' | '.' | '!' | '?' | ':' | ';' | ')' | ']' | '}' | '）' | '】'
            | '」' | '』' | '》' | '〉' | '…' | '~' | '〜' | 'ー' | 'っ' | 'ッ'
    )
}

fn is_opening(ch: char) -> bool {
    matches!(ch, '(' | '[' | '{' | '（' | '【' | '「' | '『' | '《' | '〈')
}

fn wide(ch: char) -> bool {
    (ch as u32) >= 0x2e80
}

fn breakable(letters: &[Letter], i: usize) -> bool {
    let before = letters[i - 1].char.chars().next().unwrap_or(' ');
    let after = letters[i].char.chars().next().unwrap_or(' ');
    if after.is_whitespace() || is_closing(after) || is_opening(before) {
        return false;
    }
    before.is_whitespace() || wide(before) || wide(after)
}

/// A line wider than the screen becomes several banners of similar width.
pub fn wrap_line(line: &Prepared, max: f64) -> Vec<Prepared> {
    if line.width <= max || line.letters.len() < 2 || max < 1.0 {
        return vec![line.clone()];
    }
    let mut cuts = Vec::new();
    let mut from = 0usize;
    while from < line.letters.len() - 1 && line.width - line.letters[from].offset > max {
        let rest = line.width - line.letters[from].offset;
        let ideal = line.letters[from].offset + rest / (rest / max).ceil();
        let mut best: Option<usize> = None;
        for i in from + 1..line.letters.len() {
            let offset = line.letters[i].offset;
            if offset - line.letters[from].offset > max {
                break;
            }
            if breakable(&line.letters, i)
                && best.is_none_or(|best| (offset - ideal).abs() < (line.letters[best].offset - ideal).abs())
            {
                best = Some(i);
            }
        }
        let mut best = best.unwrap_or(0);
        if best == 0 {
            best = from + 1;
            while best + 1 < line.letters.len() && line.letters[best + 1].offset - line.letters[from].offset <= max {
                best += 1;
            }
        }
        cuts.push(best);
        from = best;
    }
    let mut bounds = vec![0usize];
    bounds.extend(cuts);
    bounds.push(line.letters.len());
    let mut parts = Vec::new();
    for k in 1..bounds.len() {
        let end = bounds[k];
        let mut start = bounds[k - 1];
        while start < end && line.letters[start].char.chars().next().is_some_and(|ch| ch.is_whitespace()) {
            start += 1;
        }
        let mut stop = end;
        while stop > start && line.letters[stop - 1].char.chars().next().is_some_and(|ch| ch.is_whitespace()) {
            stop -= 1;
        }
        if start == stop {
            continue;
        }
        let left = line.letters[start].offset;
        let letters: Vec<_> = line.letters[start..stop]
            .iter()
            .cloned()
            .map(|mut letter| {
                letter.offset -= left;
                letter
            })
            .collect();
        let last = letters.last().unwrap();
        parts.push(Prepared {
            index: line.index,
            start: if k > 1 { letters[0].start_time } else { line.start },
            end: if end < line.letters.len() { line.letters[end].start_time } else { line.end },
            width: last.offset + last.glyph.width,
            letters,
        });
    }
    parts
}

#[derive(Clone, Debug, PartialEq)]
pub struct Banner {
    pub prepared: Prepared,
    pub spawn: f64,
    pub y: i32,
    pub lane: usize,
    pub exit: f64,
}

impl Banner {
    pub fn index(&self) -> usize { self.prepared.index }
    pub fn start(&self) -> f64 { self.prepared.start }
    pub fn end(&self) -> f64 { self.prepared.end }
    pub fn width(&self) -> f64 { self.prepared.width }
    pub fn letters(&self) -> &[Letter] { &self.prepared.letters }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LyricPlan {
    pub items: Vec<Banner>,
    pub speed: f64,
    pub height: i32,
    pub lanes: usize,
}

const CATCH_UP: f64 = 0.6;
const GLIDE: f64 = 0.75;
const GAP: f64 = 4.0;

fn margin_of(cols: f64) -> f64 {
    (cols * 0.04).round().max(2.0)
}

fn smooth(k: f64) -> f64 {
    k * k * (3.0 - 2.0 * k)
}

fn late_of(item: &Banner, cols: f64, speed: f64) -> f64 {
    let margin = margin_of(cols);
    (cols - (item.start() - item.spawn) * speed - margin.max(cols - item.width() - margin)).max(0.0)
}

fn caught_up(item: &Banner, now: f64, cols: f64, speed: f64) -> f64 {
    let late = late_of(item, cols, speed);
    let glide = CATCH_UP.max(late / cols * GLIDE);
    late * smooth(((now - item.start() + glide) / glide).clamp(0.0, 1.0))
}

fn left_of(item: &Banner, now: f64, cols: f64, speed: f64) -> f64 {
    if now < item.start() {
        cols - (now - item.spawn) * speed - caught_up(item, now, cols, speed)
    } else if now < item.end() {
        sung_left(item, now, cols, speed)
    } else {
        item.exit - (now - item.end()) * speed
    }
}

fn sung_count(item: &Banner, now: f64) -> usize {
    let mut count = 0;
    while count < item.letters().len() && item.letters()[count].start_time <= now {
        count += 1;
    }
    count
}

pub fn sung_left(item: &Banner, now: f64, cols: f64, speed: f64) -> f64 {
    let drift = cols - (now - item.spawn) * speed - caught_up(item, now, cols, speed);
    let duration = (item.end() - item.start()).max(0.001);
    let progress = ((now - item.start()) / (duration * 0.9)).clamp(0.0, 1.0);
    let target = if item.width() > cols * 0.3 { cols * 0.7 - (item.width() - cols * 0.3) * progress } else { f64::INFINITY };
    let letter_index = sung_count(item, now).saturating_sub(1);
    let letter = item.letters().get(letter_index).or_else(|| item.letters().first()).expect("banner without letters");
    let right = cols - letter.offset - letter.glyph.width;
    (-letter.offset).max(drift.min(target).min(right))
}

pub fn plan_lyrics(song: &[Prepared], grid: &Grid, height: i32, top: i32) -> LyricPlan {
    let cols = grid.cols as f64;
    let rows = grid.rows as f64;
    let margin = margin_of(cols);
    let first = ((rows * 0.06).ceil() as i32).max(top);
    let band = ((rows * 0.35).floor() as i32 - first).max(0);
    let lanes = ((band + 2) / (height + 2)).clamp(1, 3).max(1);
    let pitch = (band / lanes).max(height + 1);
    let mut available = vec![f64::NEG_INFINITY; lanes as usize];
    let banners: Vec<_> = song.iter().flat_map(|line| wrap_line(line, cols - 2.0 * margin)).collect();
    let total: f64 = banners.iter().map(|line| line.width + 8.0).sum();
    let span = if banners.is_empty() { 8.0 } else { banners.last().unwrap().start - banners[0].start + 8.0 };
    let speed = (cols * 3.0 / 13.0).min((cols / 13.0).max(total * 1.15 / span / lanes as f64));
    let mut items = Vec::new();
    for line in banners {
        let lead = (0.3 * cols).max((line.width + margin).min(cols));
        let desired = line.start - lead / speed;
        let lane = available
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(index, _)| index)
            .unwrap_or(0);
        let spawn = desired.max(available[lane]);
        let y = first + lane as i32 * pitch + ((pitch - height) / 2).max(0);
        let mut item = Banner { prepared: line, spawn, y, lane, exit: 0.0 };
        let after = spawn + (item.width() + 8.0) / speed;
        available[lane] = after.min((after - late_of(&item, cols, speed) / speed).max(item.start()));
        item.exit = sung_left(&item, item.end(), cols, speed);
        items.push(item);
    }
    LyricPlan { items, speed, height, lanes: lanes as usize }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LyricLayout {
    pub item: Banner,
    pub left: f64,
    pub lit: isize,
    pub light: f64,
}

/// The banners on screen at `now`, the sung one first.
pub fn layout_lyrics(plan: &LyricPlan, cols: f64, now: f64, active: usize) -> Vec<LyricLayout> {
    let mut current: Option<&Banner> = None;
    for part in plan.items.iter().filter(|item| item.index() == active) {
        if current.is_none() || part.start() <= now {
            current = Some(part);
        }
    }
    let mut lanes: Vec<Vec<(Banner, f64)>> = (0..plan.lanes).map(|_| Vec::new()).collect();
    for item in &plan.items {
        let left = left_of(item, now, cols, plan.speed);
        if left > 2.0 * cols || left + item.width() < -cols {
            continue;
        }
        lanes[item.lane].push((item.clone(), left));
    }
    let mut layout = Vec::new();
    for lane in lanes {
        let mut lane = lane;
        for i in (0..lane.len().saturating_sub(1)).rev() {
            if lane[i + 1].1 < cols {
                lane[i].1 = lane[i].1.min(lane[i + 1].1 - lane[i].0.width() - GAP);
            }
        }
        for (item, left) in lane {
            if left >= cols || left + item.width() < 0.0 {
                continue;
            }
            let sung = item.index() == active;
            let entry = LyricLayout {
                item: item.clone(),
                left,
                lit: if sung && item.start() <= now { sung_count(&item, now) as isize } else { -1 },
                light: if sung { 0.5 } else { 0.3 },
            };
            if current.is_some_and(|current| *current == item) {
                layout.insert(0, entry);
            } else {
                layout.push(entry);
            }
        }
    }
    layout
}

/// Clears the strip behind each banner, `pad` cells wider on each side.
pub fn clear_lyrics(grid: &mut Grid, layout: &[LyricLayout], height: i32, pad: i32) {
    for entry in layout {
        for row in entry.item.y - 1..entry.item.y + height + 1 {
            if row < 0 || row as usize >= grid.rows {
                continue;
            }
            let row_start = row as usize * grid.cols;
            let start = row_start + (entry.left.floor() as i32 - pad).max(0) as usize;
            let end_cells = ((entry.left + entry.item.width()).ceil() as i32 + pad).min(grid.cols as i32);
            let end = row_start + end_cells.max(0) as usize;
            if end > start {
                for byte in &mut grid.data[start * 4..end * 4] {
                    *byte = 0;
                }
            }
        }
    }
}
