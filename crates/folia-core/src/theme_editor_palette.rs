//! `themeEditorPalette`: palette swatch normalization and recommended-color ordering.

pub const RECOMMENDED_COLOR_LIMIT: usize = 12;

pub fn normalize_palette_color(color: &str) -> Option<String> {
    let trimmed = color.trim();
    let hex = trimmed.strip_prefix('#')?;
    if !matches!(hex.len(), 3 | 6) || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let lower = hex.to_ascii_lowercase();
    if lower.len() == 3 {
        let mut expanded = String::from("#");
        for ch in lower.chars() {
            expanded.push(ch);
            expanded.push(ch);
        }
        Some(expanded)
    } else {
        Some(format!("#{lower}"))
    }
}

/// The eight theme-owned swatches, light side first, in upstream order.
pub fn collect_theme_colors(light: [&str; 4], dark: [&str; 4]) -> Vec<String> {
    light.into_iter().chain(dark).map(str::to_owned).collect()
}

/// Cover colors first, then theme colors, normalized, deduplicated, capped at twelve.
pub fn build_recommended_colors(theme_colors: &[String], cover_colors: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    cover_colors
        .iter()
        .chain(theme_colors.iter())
        .filter_map(|color| normalize_palette_color(color))
        .filter(|color| seen.insert(color.clone()))
        .take(RECOMMENDED_COLOR_LIMIT)
        .collect()
}
