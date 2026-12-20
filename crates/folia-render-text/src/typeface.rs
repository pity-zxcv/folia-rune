// The interface typeface: the original CSS stack's platform families, plus the weight faces they lack.

use crate::font::{Font, Weight, font_system};
use cosmic_text::fontdb;
use cosmic_text::{Fallback, FontSystem, PlatformFallback};
use unicode_script::Script;

pub const BODY_STACK: &[&str] = &[
    "Inter",
    "Noto Sans CJK SC",
    "Source Han Sans SC",
    "PingFang SC",
    "Hiragino Sans GB",
    "Microsoft YaHei",
    "Noto Sans JP",
    "Source Han Sans JP",
    "Arial",
    "Helvetica",
    "DejaVu Sans",
    "Liberation Sans",
];
pub const BODY: Font = Font { family: Family::Name("Folia CSS body"), ..Font::DEFAULT };
pub const SYSTEM: Font = Font { family: Family::Name("Folia CSS system"), ..Font::DEFAULT };
pub const VI_SYSTEM: Font = Font { family: Family::Name("Folia CSS Vietnamese UI"), ..Font::DEFAULT };
pub const VI_BODY: Font = Font { family: Family::Name("Folia CSS Vietnamese body"), ..Font::DEFAULT };

use crate::font::Family;

/// The original :lang(vi) rule puts Segoe UI before system-ui, preserving explicit custom and monospace faces.
pub fn for_vietnamese(font: Font, vietnamese: bool) -> Font {
    if !vietnamese {
        return font;
    }
    if font.family == SYSTEM.family {
        Font { family: VI_SYSTEM.family, ..font }
    } else if font.family == BODY.family {
        Font { family: VI_BODY.family, ..font }
    } else {
        font
    }
}

fn system_stack(locale: &str) -> &'static [&'static str] {
    if cfg!(target_os = "windows") {
        if locale.starts_with("zh-TW")
            || locale.starts_with("zh-Hant")
            || locale.starts_with("zh-HK")
            || locale.starts_with("zh-MO")
        {
            &["Microsoft JhengHei UI", "Segoe UI"]
        } else if locale.starts_with("zh") {
            &["Microsoft YaHei UI", "Segoe UI"]
        } else if locale.starts_with("ja") {
            &["Yu Gothic UI", "Segoe UI"]
        } else if locale.starts_with("ko") {
            &["Malgun Gothic", "Segoe UI"]
        } else {
            &["Segoe UI"]
        }
    } else if cfg!(target_os = "macos") {
        &[".AppleSystemUIFont", "SF Pro Text", "Helvetica Neue", "Helvetica"]
    } else {
        &["Noto Sans", "DejaVu Sans", "Liberation Sans"]
    }
}
const CJK_STACK: &[&str] = &[
    "Noto Sans CJK SC",
    "Source Han Sans SC",
    "PingFang SC",
    "Hiragino Sans GB",
    "Microsoft YaHei",
    "Noto Sans JP",
    "Source Han Sans JP",
];

// cosmic-text falls back to these for Han text by system locale, and one of them is what Chinese ends up in.
#[cfg(target_os = "windows")]
const CJK: &[&str] = &["Microsoft YaHei UI", "Microsoft JhengHei UI", "Yu Gothic", "Malgun Gothic", "MingLiU_HKSCS"];
#[cfg(target_os = "macos")]
const CJK: &[&str] = &["PingFang SC", "PingFang TC", "PingFang HK", "Hiragino Sans", "Apple SD Gothic Neo"];
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const CJK: &[&str] =
    &["Noto Sans CJK SC", "Noto Sans CJK TC", "Noto Sans CJK JP", "Noto Sans CJK KR", "Source Han Sans SC"];

#[cfg(target_os = "windows")]
const MONO: &[&str] = &["Cascadia Mono", "Consolas", "Courier New"];
#[cfg(target_os = "macos")]
const MONO: &[&str] = &["Menlo", "Monaco", "Courier New"];
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const MONO: &[&str] = &["Noto Sans Mono", "DejaVu Sans Mono", "Liberation Mono", "FreeMono"];

/// Points this crate's shared text system at the original families and gives each of them every weight, so a
/// missing weight resolves inside the family like CSS does instead of falling through to whatever font has that
/// weight.
pub fn install() {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        let Ok(mut system) = font_system().write() else {
            tracing::error!("text system lock is poisoned, the interface keeps the default fonts");
            return;
        };
        install_into(&mut system);
    });
}

/// Applies the interface font setup to any [`FontSystem`]; `install` uses it for this crate's system and
/// folia-render applies it to iced's so both databases resolve the same families, aliases and weights.
pub fn install_into(system: &mut FontSystem) {
    let stack = system_stack(system.locale());
    let sans = stack.iter().chain(BODY_STACK).find(|family| has_family(system.db(), family)).copied();
    let legacy = if cfg!(target_os = "windows") {
        &["Segoe UI", "Noto Sans CJK SC", "Source Han Sans SC", "Microsoft YaHei"][..]
    } else {
        &["Noto Sans CJK SC", "Source Han Sans SC", "PingFang SC", "Hiragino Sans GB"][..]
    };
    if let Some(family) = legacy.iter().find(|family| has_family(system.db(), family)) {
        system.db_mut().set_sans_serif_family(*family);
    }
    let mono = MONO.iter().find(|family| has_family(system.db(), family)).copied();
    if let Some(mono) = mono {
        system.db_mut().set_monospace_family(mono);
    }
    for family in stack.iter().chain(legacy).chain(BODY_STACK).chain(CJK).chain(MONO) {
        cover_weights(system, family);
    }
    cover_weights(system, "Segoe UI");
    if let Some(family) = sans {
        alias_family(system, family, "Folia CSS system");
    }
    if let Some(body) = BODY_STACK.iter().find(|family| has_family(system.db(), family)) {
        alias_family(system, body, "Folia CSS body");
    }
    if let Some(vi) = has_family(system.db(), "Segoe UI").then_some("Segoe UI").or(sans) {
        alias_family(system, vi, "Folia CSS Vietnamese UI");
        let body = if has_family(system.db(), "Inter") { "Inter" } else { vi };
        alias_family(system, body, "Folia CSS Vietnamese body");
    }
    // Rebuild fallback caches once, before any paragraph is shaped.
    let database = system.db().clone();
    let locale = system.locale().to_owned();
    *system = FontSystem::new_with_locale_and_db_and_fallback(locale, database, CssFallback);
    tracing::info!(?sans, ?mono, "interface fonts");
}

struct CssFallback;

impl Fallback for CssFallback {
    fn common_fallback(&self) -> &[&'static str] {
        PlatformFallback.common_fallback()
    }
    fn forbidden_fallback(&self) -> &[&'static str] {
        PlatformFallback.forbidden_fallback()
    }
    fn script_fallback(&self, script: Script, locale: &str) -> &[&'static str] {
        match script {
            Script::Han | Script::Hiragana | Script::Katakana | Script::Hangul => CJK_STACK,
            _ => PlatformFallback.script_fallback(script, locale),
        }
    }
}

/// The interface face at `wanted`; `install` makes every weight of the families available.
pub const fn font(wanted: Weight) -> Font {
    Font { weight: wanted, ..SYSTEM }
}

/// `base` (another family, italic) at `wanted`.
pub const fn with(base: Font, wanted: Weight) -> Font {
    Font { weight: wanted, ..base }
}

fn has_family(database: &fontdb::Database, family: &str) -> bool {
    database.faces().any(|face| face.families.iter().any(|(name, _)| name == family))
}

fn alias_family(system: &mut FontSystem, source: &str, name: &str) {
    let aliases: Vec<_> =
        system.db().faces().filter(|face| face.families.iter().any(|(name, _)| name == source)).cloned().collect();
    for mut alias in aliases {
        alias.id = fontdb::ID::dummy();
        alias.families.push((name.to_owned(), fontdb::Language::English_UnitedStates));
        system.db_mut().push_face_info(alias);
    }
}

fn cover_weights(system: &mut FontSystem, family: &str) {
    let faces: Vec<fontdb::FaceInfo> =
        system.db().faces().filter(|face| face.families.iter().any(|(name, _)| name == family)).cloned().collect();
    if faces.is_empty() {
        return;
    }
    // Aliases at the theme weight scale's step-10 granularity: upstream themes quantize to
    // steps of 10 (upstream normalizeFontWeight), so an exact-hit alias exists for every
    // weight a theme can request, and each one carries the face Chromium would actually use.
    for weight in (100..=900).step_by(10) {
        if faces.iter().any(|face| face.weight.0 == weight && face.style == fontdb::Style::Normal) {
            continue;
        }
        let Some(source) = chromium_face(&faces, weight) else {
            return;
        };
        let mut alias = source.clone();
        alias.id = fontdb::ID::dummy();
        alias.weight = fontdb::Weight(weight);
        system.db_mut().push_face_info(alias);
    }
}

// Chromium-on-Windows weight matching over the weights a family actually has: nearest weight,
// ties rounding up. Measured against headless Edge on Segoe UI (faces 300/350/400/600/700/900):
// 375-499 render in Regular, 500-624 in Semibold, 625-774 in Bold, 775+ in Black — plain nearest
// with the 500 tie (400 vs 600 equidistant) going up. fontdb's own matching implements the CSS
// Fonts 4 rules instead, which collapse 500 down to 400 — the measured weight-medium loss.
fn chromium_face(faces: &[fontdb::FaceInfo], target: u16) -> Option<&fontdb::FaceInfo> {
    let weights: Vec<u16> =
        faces.iter().filter(|face| face.style == fontdb::Style::Normal).map(|face| face.weight.0).collect();
    let resolved = chromium_weight(&weights, target)?;
    faces.iter().find(|face| face.weight.0 == resolved && face.style == fontdb::Style::Normal)
}

/// Nearest available weight, ties rounding up — Chromium's empirical matching.
pub fn chromium_weight(available: &[u16], target: u16) -> Option<u16> {
    let mut best: Option<u16> = None;
    for &weight in available {
        best = Some(match best {
            None => weight,
            Some(current) => {
                let d_new = weight.abs_diff(target);
                let d_cur = current.abs_diff(target);
                if d_new < d_cur || (d_new == d_cur && weight > current) {
                    weight
                } else {
                    current
                }
            }
        });
    }
    best
}

#[cfg(test)]
mod tests {
    #[test]
    fn chromium_weights_match_the_measured_windows_boundaries() {
        // Segoe UI's real faces — the family the measurement was taken on.
        let segoe = [300, 350, 400, 600, 700, 900];
        for (requested, actual) in [
            (100, 300), (300, 300), (324, 300), (325, 350), (374, 350), (375, 400),
            (399, 400), (400, 400), (499, 400), (500, 600), (550, 600), (600, 600),
            (624, 600), (649, 600), (650, 700), (700, 700), (774, 700), (799, 700), (800, 900), (900, 900),
        ] {
            assert_eq!(super::chromium_weight(&segoe, requested), Some(actual), "requested={requested}");
        }
        // Ties round up: 500 is equidistant from 400 and 600, Chromium renders Semibold.
        assert_eq!(super::chromium_weight(&[400, 600], 500), Some(600));
        assert_eq!(super::chromium_weight(&[290, 400, 700], 550), Some(700)); // tie: 150 either way, rounds up
        assert_eq!(super::chromium_weight(&[], 600), None);
    }
}
