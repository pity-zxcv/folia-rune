// machi's tuning manifest — mirrors the original tuning.ts modKeys: scene/time/weather/camera
// choices, the drift switch and speed, the depth-of-field sliders, focus mode, and the simulated
// beat switch. Numeric ranges come from types.rs (the shared limits).

use super::types::{
    DOF_LIMIT_APERTURE, DOF_LIMIT_DOF, DOF_LIMIT_DOF_RANGE, DOF_LIMIT_FOCUS_OFFSET, DOF_LIMIT_TILT_SHIFT,
    MOTION_SPEED_LIMITS,
};
use crate::tuning::{Choice, Group, Item, Manifest};

const SCENE_OPTIONS: &[Choice] = &[
    Choice { value: "auto", label_key: "options.machiSceneAuto", requires: None },
    Choice { value: "konbini", label_key: "options.machiSceneKonbini", requires: None },
    Choice { value: "station", label_key: "options.machiSceneStation", requires: None },
    Choice { value: "kowloon", label_key: "options.machiSceneKowloon", requires: None },
];

const TIME_OPTIONS: &[Choice] = &[
    Choice { value: "auto", label_key: "options.machiTimeAuto", requires: None },
    Choice { value: "day", label_key: "options.machiTimeDay", requires: None },
    Choice { value: "dusk", label_key: "options.machiTimeDusk", requires: None },
    Choice { value: "night", label_key: "options.machiTimeNight", requires: None },
];

const WEATHER_OPTIONS: &[Choice] = &[
    Choice { value: "auto", label_key: "options.machiWeatherAuto", requires: None },
    Choice { value: "clear", label_key: "options.machiWeatherClear", requires: None },
    Choice { value: "rain", label_key: "options.machiWeatherRain", requires: None },
    Choice { value: "snow", label_key: "options.machiWeatherSnow", requires: None },
    Choice { value: "fog", label_key: "options.machiWeatherFog", requires: None },
];

const CAMERA_OPTIONS: &[Choice] = &[
    Choice { value: "default", label_key: "options.machiCameraDefault", requires: None },
    Choice { value: "custom", label_key: "options.machiCameraCustom", requires: None },
];

const FOCUS_OPTIONS: &[Choice] = &[
    Choice { value: "center", label_key: "options.machiFocusCenter", requires: None },
    Choice { value: "lyrics", label_key: "options.machiFocusLyrics", requires: None },
    Choice { value: "manual", label_key: "options.machiFocusManual", requires: None },
];

const ITEMS: &[Item] = &[
    Item::Select {
        key: "scene",
        label_key: "options.machiScene",
        hint_key: None,
        options: SCENE_OPTIONS,
        default: "auto",
    },
    Item::Select {
        key: "timeOfDay",
        label_key: "options.machiTimeOfDay",
        hint_key: None,
        options: TIME_OPTIONS,
        default: "auto",
    },
    Item::Select {
        key: "weather",
        label_key: "options.machiWeather",
        hint_key: None,
        options: WEATHER_OPTIONS,
        default: "auto",
    },
    Item::Select {
        key: "camera",
        label_key: "options.machiCamera",
        hint_key: None,
        options: CAMERA_OPTIONS,
        default: "default",
    },
    Item::Switch { key: "motion", label_key: "options.machiMotion", hint_key: None, default: false },
    Item::Slider {
        key: "motionSpeed",
        label_key: "options.machiMotionSpeed",
        hint_key: None,
        min: MOTION_SPEED_LIMITS.0 as f32,
        max: MOTION_SPEED_LIMITS.1 as f32,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "aperture",
        label_key: "options.machiAperture",
        hint_key: None,
        min: DOF_LIMIT_APERTURE.0 as f32,
        max: DOF_LIMIT_APERTURE.1 as f32,
        step: 0.1,
        default: 8.0,
    },
    Item::Slider {
        key: "dof",
        label_key: "options.machiDof",
        hint_key: None,
        min: DOF_LIMIT_DOF.0 as f32,
        max: DOF_LIMIT_DOF.1 as f32,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "dofRange",
        label_key: "options.machiDofRange",
        hint_key: None,
        min: DOF_LIMIT_DOF_RANGE.0 as f32,
        max: DOF_LIMIT_DOF_RANGE.1 as f32,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "tiltShift",
        label_key: "options.machiTiltShift",
        hint_key: None,
        min: DOF_LIMIT_TILT_SHIFT.0 as f32,
        max: DOF_LIMIT_TILT_SHIFT.1 as f32,
        step: 0.02,
        default: 0.3,
    },
    Item::Select {
        key: "focus",
        label_key: "options.machiFocus",
        hint_key: None,
        options: FOCUS_OPTIONS,
        default: "center",
    },
    Item::Slider {
        key: "focusOffset",
        label_key: "options.machiFocusOffset",
        hint_key: None,
        min: DOF_LIMIT_FOCUS_OFFSET.0 as f32,
        max: DOF_LIMIT_FOCUS_OFFSET.1 as f32,
        step: 0.1,
        default: 0.0,
    },
    Item::Switch { key: "simulatedBeat", label_key: "options.machiSimulatedBeat", hint_key: None, default: true },
];

const GROUPS: &[Group] = &[Group { id: "vis-machi", title_key: "options.machiSettings", foot_key: None, items: ITEMS }];

pub fn manifest() -> Manifest {
    let mut manifest = Manifest::plain("machi_tuning", &[], GROUPS);
    manifest.opaque = &["views", "quality", "view"];
    manifest
}

/// One frame's resolved tuning as the runtime consumes it — the manifest's defaults fill gaps
/// and the values arrive already clamped by the tuning store.
pub struct MachiTuningValues {
    pub scene: String,
    pub time_of_day: String,
    pub weather: String,
    pub camera: String,
    pub motion: bool,
    pub motion_speed: f32,
    pub aperture: f32,
    pub dof: f32,
    pub dof_range: f32,
    pub tilt_shift: f32,
    pub focus: String,
    pub focus_offset: f32,
    pub simulated_beat: bool,
}

pub fn read(values: &crate::tuning::Values) -> MachiTuningValues {
    let m = manifest();
    MachiTuningValues {
        scene: values.choice(m, "scene").to_string(),
        time_of_day: values.choice(m, "timeOfDay").to_string(),
        weather: values.choice(m, "weather").to_string(),
        camera: values.choice(m, "camera").to_string(),
        motion: values.flag(m, "motion"),
        motion_speed: values.number(m, "motionSpeed"),
        aperture: values.number(m, "aperture"),
        dof: values.number(m, "dof"),
        dof_range: values.number(m, "dofRange"),
        tilt_shift: values.number(m, "tiltShift"),
        focus: values.choice(m, "focus").to_string(),
        focus_offset: values.number(m, "focusOffset"),
        simulated_beat: values.flag(m, "simulatedBeat"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_keys_match_original_mod_keys() {
        let m = manifest();
        let keys: Vec<&str> = m.items().map(|item| item.key()).collect();
        for expected in [
            "scene",
            "timeOfDay",
            "weather",
            "camera",
            "motion",
            "motionSpeed",
            "aperture",
            "dof",
            "dofRange",
            "tiltShift",
            "focus",
            "focusOffset",
            "simulatedBeat",
        ] {
            assert!(keys.contains(&expected), "missing mod key {expected}");
        }
    }

    #[test]
    fn defaults_match_original_tuning() {
        let values = crate::tuning::Values::default();
        let read = read(&values);
        assert_eq!(read.scene, "auto");
        assert_eq!(read.aperture, 8.0);
        assert_eq!(read.tilt_shift, 0.3);
        assert!(read.simulated_beat);
        assert!(!read.motion);
        assert_eq!(read.focus, "center");
    }

    #[test]
    fn aperture_slider_spans_full_stop_range() {
        let m = manifest();
        let aperture = m.items().find(|i| i.key() == "aperture").expect("aperture item");
        if let Item::Slider { min, max, .. } = aperture {
            assert_eq!(min, 1.4);
            assert_eq!(max, 16.0);
        } else {
            panic!("aperture is a slider");
        }
    }
}
