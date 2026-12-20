// Original hanabi/hanabiSky.ts: the night-sky gradient under every paragraph scene and the
// credits — deep indigo at the zenith, violet mid-sky, a festival peach-purple glow at the
// horizon, hues leaning 30% toward the theme accent. Runtime-level, not fading with paragraph
// transitions. Pure colour math here; painting the gradient is the GPU layer's business.

/// The four sky stops top to bottom as (position, rgb) pairs.
pub fn resolve_hanabi_sky_stops(accent: u32) -> [(f64, u32); 4] {
    let (hue, saturation, _) = hsl_of_hex(accent);
    let lean = |base: f64| if saturation < 0.2 { base } else { lean_hue(base, hue, 0.3) };
    [
        (0.0, rgb_of_hsl(lean(0.66), 0.62, 0.06)),
        (0.45, rgb_of_hsl(lean(0.7), 0.5, 0.11)),
        (0.82, rgb_of_hsl(lean(0.8), 0.48, 0.19)),
        (1.0, rgb_of_hsl(lean(0.9), 0.55, 0.27)),
    ]
}

fn hsl_of_hex(hex: u32) -> (f64, f64, f64) {
    let r = ((hex >> 16) & 255) as f64 / 255.0;
    let g = ((hex >> 8) & 255) as f64 / 255.0;
    let b = (hex & 255) as f64 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < 1e-9 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

/// Hue moves toward target by amount along the shortest way around the wheel.
fn lean_hue(from: f64, to: f64, amount: f64) -> f64 {
    let mut delta = to - from;
    if delta > 0.5 {
        delta -= 1.0;
    }
    if delta < -0.5 {
        delta += 1.0;
    }
    from + delta * amount
}

fn rgb_of_hsl(h: f64, s: f64, l: f64) -> u32 {
    let h = ((h % 1.0) + 1.0) % 1.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h * 6.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h * 6.0).floor() as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let channel = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    (channel(r) << 16) | (channel(g) << 8) | channel(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_stops_dark_to_festival() {
        let stops = resolve_hanabi_sky_stops(0xff7a8a);
        let lum = |c: u32| ((c >> 16) & 255) + ((c >> 8) & 255) + (c & 255);
        assert!(lum(stops[0].1) < lum(stops[3].1), "deep zenith, glowing horizon");
    }

    #[test]
    fn grey_accents_keep_base_hues() {
        let a = resolve_hanabi_sky_stops(0x000000);
        let b = resolve_hanabi_sky_stops(0xffffff);
        assert_eq!(a[0].1, b[0].1, "achromatic accents leave the hues alone");
    }

    #[test]
    fn saturated_accents_shift_hue() {
        let neutral = resolve_hanabi_sky_stops(0x808080);
        let red = resolve_hanabi_sky_stops(0xff0000);
        assert_ne!(neutral[0].1, red[0].1);
    }
}
