// Original hanabi/scene.ts: one scene unit (a run of firework shots inside a paragraph) —
// the world rises as a whole, each shot assembled at its own height in the world with its
// fireworks, ornaments, collage, blocks and text. This is the pure-data half: the timeline,
// every shot's firework events planned at build time, the collage plans, and the per-frame
// camera/spin/rise evaluation. The pixi half — lazy rig pools, containers, filters — has no
// equivalent here: Rust re-emits primitives every frame, so "building a rig" is nothing,
// and the visible window is just a time test.
//
// Coordinate frames: the original's text view is an identity transform inside the shot
// container (verified — nothing ever sets its position/pivot/scale), so glyph anchors are
// already shot-container coordinates and toShot is the identity. The chain to screen is:
// shot-local → container at (region.cx·w, region.cy·h + worldY) → holder counter-rotated by
// −timing.spin about the frozen screen centre → world.y = rise(t) → spin rotation about the
// screen centre → stage camera transform.
use super::beatfx::{HANABI_BEAT_SHELL_LIFE, first_beat_at_or_after, resolve_hanabi_beat_shell};
use super::catalog::burst_preset;
use super::collage_plan::{
    CollageBurst, CollageLaunch, CollagePlan, CollagePlanInput, CollageRect, pick_collage_keyword, plan_shot_collage,
};
use super::color::{ColorMode, HanabiPalette, resolve_palette};
use super::ornament::{OrnamentBuilder, build_ornament};
use super::ornament_kit::{AnchorFrame, Kit, KitInput};
use super::text::GlyphAnchor;
use super::text::{LineText, LineTextOptions};
use super::timeline::{
    LAUNCH_DURATION, ShotTiming, Timeline, TimelineOptions, TimelineShot, build_timeline, plan_spin,
};
use super::types::{BurstEvent, BurstKind, BurstSpec, LaunchEvent, OrnamentLayer, PaletteRole, Profile};
use crate::seed_hash::Rng;
use folia_core::Line;
use std::sync::Arc;
/// Sung-glyph sparkles and dissolve-exit sparkles per shot, capped.
const MAX_SUNG_BURSTS: usize = 28;
const MAX_DISSOLVE_BURSTS: usize = 24;
/// The per-shot particle budget (the original's SHOT_PARTICLES).
pub const SHOT_PARTICLES: usize = 750;
/// The little spark each glyph heart gets when the exit dissolves.
fn dissolve_spark() -> BurstSpec {
    BurstSpec {
        kind: BurstKind::Botan,
        count: 10,
        radius: 0.03,
        duration: 0.65,
        colors: vec![0, 1, 2],
        trail: 0.25,
        twinkle: 0.6,
    }
}
/// The interlude volley's rotating kinds.
const BRIDGE_KINDS: [BurstKind; 8] = [
    BurstKind::Mine,
    BurstKind::Senrin,
    BurstKind::Kiku,
    BurstKind::Botan,
    BurstKind::Ring,
    BurstKind::Crossette,
    BurstKind::WillowRing,
    BurstKind::Strobe,
];
/// One shot in the unit, with its compiled profile.
pub struct SceneShot {
    pub id: String,
    pub profile: Profile,
    pub start_time: f64,
    pub end_time: f64,
    pub is_bridge: bool,
    /// The shot's text (slices stitched into one line); null for interludes.
    pub line: Option<Line>,
    /// Lent layout host: own text hidden, fireworks and ornaments as usual.
    pub text_hidden: bool,
}
/// The tuning values the scene reads (theme-tunable dials).
#[derive(Debug, Clone, Copy)]
pub struct SceneTuning {
    pub rise_speed: f64,
    pub spin: f64,
    pub collage: f64,
    pub ornament_amount: f64,
    pub spark_amount: f64,
    pub text_motion: f64,
    pub block_opacity: f64,
    /// tuning.textOnly — graphics off, only the text layer.
    pub text_only: bool,
    pub launches: bool,
    pub color_mode: ColorMode,
}
/// Theme inputs the palette and keyword colouring need.
pub struct SceneTheme {
    pub primary: u32,
    pub accent: u32,
    pub secondary: u32,
    pub background: u32,
    /// Animation intensity multiplier (calm 0.6 / normal 1 / chaotic 1.4).
    pub motion: f64,
    /// Keyword colours: lowercase word → colour, longest-match-wins order preserved.
    pub word_colors: Vec<(String, u32)>,
}
pub struct SceneOptions<'a> {
    pub width: f64,
    pub height: f64,
    pub seed: &'a str,
    pub shots: Vec<SceneShot>,
    pub start_time: f64,
    pub end_time: f64,
    /// Lyrics font scale (the project's font setting).
    pub font_scale: f64,
    pub font: folia_visualizer_core::core::Font,
    /// When the paragraph exit transition starts; the last shot's text exits after this.
    pub exit_start: Option<f64>,
    pub motifs: &'a [String],
    /// The song-opening unit: the first shot being an interlude gets the title card.
    pub opening: Option<(&'a str, Option<&'a str>)>,
    /// Theme icons popping at blooms; empty falls back to the flower.
    pub icons: &'a [String],
    /// The world spin's opening direction (1/−1, one per song); paragraph transitions turn
    /// toward it too.
    pub spin_direction: f64,
}
/// One ornament rigged for a shot: the kit (positions, sites, palette) plus the builder.
pub struct ShotOrnament {
    pub kit: Kit,
    pub builder: Box<dyn OrnamentBuilder>,
    /// True draws in front of the text, false behind it.
    pub front: bool,
    /// The visibility window start: pieces triggered by singing may begin before the entrance
    /// (negative delays) — the earlier of the two, less a small margin.
    pub from: f64,
}
/// Convert the text engine's glyph anchors into the kit's anchor frame (plain field mapping).
pub fn anchor_frames(anchors: &[GlyphAnchor]) -> Vec<AnchorFrame> {
    anchors
        .iter()
        .map(|anchor| AnchorFrame {
            x: anchor.x,
            y: anchor.y,
            size: anchor.size,
            alpha: anchor.alpha,
            blank: anchor.blank,
            sung_at: anchor.sung_at,
            sung_end: anchor.sung_end,
            landed_at: anchor.landed_at,
        })
        .collect()
}
/// The rest anchors the kit builds from: sampled at the entrance, then re-sampled after every
/// glyph landed (just before the exit) — matching the original's two-pass settle.
pub fn rest_anchors(text: &LineText, enter_at: f64, exit_at: f64) -> Vec<AnchorFrame> {
    let initial = anchor_frames(&text.anchors(enter_at));
    let landed = initial.iter().map(|anchor| anchor.landed_at).fold(enter_at, f64::max);
    let settle = (exit_at - 1e-3).min(landed + 0.05);
    if settle > enter_at { anchor_frames(&text.anchors(settle)) } else { initial }
}
/// One built shot: everything planned at build time, nothing animated yet.
pub struct BuiltShot {
    pub timing: ShotTiming,
    pub palette: HanabiPalette,
    pub line_text: Option<LineText>,
    pub bursts: Vec<BurstEvent>,
    pub launches: Vec<LaunchEvent>,
    pub collage: CollagePlan,
    /// The shot's visible window: outside it nothing exists.
    pub ornaments: Vec<ShotOrnament>,
    pub life_start: f64,
    pub life_end: f64,
    pub is_bridge: bool,
    pub text_hidden: bool,
}
pub struct HanabiScene {
    pub timeline: Timeline,
    pub shots: Vec<BuiltShot>,
    pub width: f64,
    pub height: f64,
    pub unit: f64,
    seed: String,
    pub profiles: Vec<Profile>,
    /// One persistent fireworks rig per shot: the plan cache survives across frames.
    pub fireworks: Vec<super::fireworks::Fireworks>,
    launches_on: bool,
    // Beat-shell placement cache, keyed by the beat's millisecond.
    beat_cache: std::collections::HashMap<i64, Option<BeatPlaced>>,
    beat_cache_key: u64,
}
#[derive(Clone)]
struct BeatPlaced {
    shot: usize,
    burst: BurstEvent,
    launch: Option<LaunchEvent>,
}
/// One beat-table entry the scene consumes (the caller resolves the accent gain).
#[derive(Debug, Clone, Copy)]
pub struct SceneBeat {
    pub t: f64,
    pub downbeat: bool,
    pub gain: f64,
}
fn sung_range(line: Option<&Line>) -> (Option<f64>, Option<f64>) {
    let Some(line) = line else { return (None, None) };
    let words: Vec<&folia_core::Word> = line.words.iter().filter(|word| !word.text.trim().is_empty()).collect();
    if words.is_empty() {
        return (Some(line.start), Some(line.end));
    }
    (Some(words[0].start), Some(words.iter().map(|word| word.end).fold(f64::NEG_INFINITY, f64::max)))
}
/// Take at most `max` evenly spaced items.
fn thin<T: Copy>(items: &[T], max: usize) -> Vec<T> {
    if items.len() <= max {
        return items.to_vec();
    }
    let step = items.len() as f64 / max as f64;
    (0..max).map(|k| items[(k as f64 * step).floor() as usize]).collect()
}
pub fn build_scene(options: &SceneOptions, tuning: &SceneTuning, theme: &SceneTheme) -> HanabiScene {
    let (width, height) = (options.width, options.height);
    let unit = width.min(height);
    let graphics_on = !tuning.text_only;
    let font_scale = if options.font_scale > 0.0 { options.font_scale } else { 1.0 };
    let palette_of = |role: PaletteRole| {
        resolve_palette(role, theme.primary, theme.accent, theme.secondary, theme.background, tuning.color_mode)
    };
    let keyword_color: Option<Arc<dyn Fn(&str) -> Option<u32> + Send + Sync>> = if theme.word_colors.is_empty() {
        None
    } else {
        let entries: Vec<(String, u32)> = theme
            .word_colors
            .iter()
            .map(|(w, c)| (w.trim().to_lowercase(), *c))
            .filter(|(w, _)| !w.is_empty())
            .collect();
        if entries.is_empty() {
            None
        } else {
            Some(Arc::new(move |text: &str| {
                let key = text.trim().to_lowercase();
                if key.is_empty() {
                    return None;
                }
                entries.iter().find(|(word, _)| key == *word || key.contains(word.as_str())).map(|(_, color)| *color)
            }))
        }
    };
    let timeline_shots: Vec<TimelineShot> = options
        .shots
        .iter()
        .map(|shot| {
            let (first, last) = sung_range(shot.line.as_ref());
            TimelineShot {
                start_time: shot.start_time,
                end_time: shot.end_time,
                first_sung: if shot.is_bridge { None } else { first },
                last_sung_end: if shot.is_bridge { None } else { last },
                is_bridge: shot.is_bridge,
                camera: shot.profile.camera,
            }
        })
        .collect();
    // The world spins the whole unit through: slow cruise inside shots (≈11°/s, longer shots
    // slower), flinging 34°–80° at boundaries with the rise, all multiplied by tuning.spin.
    let durations: Vec<f64> = options.shots.iter().map(|shot| shot.end_time - shot.start_time).collect();
    let mut spin_rng = Rng::from_str(&format!("{}:spin", options.seed));
    let (spin_angles, spin_drift) = plan_spin(
        &durations,
        if graphics_on { tuning.spin.max(0.0) } else { 0.0 },
        if options.spin_direction == 0.0 { 1.0 } else { options.spin_direction },
        &mut || spin_rng.next(),
    );
    let timeline = build_timeline(
        &timeline_shots,
        &TimelineOptions {
            unit_start: options.start_time,
            unit_end: options.end_time,
            height,
            // Lending to another package (text only): the text stays in the host's text band,
            // not drifting up with the world.
            rise_speed: if graphics_on { tuning.rise_speed.max(0.0) } else { 0.0 },
            motion: theme.motion * tuning.text_motion.max(0.0),
            exit_start: options.exit_start,
            spin_angles: &spin_angles,
            spin_drift: &spin_drift,
        },
    );
    let motifs: Vec<String> = if options.motifs.is_empty() {
        vec!["HANABI".to_string(), "花火".to_string()]
    } else {
        options.motifs.to_vec()
    };
    let mut previous_recipe = None;
    let mut built: Vec<BuiltShot> = Vec::new();
    for (index, shot) in options.shots.iter().enumerate() {
        let profile = &shot.profile;
        let timing = timeline.shots[index];
        let palette = palette_of(profile.palette);
        let region = profile.region;
        let line_text: Option<LineText> = if shot.line.is_some() && !shot.is_bridge {
            let mut spec = profile.text.clone();
            spec.hero_size *= font_scale;
            Some(LineText::build(
                shot.line.as_ref().unwrap(),
                &LineTextOptions {
                    spec,
                    palette: palette.clone(),
                    seed: format!("{}:{}:text", options.seed, shot.id),
                    enter_at: timing.enter_at,
                    exit_at: timing.exit_at,
                    exit_duration: timing.exit_duration,
                    motion: tuning.text_motion.max(0.0),
                    block_opacity: tuning.block_opacity.clamp(0.0, 1.0),
                    region_width: region.w * width,
                    region_height: region.h * height,
                    width,
                    height,
                    keyword_color: keyword_color.clone(),
                    font: options.font,
                },
            ))
        } else {
            None
        };
        let events = if graphics_on {
            plan_shot_events(
                shot,
                index,
                &timing,
                &palette,
                line_text.as_ref(),
                options.seed,
                &timeline,
                width,
                height,
                unit,
                tuning,
            )
        } else {
            ShotEvents::default()
        };
        let burst_end = events.bursts.iter().map(|e| e.at + e.spec.duration).fold(f64::NEG_INFINITY, f64::max);
        let launch_end = events.launches.iter().map(|e| e.at + e.duration + 0.7).fold(f64::NEG_INFINITY, f64::max);
        let region_bounds = CollageRect {
            x: -region.w * width / 2.0,
            y: -region.h * height / 2.0,
            width: region.w * width,
            height: region.h * height,
        };
        let collage: CollagePlan = if graphics_on && tuning.collage > 0.0 {
            let bounds = line_text.as_ref().map(|text| {
                let b = text.bounds;
                CollageRect { x: b.x, y: b.y, width: b.width, height: b.height }
            });
            // screenAt: the screen rect in this shot's coordinates at a time.
            let timeline_ref = &timeline;
            let screen_at = move |time: f64| {
                let rise = timeline_ref.rise(time);
                CollageRect { x: -region.cx * width, y: -(region.cy * height + timing.world_y + rise), width, height }
            };
            let pops: Vec<CollageBurst> = events
                .mains
                .iter()
                .map(|event| CollageBurst {
                    x: event.x,
                    y: event.y,
                    at: event.at,
                    kind: event.spec.kind,
                    main: true,
                    radius: event.spec.radius * unit * event.scale,
                })
                .collect();
            let whooshes: Vec<CollageLaunch> = events
                .launches
                .iter()
                .map(|event| CollageLaunch {
                    from_x: event.from_x,
                    from_y: event.from_y,
                    to_x: event.to_x,
                    to_y: event.to_y,
                    at: event.at,
                    duration: event.duration,
                })
                .collect();
            let plan = plan_shot_collage(&CollagePlanInput {
                seed: &format!("{}:{}", options.seed, shot.id),
                family: profile.family,
                mood: profile.mood,
                is_bridge: shot.is_bridge,
                block: profile.text.block,
                shot_number: index,
                bounds: bounds.unwrap_or(region_bounds),
                screen: CollageRect { x: -region.cx * width, y: -region.cy * height, width, height },
                screen_at: Some(&screen_at),
                unit,
                palette: &palette,
                enter_at: timing.enter_at,
                exit_at: timing.exit_at,
                exit_duration: timing.exit_duration,
                start: timing.start,
                end: timing.end,
                keyword: pick_collage_keyword(shot.line.as_ref()),
                motifs: &motifs,
                bursts: &pops,
                launches: &whooshes,
                amount: tuning.collage.min(2.0),
                icons: options.icons,
                previous: previous_recipe,
                opening: if index == 0 { options.opening } else { None },
            });
            previous_recipe = plan.recipe;
            plan
        } else {
            CollagePlan { recipe: None, items: Vec::new() }
        };
        let collage_end = collage
            .items
            .iter()
            .map(|item| match item {
                super::collage_plan::CollageItem::Pop { at, duration, .. } => at + duration,
                super::collage_plan::CollageItem::Floater { at, duration, .. } => at + duration,
                super::collage_plan::CollageItem::Whoosh { at, duration, .. } => at + duration + 0.55,
                other => {
                    let timed = match other {
                        super::collage_plan::CollageItem::Strip { timed, .. }
                        | super::collage_plan::CollageItem::Echo { timed, .. }
                        | super::collage_plan::CollageItem::Sticker { timed, .. }
                        | super::collage_plan::CollageItem::Tape { timed, .. }
                        | super::collage_plan::CollageItem::Patch { timed, .. }
                        | super::collage_plan::CollageItem::Window { timed, .. }
                        | super::collage_plan::CollageItem::Label { timed, .. }
                        | super::collage_plan::CollageItem::Headline { timed, .. } => timed,
                        _ => unreachable!(),
                    };
                    timed.exit_at + timed.exit_duration
                }
            })
            .fold(f64::NEG_INFINITY, f64::max);
        let ornaments: Vec<ShotOrnament> = if graphics_on && tuning.ornament_amount > 0.0 {
            let bounds_tuple = line_text
                .as_ref()
                .map(|text| (text.bounds.x, text.bounds.y, text.bounds.width, text.bounds.height))
                .unwrap_or((-region.w * width / 2.0, -region.h * height / 2.0, region.w * width, region.h * height));
            let rest =
                line_text.as_ref().map(|text| rest_anchors(text, timing.enter_at, timing.exit_at)).unwrap_or_default();
            profile
                .ornaments
                .iter()
                .enumerate()
                .filter_map(|(k, spec)| {
                    let kit = Kit::build(&KitInput {
                        spec,
                        enter_at: timing.enter_at,
                        exit_at: timing.exit_at,
                        exit_duration: timing.exit_duration,
                        bounds: bounds_tuple,
                        anchors_rest: &rest,
                        amount: tuning.ornament_amount.min(2.0),
                        width,
                        height,
                        palette: &palette,
                    });
                    let mut rng = Rng::from_str(&format!("{}:{}:ornament{}", options.seed, shot.id, k));
                    let builder = build_ornament(&kit, &mut rng)?;
                    let first_sung = kit.glyphs.iter().map(|glyph| glyph.sung_at).fold(f64::INFINITY, f64::min);
                    let from = kit.start.min(first_sung) - 0.05;
                    Some(ShotOrnament { kit, builder, front: spec.layer == OrnamentLayer::Front, from })
                })
                .collect()
        } else {
            Vec::new()
        };
        built.push(BuiltShot {
            timing,
            palette,
            ornaments,
            line_text,
            bursts: events.bursts,
            launches: events.launches,
            collage,
            life_start: timing.launch_at.min(timing.enter_at) - 0.25,
            life_end: (timing.exit_at + timing.exit_duration + 0.3)
                .max(burst_end + 0.05)
                .max(launch_end)
                .max(collage_end + 0.05),
            is_bridge: shot.is_bridge,
            text_hidden: shot.text_hidden,
        });
    }
    let fireworks = built
        .iter()
        .map(|shot| {
            super::fireworks::Fireworks::new(
                width,
                height,
                shot.palette.clone(),
                tuning.spark_amount.max(0.0),
                SHOT_PARTICLES,
            )
        })
        .collect();
    HanabiScene {
        timeline,
        fireworks,
        shots: built,
        width,
        height,
        unit,
        seed: options.seed.to_string(),
        profiles: options.shots.iter().map(|shot| shot.profile.clone()).collect(),
        launches_on: tuning.launches,
        beat_cache: std::collections::HashMap::new(),
        beat_cache_key: 0,
    }
}
impl HanabiScene {
    /// Frame coordinates (sx, sy) converted into a shot's container coordinates at a time
    /// (not counting in-shot camera moves).
    pub fn screen_to_shot(
        &self,
        index: usize,
        sx: f64,
        sy: f64,
        time: f64,
        region: &super::types::Region,
    ) -> (f64, f64) {
        let timing = self.shots[index].timing;
        (sx - region.cx * self.width, sy - (region.cy * self.height + timing.world_y + self.timeline.rise(time)))
    }
    /// A shot's visible window test.
    pub fn visible(&self, index: usize, time: f64) -> bool {
        let shot = &self.shots[index];
        time >= shot.life_start && time <= shot.life_end
    }
    /// The active firework events of a shot at a time: burning bursts and flying launches,
    /// beat shells included.
    pub fn active_events(
        &mut self,
        index: usize,
        time: f64,
        beats: Option<&[SceneBeat]>,
        beat_strength: f64,
    ) -> (Vec<BurstEvent>, Vec<LaunchEvent>) {
        let mut bursts: Vec<BurstEvent> = Vec::new();
        let mut launches: Vec<LaunchEvent> = Vec::new();
        let shot = &self.shots[index];
        for event in &shot.bursts {
            if event.at > time {
                break;
            }
            if time <= event.at + event.spec.duration + 0.1 {
                bursts.push(event.clone());
            }
        }
        for event in &shot.launches {
            if event.at <= time && time <= event.at + event.duration + 0.7 {
                launches.push(event.clone());
            }
        }
        if let Some(events) = beats {
            for placed in self.collect_beats(index, time, events, beat_strength) {
                if time >= placed.burst.at {
                    bursts.push(placed.burst.clone());
                }
                if let Some(launch) = &placed.launch {
                    if time >= launch.at && time <= launch.at + launch.duration + 0.7 {
                        launches.push(launch.clone());
                    }
                }
            }
        }
        bursts.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
        (bursts, launches)
    }
    /// Beats burning right now (within HANABI_BEAT_SHELL_LIFE of their bloom) plus beats
    /// whose launches are about to arrive, placed into this shot.
    fn collect_beats(&mut self, index: usize, time: f64, events: &[SceneBeat], strength: f64) -> Vec<BeatPlaced> {
        if strength <= 0.0 || events.is_empty() {
            return Vec::new();
        }
        // Invalidate the cache when the beat table or strength changes — the caller passes a
        // cheap identity key rather than the table itself.
        let key = events.len() as u64 ^ (strength * 1000.0) as u64;
        if key != self.beat_cache_key {
            self.beat_cache.clear();
            self.beat_cache_key = key;
        }
        let times: Vec<f64> = events.iter().map(|e| e.t).collect();
        let until = time + LAUNCH_DURATION;
        let mut out = Vec::new();
        let start = first_beat_at_or_after(&times, time - HANABI_BEAT_SHELL_LIFE);
        let mut placements: Vec<(usize, i64, SceneBeat)> = Vec::new();
        for i in start..events.len() {
            let event = events[i];
            if event.t > until {
                break;
            }
            placements.push((i, (event.t * 1000.0).round() as i64, event));
        }
        for (_, millisecond, event) in placements {
            if !self.beat_cache.contains_key(&millisecond) {
                let placed = self.place_beat(event, strength);
                self.beat_cache.insert(millisecond, placed);
            }
            if let Some(Some(placed)) = self.beat_cache.get(&millisecond) {
                if placed.shot == index {
                    out.push(placed.clone());
                }
            }
        }
        out
    }
    /// One beat's shell placed into the shot it blooms in: the position converts at the
    /// beat's time, then rises and turns with that shot.
    fn place_beat(&self, event: SceneBeat, strength: f64) -> Option<BeatPlaced> {
        let shell = resolve_hanabi_beat_shell(event.t, event.downbeat, event.gain, &self.seed, strength)?;
        let shot_index = self.timeline.shot_at(event.t);
        let shot = self.shots.get(shot_index)?;
        let region = self.region_of(shot_index)?;
        let (x, y) = self.screen_to_shot(shot_index, shell.sx * self.width, shell.sy * self.height, event.t, region);
        let burst = BurstEvent {
            x,
            y,
            at: event.t,
            spec: shell.spec.clone(),
            seed: shell.seed.clone(),
            instance: super::types::next_burst_instance(),
            scale: 1.0,
            squash: 1.0,
            rotation: 0.0,
        };
        let launch = if shell.launch && self.launches_on {
            let at = event.t - LAUNCH_DURATION;
            let (_, bottom) = self.screen_to_shot(shot_index, shell.sx * self.width, self.height * 1.03, at, region);
            Some(LaunchEvent {
                from_x: x,
                from_y: bottom.max(y + self.height * 0.2),
                to_x: x,
                to_y: y,
                at,
                duration: LAUNCH_DURATION,
                color: shot.palette.glow,
                seed: format!("{}:launch", shell.seed),
            })
        } else {
            None
        };
        Some(BeatPlaced { shot: shot_index, burst, launch })
    }
    fn region_of(&self, index: usize) -> Option<&super::types::Region> {
        // The profile's region is stored on the scene shot — kept here via the line text's
        // owner. The scene holds the profiles alongside; see build_scene.
        self.profiles.get(index).map(|profile| &profile.region)
    }
}
#[derive(Default)]
struct ShotEvents {
    bursts: Vec<BurstEvent>,
    launches: Vec<LaunchEvent>,
    mains: Vec<BurstEvent>,
}
/// One shot's fireworks: the main burst (blooming as the text enters, burstAt placing it,
/// with a launch trail), a small shell for every sung glyph, the dissolve exit; interlude
/// shots are a starmine/senrin volley. Positions in shot-container coordinates.
fn plan_shot_events(
    shot: &SceneShot,
    index: usize,
    timing: &ShotTiming,
    palette: &HanabiPalette,
    text: Option<&LineText>,
    seed: &str,
    timeline: &Timeline,
    width: f64,
    height: f64,
    unit: f64,
    tuning: &SceneTuning,
) -> ShotEvents {
    let profile = &shot.profile;
    let region = profile.region;
    let mut random = Rng::from_str(&format!("{seed}:{}:{index}:events", shot.id));
    let mut bursts: Vec<BurstEvent> = Vec::new();
    let mut launches: Vec<LaunchEvent> = Vec::new();
    let launch_color = palette.glow;
    let with_launch = profile.launch && tuning.launches;
    let locate = |sx: f64, sy: f64, time: f64| {
        (sx - region.cx * width, sy - (region.cy * height + timing.world_y + timeline.rise(time)))
    };
    let mut launch_to = |random: &mut Rng, x: f64, y: f64, arrive: f64, key: &str| {
        let at = arrive - LAUNCH_DURATION;
        let (_, bottom) = {
            let rise = timeline.rise(at);
            (0.0, height * 1.03 - (region.cy * height + timing.world_y + rise))
        };
        launches.push(LaunchEvent {
            from_x: x + (random.next() - 0.5) * width * 0.08,
            from_y: bottom.max(y + height * 0.2),
            to_x: x,
            to_y: y,
            at,
            duration: LAUNCH_DURATION,
            color: launch_color,
            seed: format!("{seed}:{}:{key}:launch", shot.id),
        });
    };
    // Ellipse squash for ring kinds, a slight tilt otherwise circular.
    let mut shape = |random: &mut Rng, spec: &BurstSpec| {
        if matches!(spec.kind, BurstKind::Ring | BurstKind::WillowRing | BurstKind::Heart | BurstKind::Star) {
            (if spec.kind == BurstKind::Ring { 0.4 + random.next() * 0.5 } else { 1.0 }, (random.next() - 0.5) * 0.6)
        } else {
            (1.0, 0.0)
        }
    };
    if shot.is_bridge {
        // Interlude: a starmine/senrin volley blooming along random heights, each with a
        // trail (starmines spray from the bottom edge).
        let from = timing.start + 0.15;
        let to = timing.end - 0.3;
        let duration = (to - from).max(0.0);
        let count = (duration / 0.75).round().clamp(1.0, 10.0) as usize;
        let mut kinds: Vec<BurstKind> = BRIDGE_KINDS.to_vec();
        if let Some(burst) = &profile.burst {
            kinds.insert(0, burst.kind);
        }
        for k in 0..count {
            let at = from
                + if count == 1 { 0.0 } else { (k as f64 / (count - 1) as f64) * duration * 0.85 }
                + random.next() * 0.12;
            let kind = kinds[(random.next() * kinds.len() as f64).floor() as usize % kinds.len()];
            let spec = burst_preset(kind, vec![(k % 5) as u32, ((k + 1) % 5) as u32, ((k + 2) % 5) as u32]);
            if kind == BurstKind::Mine {
                let p = locate(width * (0.2 + random.next() * 0.6), height * 0.94, at);
                bursts.push(BurstEvent {
                    x: p.0,
                    y: p.1,
                    at,
                    spec,
                    seed: format!("{seed}:{}:b{k}", shot.id),
                    instance: super::types::next_burst_instance(),
                    scale: 0.8 + random.next() * 0.3,
                    squash: 1.0,
                    rotation: 0.0,
                });
                continue;
            }
            let p = locate(width * (0.15 + random.next() * 0.7), height * (0.14 + random.next() * 0.34), at);
            let (squash, rotation) = shape(&mut random, &spec);
            bursts.push(BurstEvent {
                x: p.0,
                y: p.1,
                at,
                spec,
                seed: format!("{seed}:{}:b{k}", shot.id),
                instance: super::types::next_burst_instance(),
                scale: 0.55 + random.next() * 0.4,
                squash,
                rotation,
            });
            if tuning.launches {
                launch_to(&mut random, p.0, p.1, at, &format!("b{k}"));
            }
        }
        bursts.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
        return ShotEvents { bursts: bursts.clone(), launches, mains: bursts };
    }
    let bounds = text.map(|t| t.bounds).unwrap_or(super::layout::Bounds {
        x: -region.w * width / 2.0,
        y: -region.h * height / 2.0,
        width: region.w * width,
        height: region.h * height,
    });
    let center_x = bounds.x + bounds.width / 2.0;
    let center_y = bounds.y + bounds.height / 2.0;
    // The main burst.
    let mut mains: Vec<BurstEvent> = Vec::new();
    if let Some(main) = &profile.burst {
        let radius = main.radius * unit;
        let at = timing.enter_at;
        let key = format!("{seed}:{}:main", shot.id);
        let min_y = height * 0.12 - region.cy * height;
        let max_x = width * 0.42;
        let mut points: Vec<(f64, f64, f64)> = Vec::new();
        if main.kind == BurstKind::Mine {
            // Starmines spray upward from the bottom edge.
            let sxs: Vec<f64> = if matches!(profile.burst_at, super::types::BurstAt::Sides) {
                vec![0.25, 0.75]
            } else {
                vec![0.3 + random.next() * 0.4]
            };
            for (k, x) in sxs.iter().enumerate() {
                points.push((x * width - region.cx * width, height * 0.94 - region.cy * height, at + k as f64 * 0.15));
            }
        } else {
            match profile.burst_at {
                super::types::BurstAt::Behind => {
                    points.push((center_x + (random.next() - 0.5) * bounds.width * 0.15, center_y - radius * 0.15, at))
                }
                super::types::BurstAt::Above => points.push((
                    center_x + (random.next() - 0.5) * bounds.width * 0.3,
                    min_y.max(bounds.y - radius * 0.45),
                    at,
                )),
                super::types::BurstAt::Sides => {
                    let dx = max_x.min(bounds.width / 2.0 + radius * 0.35);
                    points.push((center_x - dx, min_y.max(center_y - radius * 0.3), at));
                    points.push((center_x + dx, min_y.max(center_y - radius * 0.3), at + 0.15));
                }
                _ => {
                    // Sky: a random height in the upper frame (converted at the settled frame).
                    let settled = timing.enter_at + 0.6;
                    let p =
                        locate(width * (0.2 + random.next() * 0.6), height * (0.12 + random.next() * 0.22), settled);
                    points.push((p.0, p.1, at));
                }
            }
        }
        for (k, point) in points.iter().enumerate() {
            let x = (-region.cx * width + width * 0.06).max(point.0.min(width * (1.0 - region.cx) - width * 0.06));
            let (squash, rotation) = shape(&mut random, main);
            let event = BurstEvent {
                x,
                y: point.1,
                at: point.2,
                spec: main.clone(),
                seed: format!("{key}{k}"),
                instance: super::types::next_burst_instance(),
                scale: 1.0,
                squash,
                rotation,
            };
            bursts.push(event.clone());
            mains.push(event);
            if with_launch && main.kind != BurstKind::Mine {
                launch_to(&mut random, x, point.1, point.2, &format!("main{k}"));
            }
        }
    }
    if let Some(text) = text {
        let anchors = text.anchors(timing.enter_at);
        let glyphs: Vec<(usize, super::types::GlyphAnchor)> =
            anchors.iter().copied().enumerate().filter(|(_, anchor)| !anchor.blank).collect();
        // A small shell for every sung glyph.
        if let Some(sung) = &profile.sung_burst {
            let candidates: Vec<(usize, super::types::GlyphAnchor)> = glyphs
                .iter()
                .copied()
                .filter(|(_, anchor)| anchor.sung_at >= timing.enter_at && anchor.sung_at < timing.exit_at)
                .collect();
            for (n, (k, anchor)) in thin(&candidates, MAX_SUNG_BURSTS).iter().enumerate() {
                let now = text.anchors(anchor.sung_at).get(*k).copied().unwrap_or(*anchor);
                // The text view is identity in the shot container: anchor coordinates are
                // already shot coordinates.
                let colors: Vec<u32> = if sung.colors.is_empty() {
                    vec![n as u32]
                } else {
                    (0..sung.colors.len()).map(|j| sung.colors[(j + n) % sung.colors.len()]).collect()
                };
                bursts.push(BurstEvent {
                    x: now.x,
                    y: now.y - now.size * 0.1,
                    at: anchor.sung_at,
                    spec: BurstSpec { colors, ..sung.clone() },
                    seed: format!("{seed}:{}:sung{k}", shot.id),
                    instance: super::types::next_burst_instance(),
                    scale: (now.size / (unit * 0.1)).clamp(0.6, 1.6),
                    squash: 1.0,
                    rotation: 0.0,
                });
            }
        }
        // The dissolve exit: a small spark at each glyph heart.
        if matches!(profile.text.exit, super::types::ExitFx::Dissolve) {
            let chosen = thin(&glyphs, MAX_DISSOLVE_BURSTS);
            let step = (timing.exit_duration * 0.6 / chosen.len().max(1) as f64).min(0.05);
            for (n, (k, _)) in chosen.iter().enumerate() {
                let at = timing.exit_at + n as f64 * step;
                let Some(now) = text.anchors(at).get(*k).copied() else { continue };
                bursts.push(BurstEvent {
                    x: now.x,
                    y: now.y,
                    at,
                    spec: dissolve_spark(),
                    seed: format!("{seed}:{}:dissolve{k}", shot.id),
                    instance: super::types::next_burst_instance(),
                    scale: 1.0,
                    squash: 1.0,
                    rotation: 0.0,
                });
            }
        }
    }
    bursts.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
    ShotEvents { bursts, launches, mains }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::hanabi::catalog;
    use folia_core::Word;
    fn line(text: &str, start: f64, end: f64) -> Line {
        // Two evenly spaced words so sung events exist.
        let mid = (start + end) / 2.0;
        let half: Vec<&str> = text.splitn(2, ' ').collect();
        let mut words = Vec::new();
        if half.len() == 2 {
            words.push(Word { text: half[0].to_string() + " ", start, end: mid, syllables: None });
            words.push(Word { text: half[1].to_string(), start: mid, end, syllables: None });
        } else {
            words.push(Word { text: text.to_string(), start, end, syllables: None });
        }
        Line {
            words,
            start,
            end,
            text: text.to_string(),
            translation: None,
            romanization: None,
            alternate_texts: None,
            word_segments: None,
            auto_word_segments: None,
            song_part: None,
            block_index: None,
            agent_id: None,
            background_vocals: Vec::new(),
            is_chorus: false,
        }
    }
    fn profile(kind: &str) -> Profile {
        catalog::profiles().iter().find(|p| p.kind == kind).cloned().unwrap_or_else(|| catalog::profiles()[0].clone())
    }
    fn tuning() -> SceneTuning {
        SceneTuning {
            rise_speed: 1.0,
            spin: 1.0,
            collage: 1.0,
            ornament_amount: 1.0,
            spark_amount: 1.0,
            text_motion: 1.0,
            block_opacity: 1.0,
            text_only: false,
            launches: true,
            color_mode: ColorMode::Vivid,
        }
    }
    fn theme() -> SceneTheme {
        SceneTheme {
            primary: 0xffffff,
            accent: 0xffd166,
            secondary: 0x888888,
            background: 0x000000,
            motion: 1.0,
            word_colors: Vec::new(),
        }
    }
    fn two_shots() -> Vec<SceneShot> {
        vec![
            SceneShot {
                id: "s0".to_string(),
                profile: profile("kiku-center"),
                start_time: 0.0,
                end_time: 4.0,
                is_bridge: false,
                line: Some(line("花火 上がる", 0.4, 3.2)),
                text_hidden: false,
            },
            SceneShot {
                id: "s1".to_string(),
                profile: profile("kiku-center"),
                start_time: 4.0,
                end_time: 8.0,
                is_bridge: true,
                line: None,
                text_hidden: false,
            },
        ]
    }
    fn options(shots: Vec<SceneShot>) -> SceneOptions<'static> {
        SceneOptions {
            width: 1280.0,
            height: 720.0,
            seed: "scene-test",
            shots,
            start_time: 0.0,
            end_time: 8.0,
            font_scale: 1.0,
            font: folia_visualizer_core::core::Font::DEFAULT,
            exit_start: None,
            motifs: &[],
            opening: None,
            icons: &[],
            spin_direction: 1.0,
        }
    }
    #[test]
    fn builds_every_shot() {
        let scene = build_scene(&options(two_shots()), &tuning(), &theme());
        assert_eq!(scene.shots.len(), 2);
        assert!(scene.shots[0].line_text.is_some(), "text shot builds text");
        assert!(scene.shots[1].line_text.is_none(), "bridge builds no text");
    }
    #[test]
    fn text_shots_have_main_and_sung_bursts() {
        let scene = build_scene(&options(two_shots()), &tuning(), &theme());
        let shot = &scene.shots[0];
        assert!(!shot.bursts.is_empty(), "events exist");
        // Sorted by time.
        for pair in shot.bursts.windows(2) {
            assert!(pair[0].at <= pair[1].at, "bursts sorted");
        }
    }
    #[test]
    fn bridges_have_volleys_not_text_events() {
        let scene = build_scene(&options(two_shots()), &tuning(), &theme());
        let bridge = &scene.shots[1];
        assert!(bridge.bursts.len() >= 2, "interlude volley: {} bursts", bridge.bursts.len());
        assert!(!bridge.launches.is_empty(), "volley shells launch");
    }
    #[test]
    fn life_windows_cover_events() {
        let scene = build_scene(&options(two_shots()), &tuning(), &theme());
        for shot in &scene.shots {
            for event in &shot.bursts {
                assert!(event.at + event.spec.duration <= shot.life_end + 0.01, "life covers burst burn-out");
                assert!(event.at >= shot.life_start - 0.01, "life starts before events");
            }
        }
    }
    #[test]
    fn active_events_window_correctly() {
        let mut scene = build_scene(&options(two_shots()), &tuning(), &theme());
        // Early: nothing burning yet.
        let (bursts, _) = scene.active_events(0, scene.shots[0].bursts[0].at - 0.5, None, 0.0);
        assert!(bursts.is_empty(), "before the first burst nothing is active");
        // At the first burst: it's active.
        let first_at = scene.shots[0].bursts[0].at;
        let (bursts, _) = scene.active_events(0, first_at + 0.1, None, 0.0);
        assert!(!bursts.is_empty(), "the burst burns");
    }
    #[test]
    fn beats_place_into_shots_deterministically() {
        let mut scene = build_scene(&options(two_shots()), &tuning(), &theme());
        let beats = [SceneBeat { t: 1.0, downbeat: false, gain: 1.0 }, SceneBeat { t: 2.0, downbeat: true, gain: 1.0 }];
        let (a, _) = scene.active_events(0, 1.05, Some(&beats), 1.0);
        let (b, _) = scene.active_events(0, 1.05, Some(&beats), 1.0);
        assert_eq!(a.len(), b.len(), "beat placement deterministic");
        assert!(!a.is_empty(), "the burning beat appears");
    }
    #[test]
    fn collage_plans_exist_when_enabled() {
        let scene = build_scene(&options(two_shots()), &tuning(), &theme());
        assert!(scene.shots[0].collage.recipe.is_some(), "text shot has collage");
        assert_eq!(
            scene.shots[1].collage.recipe,
            Some(crate::styles::hanabi::collage_plan::CollageRecipe::Bridge),
            "bridge uses the bridge recipe"
        );
    }
    #[test]
    fn screen_to_shot_accounts_for_rise() {
        let scene = build_scene(&options(two_shots()), &tuning(), &theme());
        let region = crate::styles::hanabi::types::Region { cx: 0.5, cy: 0.5, w: 0.8, h: 0.4 };
        let (x0, y0) = scene.screen_to_shot(0, 640.0, 360.0, 0.5, &region);
        let (_, y1) = scene.screen_to_shot(0, 640.0, 360.0, 3.9, &region);
        assert_eq!(x0, 0.0, "centred horizontally");
        assert!(y0 != y1, "the rise moves the conversion over time");
    }
}
