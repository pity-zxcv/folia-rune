// Original pendoloBeatFx.ts: the clockwork's beat effects as stepped state — the hub shockwave
// lens, jewel flares, mesh sparks, dial lights and the downbeat shake. Pure logic; the GPU
// overlay mesh (pendoloBeatFxDraw) and the drums-driven wave origin are wired incrementally.
use folia_core::{BeatEvent, DrumHits};

pub const MAX_SPARKS: usize = 192;
/// Per spark: x, y, vx, vy (CSS px, px/s), life left, life at birth.
pub const SPARK_STRIDE: usize = 6;
const SPARK_GRAVITY: f32 = 120.0;
const SPARK_DRAG: f32 = 3.0;

/// How long a wave takes to cross the screen: most of a beat, floored and capped.
pub const WAVE_SECONDS: f32 = 0.5;
const WAVE_SHARE_OF_BEAT: f32 = 0.85;
const WAVE_MIN_SECONDS: f32 = 0.3;
/// The dials the wave lights as it passes (shares of the wheel's radius).
pub const TICK_DIAL: f32 = 1.15;
pub const OUTER_DIAL: f32 = 1.4;
const DIAL_LIGHT_DECAY_SECONDS: f32 = 0.45;
const FLARE_DECAY_SECONDS: f32 = 0.25;
const SHAKE_DECAY: f32 = 9.0;
const SHAKE_PX: f32 = 8.0;

/// How far the lens pushes what it passes (a share of its distance) and how much it lights it.
pub const WAVE_PUSH: f32 = 0.2;
pub const WAVE_LIGHT: f32 = 1.8;
/// How far the lens tints what it lights toward the effect colour.
pub const WAVE_TINT: f32 = 0.5;

/// The beat clock's weak-beat floor, matching beatFx/clock's BEAT_FX_WEAK_BEAT_FLOOR.
const WEAK_BEAT_FLOOR: f32 = 0.35;

/// Drumhead strikes: a snare at least this strong tilts the head toward where it struck.
pub const DRUM_TILT_SHARE: f32 = 0.4;
pub const DRUM_TILT_PX: f32 = 10.0;
pub const DRUM_TILT_DECAY: f32 = 9.0;
pub const DRUM_TILT_HZ: f32 = 8.0;
/// A kick swells the whole head by up to this share, wobbling at DRUM_BREATH_HZ.
pub const DRUM_BREATH: f32 = 0.035;
pub const DRUM_BREATH_HZ: f32 = 6.0;
pub const DRUM_BREATH_SECONDS: f32 = 0.15;
pub const DRUM_SHAKE_SHARE: f32 = 0.6;
/// The halo's decay envelope: falls off fast, so each hit reads as a separate glow.
pub const DRUM_GLOW_FALL_SECONDS: f32 = 0.15;
pub const DRUM_GLOW_SCALE: f32 = 0.55;
/// Peak alpha of the halo's front band, additive.
pub const HALO_ALPHA: f32 = 0.45;

const GOLD: [u8; 3] = [243, 196, 107];

fn to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rn = r as f32 / 255.0;
    let gn = g as f32 / 255.0;
    let bn = b as f32 / 255.0;
    let max = rn.max(gn).max(bn);
    let min = rn.min(gn).min(bn);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f32::EPSILON {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if (max - rn).abs() < f32::EPSILON {
        (gn - bn) / d + if gn < bn { 6.0 } else { 0.0 }
    } else if (max - gn).abs() < f32::EPSILON {
        (bn - rn) / d + 2.0
    } else {
        (rn - gn) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> [u8; 3] {
    if s == 0.0 {
        let v = (l * 255.0).round() as u8;
        return [v, v, v];
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let channel = |t0: f32| {
        let t = (t0 % 1.0 + 1.0) % 1.0;
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [
        (channel(h + 1.0 / 3.0) * 255.0).round() as u8,
        (channel(h) * 255.0).round() as u8,
        (channel(h - 1.0 / 3.0) * 255.0).round() as u8,
    ]
}

/// The effects' colour from the theme accent: lifted to at least 60% saturation and 70%
/// lightness so it glows on a dark background; gold when the accent is near grey.
pub fn effect_color(accent: folia_core::Rgb) -> [u8; 3] {
    let [r, g, b] = [accent.r, accent.g, accent.b];
    let (h, s, l) = to_hsl(r, g, b);
    if s < 0.12 {
        return GOLD;
    }
    from_hsl(h, s.max(0.6), l.max(0.7))
}
const PUNCH_RANGE_DB: f32 = 30.0;

#[derive(Clone, Copy, Default)]
pub struct BeatTriggers {
    pub beats: u32,
    pub downbeats: u32,
    /// Plain strengths, no accent.
    pub beat_gain: f32,
    pub downbeat_gain: f32,
    /// With the beat's accent (impact × track scale), for the shockwave.
    pub beat_accent_gain: f32,
    pub downbeat_accent_gain: f32,
}

/// The strongest kick, snare and hat heard since the previous frame, 0 for none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrumFrame {
    pub kick: f32,
    pub snare: f32,
    pub hat: f32,
}

/// `readDrumFrame`: consume hit times after `heard` up to `time`. A backwards jump or a jump
/// longer than the original's 0.25 s frame step is a seek: reposition the cursor without firing
/// everything it skipped. Kick, snare and hat are kinds 0, 1 and 2 in the stored analysis.
pub fn drum_frame(hits: &DrumHits, heard: f64, time: f64) -> (DrumFrame, f64) {
    let mut out = DrumFrame::default();
    if time < heard || time - heard > 0.25 {
        return (out, time);
    }
    for index in 0..hits.times.len() {
        let at = hits.times[index];
        if at <= heard || at > time {
            continue;
        }
        let strength = hits.strengths.get(index).copied().unwrap_or(0.0).clamp(0.0, 1.0);
        match hits.kinds.get(index).copied().unwrap_or(0) {
            0 => out.kick = out.kick.max(strength),
            1 => out.snare = out.snare.max(strength),
            2 => out.hat = out.hat.max(strength),
            _ => {}
        }
    }
    (out, time)
}

/// The accent gain: the beat's impact scaled into the floor..1 range by the track dynamics —
/// a simplification of resolveBeatFxAccentGain until the track-scale plumbing lands: impact
/// absent means a middling beat (0.65 as the original's default read).
pub fn accent_gain(impact: Option<f32>, track_scale: f32) -> f32 {
    // No accent data means FULL gain (the track's scale alone) — the original only attenuates
    // when an impact reading exists; a default impact would dim every unanalysed track.
    let Some(impact) = impact else { return track_scale };
    (WEAK_BEAT_FLOOR + (1.0 - WEAK_BEAT_FLOOR) * impact.clamp(0.0, 1.0)) * track_scale
}

/// The triggers the beat events fired since `heard` up to `time`, rhythm-gated: a beat in a bar
/// with no rhythm fires nothing, not even a gear step. Downbeats count as beats too, like the
/// original clock.
pub fn triggers_from_events(
    events: &[BeatEvent],
    heard: f64,
    time: f64,
    beat_strength: f32,
    downbeat_strength: f32,
    track_scale: f32,
) -> (BeatTriggers, f64) {
    let mut out = BeatTriggers::default();
    let mut latest: Option<&BeatEvent> = None;
    let mut latest_down: Option<&BeatEvent> = None;
    let mut new_heard = heard;
    for event in events {
        if event.time <= heard || event.time > time {
            continue;
        }
        new_heard = new_heard.max(event.time);
        if event.rhythmic == Some(false) {
            continue;
        }
        out.beats += 1;
        if event.downbeat {
            out.downbeats += 1;
        }
        if latest.map_or(true, |current| event.time >= current.time) {
            latest = Some(event);
        }
        if event.downbeat && latest_down.map_or(true, |current| event.time >= current.time) {
            latest_down = Some(event);
        }
    }
    out.beat_gain = beat_strength;
    out.downbeat_gain = downbeat_strength;
    out.beat_accent_gain = accent_gain(latest.and_then(|event| event.impact), track_scale) * beat_strength;
    out.downbeat_accent_gain = accent_gain(latest_down.and_then(|event| event.impact), track_scale) * downbeat_strength;
    (out, new_heard)
}

/// How much a wave's beat shows — its halo, the dial lights and the jewel flares — from its
/// accent gain read as decibels, times the strength, at most 1.
pub fn wave_punch(accent: f32, strength: f32) -> f32 {
    let a = accent.clamp(0.0, 1.0);
    if a <= 0.0 || strength <= 0.0 {
        return 0.0;
    }
    let below = (1.0 - a) / (1.0 - WEAK_BEAT_FLOOR);
    (strength * 10f32.powf(-(PUNCH_RANGE_DB / 20.0) * below)).min(1.0)
}

pub struct BeatFxState {
    pub jewel_flare: f32,
    pub small_jewel_flare: f32,
    pub sparks: [f32; MAX_SPARKS * SPARK_STRIDE],
    spark_cursor: usize,
    pub wave_start: f64,
    pub wave_duration: f32,
    pub wave_gain: f32,
    pub wave_x: f32,
    pub wave_y: f32,
    pub wave_punch: f32,
    pub wave_dials: u32,
    pub tick_dial_light: f32,
    pub outer_dial_light: f32,
    pub shake: f32,
}

impl Default for BeatFxState {
    fn default() -> Self {
        BeatFxState {
            jewel_flare: 0.0,
            small_jewel_flare: 0.0,
            sparks: [0.0; MAX_SPARKS * SPARK_STRIDE],
            spark_cursor: 0,
            wave_start: -1.0,
            wave_duration: WAVE_SECONDS,
            wave_gain: 0.0,
            wave_x: 0.0,
            wave_y: 0.0,
            wave_punch: 0.0,
            wave_dials: 0,
            tick_dial_light: 0.0,
            outer_dial_light: 0.0,
            shake: 0.0,
        }
    }
}

/// A point where two gears mesh, with the tangent sparks fly along.
#[derive(Clone, Copy)]
pub struct MeshPoint {
    pub x: f32,
    pub y: f32,
    pub tx: f32,
    pub ty: f32,
}

fn spawn_sparks(state: &mut BeatFxState, points: &[MeshPoint], gain: f32, random: &mut impl FnMut() -> f32) {
    let per_point = (10.0 + 10.0 * gain.min(1.5)).round() as usize;
    for point in points {
        let length = { let l = point.tx.hypot(point.ty); if l == 0.0 { 1.0 } else { l } };
        let tx = point.tx / length;
        let ty = point.ty / length;
        for _ in 0..per_point {
            let direction = if random() < 0.5 { 1.0 } else { -1.0 };
            let speed = 180.0 + random() * 320.0;
            let spread = (random() - 0.5) * 0.9;
            let life = 0.18 + random() * 0.22;
            let at = state.spark_cursor * SPARK_STRIDE;
            state.sparks[at] = point.x;
            state.sparks[at + 1] = point.y;
            state.sparks[at + 2] = (tx * direction + ty * spread) * speed;
            state.sparks[at + 3] = (ty * direction - tx * spread) * speed;
            state.sparks[at + 4] = life;
            state.sparks[at + 5] = life;
            state.spark_cursor = (state.spark_cursor + 1) % MAX_SPARKS;
        }
    }
}

/// Fires what `triggers` asks for and advances every effect by `dt`. `now` is any monotonic
/// clock in seconds; `beat_period` fits the wave's crossing between beats.
pub fn step(
    state: &mut BeatFxState,
    triggers: &BeatTriggers,
    now: f64,
    dt: f32,
    beat_period: f32,
    mesh_points: &[MeshPoint],
    random: &mut impl FnMut() -> f32,
) {
    let wave_gain = if triggers.downbeats > 0 {
        triggers.downbeat_accent_gain
    } else if triggers.beats > 0 {
        triggers.beat_accent_gain
    } else {
        0.0
    };
    if wave_gain > 0.0 {
        state.wave_start = now;
        state.wave_duration = (WAVE_SHARE_OF_BEAT * beat_period).clamp(WAVE_MIN_SECONDS, WAVE_SECONDS);
        state.wave_gain = wave_gain.min(1.5);
        state.wave_x = 0.0;
        state.wave_y = 0.0;
        state.wave_dials = 0;
        // The punch is the accent RATIO read as decibels times the beat's raw strength — passing
        // the gain and 1.0 instead would treat every beat as full-strength and lose the accent.
        let strength = if triggers.downbeats > 0 { triggers.downbeat_gain } else { triggers.beat_gain };
        let punch = if strength > 0.0 {
            wave_punch(wave_gain / strength, strength)
        } else {
            wave_punch(wave_gain, 1.0)
        };
        state.wave_punch = punch;
        state.jewel_flare = state.jewel_flare.max(punch);
        state.small_jewel_flare = state.small_jewel_flare.max(punch);
    }
    if triggers.downbeats > 0 && triggers.downbeat_gain > 0.0 {
        spawn_sparks(state, mesh_points, triggers.downbeat_gain, random);
        state.shake = state.shake.max(triggers.downbeat_gain.min(1.5));
    }
    let flare_decay = (-dt / FLARE_DECAY_SECONDS * 2.3).exp();
    state.jewel_flare *= flare_decay;
    state.small_jewel_flare *= flare_decay;
    state.shake *= (-SHAKE_DECAY * dt).exp();
    let dial_decay = (-dt / DIAL_LIGHT_DECAY_SECONDS * 2.3).exp();
    state.tick_dial_light *= dial_decay;
    state.outer_dial_light *= dial_decay;
    if state.tick_dial_light < 1e-3 {
        state.tick_dial_light = 0.0;
    }
    if state.outer_dial_light < 1e-3 {
        state.outer_dial_light = 0.0;
    }
    if state.jewel_flare < 1e-3 {
        state.jewel_flare = 0.0;
    }
    if state.small_jewel_flare < 1e-3 {
        state.small_jewel_flare = 0.0;
    }
    if state.shake < 0.01 {
        state.shake = 0.0;
    }
    if state.wave_start >= 0.0 && now - state.wave_start > f64::from(state.wave_duration) {
        state.wave_start = -1.0;
    }
    let drag = (-SPARK_DRAG * dt).exp();
    for at in (0..state.sparks.len()).step_by(SPARK_STRIDE) {
        if state.sparks[at + 4] <= 0.0 {
            continue;
        }
        state.sparks[at] += state.sparks[at + 2] * dt;
        state.sparks[at + 1] += state.sparks[at + 3] * dt;
        state.sparks[at + 2] *= drag;
        state.sparks[at + 3] = state.sparks[at + 3] * drag + SPARK_GRAVITY * dt;
        state.sparks[at + 4] -= dt;
    }
}

/// Where the shockwave is, travelling from the hub to `max_radius`; None when none is on.
#[derive(Clone, Copy)]
pub struct WaveFrame {
    pub radius: f32,
    pub band: f32,
    pub strength: f32,
    pub x: f32,
    pub y: f32,
}

pub fn resolve_wave(state: &BeatFxState, now: f64, base_radius: f32, max_radius: f32) -> Option<WaveFrame> {
    if state.wave_start < 0.0 {
        return None;
    }
    let progress = ((now - state.wave_start) as f32) / state.wave_duration;
    if !(0.0..=1.0).contains(&progress) {
        return None;
    }
    let eased = 0.3 * progress + 0.7 * progress * progress;
    let start = base_radius * 0.08;
    Some(WaveFrame {
        radius: start + (max_radius - start) * eased,
        band: 200.0 + 140.0 * state.wave_gain,
        strength: (1.0 - progress).powf(0.8) * (1.3 * state.wave_gain).min(1.3),
        x: state.wave_x,
        y: state.wave_y,
    })
}

/// The halo's opacity as the wave grows out of the hub and fades.
pub fn halo_opacity(state: &BeatFxState, now: f64) -> f32 {
    if state.wave_start < 0.0 {
        return 0.0;
    }
    let progress = ((now - state.wave_start) as f32) / state.wave_duration;
    if !(0.0..=1.0).contains(&progress) {
        return 0.0;
    }
    state.wave_punch * (1.0 - progress).powf(0.5)
}

/// Lights each dial once, the frame the wave's crest passes it.
pub fn light_dials(state: &mut BeatFxState, wave: Option<&WaveFrame>, base_radius: f32) {
    let Some(wave) = wave else { return };
    let light = state.wave_punch;
    if state.wave_dials & 1 == 0 && wave.radius >= base_radius * TICK_DIAL {
        state.wave_dials |= 1;
        state.tick_dial_light = state.tick_dial_light.max(light);
    }
    if state.wave_dials & 2 == 0 && wave.radius >= base_radius * OUTER_DIAL {
        state.wave_dials |= 2;
        state.outer_dial_light = state.outer_dial_light.max(light);
    }
}

/// The lens' bell (0 outside, 1 at the crest) at `distance` from the hub.
pub fn wave_bump(radius: f32, band: f32, distance: f32) -> f32 {
    let u = (distance - (radius - band)) / band;
    if u <= 0.0 || u >= 1.0 {
        return 0.0;
    }
    let s = (std::f32::consts::PI * u).sin();
    s * s
}

/// Where a lyric line's anchor sits relative to the line's text centre, along the radius.
const LINE_TEXT_REACH: f32 = 40.0;

/// The lens on one lyric line `dx, dy` from the hub: how far it pushes the line outward and how
/// much it lights it (0..1).
pub fn line_wave(dx: f32, dy: f32, radius: f32, band: f32, strength: f32) -> (f32, f32, f32) {
    if strength <= 0.0 || band <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let length = dx.hypot(dy);
    let bump = wave_bump(radius, band, length + LINE_TEXT_REACH);
    if bump <= 0.0 || length == 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let push = (length + LINE_TEXT_REACH) * WAVE_PUSH * strength * bump;
    ((dx / length) * push, (dy / length) * push, (WAVE_LIGHT * strength * bump).min(1.0))
}

/// A line's opacity lit by the lens; a line hidden off the arc stays hidden.
pub fn lit_opacity(opacity: f32, light: f32) -> f32 {
    if light > 0.0 { opacity + (1.0 - opacity) * light * (opacity * 4.0).min(1.0) } else { opacity }
}

/// Screen shake offset for this frame, CSS px.
pub fn shake_offset(state: &BeatFxState, random: &mut impl FnMut() -> f32) -> (f32, f32) {
    if state.shake < 0.01 {
        return (0.0, 0.0);
    }
    let amount = SHAKE_PX * state.shake;
    ((random() - 0.5) * 2.0 * amount, (random() - 0.5) * 2.0 * amount)
}

/// Whether anything is still moving or lit, so the overlay pass can be skipped entirely.
pub fn is_idle(state: &BeatFxState) -> bool {
    if state.jewel_flare > 0.01 || state.small_jewel_flare > 0.01 || state.shake > 0.01 {
        return false;
    }
    if state.tick_dial_light > 0.0 || state.outer_dial_light > 0.0 {
        return false;
    }
    if state.wave_start >= 0.0 {
        return false;
    }
    (4..state.sparks.len()).step_by(SPARK_STRIDE).all(|at| state.sparks[at] <= 0.0)
}
