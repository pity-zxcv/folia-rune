// Original hanabi/collage/collagePlan.ts: the PV collage's choreography as pure data — each
// shot picks a "collage recipe" by family, mood and seed, computing every piece's position,
// colour and enter/exit times. Japanese anime PV scrapbook feel: diagonal decorative strips
// (film, scissors cut lines, lace — never with text), hollow echo words, white-bordered
// stickers, tape, gingham patches, little windows, numbered labels, plus themed icon stickers
// popping the moment a firework blooms and small icons riding the launch trails. Interlude
// shots run one film strip and sticker balloons floating up. Everything sits outside the
// glyph group's bounds or behind the text.
use super::color::HanabiPalette;
use super::mg_math::{clamp, mix_color};
use super::types::{BlockStyle, BurstKind, Mood};
use crate::seed_hash::Rng;
use folia_core::Line;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollageRecipe {
    Scrapbook,
    Strips,
    Echo,
    Window,
    Stickerbomb,
    Quiet,
    Bridge,
    Opening,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StickerShape {
    Heart,
    Star,
    Sparkle,
    Flower,
    Cloud,
    Ribbon,
    Cat,
    Bubble,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapePattern {
    Stripe,
    Dot,
    Check,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchPattern {
    Grid,
    Dots,
    Gingham,
    Plain,
}
/// Decorative strips: film (sprocket holes + pastel frames), cut (scissor dashes), lace
/// (scalloped edge + eyelets).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripStyle {
    Film,
    Cut,
    Lace,
}
#[derive(Debug, Clone, Copy)]
pub struct Timed {
    /// When the enter (pop / wipe) starts.
    pub at: f64,
    /// When the exit starts, and its duration.
    pub exit_at: f64,
    pub exit_duration: f64,
}
#[derive(Debug, Clone)]
pub enum CollageItem {
    Strip {
        style: StripStyle,
        x: f64,
        y: f64,
        length: f64,
        thickness: f64,
        rotation: f64,
        color: u32,
        /// Pattern scrolling speed along the strip (px/s, signed).
        speed: f64,
        /// Which end the wipe enters from (the scissors cut from it).
        from: i32,
        timed: Timed,
    },
    Echo {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        rotation: f64,
        text: String,
        color: u32,
        size: f64,
        /// Repeat direction: x tiles a row, y stacks a column.
        axis_x: bool,
        speed: f64,
        alpha: f64,
        timed: Timed,
    },
    Sticker {
        shape: StickerShape,
        x: f64,
        y: f64,
        size: f64,
        rotation: f64,
        color: u32,
        label: Option<String>,
        front: bool,
        timed: Timed,
    },
    Tape {
        x: f64,
        y: f64,
        length: f64,
        width: f64,
        rotation: f64,
        color: u32,
        pattern: TapePattern,
        timed: Timed,
    },
    Patch {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        rotation: f64,
        color: u32,
        pattern: PatchPattern,
        /// Dark card (when the text has no blocks, keeping white text readable).
        dark: bool,
        timed: Timed,
    },
    Window {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        rotation: f64,
        bar: f64,
        title: String,
        timed: Timed,
    },
    Label {
        x: f64,
        y: f64,
        text: String,
        color: u32,
        size: f64,
        rotation: f64,
        timed: Timed,
    },
    /// The opening title card's big song title: pops in then floats gently.
    Headline {
        x: f64,
        y: f64,
        text: String,
        color: u32,
        size: f64,
        rotation: f64,
        timed: Timed,
    },
    /// An icon sticker: pops the instant a bloom opens, stays, drifts up fading. `icon` is a
    /// lucide export name.
    Pop {
        x: f64,
        y: f64,
        icon: String,
        color: u32,
        size: f64,
        rotation: f64,
        at: f64,
        duration: f64,
    },
    /// A small icon riding the launch trail, spinning up, fading at the top.
    Whoosh {
        icon: String,
        from_x: f64,
        from_y: f64,
        to_x: f64,
        to_y: f64,
        at: f64,
        duration: f64,
        color: u32,
        size: f64,
    },
    /// An interlude sticker balloon floating up from below the screen.
    Floater {
        shape: StickerShape,
        x: f64,
        y: f64,
        rise: f64,
        size: f64,
        color: u32,
        at: f64,
        duration: f64,
        sway: f64,
    },
}
#[derive(Debug, Clone, Copy)]
pub struct CollageRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
#[derive(Debug, Clone, Copy)]
pub struct CollageBurst {
    pub x: f64,
    pub y: f64,
    pub at: f64,
    pub kind: BurstKind,
    /// Main fireworks (the entrance shell, interlude volleys); sung sparks and exit sparks
    /// don't count.
    pub main: bool,
    pub radius: f64,
}
#[derive(Debug, Clone, Copy)]
pub struct CollageLaunch {
    pub from_x: f64,
    pub from_y: f64,
    pub to_x: f64,
    pub to_y: f64,
    pub at: f64,
    pub duration: f64,
}
pub struct CollagePlanInput<'a> {
    pub seed: &'a str,
    pub family: &'a str,
    pub mood: Mood,
    pub is_bridge: bool,
    pub block: BlockStyle,
    /// The shot's number in the unit (numbered labels).
    pub shot_number: usize,
    /// The glyph group's rest bounds; the text area for interludes.
    pub bounds: CollageRect,
    /// The screen's resting range in shot-container coordinates.
    pub screen: CollageRect,
    /// The screen's range at a time (the world rises around shot boundaries) — falls back to
    /// screen when absent.
    pub screen_at: Option<&'a dyn Fn(f64) -> CollageRect>,
    pub unit: f64,
    pub palette: &'a HanabiPalette,
    pub enter_at: f64,
    pub exit_at: f64,
    pub exit_duration: f64,
    pub start: f64,
    pub end: f64,
    /// The most keyword-like word of the line (echo text); null when none.
    pub keyword: Option<String>,
    /// Whole-song motifs (title, HANABI…): echo falls back to these.
    pub motifs: &'a [String],
    pub bursts: &'a [CollageBurst],
    pub launches: &'a [CollageLaunch],
    /// tuning.collage (0..2).
    pub amount: f64,
    /// Theme icons popping at blooms (lucide export names, loaded); empty → fallback.
    pub icons: &'a [String],
    pub previous: Option<CollageRecipe>,
    /// The song-opening interlude: a "now playing" title card (title + artist).
    pub opening: Option<(&'a str, Option<&'a str>)>,
}
pub struct CollagePlan {
    pub recipe: Option<CollageRecipe>,
    pub items: Vec<CollageItem>,
}
/// Per-family preferred recipes (earlier weighs more).
fn family_recipes(family: &str) -> &'static [CollageRecipe] {
    use CollageRecipe::*;
    match family {
        "uchiage" => &[Strips, Scrapbook, Stickerbomb],
        "kiku" => &[Echo, Strips, Window],
        "botan" => &[Stickerbomb, Scrapbook, Window],
        "yanagi" => &[Quiet, Echo],
        "senrin" => &[Stickerbomb, Strips, Scrapbook],
        "hoshikuzu" => &[Window, Quiet, Stickerbomb],
        "obi" => &[Strips, Scrapbook, Echo],
        "senko" => &[Window, Echo, Strips],
        "senkohanabi" => &[Quiet, Scrapbook],
        "shakudama" => &[Echo, Strips, Stickerbomb],
        _ => &[Scrapbook, Strips, Stickerbomb],
    }
}
/// The candy colours of Japanese cute PVs: stickers, tape and strips pick from these plus the
/// palette's pastel versions.
pub const CANDY: [u32; 6] = [0xffb3d1, 0xb8f2e6, 0xfff1a8, 0xd7c4ff, 0xffc9a8, 0xa8dcff];
/// Dark label ink, film base and dark cards.
pub const CANDY_INK: u32 = 0x2b1f3d;
pub const DEEP_CARD: u32 = 0x1d1838;
/// The fallback icon when the theme has none (a lucide export name).
pub const HANABI_FALLBACK_ICON: &str = "Flower";
/// Icon sticker inks: a notch darker than candy, readable on the white border.
pub const ICON_INKS: [u32; 5] = [0xff5fa2, 0x3fb2ff, 0xffa31a, 0x9b6bff, 0x2ec9a0];
const BUBBLE_LABELS: [&str; 7] = ["♡", "!!", "♪", "LOVE", "yay!", "(≧▽≦)", "☆彡"];
const WINDOW_TITLES: [&str; 5] = ["♡ hanabi.exe", "♪ lyric.txt", "✦ night_sky.png", "☆ summer.mp3", "♡ kirakira.app"];
const SHAPES: [StickerShape; 7] = [
    StickerShape::Heart,
    StickerShape::Star,
    StickerShape::Sparkle,
    StickerShape::Flower,
    StickerShape::Cloud,
    StickerShape::Ribbon,
    StickerShape::Cat,
];
pub const STRIP_STYLES: [StripStyle; 3] = [StripStyle::Film, StripStyle::Cut, StripStyle::Lace];
/// Strip thicknesses as a fraction of the frame's short side: film fits sprockets and frames,
/// cut lines are thin.
fn strip_thickness(style: StripStyle) -> f64 {
    match style {
        StripStyle::Film => 0.075,
        StripStyle::Cut => 0.045,
        StripStyle::Lace => 0.06,
    }
}
fn pick<T: Copy>(list: &[T], random: &mut Rng) -> T {
    list[(random.next() * list.len() as f64).floor() as usize % list.len()]
}
/// A palette colour's pastel version: mixed toward white, hue kept.
pub fn pastel(color: u32, amount: f64) -> u32 {
    mix_color(color, 0xffffff, amount)
}
fn is_latinish(word: &str) -> bool {
    word.chars().all(|c| c.is_ascii_alphabetic() || c.is_ascii_digit() || matches!(c, '\'' | '\u{2019}' | '-' | ' '))
}
/// The most keyword-like word of a line (echo hollow text, strips): very short lines (≤5
/// graphemes) whole; otherwise the longest 2-10 grapheme word, latin uppercased (PV english
/// decoration is uppercase). Null when nothing fits.
pub fn pick_collage_keyword(line: Option<&Line>) -> Option<String> {
    let line = line?;
    let text = line.text.trim();
    let graphemes = folia_lyrics::graphemes(text);
    let non_blank: usize = graphemes.iter().filter(|range| !text[(*range).clone()].trim().is_empty()).count();
    let shout = |word: &str| {
        if is_latinish(word) { word.to_uppercase() } else { word.to_string() }
    };
    if (2..=5).contains(&non_blank) {
        return Some(shout(text));
    }
    let ranges = folia_lyrics::graphemes(text);
    let mut best: Option<String> = None;
    let mut best_len = 0usize;
    for span in folia_lyrics::word_spans(text) {
        if span.blank {
            continue;
        }
        let length = span.end - span.start;
        if !(2..=10).contains(&length) || length <= best_len {
            continue;
        }
        // Grapheme span → byte range.
        if let (Some(first), Some(last)) = (ranges.get(span.start), ranges.get(span.end - 1)) {
            let word = text[first.start..last.end].trim().to_string();
            if word.is_empty() {
                continue;
            }
            best_len = length;
            best = Some(shout(&word));
        }
    }
    best
}
/// Pick the recipe: family preferences avoiding the previous shot's; interludes are always
/// bridge; amount 0 means none.
pub fn choose_collage_recipe(
    family: &str,
    is_bridge: bool,
    previous: Option<CollageRecipe>,
    random: &mut Rng,
) -> CollageRecipe {
    if is_bridge {
        return CollageRecipe::Bridge;
    }
    let preferred = family_recipes(family);
    let choices: Vec<CollageRecipe> = preferred.iter().copied().filter(|recipe| Some(*recipe) != previous).collect();
    let list: &[CollageRecipe] = if choices.is_empty() { preferred } else { &choices };
    // Earlier weighs more: weights n, n-1, …, 1.
    let total = (list.len() * (list.len() + 1)) as f64 / 2.0;
    let mut roll = random.next() * total;
    for (index, recipe) in list.iter().enumerate() {
        roll -= (list.len() - index) as f64;
        if roll < 0.0 {
            return *recipe;
        }
    }
    list[0]
}
/// Piece count under the amount multiplier: 0 when zero, else at least min.
fn count_of(base: f64, amount: f64, min: usize) -> usize {
    if amount <= 0.0 { 0 } else { ((base * amount).round() as usize).max(min) }
}
/// One shot's collage. Deterministic: same inputs (including seed) always the same pieces.
pub fn plan_shot_collage(input: &CollagePlanInput) -> CollagePlan {
    if input.amount <= 0.0 {
        return CollagePlan { recipe: None, items: Vec::new() };
    }
    let mut random = Rng::from_str(&format!("{}:collage", input.seed));
    let recipe = if input.is_bridge && input.opening.is_some() {
        CollageRecipe::Opening
    } else {
        choose_collage_recipe(input.family, input.is_bridge, input.previous, &mut random)
    };
    let (bounds, screen, unit, amount) = (input.bounds, input.screen, input.unit, input.amount);
    let mut items: Vec<CollageItem> = Vec::new();
    let exit = Timed { at: 0.0, exit_at: input.exit_at, exit_duration: input.exit_duration };
    let mut candy: Vec<u32> = CANDY.to_vec();
    candy.push(pastel(input.palette.accent, 0.45));
    candy.push(pastel(input.palette.sparks.get(1).copied().unwrap_or(input.palette.accent), 0.45));
    // Width reserved along the screen's left edge for the vertical marquee (unitCollage) and
    // the frame's red seal.
    let rail_gap = unit * 0.14;
    let cx = bounds.x + bounds.width / 2.0;
    let cy = bounds.y + bounds.height / 2.0;
    let sx = screen.x + screen.width / 2.0;
    let clamp_x = |x: f64, pad: f64| clamp(x, screen.x + rail_gap * 0.5 + pad, screen.x + screen.width - pad);
    let clamp_y = |y: f64, pad: f64| clamp(y, screen.y + pad, screen.y + screen.height - pad);
    let signed = |random: &mut Rng| if random.next() < 0.5 { -1.0 } else { 1.0 };
    let motifs: Vec<String> =
        if input.motifs.is_empty() { vec!["HANABI".to_string(), "花火".to_string()] } else { input.motifs.to_vec() };
    macro_rules! candy_color {
        () => {
            pick(&candy, &mut random)
        };
    }
    macro_rules! motif {
        () => {{
            let index = (random.next() * motifs.len() as f64).floor() as usize % motifs.len();
            motifs[index].clone()
        }};
    }
    macro_rules! sticker {
        ($shape:expr, $x:expr, $y:expr, $size:expr, $delay:expr, $front:expr, $label:expr) => {{
            // JavaScript evaluates arguments before the body: shape, size and label draw in
            // argument order, THEN the object literal draws rotation and the candy colour.
            let shape = $shape;
            let x: f64 = $x;
            let y: f64 = $y;
            let size: f64 = $size;
            let label = $label;
            CollageItem::Sticker {
                shape,
                x: clamp_x(x, size * 0.6),
                y: clamp_y(y, size * 0.6),
                size,
                rotation: (random.next() - 0.5) * 0.7,
                color: candy_color!(),
                label,
                front: $front,
                timed: Timed { at: input.enter_at + $delay, ..exit },
            }
        }};
    }
    /// Landing spots outside the bounds' four corners (corner 0..3 = TL, TR, BR, BL).
    let corner = |index: usize, out: f64| {
        let dx = if index == 0 || index == 3 { -1.0 } else { 1.0 };
        let dy = if index < 2 { -1.0 } else { 1.0 };
        (
            (if dx < 0.0 { bounds.x } else { bounds.x + bounds.width }) + dx * out,
            (if dy < 0.0 { bounds.y } else { bounds.y + bounds.height }) + dy * out * 0.6,
        )
    };
    macro_rules! strip {
        ($style:expr, $side:expr, $delay:expr) => {{
            let style: StripStyle = $style;
            let side: f64 = $side;
            let thickness =
                (if style == StripStyle::Cut { 14.0f64 } else { 18.0f64 }).max(unit * strip_thickness(style));
            let gap = unit * 0.05 + thickness / 2.0;
            let mut y = if side < 0.0 { bounds.y - gap } else { bounds.y + bounds.height + gap };
            // When it doesn't fit outside it presses back into the screen (the strip sits
            // behind the text, never covering it).
            y = clamp_y(y, thickness);
            CollageItem::Strip {
                style,
                x: sx,
                y,
                length: screen.width.hypot(screen.height) * 1.25,
                thickness,
                rotation: side * (0.06 + random.next() * 0.1),
                color: candy_color!(),
                speed: signed(&mut random)
                    * unit
                    * if style == StripStyle::Film { 0.12 } else { 0.05 }
                    * (0.8 + random.next() * 0.4),
                from: signed(&mut random) as i32,
                timed: Timed { at: input.enter_at + $delay, ..exit },
            }
        }};
    }
    macro_rules! echo {
        ($axis_x:expr, $side:expr, $alpha:expr) => {{
            let axis_x: bool = $axis_x;
            let side: f64 = $side;
            let alpha: f64 = $alpha;
            let text = input.keyword.clone().unwrap_or_else(|| motif!().to_string());
            if text.trim().is_empty() {
                None
            } else {
                let size = unit * if axis_x { 0.13 } else { 0.11 };
                if axis_x {
                    let y = if side < 0.0 { bounds.y - size * 0.75 } else { bounds.y + bounds.height + size * 0.75 };
                    Some(CollageItem::Echo {
                        axis_x,
                        text,
                        size,
                        alpha,
                        x: sx,
                        y: clamp_y(y, size * 0.5),
                        width: screen.width * 1.3,
                        height: size * 1.25,
                        rotation: (random.next() - 0.5) * 0.08,
                        color: if random.next() < 0.5 { input.palette.paper } else { candy_color!() },
                        speed: side * unit * 0.07,
                        timed: Timed { at: input.enter_at - 0.15, ..exit },
                    })
                } else {
                    let width = size * (text.chars().count().max(1) as f64) * 0.9 + size * 0.4;
                    let free = (screen.width - bounds.width) / 2.0;
                    let x = if side < 0.0 { bounds.x - width * 0.55 } else { bounds.x + bounds.width + width * 0.55 };
                    let clamped = if free > width * 0.6 {
                        x
                    } else if side < 0.0 {
                        f64::NEG_INFINITY
                    } else {
                        f64::INFINITY
                    };
                    Some(CollageItem::Echo {
                        axis_x,
                        text,
                        size,
                        alpha,
                        // When neither flank fits it hugs the screen edge (behind the text,
                        // faint); the left side avoids the vertical marquee and frame seal.
                        x: clamp(
                            clamped,
                            screen.x + rail_gap + width * 0.5,
                            screen.x + screen.width - unit * 0.06 - width * 0.5,
                        ),
                        y: cy,
                        width,
                        height: screen.height * 1.3,
                        rotation: 0.0,
                        color: if random.next() < 0.5 { input.palette.paper } else { candy_color!() },
                        speed: side * unit * 0.06,
                        timed: Timed { at: input.enter_at - 0.15, ..exit },
                    })
                }
            }
        }};
    }
    macro_rules! patch {
        ($pad:expr, $offset:expr, $pattern:expr, $delay:expr) => {{
            // The pattern argument draws before the body's signed coins (upstream argument
            // evaluation order).
            let pattern = $pattern;
            let pad: f64 = $pad;
            let offset: f64 = $offset;
            let dark = matches!(input.block, BlockStyle::None | BlockStyle::Outline | BlockStyle::Marker);
            CollageItem::Patch {
                x: cx + offset * signed(&mut random),
                y: cy + offset * signed(&mut random) * 0.6,
                width: bounds.width + pad * 2.0,
                height: bounds.height + pad * 2.0,
                rotation: (random.next() - 0.5) * 0.09,
                color: if dark { DEEP_CARD } else { candy_color!() },
                pattern,
                dark,
                timed: Timed { at: input.enter_at + $delay, ..exit },
            }
        }};
    }
    macro_rules! tape {
        ($index:expr, $delay:expr, $around:expr) => {{
            let index: usize = $index;
            let around: CollageRect = $around;
            let length = unit * (0.12 + random.next() * 0.04);
            let x = if index == 0 || index == 3 { around.x } else { around.x + around.width };
            let y = if index < 2 { around.y } else { around.y + around.height };
            let diagonal = if index == 0 || index == 2 { -1.0 } else { 1.0 };
            CollageItem::Tape {
                x,
                y,
                length,
                width: length * 0.3,
                rotation: diagonal * (0.62 + random.next() * 0.2),
                color: candy_color!(),
                pattern: pick(&[TapePattern::Stripe, TapePattern::Dot, TapePattern::Check], &mut random),
                timed: Timed { at: input.enter_at + $delay, ..exit },
            }
        }};
    }
    let label_item = |delay: f64, random: &mut Rng| {
        let size = (unit * 0.026).max(12.0);
        let number = input.shot_number + 1;
        let text = if random.next() < 0.5 {
            format!("No.{number:02}")
        } else {
            format!("#{number:02} {}", pick(&["♪", "♡", "✦"], random))
        };
        let (ax, ay) = corner(3, size * 0.4);
        CollageItem::Label {
            x: clamp_x(ax + size * 2.2, size * 3.0),
            y: clamp_y(ay + size * 0.9, size),
            text,
            color: pick(&candy, random),
            size,
            rotation: (random.next() - 0.5) * 0.2,
            timed: Timed { at: input.enter_at + delay, ..exit },
        }
    };
    let sticker_size = |random: &mut Rng| unit * (0.065 + random.next() * 0.04);
    match recipe {
        CollageRecipe::Scrapbook => {
            let pad = unit * 0.045;
            let card = patch!(
                pad,
                unit * 0.012,
                pick(&[PatchPattern::Grid, PatchPattern::Dots, PatchPattern::Gingham], &mut random),
                -0.12
            );
            items.push(patch!(pad * 0.6, unit * 0.04, PatchPattern::Plain, -0.2));
            if let CollageItem::Patch { x: card_x, y: card_y, width: card_w, height: card_h, .. } = card {
                let around =
                    CollageRect { x: card_x - card_w / 2.0, y: card_y - card_h / 2.0, width: card_w, height: card_h };
                let first = (random.next() * 2.0).floor() as usize;
                items.push(card);
                items.push(tape!(first, 0.05, around));
                items.push(tape!(first + 2, 0.12, around));
                for k in 0..count_of(1.5, amount, 1) {
                    let (ax, ay) = corner((first + 1 + k * 2) % 4, unit * 0.03);
                    items.push(sticker!(
                        pick(&SHAPES, &mut random),
                        ax,
                        ay,
                        sticker_size(&mut random),
                        0.25 + k as f64 * 0.1,
                        true,
                        None
                    ));
                }
            } else {
                items.push(card);
            }
            items.push(label_item(0.3, &mut random));
        }
        CollageRecipe::Strips => {
            let side = if random.next() < 0.5 { -1.0 } else { 1.0 };
            // Two strips of different styles: one above the text, one below.
            let first = pick(&STRIP_STYLES, &mut random);
            items.push(strip!(first, side, -0.1));
            if amount >= 0.75 {
                let rest: Vec<StripStyle> = STRIP_STYLES.iter().copied().filter(|s| *s != first).collect();
                items.push(strip!(pick(&rest, &mut random), -side, 0.05));
            }
            for k in 0..count_of(2.0, amount, 1) {
                let (ax, ay) = corner((k * 2 + if side < 0.0 { 1 } else { 0 }) % 4, unit * 0.04);
                items.push(sticker!(
                    if k % 2 == 0 { StickerShape::Sparkle } else { StickerShape::Star },
                    ax,
                    ay,
                    sticker_size(&mut random) * 0.85,
                    0.2 + k as f64 * 0.12,
                    true,
                    None
                ));
            }
        }
        CollageRecipe::Echo => {
            let vertical = screen.width - bounds.width > unit * 0.5;
            let first = echo!(!vertical, -1.0, 0.3);
            let second = echo!(!vertical, 1.0, 0.3);
            if let Some(item) = first {
                items.push(item);
            }
            if amount >= 0.75 {
                if let Some(item) = second {
                    items.push(item);
                }
            }
            let (ax, ay) = corner(1, unit * 0.04);
            items.push(sticker!(
                StickerShape::Bubble,
                ax,
                ay,
                sticker_size(&mut random) * 1.6,
                0.3,
                true,
                Some(pick(&BUBBLE_LABELS, &mut random).to_string())
            ));
        }
        CollageRecipe::Window => {
            let pad = unit * 0.05;
            let bar = (unit * 0.04).max(16.0);
            let width = bounds.width + pad * 2.0;
            let height = bounds.height + pad * 2.0 + bar;
            items.push(CollageItem::Window {
                x: cx,
                y: cy - bar / 2.0,
                width,
                height,
                rotation: (random.next() - 0.5) * 0.05,
                bar,
                title: pick(&WINDOW_TITLES, &mut random).to_string(),
                timed: Timed { at: input.enter_at - 0.18, ..exit },
            });
            for k in 0..count_of(2.0, amount, 1) {
                let (ax, ay) = corner(if k == 0 { 0 } else { 2 }, unit * 0.035);
                items.push(sticker!(
                    pick(&SHAPES, &mut random),
                    ax,
                    ay,
                    sticker_size(&mut random),
                    0.25 + k as f64 * 0.12,
                    true,
                    None
                ));
            }
        }
        CollageRecipe::Stickerbomb => {
            let count = count_of(4.0, amount, 2);
            for k in 0..count {
                let (ax, ay) = corner(k % 4, unit * (0.03 + 0.03 * (k / 4) as f64));
                let jitter = unit * 0.03;
                items.push(sticker!(
                    pick(&SHAPES, &mut random),
                    ax + (random.next() - 0.5) * jitter,
                    ay + (random.next() - 0.5) * jitter,
                    sticker_size(&mut random),
                    0.15 + k as f64 * 0.08,
                    true,
                    None
                ));
            }
            let corner_index = (random.next() * 4.0).floor() as usize;
            let (ax, ay) = corner(corner_index, unit * 0.09);
            items.push(sticker!(
                StickerShape::Bubble,
                ax,
                ay,
                sticker_size(&mut random) * 1.5,
                0.4,
                true,
                Some(pick(&BUBBLE_LABELS, &mut random).to_string())
            ));
        }
        CollageRecipe::Quiet => {
            let side = if random.next() < 0.5 { -1.0 } else { 1.0 };
            if let Some(row) = echo!(true, side, 0.16) {
                items.push(row);
            }
            let corner_index = (random.next() * 4.0).floor() as usize;
            let (ax, ay) = corner(corner_index, unit * 0.03);
            items.push(sticker!(StickerShape::Sparkle, ax, ay, sticker_size(&mut random) * 0.7, 0.35, true, None));
        }
        CollageRecipe::Opening => {
            // The opening title card: a small candy window with the song title big inside, an
            // artist label hanging below, stickers around; it closes before the shot ends.
            if let Some((title, artist)) = input.opening {
                let leave = Timed { at: 0.0, exit_at: (input.start + 1.2).max(input.end - 0.7), exit_duration: 0.5 };
                let title_chars = title.chars().count().max(4) as f64;
                let title_size = (unit * 0.11).min((screen.width * 0.5) / (title_chars * 0.62).max(4.0));
                let width = (screen.width * 0.72).min((unit * 0.6).max(title_size * title_chars * 0.7 + unit * 0.2));
                let bar = (unit * 0.045).max(16.0);
                let height = title_size * 1.9 + bar + if artist.is_some() { unit * 0.06 } else { 0.0 };
                let y = screen.y + screen.height * 0.42;
                let at = input.start + 0.25;
                items.push(CollageItem::Window {
                    x: sx,
                    y,
                    width,
                    height,
                    rotation: -0.02,
                    bar,
                    title: "♪ now playing".to_string(),
                    timed: Timed { at, ..leave },
                });
                items.push(CollageItem::Headline {
                    x: sx,
                    y: y + bar / 2.0 - if artist.is_some() { unit * 0.02 } else { 0.0 },
                    text: title.to_string(),
                    color: candy_color!(),
                    size: title_size,
                    rotation: -0.03,
                    timed: Timed { at: at + 0.18, ..leave },
                });
                if let Some(artist) = artist {
                    items.push(CollageItem::Label {
                        x: sx,
                        y: y + height / 2.0 - unit * 0.045,
                        text: artist.to_string(),
                        color: candy_color!(),
                        size: (unit * 0.028).max(12.0),
                        rotation: 0.02,
                        timed: Timed { at: at + 0.4, ..leave },
                    });
                }
                let card = CollageRect { x: sx - width / 2.0, y: y - height / 2.0, width, height };
                for k in 0..4usize {
                    let x = if k == 0 || k == 3 { card.x } else { card.x + card.width };
                    let corner_y = if k < 2 { card.y } else { card.y + card.height };
                    let shape = pick(
                        &[StickerShape::Heart, StickerShape::Star, StickerShape::Ribbon, StickerShape::Sparkle],
                        &mut random,
                    );
                    let mut item = sticker!(shape, x, corner_y, unit * 0.075, 0.0, true, None);
                    if let CollageItem::Sticker { timed, .. } = &mut item {
                        *timed = Timed { at: at + 0.3 + k as f64 * 0.08, ..leave };
                    }
                    items.push(item);
                }
                let floaters = count_of(5.0, amount, 2);
                for k in 0..floaters {
                    items.push(CollageItem::Floater {
                        shape: pick(&[StickerShape::Heart, StickerShape::Star, StickerShape::Sparkle], &mut random),
                        x: screen.x + screen.width * (0.1 + random.next() * 0.8),
                        y: screen.y + screen.height * 1.08,
                        rise: screen.height * (1.25 + random.next() * 0.3),
                        size: unit * (0.045 + random.next() * 0.04),
                        color: candy_color!(),
                        at: input.start + 0.6 + (k as f64 / floaters as f64) * (input.end - input.start - 1.5).max(0.5),
                        duration: 3.4 + random.next() * 1.4,
                        sway: unit * (0.02 + random.next() * 0.03),
                    });
                }
            }
        }
        CollageRecipe::Bridge => {
            let mut film = strip!(StripStyle::Film, 1.0, 0.0);
            if let CollageItem::Strip { y, timed, .. } = &mut film {
                *y = screen.y + screen.height * (0.62 + random.next() * 0.12);
                timed.at = input.start + 0.1;
            }
            items.push(film);
            let floaters = count_of(7.0, amount, 3);
            let span = (input.end - input.start).max(0.5);
            for k in 0..floaters {
                let at = input.start + (k as f64 / floaters as f64) * span * 0.8 + random.next() * 0.3;
                items.push(CollageItem::Floater {
                    shape: pick(
                        &[StickerShape::Heart, StickerShape::Star, StickerShape::Sparkle, StickerShape::Flower],
                        &mut random,
                    ),
                    x: screen.x + screen.width * (0.08 + random.next() * 0.84),
                    y: screen.y + screen.height * 1.08,
                    rise: screen.height * (1.25 + random.next() * 0.3),
                    size: unit * (0.05 + random.next() * 0.05),
                    color: candy_color!(),
                    at,
                    duration: 3.2 + random.next() * 1.6,
                    sway: unit * (0.02 + random.next() * 0.03),
                });
            }
        }
    }
    // Icon stickers: the instant a main firework blooms (interlude volleys every other one, at
    // most 5). Theme icons rotate through the shot.
    let icons: Vec<String> =
        if input.icons.is_empty() { vec![HANABI_FALLBACK_ICON.to_string()] } else { input.icons.to_vec() };
    let mut icon_turn = (random.next() * icons.len() as f64).floor() as usize;
    macro_rules! next_icon {
        () => {{
            let icon = icons[icon_turn % icons.len()].clone();
            icon_turn += 1;
            icon
        }};
    }
    let mains: Vec<&CollageBurst> = input.bursts.iter().filter(|burst| burst.main).collect();
    // The opening title card occupies the screen's centre — that shot pops nothing.
    let popped: Vec<&&CollageBurst> = if recipe == CollageRecipe::Opening {
        Vec::new()
    } else if input.is_bridge {
        mains.iter().enumerate().filter(|(index, _)| index % 2 == 0).map(|(_, b)| b).take(5).collect()
    } else {
        mains.iter().take(1).collect()
    };
    for burst in popped {
        if random.next() > (0.55 + 0.35 * amount).min(1.0) {
            continue;
        }
        let size = unit * if input.is_bridge { 0.1 } else { 0.115 } * (0.9 + random.next() * 0.25);
        // Screen evaluated just after the pop: while the camera still falls, positions computed
        // on the resting frame may sit above the visible screen.
        let view = input.screen_at.map(|f| f(burst.at + 0.35)).unwrap_or(screen);
        let half_width = size * 0.6;
        let left = view.x + rail_gap * 0.5 + half_width;
        let right = view.x + view.width - half_width - size * 0.3;
        let top = view.y + size * 0.8;
        let bottom = view.y + view.height * 0.8;
        // Never covering text: first try the group's flanks (the firework's side preferred),
        // level with its top, then right above it; only then clamp back into the screen.
        let prefer_right = if input.is_bridge { burst.x > sx } else { burst.x >= cx };
        let beside = |dir: f64| {
            (
                if dir > 0.0 {
                    bounds.x + bounds.width + half_width + size * 0.3
                } else {
                    bounds.x - half_width - size * 0.3
                },
                bounds.y + size * 0.2,
            )
        };
        let candidates: Vec<(f64, f64)> = if input.is_bridge {
            vec![(
                burst.x + (if prefer_right { 1.0 } else { -1.0 }) * burst.radius * 0.45,
                burst.y - burst.radius * 0.35,
            )]
        } else {
            vec![
                beside(if prefer_right { 1.0 } else { -1.0 }),
                beside(if prefer_right { -1.0 } else { 1.0 }),
                (cx + (random.next() - 0.5) * bounds.width * 0.3, bounds.y - size * 0.75),
            ]
        };
        let fits = |p: (f64, f64)| p.0 >= left && p.0 <= right && p.1 >= top && p.1 <= bottom;
        let spot = candidates.iter().copied().find(|p| fits(*p)).unwrap_or(candidates[0]);
        items.push(CollageItem::Pop {
            icon: next_icon!(),
            x: clamp(spot.0, left, right.max(left)),
            y: clamp(spot.1, top, bottom.max(top)),
            color: pick(&ICON_INKS, &mut random),
            size,
            rotation: (if prefer_right { 1.0 } else { -1.0 }) * (0.08 + random.next() * 0.18),
            at: burst.at + 0.04,
            duration: 1.3,
        });
    }
    // Small riding icons: only on main launches, at most two.
    for launch in input.launches.iter().take(2) {
        if random.next() > 0.45 + 0.25 * amount {
            continue;
        }
        items.push(CollageItem::Whoosh {
            icon: next_icon!(),
            from_x: launch.from_x,
            from_y: launch.from_y,
            to_x: launch.to_x,
            to_y: launch.to_y,
            at: launch.at,
            duration: launch.duration,
            color: pick(&ICON_INKS, &mut random),
            size: (unit * 0.055).max(18.0),
        });
    }
    CollagePlan { recipe: Some(recipe), items }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::hanabi::color::{ColorMode, resolve_palette};
    use crate::styles::hanabi::types::PaletteRole;
    fn palette() -> HanabiPalette {
        resolve_palette(PaletteRole::Night, 0xffffff, 0xffd166, 0x888888, 0x000000, ColorMode::Vivid)
    }
    fn input<'a>(palette: &'a HanabiPalette, seed: &'a str) -> CollagePlanInput<'a> {
        CollagePlanInput {
            seed,
            family: "uchiage",
            mood: Mood::Neutral,
            is_bridge: false,
            block: BlockStyle::Band,
            shot_number: 2,
            bounds: CollageRect { x: -200.0, y: -40.0, width: 400.0, height: 80.0 },
            screen: CollageRect { x: -640.0, y: -360.0, width: 1280.0, height: 720.0 },
            screen_at: None,
            unit: 720.0,
            palette,
            enter_at: 1.0,
            exit_at: 5.0,
            exit_duration: 0.5,
            start: 0.5,
            end: 5.5,
            keyword: Some("HIBANA".to_string()),
            motifs: &[],
            bursts: &[CollageBurst { x: 100.0, y: -100.0, at: 1.5, kind: BurstKind::Kiku, main: true, radius: 150.0 }],
            launches: &[CollageLaunch {
                from_x: 0.0,
                from_y: 400.0,
                to_x: 100.0,
                to_y: -100.0,
                at: 0.8,
                duration: 0.7,
            }],
            amount: 1.0,
            icons: &[],
            previous: None,
            opening: None,
        }
    }
    #[test]
    fn deterministic_per_seed() {
        let palette = palette();
        let a = plan_shot_collage(&input(&palette, "s1"));
        let b = plan_shot_collage(&input(&palette, "s1"));
        assert_eq!(a.items.len(), b.items.len());
        assert_eq!(a.recipe, b.recipe);
    }
    #[test]
    fn different_seeds_diverge_eventually() {
        let palette = palette();
        let mut same = 0;
        for i in 0..20 {
            let a = plan_shot_collage(&input(&palette, &format!("s{i}")));
            let b = plan_shot_collage(&input(&palette, &format!("t{i}")));
            if a.recipe == b.recipe {
                same += 1;
            }
        }
        assert!(same < 20, "seeds produce variety");
    }
    #[test]
    fn zero_amount_no_collage() {
        let palette = palette();
        let mut input = input(&palette, "s");
        input.amount = 0.0;
        let plan = plan_shot_collage(&input);
        assert!(plan.recipe.is_none());
        assert!(plan.items.is_empty());
    }
    #[test]
    fn bridges_are_bridge_recipe_with_floaters() {
        let palette = palette();
        let mut input = input(&palette, "s");
        input.is_bridge = true;
        let plan = plan_shot_collage(&input);
        assert_eq!(plan.recipe, Some(CollageRecipe::Bridge));
        assert!(plan.items.iter().any(|item| matches!(item, CollageItem::Floater { .. })), "balloons");
        assert!(
            plan.items.iter().any(|item| matches!(item, CollageItem::Strip { style: StripStyle::Film, .. })),
            "film strip"
        );
    }
    #[test]
    fn opening_shot_has_title_card() {
        let palette = palette();
        let mut input = input(&palette, "s");
        input.is_bridge = true;
        input.opening = Some(("花火大会", Some("composer")));
        let plan = plan_shot_collage(&input);
        assert_eq!(plan.recipe, Some(CollageRecipe::Opening));
        assert!(
            plan.items.iter().any(|item| matches!(item, CollageItem::Headline { text, .. } if text == "花火大会")),
            "headline title"
        );
        assert!(
            plan.items
                .iter()
                .any(|item| matches!(item, CollageItem::Window { title, .. } if title.contains("now playing"))),
            "now playing window"
        );
        // The opening pops no icons.
        assert!(!plan.items.iter().any(|item| matches!(item, CollageItem::Pop { .. })), "no pops during the opening");
    }
    #[test]
    fn pops_ride_main_bursts() {
        let palette = palette();
        let plan = plan_shot_collage(&input(&palette, "pop-seed"));
        let pops: Vec<&CollageItem> =
            plan.items.iter().filter(|item| matches!(item, CollageItem::Pop { .. })).collect();
        // At most one pop for non-bridge shots, timed just after the burst.
        assert!(pops.len() <= 1);
        if let Some(CollageItem::Pop { at, .. }) = pops.first() {
            assert!((*at - 1.54).abs() < 0.01, "pops right at the bloom");
        }
    }
    #[test]
    fn keyword_prefers_long_words_and_shouts_latin() {
        let line = Line {
            words: Vec::new(),
            start: 0.0,
            end: 2.0,
            alternate_texts: None,
            word_segments: None,
            auto_word_segments: None,
            text: "kira kira hikaru".to_string(),
            translation: None,
            romanization: None,
            song_part: None,
            block_index: None,
            agent_id: None,
            background_vocals: Vec::new(),
            is_chorus: false,
        };
        let keyword = pick_collage_keyword(Some(&line));
        assert!(keyword.is_some());
        assert_eq!(
            keyword.as_deref().map(|k| k.chars().all(|c| !c.is_ascii_lowercase())),
            Some(true),
            "latin uppercased: {keyword:?}"
        );
    }
    #[test]
    fn keyword_takes_short_lines_whole() {
        let line = Line {
            words: Vec::new(),
            start: 0.0,
            end: 2.0,
            alternate_texts: None,
            word_segments: None,
            auto_word_segments: None,
            text: "花火".to_string(),
            translation: None,
            romanization: None,
            song_part: None,
            block_index: None,
            agent_id: None,
            background_vocals: Vec::new(),
            is_chorus: false,
        };
        assert_eq!(pick_collage_keyword(Some(&line)).as_deref(), Some("花火"));
    }
    #[test]
    fn recipe_selection_avoids_previous() {
        let mut rng = Rng::from_str("test");
        for _ in 0..30 {
            let recipe = choose_collage_recipe("uchiage", false, Some(CollageRecipe::Strips), &mut rng);
            assert_ne!(recipe, CollageRecipe::Strips, "never repeats the previous");
        }
    }
    #[test]
    fn pieces_stay_inside_the_screen() {
        let palette = palette();
        let input = input(&palette, "bounds-test");
        let plan = plan_shot_collage(&input);
        let screen = input.screen;
        for item in &plan.items {
            if let CollageItem::Sticker { x, y, size, .. } = item {
                assert!(*x >= screen.x - 1.0 && *x <= screen.x + screen.width + 1.0, "sticker x clamped");
                assert!(*y >= screen.y - size && *y <= screen.y + screen.height + size, "sticker y clamped");
            }
        }
    }
}
