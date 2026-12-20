//! Port of `folia-major/src/utils/audioEqualizerModCurve.ts`.
//!
//! Plain data and pure functions for a mod-applied equalizer curve over the listener's own sound.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::audio_eq::{AudioEffects, EqualizerSettings, EqualizerSlot, preset as lookup_preset};

/// The version of the stored value this build writes and reads.
pub const AUDIO_EQUALIZER_MOD_CURVE_VERSION: u32 = 1;

/// Who made an equalizer change: the window, a host command, the host itself, or a mod.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AudioEqualizerChangeOrigin {
    User,
    Command,
    Host,
    Mod {
        #[serde(rename = "modId")]
        mod_id: String,
    },
}

/// The listener's own sound when a curve went on: what the start-up check compares.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioEqualizerOwnSound {
    pub preset: String,
    pub gains: [f32; 10],
    pub effects: AudioEffects,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioEqualizerModCurve {
    #[serde(rename = "modId")]
    pub mod_id: String,
    /// The mod's name when it applied the curve, for the window after the mod is gone.
    #[serde(rename = "modName")]
    pub mod_name: String,
    /// Ten gains, normalized (`normalize_audio_equalizer_mod_curve_gains`).
    pub gains: [f32; 10],
    pub base: AudioEqualizerOwnSound,
}

/// What a stored value is: a curve; broken (`Drop`); or saved by a later version (`Ignore`).
#[derive(Debug, Clone, PartialEq)]
pub enum StoredAudioEqualizerModCurve {
    Curve(AudioEqualizerModCurve),
    Drop,
    Ignore { version: Value },
}

fn is_custom_slot_id(id: &str) -> bool {
    matches!(id, "custom1" | "custom2")
}

fn custom_slot_index(id: &str) -> Option<usize> {
    match id {
        "custom1" => Some(0),
        "custom2" => Some(1),
        _ => None,
    }
}

/// Ten bands (missing reads 0), clamped to ±12 dB, then rounded to 0.1 dB (JS `Math.round`, -0 -> 0).
pub fn normalize_audio_equalizer_mod_curve_gains(gains: &[f32]) -> [f32; 10] {
    let base = EqualizerSettings::normalized_gains(gains);
    let mut out = [0.0f32; 10];
    for (i, &gain) in base.iter().enumerate() {
        let rounded = (gain * 10.0 + 0.5).floor() / 10.0;
        out[i] = if rounded == 0.0 { 0.0 } else { rounded };
    }
    out
}

/// Whether two curve records are the same curve: both none, or same `mod_id` and `gains`.
/// `mod_name` and `base` are not compared.
pub fn are_audio_equalizer_mod_curves_equal(
    left: Option<&AudioEqualizerModCurve>,
    right: Option<&AudioEqualizerModCurve>,
) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(l), Some(r)) => l.mod_id == r.mod_id && l.gains == r.gains,
        _ => false,
    }
}

/// Whether the listener's own sound is still the one a curve went on over.
/// The enabled switch is not part of the comparison.
pub fn is_same_own_sound(base: &AudioEqualizerOwnSound, settings: &EqualizerSettings) -> bool {
    let mut then = settings.clone();
    then.preset = base.preset.clone();
    then.gains = base.gains;
    then.effects = base.effects;
    let then = then.clamped();
    then.preset == settings.preset && then.gains == settings.gains && then.effects == settings.effects
}

/// The settings the audio graph and window use: the listener's own, with a mod's curve over gains
/// unless that curve is suspended.
pub fn resolve_heard_audio_equalizer_settings(
    settings: &EqualizerSettings,
    curve: Option<&AudioEqualizerModCurve>,
    suspended: bool,
) -> EqualizerSettings {
    let Some(curve) = curve else {
        return settings.clone();
    };
    if suspended {
        return settings.clone();
    }
    let mut next = settings.clone();
    next.gains = curve.gains;
    next
}

/// Saves the mod curve into `custom1` or `custom2` with the listener's current effects and selects that slot.
pub fn save_audio_equalizer_mod_curve_to_slot(
    settings: &EqualizerSettings,
    curve_gains: &[f32; 10],
    slot_id: &str,
) -> EqualizerSettings {
    let mut next = settings.clone();
    next.preset = slot_id.to_owned();
    next.gains = *curve_gains;
    if let Some(slot_index) = custom_slot_index(slot_id) {
        next.custom_slots[slot_index] = EqualizerSlot { gains: *curve_gains, effects: settings.effects };
    }
    next.clamped()
}

/// Serializes a curve to versioned JSON.
pub fn serialize_audio_equalizer_mod_curve(curve: &AudioEqualizerModCurve) -> String {
    #[derive(Serialize)]
    struct Stored<'a> {
        v: u32,
        #[serde(rename = "modId")]
        mod_id: &'a str,
        #[serde(rename = "modName")]
        mod_name: &'a str,
        gains: &'a [f32; 10],
        base: &'a AudioEqualizerOwnSound,
    }
    serde_json::to_string(&Stored {
        v: AUDIO_EQUALIZER_MOD_CURVE_VERSION,
        mod_id: &curve.mod_id,
        mod_name: &curve.mod_name,
        gains: &curve.gains,
        base: &curve.base,
    })
    .unwrap_or_default()
}

fn extract_f32_array(arr: &[Value]) -> Vec<f32> {
    arr.iter().map(|v| v.as_f64().map(|n| n as f32).unwrap_or(f32::NAN)).collect()
}

fn parse_effects_from_value(obj: &serde_json::Map<String, Value>) -> AudioEffects {
    let get = |k: &str, default: f32| obj.get(k).and_then(Value::as_f64).map(|n| n as f32).unwrap_or(default);
    let d = AudioEffects::default();
    AudioEffects {
        highpass: get("highpass", d.highpass),
        lowpass: get("lowpass", d.lowpass),
        drive: get("drive", d.drive),
        crush: get("crush", d.crush),
        wow: get("wow", d.wow),
        noise: get("noise", d.noise),
        width: get("width", d.width),
        space: get("space", d.space),
        punch: get("punch", d.punch),
    }
    .clamped()
}

/// Reads a stored curve JSON string. Never panics.
pub fn parse_stored_audio_equalizer_mod_curve(raw: &str) -> StoredAudioEqualizerModCurve {
    let Ok(parsed) = serde_json::from_str::<Value>(raw) else {
        return StoredAudioEqualizerModCurve::Drop;
    };
    let Some(obj) = parsed.as_object() else {
        return StoredAudioEqualizerModCurve::Drop;
    };
    let version = obj.get("v").cloned().unwrap_or(Value::Null);
    if version.as_u64() != Some(AUDIO_EQUALIZER_MOD_CURVE_VERSION as u64) {
        return StoredAudioEqualizerModCurve::Ignore { version };
    }
    let Some(mod_id) = obj.get("modId").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
        return StoredAudioEqualizerModCurve::Drop;
    };
    let Some(gains_arr) = obj.get("gains").and_then(Value::as_array) else {
        return StoredAudioEqualizerModCurve::Drop;
    };
    let Some(base_obj) = obj.get("base").and_then(Value::as_object) else {
        return StoredAudioEqualizerModCurve::Drop;
    };
    let Some(preset_id) = base_obj.get("preset").and_then(Value::as_str) else {
        return StoredAudioEqualizerModCurve::Drop;
    };
    if lookup_preset(preset_id).is_none() && !is_custom_slot_id(preset_id) {
        return StoredAudioEqualizerModCurve::Drop;
    }
    let Some(base_gains_arr) = base_obj.get("gains").and_then(Value::as_array) else {
        return StoredAudioEqualizerModCurve::Drop;
    };
    let Some(effects_obj) = base_obj.get("effects").and_then(Value::as_object) else {
        return StoredAudioEqualizerModCurve::Drop;
    };

    let mod_name = obj.get("modName").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(mod_id).to_owned();

    let gains_vec = extract_f32_array(gains_arr);
    let base_gains_vec = extract_f32_array(base_gains_arr);

    StoredAudioEqualizerModCurve::Curve(AudioEqualizerModCurve {
        mod_id: mod_id.to_owned(),
        mod_name,
        gains: normalize_audio_equalizer_mod_curve_gains(&gains_vec),
        base: AudioEqualizerOwnSound {
            preset: preset_id.to_owned(),
            gains: EqualizerSettings::normalized_gains(&base_gains_vec),
            effects: parse_effects_from_value(effects_obj),
        },
    })
}
