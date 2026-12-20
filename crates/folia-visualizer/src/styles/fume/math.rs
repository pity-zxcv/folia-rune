//! `fumeMath.ts`: small numeric, easing and seeding helpers shared across fume.

pub fn clamp(value: f64, min: f64, max: f64) -> f64 {
    value.max(min).min(max)
}

pub fn mix(from: f64, to: f64, amount: f64) -> f64 {
    from + (to - from) * amount
}

pub fn quadratic_bezier(from: f64, control: f64, to: f64, amount: f64) -> f64 {
    let t = clamp(amount, 0.0, 1.0);
    let inverse = 1.0 - t;
    inverse * inverse * from + 2.0 * inverse * t * control + t * t * to
}

pub fn ease_out_cubic(value: f64) -> f64 {
    1.0 - (1.0 - clamp(value, 0.0, 1.0)).powi(3)
}

pub fn ease_in_cubic(value: f64) -> f64 {
    clamp(value, 0.0, 1.0).powi(3)
}

pub fn ease_in_out_cubic(value: f64) -> f64 {
    let t = clamp(value, 0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

/// Glow envelope rising with easeOut to the peak then falling with easeIn (`resolveDelayedGlowEnvelope`).
pub fn delayed_glow_envelope(progress: f64, peak_progress: f64) -> f64 {
    let normalized = clamp(progress, 0.0, 1.0);
    let peak = clamp(peak_progress, 0.05, 0.95);
    if normalized <= peak {
        ease_out_cubic(normalized / peak)
    } else {
        1.0 - ease_in_cubic((normalized - peak) / (1.0 - peak))
    }
}

pub fn is_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        ('\u{4e00}'..='\u{9fff}').contains(&c)
            || ('\u{3040}'..='\u{30ff}').contains(&c)
            || ('\u{ac00}'..='\u{d7af}').contains(&c)
    })
}

/// `hashString`: FNV-1a over UTF-16 code units, identical to the cappella one.
pub fn hash_string(input: &str) -> u32 {
    crate::seed_hash::hash_seed(input)
}

/// `seeded`: stable 0..1 hash fraction.
pub fn seeded(seed: &str) -> f64 {
    (hash_string(seed) % 10000) as f64 / 10000.0
}
