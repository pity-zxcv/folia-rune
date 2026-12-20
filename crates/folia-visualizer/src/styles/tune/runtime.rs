// The per-widget tune runtime: scene-clock state, lyric planning, the grid pass input,
// the actor sprite and the lyric banner sprites for one display frame.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::Instant;

use folia_core::AnimationIntensity;

use crate::Scene;
use crate::seed_hash::hash_seed;

use super::actor::paint_actor;
use super::canvas::PixelCanvas;
use super::decorations::{accents, decorate};
use super::effects::draw_effects;
use super::grid::Grid;
use super::keywords::{Tones, keyword_tones};
use super::lyrics::{
    Banner, FallbackGlyph, LyricLayout, LyricPlan, PixelFont, clear_lyrics, layout_lyrics, plan_lyrics, prepare_lyrics,
};
use super::mood::{BeatKind, BeatMark, Hearing, Mood, REST, lyric_cues};
use super::pet::{Doing, Pet, PetInput};
use super::scenes::draw_scene;
use super::stage::{Stage, act_at};
use super::tricks::perform;
use super::tuning::{Character, SceneChoice, normalize_character, normalize_scene};

const SCENE_FPS: f64 = 30.0;
const SCALE: f64 = 4.0;

pub static FONT_BYTES: &[u8] = include_bytes!("fonts/fusion-pixel-10px.fpx");

/** Rasterize one missing character like upstream's 32×32 sans-serif canvas fallback. */
fn canvas_fallback(ch: char, rows: usize, baseline: usize) -> Option<FallbackGlyph> {
    use folia_render_text::cosmic_text::{Align, Attrs, Buffer, Family, Metrics, Shaping, SwashCache};
    use folia_render_text::font_system;

    if rows > 32 || baseline == 0 {
        return None;
    }
    let mut masks = vec![0u16; rows];
    let mut fonts = font_system().write().unwrap_or_else(std::sync::PoisonError::into_inner);
    let system = &mut *fonts;
    let mut swash = SwashCache::new();
    let size = baseline as f32;
    let text = ch.to_string();
    let attrs = Attrs::new().family(Family::SansSerif);
    let mut buffer = Buffer::new(system, Metrics::new(size, size));
    let placed = {
        let mut view = buffer.borrow_with(system);
        view.set_size(None, None);
        view.set_text(&text, &attrs, Shaping::Advanced, Some(Align::Left));
        view.shape_until_scroll(true);
        view.layout_runs()
            .flat_map(|run| {
                let line_y = run.line_y;
                run.glyphs.iter().map(move |glyph| (glyph.physical((0.0, line_y), 1.0), glyph.w)).collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    let measured = placed.iter().map(|(_, advance)| *advance).sum::<f32>();
    let width = measured.round().max(1.0).min(16.0) as usize;
    for (physical, _) in placed {
        let Some(image) = swash.get_image(system, physical.cache_key).as_ref() else { continue };
        let place = image.placement;
        let x0 = physical.x as f32 + place.left as f32;
        let y0 = baseline as f32 - place.top as f32;
        for row in 0..place.height as i32 {
            for column in 0..place.width as i32 {
                let x = (x0 + column as f32).round() as i32;
                let y = (y0 + row as f32).round() as i32;
                if x < 0 || x >= width as i32 || y < 0 || y >= rows as i32 {
                    continue;
                }
                let alpha = image.data[(row * place.width as i32 + column) as usize];
                if alpha > 110 {
                    masks[y as usize] |= 0x8000u16 >> x;
                }
            }
        }
    }
    masks.iter().any(|mask| *mask != 0).then(|| FallbackGlyph { width: width + 1, rows: masks })
}

pub fn font() -> PixelFont {
    PixelFont::with_fallback(FONT_BYTES, canvas_fallback).expect("embedded tune font is valid")
}

fn character_name(character: Character) -> &'static str {
    match character {
        Character::Original => "original",
        Character::Chatgpt => "chatgpt",
        Character::Claude => "claude",
        Character::Deepseek => "deepseek",
        Character::Gemini => "gemini",
        Character::Folia => "folia",
        Character::Kimi => "kimi",
        Character::Glm => "glm",
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub paper: [f64; 3],
    pub ink: [f64; 3],
    pub light: bool,
}

/** Upstream rounds theme font weights to tens after clamping to 100..=900. */
fn tune_font_weight(theme: &folia_core::Theme) -> f64 {
    let raw = f64::from(theme.font_weight.unwrap_or(500).clamp(100, 900));
    (raw / 10.0).round() * 10.0
}

pub fn palette(theme: &folia_core::Theme) -> Palette {
    let paper = [
        f64::from(theme.background.r) / 255.0,
        f64::from(theme.background.g) / 255.0,
        f64::from(theme.background.b) / 255.0,
    ];
    let ink =
        [f64::from(theme.primary.r) / 255.0, f64::from(theme.primary.g) / 255.0, f64::from(theme.primary.b) / 255.0];
    let luma = 0.2126 * paper[0] + 0.7152 * paper[1] + 0.0722 * paper[2];
    Palette { paper, ink, light: luma > 0.5 }
}

#[derive(Clone, Debug)]
pub struct SpriteImage {
    pub key: u64,
    pub width: u32,
    pub height: u32,
    pub pixels: Arc<Vec<u8>>,
}

#[derive(Clone, Debug)]
pub struct SpriteDraw {
    pub image: SpriteImage,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub u0: f32,
    pub u1: f32,
    pub alpha: f32,
}

#[derive(Clone, Debug)]
pub struct TuneFrame {
    pub cols: u32,
    pub rows: u32,
    pub grid: Arc<Vec<u8>>,
    pub paper: [f32; 3],
    pub ink: [f32; 3],
    pub accent: [f32; 3],
    pub light: bool,
    pub transparent: bool,
    pub prism: bool,
    pub weight: f32,
    pub font_weight: u16,
    pub actor: SpriteImage,
    pub actor_x: f32,
    pub actor_y: f32,
    pub actor_scale: f32,
    pub actor_anchor: f32,
    pub sprites: Vec<SpriteDraw>,
}

fn active_line(lines: &[folia_core::Line], time: f64) -> isize {
    folia_lyrics::active_line(lines, time).map_or(-1, |index| index as isize)
}

fn banner_key(item: &Banner, tones_key: &str, weight: f64) -> u64 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    item.index().hash(&mut hash);
    item.spawn.to_bits().hash(&mut hash);
    item.start().to_bits().hash(&mut hash);
    item.width().to_bits().hash(&mut hash);
    item.letters().len().hash(&mut hash);
    tones_key.hash(&mut hash);
    weight.to_bits().hash(&mut hash);
    hash.finish()
}

/** The whole-pixel banner sheet, mirroring `paintBanner` in lyricLayer.ts. */
fn paint_banner(item: &Banner, height: i32, weight: f64, tones: &mut Tones) -> SpriteImage {
    let rows = 2 * height;
    let width = (item.width() * SCALE + SCALE).max(1.0).round() as usize;
    let pixel_height = (rows as f64 * SCALE).max(1.0).round() as usize;
    let mut pixels = vec![0u8; width * pixel_height * 4];
    let colors = tones.of(item);
    let extend = (weight * SCALE).round() as i32;
    for (index, letter) in item.letters().iter().enumerate() {
        let color = colors.as_ref().map(|list| list[index]).unwrap_or(tones.ink);
        let mut bits = Vec::new();
        for &(x, row, block) in &letter.glyph.pixels {
            if block != 254 {
                bits.push((x, row * 2));
            }
            if block != 253 {
                bits.push((x, row * 2 + 1));
            }
        }
        let has = |x: i32, y: i32| bits.iter().any(|&(bx, by)| bx == x && by == y);
        for &(x, y) in &bits {
            let end = !has(x + 1, y);
            let run = if end { (SCALE as i32 + extend).max(1) } else { SCALE as i32 };
            let base_x = ((letter.offset + x as f64) * SCALE).round() as i32;
            let base_y = y * SCALE as i32;
            for dy in 0..SCALE as i32 {
                for dx in 0..run {
                    let px = base_x + dx;
                    let py = base_y + dy;
                    if px >= 0 && py >= 0 && (px as usize) < width && (py as usize) < pixel_height {
                        let at = (py as usize * width + px as usize) * 4;
                        pixels[at] = ((color >> 16) & 255) as u8;
                        pixels[at + 1] = ((color >> 8) & 255) as u8;
                        pixels[at + 2] = (color & 255) as u8;
                        pixels[at + 3] = 255;
                    }
                }
            }
        }
    }
    SpriteImage {
        key: banner_key(item, &tones.key, weight),
        width: width as u32,
        height: pixel_height as u32,
        pixels: Arc::new(pixels),
    }
}

struct Felt {
    pose: super::mood::Pose,
    trick: Option<Doing>,
    beat: f64,
    hold: bool,
}

pub struct Runtime {
    elapsed: f64,
    walk: f64,
    holding: bool,
    mood: Mood,
    cues: Vec<super::mood::Cue>,
    pet: Pet,
    pet_now: f64,
    since: f64,
    seed: String,
    scene: usize,
    previous: usize,
    changed: Option<Instant>,
    prepared: Vec<super::lyrics::Prepared>,
    font: PixelFont,
    grid: Grid,
    back: Grid,
    plan: LyricPlan,
    key: String,
    tones: Tones,
    tones_keyed: bool,
    tones_theme_key: u64,
    palette: Palette,
    banner_cache: HashMap<u64, SpriteImage>,
    screen_height: f64,
    actor_sprite: Option<(SpriteImage, i32)>,
    actor_serial: u64,
    last_stage: Option<Stage>,
    last_beat: f64,
    last_instant: Option<Instant>,
    last_paused: bool,
    last_time: f64,
    force_frame: bool,
    force_key: u64,
}

fn force_key(scene: &Scene<'_>, character: Character, choice: SceneChoice, keyed: bool, active: isize) -> u64 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    scene.layout_key().hash(&mut hash);
    character_name(character).hash(&mut hash);
    choice.scene_index().hash(&mut hash);
    keyed.hash(&mut hash);
    active.hash(&mut hash);
    scene.paused.hash(&mut hash);
    scene.static_mode.hash(&mut hash);
    scene.daylight.hash(&mut hash);
    scene.transparent.hash(&mut hash);
    scene.font_scale.to_bits().hash(&mut hash);
    tune_font_weight(scene.theme).to_bits().hash(&mut hash);
    hash.finish()
}

impl Runtime {
    pub fn new(scene: &Scene<'_>, size: folia_visualizer_core::core::Size) -> Self {
        let font = font();
        let prepared = prepare_lyrics(&scene.lyrics.lines, &font);
        let mut runtime = Self {
            elapsed: 0.0,
            walk: 0.0,
            holding: false,
            mood: Mood::new(),
            cues: lyric_cues(&scene.lyrics.lines),
            pet: Pet::new(hash_seed(&format!("{}:pet", scene.seed))),
            pet_now: 0.0,
            since: f64::INFINITY,
            seed: scene.seed.to_string(),
            scene: 0,
            previous: 0,
            changed: None,
            prepared,
            font,
            grid: Grid::new(1, 1),
            back: Grid::new(1, 1),
            plan: LyricPlan { items: Vec::new(), speed: 1.0, height: 1, lanes: 1 },
            key: String::new(),
            tones: Tones::plain(0xffffff),
            tones_keyed: true,
            tones_theme_key: 0,
            palette: palette(scene.theme),
            banner_cache: HashMap::new(),
            screen_height: size.height.max(1.0) as f64,
            actor_sprite: None,
            actor_serial: 0,
            last_stage: None,
            last_beat: 0.0,
            last_instant: None,
            last_paused: scene.paused,
            last_time: scene.time,
            force_frame: false,
            force_key: 0,
        };
        runtime.pick(scene_id(scene.seed, tuning(scene).1));
        runtime.refresh(scene, size);
        // createRuntime starts Pixi's ticker only after the creation refresh; a paused
        // runtime never starts it. Pixi's `_requestIfNeeded` stamps `lastTime` here.
        runtime.last_instant = if scene.paused { None } else { Some(Instant::now()) };
        runtime
    }

    pub fn shown_scene(&self) -> usize {
        self.scene
    }

    fn pick(&mut self, next: usize) {
        if next == self.scene {
            return;
        }
        self.previous = self.scene;
        self.scene = next;
        self.changed = Some(Instant::now());
        self.force_frame = true;
    }

    fn swap(&mut self, scene: &Scene<'_>) {
        self.seed = scene.seed.to_string();
        self.pick(scene_id(scene.seed, tuning(scene).1));
        self.prepared = prepare_lyrics(&scene.lyrics.lines, &self.font);
        self.cues = lyric_cues(&scene.lyrics.lines);
        self.mood.reset();
        self.pet.reset(Some(hash_seed(&format!("{}:pet", scene.seed))));
        self.tones =
            keyword_tones(scene.theme, &scene.lyrics.lines, self.palette.paper, self.palette.ink, tuning(scene).2);
        self.banner_cache.clear();
        // Upstream replans the new song on the existing grid but does not reset the
        // scene-clock cadence or force a view rebuild when the size is unchanged.
        let rows = self.grid.rows.max(1) as f64;
        let top = (f64::from(scene.harmony_reserve_top) / (self.screen_height / rows)).ceil() as i32;
        self.plan = plan_lyrics(&self.prepared, &self.grid, self.font.height, top);
        // Upstream's swap ends in refresh(), whose direct frame(true) redraws even inside the
        // normal 30fps cadence. That forced frame does not advance or reset the scene clock.
        self.force_frame = true;
    }

    fn resize(&mut self, scene: &Scene<'_>, size: folia_visualizer_core::core::Size) {
        let w = size.width.max(1.0) as f64;
        let h = size.height.max(1.0) as f64;
        let weight = tune_font_weight(scene.theme);
        let scale = f64::from(scene.font_scale).clamp(0.65, 1.35);
        let cell = (w / 380.0).max(h / 360.0).max(w.min(h) * scale / 120.0);
        let cols = (w / cell).round().max(1.0) as usize;
        let rows = (h / (2.0 * cell)).round().max(1.0) as usize;
        self.screen_height = h;
        let top = (f64::from(scene.harmony_reserve_top) / (h / rows as f64)).ceil() as i32;
        let next = format!("{cols}/{rows}/{weight}/{top}");
        if self.key == next && self.grid.cols == cols && self.grid.rows == rows {
            return;
        }
        self.grid = Grid::new(cols, rows);
        self.back = Grid::new(cols, rows);
        self.plan = plan_lyrics(&self.prepared, &self.grid, self.font.height, top);
        self.key = next;
        self.banner_cache.clear();
        self.force_frame = true;
    }

    fn refresh(&mut self, scene: &Scene<'_>, size: folia_visualizer_core::core::Size) {
        self.pick(scene_id(&self.seed, tuning(scene).1));
        self.resize(scene, size);
    }

    fn feel(&mut self, scene: &Scene<'_>, now: f64, dt: f64, character: Character, lift: f64) -> Felt {
        let calm = scene.theme.intensity == AnimationIntensity::Calm;
        let actor = act_at(self.scene, self.walk);
        let act = actor.act.as_str();
        let marks_storage;
        let beats = if scene.smart_beat.tune_actor_beat_playing
            && scene.smart_beat.beats.is_some_and(|beats| beats.len() > 1)
        {
            marks_storage = scene
                .smart_beat
                .beats
                .unwrap()
                .iter()
                .map(|beat| BeatMark {
                    t: beat.time,
                    kind: if beat.downbeat { BeatKind::Downbeat } else { BeatKind::Beat },
                })
                .collect::<Vec<_>>();
            Some(marks_storage.as_slice())
        } else {
            None
        };
        let moved = if scene.static_mode {
            super::mood::MoodFrame { pose: REST, beat: 0.0, hold: false, kind: super::mood::MoodKind::Idle }
        } else {
            self.mood.step(
                Hearing {
                    now,
                    dt: if scene.paused { 0.0 } else { dt },
                    power: f64::from(scene.audio.power),
                    bass: f64::from(scene.audio.bass),
                    signal: scene.audio.has_spectrum,
                    beats,
                    heard: if scene.smart_beat.heard.is_finite() { scene.smart_beat.heard } else { now },
                    lift,
                    calm,
                },
                &self.cues,
                act,
            )
        };
        if now < self.pet_now - 0.5 || now > self.pet_now + 3.0 {
            self.pet.seek();
        }
        self.pet_now = now;
        let hands = act == "listen" || act == "look";
        let index = active_line(&scene.lyrics.lines, now);
        let sung = if index >= 0 { scene.lyrics.lines.get(index as usize) } else { None };
        let line =
            sung.filter(|line| now >= line.start && now < line.end).map(|line| (index as usize, line.text.as_str()));
        let trick = self.pet.step(PetInput {
            dt: if scene.paused { 0.0 } else { dt },
            act,
            left: actor.left,
            standing: moved.kind != super::mood::MoodKind::Sit,
            busy: moved.pose.air > 0
                || ((hands || act == "guitar") && moved.kind == super::mood::MoodKind::Jump)
                || (hands
                    && (moved.kind == super::mood::MoodKind::Wave || moved.pose.arms == super::mood::Arms::Point)),
            calm,
            still: scene.static_mode,
            character: character_name(character),
            line,
        });
        Felt { pose: perform(moved.pose, trick, hands), trick, beat: moved.beat, hold: moved.hold }
    }

    /** Advance the runtime to this display frame and produce everything the GPU pass needs. */
    pub fn frame(&mut self, scene: &Scene<'_>, size: folia_visualizer_core::core::Size) -> TuneFrame {
        if self.seed != scene.seed {
            self.swap(scene);
            self.refresh(scene, size);
        } else {
            self.refresh(scene, size);
        }
        let now = scene.time.max(0.0);
        let active = active_line(&scene.lyrics.lines, now);
        let keyed = tuning(scene).2;
        let character = tuning(scene).0;
        let choice = tuning(scene).1;
        let force_key = force_key(scene, character, choice, keyed, active);
        if self.force_key != 0 && self.force_key != force_key {
            // React calls refresh() when these inputs change; that direct frame is immediate
            // but zero-dt, unlike the ticker frame that advances the scene clock.
            self.force_frame = true;
        }
        self.force_key = force_key;

        let now_instant = Instant::now();
        let pause_edge = scene.paused != self.last_paused;
        self.last_paused = scene.paused;
        let time_edge = scene.time != self.last_time;
        self.last_time = scene.time;
        // A refresh() frame bypasses Pixi's ticker: it neither consumes elapsed time nor
        // moves the ticker's last-update stamp. stop() cancels the pending animation frame,
        // and start() stamps a fresh `lastTime` in `_requestIfNeeded`; paused time therefore
        // never enters the first resumed tick.
        let forced = self.force_frame || pause_edge || time_edge && scene.paused;
        self.force_frame = false;
        if pause_edge {
            self.last_instant = if scene.paused { None } else { Some(now_instant) };
        }
        if !forced && !scene.paused {
            let delta = self
                .last_instant
                .map(|last| now_instant.saturating_duration_since(last).as_secs_f64())
                .unwrap_or(0.0)
                .min(0.1);
            self.last_instant = Some(now_instant);
            if self.since.is_finite() {
                self.since += delta;
            }
        }
        let clock_due = !forced && !scene.paused && self.since >= 1.0 / SCENE_FPS - 0.004;
        let scene_too = clock_due || forced;
        let mut dt = 0.0;
        if clock_due {
            dt = if scene.paused || self.since.is_infinite() { 0.0 } else { self.since };
            if !scene.static_mode {
                self.elapsed += dt;
                if !self.holding {
                    self.walk += dt;
                }
            }
            self.since = 0.0;
        }

        let next_palette = palette(scene.theme);
        let theme_key = scene.layout_key();
        if self.tones_keyed != keyed || self.palette != next_palette || self.tones_theme_key != theme_key {
            self.palette = next_palette;
            self.tones_keyed = keyed;
            self.tones_theme_key = theme_key;
            self.tones = keyword_tones(scene.theme, &scene.lyrics.lines, self.palette.paper, self.palette.ink, keyed);
            self.banner_cache.clear();
        }

        let layout = layout_lyrics(
            &self.plan,
            self.grid.cols as f64,
            now,
            if active < 0 { usize::MAX } else { active as usize },
        );
        let weight = tune_font_weight(scene.theme);
        if scene_too {
            if scene.paused || scene.static_mode {
                self.changed = None;
            }
            let progress = self.changed.map(|changed| changed.elapsed().as_secs_f64() / 0.8).unwrap_or(f64::INFINITY);
            // Upstream falls back to full-height bass-onset jumps whenever the effect is off
            // or its beat list is not ready; a ready list uses the user strength.
            let lift = if scene.smart_beat.tune_actor_beat_playing && scene.smart_beat.beats.is_some() {
                f64::from(scene.smart_beat.tune_actor_beat_strength)
            } else {
                1.0
            };
            let felt = self.feel(scene, now, dt, character, lift);
            self.holding = felt.hold;
            let mut actor =
                draw_scene(&mut self.grid, self.scene, self.elapsed, Some(self.walk), Some(felt.pose), felt.trick);
            decorate(&mut self.grid, &actor, character);
            draw_effects(&mut self.grid, &actor, character, felt.beat);
            if progress < 1.0 {
                let old = draw_scene(&mut self.back, self.previous, self.elapsed, Some(self.walk), Some(REST), None);
                decorate(&mut self.back, &old, character);
                self.grid.wipe(&self.back, progress);
                if progress < 0.5 {
                    actor = old;
                }
            }
            clear_lyrics(&mut self.grid, &layout, self.plan.height, 1 + (self.plan.speed / SCENE_FPS).ceil() as i32);
            self.last_beat = felt.beat;
            self.last_stage = Some(actor.clone());

            let mut canvas = PixelCanvas::new(48, 48);
            let rim = self.palette.light.then(|| {
                format!(
                    "rgb({} {} {} / 0.4)",
                    (self.palette.ink[0] * 255.0).round() as u8,
                    (self.palette.ink[1] * 255.0).round() as u8,
                    (self.palette.ink[2] * 255.0).round() as u8
                )
            });
            let anchor = paint_actor(&mut canvas, &actor, felt.beat, character, rim.as_deref());
            self.actor_serial = self.actor_serial.wrapping_add(1);
            self.actor_sprite = Some((
                SpriteImage { key: self.actor_serial, width: 48, height: 48, pixels: Arc::new(canvas.data) },
                anchor,
            ));
        }

        let stage = self
            .last_stage
            .clone()
            .unwrap_or_else(|| super::stage::stage(&self.grid, self.scene, self.elapsed, Some(self.walk), None, None));
        let (actor_image, actor_anchor) = self
            .actor_sprite
            .clone()
            .unwrap_or_else(|| (SpriteImage { key: 0, width: 1, height: 1, pixels: Arc::new(vec![0, 0, 0, 0]) }, 16));

        let width = size.width.max(1.0) as f64;
        let height = size.height.max(1.0) as f64;
        let actor_scale = width.min(height) / 115.0;
        let actor_x = (stage.x * width / self.grid.cols as f64).round() as f32;
        let actor_y = (stage.y * height / self.grid.rows as f64).round() as f32;

        let cell_width = width / self.grid.cols as f64;
        let cell_height = height / self.grid.rows as f64;
        let weight_adjust = (weight - 500.0) / 1000.0;
        let mut sprites = Vec::new();
        let mut used = Vec::new();
        for entry in layout {
            let image = self.banner_for(&entry, weight_adjust);
            used.push(image.key);
            sprites.extend(banner_sprites(&entry, image, cell_width, cell_height));
        }
        self.banner_cache.retain(|key, _| used.contains(key));

        let accent = accents(character);
        TuneFrame {
            cols: self.grid.cols as u32,
            rows: self.grid.rows as u32,
            grid: Arc::new(self.grid.data.clone()),
            paper: self.palette.paper.map(|v| v as f32),
            ink: self.palette.ink.map(|v| v as f32),
            accent: accent.map(|v| v as f32),
            light: self.palette.light,
            transparent: scene.transparent,
            prism: character == Character::Gemini,
            weight: weight_adjust as f32,
            font_weight: weight.round().clamp(100.0, 900.0) as u16,
            actor: actor_image,
            actor_x,
            actor_y,
            actor_scale: actor_scale as f32,
            actor_anchor: actor_anchor as f32,
            sprites,
        }
    }

    fn banner_for(&mut self, entry: &LyricLayout, weight: f64) -> SpriteImage {
        let key = banner_key(&entry.item, &self.tones.key, weight);
        if let Some(image) = self.banner_cache.get(&key) {
            return image.clone();
        }
        let image = paint_banner(&entry.item, self.plan.height, weight, &mut self.tones);
        self.banner_cache.insert(key, image.clone());
        image
    }
}

fn banner_sprites(entry: &LyricLayout, image: SpriteImage, cell_width: f64, cell_height: f64) -> Vec<SpriteDraw> {
    let item = &entry.item;
    let split = if entry.lit < 0 {
        0.0
    } else if entry.lit as usize >= item.letters().len() {
        item.width() + 1.0
    } else {
        item.letters()[entry.lit as usize].offset
    };
    let x = entry.left * cell_width;
    let scale_x = cell_width / SCALE;
    let scale_y = cell_height / 2.0 / SCALE;
    let mut out = Vec::new();
    for (from, to, alpha) in [(0.0, split, 1.0), (split, item.width() + 1.0, entry.light)] {
        let source_width = (to - from).max(0.0) * SCALE;
        if source_width <= 0.0 {
            continue;
        }
        out.push(SpriteDraw {
            image: image.clone(),
            x: (x + from * cell_width) as f32,
            y: item.y as f32 * cell_height as f32,
            width: (source_width * scale_x) as f32,
            height: (image.height as f64 * scale_y) as f32,
            u0: (from * SCALE / image.width as f64) as f32,
            u1: (to * SCALE / image.width as f64) as f32,
            alpha: alpha as f32,
        });
    }
    out
}

pub fn scene_id(seed: &str, choice: SceneChoice) -> usize {
    match choice.scene_index() {
        Some(index) => index,
        None => hash_seed(seed) as usize % 4,
    }
}

pub fn tuning(scene: &Scene<'_>) -> (Character, SceneChoice, bool) {
    let manifest = super::tuning::manifest();
    (
        normalize_character(Some(scene.tuning.choice(manifest, "character"))),
        normalize_scene(Some(scene.tuning.choice(manifest, "scene"))),
        scene.tuning.flag(manifest, "keywordColors"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene<'a>(
        lyrics: &'a folia_core::Lyrics,
        theme: &'a folia_core::Theme,
        audio: &'a folia_core::AudioFrame,
        paused: bool,
    ) -> Scene<'a> {
        Scene {
            render_quality: folia_core::LyricRenderQuality::default(),
            static_mode: false,
            typography: crate::Typography::default(),
            style: crate::Style::Tune,
            lyrics,
            time: 1.5,
            duration: Some(8.0),
            theme,
            daylight: false,
            smart_beat: folia_core::SmartBeat::default(),
            paused,
            font_scale: 1.0,
            seed: "tune-runtime-clock-test",
            stage: None,
            tuning: crate::Values::default(),
            backdrop: true,
            title: "Tune".into(),
            artist: "Runtime".into(),
            album: String::new(),
            portrait: None,
            automix_handoff_progress: None,
            handoff: None,
            preview: false,
            audio,
            cappella_custom: None,
            transparent: false,
            harmony_reserve_top: 0.0,
        }
    }

    #[test]
    fn pixi_restart_stamps_last_time_so_paused_time_is_not_accumulated() {
        let lyrics = folia_core::Lyrics::default();
        let theme = folia_core::Theme::MIDNIGHT;
        let audio = folia_core::AudioFrame::default();
        let size = folia_visualizer_core::core::Size::new(800.0, 600.0);
        let playing = scene(&lyrics, &theme, &audio, false);
        let mut runtime = Runtime::new(&playing, size);
        assert!(runtime.last_instant.is_some(), "an unpaused creation starts the ticker");

        runtime.since = 0.0;
        runtime.last_instant = Instant::now().checked_sub(std::time::Duration::from_secs(5));
        let paused = scene(&lyrics, &theme, &audio, true);
        runtime.frame(&paused, size);
        assert_eq!(runtime.last_instant, None, "stop() cancels the pending ticker frame");
        assert_eq!(runtime.since, 0.0, "the pause refresh is a zero-dt bypass");

        let before_resume = Instant::now();
        runtime.frame(&playing, size);
        let restarted = runtime.last_instant.expect("resume starts the ticker again");
        assert!(restarted >= before_resume, "start() stamps a fresh lastTime");
        assert_eq!(runtime.since, 0.0, "the five stopped seconds never enter the resumed cadence");
    }

    #[test]
    fn paused_creation_never_starts_the_ticker() {
        let lyrics = folia_core::Lyrics::default();
        let theme = folia_core::Theme::MIDNIGHT;
        let audio = folia_core::AudioFrame::default();
        let size = folia_visualizer_core::core::Size::new(800.0, 600.0);
        let paused = scene(&lyrics, &theme, &audio, true);
        let runtime = Runtime::new(&paused, size);
        assert_eq!(runtime.last_instant, None);
    }
}
