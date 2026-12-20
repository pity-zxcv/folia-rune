// Port of machi/scenes/kowloon/kowloonSigns.ts — the walled-city sign orchestration as pure
// logic: seeded shop-name/style assignment, atlas row packing and UV faces, paint dispatch by
// sign kind, ticker text resolution, and the per-frame neon brightness/beat-pulse drivers.
// Canvases, textures and merged meshes are represented as data; rasterization and GPU upload
// are later milestones.

use folia_core::Line;

use crate::color_math::adjust_lightness_for_contrast;
use crate::seed_hash::{Rng, hash_seed, hash01};
use crate::styles::machi::beat_fx::{BeatFrame, neon_group};
use crate::styles::machi::director::BoardTarget;
use crate::styles::machi::led_strip::{
    LedStripState, TEXTURE_HEIGHT as LED_TEXTURE_HEIGHT, TEXTURE_WIDTH as LED_TEXTURE_WIDTH,
};
use crate::styles::machi::lyric_screen::{LyricScreen, ScreenUniforms};
use crate::styles::machi::paint_ir::{MachiFont, Measure, Painter, REFERENCE_PX};
use crate::styles::machi::palette::vivid;
use crate::styles::machi::sign_raster::layout_led_strip;

use super::hologram::{HologramSwitch, HologramTarget, HologramText, resolve_hologram_text};
use super::layout::{BAR_SIGN, TICKER};
use super::sign_paint::{
    KowloonBarSignPaint, KowloonSignPaint, KowloonSignRect, KowloonSignStyle, paint_kowloon_bar_sign,
    paint_kowloon_sign,
};
use super::street::SignPlacement;

/// Shop names: vertical signs may carry an english caption; horizontal ones do not.
pub const VERTICAL_SHOPS: &[(&str, Option<&str>)] = &[
    ("義體診所", Some("CYBER CLINIC")),
    ("夜總會", Some("NIGHT CLUB")),
    ("麻雀館", None),
    ("跌打", None),
    ("大押", None),
    ("旅館", Some("HOTEL")),
    ("牙科", Some("DENTAL")),
    ("電腦維修", None),
    ("髮廊", None),
    ("找換店", None),
    ("義肢", None),
    ("桑拿", None),
];
pub const HORIZONTAL_SHOPS: &[&str] =
    &["冰室", "魚蛋粉", "卡拉OK", "當舖", "網吧", "雀館", "燒臘", "涼茶", "電子煙", "記憶交易"];
pub const NEON_COLORS: &[&str] = &["#ff4fb0", "#3fe8ff", "#ffb547", "#57ff9a", "#ff5a4a", "#b38bff"];
pub const BOX_STYLES: &[(&str, &str)] = &[
    ("#f4efe2", "#c8282c"),
    ("#ffd23f", "#1c1c1c"),
    ("#d8262c", "#fff4d6"),
    ("#1f6fd1", "#ffffff"),
    ("#18a058", "#ffffff"),
];

pub const PX_PER_METER_FINE: f64 = 300.0;
pub const PX_PER_METER_SHOP: f64 = 220.0;
pub const ATLAS_WIDTH: f64 = 2048.0;
pub const ATLAS_PAD: f64 = 6.0;
/// Material slots: (broken-tube group, beat group). Group 0 signs are steady and rotate
/// through the first three slots; groups 1 and 2 are the two bad-tube sets.
pub const ATLAS_SLOTS: [(usize, usize); 5] = [(0, 0), (0, 1), (0, 2), (1, 1), (2, 2)];

/// Which painter an atlas entry uses.
#[derive(Debug, Clone, PartialEq)]
pub enum AtlasPaintKind {
    Bar,
    Artist,
    Fixed { text: String, caption: Option<String>, vertical: bool, style: KowloonSignStyle },
}

/// One atlas entry before/after packing. `group` is the electrical group (0 steady, 1/2 bad
/// tube groups); `slot` is the material slot after the steady round-robin.
#[derive(Debug, Clone, PartialEq)]
pub struct AtlasEntry {
    pub placement: SignPlacement,
    pub rect: KowloonSignRect,
    pub group: usize,
    pub fine: bool,
    pub kind: AtlasPaintKind,
    pub slot: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtlasSize {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PackedAtlas {
    pub rects: Vec<KowloonSignRect>,
    pub height: f64,
}

/// Row packing: tall entries first, wrap when the row would cross ATLAS_WIDTH, final height
/// rounded up to a multiple of four pixels.
pub fn pack_atlas(sizes: &[AtlasSize]) -> PackedAtlas {
    let mut order: Vec<(usize, AtlasSize)> = sizes.iter().copied().enumerate().collect();
    order.sort_by(|(_, a), (_, b)| b.height.partial_cmp(&a.height).unwrap_or(std::cmp::Ordering::Equal));
    let mut rects = vec![KowloonSignRect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 }; sizes.len()];
    let mut x = ATLAS_PAD;
    let mut y = ATLAS_PAD;
    let mut row = 0.0;
    for (index, size) in order {
        if x + size.width + ATLAS_PAD > ATLAS_WIDTH {
            x = ATLAS_PAD;
            y += row + ATLAS_PAD;
            row = 0.0;
        }
        rects[index] = KowloonSignRect { x, y, width: size.width, height: size.height };
        x += size.width + ATLAS_PAD;
        row = row.max(size.height);
    }
    PackedAtlas { rects, height: ((y + row + ATLAS_PAD) / 4.0).ceil() * 4.0 }
}

/// A plane face in world space plus its atlas UVs. Corner/UV order follows three.js
/// PlaneGeometry: top-left, top-right, bottom-left, bottom-right.
#[derive(Debug, Clone, PartialEq)]
pub struct AtlasFace {
    pub corners: [[f64; 3]; 4],
    pub uvs: [[f64; 2]; 4],
}

pub fn atlas_face(placement: &SignPlacement, rect: &KowloonSignRect, atlas_height: f64) -> AtlasFace {
    let u0 = rect.x / ATLAS_WIDTH;
    let u1 = (rect.x + rect.width) / ATLAS_WIDTH;
    let v_top = 1.0 - rect.y / atlas_height;
    let v_bottom = 1.0 - (rect.y + rect.height) / atlas_height;
    let local = [
        (-placement.width / 2.0, placement.height / 2.0),
        (placement.width / 2.0, placement.height / 2.0),
        (-placement.width / 2.0, -placement.height / 2.0),
        (placement.width / 2.0, -placement.height / 2.0),
    ];
    let base_uv = [(u0, v_top), (u1, v_top), (u0, v_bottom), (u1, v_bottom)];
    let (sin, cos) = placement.rotation_y.sin_cos();
    let mut corners = [[0.0; 3]; 4];
    let mut uvs = [[0.0; 2]; 4];
    for index in 0..4 {
        let (lx, ly) = local[index];
        corners[index] =
            [placement.position[0] + lx * cos, placement.position[1] + ly, placement.position[2] - lx * sin];
        uvs[index] = [base_uv[index].0, base_uv[index].1];
    }
    AtlasFace { corners, uvs }
}

/// One merged material slot: names mirror the original material/mesh names.
#[derive(Debug, Clone, PartialEq)]
pub struct AtlasSlotPlan {
    pub group: usize,
    pub beat: usize,
    pub material_name: String,
    pub mesh_name: String,
    pub faces: Vec<AtlasFace>,
}

/// The atlas as pure texture+cutout data.
#[derive(Debug, Clone, PartialEq)]
pub struct AtlasPlan {
    pub width: f64,
    pub height: f64,
    pub entries: Vec<AtlasEntry>,
    pub slots: Vec<AtlasSlotPlan>,
}

fn take<T>(pool: &mut Vec<T>, random: &mut Rng) -> T {
    let index = (random.next() * pool.len() as f64).floor() as usize;
    pool.remove(index.min(pool.len() - 1))
}

fn neon_style(random: &mut Rng) -> KowloonSignStyle {
    let color = NEON_COLORS[(random.next() * NEON_COLORS.len() as f64).floor() as usize];
    let border = if random.next() < 0.5 {
        color
    } else {
        NEON_COLORS[(random.next() * NEON_COLORS.len() as f64).floor() as usize]
    };
    KowloonSignStyle::neon(color, border)
}

fn box_style(random: &mut Rng) -> KowloonSignStyle {
    let (background, ink) = BOX_STYLES[(random.next() * BOX_STYLES.len() as f64).floor() as usize];
    KowloonSignStyle::light_box(background, ink)
}

struct EntrySeed {
    placement: SignPlacement,
    group: usize,
    fine: bool,
    kind: AtlasPaintKind,
}

/// Build the seeded entries, pack the atlas, and split faces into the five material slots.
/// The draw order and RNG call order match the original constructor exactly.
pub fn build_atlas_plan(seed: &str, bar_sign: SignPlacement, boards: &[SignPlacement]) -> AtlasPlan {
    let mut random = Rng::from_str(&format!("kowloon:signs:{seed}"));
    let mut vertical_pool: Vec<(&str, Option<&str>)> = VERTICAL_SHOPS.to_vec();
    let mut horizontal_pool: Vec<&str> = HORIZONTAL_SHOPS.to_vec();
    let mut entries: Vec<EntrySeed> =
        vec![EntrySeed { placement: bar_sign, group: 0, fine: true, kind: AtlasPaintKind::Bar }];
    for board in boards {
        if board.role == "artist" {
            entries.push(EntrySeed { placement: *board, group: 0, fine: true, kind: AtlasPaintKind::Artist });
            continue;
        }
        let (text, caption, style) = if board.role == "billboard" {
            ("九龍城寨".to_string(), None, KowloonSignStyle::neon("#ff4a5a", "#3fe8ff"))
        } else if board.role == "stall" {
            ("大牌檔".to_string(), None, KowloonSignStyle::light_box("#f3ead6", "#c6282c"))
        } else if board.vertical {
            let (text, caption) = take(&mut vertical_pool, &mut random);
            (
                text.to_string(),
                caption.map(str::to_string),
                if random.next() < 0.55 { neon_style(&mut random) } else { box_style(&mut random) },
            )
        } else {
            (
                take(&mut horizontal_pool, &mut random).to_string(),
                None,
                if random.next() < 0.6 { neon_style(&mut random) } else { box_style(&mut random) },
            )
        };
        let broken = board.role == "shop" && matches!(&style, KowloonSignStyle::Neon { .. }) && random.next() < 0.45;
        let group = if broken { 1 + (random.next() * 2.0).floor() as usize } else { 0 };
        entries.push(EntrySeed {
            placement: *board,
            group,
            fine: board.role == "billboard",
            kind: AtlasPaintKind::Fixed { text, caption, vertical: board.vertical, style },
        });
    }
    let sizes: Vec<AtlasSize> = entries
        .iter()
        .map(|entry| {
            let density = if entry.fine { PX_PER_METER_FINE } else { PX_PER_METER_SHOP };
            AtlasSize {
                width: (entry.placement.width * density).round(),
                height: (entry.placement.height * density).round(),
            }
        })
        .collect();
    let packed = pack_atlas(&sizes);
    let mut result: Vec<AtlasEntry> = entries
        .into_iter()
        .enumerate()
        .map(|(index, entry)| AtlasEntry {
            placement: entry.placement,
            rect: packed.rects[index],
            group: entry.group,
            fine: entry.fine,
            kind: entry.kind,
            slot: 0,
        })
        .collect();
    let mut slots: Vec<AtlasSlotPlan> = ATLAS_SLOTS
        .iter()
        .map(|(group, beat)| AtlasSlotPlan {
            group: *group,
            beat: *beat,
            material_name: format!("machi:glow:neon{group}-{beat}"),
            mesh_name: format!("Neon/{group}-{beat}"),
            faces: Vec::new(),
        })
        .collect();
    let mut steady = 0usize;
    for entry in &mut result {
        let slot = if entry.group == 0 {
            let slot = steady % 3;
            steady += 1;
            slot
        } else {
            ATLAS_SLOTS.iter().position(|(group, _)| *group == entry.group).unwrap()
        };
        entry.slot = slot;
        let face = atlas_face(&entry.placement, &entry.rect, packed.height);
        slots[slot].faces.push(face);
    }
    AtlasPlan { width: ATLAS_WIDTH, height: packed.height, entries: result, slots }
}

/// The song/palette pieces sign painting needs (theme objects themselves live upstream).
#[derive(Debug, Clone, PartialEq)]
pub struct KowloonSignContent {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub neon: String,
    pub brand0: String,
    pub board_is_light: bool,
    /// The paint IR only carries weight, but the hologram repaint key uses the family stack too.
    pub font_stack: String,
    pub font: MachiFont,
}

impl KowloonSignContent {
    pub fn display_title(&self) -> &str {
        if !self.title.is_empty() {
            &self.title
        } else if !self.album.is_empty() {
            &self.album
        } else {
            "KOWLOON"
        }
    }

    pub fn display_artist(&self) -> &str {
        if !self.artist.is_empty() {
            &self.artist
        } else if !self.album.is_empty() {
            &self.album
        } else if !self.title.is_empty() {
            &self.title
        } else {
            "歌手"
        }
    }
}

/// Paint one atlas entry by kind — the Rust equivalent of the original entries' paint closures.
pub fn paint_atlas_entry(entry: &AtlasEntry, content: &KowloonSignContent, measure: &Measure) -> Painter {
    match &entry.kind {
        AtlasPaintKind::Bar => paint_kowloon_bar_sign(
            entry.rect,
            &KowloonBarSignPaint {
                font: content.font,
                title: content.display_title(),
                neon: &content.neon,
                glass: "#3fe8ff",
                mark: "#ff4fb0",
            },
            measure,
        ),
        AtlasPaintKind::Artist => {
            let background = "#f4efe2";
            let ink =
                adjust_lightness_for_contrast(&vivid(&content.brand0, 0.62, 0.3, 0.46), background, 4.5, 0.02, 50);
            let style = KowloonSignStyle::light_box(background, &ink);
            paint_kowloon_sign(
                entry.rect,
                &KowloonSignPaint {
                    font: content.font,
                    text: content.display_artist(),
                    vertical: true,
                    style: &style,
                    caption: None,
                },
                measure,
            )
        }
        AtlasPaintKind::Fixed { text, caption, vertical, style } => paint_kowloon_sign(
            entry.rect,
            &KowloonSignPaint {
                font: MachiFont { weight: 800 },
                text,
                vertical: *vertical,
                style,
                caption: caption.as_deref(),
            },
            measure,
        ),
    }
}

/// The whole atlas canvas as one painter per entry, in entry order.
pub fn paint_atlas(plan: &AtlasPlan, content: &KowloonSignContent, measure: &Measure) -> Vec<Painter> {
    plan.entries.iter().map(|entry| paint_atlas_entry(entry, content, measure)).collect()
}

/// The ticker under the screen: this line's translation; without one, title/artist and the
/// all-night kowloon loop.
pub fn resolve_kowloon_ticker_text(target: BoardTarget, lines: &[Line], title: &str, artist: &str) -> String {
    if let BoardTarget::Line(index) = target {
        if let Some(translation) =
            lines.get(index).and_then(|line| line.translation.as_deref()).map(str::trim).filter(|text| !text.is_empty())
        {
            return format!("◆ {translation}   ");
        }
    }
    let title = if title.is_empty() { "KOWLOON" } else { title };
    let artist_part = if artist.is_empty() { String::new() } else { format!(" — {artist}") };
    format!("♪ {title}{artist_part}   ◆   九龍城寨   ◆   OPEN ALL NIGHT   ◆   ")
}





/// The three electrical levels before beat grouping: steady tubes, bad group A, bad group B.
pub fn kowloon_neon_levels(
    artificial: f64,
    chorus: f64,
    flicker: f64,
    ambient_time: f64,
    static_mode: bool,
    seed: &str,
) -> [f64; 3] {
    let neon = artificial.powf(1.4) * (1.0 + 0.1 * chorus);
    let steady = neon * (0.93 + 0.07 * flicker);
    let broken = |salt: &str, offset: f64| {
        if static_mode {
            return neon;
        }
        let tube = super::super::director::resolve_flicker(ambient_time + offset, &format!("{seed}:{salt}"), 1.8);
        neon * if tube < 1.0 { 0.12 + 0.3 * (tube - 0.5) } else { 1.0 }
    };
    [steady, broken("neonA", 1.3), broken("neonB", 3.7)]
}

/// Material scalar for one atlas slot: electrical level × that slot's slow beat group.
pub fn atlas_slot_levels(levels: [f64; 3], beat: &BeatFrame) -> [f64; 5] {
    let mut out = [0.0; 5];
    for (index, (group, beat_group)) in ATLAS_SLOTS.iter().enumerate() {
        out[index] = levels[*group] * neon_group(beat, *beat_group);
    }
    out
}

/// Per-frame inputs mirrored from kowloonSigns.ts.
pub struct KowloonSignFrame {
    pub song_time: f64,
    pub ambient_time: f64,
    pub delta: f64,
    pub static_mode: bool,
    pub chorus: f64,
    pub audio: f64,
    pub flicker: f64,
    pub artificial: f64,
    pub daylight: f64,
    pub beat: BeatFrame,
}

/// Hologram uniforms produced here; its color is resolved by the material/color-blend layer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KowloonHologramFrame {
    pub time: f64,
    pub level: f64,
    pub glitch: f64,
    pub paint_pending: bool,
}

/// Everything the raster/GPU layer needs for one frame.
pub struct KowloonSignsFrame {
    pub screen: ScreenUniforms,
    pub ticker_scroll: f64,
    pub ticker_speed: f64,
    pub ticker_brightness: f64,
    pub ticker_text: Option<String>,
    pub neon_levels: [f64; 3],
    pub atlas_levels: [f64; 5],
    pub hologram: KowloonHologramFrame,
}

/// The pure-state sign orchestrator: lyric screen pool, LED ticker, hologram text switching,
/// and the sign atlas canvas IR.
pub struct KowloonSigns {
    pub atlas: AtlasPlan,
    pub atlas_paint: Vec<Painter>,
    pub screen: LyricScreen,
    pub ticker: LedStripState,
    hologram_switch: HologramSwitch,
    hologram_key: String,
    hologram_pending: Option<(HologramText, MachiFont)>,
    pub hologram_text: Option<HologramText>,
    content: Option<KowloonSignContent>,
    pub card_title: String,
    pub card_subtitle: String,
    board_target: Option<BoardTarget>,
    board_show_text: bool,
    lines: Vec<Line>,
    ticker_dirty: bool,
    seed: String,
    ticker_aspect: f64,
    ticker_dots: f64,
}

impl KowloonSigns {
    pub fn new(seed: &str, bar_sign: SignPlacement, boards: &[SignPlacement], ticker_aspect: f64) -> Self {
        KowloonSigns {
            atlas: build_atlas_plan(seed, bar_sign, boards),
            atlas_paint: Vec::new(),
            screen: LyricScreen::new(),
            ticker: LedStripState::new(),
            hologram_switch: HologramSwitch::new(),
            hologram_key: String::new(),
            hologram_pending: None,
            hologram_text: None,
            content: None,
            card_title: "♪ KOWLOON".to_string(),
            card_subtitle: String::new(),
            board_target: None,
            board_show_text: true,
            lines: Vec::new(),
            ticker_dirty: true,
            seed: seed.to_string(),
            ticker_aspect,
            ticker_dots: 9.0,
        }
    }

    /// Content/theme change: repaint the atlas IR and invalidate every dependent texture.
    pub fn set_content(&mut self, content: KowloonSignContent, measure: &Measure) {
        self.atlas_paint = paint_atlas(&self.atlas, &content, measure);
        self.card_title = format!("♪ {}", if content.title.is_empty() { "KOWLOON" } else { content.title.as_str() });
        self.card_subtitle = if !content.artist.is_empty() { content.artist.clone() } else { content.album.clone() };
        self.screen.invalidate();
        self.ticker.invalidate();
        self.hologram_key.clear();
        self.ticker_dirty = true;
        self.content = Some(content);
        // LyricScreen.setContent repaints the currently visible target immediately after the
        // texture pool invalidation.
        if let Some(target) = self.board_target {
            self.screen.show(target, self.board_show_text, true);
        }
    }

    fn set_hologram_text(&mut self, text: HologramText, font: MachiFont, immediate: bool) -> bool {
        let stack = self.content.as_ref().map(|content| content.font_stack.as_str()).unwrap_or("");
        let key = format!("{}|{}|{}|{}", text.label, text.text, stack, font.weight);
        if key == self.hologram_key {
            return false;
        }
        self.hologram_key = key;
        self.hologram_switch.begin(immediate);
        if immediate {
            self.hologram_text = Some(text);
            self.hologram_pending = None;
        } else {
            self.hologram_pending = Some((text, font));
        }
        true
    }

    /// Show a board target, mirroring it to the hologram (or the card when text is hidden).
    pub fn show_board(
        &mut self,
        target: BoardTarget,
        lines: &[Line],
        immediate: bool,
        show_text: bool,
    ) -> Option<usize> {
        self.lines = lines.to_vec();
        self.board_target = Some(target);
        self.board_show_text = show_text;
        self.ticker_dirty = true;
        let slot = self.screen.show(target, show_text, immediate);
        if let Some(content) = self.content.clone() {
            let hologram_target = if show_text {
                match target {
                    BoardTarget::Line(index) => HologramTarget::Line(index),
                    BoardTarget::Card => HologramTarget::Card,
                }
            } else {
                HologramTarget::Card
            };
            let text = resolve_hologram_text(hologram_target, lines, &content.title, &content.artist);
            self.set_hologram_text(text, content.font, immediate);
        }
        slot
    }

    pub fn preheat(&mut self, target: BoardTarget, show_text: bool) -> Option<(usize, bool)> {
        self.screen.preheat(target, show_text)
    }

    /// Advance all per-frame drivers. Measurement is used only when the ticker text changes.
    pub fn update(&mut self, frame: &KowloonSignFrame, measure: &Measure) -> Option<KowloonSignsFrame> {
        let content = self.content.clone()?;
        let screen = self.screen.update(
            frame.song_time,
            frame.delta,
            frame.static_mode,
            frame.chorus,
            frame.audio,
            content.board_is_light,
        );
        let chorus = self.screen.chorus();
        let mut ticker_text = None;
        if self.ticker_dirty {
            if let Some(target) = self.board_target {
                self.ticker_dirty = false;
                let text = resolve_kowloon_ticker_text(target, &self.lines, &content.title, &content.artist);
                let layout = layout_led_strip(LED_TEXTURE_WIDTH, LED_TEXTURE_HEIGHT, measure(&text), REFERENCE_PX);
                self.ticker.set_text(&text, layout.used_width, self.ticker_dots, self.ticker_aspect);
                ticker_text = Some(text);
            }
        }
        let ticker_speed = 0.8 + 0.4 * chorus;
        let ticker_scroll = self.ticker.update(frame.delta, ticker_speed, frame.static_mode);
        let neon_levels = kowloon_neon_levels(
            frame.artificial,
            chorus,
            frame.flicker,
            frame.ambient_time,
            frame.static_mode,
            &self.seed,
        );
        let atlas_levels = atlas_slot_levels(neon_levels, &frame.beat);
        let (glitch, paint_pending) = self.hologram_switch.tick(frame.delta, frame.static_mode);
        if paint_pending {
            if let Some((text, _)) = self.hologram_pending.take() {
                self.hologram_text = Some(text);
            }
        }
        let hologram = KowloonHologramFrame {
            time: if frame.static_mode { 0.0 } else { frame.ambient_time },
            level: (0.3 + 0.7 * (1.0 - frame.daylight)) * (0.9 + 0.1 * frame.flicker) * (1.0 + 0.15 * chorus),
            glitch,
            paint_pending,
        };
        Some(KowloonSignsFrame {
            screen,
            ticker_scroll,
            ticker_speed,
            ticker_brightness: LedStripState::brightness(frame.audio),
            ticker_text,
            neon_levels,
            atlas_levels,
            hologram,
        })
    }

    pub fn busy(&self) -> bool {
        self.screen.busy() || self.hologram_switch.busy()
    }
}

/// The bar sign placement from the layout table (useful with `build_street`'s boards).
pub fn bar_sign_placement() -> SignPlacement {
    SignPlacement {
        position: [BAR_SIGN.0, BAR_SIGN.1, BAR_SIGN.2],
        rotation_y: 0.0,
        width: BAR_SIGN.3,
        height: BAR_SIGN.4,
        vertical: false,
        role: "bar",
    }
}

pub fn ticker_aspect() -> f64 {
    TICKER.3 / TICKER.4
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::machi::kowloon::layout::HANGING_SIGNS;
    use crate::styles::machi::kowloon::street::build_street;
    use crate::styles::machi::paint_ir::{PaintOp, is_cjk};

    fn fake_measure(text: &str) -> f64 {
        text.chars()
            .map(|c| {
                if is_cjk(c) {
                    REFERENCE_PX
                } else if c.is_whitespace() {
                    REFERENCE_PX * 0.3
                } else {
                    REFERENCE_PX * 0.5
                }
            })
            .sum()
    }

    fn content() -> KowloonSignContent {
        KowloonSignContent {
            title: "夜の歌".into(),
            artist: "歌手".into(),
            album: String::new(),
            neon: "#3fe8ff".into(),
            brand0: "#ff6600".into(),
            board_is_light: false,
            font_stack: "Noto Sans TC".into(),
            font: MachiFont { weight: 700 },
        }
    }

    fn line(text: &str, translation: Option<&str>) -> Line {
        Line {
            text: text.into(),
            translation: translation.map(str::to_string),
            start: 0.0,
            end: 2.0,
            ..Default::default()
        }
    }

    #[test]
    fn pack_atlas_rows_sort_by_height_and_round_height() {
        let packed = pack_atlas(&[
            AtlasSize { width: 500.0, height: 100.0 },
            AtlasSize { width: 300.0, height: 200.0 },
            AtlasSize { width: 1200.0, height: 50.0 },
            AtlasSize { width: 100.0, height: 20.0 },
        ]);
        assert_eq!(packed.rects[1].x, 6.0, "tallest first");
        assert_eq!(packed.rects[0].x, 312.0, "then the 500-wide entry");
        assert_eq!(packed.rects[2].y, 6.0, "the 1200-wide entry still fits the first row");
        assert_eq!(packed.rects[3].x, 6.0, "the last entry wraps");
        assert_eq!(packed.rects[3].y, 212.0, "second row starts below the 200px row plus padding");
        assert_eq!(packed.height, 240.0, "final height rounds up to a multiple of four");
    }

    #[test]
    fn seeded_plan_has_bar_artist_fixed_kinds_and_is_deterministic() {
        let boards = build_street("夜の歌").signs;
        let a = build_atlas_plan("seed-a", bar_sign_placement(), &boards);
        let b = build_atlas_plan("seed-a", bar_sign_placement(), &boards);
        assert_eq!(a, b, "same seed same shops/colors/packing");
        assert_eq!(a.entries.len(), boards.len() + 1);
        assert!(matches!(a.entries[0].kind, AtlasPaintKind::Bar));
        assert!(a.entries.iter().any(|entry| matches!(entry.kind, AtlasPaintKind::Artist)));
        assert!(a.entries.iter().any(|entry| matches!(entry.kind, AtlasPaintKind::Fixed { .. })));
        assert_eq!(a.entries.iter().filter(|entry| entry.fine).count(), 3, "bar, artist and roof billboard");
        assert_eq!(a.slots.len(), 5);
    }

    #[test]
    fn stable_entries_round_robin_slots_and_broken_entries_use_their_own() {
        let boards = build_street("夜の歌").signs;
        let plan = build_atlas_plan("seed-a", bar_sign_placement(), &boards);
        let steady_slots: Vec<usize> =
            plan.entries.iter().filter(|entry| entry.group == 0).map(|entry| entry.slot).collect();
        assert_eq!(&steady_slots[..3], &[0, 1, 2], "bar/artist/next steady start the round robin");
        for entry in plan.entries.iter().filter(|entry| entry.group != 0) {
            let expected = if entry.group == 1 { 3 } else { 4 };
            assert_eq!(entry.slot, expected);
        }
    }

    #[test]
    fn atlas_faces_remap_uvs_and_rotate_in_world() {
        let placement = SignPlacement {
            position: [1.0, 2.0, 3.0],
            rotation_y: std::f64::consts::FRAC_PI_2,
            width: 2.0,
            height: 1.0,
            vertical: false,
            role: "shop",
        };
        let rect = KowloonSignRect { x: 1024.0, y: 100.0, width: 512.0, height: 100.0 };
        let face = atlas_face(&placement, &rect, 200.0);
        assert_eq!(face.uvs[0], [0.5, 0.5]);
        assert_eq!(face.uvs[1], [0.75, 0.5]);
        assert_eq!(face.uvs[2], [0.5, 0.0]);
        assert!((face.corners[0][2] - 4.0).abs() < 1e-9, "+90° y rotation turns local -x toward +z");
        assert!((face.corners[0][1] - 2.5).abs() < 1e-9);
    }

    #[test]
    fn ticker_text_prefers_translation_then_falls_back_to_the_night_loop() {
        let lines = vec![line("原文", Some(" 译文 "))];
        assert_eq!(resolve_kowloon_ticker_text(BoardTarget::Line(0), &lines, "歌", "手"), "◆ 译文   ");
        let no_translation = vec![line("原文", None)];
        let fallback = resolve_kowloon_ticker_text(BoardTarget::Line(0), &no_translation, "", "");
        assert!(fallback.starts_with("♪ KOWLOON"));
        assert!(fallback.contains("九龍城寨"));
        assert!(fallback.contains("OPEN ALL NIGHT"));
    }

    #[test]
    fn neon_levels_match_steady_static_and_chorus_math() {
        let beat_input = 0.8f64.powf(1.4) * 1.1;
        let levels = kowloon_neon_levels(0.8, 1.0, 0.5, 20.0, true, "seed");
        assert!((levels[0] - beat_input * (0.93 + 0.07 * 0.5)).abs() < 1e-9);
        assert_eq!(levels[1], beat_input, "bad tubes are steady in static mode");
        assert_eq!(levels[2], beat_input);
        let animated = kowloon_neon_levels(0.8, 1.0, 1.0, 20.0, false, "seed");
        assert!(animated[1] <= beat_input + 1e-9, "broken groups never exceed the base neon level");
    }

    #[test]
    fn broken_neon_dips_below_steady_when_the_tube_flickers() {
        let mut found = None;
        for tick in 0..500 {
            let time = tick as f64 * 0.05;
            let levels = kowloon_neon_levels(1.0, 0.0, 1.0, time, false, "seed");
            if levels[1] < levels[0] * 0.9 {
                found = Some(levels);
                break;
            }
        }
        let levels = found.expect("some window flickers");
        assert!(levels[1] >= 0.0);
    }

    #[test]
    fn slot_levels_follow_electrical_group_and_beat_group() {
        let mut beat = BeatFrame::normal();
        beat.neon_groups = [1.0, 1.2, 0.8];
        let levels = atlas_slot_levels([2.0, 0.5, 0.25], &beat);
        assert_eq!(levels[0], 2.0);
        assert!((levels[1] - 2.4).abs() < 1e-9);
        assert!((levels[2] - 1.6).abs() < 1e-9);
        assert!((levels[3] - 0.6).abs() < 1e-9, "bad group A rides beat group 1");
        assert!((levels[4] - 0.2).abs() < 1e-9, "bad group B rides beat group 2");
    }

    #[test]
    fn paint_dispatch_uses_bar_artist_and_fixed_kinds() {
        let boards = build_street("夜の歌").signs;
        let plan = build_atlas_plan("seed-a", bar_sign_placement(), &boards);
        let painted = paint_atlas(&plan, &content(), &fake_measure);
        assert_eq!(painted.len(), plan.entries.len());
        assert!(
            painted[0].ops.iter().any(|op| matches!(op, PaintOp::NeonText { text, .. } if text == "夜の歌")),
            "bar title"
        );
        let artist_index = plan.entries.iter().position(|entry| matches!(entry.kind, AtlasPaintKind::Artist)).unwrap();
        assert!(
            painted[artist_index]
                .ops
                .iter()
                .any(|op| matches!(op, PaintOp::Text { text, .. } if text == "歌" || text == "手")),
            "artist lightbox stacks"
        );
    }

    #[test]
    fn orchestrator_updates_ticker_neon_and_hologram() {
        let boards = build_street("夜の歌").signs;
        let mut signs = KowloonSigns::new("seed-a", bar_sign_placement(), &boards, ticker_aspect());
        signs.set_content(content(), &fake_measure);
        assert_eq!(signs.card_title, "♪ 夜の歌");
        assert_eq!(signs.card_subtitle, "歌手");
        let lines = vec![line("今", Some("now")), line("次", None)];
        signs.show_board(BoardTarget::Line(0), &lines, true, true);
        let frame = KowloonSignFrame {
            song_time: 0.5,
            ambient_time: 10.0,
            delta: 1.0 / 60.0,
            static_mode: false,
            chorus: 0.0,
            audio: 0.5,
            flicker: 1.0,
            artificial: 1.0,
            daylight: 0.0,
            beat: BeatFrame::normal(),
        };
        let out = signs.update(&frame, &fake_measure).unwrap();
        assert_eq!(out.ticker_text.as_deref(), Some("◆ now   "));
        assert!(out.ticker_scroll > 0.0);
        assert_eq!(out.atlas_levels.len(), 5);
        assert!(out.hologram.level > 0.9, "night hologram nearly full: {}", out.hologram.level);
        assert_eq!(signs.hologram_text.as_ref().unwrap().label, "NEXT");
    }

    #[test]
    fn hanging_layout_count_matches_street_boards() {
        let boards = build_street("夜の歌").signs;
        assert_eq!(
            boards.iter().filter(|board| board.role == "shop" || board.role == "artist").count(),
            HANGING_SIGNS.len()
        );
    }
}
