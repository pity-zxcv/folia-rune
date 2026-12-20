// Fume's settings manifest, mirroring the original `fume/tuning.ts` and `DEFAULT_FUME_TUNING`.
// The storage key matches the original's `fume_tuning` so a listener's settings carry over.

use crate::tuning::{Choice, Group, Item, Manifest};

const TRACKING_MODES: &[Choice] = &[
    Choice { value: "smooth", label_key: "options.fumeCameraTrackingSmooth", requires: None },
    Choice { value: "stepped", label_key: "options.fumeCameraTrackingStepped", requires: None },
];

const ITEMS: &[Item] = &[
    Item::Switch { key: "hidePrintSymbols", label_key: "options.fumeHidePrintSymbols", hint_key: None, default: false },
    Item::Select {
        key: "cameraTrackingMode",
        label_key: "options.fumeCameraTrackingMode",
        hint_key: None,
        options: TRACKING_MODES,
        default: "smooth",
    },
    Item::Slider {
        key: "cameraSpeed",
        label_key: "options.fumeCameraSpeed",
        hint_key: None,
        min: 0.55,
        max: 1.85,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "glowIntensity",
        label_key: "options.fumeGlowIntensity",
        hint_key: None,
        min: 0.0,
        max: 1.8,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "heroScale",
        label_key: "options.fumeHeroScale",
        hint_key: None,
        min: 0.82,
        max: 1.32,
        step: 0.02,
        default: 1.0,
    },
    Item::Slider {
        key: "textHoldRatio",
        label_key: "options.fumeTextHoldRatio",
        hint_key: None,
        min: 0.0,
        max: 1.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Switch {
        key: "disableGeometricBackground",
        label_key: "options.fumeGeometricBackground",
        hint_key: None,
        default: true,
    },
    Item::Slider {
        key: "backgroundObjectOpacity",
        label_key: "options.fumeBackgroundObjectOpacity",
        hint_key: None,
        min: 0.0,
        max: 1.0,
        step: 0.05,
        default: 0.5,
    },
];

const GROUPS: &[Group] = &[Group { id: "vis-fume", title_key: "options.fumeSettings", foot_key: None, items: ITEMS }];

pub fn manifest() -> Manifest {
    let mut manifest = Manifest::plain("fume_tuning", &[], GROUPS);
    manifest.reset_key = Some("notifications.fumeReset");
    manifest
}
