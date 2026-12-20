//! Upstream Folium 1.8/1.9 visualizer metadata captured from the Electron registry.
//!
//! The JSON is data, not behavior: mode-picker order, the public tuning keys each
//! style declares to mods, and the beat-effect declarations. Runtime labels are
//! translated by the host; the stored keys stay locale-independent here.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
pub struct FoliumTuningKeyMetadata {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub step: Option<f64>,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(rename = "defaultValue")]
    pub default_value: serde_json::Value,
}

#[derive(Clone, Debug, Deserialize)]
pub struct FoliumBeatPartMetadata {
    pub key: String,
    #[serde(rename = "nameKey")]
    pub name_key: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct FoliumBeatEffectMetadata {
    pub id: String,
    #[serde(rename = "nameKey")]
    pub name_key: String,
    #[serde(rename = "descKey")]
    pub desc_key: String,
    pub source: String,
    #[serde(default)]
    pub parts: Vec<FoliumBeatPartMetadata>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct FoliumModeMetadata {
    pub id: String,
    #[serde(rename = "labelKey")]
    pub label_key: String,
    pub order: f64,
    #[serde(default)]
    pub tuning: BTreeMap<String, FoliumTuningKeyMetadata>,
    #[serde(rename = "beatEffects", default)]
    pub beat_effects: Vec<FoliumBeatEffectMetadata>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct FoliumBackgroundMetadata {
    pub id: String,
    #[serde(rename = "labelKey")]
    pub label_key: String,
    #[serde(rename = "labelFallback")]
    pub label_fallback: String,
    pub order: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct FoliumVisualizerMetadata {
    pub modes: Vec<FoliumModeMetadata>,
    pub backgrounds: Vec<FoliumBackgroundMetadata>,
}

const METADATA_JSON: &str = include_str!("folium_metadata.json");

/// The registry metadata exactly as upstream's entries declare it.
pub fn metadata() -> &'static FoliumVisualizerMetadata {
    static METADATA: OnceLock<FoliumVisualizerMetadata> = OnceLock::new();
    METADATA.get_or_init(|| serde_json::from_str(METADATA_JSON).expect("embedded visualizer metadata is valid"))
}

pub fn mode(id: &str) -> Option<&'static FoliumModeMetadata> {
    metadata().modes.iter().find(|mode| mode.id == id)
}

pub fn beat_effect(id: &str) -> Option<(&'static FoliumModeMetadata, &'static FoliumBeatEffectMetadata)> {
    metadata().modes.iter().find_map(|mode| mode.beat_effects.iter().find(|effect| effect.id == id).map(|effect| (mode, effect)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_metadata_matches_the_upstream_fixture() {
        let fixture = include_str!("../tests/fixtures/folium-visualizer-metadata.json");
        assert_eq!(METADATA_JSON, fixture);
        let metadata = metadata();
        assert_eq!(metadata.modes.len(), 19);
        assert_eq!(metadata.backgrounds.len(), 6);
        assert_eq!(mode("sonnet").unwrap().tuning["cameraIntensity"].kind, "number");
        assert_eq!(beat_effect("nebbia.drizzleRide").unwrap().1.parts.len(), 2);
    }
}
