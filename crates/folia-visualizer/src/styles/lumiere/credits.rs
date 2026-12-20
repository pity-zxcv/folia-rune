// End credits: a fixed shaft of light, protractor/viewfinder line art, motes, the title as a
// no-drift lyric window, and artist/album detail labels above the ordinary scene.

use folia_core::{Line, Word};
use folia_render::glyphs::{Batch, Mark, Sprite};
use folia_render_text::glyphs::shape;
use folia_visualizer_core::core::Size;

use super::beams::{self, Drive, MAX_BEAMS, shaft};
use super::field::{Camera, View};
use super::gpu::{DECOR_BYTES, Pass};
use super::palette;
use super::profiles::Type;
use super::program::hash_text;
use super::text::{self, Decay, Light, Setup, Window, WindowRegion};
use super::tuning::Tuning;
use super::{art, field, gpu};

const TITLE_START: f64 = 1.5;
const TITLE_SPAN: f64 = 2.4;
const TITLE_STEP: f64 = 0.14;
const PREBUILD: f64 = 4.0;
const MOTE: f32 = 2.0;
const NODE: f32 = 3.0;
const TAU: f32 = std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, Default)]
pub struct CreditsFrame {
    pub active: bool,
    pub lyric_alpha: f32,
    pub lyric_blur: f32,
    pub poster_alpha: f32,
    pub poster_offset_y: f32,
    pub poster_scale: f32,
}

fn smooth(v: f32) -> f32 {
    let t = v.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `resolveLumiereCreditsFrame`: lyric exit over 1.6s, poster enter from 0.5s over 1.4s.
pub fn frame(time: f64, final_end: f64) -> CreditsFrame {
    let elapsed = time - final_end;
    if elapsed <= 0.0 {
        return CreditsFrame {
            active: false,
            lyric_alpha: 1.0,
            lyric_blur: 0.0,
            poster_alpha: 0.0,
            poster_offset_y: 0.0,
            poster_scale: 0.985,
        };
    }
    let exit = smooth((elapsed / 1.6) as f32);
    let enter = smooth(((elapsed - 0.5) / 1.4) as f32);
    CreditsFrame {
        active: true,
        lyric_alpha: 1.0 - exit,
        lyric_blur: exit * 10.0,
        poster_alpha: enter,
        poster_offset_y: 0.0,
        poster_scale: 0.985 + 0.015 * enter,
    }
}

pub fn has_metadata(scene: &crate::Scene<'_>) -> bool {
    !scene.title.trim().is_empty() || !scene.artist.trim().is_empty() || !scene.album.trim().is_empty()
}

fn title_line(title: &str) -> Line {
    let chars: Vec<String> = title.chars().map(|c| c.to_string()).collect();
    let step = TITLE_STEP.min(TITLE_SPAN / chars.len().max(1) as f64);
    Line {
        text: title.to_owned(),
        start: TITLE_START,
        end: TITLE_START + step * chars.len() as f64 + 0.6,
        words: chars
            .into_iter()
            .enumerate()
            .map(|(i, text)| Word {
                text,
                start: TITLE_START + i as f64 * step,
                end: TITLE_START + (i + 1) as f64 * step,
                syllables: None,
            })
            .collect(),
        ..Line::default()
    }
}

/// Lazily built poster geometry. The window and meshes are keyed by everything baked into them;
/// construction starts only inside the original four-second prebuild window.
pub struct Poster {
    key: Option<u64>,
    window: Option<Window>,
    title: Option<Line>,
    lines: Vec<f32>,
    particles: Vec<f32>,
    split: [u32; 2],
    glyphs: Batch,
}

impl Default for Poster {
    fn default() -> Self {
        Self {
            key: None,
            window: None,
            title: None,
            lines: Vec::new(),
            particles: Vec::new(),
            split: [0, 0],
            glyphs: Batch::default(),
        }
    }
}

impl Poster {
    fn ensure(&mut self, scene: &crate::Scene<'_>, size: Size, tuning: Tuning) {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (scene.title.trim(), scene.artist.trim(), scene.album.trim()).hash(&mut h);
        (size.width.to_bits(), size.height.to_bits()).hash(&mut h);
        scene.typography.fingerprint().hash(&mut h);
        (tuning.mote_amount.to_bits(), tuning.line_art, tuning.text_only).hash(&mut h);
        let key = h.finish();
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        self.lines.clear();
        self.particles.clear();
        self.split = [0, 0];
        let (width, height) = (size.width.max(1.0), size.height.max(1.0));
        let aspect = width / height;
        let title = scene.title.trim();
        self.title = (!title.is_empty()).then(|| title_line(title));
        self.window = self.title.as_ref().map(|line| {
            Window::new(
                Setup {
                    font: scene.typography.font(text::LYRIC_FONT),
                    keywords: Vec::new(),
                    width,
                    height,
                    region: WindowRegion { cx: 0.5 * aspect, cy: 0.49, w: 0.6 * aspect, h: 0.2 },
                    hero_px: 0.1 * height,
                    neighbors: 1,
                    decay: Decay { strength: 0.0, delay: 1.0 },
                    always_fly: tuning.trails,
                    drift: 0.0,
                    letter_spacing: 0.06,
                    seed: format!("{}:lumiere:credits:title", scene.seed),
                },
                std::slice::from_ref(line),
                vec![Type::Horizontal],
            )
        });
        if !tuning.text_only {
            let mut mesh = art::Mesh::new();
            art::halo(aspect * 0.5, 0.03, 0.3, 0.55, 0.0, &mut mesh);
            art::frame(aspect, [0.16, 0.27, 0.84, 0.7], 0.1, 0.32, &mut mesh);
            let mut rng = art::Rng(hash_text(2_166_136_261, "lumiere:credits"));
            art::sparks(aspect, 14, &mut rng, 0.3, None, &mut mesh);
            art::write_lines(&mesh, 0.8, 1.0e9, 1.0, &mut self.lines);
            for node in &mesh.nodes {
                push_particle(
                    &mut self.particles,
                    [node.x, node.y, node.size, node.delay],
                    [node.phase, 0.8, 1.0e9, 1.0],
                    [0.0, NODE, 0.0, 0.0],
                );
            }
            self.split = [0, (self.particles.len() / 12) as u32];
            let count = (260.0 * tuning.mote_amount).round().max(0.0) as usize;
            let mut rng = art::Rng(hash_text(2_166_136_261, "lumiere:credits:motes"));
            for _ in 0..count.min(512) {
                let depth = rng.next();
                let x = rng.next() * (aspect + 0.16) - 0.08;
                let y = rng.next() * 1.16 - 0.08;
                let pa = rng.next() * TAU;
                let pb = rng.next() * TAU;
                let fa = 0.6 + rng.next() * 0.8;
                let fb = 0.5 + rng.next() * 0.9;
                let tp = rng.next() * TAU;
                let tf = 0.8 + rng.next() * 2.2;
                let radius = 0.004 + (0.013 - 0.004) * depth * depth;
                push_particle(&mut self.particles, [x, y, depth, pa], [pb, fa, fb, tp], [radius, MOTE, tf, 0.0]);
            }
        }
    }
}

fn push_particle(out: &mut Vec<f32>, a: [f32; 4], b: [f32; 4], c: [f32; 4]) {
    out.extend_from_slice(&a);
    out.extend_from_slice(&b);
    out.extend_from_slice(&c);
}

fn pack(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn write4(out: &mut [u8], index: usize, value: [f32; 4]) {
    let at = index * 16;
    if at + 16 <= out.len() {
        for (i, v) in value.iter().enumerate() {
            out[at + i * 4..at + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
    }
}

fn view(scene: &crate::Scene<'_>, size: Size, tuning: Tuning, elapsed: f64, frame: CreditsFrame) -> View {
    let width = size.width.max(1.0);
    let height = size.height.max(1.0);
    let aspect = width / height;
    let time = elapsed.max(0.0) as f32;
    let rise = smooth((time - 0.6) / 1.6);
    let ignite = if time >= 0.9 { 1.2 * (-(time - 0.9) / 0.4).exp() } else { 0.0 };
    let palette = palette::palette(scene.theme, tuning.theme_color_mix);
    let drive = Drive {
        intensity: rise * tuning.light_intensity * frame.poster_alpha,
        bass: 0.0,
        color: palette.light,
        local: time,
    };
    let mut first = shaft();
    first.spread = 0.1;
    first.width = 0.06;
    first.length = 0.9;
    first.intensity = 0.85;
    let mut second = shaft();
    second.spread = 0.3;
    second.width = 0.1;
    second.length = 0.6;
    second.softness = 0.9;
    second.intensity = 0.22;
    second.streaks = 0.85;
    second.streak_freq = 26.0;
    second.core = 0.3;
    let mut beams = [beams::Resolved::ZERO; MAX_BEAMS];
    beams[0] = beams::resolve(first, time, aspect, drive);
    beams[1] = beams::resolve(second, time, aspect, drive);
    View {
        beams,
        count: 2,
        width,
        height,
        time,
        fog_density: 0.9 * tuning.fog_density,
        fog_tyndall: 0.12,
        fog_scale: 2.4,
        fog_warp: 0.9,
        fog_drift: [0.008, -0.04],
        fog_ambient: 0.03 * tuning.fog_density * frame.poster_alpha,
        octaves: tuning.octaves(),
        color: palette.light,
        glare: [0.5 * aspect, 0.0, 0.12, 0.8 * rise * tuning.light_intensity * (1.0 + ignite) * frame.poster_alpha],
        glare_streak: 0.45,
        palette,
        base: [0.0, 0.0, 0.0],
        camera: Camera {
            x: width / 2.0,
            y: height / 2.0 + frame.poster_offset_y * height,
            pivot_x: width / 2.0,
            pivot_y: height / 2.0,
            scale: frame.poster_scale,
            rotation: 0.0,
        },
        profile: 0,
        previous: None,
        lead: 0,
        handoff: 1.0,
        enter: rise,
        exit: frame.poster_alpha,
        ignite: 0.0,
    }
}

fn uniform(alpha: f32) -> [u8; DECOR_BYTES] {
    let mut out = [0u8; DECOR_BYTES];
    write4(&mut out, 0, [0.004, -0.01, 0.02, 9.0]);
    write4(&mut out, 1, [0.5, 0.015 * alpha, 1.3, alpha]);
    write4(&mut out, 2, [0.006, -0.002, 0.012, 14.0]);
    write4(&mut out, 3, [0.2, 0.02, 0.3, 1.0]);
    write4(&mut out, 4, [0.0, 0.0, 0.22, 0.0]);
    write4(&mut out, 5, [alpha, 0.0, 0.0, 0.0]);
    out
}

/// Build the above-scene credits pass. Returns `None` before the original prebuild window,
/// for instrumental songs, or when no metadata exists (matching `LumiereCreditsLayer`).
pub fn stage(
    poster: &mut Poster,
    scene: &crate::Scene<'_>,
    size: Size,
    tuning: Tuning,
    final_end: Option<f64>,
) -> Option<Pass> {
    let end = final_end?;
    if !has_metadata(scene) || scene.time < end - PREBUILD {
        return None;
    }
    poster.ensure(scene, size, tuning);
    let frame = frame(scene.time, end);
    if !frame.active || frame.poster_alpha <= 0.002 {
        return None;
    }
    let elapsed = scene.time - end;
    let view = view(scene, size, tuning, elapsed, frame);
    let light = Light {
        beams: &view.beams[..view.count as usize],
        light: view.palette.light,
        lit: view.palette.lit,
        unlit: view.palette.unlit,
        unlit_alpha: tuning.unlit_opacity,
        intensity: smooth((elapsed as f32 - 0.4) / 0.8) * frame.poster_alpha,
        exit: frame.poster_alpha,
        hide_trails: tuning.hide_trails,
        camera: &view.camera,
        height: view.height,
    };
    let mut sprites = poster.glyphs.lock();
    sprites.clear();
    if let (Some(window), Some(line)) = (&mut poster.window, &poster.title) {
        window.paint(std::slice::from_ref(line), elapsed.max(0.0), &light, &mut sprites);
    }
    details(scene, &view, elapsed.max(0.0), frame.poster_alpha, &mut sprites);
    drop(sprites);
    Some(Pass {
        bytes: field::pack(&view),
        decor: uniform(frame.poster_alpha),
        lines: (!poster.lines.is_empty() && tuning.line_art && !tuning.text_only).then(|| pack(&poster.lines)),
        particles: (!poster.particles.is_empty() && !tuning.text_only).then(|| pack(&poster.particles)),
        split: poster.split,
        kind: "lumiere-credits",
        bloom: tuning.bloom,
        text_bloom: tuning.text_bloom,
        glyphs: poster.glyphs.clone(),
        echo: 0,
        text_only: false,
        base: view.base,
        veil: [0.0; 4],
        graphics_scale: tuning.graphics_scale(),
        slot: 0,
        owner: std::sync::Weak::new(),
        publish_blur: false,
    })
}

fn details(scene: &crate::Scene<'_>, view: &View, time: f64, poster_alpha: f32, sprites: &mut Vec<Sprite>) {
    let title_len = scene.title.trim().chars().count();
    let title_done =
        if title_len > 0 { TITLE_START + TITLE_SPAN.min(TITLE_STEP * title_len as f64) - 0.6 } else { 0.0 };
    let size = (view.height * 0.028).max(13.0);
    let font = scene.typography.font(text::LYRIC_FONT);
    let rows = [
        (scene.artist.trim().to_uppercase(), 0.35, size, 0.32, view.palette.lit, 0.9),
        (scene.album.trim().to_owned(), 0.65, size * 0.85, 0.16, view.palette.unlit, 1.2),
    ];
    for (text, y, px, spacing, color, delay) in rows {
        if text.is_empty() {
            continue;
        }
        let alpha = smooth(((time - (delay + title_done)) / 1.4) as f32) * 0.9 * poster_alpha;
        if alpha <= 0.002 {
            continue;
        }
        label(
            &text,
            px,
            spacing,
            [color[0], color[1], color[2], alpha],
            [view.width / 2.0, y as f32 * view.height],
            font,
            view,
            sprites,
        );
    }
}

fn label(
    text: &str,
    px: f32,
    spacing: f32,
    color: [f32; 4],
    center: [f32; 2],
    font: folia_visualizer_core::core::Font,
    view: &View,
    sprites: &mut Vec<Sprite>,
) {
    let shaped = shape(text, px, font);
    let tracking = px * spacing;
    let width = shaped.width + tracking * shaped.glyphs.len().saturating_sub(1) as f32;
    let origin = text::through(&view.camera, [center[0] - width / 2.0, center[1] - px * 0.35]);
    let axes = text::camera_axes(&view.camera);
    for (index, glyph) in shaped.glyphs.iter().copied().enumerate() {
        sprites.push(Sprite {
            mark: Mark::Glyph { glyph, size: px, outline: 0.0, max_scale: f32::MAX },
            anchor: origin,
            pen: [glyph.x + index as f32 * tracking, glyph.y - shaped.baseline],
            axes,
            color,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_frame_matches_the_documented_timeline() {
        assert!(!frame(10.0, 12.0).active);
        let mid = frame(13.0, 12.0);
        assert!(mid.active);
        assert!(mid.lyric_alpha < 1.0 && mid.lyric_blur > 0.0);
        assert!(mid.poster_alpha > 0.0 && mid.poster_scale > 0.985);
        let late = frame(20.0, 12.0);
        assert_eq!(late.lyric_alpha, 0.0);
        assert_eq!(late.lyric_blur, 10.0);
        assert_eq!(late.poster_alpha, 1.0);
        assert_eq!(late.poster_scale, 1.0);
    }
}
