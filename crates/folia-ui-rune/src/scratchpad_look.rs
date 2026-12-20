//! Scratchpad constructivist look, ported verbatim from Electron
//! `components/app/scratchpad/scratchpadLook.ts`: paper/ink colors, the four
//! pages' geometric shapes, the seeded decoration scatter, shape polygons and
//! SVG/clip paths. Pure — the host paints.

use std::fmt::Write as _;

/// 构成主义的纸与墨：米白纸、黑墨，固定不随主题。
pub const SCRATCHPAD_PAPER: &str = "#f4f0e6";
pub const SCRATCHPAD_INK: &str = "#141414";
/// Fallback constructivist reds where `oklch(from …)` is unknown.
pub const SCRATCHPAD_MARK_FALLBACK: &str = "#c43521";
pub const SCRATCHPAD_MARK_WALL_FALLBACK: &str = "#e45a43";

/// 速记簿根节点上写的变量：纸、墨、常驻记号色（暗色墙用纸色，日光墙用墨色）。
pub fn scratchpad_rest_ink(is_daylight: bool) -> &'static str {
    if is_daylight { SCRATCHPAD_INK } else { SCRATCHPAD_PAPER }
}

/// 四页的先后：换页动画的方向、细纸带的上下、信息条上的编号都按它。
pub const SCRATCHPAD_TABS: [&str; 4] = ["notes", "history", "queue", "comments"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScratchpadShapeKind {
    Circle,
    Tri,
    Chev,
    Bracket,
}

/// 每一页的几何体。
pub fn scratchpad_tab_shape(tab: &str) -> Option<ScratchpadShapeKind> {
    match tab {
        "notes" => Some(ScratchpadShapeKind::Circle),
        "history" => Some(ScratchpadShapeKind::Tri),
        "queue" => Some(ScratchpadShapeKind::Chev),
        "comments" => Some(ScratchpadShapeKind::Bracket),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScratchpadDecoStyle {
    Fill,
    Wire,
    Ink,
    Hollow,
    Image,
}

impl ScratchpadDecoStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fill => "fill",
            Self::Wire => "wire",
            Self::Ink => "ink",
            Self::Hollow => "hollow",
            Self::Image => "image",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScratchpadDeco {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub style: ScratchpadDecoStyle,
    pub rotate: f64,
}

const fn deco(x: f64, y: f64, size: f64, style: ScratchpadDecoStyle, rotate: f64) -> ScratchpadDeco {
    ScratchpadDeco { x, y, size, style, rotate }
}

/// 固定种子的伪随机数（mulberry32） verbatim — 装饰每次生成都一样。
pub struct Mulberry32 {
    state: i32,
}

impl Mulberry32 {
    pub fn new(seed: i32) -> Self {
        Self { state: seed }
    }

    pub fn next(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b79f5);
        let state = self.state;
        let mut mixed = (state ^ ((state as u32) >> 15) as i32).wrapping_mul(1 | state);
        mixed = mixed.wrapping_add((mixed ^ ((mixed as u32) >> 7) as i32).wrapping_mul(61 | mixed)) ^ mixed;
        (((mixed ^ ((mixed as u32) >> 14) as i32) as u32) as f64) / 4294967296.0
    }
}

fn deco_seed(tab: &str) -> i32 {
    match tab {
        "notes" => 11,
        "history" => 23,
        "queue" => 37,
        "comments" => 53,
        _ => 0,
    }
}

const SCATTER_STYLES: [ScratchpadDecoStyle; 12] = [
    ScratchpadDecoStyle::Fill, ScratchpadDecoStyle::Wire, ScratchpadDecoStyle::Hollow, ScratchpadDecoStyle::Image,
    ScratchpadDecoStyle::Ink, ScratchpadDecoStyle::Wire, ScratchpadDecoStyle::Fill, ScratchpadDecoStyle::Image,
    ScratchpadDecoStyle::Hollow, ScratchpadDecoStyle::Fill, ScratchpadDecoStyle::Ink, ScratchpadDecoStyle::Wire,
];

/// 信息条右端留给按钮的宽度，variant × tab.
fn action_room(variant: &str, tab: &str) -> f64 {
    match (variant, tab) {
        ("full", "notes") => 538.0,
        ("full", "history") => 488.0,
        ("full", "queue") => 448.0,
        ("full", "comments") => 448.0,
        ("row", "notes") => 538.0,
        ("row", "history") => 492.0,
        ("row", "queue") => 448.0,
        ("row", "comments") => 448.0,
        _ => 448.0,
    }
}

/// 信息条高度（含上下边）：展开整页 120px，三行总览 72px。
pub fn band_height(variant: &str) -> f64 {
    if variant == "full" { 120.0 } else { 72.0 }
}

/// `scatterBandDecos` verbatim: same geometric shape scattered between the
/// heading and the buttons; wire/hollow stay inside the band, fill/image may
/// reach past its edges; fixed per-tab seeds, no overlaps (6px clearance),
/// one extra random draw per placement kept for the gen-f cover pick.
pub fn scatter_band_decos(tab: &str, width: f64, variant: &str) -> Vec<ScratchpadDeco> {
    let full = variant == "full";
    let mut random = Mulberry32::new(deco_seed(tab) * if full { 7 } else { 3 });
    let inner = band_height(variant) - 7.0;
    let split = width - action_room(variant, tab);
    // (x0, x1, yMax); the second zone never starts left of the heading's 742.
    let zones: Vec<(f64, f64, f64)> = if full {
        vec![(742.0, split, 99.0), (split.max(742.0), width - 220.0, 54.0)]
    } else {
        vec![(650.0, split, 99.0)]
    };
    let target = if full { 15 } else { 11 };
    let mut placed: Vec<ScratchpadDeco> = Vec::new();
    let mut tries = 0;
    while placed.len() < target && tries < 600 {
        tries += 1;
        let style = SCATTER_STYLES[(random.next() * SCATTER_STYLES.len() as f64).floor() as usize % SCATTER_STYLES.len()];
        let zone_index = if random.next() < 0.82 || zones.len() == 1 { 0 } else { 1 };
        let (x0, x1, y_max) = zones[zone_index];
        let bottom = if y_max == 99.0 { inner } else { y_max.min(inner) };
        let bottom = if y_max == 99.0 { bottom.min(inner) } else { bottom };
        let inside = style == ScratchpadDecoStyle::Wire || style == ScratchpadDecoStyle::Hollow;
        let max_size = if inside { bottom - 8.0 } else if full { 104.0 } else { 74.0 };
        let min_size = if style == ScratchpadDecoStyle::Image { 34.0 } else { 12.0 };
        let size_cap = max_size.min(if full { 96.0 } else { 66.0 });
        let size = (min_size + random.next().powf(1.7) * (size_cap - min_size).max(0.0)).round();
        if size < min_size || x1 - x0 < size + 4.0 {
            continue;
        }
        let y_low = if inside { 4.0 } else { -(size * 0.45).round() };
        let y_high = if inside {
            bottom - 4.0 - size
        } else if y_max == 99.0 {
            (inner - size * 0.55).round()
        } else {
            bottom - size
        };
        if y_high < y_low {
            continue;
        }
        let x = (x0 + random.next() * (x1 - x0 - size)).round();
        let y = (y_low + random.next() * (y_high - y_low)).round();
        let hit = placed.iter().any(|other| {
            x < other.x + other.size + 6.0 && x + size + 6.0 > other.x && y < other.y + other.size + 6.0 && y + size + 6.0 > other.y
        });
        if hit {
            continue;
        }
        let rotate = if tab == "notes" || tab == "comments" {
            0.0
        } else {
            ((random.next() - 0.5) * 56.0).round()
        };
        // gen-f 在这里挑一张队列封面：照样取一个数，后面的位置才和设计稿一样。
        random.next();
        placed.push(deco(x, y, size, style, rotate));
    }
    placed
}

/// 收起的细纸带（36px 高）上的小装饰：大多在左半段。
pub fn scatter_slim_decos(tab: &str) -> Vec<ScratchpadDeco> {
    let mut random = Mulberry32::new(deco_seed(tab) * 13);
    let styles = [ScratchpadDecoStyle::Fill, ScratchpadDecoStyle::Wire, ScratchpadDecoStyle::Ink, ScratchpadDecoStyle::Hollow];
    let mut decos = Vec::new();
    let mut x = 500.0;
    while x < 1300.0 {
        x += 30.0 + (random.next() * 70.0).round();
        let size = 10.0 + (random.next() * 12.0).round();
        let style = styles[(random.next() * styles.len() as f64).floor() as usize % styles.len()];
        let y = (4.0 + random.next() * (29.0 - 8.0 - size)).round();
        let rotate = if tab == "notes" || tab == "comments" {
            0.0
        } else {
            ((random.next() - 0.5) * 40.0).round()
        };
        decos.push(deco(x, y, size, style, rotate));
    }
    decos
}

/// 左缘面板顶上信息条的固定装饰（设计稿搬过来的那组）。

const PANEL_DECOS_NOTES: [ScratchpadDeco; 6] = [
    deco(240.0, -10.0, 26.0, ScratchpadDecoStyle::Fill, 0.0), deco(270.0, 14.0, 30.0, ScratchpadDecoStyle::Wire, 0.0), deco(308.0, -6.0, 40.0, ScratchpadDecoStyle::Image, 0.0),
    deco(356.0, 22.0, 20.0, ScratchpadDecoStyle::Hollow, 0.0), deco(376.0, -12.0, 30.0, ScratchpadDecoStyle::Fill, 0.0), deco(326.0, 38.0, 14.0, ScratchpadDecoStyle::Ink, 0.0),
];
const PANEL_DECOS_HISTORY: [ScratchpadDeco; 6] = [
    deco(246.0, 8.0, 28.0, ScratchpadDecoStyle::Wire, -14.0), deco(280.0, -12.0, 36.0, ScratchpadDecoStyle::Image, 18.0), deco(322.0, 26.0, 18.0, ScratchpadDecoStyle::Fill, -22.0),
    deco(346.0, -8.0, 30.0, ScratchpadDecoStyle::Fill, 9.0), deco(382.0, 18.0, 22.0, ScratchpadDecoStyle::Hollow, -6.0), deco(240.0, 40.0, 12.0, ScratchpadDecoStyle::Ink, 25.0),
];
const PANEL_DECOS_QUEUE: [ScratchpadDeco; 6] = [
    deco(242.0, 12.0, 28.0, ScratchpadDecoStyle::Fill, -8.0), deco(278.0, -10.0, 40.0, ScratchpadDecoStyle::Image, 12.0), deco(326.0, 18.0, 24.0, ScratchpadDecoStyle::Wire, -20.0),
    deco(356.0, -6.0, 22.0, ScratchpadDecoStyle::Ink, 16.0), deco(380.0, 26.0, 18.0, ScratchpadDecoStyle::Hollow, 0.0), deco(254.0, -12.0, 14.0, ScratchpadDecoStyle::Fill, 24.0),
];
const PANEL_DECOS_COMMENTS: [ScratchpadDeco; 6] = [
    deco(244.0, -8.0, 30.0, ScratchpadDecoStyle::Fill, 0.0), deco(282.0, 16.0, 26.0, ScratchpadDecoStyle::Wire, 0.0), deco(314.0, -10.0, 38.0, ScratchpadDecoStyle::Image, 0.0),
    deco(358.0, 20.0, 22.0, ScratchpadDecoStyle::Hollow, 0.0), deco(378.0, -12.0, 28.0, ScratchpadDecoStyle::Ink, 0.0), deco(250.0, 34.0, 14.0, ScratchpadDecoStyle::Fill, 0.0),
];

/// 左缘面板顶上信息条的固定装饰（设计稿搬过来的那组）。
pub fn scratchpad_panel_band_decos(tab: &str) -> &'static [ScratchpadDeco] {
    match tab {
        "notes" => &PANEL_DECOS_NOTES,
        "history" => &PANEL_DECOS_HISTORY,
        "queue" => &PANEL_DECOS_QUEUE,
        "comments" => &PANEL_DECOS_COMMENTS,
        _ => &[],
    }
}

/// 几何体在 size × size 方框里的多边形（圆用 36 边形近似）；「》」是两个分开
/// 的粗尖角；「」是左上、右下两个直角。
pub fn scratchpad_shape_polygons(kind: ScratchpadShapeKind, size: f64) -> Vec<Vec<(f64, f64)>> {
    match kind {
        ScratchpadShapeKind::Circle => {
            let r = size / 2.0;
            vec![(0..36)
                .map(|k| {
                    let angle = (k as f64 / 36.0) * std::f64::consts::PI * 2.0;
                    (r + r * angle.cos(), r + r * angle.sin())
                })
                .collect()]
        }
        ScratchpadShapeKind::Tri => vec![vec![(size / 2.0, 0.0), (size, size), (0.0, size)]],
        ScratchpadShapeKind::Bracket => {
            // 两笔粗 0.2、长 0.56 / 0.72（设计稿 G 组的 bracket）。
            let stroke = size * 0.2;
            let arm = size * 0.56;
            let leg = size * 0.72;
            vec![
                vec![(0.0, 0.0), (arm, 0.0), (arm, stroke), (stroke, stroke), (stroke, leg), (0.0, leg)],
                vec![
                    (size, size), (size - arm, size), (size - arm, size - stroke),
                    (size - stroke, size - stroke), (size - stroke, size - leg), (size, size - leg),
                ],
            ]
        }
        ScratchpadShapeKind::Chev => {
            let thickness = size * 0.22;
            let width = size * 0.56;
            let chevron = |dx: f64| -> Vec<(f64, f64)> {
                vec![
                    (dx, 0.0), (dx + thickness, 0.0), (dx + width, size / 2.0),
                    (dx + thickness, size), (dx, size), (dx + width - thickness, size / 2.0),
                ]
            };
            vec![chevron(0.0), chevron(size - width)]
        }
    }
}

fn fixed(value: f64) -> String {
    // Number(value.toFixed(2)): trims trailing zeros the JS-number way.
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".to_owned() } else { text.to_owned() }
}

/// 同一组多边形写成一条 SVG path（M … Z M … Z）。
pub fn scratchpad_shape_path(kind: ScratchpadShapeKind, size: f64) -> String {
    let mut out = String::new();
    for polygon in scratchpad_shape_polygons(kind, size) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push('M');
        for (index, (x, y)) in polygon.iter().enumerate() {
            if index > 0 {
                out.push_str(" L");
            }
            let _ = write!(out, "{} {}", fixed(*x), fixed(*y));
        }
        out.push_str(" Z");
    }
    out
}

/// 把一张封面裁成这个几何体的 CSS clip-path。
pub fn scratchpad_shape_clip_path(kind: ScratchpadShapeKind, size: f64) -> String {
    if kind == ScratchpadShapeKind::Circle {
        "circle(50%)".to_owned()
    } else {
        format!("path('{}')", scratchpad_shape_path(kind, size))
    }
}
