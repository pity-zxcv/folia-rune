use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::marker::PhantomData;

fn deserialize_nested_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Visitor<T>(PhantomData<T>);

    impl<'de, T> serde::de::Visitor<'de> for Visitor<T>
    where
        T: Deserialize<'de>,
    {
        type Value = Option<Option<T>>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a nullable value")
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(Some(None))
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(Some(None))
        }

        fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
        where
            D: Deserializer<'de>,
        {
            T::deserialize(deserializer).map(Some).map(Some)
        }
    }

    deserializer.deserialize_option(Visitor(PhantomData))
}

fn serialize_js_f64<S>(value: f64, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 {
        serializer.serialize_i64(value as i64)
    } else {
        serializer.serialize_f64(value)
    }
}

fn serialize_js_number_option<S>(value: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    match value {
        Some(number) => serialize_js_f64(*number, serializer),
        None => serializer.serialize_none(),
    }
}

fn serialize_js_nested_number_option<S>(value: &Option<Option<f64>>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    match value {
        Some(Some(number)) => serialize_js_f64(*number, serializer),
        Some(None) => serializer.serialize_none(),
        None => serializer.serialize_none(),
    }
}

pub const SYNC_SCHEMA_VERSION: u32 = 1;
pub const SYNC_PROVIDER: &str = "sync-server";

pub type SyncProvider = &'static str;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncStatusState {
    #[default]
    Idle,
    Syncing,
    Success,
    Error,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncedThemeSource {
    #[default]
    Manual,
    Auto,
    Fallback,
    Edited,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncProviderConfig {
    pub provider: String,
    pub enabled: bool,
    pub worker_base_url: String,
    pub auth_token: String,
}

impl Default for SyncProviderConfig {
    fn default() -> Self {
        Self {
            provider: SYNC_PROVIDER.to_owned(),
            enabled: false,
            worker_base_url: String::new(),
            auth_token: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRuntimeStatus {
    pub state: SyncStatusState,
    pub last_sync_at: Option<String>,
    pub last_error: Option<String>,
}

/// The wire form of a synchronized visual settings object. Optional tunings deliberately stay as
/// JSON values: their style-specific contracts live in the visualizer crates, while sync must carry
/// them without understanding every future style.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedVisualSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follow_system_theme: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visualizer_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub random_visualizer_mode_per_song: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub random_visualizer_modes: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none", default, deserialize_with = "deserialize_nested_option")]
    pub visualizer_background_mode: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_js_number_option")]
    pub background_opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_js_number_option")]
    pub visualizer_opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide_player_translation_subtitle: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_subtitle_translation: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_content_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_overlay_layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_overlay_background: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_upcoming_lyrics_blur: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lyrics_font_style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_js_number_option")]
    pub lyrics_font_scale: Option<f64>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        serialize_with = "serialize_js_nested_number_option",
        deserialize_with = "deserialize_nested_option"
    )]
    pub lyrics_font_weight: Option<Option<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lyrics_font_fallback_families: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_font_inherits_lyrics: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_font_style: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        serialize_with = "serialize_js_nested_number_option",
        deserialize_with = "deserialize_nested_option"
    )]
    pub subtitle_font_weight: Option<Option<f64>>,
    #[serde(skip_serializing_if = "Option::is_none", default, deserialize_with = "deserialize_nested_option")]
    pub subtitle_font_family: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_font_fallback_families: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visualizer_tunings: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub classic_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cadenza_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partita_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fume_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claddagh_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cappella_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tilt_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diorama_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monet_background_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nomand_background_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latent_background_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sora_background_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monet_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pendolo_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sonnet_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smart_beat: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tempera_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lumiere_tuning: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url_background_list: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none", default, deserialize_with = "deserialize_nested_option")]
    pub url_background_selected_id: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home_layout_style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid3d_card_style: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedSettingsRecord {
    pub schema_version: u32,
    pub updated_at: String,
    pub data: SyncedVisualSettings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncThemeWordColor {
    pub word: String,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTheme {
    pub name: String,
    pub background_color: String,
    pub primary_color: String,
    pub accent_color: String,
    pub secondary_color: String,
    pub font_style: String,
    pub animation_intensity: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub word_colors: Option<Vec<SyncThemeWordColor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lyrics_icons: Option<Vec<String>>,
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncDualTheme {
    pub light: SyncTheme,
    pub dark: SyncTheme,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedThemeRecord {
    pub fingerprint: String,
    pub theme: SyncDualTheme,
    pub updated_at: String,
    pub source: SyncedThemeSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncThemeBucketSummary {
    pub bucket_id: u32,
    pub count: u32,
    pub hash: String,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncThemeManifest {
    pub schema_version: u32,
    pub bucket_count: i64,
    pub buckets: Vec<SyncThemeBucketSummary>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRemoteState {
    pub schema_version: u32,
    pub settings_updated_at: Option<String>,
    pub themes_updated_at: Option<String>,
    pub theme_count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerHealthResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schema_version: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncLibraryExportBundle {
    pub kind: String,
    pub schema_version: u32,
    pub exported_at: String,
    pub settings: Option<SyncedSettingsRecord>,
    pub themes: Vec<SyncedThemeRecord>,
}
