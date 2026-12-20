// Original hanabi/mg/mgMath.ts: pure math shared by the MG parts library — clamps, easings
// (overshoot / spring / stepped), deterministic noise, colour mixing, string hashing.

pub const TAU: f64 = std::f64::consts::PI * 2.0;

pub fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

pub fn clamp(value: f64, low: f64, high: f64) -> f64 {
    value.clamp(low, high)
}

pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

pub fn fract(value: f64) -> f64 {
    value - value.floor()
}

/// Modulo landing inside [0, span) — correct for negatives too.
pub fn wrap(value: f64, span: f64) -> f64 {
    value - span * (value / span).floor()
}

pub fn ease_out_quad(t: f64) -> f64 {
    1.0 - (1.0 - clamp01(t)).powi(2)
}

pub fn ease_out_cubic(t: f64) -> f64 {
    1.0 - (1.0 - clamp01(t)).powi(3)
}

pub fn ease_in_cubic(t: f64) -> f64 {
    clamp01(t).powi(3)
}

pub fn ease_in_quad(t: f64) -> f64 {
    clamp01(t).powi(2)
}

pub fn ease_in_out_cubic(t: f64) -> f64 {
    let x = clamp01(t);
    if x < 0.5 { 4.0 * x * x * x } else { 1.0 - (-2.0 * x + 2.0).powi(3) / 2.0 }
}

pub fn ease_out_expo(t: f64) -> f64 {
    let x = clamp01(t);
    if x >= 1.0 { 1.0 } else { 1.0 - 2f64.powf(-10.0 * x) }
}

/// Overshoot: shoots past 1 and settles back; larger overshoot reaches farther.
pub fn ease_out_back(t: f64, overshoot: f64) -> f64 {
    let x = clamp01(t) - 1.0;
    1.0 + x * x * ((overshoot + 1.0) * x + overshoot)
}

/// Wind-up: pulls back first then launches.
pub fn ease_in_back(t: f64, overshoot: f64) -> f64 {
    let x = clamp01(t);
    x * x * ((overshoot + 1.0) * x - overshoot)
}

/// Underdamped spring from 0 to 1: seconds elapsed, freq in Hz, decay in 1/s.
pub fn spring(seconds: f64, freq: f64, decay: f64) -> f64 {
    if seconds <= 0.0 { 0.0 } else { 1.0 - (-decay * seconds).exp() * (TAU * freq * seconds).cos() }
}

/// Quantise 0..1 into steps (MG's one-beat-one-notch).
pub fn stepped(t: f64, steps: f64) -> f64 {
    ((clamp01(t) * steps).floor() / steps).min(1.0)
}

/// One notch per beat: each beat jumps to the next step with an overshoot ease.
pub fn beat_steps(beats: f64, snap: f64) -> f64 {
    let whole = beats.floor();
    whole + ease_out_back(fract(beats) / snap, 2.2)
}

/// Deterministic noise: the same (n, salt) always yields the same [0, 1) value. The classic
/// sine-hash — note this differs from the integer mix hash in text/animations.rs.
pub fn hash01(n: f64, salt: f64) -> f64 {
    fract((n * 127.1 + salt * 311.7).sin() * 43758.5453123)
}

/// String to 32-bit hash (FNV-1a over UTF-16 units, as the original), salting per-frame noise.
pub fn hash_string(key: &str) -> u32 {
    let mut hash = 0x811c9dc5u32;
    for unit in key.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(16777619);
    }
    hash
}

/// 0xRRGGBB per-channel linear mixing.
pub fn mix_color(a: u32, b: u32, t: f64) -> u32 {
    let k = clamp01(t);
    if k <= 0.0 {
        return a;
    }
    if k >= 1.0 {
        return b;
    }
    let channel = |shift: u32| {
        let av = ((a >> shift) & 255) as f64;
        let bv = ((b >> shift) & 255) as f64;
        (av + (bv - av) * k).round() as u32
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

pub const WHITE: u32 = 0xffffff;
/// The gold of burning powder (kiku crowns, willow, palm).
pub const GOLD: u32 = 0xffc760;
/// Orange embers inside trails.
pub const EMBER: u32 = 0xff9a3c;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_deterministic_and_bounded() {
        for i in 0..100 {
            let a = hash01(i as f64, 3.0);
            assert!((0.0..1.0).contains(&a), "in range: {a}");
            assert_eq!(a, hash01(i as f64, 3.0), "deterministic");
        }
    }

    #[test]
    fn spring_settles_at_one() {
        assert!((spring(2.0, 2.6, 7.0) - 1.0).abs() < 0.01, "settled");
        assert_eq!(spring(0.0, 2.6, 7.0), 0.0, "starts at zero");
    }

    #[test]
    fn beat_steps_jump_per_beat() {
        assert_eq!(beat_steps(0.0, 0.35), 0.0);
        let mid = beat_steps(1.0, 0.35);
        assert!((1.0..2.5).contains(&mid), "jumped past one: {mid}");
    }

    #[test]
    fn mix_color_endpoints() {
        assert_eq!(mix_color(0xff0000, 0x00ff00, 0.0), 0xff0000);
        assert_eq!(mix_color(0xff0000, 0x00ff00, 1.0), 0x00ff00);
        assert_eq!(mix_color(0xff0000, 0x00ff00, 0.5), 0x808000, "halfway per channel");
    }

    #[test]
    fn wrap_handles_negatives() {
        assert_eq!(wrap(-0.5, 1.0), 0.5);
        assert_eq!(wrap(2.5, 1.0), 0.5);
    }
}
