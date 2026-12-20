use folia_core::eq_mod_curve::{
    AUDIO_EQUALIZER_MOD_CURVE_VERSION, AudioEqualizerModCurve, StoredAudioEqualizerModCurve,
    are_audio_equalizer_mod_curves_equal, is_same_own_sound, normalize_audio_equalizer_mod_curve_gains,
    parse_stored_audio_equalizer_mod_curve, resolve_heard_audio_equalizer_settings,
    save_audio_equalizer_mod_curve_to_slot, serialize_audio_equalizer_mod_curve,
};
use folia_core::{AudioEffects, EqualizerSettings, EqualizerSlot};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct SettingsIn {
    enabled: bool,
    gains: [f32; 10],
    preset: String,
    effects: AudioEffects,
    #[serde(rename = "customSlots")]
    custom_slots: [EqualizerSlot; 2],
}

impl From<&SettingsIn> for EqualizerSettings {
    fn from(s: &SettingsIn) -> Self {
        Self {
            enabled: s.enabled,
            gains: s.gains,
            preset: s.preset.clone(),
            effects: s.effects,
            custom_slots: s.custom_slots,
            mod_curve: None,
            mod_curve_suspended: false,
        }
    }
}

#[derive(Deserialize)]
struct NormRow {
    input: Vec<f32>,
    result: [f32; 10],
}

#[derive(Deserialize)]
struct EqRow {
    left: Option<AudioEqualizerModCurve>,
    right: Option<AudioEqualizerModCurve>,
    result: bool,
}

#[derive(Deserialize)]
struct SameOwnSound {
    same: bool,
    #[serde(rename = "switchToggled")]
    switch_toggled: bool,
    #[serde(rename = "presetChanged")]
    preset_changed: bool,
    #[serde(rename = "gainChanged")]
    gain_changed: bool,
    #[serde(rename = "effectChanged")]
    effect_changed: bool,
}

#[derive(Deserialize)]
struct ParseRow {
    raw: String,
    result: Value,
}

#[derive(Deserialize)]
struct Fixture {
    version: u32,
    #[serde(rename = "normalizeGains")]
    normalize_gains: Vec<NormRow>,
    #[serde(rename = "equalCases")]
    equal_cases: Vec<EqRow>,
    #[serde(rename = "sameOwnSound")]
    same_own_sound: SameOwnSound,
    #[serde(rename = "heardActive")]
    heard_active: SettingsIn,
    #[serde(rename = "heardSuspended")]
    heard_suspended: SettingsIn,
    #[serde(rename = "heardNone")]
    heard_none: SettingsIn,
    #[serde(rename = "savedSlot1")]
    saved_slot1: SettingsIn,
    #[serde(rename = "savedSlot2")]
    saved_slot2: SettingsIn,
    #[serde(rename = "baseSettings")]
    base_settings: SettingsIn,
    curve: AudioEqualizerModCurve,
    serialized: String,
    #[serde(rename = "parseStored")]
    parse_stored: Vec<ParseRow>,
}

#[test]
fn eq_mod_curve_matches_upstream_fixture() {
    let fixture: Fixture = serde_json::from_str(include_str!("eqModCurveFixture.json")).unwrap();
    assert_eq!(AUDIO_EQUALIZER_MOD_CURVE_VERSION, fixture.version);

    for row in &fixture.normalize_gains {
        let got = normalize_audio_equalizer_mod_curve_gains(&row.input);
        for i in 0..10 {
            assert!((got[i] - row.result[i]).abs() < 1e-5, "norm[{i}]: {} vs {}", got[i], row.result[i]);
            assert!(!(got[i] == 0.0 && got[i].is_sign_negative()), "negative zero at {i}");
        }
    }

    for row in &fixture.equal_cases {
        assert_eq!(
            are_audio_equalizer_mod_curves_equal(row.left.as_ref(), row.right.as_ref()),
            row.result
        );
    }

    let base_settings = EqualizerSettings::from(&fixture.base_settings);
    assert_eq!(is_same_own_sound(&fixture.curve.base, &base_settings), fixture.same_own_sound.same);
    let mut toggled = base_settings.clone();
    toggled.enabled = false;
    assert_eq!(is_same_own_sound(&fixture.curve.base, &toggled), fixture.same_own_sound.switch_toggled);
    let mut preset_chg = base_settings.clone();
    preset_chg.preset = "flat".into();
    assert_eq!(is_same_own_sound(&fixture.curve.base, &preset_chg), fixture.same_own_sound.preset_changed);
    let mut gain_chg = base_settings.clone();
    gain_chg.gains = [0.0; 10];
    assert_eq!(is_same_own_sound(&fixture.curve.base, &gain_chg), fixture.same_own_sound.gain_changed);
    let mut eff_chg = base_settings.clone();
    eff_chg.effects.drive = 0.9;
    assert_eq!(is_same_own_sound(&fixture.curve.base, &eff_chg), fixture.same_own_sound.effect_changed);

    assert_eq!(
        resolve_heard_audio_equalizer_settings(&base_settings, Some(&fixture.curve), false),
        EqualizerSettings::from(&fixture.heard_active)
    );
    assert_eq!(
        resolve_heard_audio_equalizer_settings(&base_settings, Some(&fixture.curve), true),
        EqualizerSettings::from(&fixture.heard_suspended)
    );
    assert_eq!(
        resolve_heard_audio_equalizer_settings(&base_settings, None, false),
        EqualizerSettings::from(&fixture.heard_none)
    );

    assert_eq!(
        save_audio_equalizer_mod_curve_to_slot(&base_settings, &fixture.curve.gains, "custom1"),
        EqualizerSettings::from(&fixture.saved_slot1)
    );
    assert_eq!(
        save_audio_equalizer_mod_curve_to_slot(&base_settings, &fixture.curve.gains, "custom2"),
        EqualizerSettings::from(&fixture.saved_slot2)
    );

    // Round-trip serialized form matches upstream parsed form.
    let ser = serialize_audio_equalizer_mod_curve(&fixture.curve);
    assert_eq!(
        parse_stored_audio_equalizer_mod_curve(&ser),
        parse_stored_audio_equalizer_mod_curve(&fixture.serialized)
    );

    for row in &fixture.parse_stored {
        let got = parse_stored_audio_equalizer_mod_curve(&row.raw);
        let obj = row.result.as_object().unwrap();
        if obj.get("drop").and_then(Value::as_bool) == Some(true) {
            assert_eq!(got, StoredAudioEqualizerModCurve::Drop, "raw={}", row.raw);
        } else if obj.get("ignore").and_then(Value::as_bool) == Some(true) {
            let expected_v = obj.get("version").cloned().unwrap_or(Value::Null);
            assert_eq!(got, StoredAudioEqualizerModCurve::Ignore { version: expected_v }, "raw={}", row.raw);
        } else {
            let expected_curve: AudioEqualizerModCurve =
                serde_json::from_value(obj.get("curve").unwrap().clone()).unwrap();
            assert_eq!(got, StoredAudioEqualizerModCurve::Curve(expected_curve), "raw={}", row.raw);
        }
    }
}
