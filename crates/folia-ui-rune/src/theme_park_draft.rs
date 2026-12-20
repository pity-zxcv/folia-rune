//! Theme-park editor pure model — port of `modal/theme-park/themeParkDraft.ts`:
//! the edit targets, limits, validators and patch helpers. The port's Theme
//! is Rgb-based; upstream's hex normalization maps onto the existing
//! sanitizer chain at save time.
use folia_core::Theme;

pub const THEME_NAME_MAX_LENGTH: usize = 32;
pub const THEME_DESCRIPTION_MAX_LENGTH: usize = 120;
pub const LYRICS_ICON_LIMIT: usize = 12;
pub const WORD_COLOR_LIMIT: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeEditTarget {
    Ai,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditableMode {
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeParkTab {
    Colors,
    Details,
    Content,
    Ai,
}

pub fn target_provider(target: ThemeEditTarget) -> &'static str {
    match target {
        ThemeEditTarget::Custom => "Custom",
        ThemeEditTarget::Ai => "AI",
    }
}

/// `isThemeNameValid` — non-empty after trim, within the cap.
pub fn is_theme_name_valid(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty() && trimmed.chars().count() <= THEME_NAME_MAX_LENGTH
}

/// `patchDualThemeMode` — patch one side of the pair.
pub fn patch_mode(light: &Theme, dark: &Theme, mode: EditableMode, patch: impl Fn(&mut Theme)) -> (Theme, Theme) {
    let mut light = light.clone();
    let mut dark = dark.clone();
    match mode {
        EditableMode::Light => patch(&mut light),
        EditableMode::Dark => patch(&mut dark),
    }
    (light, dark)
}

/// `patchDualThemeShared` — word colors and lyrics icons describe the song,
/// not the surface: both sides take the same patch.
pub fn patch_shared(light: &Theme, dark: &Theme, patch: impl Fn(&mut Theme)) -> (Theme, Theme) {
    let mut light = light.clone();
    let mut dark = dark.clone();
    patch(&mut light);
    patch(&mut dark);
    (light, dark)
}

pub const RECOMMENDED_COLOR_LIMIT: usize = 12;

/// `normalizePaletteColor`: #rgb and #rrggbb only, lowercased, shorts expanded.
pub fn normalize_palette_color(color: &str) -> Option<String> {
    let trimmed = color.trim();
    let hex = trimmed.strip_prefix('#')?;
    if hex.len() == 3 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        let lower = hex.to_lowercase();
        return Some(format!("#{}", lower.chars().map(|c| format!("{c}{c}")).collect::<String>()));
    }
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(format!("#{}", hex.to_lowercase()));
    }
    None
}

/// `buildRecommendedColors`: cover colors first, then the theme's own eight,
/// deduped, twelve at most.
pub fn build_recommended_colors(colors: &[String; 8], cover_colors: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for color in cover_colors.iter().chain(colors.iter()) {
        let Some(normalized) = normalize_palette_color(color) else { continue };
        if seen.insert(normalized.clone()) {
            out.push(normalized);
            if out.len() >= RECOMMENDED_COLOR_LIMIT {
                break;
            }
        }
    }
    out
}

// --- AI JSON round trip (aiThemePrompts.ts verbatim logic) ---

/// `findBalancedJsonObject`: the first brace-balanced object in the text,
/// string-aware, or None.
pub fn find_balanced_json_object(text: &str) -> Option<String> {
    let start = text.find('{')?;
    let bytes: Vec<char> = text.chars().collect();
    let start_index = text[..start].chars().count();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut is_escaped = false;
    for index in start_index..bytes.len() {
        let ch = bytes[index];
        if in_string {
            if is_escaped {
                is_escaped = false;
            } else if ch == '\\' {
                is_escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        if ch == '"' {
            in_string = true;
        } else if ch == '{' {
            depth += 1;
        } else if ch == '}' {
            depth -= 1;
            if depth == 0 {
                return Some(bytes[start_index..=index].iter().collect());
            }
        }
    }
    None
}

/// `getJsonCandidates`: the trimmed input itself, then each fenced block's
/// content, then the balanced object — deduped in order.
pub fn json_candidates(input: &str) -> Vec<String> {
    let trimmed = input.trim();
    let mut candidates: Vec<String> = vec![trimmed.to_string()];
    // fence scanning: ```(json)?\s*...```
    let mut rest = trimmed;
    while let Some(open) = rest.find("```") {
        let after_open = &rest[open + 3..];
        let content_start = if let Some(stripped) = after_open.strip_prefix("json") {
            stripped
        } else {
            after_open
        };
        if let Some(close) = content_start.find("```") {
            let block = content_start[..close].trim();
            if !block.is_empty() {
                candidates.push(block.to_string());
            }
            rest = &content_start[close + 3..];
        } else {
            break;
        }
    }
    if let Some(balanced) = find_balanced_json_object(trimmed) {
        candidates.push(balanced);
    }
    let mut seen = std::collections::HashSet::new();
    candidates.retain(|c| !c.is_empty() && seen.insert(c.clone()));
    candidates
}

/// `hasDualThemeShape`: a JSON object carrying object `light` and `dark`.
pub fn has_dual_theme_shape(value: &serde_json::Value) -> bool {
    value.is_object()
        && value.get("light").map(|v| v.is_object()).unwrap_or(false)
        && value.get("dark").map(|v| v.is_object()).unwrap_or(false)
}

/// `parseAiThemeJsonInput`: the first candidate that parses and carries the
/// dual shape, or None (upstream throws).
pub fn parse_ai_theme_json_input(input: &str) -> Option<serde_json::Value> {
    for candidate in json_candidates(input) {
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&candidate) {
            if has_dual_theme_shape(&parsed) {
                return Some(parsed);
            }
        }
    }
    None
}

// --- sanitizeDualTheme (themeSanitizer.ts, reduced to the port's color
// fields — the port's ModeTheme carries colors only) ---

fn json_str<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(|v| v.as_str())
}

/// `normalizeWordColors` — entries keep only well-formed word/color pairs,
/// the color hex-normalized; invalid entries drop out (upstream drops them).
fn json_word_colors(source: &serde_json::Value, fallback: &crate::theme::ModeTheme) -> Vec<folia_core::WordColor> {
    let Some(list) = source.get("wordColors").and_then(|value| value.as_array()) else {
        return fallback.word_colors.clone();
    };
    list.iter()
        .filter_map(|entry| {
            let word = entry.get("word").and_then(|value| value.as_str())?.trim().to_string();
            let color = entry
                .get("color")
                .and_then(|value| value.as_str())
                .and_then(normalize_palette_color)?;
            if word.is_empty() {
                return None;
            }
            Some(folia_core::WordColor { word, color })
        })
        .take(40)
        .collect()
}

fn json_string_list(source: &serde_json::Value, key: &str, fallback: &[String]) -> Vec<String> {
    source
        .get(key)
        .and_then(|value| value.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|entry| entry.as_str().map(|text| text.trim().to_string()))
                .filter(|text| !text.is_empty())
                .take(12)
                .collect()
        })
        .unwrap_or_else(|| fallback.to_vec())
}

fn sanitize_side(
    source: Option<&serde_json::Value>,
    fallback: &crate::theme::ModeTheme,
) -> crate::theme::ModeTheme {
    let empty = serde_json::Value::Null;
    let source = source.unwrap_or(&empty);
    let pick = |key: &str, fb: &str| {
        json_str(source, key)
            .and_then(normalize_palette_color)
            .unwrap_or_else(|| fb.to_string())
    };
    crate::theme::ModeTheme {
        background_color: pick("backgroundColor", &fallback.background_color),
        primary_color: pick("primaryColor", &fallback.primary_color),
        accent_color: pick("accentColor", &fallback.accent_color),
        secondary_color: pick("secondaryColor", &fallback.secondary_color),
        // Upstream sanitizeTheme runs normalizeWordColors/normalizeLyricsIcons
        // over the source arrays — the imported JSON may carry them.
        word_colors: json_word_colors(source, &fallback),
        lyrics_icons: json_string_list(source, "lyricsIcons", &fallback.lyrics_icons),
        description: json_str(source, "description").map(|text| text.to_string()).unwrap_or_else(|| fallback.description.clone()),
    }
}

/// `sanitizeDualTheme` for the port's color-only themes: each side's colors
/// normalize loose hex or fall back to the fallback theme's color.
pub fn sanitize_dual_theme(
    value: &serde_json::Value,
    fallback: &crate::theme::DualTheme,
) -> crate::theme::DualTheme {
    crate::theme::DualTheme {
        light: sanitize_side(value.get("light"), &fallback.light),
        dark: sanitize_side(value.get("dark"), &fallback.dark),
    }
}

/// The names an imported theme carries, when it does (for the name inputs).
pub fn imported_theme_names(value: &serde_json::Value) -> (Option<String>, Option<String>) {
    let name = |side: &str| {
        value
            .get(side)
            .and_then(|v| json_str(v, "name"))
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
    };
    (name("light"), name("dark"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validators_verbatim() {
        assert!(is_theme_name_valid("a"));
        assert!(!is_theme_name_valid("   "));
        assert!(!is_theme_name_valid(&"x".repeat(33)));
        assert!(is_theme_name_valid(&"x".repeat(32)));
    }

    #[test]
    fn recommended_verbatim() {
        assert_eq!(normalize_palette_color("#ABC"), Some("#aabbcc".to_string()));
        assert_eq!(normalize_palette_color(" #A1B2C3 "), Some("#a1b2c3".to_string()));
        assert_eq!(normalize_palette_color("red"), None);
        let theme_colors: [String; 8] = ["#111111", "#222222", "#333333", "#444444", "#555555", "#666666", "#777777", "#888888"].map(str::to_string);
        let cover = vec!["#999999".to_string(), "#111111".to_string()];
        let recommended = build_recommended_colors(&theme_colors, &cover);
        // Cover first, dedupe drops the repeated #111111.
        assert_eq!(recommended[0], "#999999");
        assert_eq!(recommended[1], "#111111");
        assert_eq!(recommended.len(), 9);
    }

    #[test]
    fn ai_json_candidates_verbatim() {
        // Plain object parses directly.
        let parsed = parse_ai_theme_json_input(r#"{"light":{},"dark":{}}"#).unwrap();
        assert!(has_dual_theme_shape(&parsed));
        // Fenced block in prose.
        let fenced = "Here you go:\n```json\n{\"light\":{},\"dark\":{}}\n```\nThanks!";
        assert!(parse_ai_theme_json_input(fenced).is_some());
        // Prose-wrapped bare object.
        let wrapped = "The theme: {\"light\":{},\"dark\":{}} -- enjoy";
        assert!(parse_ai_theme_json_input(wrapped).is_some());
        // Missing the dual shape stays None.
        assert!(parse_ai_theme_json_input("{\"light\":{}}").is_none());
        // String escapes inside braces are honoured.
        let tricky = r#"{"light":{"x":"}braces"},"dark":{}}"#;
        assert!(parse_ai_theme_json_input(tricky).is_some());
    }
}
