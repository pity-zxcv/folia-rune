use folia_hifi::{HifiPreferenceSnapshot, select_hifi_engine_config};
use serde_json::Value;

fn volume(value: &Value) -> f64 {
    match value {
        Value::Number(number) => number.as_f64().unwrap(),
        Value::String(text) if text == "NaN" => f64::NAN,
        Value::String(text) if text == "Infinity" => f64::INFINITY,
        _ => panic!("unsupported volume fixture input"),
    }
}

fn assert_config(actual: &folia_hifi::HifiConfig, expected: &Value) {
    assert_eq!(actual.mpv_path.as_ref().map(|path| path.to_string_lossy().into_owned()), expected["mpvPath"].as_str().map(str::to_owned));
    assert_eq!(actual.audio_device, expected["audioDevice"].as_str().unwrap());
    assert_eq!(actual.exclusive, expected["exclusive"].as_bool().unwrap());
    assert_eq!(actual.dsd_mode, expected["dsdMode"].as_str().unwrap());
    assert_eq!(actual.software_volume, expected["softwareVolume"].as_bool().unwrap());
    assert_eq!(actual.volume, expected["volume"].as_f64().unwrap());
    assert_eq!(actual.muted, expected["muted"].as_bool().unwrap());
}

#[test]
fn engine_config_selection_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/hifi-engine-config-fixture.json")).unwrap();
    for case in fixture.as_array().unwrap() {
        let input = volume(&case["volumeInput"]);
        let first = HifiPreferenceSnapshot {
            mpv_path: "  C:/mpv/mpv.exe  ".to_owned(),
            audio_device: String::new(),
            exclusive: true,
            dsd_mode_dop: true,
            software_volume: true,
        };
        let second = HifiPreferenceSnapshot {
            mpv_path: " ".to_owned(),
            audio_device: "device".to_owned(),
            exclusive: false,
            dsd_mode_dop: false,
            software_volume: false,
        };
        assert_config(&select_hifi_engine_config(&first, input, false), &case["mutedFalse"]);
        assert_config(&select_hifi_engine_config(&second, input, true), &case["mutedTrue"]);
    }
}
