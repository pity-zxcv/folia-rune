use serde_json::{Map, Value, json};

use crate::build_obs_source_url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastAppliedThemePointer {
    Default,
    Ai,
    Custom,
    Other,
}

/// The upstream built-in preset as its JSON wire shape (`BASE_DUAL_THEME`).
pub fn base_dual_theme() -> Value {
    json!({
        "light": {
            "name": "Daylight Default",
            "backgroundColor": "#f5f5f4",
            "primaryColor": "#1c1917",
            "accentColor": "#ea580c",
            "secondaryColor": "#44403c",
            "fontStyle": "sans",
            "animationIntensity": "normal"
        },
        "dark": {
            "name": "Midnight Default",
            "backgroundColor": "#09090b",
            "primaryColor": "#f4f4f5",
            "accentColor": "#f4f4f5",
            "secondaryColor": "#71717a",
            "fontStyle": "sans",
            "animationIntensity": "normal"
        }
    })
}

fn apply_animation_intensity(theme: &Value, intensity: &str) -> Value {
    let mut object = theme.as_object().cloned().unwrap_or_default();
    object.insert("animationIntensity".to_owned(), Value::String(intensity.to_owned()));
    object.into()
}

/// `applyStoredAnimationIntensityToDualTheme` with the already-read stored intensity passed explicitly.
pub fn apply_animation_intensity_to_dual_theme(dual_theme: &Value, intensity: &str) -> Value {
    json!({
        "light": apply_animation_intensity(dual_theme.get("light").unwrap_or(&Value::Null), intensity),
        "dark": apply_animation_intensity(dual_theme.get("dark").unwrap_or(&Value::Null), intensity),
    })
}

/// `readEffectiveExportTheme` after the async cache/local persistence reads have been performed by the host.
pub fn select_effective_export_theme(
    pointer: LastAppliedThemePointer,
    ai_theme: Option<Value>,
    custom_theme: Option<Value>,
) -> Option<Value> {
    match pointer {
        LastAppliedThemePointer::Ai => ai_theme,
        LastAppliedThemePointer::Custom => custom_theme,
        LastAppliedThemePointer::Default | LastAppliedThemePointer::Other => None,
    }
}

pub struct CurrentObsUrlInput<'a> {
    pub obs_source: &'a str,
    pub host: &'a str,
    pub extra: &'a [(String, String)],
    pub web_obs_theme_mode: &'a str,
    pub is_daylight: bool,
    pub transparent_player_background: bool,
    pub language: &'a str,
    pub effective_theme: Option<Value>,
    pub base_theme: &'a Value,
    pub animation_intensity: &'a str,
    pub visual_settings_config: &'a Value,
    pub origin: &'a str,
    pub pathname: &'a str,
}

fn upsert_extra(entries: &mut Vec<(String, String)>, key: &str, value: &str) {
    if let Some((_, existing)) = entries.iter_mut().find(|(existing_key, _)| existing_key == key) {
        *existing = value.to_owned();
    } else {
        entries.push((key.to_owned(), value.to_owned()));
    }
}

/// `buildCurrentObsUrl`: static mode always bakes a theme, while dynamic modes bake none. The mode,
/// daylight, language, transparency and source-specific parameters ride the query in upstream insertion order.
pub fn build_current_obs_url(input: &CurrentObsUrlInput<'_>) -> String {
    let theme =
        if input.web_obs_theme_mode == "static" {
            Some(input.effective_theme.clone().unwrap_or_else(|| {
                apply_animation_intensity_to_dual_theme(input.base_theme, input.animation_intensity)
            }))
        } else {
            None
        };

    let mut config = Map::new();
    match theme {
        Some(theme) => config.insert("theme".to_owned(), theme),
        None => config.insert("theme".to_owned(), Value::Null),
    };
    if let Some(object) = input.visual_settings_config.as_object() {
        for (key, value) in object {
            config.insert(key.clone(), value.clone());
        }
    }
    let cfg = folia_appearance::compress_config(&config.into());

    let mut extra = Vec::new();
    upsert_extra(&mut extra, "obsTheme", input.web_obs_theme_mode);
    if input.is_daylight {
        upsert_extra(&mut extra, "daylight", "1");
    }
    upsert_extra(&mut extra, "lang", input.language);
    upsert_extra(&mut extra, "transparent", if input.transparent_player_background { "1" } else { "0" });
    for (key, value) in input.extra {
        upsert_extra(&mut extra, key, value);
    }

    build_obs_source_url(input.origin, input.pathname, input.obs_source, &cfg, input.host, &extra)
}
