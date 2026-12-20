use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{SYNC_SCHEMA_VERSION, SyncedSettingsRecord, SyncedVisualSettings};
use folia_appearance::VISUALIZER_TUNING_ADAPTERS;
pub use folia_appearance::collect_visualizer_tunings;

fn object(entries: impl IntoIterator<Item = (String, Value)>) -> Value {
    entries.into_iter().collect::<Map<String, Value>>().into()
}

fn js_number_value(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 { json!(value as i64) } else { json!(value) }
}

/// `toStoredSmartBeat`: expose the compatibility switch older builds read, without otherwise
/// normalizing the already-valid store object.
pub fn to_stored_smart_beat(value: &Value) -> Value {
    let mode = value.get("mode").cloned().unwrap_or(Value::Null);
    let enabled = mode.as_str() == Some("on");
    let effects = value.get("effects").cloned().unwrap_or(Value::Null);
    object([("mode".to_owned(), mode), ("enabled".to_owned(), Value::Bool(enabled)), ("effects".to_owned(), effects)])
}

/// Build the cross-domain visual settings document from a JSON-shaped snapshot of the rune settings
/// stores. The typed output is the same wire shape as upstream; style tunings stay dynamic.
pub fn build_synced_visual_settings(state: &Value) -> SyncedVisualSettings {
    let mut settings = serde_json::from_value::<SyncedVisualSettings>(state.clone()).unwrap_or_default();
    settings.visualizer_tunings = Some(collect_visualizer_tunings(state));
    if let Some(smart_beat) = state.get("smartBeat") {
        settings.smart_beat = Some(to_stored_smart_beat(smart_beat));
    }
    settings
}

pub fn build_synced_settings_record(state: &Value, updated_at: &str) -> SyncedSettingsRecord {
    SyncedSettingsRecord {
        schema_version: SYNC_SCHEMA_VERSION,
        updated_at: updated_at.to_owned(),
        data: build_synced_visual_settings(state),
    }
}

/// JavaScript `JSON.stringify` of the built settings document. Struct field order and integral
/// number serialization are part of this signature.
pub fn get_synced_settings_signature(state: &Value) -> String {
    serde_json::to_string(&build_synced_visual_settings(state)).unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedSettingsApplyOp {
    pub name: String,
    pub args: Vec<Value>,
}

fn op(name: &str, args: Vec<Value>) -> SyncedSettingsApplyOp {
    SyncedSettingsApplyOp { name: name.to_owned(), args }
}

fn push_tuning_if_present(ops: &mut Vec<SyncedSettingsApplyOp>, has_bundle: bool, name: &str, tuning: &Option<Value>) {
    if !has_bundle {
        if let Some(value) = tuning {
            ops.push(op(name, vec![value.clone()]));
        }
    }
}

/// Pure decision layer of `applySyncedVisualSettings`: the exact setter calls upstream would issue,
/// in upstream order. The host executes this sequence against its concrete settings stores.
pub fn plan_apply_synced_visual_settings(settings: &SyncedVisualSettings) -> Vec<SyncedSettingsApplyOp> {
    let mut ops = Vec::new();
    if let Some(value) = settings.follow_system_theme {
        ops.push(op("setFollowSystemTheme", vec![Value::Bool(value)]));
    }
    if let Some(value) = &settings.visualizer_mode {
        ops.push(op(
            "handleSetVisualizerMode",
            vec![Value::String(value.clone()), object([("preserveRandom".to_owned(), Value::Bool(true))])],
        ));
    }
    if let Some(value) = &settings.random_visualizer_modes {
        ops.push(op(
            "handleSetRandomVisualizerModes",
            vec![Value::Array(value.iter().map(|item| Value::String(item.clone())).collect())],
        ));
    }
    if let Some(value) = settings.random_visualizer_mode_per_song {
        ops.push(op("handleToggleRandomVisualizerModePerSong", vec![Value::Bool(value)]));
    }
    if let Some(value) = &settings.visualizer_background_mode {
        match value {
            Some(mode) => ops.push(op("handleSetVisualizerBackgroundMode", vec![Value::String(mode.clone())])),
            None => ops.push(op("handleResetVisualizerBackgroundMode", vec![])),
        }
    }
    if let Some(value) = settings.background_opacity {
        ops.push(op("handleSetBackgroundOpacity", vec![js_number_value(value)]));
    }
    if let Some(value) = settings.visualizer_opacity {
        ops.push(op("handleSetVisualizerOpacity", vec![js_number_value(value)]));
    }
    if let Some(value) = settings.hide_player_translation_subtitle {
        ops.push(op("handleToggleHidePlayerTranslationSubtitle", vec![Value::Bool(value)]));
    }
    if let Some(value) = settings.show_subtitle_translation {
        ops.push(op("handleToggleShowSubtitleTranslation", vec![Value::Bool(value)]));
    }
    if let Some(value) = &settings.subtitle_content_mode {
        ops.push(op("handleSetSubtitleContentMode", vec![Value::String(value.clone())]));
    }
    if let Some(value) = &settings.subtitle_overlay_layout {
        ops.push(op("handleSetSubtitleOverlayLayout", vec![Value::String(value.clone())]));
    }
    if let Some(value) = settings.subtitle_overlay_background {
        ops.push(op("handleToggleSubtitleOverlayBackground", vec![Value::Bool(value)]));
    }
    if let Some(value) = settings.subtitle_upcoming_lyrics_blur {
        ops.push(op("handleToggleSubtitleUpcomingLyricsBlur", vec![Value::Bool(value)]));
    }
    if let Some(value) = &settings.lyrics_font_style {
        ops.push(op("handleSetLyricsFontStyle", vec![Value::String(value.clone())]));
    }
    if let Some(value) = settings.lyrics_font_scale {
        ops.push(op("handleSetLyricsFontScale", vec![js_number_value(value)]));
    }
    if let Some(value) = &settings.lyrics_font_weight {
        ops.push(op("handleSetLyricsFontWeight", vec![value.map_or(Value::Null, js_number_value)]));
    }
    if let Some(value) = &settings.lyrics_font_fallback_families {
        ops.push(op(
            "handleSetLyricsFontFallbackFamilies",
            vec![Value::Array(value.iter().map(|item| Value::String(item.clone())).collect())],
        ));
    }
    if let Some(value) = settings.subtitle_font_inherits_lyrics {
        ops.push(op("handleSetSubtitleFontInheritsLyrics", vec![Value::Bool(value)]));
    }
    if let Some(value) = &settings.subtitle_font_style {
        ops.push(op("handleSetSubtitleFontStyle", vec![Value::String(value.clone())]));
    }
    if let Some(value) = &settings.subtitle_font_weight {
        ops.push(op("handleSetSubtitleFontWeight", vec![value.map_or(Value::Null, js_number_value)]));
    }
    if let Some(value) = &settings.subtitle_font_family {
        ops.push(op(
            "handleSetSubtitleFontFamily",
            vec![value.as_ref().map_or(Value::Null, |value| Value::String(value.clone()))],
        ));
    }
    if let Some(value) = &settings.subtitle_font_fallback_families {
        ops.push(op(
            "handleSetSubtitleFontFallbackFamilies",
            vec![Value::Array(value.iter().map(|item| Value::String(item.clone())).collect())],
        ));
    }

    let has_bundle = settings.visualizer_tunings.is_some();
    if let Some(bundle) = settings.visualizer_tunings.as_ref().and_then(Value::as_object) {
        for (mode, _, setter) in VISUALIZER_TUNING_ADAPTERS {
            if let Some(value) = bundle.get(mode) {
                ops.push(op(setter, vec![value.clone()]));
            }
        }
    }
    push_tuning_if_present(&mut ops, has_bundle, "handleSetClassicTuning", &settings.classic_tuning);
    push_tuning_if_present(&mut ops, has_bundle, "handleSetCadenzaTuning", &settings.cadenza_tuning);
    push_tuning_if_present(&mut ops, has_bundle, "handleSetPartitaTuning", &settings.partita_tuning);
    push_tuning_if_present(&mut ops, has_bundle, "handleSetFumeTuning", &settings.fume_tuning);
    push_tuning_if_present(&mut ops, has_bundle, "handleSetCladdaghTuning", &settings.claddagh_tuning);
    push_tuning_if_present(&mut ops, has_bundle, "handleSetCappellaTuning", &settings.cappella_tuning);
    push_tuning_if_present(&mut ops, has_bundle, "handleSetTiltTuning", &settings.tilt_tuning);
    push_tuning_if_present(&mut ops, has_bundle, "handleSetDioramaTuning", &settings.diorama_tuning);
    if let Some(value) = &settings.monet_background_tuning {
        ops.push(op("handleSetMonetBackgroundTuning", vec![value.clone()]));
    }
    if let Some(value) = &settings.nomand_background_tuning {
        ops.push(op("handleSetNomandBackgroundTuning", vec![value.clone()]));
    }
    if let Some(value) = &settings.latent_background_tuning {
        ops.push(op("handleSetLatentBackgroundTuning", vec![value.clone()]));
    }
    if let Some(value) = &settings.sora_background_tuning {
        ops.push(op("handleSetSoraBackgroundTuning", vec![value.clone()]));
    }
    push_tuning_if_present(&mut ops, has_bundle, "handleSetMonetTuning", &settings.monet_tuning);
    push_tuning_if_present(&mut ops, has_bundle, "handleSetPendoloTuning", &settings.pendolo_tuning);
    push_tuning_if_present(&mut ops, has_bundle, "handleSetSonnetTuning", &settings.sonnet_tuning);
    if let Some(value) = &settings.smart_beat {
        ops.push(op("handleSetSmartBeat", vec![value.clone()]));
    }
    push_tuning_if_present(&mut ops, has_bundle, "handleSetTemperaTuning", &settings.tempera_tuning);
    push_tuning_if_present(&mut ops, has_bundle, "handleSetLumiereTuning", &settings.lumiere_tuning);
    if let Some(value) = &settings.url_background_list {
        ops.push(op("handleSetUrlBackgroundList", vec![Value::Array(value.clone())]));
    }
    if let Some(value) = &settings.url_background_selected_id {
        ops.push(op(
            "handleSetUrlBackgroundSelectedId",
            vec![value.as_ref().map_or(Value::Null, |value| Value::String(value.clone()))],
        ));
    }
    if let Some(value) = &settings.home_layout_style {
        ops.push(op("handleSetHomeLayoutStyle", vec![Value::String(value.clone())]));
    }
    if let Some(value) = &settings.grid3d_card_style {
        ops.push(op("handleSetGrid3dCardStyle", vec![Value::String(value.clone())]));
    }
    ops
}
