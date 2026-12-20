//! Port of `folia-major/src/components/modal/settings/kit/hexColor.ts`.
//!
//! Colour conversions between HEX text fields and HSV colour-picker values.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Hsv {
    /// 0 to 360.
    pub h: f64,
    /// 0 to 1.
    pub s: f64,
    /// 0 to 1.
    pub v: f64,
}

fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// Reads a colour as it is typed: three or six hex digits, with or without `#`, in either case.
/// Returns `#rrggbb` in lower case, or `None` for anything else.
pub fn parse_hex_color(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let digits = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if (digits.len() != 3 && digits.len() != 6) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let lower = digits.to_ascii_lowercase();
    if lower.len() == 3 {
        let mut out = String::with_capacity(7);
        out.push('#');
        for ch in lower.chars() {
            out.push(ch);
            out.push(ch);
        }
        Some(out)
    } else {
        Some(format!("#{lower}"))
    }
}

/// Whether a text can still become a colour by typing on: hex digits only so far, six at most.
pub fn is_hex_color_start(text: &str) -> bool {
    let trimmed = text.trim();
    let digits = trimmed.strip_prefix('#').unwrap_or(trimmed);
    digits.len() <= 6 && digits.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The hue, saturation and value of a colour; `None` for a text that is not a colour. A grey has hue 0.
pub fn hex_to_hsv(text: &str) -> Option<Hsv> {
    let hex = parse_hex_color(text)?;
    let number = u32::from_str_radix(&hex[1..], 16).ok()?;
    let r = ((number >> 16) & 255) as f64 / 255.0;
    let g = ((number >> 8) & 255) as f64 / 255.0;
    let b = (number & 255) as f64 / 255.0;
    let max = r.max(g).max(b);
    let span = max - r.min(g).min(b);
    let mut h = 0.0;
    if span > 0.0 {
        h = if max == r {
            ((g - b) / span) % 6.0
        } else if max == g {
            (b - r) / span + 2.0
        } else {
            (r - g) / span + 4.0
        };
        h = (h * 60.0 + 360.0) % 360.0;
    }
    Some(Hsv { h, s: if max == 0.0 { 0.0 } else { span / max }, v: max })
}

/// The colour of a hue, a saturation and a value, as `#rrggbb`.
/// The hue goes round; the other two are held in 0 to 1.
pub fn hsv_to_hex(hsv: Hsv) -> String {
    let hue = ((hsv.h % 360.0) + 360.0) % 360.0;
    let saturation = clamp01(hsv.s);
    let value = clamp01(hsv.v);
    let channel = |offset: f64| -> u8 {
        let k = (offset + hue / 60.0) % 6.0;
        let level = value - value * saturation * 0.0_f64.max(k.min(4.0 - k).min(1.0));
        (level * 255.0 + 0.5).floor() as u8
    };
    format!("#{:02x}{:02x}{:02x}", channel(5.0), channel(3.0), channel(1.0))
}
