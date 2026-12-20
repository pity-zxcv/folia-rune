// Sonnet's settings manifest, mirroring the original `sonnet/tuning.ts` and its settings panel.
use crate::tuning::{Choice, Group, Item, Manifest};

const OUTER_FRAME: &[Choice] = &[
    Choice { value: "none", label_key: "options.sonnetOuterFrameNone", requires: None },
    Choice { value: "frame", label_key: "options.sonnetOuterFrameFrame", requires: None },
    Choice { value: "full", label_key: "options.sonnetOuterFrameFull", requires: None },
];

const ITEMS: &[Item] = &[
    Item::Slider {
        key: "cameraIntensity",
        label_key: "options.sonnetCameraIntensity",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "typographyMotion",
        label_key: "options.sonnetTypographyMotion",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "mgDensity",
        label_key: "options.sonnetMgDensity",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Switch { key: "showOnlyText", label_key: "options.sonnetShowOnlyText", hint_key: None, default: false },
    Item::Switch { key: "showGuide", label_key: "options.sonnetShowGuide", hint_key: None, default: true },
    Item::Switch {
        key: "showBackgroundMg",
        label_key: "options.sonnetShowBackgroundMg",
        hint_key: None,
        default: true,
    },
    Item::Switch { key: "showFixedGeo", label_key: "options.sonnetShowFixedGeo", hint_key: None, default: true },
    Item::Switch {
        key: "showGiantDecorativeText",
        label_key: "options.sonnetShowGiantDecorativeText",
        hint_key: None,
        default: true,
    },
    Item::Switch {
        key: "showBackgroundDecor",
        label_key: "options.sonnetShowBackgroundDecor",
        hint_key: None,
        default: true,
    },
    Item::Switch {
        key: "enableTransitions",
        label_key: "options.sonnetEnableTransitions",
        hint_key: None,
        default: true,
    },
    Item::Select {
        key: "outerFrameMode",
        label_key: "options.sonnetOuterFrameMode",
        hint_key: None,
        options: OUTER_FRAME,
        default: "full",
    },
    Item::Switch {
        key: "postProcessEnabled",
        label_key: "options.sonnetPostProcessEnabled",
        hint_key: None,
        default: false,
    },
    Item::Slider {
        key: "postProcessGrain",
        label_key: "options.sonnetPostProcessGrain",
        hint_key: None,
        min: 0.0,
        max: 1.0,
        step: 0.05,
        default: 0.2,
    },
    Item::Slider {
        key: "postProcessContrast",
        label_key: "options.sonnetPostProcessContrast",
        hint_key: None,
        min: 0.0,
        max: 1.0,
        step: 0.05,
        default: 0.0,
    },
    Item::Slider {
        key: "postProcessRgbShift",
        label_key: "options.sonnetPostProcessRgbShift",
        hint_key: None,
        min: 0.0,
        max: 1.0,
        step: 0.05,
        default: 0.0,
    },
    Item::Slider {
        key: "postProcessHalftone",
        label_key: "options.sonnetPostProcessHalftone",
        hint_key: None,
        min: 0.0,
        max: 1.0,
        step: 0.05,
        default: 0.0,
    },
    Item::Slider {
        key: "postProcessVignette",
        label_key: "options.sonnetPostProcessVignette",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 0.85,
    },
    Item::Slider {
        key: "postProcessLensDistortion",
        label_key: "options.sonnetPostProcessLensDistortion",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 0.3,
    },
    Item::Slider {
        key: "postProcessLensDispersion",
        label_key: "options.sonnetPostProcessLensDispersion",
        hint_key: None,
        min: 0.0,
        max: 1.0,
        step: 0.05,
        default: 0.6,
    },
    Item::Slider {
        key: "textureResolution",
        label_key: "options.sonnetTextureResolution",
        hint_key: None,
        min: 0.5,
        max: 4.0,
        step: 0.05,
        default: 1.5,
    },
];

const GROUPS: &[Group] =
    &[Group { id: "vis-sonnet", title_key: "options.sonnetSettings", foot_key: None, items: ITEMS }];

/// The original's `DEFAULT_SONNET_TUNING` as data; the storage key matches the original's
/// `sonnet_tuning` so a listener's settings carry over.
pub fn manifest() -> Manifest {
    let mut manifest = Manifest::plain("sonnet_tuning", &[], GROUPS);
    // Upstream SonnetSettingsPanel: the seven post-process sliders are
    // Reveal-gated on postProcessEnabled.
    manifest.hidden_unless = &[
        ("postProcessGrain", "postProcessEnabled"),
        ("postProcessContrast", "postProcessEnabled"),
        ("postProcessRgbShift", "postProcessEnabled"),
        ("postProcessHalftone", "postProcessEnabled"),
        ("postProcessVignette", "postProcessEnabled"),
        ("postProcessLensDistortion", "postProcessEnabled"),
        ("postProcessLensDispersion", "postProcessEnabled"),
    ];
    manifest.reset_key = Some("notifications.sonnetReset");
    manifest
}
