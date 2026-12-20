//! OKLab/OKLCH color math for the theme engine, ported line-for-line from
//! Electron `src/utils/oklab.ts` (Björn Ottosson's matrices). sRGB channels are
//! 0-255 unclamped inside the converters, matching the original.

pub const GAMUT_EPSILON: f64 = 1e-4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklab {
    pub l: f64,
    pub a: f64,
    pub b: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

fn to_linear(channel: f64) -> f64 {
    let value = channel / 255.0;
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

fn from_linear(value: f64) -> f64 {
    255.0 * if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
}

fn linear_from_oklab(lab: Oklab) -> [f64; 3] {
    let l = (lab.l + 0.3963377774 * lab.a + 0.2158037573 * lab.b).powi(3);
    let m = (lab.l - 0.1055613458 * lab.a - 0.0638541728 * lab.b).powi(3);
    let s = (lab.l - 0.0894841775 * lab.a - 1.2914855480 * lab.b).powi(3);
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    ]
}

pub fn srgb_to_oklab(r: f64, g: f64, b: f64) -> Oklab {
    let red = to_linear(r);
    let green = to_linear(g);
    let blue = to_linear(b);
    let l = (0.4122214708 * red + 0.5363325363 * green + 0.0514459929 * blue).cbrt();
    let m = (0.2119034982 * red + 0.6806995451 * green + 0.1073969566 * blue).cbrt();
    let s = (0.0883024619 * red + 0.2817188376 * green + 0.6299787005 * blue).cbrt();
    Oklab {
        l: 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        a: 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        b: 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    }
}

/// sRGB 0-255 channels, clamped into range — out-of-gamut input is clipped,
/// not mapped, exactly as upstream.
pub fn oklab_to_srgb(lab: Oklab) -> [f64; 3] {
    linear_from_oklab(lab).map(|v| from_linear(v.clamp(0.0, 1.0)))
}

pub fn oklab_to_oklch(lab: Oklab) -> Oklch {
    let hue = lab.b.atan2(lab.a) * 180.0 / std::f64::consts::PI;
    Oklch {
        l: lab.l,
        c: lab.a.hypot(lab.b),
        h: if hue < 0.0 { hue + 360.0 } else { hue },
    }
}

pub fn oklch_to_oklab(color: Oklch) -> Oklab {
    let radians = color.h * std::f64::consts::PI / 180.0;
    Oklab { l: color.l, a: color.c * radians.cos(), b: color.c * radians.sin() }
}

pub fn srgb_to_oklch(r: f64, g: f64, b: f64) -> Oklch {
    oklab_to_oklch(srgb_to_oklab(r, g, b))
}

fn is_in_gamut(lab: Oklab) -> bool {
    linear_from_oklab(lab).iter().all(|v| *v >= -GAMUT_EPSILON && *v <= 1.0 + GAMUT_EPSILON)
}

/// `fitOklchToSrgb`: binary-search the chroma down (16 steps) until the colour
/// fits sRGB; lightness and hue stay put.
pub fn fit_oklch_to_srgb(color: Oklch) -> Oklch {
    let l = color.l.clamp(0.0, 1.0);
    let target = Oklch { l, c: color.c.max(0.0), h: color.h };
    if is_in_gamut(oklch_to_oklab(target)) {
        return target;
    }
    let mut low = 0.0f64;
    let mut high = target.c;
    for _ in 0..16 {
        let middle = (low + high) / 2.0;
        if is_in_gamut(oklch_to_oklab(Oklch { l, c: middle, h: color.h })) {
            low = middle;
        } else {
            high = middle;
        }
    }
    Oklch { l, c: low, h: color.h }
}

/// Euclidean distance in OKLab (ΔE_ok); ~0.02 is a just-noticeable difference.
pub fn oklab_distance(from: Oklab, to: Oklab) -> f64 {
    ((from.l - to.l).powi(2) + (from.a - to.a).powi(2) + (from.b - to.b).powi(2)).sqrt()
}
