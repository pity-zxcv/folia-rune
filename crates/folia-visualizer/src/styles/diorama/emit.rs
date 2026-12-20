// Per-frame text emission — the pure-logic half of the lyric planes. Turns the mounted
// window of visible lines into textured-quad descriptors: whole-line textures for the
// neighbours, three registered layers per active-line unit (additive halo, additive crisp
// soul ghost, alpha base fill). The raster cache keys on content + lyric epoch, so late
// lyric swaps re-raster exactly once and seeking reuses everything.
//
// The active-line colour model follows dioramaSceneFrame.ts: every unit rests at primary,
// dyes toward one follow-sing target (keyword, gradient deep anchor, or sung accent), the
// halo only reads that unified fill, and the soul ghost lifts/swells from the same colour.

use std::collections::HashMap;
use std::sync::Arc;

use folia_core::{Line, WordColor};

use super::camera_path::DIORAMA_HERO_DISTANCE;
use super::colors::Lin;
use super::constants::{
    ACTIVE_LINE_OPACITY, LINE_FONT_SIZE, SOUL_ACTIVE_LIFT_EM, SOUL_ACTIVE_SWELL, SOUL_DETACH_LIFT_EM,
    SOUL_DETACH_SWELL, SOUL_HANDOFF_SECONDS, SOUL_MAX_OPACITY, UNIT_GLOW_MAX_OPACITY, UNSUNG_UNIT_OPACITY, clamp01,
    resolve_neighbor_line_opacity, smoothstep01, step_envelope,
};
use super::keyword::resolve_keyword_unit_colors;
use super::layout::VisibleLine;
use super::text::{ActiveLineLayout, UnitRaster, layout_active_units, rasterize_line};
use super::units::{Quat, resolve_gradient_energy, should_reset_unit_state};

/// One textured quad in world space — the gpu layer's instance source.
pub struct QuadDesc {
    pub center: [f32; 3],
    /// Right/up plane axes scaled by the HALF extents, in world units.
    pub right: [f32; 3],
    pub up: [f32; 3],
    /// Base + glow coverage, shared geometry — the atlas entry key is this raster.
    pub raster: Arc<UnitRaster>,
    /// rgba, alpha included — the shader multiplies coverage by it.
    pub color_base: [f32; 4],
    pub color_glow: [f32; 4],
    /// True when the additive pass samples the crisp base raster (the soul ghost) instead of
    /// the blurred halo raster.
    pub additive_crisp: bool,
    /// Camera distance for back-to-front sorting (the painter's order — no depth buffer).
    pub distance: f32,
}

/// Per-frame inputs the active-line follow-sing effects read. Intensities are EFFECTIVE
/// strengths: the caller has already resolved their enabled toggles to zero where off.
pub struct TextEffects<'a> {
    pub word_colors: &'a [WordColor],
    pub keyword_coloring: bool,
    /// Raw theme background in linear space — keyword legibility is judged against the scene
    /// background, not the darkened fog clear colour.
    pub background: Lin,
    /// UNDAMPED theme targets for the keyword adaptation — upstream resolves keyword colours
    /// from colorTargets (the snap values), while the rendering reads the damped glide.
    pub keyword_primary: Lin,
    pub keyword_accent: Lin,
    /// Upcoming-neighbour lyric colour — the original splits past/primary from upcoming/secondary.
    pub secondary: Lin,
    pub glow_intensity: f32,
    pub soul_intensity: f32,
    pub soul_active_enabled: bool,
    pub gradient_intensity: f32,
    /// Global lyric font-size scale — multiplies the original's frame-fit scale uniformly.
    pub lyrics_font_scale: f32,
    /// Overall loudness 0..1 after the audio-reactivity scale, feeding the glow's power envelope.
    pub audio_power: f64,
    /// Wall-clock seconds — the halo breath is a real-time gesture in the original.
    pub elapsed: f64,
    /// Frame delta seconds.
    pub delta: f64,
    /// 智能动感模式 beat envelopes and cumulative fired count for the lyric hop; `beat_fx_on`
    /// false rests every unit exactly as the original does until the beats are in.
    pub beat_fx_on: bool,
    pub beat_impact: f64,
    pub downbeat_impact: f64,
    pub fired_beats: u64,
}

/// Stateful envelopes owned across frames. The unit arrays reset exactly when the original's
/// Float32Arrays do; the music-power envelope lives across line changes.
pub struct ActiveTextState {
    previous_global_index: i64,
    unit_state_len: Option<usize>,
    light_vals: Vec<f64>,
    soul_vals: Vec<f64>,
    power_env: f64,
    /// The beat count the hop last saw (None until the first frame, like the original's null),
    /// and the unit picked to hop — kept through its fall so moving on does not cut it short.
    hop_beats: Option<u64>,
    hop_unit: i64,
}

impl Default for ActiveTextState {
    fn default() -> Self {
        Self {
            previous_global_index: -1,
            unit_state_len: None,
            light_vals: Vec::new(),
            soul_vals: Vec::new(),
            power_env: 0.0,
            hop_beats: None,
            hop_unit: -1,
        }
    }
}

impl ActiveTextState {
    fn prepare_units(&mut self, global_index: i64, unit_count: usize) -> bool {
        if should_reset_unit_state(self.previous_global_index, global_index, self.unit_state_len, unit_count) {
            self.previous_global_index = global_index;
            self.unit_state_len = Some(unit_count);
            self.light_vals = vec![0.0; unit_count];
            self.soul_vals = vec![0.0; unit_count];
            self.hop_unit = -1;
            return true;
        }
        false
    }

    fn step_power(&mut self, power01: f64, delta: f64) -> f64 {
        self.power_env = step_envelope(self.power_env, power01.clamp(0.0, 1.0), 18.0, 3.5, delta);
        self.power_env
    }
}

/// Content-keyed raster store. Line rasters key on (text, epoch) — a late lyric swap at
/// the same visible position re-rasters because the epoch moves. Unit rasters key on the
/// unit text alone: identical characters share one raster across the whole song.
#[derive(Default)]
pub struct TextCache {
    lines: HashMap<(u64, u32), Arc<UnitRaster>>,
    units: HashMap<u64, Arc<UnitRaster>>,
    /// Active-line unit layouts keyed by line identity — the layout work (shaping every
    /// unit) is by far the expensive part, so it survives per-frame rebuilds.
    layouts: HashMap<(u64, u32), Arc<ActiveLineLayout>>,
    /// Adapted keyword targets keyed by line, lyric epoch and the exact colour/theme inputs.
    keywords: HashMap<(u64, u32, u64), Arc<HashMap<usize, Lin>>>,
}

fn hash_text(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

fn keyword_input_key(word_colors: &[WordColor], enabled: bool, primary: Lin, accent: Lin, background: Lin) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    word_colors.hash(&mut hasher);
    enabled.hash(&mut hasher);
    for color in [primary, accent, background] {
        for channel in color {
            channel.to_bits().hash(&mut hasher);
        }
    }
    hasher.finish()
}

impl TextCache {
    pub fn line_raster(&mut self, text: &str, epoch: u32) -> Arc<UnitRaster> {
        let key = (hash_text(text), epoch);
        self.lines.entry(key).or_insert_with(|| Arc::new(rasterize_line(text))).clone()
    }

    pub fn unit_layout(&mut self, line: &Line, epoch: u32) -> Arc<ActiveLineLayout> {
        let key = (hash_text(&line.text), epoch);
        if let Some(layout) = self.layouts.get(&key) {
            return layout.clone();
        }
        let splits = crate::styles::diorama::units::line_lyric_units(line);
        let rtl = crate::styles::diorama::units::is_rtl(&line.text);
        let layout = Arc::new(layout_active_units(&splits, rtl, &line.text));
        self.layouts.insert(key, layout.clone());
        layout
    }

    /// Cached keyword targets for one active line. The inputs are target theme colours, so
    /// this does not re-run the binary-search adaptation every frame while colours are steady.
    #[allow(clippy::too_many_arguments)]
    pub fn keyword_colors(
        &mut self,
        line: &Line,
        epoch: u32,
        layout: &ActiveLineLayout,
        word_colors: &[WordColor],
        enabled: bool,
        primary: Lin,
        accent: Lin,
        background: Lin,
    ) -> Arc<HashMap<usize, Lin>> {
        let line_key = hash_text(&line.text);
        let input_key = keyword_input_key(word_colors, enabled, primary, accent, background);
        let key = (line_key, epoch, input_key);
        if let Some(colors) = self.keywords.get(&key) {
            return colors.clone();
        }
        let colors = Arc::new(resolve_keyword_unit_colors(
            &line.text,
            &layout.unit_ranges,
            word_colors,
            enabled,
            primary,
            accent,
            background,
        ));
        self.keywords.insert(key, colors.clone());
        colors
    }

    /// Bound the cache: visible windows hold ~8 lines — drop entries the window no longer
    /// references. Called once per frame with the live keys.
    pub fn retain(&mut self, live_lines: &[(u64, u32)], live_layouts: &[(u64, u32)]) {
        self.lines.retain(|key, _| live_lines.contains(key));
        self.layouts.retain(|key, _| live_layouts.contains(key));
        self.keywords.retain(|key, _| live_layouts.contains(&(key.0, key.1)));
        // Units are tiny and shared across lines — keep them for the session.
        let _ = &self.units;
    }
}

/// Rotate a local-space offset by the line's quaternion into world space — the f32
/// adapter over the shared f64 implementation.
fn rotate(q: Quat, v: [f32; 3]) -> [f32; 3] {
    let rotated = super::units::quat_rotate(q, [v[0] as f64, v[1] as f64, v[2] as f64]);
    [rotated[0] as f32, rotated[1] as f32, rotated[2] as f32]
}

fn lerp_color(a: Lin, b: Lin, t: f32) -> Lin {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn scaled_axis(axis: [f32; 3], scale: f32) -> [f32; 3] {
    [axis[0] * scale, axis[1] * scale, axis[2] * scale]
}

fn moved(center: [f32; 3], axis: [f32; 3], amount: f32) -> [f32; 3] {
    [center[0] + axis[0] * amount, center[1] + axis[1] * amount, center[2] + axis[2] * amount]
}

/// Emit the text quads for one frame. `active_index` is the global index of the line
/// being sung; lines keyed per visible line. Returns unsorted — the caller sorts by
/// distance descending (painter's algorithm) before upload.
#[allow(clippy::too_many_arguments)]
pub fn emit_text_quads(
    visible: &[VisibleLine],
    active_index: i64,
    outgoing_index: Option<i64>,
    time: f64,
    cache: &mut TextCache,
    active_state: &mut ActiveTextState,
    camera_pos: [f32; 3],
    line_color: [f32; 3],
    accent: [f32; 3],
    effects: &TextEffects<'_>,
    // Vertical fov (deg) + aspect — the active line's fit scale reads them.
    vertical_fov_deg: f64,
    aspect: f64,
) -> Vec<QuadDesc> {
    let mut quads = Vec::new();
    let mut live_lines = Vec::new();
    let mut live_layouts = Vec::new();
    for visible_line in visible {
        let is_active = visible_line.index == active_index && !visible_line.outgoing;
        let offset = visible_line.index - active_index;
        let (age_dim, neighbor_color) = if visible_line.outgoing {
            // dioramaSceneFrame.ts: the departing corridor's own soft curve keyed by offset
            // from the line the camera is leaving — uniform on purpose, the fade-out is the
            // camera flying away (resolveTextLife) dressed by the fog.
            (super::constants::resolve_outgoing_line_opacity(visible_line.index - outgoing_index.unwrap_or(visible_line.index))
                as f32, line_color)
        } else {
            (resolve_neighbor_line_opacity(offset) as f32, if offset < 0 { line_color } else { effects.secondary })
        };
        if is_active {
            let layout = cache.unit_layout(visible_line.line, visible_line.lines_epoch);
            live_layouts.push((hash_text(&visible_line.line.text), visible_line.lines_epoch));
            let keyword_colors = cache.keyword_colors(
                visible_line.line,
                visible_line.lines_epoch,
                &layout,
                effects.word_colors,
                effects.keyword_coloring,
                effects.keyword_primary,
                effects.keyword_accent,
                effects.background,
            );
            emit_active_line(
                visible_line,
                &layout,
                &keyword_colors,
                time,
                active_state,
                camera_pos,
                line_color,
                accent,
                effects,
                vertical_fov_deg,
                aspect,
                &mut quads,
            );
        } else {
            let raster = cache.line_raster(&visible_line.line.text, visible_line.lines_epoch);
            live_lines.push((hash_text(&visible_line.line.text), visible_line.lines_epoch));
            // The original's fixed-reference fit: long lines shrink at DIORAMA_HERO_DISTANCE,
            // then each line's seeded placement scale and the global lyric font scale multiply it.
            let world_width = f64::from(raster.advance) * f64::from(super::text::WORLD_PER_PX);
            let fit =
                (super::units::resolve_frame_fit_scale(world_width, DIORAMA_HERO_DISTANCE, vertical_fov_deg, aspect)
                    * visible_line.placement.scale
                    * f64::from(effects.lyrics_font_scale)) as f32;
            emit_whole_line(visible_line, raster, camera_pos, neighbor_color, accent, age_dim, fit, &mut quads);
        }
    }
    cache.retain(&live_lines, &live_layouts);
    quads
}

/// Neighbour lines: ONE quad for the whole line — no follow-sing, no per-unit split.
fn emit_whole_line(
    visible_line: &VisibleLine,
    raster: Arc<UnitRaster>,
    camera_pos: [f32; 3],
    line_color: [f32; 3],
    accent: [f32; 3],
    dim: f32,
    fit: f32,
    quads: &mut Vec<QuadDesc>,
) {
    let center = [visible_line.position[0] as f32, visible_line.position[1] as f32, visible_line.position[2] as f32];
    let width_world = raster.width as f32 * super::text::WORLD_PER_PX * 0.5 * fit;
    let height_world = raster.height as f32 * super::text::WORLD_PER_PX * 0.5 * fit;
    let right = rotate(visible_line.quaternion, [width_world, 0.0, 0.0]);
    let up = rotate(visible_line.quaternion, [0.0, height_world, 0.0]);
    let distance = ((center[0] - camera_pos[0]).powi(2)
        + (center[1] - camera_pos[1]).powi(2)
        + (center[2] - camera_pos[2]).powi(2))
    .sqrt();
    // Text life: fades in across the fog band, dissolving when the camera passes through.
    let life = super::units::resolve_text_life(distance as f64) as f32;
    if life <= 0.0 {
        return;
    }
    // updateDioramaNeighborLines: opacity IS the curve times the distance life — nothing
    // else. Neighbour lines have no additive halo plane in the original at all.
    let alpha = dim * life;
    let _ = accent;
    quads.push(QuadDesc {
        center,
        right,
        up,
        raster,
        color_base: [line_color[0], line_color[1], line_color[2], alpha],
        color_glow: [0.0, 0.0, 0.0, 0.0],
        additive_crisp: false,
        distance,
    });
}

/// The degenerate-palette guard from dioramaSceneFrame.ts: when accent ≈ primary, blend the
/// sung tint toward a neutral value offset so the karaoke wave remains visible without
/// inventing a hue a greyscale theme never chose.
fn resolve_sung_tint(primary: Lin, accent: Lin) -> Lin {
    let separation = (accent[0] - primary[0]).abs() + (accent[1] - primary[1]).abs() + (accent[2] - primary[2]).abs();
    if separation >= 0.4 {
        return accent;
    }
    let deficit = 1.0 - separation / 0.4;
    let primary_lum = (primary[0] + primary[1] + primary[2]) / 3.0;
    let accent_lum = (accent[0] + accent[1] + accent[2]) / 3.0;
    let target_lum = if primary_lum > 0.5 {
        accent_lum * (1.0 - 0.5 * deficit)
    } else {
        accent_lum + (1.0 - accent_lum) * 0.55 * deficit
    };
    lerp_color(accent, [target_lum, target_lum, target_lum], deficit)
}

/// The active line: halo, soul ghost and crisp fill per unit, with the original's three
/// independent follow-sing effect paths sharing exactly one computed fill colour.
#[allow(clippy::too_many_arguments)]
fn emit_active_line(
    visible_line: &VisibleLine,
    layout: &ActiveLineLayout,
    keyword_colors: &HashMap<usize, Lin>,
    time: f64,
    state: &mut ActiveTextState,
    camera_pos: [f32; 3],
    primary: Lin,
    accent: Lin,
    effects: &TextEffects<'_>,
    vertical_fov_deg: f64,
    aspect: f64,
    quads: &mut Vec<QuadDesc>,
) {
    let base_center =
        [visible_line.position[0] as f32, visible_line.position[1] as f32, visible_line.position[2] as f32];
    let line_distance = ((base_center[0] - camera_pos[0]).powi(2)
        + (base_center[1] - camera_pos[1]).powi(2)
        + (base_center[2] - camera_pos[2]).powi(2))
    .sqrt();
    // Fixed-reference fit: the camera's dolly genuinely foreshortens, while seeded placement
    // scale and the user's global lyric scale still size the typography.
    let fit = (super::units::resolve_frame_fit_scale(
        layout.line_width as f64,
        DIORAMA_HERO_DISTANCE,
        vertical_fov_deg,
        aspect,
    ) * visible_line.placement.scale
        * f64::from(effects.lyrics_font_scale)) as f32;
    let life = super::units::resolve_text_life(line_distance as f64) as f32;
    if life <= 0.0 || layout.units.is_empty() {
        return;
    }

    state.prepare_units(visible_line.index, layout.units.len());
    let power_env = state.step_power(effects.audio_power, effects.delta) as f32;
    let breath = (0.9 + 0.1 * (effects.elapsed * 1.9).sin()) as f32;
    let gradient_strength = effects.gradient_intensity.min(1.5);
    let sung_tint = resolve_sung_tint(primary, accent);
    let grad_hot01 = ((gradient_strength - 0.1) / 1.4).clamp(0.0, 1.0);
    let deep_scale = 0.8 - 0.18 * grad_hot01;
    let grad_deep = [sung_tint[0] * deep_scale, sung_tint[1] * deep_scale, sung_tint[2] * deep_scale];
    let local_y = rotate(visible_line.quaternion, [0.0, 1.0, 0.0]);

    // 智能动感模式 lyric hop (DioramaScene.tsx): when the beat count advances, the unit sung
    // right then — or the last one begun if the beat lands between words — is picked and kept
    // through the envelope's fall. The first frame only syncs the count, like the original's
    // null ref; with the beats off every unit rests.
    if effects.beat_fx_on && state.hop_beats.is_some() && effects.fired_beats > state.hop_beats.unwrap_or(0) {
        let mut picked = -1i64;
        for (index, unit) in layout.units.iter().enumerate() {
            if unit.start_time <= time {
                picked = index as i64;
            }
        }
        state.hop_unit = picked;
    }
    // The count syncs every frame, beats on or off — a later re-enable never refires what
    // fired while resting (upstream assigns hopBeatsRef unconditionally).
    state.hop_beats = Some(effects.fired_beats);
    let hop = if effects.beat_fx_on {
        super::beat_ripples::lyric_hop(effects.beat_impact, effects.downbeat_impact)
    } else {
        0.0
    };

    for (index, unit) in layout.units.iter().enumerate() {
        let is_current = time >= unit.start_time && time < unit.end_time;
        let sung = time >= unit.end_time;
        let span = (unit.end_time - unit.start_time).max(0.001);
        let sung_mix = if sung {
            1.0
        } else if is_current {
            clamp01((time - unit.start_time) / span)
        } else {
            0.0
        };

        let light_target = if is_current { 1.0 } else { 0.0 };
        let light = step_envelope(state.light_vals[index], light_target, 14.0, 4.5, effects.delta);
        state.light_vals[index] = light;
        let gradient_energy =
            resolve_gradient_energy(time, unit.start_time, unit.end_time) * f64::from(gradient_strength);

        let base_alpha = ((UNSUNG_UNIT_OPACITY
            + (ACTIVE_LINE_OPACITY - UNSUNG_UNIT_OPACITY) * sung_mix
            + 0.08 * gradient_energy.min(1.0))
            * f64::from(life))
        .min(1.0) as f32;

        // One base, one target, one interpolation. Keywords change only the target, so they
        // stay hidden until this unit's own sung progress lifts the fill away from primary.
        let unit_target = keyword_colors.get(&index).copied().unwrap_or(if effects.gradient_intensity > 0.0 {
            grad_deep
        } else {
            sung_tint
        });
        let unit_progress = if effects.gradient_intensity > 0.0 { gradient_energy } else { light * 1.15 };
        let fill = lerp_color(primary, unit_target, unit_progress as f32);

        let local_offset = rotate(visible_line.quaternion, [unit.center_x * fit, 0.0, 0.0]);
        let center =
            [base_center[0] + local_offset[0], base_center[1] + local_offset[1], base_center[2] + local_offset[2]];
        // The hop lifts the unit's whole group — fill, halo and soul planes together.
        let center = if index as i64 == state.hop_unit && hop > 0.0 {
            moved(center, local_y, hop as f32 * unit.height * fit)
        } else {
            center
        };
        let half_w = unit.width * 0.5 * fit;
        let half_h = unit.height * 0.5 * fit;
        let base_right = rotate(visible_line.quaternion, [half_w, 0.0, 0.0]);
        let base_up = rotate(visible_line.quaternion, [0.0, half_h, 0.0]);
        let distance = ((center[0] - camera_pos[0]).powi(2)
            + (center[1] - camera_pos[1]).powi(2)
            + (center[2] - camera_pos[2]).powi(2))
        .sqrt();

        // 普通辉光: a registered blurred copy. It never scales or moves; displacement is the
        // soul layer's own mechanism, exactly as in the original planes.
        let glow_strength = effects.glow_intensity.min(1.5);
        let glow_level = light as f32 * life * breath * (0.6 + 0.4 * power_env) * glow_strength;
        let glow_alpha = (UNIT_GLOW_MAX_OPACITY as f32 * glow_level).min(1.0);
        if glow_level > 0.012 && glow_alpha > 0.0 {
            let halo_center = center;
            quads.push(QuadDesc {
                center: halo_center,
                right: base_right,
                up: base_up,
                raster: unit.raster.clone(),
                color_base: [0.0, 0.0, 0.0, 0.0],
                color_glow: [fill[0], fill[1], fill[2], glow_alpha],
                additive_crisp: false,
                // The original layers the active line by explicit renderOrder above every
                // neighbour plane: halo 17, soul 18, fill 19. Negative pseudo-distances
                // reproduce that ordering in this renderer's back-to-front sort.
                distance: -1.0,
            });
        }

        // 灵魂出窍: a crisp additive ghost. `flightMix` is read from the playback clock, so a
        // current glyph can never leak into flight early; the active-drift switch governs only
        // the registered phase, while finished glyphs always fly at soul strength.
        let soul_target = if is_current { 1.0 } else { 0.0 };
        let soul_charge = step_envelope(state.soul_vals[index], soul_target, 12.0, 2.2, effects.delta);
        state.soul_vals[index] = soul_charge;
        let soul_strength = effects.soul_intensity.min(1.5);
        let flight_mix = if sung { smoothstep01(clamp01((time - unit.end_time) / SOUL_HANDOFF_SECONDS)) } else { 0.0 };
        let active_reach = if effects.soul_active_enabled { f64::from(soul_strength) } else { 0.0 };
        let on_glyph = (1.0 - flight_mix) * active_reach;
        let flown = flight_mix * f64::from(soul_strength);
        let soul_alpha = (SOUL_MAX_OPACITY * f64::from(life) * soul_charge * (on_glyph + flown)).min(1.0) as f32;
        if soul_alpha > 0.015 {
            let lift = (LINE_FONT_SIZE * (SOUL_ACTIVE_LIFT_EM * on_glyph + SOUL_DETACH_LIFT_EM * flown)) as f32 * fit;
            let swell = (1.0 + SOUL_ACTIVE_SWELL * on_glyph + SOUL_DETACH_SWELL * flown) as f32;
            let soul_center = moved(center, local_y, lift);
            quads.push(QuadDesc {
                center: soul_center,
                right: scaled_axis(base_right, swell),
                up: scaled_axis(base_up, swell),
                raster: unit.raster.clone(),
                color_base: [0.0, 0.0, 0.0, 0.0],
                color_glow: [fill[0], fill[1], fill[2], soul_alpha],
                additive_crisp: true,
                distance: -2.0,
            });
        }

        quads.push(QuadDesc {
            center,
            right: base_right,
            up: base_up,
            raster: unit.raster.clone(),
            color_base: [fill[0], fill[1], fill[2], base_alpha],
            color_glow: [0.0, 0.0, 0.0, 0.0],
            additive_crisp: false,
            distance: -3.0,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_line(text: &str, start: f64, end: f64) -> Line {
        Line { text: text.into(), start, end, ..Default::default() }
    }

    fn effects<'a>(word_colors: &'a [WordColor]) -> TextEffects<'a> {
        TextEffects {
            word_colors,
            keyword_coloring: true,
            background: [0.0, 0.0, 0.0],
            keyword_primary: [0.9, 0.9, 0.95],
            keyword_accent: [1.0, 0.6, 0.3],
            secondary: [0.5, 0.5, 0.6],
            glow_intensity: 1.0,
            soul_intensity: 1.0,
            soul_active_enabled: false,
            gradient_intensity: 0.0,
            lyrics_font_scale: 1.0,
            audio_power: 0.5,
            elapsed: 1.0,
            delta: 1.0 / 60.0,
            beat_fx_on: false,
            beat_impact: 0.0,
            downbeat_impact: 0.0,
            fired_beats: 0,
        }
    }

    fn visible_one(line: &Line) -> &'static [VisibleLine<'static>] {
        let sequencer = Box::leak(Box::new(crate::styles::diorama::sequencer::Sequencer::new()));
        sequencer.append(
            "emit-test",
            vec![line.clone()],
            0,
            crate::styles::diorama::camera_path::DioramaVec::default(),
        );
        let mounted = crate::styles::diorama::layout::resolve_mounted_indices(0, None, 1);
        let visible = crate::styles::diorama::layout::build_visible_lines(sequencer, &mounted, 0, None, 1.0);
        Box::leak(Box::new(visible)).as_slice()
    }

    #[test]
    fn rotate_identity_and_axis() {
        let identity: Quat = [0.0, 0.0, 0.0, 1.0];
        let rotated = rotate(identity, [1.0, 2.0, 3.0]);
        assert!((rotated[0] - 1.0).abs() < 1e-5 && (rotated[1] - 2.0).abs() < 1e-5);
        let half = std::f64::consts::FRAC_PI_4;
        let q: Quat = [0.0, 0.0, half.sin(), half.cos()];
        let rotated = rotate(q, [1.0, 0.0, 0.0]);
        assert!(rotated[0].abs() < 1e-5, "x rotates away: {rotated:?}");
        assert!((rotated[1] - 1.0).abs() < 1e-5, "onto +y: {rotated:?}");
    }

    #[test]
    fn cache_reuses_and_drops() {
        let mut cache = TextCache::default();
        let line = make_line("夜の歌", 0.0, 2.0);
        let first = cache.unit_layout(&line, 0);
        let second = cache.unit_layout(&line, 0);
        assert!(Arc::ptr_eq(&first, &second), "same line+epoch reuses the layout");
        let swapped = cache.unit_layout(&line, 1);
        assert!(!Arc::ptr_eq(&first, &swapped), "an epoch bump re-lays-out");
    }

    #[test]
    fn active_line_emits_effect_layers_per_unit() {
        let line = make_line("夜", 0.0, 1.0);
        let visible = visible_one(&line);
        let mut cache = TextCache::default();
        let mut state = ActiveTextState::default();
        let fx = effects(&[]);
        // Step once at the sung instant so the envelopes charge.
        for _ in 0..30 {
            emit_text_quads(
                visible,
                0,
                None,
                0.5,
                &mut cache,
                &mut state,
                [0.0, 0.0, -5.2],
                [0.9, 0.9, 0.95],
                [1.0, 0.6, 0.3],
                &fx,
                55.0,
                1.6,
            );
        }
        let quads = emit_text_quads(
            visible,
            0,
            None,
            0.5,
            &mut cache,
            &mut state,
            [0.0, 0.0, -5.2],
            [0.9, 0.9, 0.95],
            [1.0, 0.6, 0.3],
            &fx,
            55.0,
            1.6,
        );
        assert!(quads.iter().any(|quad| quad.color_base[3] > 0.0), "base fill emitted");
        assert!(quads.iter().any(|quad| quad.color_glow[3] > 0.0 && !quad.additive_crisp), "halo emitted");
    }

    #[test]
    fn follow_sing_uses_unified_target_not_brightness() {
        let line = make_line("夜", 1.0, 2.0);
        let visible = visible_one(&line);
        let mut cache = TextCache::default();
        let mut state = ActiveTextState::default();
        let fx = effects(&[]);
        let camera = [0.0, 0.0, -5.2];
        let before = emit_text_quads(
            visible,
            0,
            None,
            0.5,
            &mut cache,
            &mut state,
            camera,
            [1.0, 1.0, 1.0],
            [1.0, 0.5, 0.0],
            &fx,
            55.0,
            1.6,
        );
        for step in 0..30 {
            emit_text_quads(
                visible,
                0,
                None,
                1.0 + step as f64 / 60.0,
                &mut cache,
                &mut state,
                camera,
                [1.0, 1.0, 1.0],
                [1.0, 0.5, 0.0],
                &fx,
                55.0,
                1.6,
            );
        }
        let during = emit_text_quads(
            visible,
            0,
            None,
            1.5,
            &mut cache,
            &mut state,
            camera,
            [1.0, 1.0, 1.0],
            [1.0, 0.5, 0.0],
            &fx,
            55.0,
            1.6,
        );
        let before_base = before.iter().find(|quad| quad.color_base[3] > 0.0).unwrap();
        let during_base = during.iter().find(|quad| quad.color_base[3] > 0.0).unwrap();
        assert!(during_base.color_base[1] < before_base.color_base[1], "dyed toward orange, not merely brightened");
        assert!(
            during.iter().any(|quad| quad.color_glow[3] > before.iter().map(|q| q.color_glow[3]).fold(0.0, f32::max)),
            "halo swells while sung"
        );
    }

    #[test]
    fn soul_ghost_is_crisp_lifted_and_fades_in_after_singing() {
        let line = make_line("夜", 0.0, 0.2);
        let visible = visible_one(&line);
        let mut cache = TextCache::default();
        let mut state = ActiveTextState::default();
        let fx = effects(&[]);
        let camera = [0.0, 0.0, -5.2];
        // Charge while current, then sample just after completion: flight starts at zero by
        // the clock, so with active drift OFF no soul should appear at the exact handoff.
        for step in 0..12 {
            emit_text_quads(
                visible,
                0,
                None,
                step as f64 / 60.0,
                &mut cache,
                &mut state,
                camera,
                [1.0, 1.0, 1.0],
                [1.0, 0.5, 0.0],
                &fx,
                55.0,
                1.6,
            );
        }
        let handoff = emit_text_quads(
            visible,
            0,
            None,
            0.21,
            &mut cache,
            &mut state,
            camera,
            [1.0, 1.0, 1.0],
            [1.0, 0.5, 0.0],
            &fx,
            55.0,
            1.6,
        );
        assert!(
            !handoff.iter().any(|quad| quad.additive_crisp && quad.color_glow[3] > 0.0),
            "flight cannot leak early"
        );
        let mut fx_active = effects(&[]);
        fx_active.soul_active_enabled = true;
        let mut cache = TextCache::default();
        let mut state = ActiveTextState::default();
        for step in 0..30 {
            emit_text_quads(
                visible,
                0,
                None,
                step as f64 / 60.0,
                &mut cache,
                &mut state,
                camera,
                [1.0, 1.0, 1.0],
                [1.0, 0.5, 0.0],
                &fx_active,
                55.0,
                1.6,
            );
        }
        let current = emit_text_quads(
            visible,
            0,
            None,
            0.1,
            &mut cache,
            &mut state,
            camera,
            [1.0, 1.0, 1.0],
            [1.0, 0.5, 0.0],
            &fx_active,
            55.0,
            1.6,
        );
        assert!(
            current.iter().any(|quad| quad.additive_crisp && quad.color_glow[3] > 0.0),
            "active drift emits the crisp ghost"
        );
    }

    #[test]
    fn keyword_colours_only_the_matched_unit_when_sung() {
        let word_colors = [WordColor { word: "夜".into(), color: "#ff0000".into() }];
        let line = make_line("夜の", 0.0, 1.0);
        let visible = visible_one(&line);
        let mut cache = TextCache::default();
        let mut state = ActiveTextState::default();
        let fx = effects(&word_colors);
        for step in 0..30 {
            emit_text_quads(
                visible,
                0,
                None,
                step as f64 / 60.0,
                &mut cache,
                &mut state,
                [0.0, 0.0, -5.2],
                [1.0, 1.0, 1.0],
                [0.0, 0.0, 1.0],
                &fx,
                55.0,
                1.6,
            );
        }
        let quads = emit_text_quads(
            visible,
            0,
            None,
            0.25,
            &mut cache,
            &mut state,
            [0.0, 0.0, -5.2],
            [1.0, 1.0, 1.0],
            [0.0, 0.0, 1.0],
            &fx,
            55.0,
            1.6,
        );
        let fills: Vec<_> = quads.iter().filter(|quad| quad.color_base[3] > 0.0).collect();
        assert!(fills.len() >= 2, "both units have fills");
        assert!(
            fills.iter().any(|quad| quad.color_base[0] == 1.0 && quad.color_base[1] < 1.0),
            "keyword unit dyes red"
        );
        assert!(
            fills.iter().any(|quad| quad.color_base[1] == 1.0),
            "ordinary unit still rests/dyes through the shared path"
        );
    }
}
