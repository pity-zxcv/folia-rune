// Tempera's settings manifest, mirroring the original `tempera/tuning.ts` — the same keys,
// ranges and defaults as DEFAULT_TEMPERA_TUNING so a listener's stored settings carry over.
use crate::tuning::{Choice, Group, Item, Manifest};

const COLOR_MODE: &[Choice] = &[
    Choice { value: "duo", label_key: "options.temperaColorModeDuo", requires: None },
    Choice { value: "mono", label_key: "options.temperaColorModeMono", requires: None },
    Choice { value: "gradient", label_key: "options.temperaColorModeGradient", requires: None },
];

const IMAGE_DEPTH: &[Choice] = &[
    Choice { value: "back", label_key: "options.temperaLayerImageDepthBack", requires: None },
    Choice { value: "front", label_key: "options.temperaLayerImageDepthFront", requires: None },
];

const ITEMS: &[Item] = &[
    Item::Slider {
        key: "cameraIntensity",
        label_key: "options.temperaCameraIntensity",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "glyphMotion",
        label_key: "options.temperaGlyphMotion",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Switch {
        key: "wholeLineLyrics",
        label_key: "options.temperaWholeLineLyrics",
        hint_key: None,
        default: false,
    },
    Item::Slider {
        key: "glyphSettleStretch",
        label_key: "options.temperaGlyphSettleStretch",
        hint_key: None,
        min: 0.0,
        max: 1.0,
        step: 0.05,
        default: 0.5,
    },
    Item::Slider {
        key: "depthOfField",
        label_key: "options.temperaDepthOfField",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "depthPan",
        label_key: "options.temperaDepthPan",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "glyphDepth",
        label_key: "options.temperaGlyphDepth",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Select {
        key: "colorMode",
        label_key: "options.temperaColorMode",
        hint_key: None,
        options: COLOR_MODE,
        default: "duo",
    },
    Item::Switch { key: "textInversion", label_key: "options.temperaTextInversion", hint_key: None, default: true },
    Item::Switch { key: "showBlocks", label_key: "options.temperaShowBlocks", hint_key: None, default: true },
    Item::Switch { key: "showDecor", label_key: "options.temperaShowDecor", hint_key: None, default: true },
    Item::Switch { key: "showCornerMarks", label_key: "options.temperaShowCornerMarks", hint_key: None, default: true },
    Item::Select {
        key: "layerImageDepth",
        label_key: "options.temperaLayerImageDepth",
        hint_key: None,
        options: IMAGE_DEPTH,
        default: "back",
    },
    Item::Slider {
        key: "layerImageFrequency",
        label_key: "options.temperaLayerImageFrequency",
        hint_key: None,
        min: 0.0,
        max: 1.0,
        step: 0.05,
        default: 0.6,
    },
    Item::Switch {
        key: "enableTransitions",
        label_key: "options.temperaEnableTransitions",
        hint_key: None,
        default: true,
    },
    Item::Slider {
        key: "textureResolution",
        label_key: "options.temperaTextureResolution",
        hint_key: None,
        min: 0.5,
        max: 4.0,
        step: 0.25,
        default: 1.5,
    },
    Item::Switch {
        key: "postProcessEnabled",
        label_key: "options.temperaPostProcessEnabled",
        hint_key: None,
        default: true,
    },
    Item::Switch {
        key: "postProcessTextureCompression",
        label_key: "options.temperaPostProcessTextureCompression",
        hint_key: None,
        default: false,
    },
    Item::Slider {
        key: "postProcessGrain",
        label_key: "options.temperaPostProcessGrain",
        hint_key: None,
        min: 0.0,
        max: 1.0,
        step: 0.05,
        default: 0.2,
    },
    Item::Slider {
        key: "postProcessContrast",
        label_key: "options.temperaPostProcessContrast",
        hint_key: None,
        min: 0.0,
        max: 1.0,
        step: 0.05,
        default: 0.0,
    },
    Item::Slider {
        key: "postProcessRgbShift",
        label_key: "options.temperaPostProcessRgbShift",
        hint_key: None,
        min: 0.0,
        max: 1.0,
        step: 0.05,
        default: 0.0,
    },
    Item::Slider {
        key: "postProcessVignette",
        label_key: "options.temperaPostProcessVignette",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 0.85,
    },
    Item::Slider {
        key: "postProcessLensDistortion",
        label_key: "options.temperaPostProcessLensDistortion",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 0.3,
    },
];

const GROUPS: &[Group] =
    &[Group { id: "vis-tempera", title_key: "options.temperaSettings", foot_key: None, items: ITEMS }];

/// The original's `DEFAULT_TEMPERA_TUNING` as data; the storage key matches the original's
/// `tempera_tuning` so a listener's settings carry over.
pub fn manifest() -> Manifest {
    let mut manifest = Manifest::plain("tempera_tuning", &[], GROUPS);
    // Upstream TemperaSettingsPanel: the post-process sliders are
    // Reveal-gated on postProcessEnabled.
    manifest.hidden_unless = &[
        ("postProcessTextureCompression", "postProcessEnabled"),
        ("postProcessGrain", "postProcessEnabled"),
        ("postProcessContrast", "postProcessEnabled"),
        ("postProcessRgbShift", "postProcessEnabled"),
        ("postProcessVignette", "postProcessEnabled"),
        ("postProcessLensDistortion", "postProcessEnabled"),
    ];
    manifest.opaque = &["layerImages"];
    manifest.reset_key = Some("notifications.temperaReset");
    manifest
}
