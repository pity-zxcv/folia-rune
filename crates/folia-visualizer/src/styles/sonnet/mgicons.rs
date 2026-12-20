// Original sonnet/sonnetIcons.ts plus the icon-particle half of sonnetBackgroundDecor.ts:
// validated Lucide theme icons (falling back to Flower), the deterministic particle-slot
// schedule, and the entry/audio animation helpers. The pixi SVG texture cache is a host-shell
// detail; the port tessellates the shared flattened Lucide outlines directly into sonnet's mesh.

use std::collections::HashSet;
use std::sync::Arc;

use crate::theme_icons::{self, Outline};

pub const FALLBACK_ICON: &str = "Flower";

/// A Lucide icon whose flattened 24×24 outline is ready for mesh emission.
#[derive(Debug, Clone)]
pub struct ResolvedIcon {
    pub name: String,
    pub outline: Arc<Outline>,
}

/// One icon particle of the background-decor layer. Positions are shot-local pixels, exactly
/// where the original places the sprite node; animation fields are the sprite's initial facts.
#[derive(Debug, Clone)]
pub struct IconParticle {
    pub outline: Arc<Outline>,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    /// Nominal particle half-size shared with the shape particles.
    pub p_size: f32,
    /// The original SVG texture's raster size: `192 + (iconIndex % 4) * 32`.
    pub texture_size: f32,
    /// pixi's initial sprite scale after assigning `width = pSize * 7` to a texture of
    /// `texture_size` pixels. Geometry is emitted directly at display size, but the stroke width
    /// still follows this raster scale exactly.
    pub base_scale: f32,
    pub base_alpha: f32,
    pub entry_phase: f64,
    pub preferred_duration: f64,
    pub phase: f64,
    pub color: [f32; 3],
}

fn normalized_name(name: &str) -> String {
    name.bytes().filter(u8::is_ascii_alphanumeric).map(|byte| (byte as char).to_ascii_lowercase()).collect()
}

/// loadSonnetIconNames: valid unique theme names in input order, or Flower when none resolve.
/// Rust has no asynchronous chunk loading boundary — lucide-static-svg is already resident — so
/// resolution is synchronous while preserving the same accepted/fallback set.
pub fn resolve_icons(names: &[String]) -> Vec<ResolvedIcon> {
    let mut seen = HashSet::new();
    let mut resolved = Vec::new();
    for name in names {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = normalized_name(trimmed);
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        if let Some(outline) = theme_icons::outline(trimmed) {
            resolved.push(ResolvedIcon { name: trimmed.to_string(), outline });
        }
    }
    if resolved.is_empty() {
        if let Some(outline) = theme_icons::outline(FALLBACK_ICON) {
            resolved.push(ResolvedIcon { name: FALLBACK_ICON.to_string(), outline });
        }
    }
    resolved
}

/// buildSonnetIconParticleIndices: spread icons through the particle slots while guaranteeing
/// every available theme icon appears. `None` slots remain ordinary shape particles.
pub fn icon_particle_indices(icon_count: usize, particle_count: usize, seed: u32) -> Vec<Option<usize>> {
    if icon_count == 0 {
        return vec![None; particle_count];
    }
    // The original uses Math.ceil(particleCount / 4), then guarantees at least iconCount slots.
    let icon_particle_count = particle_count.min(((particle_count + 3) / 4).max(icon_count));
    let mut emitted = 0usize;
    (0..particle_count)
        .map(|index| {
            let previous_band = index * icon_particle_count / particle_count.max(1);
            let current_band = (index + 1) * icon_particle_count / particle_count.max(1);
            if current_band == previous_band {
                return None;
            }
            let icon_index = (seed as usize + emitted) % icon_count;
            emitted += 1;
            Some(icon_index)
        })
        .collect()
}

/// resolveSonnetIconEntryPhase — one icon receives the 0.12 phase, many spread 0.04..0.86.
pub fn icon_entry_phase(index: usize, icon_count: usize) -> f64 {
    if icon_count <= 1 {
        return 0.12;
    }
    let safe_index = index.min(icon_count - 1);
    0.04 + (safe_index as f64 / (icon_count - 1) as f64) * 0.82
}

/// resolveSonnetIconEntryDuration.
pub fn icon_entry_duration(scene_duration: f64, preferred_duration: f64) -> f64 {
    let scene_duration = scene_duration.max(0.01);
    preferred_duration.max(0.01).min((scene_duration * 0.18).max(0.08)).min(scene_duration)
}

/// resolveSonnetIconEntryDelay.
pub fn icon_entry_delay(entry_phase: f64, scene_duration: f64, entry_duration: f64) -> f64 {
    entry_phase.clamp(0.0, 1.0) * (scene_duration - entry_duration).max(0.0)
}

/// normalizeAudioLevel of the original runtime: byte analyser values divide by 255, normalized
/// values pass through, both clamped to 0..1.
pub fn normalize_audio_level(value: f32) -> f64 {
    let value = f64::from(value);
    (if value > 1.0 { value / 255.0 } else { value }).clamp(0.0, 1.0)
}

/// The mixed/gated band target feeding icon breathing when smart-beat onset pop is inactive.
pub fn icon_audio_target(bass: f32, vocal: f32, power: f32) -> f64 {
    let energy =
        normalize_audio_level(bass) * 0.34 + normalize_audio_level(vocal) * 0.52 + normalize_audio_level(power) * 0.14;
    let gated = ((energy - 0.08) / 0.92).max(0.0);
    (gated.powf(0.68) * 1.35).min(1.0)
}

/// One attack-fast/release-slow smoothing step, exactly the per-frame closure in sonnetShotMg.
pub fn smooth_icon_audio(current: f64, target: f64) -> f64 {
    let rate = if target > current { 0.34 } else { 0.16 };
    current + (target - current) * rate
}

/// The per-icon frame alpha/scale after entry, loop pulse and the selected audio path.
pub fn icon_frame(
    particle: &IconParticle,
    time: f64,
    shot_start: f64,
    shot_end: f64,
    onset_pop: bool,
    onset_k: f64,
    onset_scale: f64,
    smoothed_audio: f64,
) -> (f64, f64) {
    let scene_duration = (shot_end - shot_start).max(0.01);
    let entry_duration = icon_entry_duration(scene_duration, particle.preferred_duration);
    let entry_delay = icon_entry_delay(particle.entry_phase, scene_duration, entry_duration);
    let entry_progress = ((time - shot_start - entry_delay) / entry_duration).clamp(0.0, 1.0);
    let entry_eased = 1.0 - (1.0 - entry_progress).powi(3);
    let loop_pulse = ((time - shot_start) * std::f64::consts::PI * 0.7 + particle.phase).sin() * 0.5 + 0.5;
    let audio_scale = if onset_pop { onset_scale } else { 1.0 + smoothed_audio * 0.42 };
    let loop_scale = 1.0 + loop_pulse * 0.025;
    let alpha_lift = if onset_pop { 0.86 + onset_k * 0.24 } else { 0.72 + smoothed_audio * 0.38 };
    let alpha = (particle.base_alpha as f64 * entry_eased * (alpha_lift + loop_pulse * 0.03)).min(1.0);
    let scale = (0.72 + entry_eased * 0.28) * audio_scale * loop_scale;
    (alpha, scale)
}

/// Tessellate one icon into shot-local mesh coordinates. The outline coordinates are in the
/// Lucide 24×24 viewBox; display size matches the original sprite (`pSize * 7`). Stroke width
/// follows the raster texture scaling of `absoluteStrokeWidth: true` (3.5 texture pixels scaled
/// by the sprite scale). Round SVG caps/joins are approximated by the mesh stroke's mitered
/// joins — a documented mesh-pipeline approximation.
pub fn append_icon(mesh: &mut Vec<f32>, particle: &IconParticle, animation_scale: f64, alpha: f64) {
    if alpha <= 0.0 || animation_scale <= 0.0 {
        return;
    }
    let mut graphics = super::mgart::Graphics::new();
    let display_size = particle.p_size * 7.0;
    let geometry_scale = display_size / 24.0 * animation_scale as f32;
    let stroke_width = (3.5 * particle.base_scale * animation_scale as f32).max(0.35);
    let (sin, cos) = particle.rotation.sin_cos();
    for contour in particle.outline.iter() {
        if contour.len() < 2 {
            continue;
        }
        let points: Vec<(f32, f32)> = contour
            .iter()
            .map(|point| {
                let x = (point[0] - 12.0) * geometry_scale;
                let y = (point[1] - 12.0) * geometry_scale;
                (x * cos - y * sin + particle.x, x * sin + y * cos + particle.y)
            })
            .collect();
        let closed = points
            .first()
            .zip(points.last())
            .is_some_and(|(first, last)| (first.0 - last.0).hypot(first.1 - last.1) <= 1e-5);
        graphics.polyline_round(
            &points,
            stroke_width,
            [particle.color[0], particle.color[1], particle.color[2], alpha as f32],
            closed,
        );
    }
    mesh.extend_from_slice(&graphics.vertices);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particle_indices_match_original_bands() {
        // particleCount 12, iconCount 2 => iconParticleCount 3. The band crossings emit at
        // indices 3, 7 and 11 (not at 0: the first crossing completes a band only at index 3).
        assert_eq!(
            icon_particle_indices(2, 12, 7),
            vec![None, None, None, Some(7 % 2), None, None, None, Some(8 % 2), None, None, None, Some(9 % 2),]
        );
        assert!(icon_particle_indices(0, 12, 7).iter().all(Option::is_none));
    }

    #[test]
    fn entry_helpers_match_original_constants() {
        assert_eq!(icon_entry_phase(0, 1), 0.12);
        assert!((icon_entry_phase(0, 3) - 0.04).abs() < 1e-12);
        assert!((icon_entry_phase(2, 3) - 0.86).abs() < 1e-12);
        assert!((icon_entry_duration(4.0, 0.7) - 0.7).abs() < 1e-12);
        assert!((icon_entry_duration(1.0, 0.7) - 0.18).abs() < 1e-12);
        assert!((icon_entry_delay(0.5, 4.0, 0.7) - 1.65).abs() < 1e-12);
    }

    #[test]
    fn fallback_flower_resolves() {
        let icons = resolve_icons(&[]);
        assert_eq!(icons.len(), 1);
        assert_eq!(icons[0].name, FALLBACK_ICON);
        assert!(!icons[0].outline.is_empty());
    }

    #[test]
    fn audio_path_matches_original_mix_gate_and_smoothing() {
        let bass = 128.0;
        let vocal = 64.0;
        let power = 32.0;
        let energy: f64 = (128.0 / 255.0) * 0.34 + (64.0 / 255.0) * 0.52 + (32.0 / 255.0) * 0.14;
        let expected = (((energy - 0.08) / 0.92).max(0.0f64).powf(0.68) * 1.35).min(1.0);
        assert!((icon_audio_target(bass, vocal, power) - expected).abs() < 1e-12);
        assert!((smooth_icon_audio(0.0, 1.0) - 0.34).abs() < 1e-12);
        assert!((smooth_icon_audio(1.0, 0.0) - 0.84).abs() < 1e-12);
    }
}
