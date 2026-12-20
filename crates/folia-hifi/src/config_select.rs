// Exact `selectHifiEngineConfig` from upstream useHifiSettingsStore.ts.

use crate::HifiConfig;

/// The settings-store fields the selector reads. Kept crate-local so the
/// store schema can evolve without making folia-hifi depend on folia-store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HifiPreferenceSnapshot {
    pub mpv_path: String,
    pub audio_device: String,
    pub exclusive: bool,
    pub dsd_mode_dop: bool,
    pub software_volume: bool,
}

fn clamp_unit(value: f64) -> f64 {
    if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 }
}

// fdlibm's cube root, the implementation JavaScript engines expose as
// `Math.cbrt`. Rust's platform `cbrt` is one ulp low for inputs such as 0.5,
// which is observable in the exact mpv volume sent upstream.
fn js_cbrt(x: f64) -> f64 {
    const B1: u32 = 715094163;
    const B2: u32 = 696219795;
    const P0: f64 = 1.87595182427177009643;
    const P1: f64 = -1.88497979543377169875;
    const P2: f64 = 1.62142972010535446614;
    const P3: f64 = -0.758397934778766047437;
    const P4: f64 = 0.145996192886612446982;

    let bits = x.to_bits();
    let high = (bits >> 32) as u32;
    let low = bits as u32;
    let sign = high & 0x8000_0000;
    let magnitude = high & 0x7fff_ffff;
    if magnitude >= 0x7ff0_0000 {
        return x + x;
    }
    if magnitude < 0x0010_0000 {
        if (magnitude | low) == 0 {
            return x;
        }
    }

    let mut t_high = if magnitude < 0x0010_0000 {
        let scaled = f64::from_bits(0x4350_0000_u64 << 32) * x;
        let scaled_high = ((scaled.to_bits() >> 32) as u32) & 0x7fff_ffff;
        sign | (scaled_high / 3 + B2)
    } else {
        sign | (magnitude / 3 + B1)
    };
    t_high &= 0xffff_ffff;
    let mut t = f64::from_bits((t_high as u64) << 32);

    let r = (t * t) * (t / x);
    t *= (P0 + r * (P1 + r * P2)) + ((r * r) * r) * (P3 + r * P4);

    t = f64::from_bits((t.to_bits().wrapping_add(0x8000_0000)) & 0xffff_ffff_c000_0000);
    let s = t * t;
    let r = x / s;
    let w = t + t;
    let r = (r - t) / (w + r);
    t + t * r
}

/// Upstream checks `trim()` only to decide whether a manual path exists;
/// a non-empty path is then passed through with its original whitespace.
/// Volume is mpv percent on the inverse cubic curve, without rounding.
pub fn select_hifi_engine_config(settings: &HifiPreferenceSnapshot, app_volume: f64, muted: bool) -> HifiConfig {
    HifiConfig {
        mpv_path: if settings.mpv_path.trim().is_empty() { None } else { Some(std::path::PathBuf::from(&settings.mpv_path)) },
        audio_device: if settings.audio_device.is_empty() { "auto".to_owned() } else { settings.audio_device.clone() },
        exclusive: settings.exclusive,
        dsd_mode: if settings.dsd_mode_dop { "dop".to_owned() } else { "pcm".to_owned() },
        software_volume: settings.software_volume,
        volume: js_cbrt(clamp_unit(app_volume)) * 100.0,
        muted,
        ao: None,
    }
}
