// Tempera's backing-resolution snapping, ported from visualizer/pixi/pixiTextureBudget.ts.
// Pixi pools full-frame filter textures by the next power of two on each axis, so the port
// gives up only the resolution that actually moves the render targets into a cheaper bucket.

use folia_core::LyricRenderQuality;

/// How much resolution a snap may give up, as a fraction of what was asked for.
pub const TEXTURE_POOL_MAX_RESOLUTION_DROP: f64 = 0.25;

fn next_pow2(value: u32) -> u32 {
    value.max(1).next_power_of_two()
}

/// The pooled texture size one axis of a full-viewport pass occupies, epsilon included.
pub fn texture_pool_axis(css_size: f64, resolution: f64) -> u32 {
    next_pow2((css_size * resolution - 1e-6).ceil().max(1.0) as u32)
}

/// The highest resolution that puts this axis one pool bucket lower.
fn step_down_candidate(css_size: f64, resolution: f64) -> Option<f64> {
    let bucket = texture_pool_axis(css_size, resolution);
    (bucket >= 2).then(|| f64::from(bucket / 2) / css_size)
}

/// `snapResolutionToTexturePool`: keep the requested resolution unless a candidate within the
/// original 25% drop lands the pooled full-frame targets in a smaller power-of-two bucket.
pub fn snap_resolution_to_texture_pool(css_width: f64, css_height: f64, resolution: f64) -> f64 {
    if ![css_width, css_height, resolution].iter().all(|value| value.is_finite() && *value > 0.0) {
        return resolution;
    }
    let lowest = resolution * (1.0 - TEXTURE_POOL_MAX_RESOLUTION_DROP.clamp(0.0, 1.0));
    let candidates = [step_down_candidate(css_width, resolution), step_down_candidate(css_height, resolution)]
        .into_iter()
        .flatten()
        .filter(|candidate| *candidate > 0.0 && *candidate < resolution && *candidate >= lowest);

    let mut best = resolution;
    let mut best_area =
        u64::from(texture_pool_axis(css_width, resolution)) * u64::from(texture_pool_axis(css_height, resolution));
    for candidate in candidates {
        let area =
            u64::from(texture_pool_axis(css_width, candidate)) * u64::from(texture_pool_axis(css_height, candidate));
        if area < best_area {
            best_area = area;
            best = candidate;
        }
    }
    best
}

/// The renderer's actual resolution: the style's base texture density multiplied by the
/// resolved global/per-style quality scale (with the original 3x supersampling cap), then
/// snapped against this viewport's texture-pool buckets.
pub fn render_resolution(width: f64, height: f64, texture_resolution: f64, quality: LyricRenderQuality) -> f64 {
    let ratio = f64::from(quality.pixel_ratio(texture_resolution as f32));
    snap_resolution_to_texture_pool(width, height, ratio)
}

/// Physical pixels in the scene textures for a logical viewport at `resolution`.
pub fn physical_size(width: f64, height: f64, resolution: f64) -> [u32; 2] {
    [(width * resolution).round().max(1.0) as u32, (height * resolution).round().max(1.0) as u32]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_only_into_a_cheaper_pool_bucket() {
        let snapped = snap_resolution_to_texture_pool(781.0, 850.0, 1.5);
        assert!((snapped - 1024.0 / 850.0).abs() < 1e-9, "README example snaps to 1.2047: {snapped}");
        assert_eq!(texture_pool_axis(781.0, snapped) * texture_pool_axis(850.0, snapped), 1024 * 1024);
    }

    #[test]
    fn rejects_a_drop_beyond_twenty_five_percent() {
        assert_eq!(snap_resolution_to_texture_pool(2000.0, 1200.0, 1.5), 1.5);
    }

    #[test]
    fn ranks_candidates_by_bucket_area_not_by_resolution() {
        let snapped = snap_resolution_to_texture_pool(1030.0, 520.0, 1.0);
        assert!((snapped - 512.0 / 520.0).abs() < 1e-9, "height candidate wins the extra half bucket");
        assert_eq!(texture_pool_axis(1030.0, snapped), 1024);
        assert_eq!(texture_pool_axis(520.0, snapped), 512);
    }

    #[test]
    fn quality_scale_multiplies_before_snapping() {
        let quality = LyricRenderQuality { scale: 0.5, ..Default::default() };
        let snapped = render_resolution(781.0, 850.0, 1.5, quality);
        assert!(snapped <= 0.75 && snapped > 0.0, "the 0.5x quality scale applies to the 1.5x base");
    }
}
