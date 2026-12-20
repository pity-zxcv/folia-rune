//! Fixture verification of the cover-theme generator and color extraction
//! against the Electron original running under node with a seeded RNG
//! (theme-dump/dumpgen.mjs / dumpext.mjs). mulberry32 is bit-identical in both
//! implementations, so every hex string must match exactly.

use folia_ui_rune::theme::*;

/// mulberry32 exactly as seeded in the dump scripts.
struct Mulberry32(u32);

impl Mulberry32 {
    fn seeded(seed: u32) -> Self {
        Self(seed)
    }
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B79F5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = (t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t))) ^ t;
        ((t ^ (t >> 14)) as u32) as f64 / 4294967296.0
    }
}

fn rng(seed: u32) -> impl FnMut() -> f64 {
    let mut state = Mulberry32::seeded(seed);
    move || state.next()
}

fn cover(hexes: &[&str]) -> Vec<String> {
    hexes.iter().map(|s| s.to_string()).collect()
}

#[test]
fn case0_duotone_cover() {
    let colors = cover(&["#c0392b", "#e74c3c", "#2c3e50", "#ecf0f1", "#8e44ad"]);
    let theme = generate_builtin_dual_theme(&colors, &mut rng(42));
    assert_eq!(theme.light.background_color, "#efeaea");
    assert_eq!(theme.light.primary_color, "#3d1f1c");
    assert_eq!(theme.light.accent_color, "#3271ba");
    assert_eq!(theme.light.secondary_color, "#8d478a");
    assert_eq!(theme.dark.background_color, "#1c1413");
    assert_eq!(theme.dark.primary_color, "#ede1e0");
    assert_eq!(theme.dark.accent_color, "#88bdff");
}

#[test]
fn analysis_fields_case0() {
    let colors = cover(&["#c0392b", "#e74c3c", "#2c3e50", "#ecf0f1", "#8e44ad"]);
    let palette = analyze_cover_palette(&colors, &mut rng(42));
    assert_eq!(palette.scheme, HarmonyScheme::Duotone);
}

fn read_fixture_cases() -> serde_json::Value {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixture_themes.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn all_cases_match_fixture() {
    let fixture = read_fixture_cases();
    for (i, case) in fixture["cases"].as_array().unwrap().iter().enumerate() {
        let colors: Vec<String> = case["input"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        let theme = generate_builtin_dual_theme(&colors, &mut rng(42 + i as u32));
        for mode in ["light", "dark"] {
            for field in ["backgroundColor", "primaryColor", "accentColor", "secondaryColor"] {
                let expected = case[mode][field].as_str().unwrap();
                let actual = match (mode, field) {
                    ("light", "backgroundColor") => &theme.light.background_color,
                    ("light", "primaryColor") => &theme.light.primary_color,
                    ("light", "accentColor") => &theme.light.accent_color,
                    ("light", "secondaryColor") => &theme.light.secondary_color,
                    ("dark", "backgroundColor") => &theme.dark.background_color,
                    ("dark", "primaryColor") => &theme.dark.primary_color,
                    ("dark", "accentColor") => &theme.dark.accent_color,
                    _ => &theme.dark.secondary_color,
                };
                assert_eq!(actual, expected, "case {i} {mode}.{field}");
            }
        }
    }
}

#[test]
fn extraction_matches_fixture() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixture_extract.json")).unwrap();
    let fixture: serde_json::Value = serde_json::from_str(&text).unwrap();
    let pixels: Vec<u8> = fixture["pixels"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u8).collect();
    let got5 = folia_ui_rune::covercolors::extract_theme_colors_from_pixels(&pixels, 5);
    let expected5: Vec<String> = fixture["colors5"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    assert_eq!(got5, expected5);
    let got3 = folia_ui_rune::covercolors::extract_theme_colors_from_pixels(&pixels, 3);
    let expected3: Vec<String> = fixture["colors3"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    assert_eq!(got3, expected3);
}
