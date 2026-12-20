// Metaphor's settings manifest, mirroring the original `metaphor/tuning.ts`, `types.ts`
// METAPHOR_LIMITS and DEFAULT_METAPHOR_TUNING. The storage key matches the original's
// `metaphor_tuning` so a listener's settings carry over.

use crate::tuning::{Group, Item, Manifest};

const ITEMS: &[Item] = &[
    Item::Slider {
        key: "cutPace",
        label_key: "options.metaphorCutPace",
        hint_key: None,
        min: 0.4,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "cameraMotion",
        label_key: "options.metaphorCameraMotion",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "flow",
        label_key: "options.metaphorFlow",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "blobs",
        label_key: "options.metaphorBlobs",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "halftone",
        label_key: "options.metaphorHalftone",
        hint_key: None,
        min: 0.5,
        max: 2.5,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "grain",
        label_key: "options.metaphorGrain",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Switch { key: "negative", label_key: "options.metaphorNegative", hint_key: None, default: true },
    Item::Switch { key: "flip", label_key: "options.metaphorFlip", hint_key: None, default: false },
    Item::Switch { key: "keywordColors", label_key: "options.metaphorKeywordColors", hint_key: None, default: false },
    Item::Switch { key: "transitions", label_key: "options.metaphorTransitions", hint_key: None, default: true },
];

const GROUPS: &[Group] =
    &[Group { id: "vis-metaphor", title_key: "options.metaphorSettings", foot_key: None, items: ITEMS }];

pub fn manifest() -> Manifest {
    let mut manifest = Manifest::plain("metaphor_tuning", &[], GROUPS);
    manifest.reset_key = Some("notifications.metaphorReset");
    manifest
}
