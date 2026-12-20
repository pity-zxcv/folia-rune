// Cadenza: one active line broken into words and scattered around a larger hero word.

mod envelopes;
mod place;
mod tuning;

use std::collections::HashMap;
use std::sync::Arc as Rc;

use folia_core::{AnimationIntensity, Line};
use folia_lyrics::Reveal;
use folia_visualizer_core::canvas::{Frame, Text};
use folia_visualizer_core::core::{Point, Size, Vector};

use crate::styles::glow::scale_around;
use crate::{Scene, color};

pub use envelopes::{
    GLOW, MOTION, Motion, Status, Timing, WIDTH_RATIO, WordMotion, glow_envelope, line_fade, motion, status, timing_of,
};
pub use place::{Placement, font_px, font_px_tuned, layout};
pub use tuning::manifest;

pub struct LineLayout {
    placements: Vec<Placement>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    start: u64,
    width: u32,
    height: u32,
    font: u32,
    intensity: u8,
    salt: u64,
}

#[derive(Clone, Copy)]
struct Follower {
    x: f64,
    y: f64,
    rotation: f64,
    scale: f64,
    body_alpha: f64,
    blur: f64,
    active_mix: f64,
    glow_alpha: f64,
}

#[derive(Default)]
pub struct Cache {
    entries: Vec<(Key, Rc<LineLayout>)>,
    followers: HashMap<u64, Follower>,
    follower_line: Option<u64>,
    follower_ms: Option<f64>,
}

impl Cache {
    pub fn layout(
        &mut self,
        line: &Line,
        size: Size,
        font_scale: f32,
        intensity: AnimationIntensity,
        salt: u64,
        width_ratio: f64,
        theme: &folia_core::Theme,
    ) -> Rc<LineLayout> {
        self.layout_with_font(
            line,
            size,
            font_scale,
            intensity,
            (salt, width_ratio, crate::BOLD, envelopes::FONT_SCALE),
            theme,
        )
    }

    fn layout_with_font(
        &mut self,
        line: &Line,
        size: Size,
        font_scale: f32,
        intensity: AnimationIntensity,
        options: (u64, f64, folia_visualizer_core::core::Font, f32),
        theme: &folia_core::Theme,
    ) -> Rc<LineLayout> {
        let (salt, width_ratio, font, tuning_font_scale) = options;
        let key = Key {
            start: line.start.to_bits(),
            width: size.width.to_bits(),
            height: size.height.to_bits(),
            font: font_scale.to_bits(),
            intensity: match intensity {
                AnimationIntensity::Calm => 0,
                AnimationIntensity::Normal => 1,
                AnimationIntensity::Chaotic => 2,
            },
            salt,
        };
        if let Some((_, hit)) = self.entries.iter().find(|(held, _)| *held == key) {
            return Rc::clone(hit);
        }
        let layout = Rc::new(LineLayout {
            placements: place::layout_with_options(
                line,
                size.width,
                size.height,
                font_scale,
                intensity,
                width_ratio,
                font,
                theme,
                tuning_font_scale,
            ),
        });
        if self.entries.len() == 4 {
            self.entries.remove(0);
        }
        self.entries.push((key, Rc::clone(&layout)));
        layout
    }
}

fn follower_dt(cache: &mut Cache, now_ms: f64) -> f64 {
    let dt = cache.follower_ms.map_or(1.0 / 60.0, |last| ((now_ms - last) / 1000.0).clamp(1.0 / 240.0, 0.05));
    cache.follower_ms = Some(now_ms);
    dt
}

fn line_key(line: &Line) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    line.start.to_bits().hash(&mut hash);
    line.end.to_bits().hash(&mut hash);
    line.text.hash(&mut hash);
    line.words.len().hash(&mut hash);
    hash.finish()
}

fn placement_key(line: u64, placement: &Placement, index: usize) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    line.hash(&mut hash);
    index.hash(&mut hash);
    placement.word_index.hash(&mut hash);
    placement.start.to_bits().hash(&mut hash);
    placement.end.to_bits().hash(&mut hash);
    placement.text.hash(&mut hash);
    hash.finish()
}

fn mix(from: f64, to: f64, amount: f64) -> f64 {
    from + (to - from) * amount
}

#[allow(clippy::too_many_arguments)]
fn follower_pose(
    cache: &mut Cache,
    line_key: u64,
    placement_index: usize,
    draw_index: usize,
    placement: &Placement,
    timing: &Timing,
    scene: &Scene<'_>,
    size: Size,
    focus_y: f64,
    motion_energy: f64,
    motion_amount: f64,
    dt: f64,
) -> Follower {
    let time = scene.time;
    let instant = timing.hints.reveal == Reveal::Instant;
    let status = status(time, timing, placement.start, placement.end);
    let passed_alpha = if instant {
        0.0
    } else if scene.theme.intensity == AnimationIntensity::Chaotic {
        0.9
    } else {
        0.82
    };
    let pulse = if status == Status::Active && !instant {
        1.0 + (time * 10.0 + placement.start * 5.0).sin() * 0.04 * motion_amount
    } else {
        1.0
    };
    let drift = if instant { 0.0 } else { envelopes::passed_drift(time, placement.end) };
    let target_scale = match status {
        Status::Waiting if !instant => (placement.scale * 0.5).max(0.5),
        Status::Active if !instant => placement.scale * 1.3 * pulse,
        _ => placement.scale,
    };
    let target_rotation = match status {
        Status::Waiting if !instant => 20.0,
        Status::Passed if !instant => placement.passed_rotate * drift,
        _ => 0.0,
    };
    let local_x = (time * 1.2 + draw_index as f64 * 0.6).sin() * motion_energy * 4.0;
    let local_y = (time * 1.5 + draw_index as f64 * 0.4).cos() * motion_energy * 2.5;
    let passed_x = if status == Status::Passed { placement.passed_drift_x * drift } else { 0.0 };
    let passed_y = if status == Status::Passed { placement.passed_drift_y * drift } else { 0.0 };
    let target_x = f64::from(size.width) / 2.0 + placement.x + local_x + passed_x;
    let target_y = focus_y + placement.y + local_y + passed_y;
    let target_body_alpha = match status {
        Status::Waiting => 0.0,
        Status::Active => 1.0,
        Status::Passed => passed_alpha,
    };
    let target_blur = if status == Status::Waiting && !instant { 10.0 } else { 0.0 };
    let target_active_mix = envelopes::body_mix(time, timing, placement.start, placement.end);
    let target_glow_alpha = glow_envelope(time, timing, placement.start, placement.end);
    let born_active = instant && time >= placement.start;
    let key = placement_key(line_key, placement, placement_index);
    let follower = cache.followers.entry(key).or_insert_with(|| Follower {
        x: f64::from(size.width) / 2.0 + placement.x,
        y: focus_y + placement.y,
        rotation: if born_active { target_rotation } else { target_rotation + 16.0 },
        scale: if born_active { target_scale } else { (placement.scale * 0.5).max(0.5) },
        body_alpha: if born_active { target_body_alpha } else { 0.0 },
        blur: if born_active { target_blur } else { 10.0 },
        active_mix: if born_active { target_active_mix } else { 0.0 },
        glow_alpha: if born_active { target_glow_alpha } else { 0.0 },
    });
    let transform = 1.0 - (-11.0 * dt).exp();
    let visual = 1.0 - (-14.0 * dt).exp();
    follower.x = mix(follower.x, target_x, transform);
    follower.y = mix(follower.y, target_y, transform);
    follower.rotation = mix(follower.rotation, target_rotation, transform);
    follower.scale = mix(follower.scale, target_scale, transform);
    follower.body_alpha = mix(follower.body_alpha, target_body_alpha, visual);
    follower.blur = mix(follower.blur, target_blur, visual);
    follower.active_mix = mix(follower.active_mix, target_active_mix, visual);
    follower.glow_alpha = mix(follower.glow_alpha, target_glow_alpha, 1.0 - (-16.0 * dt).exp());
    *follower
}

/// Draws the active line. `audio.power` lifts the cloud and floats each word, as `audioPower / 255`.
pub fn draw(scene: &Scene<'_>, cache: &mut Cache, frame: &mut Frame, size: Size) {
    let dt = follower_dt(cache, crate::clock::wall_ms());
    let Some(index) = folia_lyrics::active_line(&scene.lyrics.lines, scene.time) else {
        return;
    };
    let line = &scene.lyrics.lines[index];
    let scale = scene.font_scale;
    let manifest = tuning::manifest();
    let tuning_font_scale = scene.tuning.number(manifest, "fontScale");
    let width_ratio = f64::from(scene.tuning.number(manifest, "widthRatio"));
    let motion_amount = f64::from(scene.tuning.number(manifest, "motionAmount"));
    let glow = f64::from(scene.tuning.number(manifest, "glowIntensity"));
    let layout = cache.layout_with_font(
        line,
        size,
        scale,
        scene.theme.intensity,
        (scene.layout_key(), width_ratio, scene.typography.font(crate::BOLD), tuning_font_scale),
        scene.theme,
    );
    let line_key = line_key(line);
    if cache.follower_line != Some(line_key) {
        cache.followers.clear();
        cache.follower_line = Some(line_key);
    }
    let timing = timing_of(line);
    let (opacity, line_scale) = line_fade(scene.time, line, &timing);
    if opacity <= 0.01 {
        return;
    }
    let origin = Point::new(size.width / 2.0, size.height * 0.42);
    let energy = (f64::from(scene.audio.power) / 255.0).clamp(0.0, 1.0);
    let motion_energy = energy * motion_amount;
    let lift = (scene.time * 2.3).sin() * (3.0 + motion_energy * 8.0);
    frame.with_save(|frame| {
        scale_around(frame, origin, line_scale, 0.0);
        let px = font_px_tuned(
            size.width,
            envelopes::graphemes(&line.text).len(),
            line.words.len().max(1),
            scale,
            tuning_font_scale,
        );
        let mut placement_index = 0usize;
        for bucket in buckets(&layout.placements, scene.time, &timing) {
            for index in bucket {
                let focus_y = f64::from(size.height) * 0.42 + lift;
                let follower = follower_pose(
                    cache,
                    line_key,
                    index,
                    placement_index,
                    &layout.placements[index],
                    &timing,
                    scene,
                    size,
                    focus_y,
                    motion_energy,
                    motion_amount,
                    dt,
                );
                let ctx = Paint { scene, timing: &timing, opacity, font_px: px, glow, energy, follower, chorus: line.is_chorus };
                placement_index += 1;
                paint(frame, &layout.placements[index], &ctx);
            }
        }
    });
}

fn buckets(placements: &[Placement], time: f64, timing: &Timing) -> [Vec<usize>; 3] {
    let mut order = [Vec::new(), Vec::new(), Vec::new()];
    for (index, placement) in placements.iter().enumerate() {
        let bucket = match status(time, timing, placement.start, placement.end) {
            Status::Waiting => 0,
            Status::Passed => 1,
            Status::Active => 2,
        };
        order[bucket].push(index);
    }
    order
}

struct Paint<'a> {
    scene: &'a Scene<'a>,
    timing: &'a Timing,
    opacity: f64,
    font_px: f32,
    glow: f64,
    energy: f64,
    follower: Follower,
    chorus: bool,
}

fn paint(frame: &mut Frame, placement: &Placement, paint: &Paint<'_>) {
    let Paint { scene, timing, opacity, font_px, glow, energy, follower: posed, .. } = *paint;
    if posed.body_alpha * opacity < 0.015 && posed.glow_alpha * opacity < 0.015 {
        return;
    }
    let left = posed.x;
    let baseline = posed.y;
    // The chorus ripple: a circle swelling with the word's progress, drawn in
    // UNSCALED screen space exactly as upstream strokes it on the canvas.
    if paint.chorus
        && status(scene.time, timing, placement.start, placement.end) == Status::Active
        && !placement.interlude
    {
        let floor = if timing.hints.reveal == folia_lyrics::Reveal::Fast { 0.045 } else { 0.01 };
        let progress = ((scene.time - placement.start) / (placement.end - placement.start).max(floor)).clamp(0.0, 1.0);
        let visual_width = placement.width * posed.scale;
        let visual_height = placement.height * posed.scale;
        // The radius reads the highlight height (×1.08 while active), the
        // centre the plain visual height — upstream keeps the two apart.
        let radius = visual_width.max(visual_height * 1.08) * (0.55 + progress * 0.45);
        let scaled_left = left - (visual_width - placement.width) / 2.0;
        let alpha = 0.45 * (1.0 - progress) * posed.body_alpha * opacity;
        if radius > 0.0 && alpha > 0.004 {
            let center = Point::new((scaled_left + visual_width / 2.0) as f32, (baseline - visual_height * 0.42) as f32);
            frame.stroke(
                &folia_visualizer_core::canvas::Path::circle(center, radius as f32),
                folia_visualizer_core::canvas::Stroke::default()
                    .with_width(1.2)
                    .with_color(color(placement.color, alpha as f32)),
            );
        }
    }
    let anchor = Point::new((left + placement.width / 2.0) as f32, (baseline - placement.height * 0.42) as f32);
    frame.with_save(|frame| {
        frame.translate(Vector::new(anchor.x, anchor.y));
        frame.rotate((posed.rotation as f32).to_radians());
        frame.scale(posed.scale as f32);
        // Upstream: non-split intensity is envelope × chased × tuning, the
        // split path's per-glyph char glow already plays the envelope's role
        // there — pass the two factors separately so each path gets its own.
        let envelope = glow_envelope(scene.time, timing, placement.start, placement.end);
        paint_glow(
            frame,
            scene,
            placement,
            timing,
            (posed.glow_alpha.clamp(0.0, 1.0) * opacity, envelope),
            font_px,
            (glow, 1.0 + energy * 0.22),
        );
        let body = scene.theme.primary.mix(placement.color, posed.active_mix as f32);
        fill(
            frame,
            &placement.text,
            0.0,
            color(body, (posed.body_alpha * opacity) as f32),
            font_px,
            scene.typography.font(crate::BOLD),
        );
    });
}

fn paint_glow(
    frame: &mut Frame,
    scene: &Scene<'_>,
    placement: &Placement,
    timing: &Timing,
    glow_parts: (f64, f64),
    font_px: f32,
    glow_scale: (f64, f64),
) {
    let (glow_scale, blur) = glow_scale;
    let (chased, envelope) = glow_parts;
    if chased <= 0.02 {
        return;
    }
    let split = timing.hints.reveal == folia_lyrics::Reveal::Normal && !placement.cjk && placement.glyphs.len() > 1;
    let tint = color(placement.color, 1.0);
    let spread = (1.08 * blur) as f32;
    if !split {
        frame.with_save(|frame| {
            frame.scale(spread);
            fill(
                frame,
                &placement.text,
                0.0,
                fade(tint, envelope * chased * 0.55 * glow_scale),
                font_px,
                scene.typography.font(crate::BOLD),
            );
        });
        return;
    }
    for (index, glyph) in placement.glyphs.iter().enumerate() {
        let next = placement.glyphs.get(index + 1).map(|next| next.offset);
        let width = next.unwrap_or(placement.width as f32) - glyph.offset;
        let intensity = envelopes::char_glow(scene.time, placement.end, glyph.start, glyph.end);
        let x = glyph.offset + width / 2.0 - placement.width as f32 / 2.0;
        fill(
            frame,
            &glyph.text,
            x,
            fade(tint, chased * intensity * 0.7 * glow_scale),
            font_px,
            scene.typography.font(crate::BOLD),
        );
    }
}

fn fade(mut tint: folia_visualizer_core::core::Color, alpha: f64) -> folia_visualizer_core::core::Color {
    tint.a = (alpha as f32).clamp(0.0, 1.0);
    tint
}

fn fill(frame: &mut Frame, text: &str, x: f32, color: folia_visualizer_core::core::Color, font_px: f32, font: folia_visualizer_core::core::Font) {
    frame.fill_text(Text {
        content: text.to_owned(),
        position: Point::new(x, 0.0),
        color,
        size: font_px.into(),
        font,
        align_x: folia_visualizer_core::core::text::Alignment::Center,
        align_y: folia_visualizer_core::core::alignment::Vertical::Center,
        shaping: folia_visualizer_core::core::text::Shaping::Advanced,
        ..Text::default()
    });
}
