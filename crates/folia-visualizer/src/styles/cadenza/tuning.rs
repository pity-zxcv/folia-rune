// Cadenza stores nothing the window can edit. The original playground has no panel for it
// ("这个样式没有参数"), but imported and older saved tuning still carries five hidden fields
// which the renderer reads. They are concealed rows here: stored and round-tripped, never drawn.

use crate::tuning::{Group, Item, Manifest};

const ITEMS: &[Item] = &[
    Item::Slider {
        key: "fontScale",
        label_key: "options.cadenzaFontScale",
        hint_key: None,
        min: 0.25,
        max: 4.0,
        step: 0.01,
        default: 1.12,
    },
    Item::Slider {
        key: "widthRatio",
        label_key: "options.cadenzaWidthRatio",
        hint_key: None,
        min: 0.25,
        max: 2.0,
        step: 0.01,
        default: 0.72,
    },
    Item::Slider {
        key: "motionAmount",
        label_key: "options.cadenzaMotionAmount",
        hint_key: None,
        min: 0.0,
        max: 4.0,
        step: 0.01,
        default: 1.0,
    },
    Item::Slider {
        key: "glowIntensity",
        label_key: "options.cadenzaGlowIntensity",
        hint_key: None,
        min: 0.0,
        max: 4.0,
        step: 0.01,
        default: 1.0,
    },
    // The beam itself is retired in the original too; this key exists only so old settings load.
    Item::Slider {
        key: "beamIntensity",
        label_key: "options.cadenzaBeamIntensity",
        hint_key: None,
        min: 0.0,
        max: 4.0,
        step: 0.01,
        default: 0.0,
    },
];

const GROUPS: &[Group] =
    &[Group { id: "vis-cadenza-hidden", title_key: "options.cadenzaSettings", foot_key: None, items: ITEMS }];

pub fn manifest() -> Manifest {
    let mut manifest = Manifest::plain("cadenza_tuning", &["cadenze_tuning"], GROUPS);
    manifest.concealed = &["fontScale", "widthRatio", "motionAmount", "glowIntensity", "beamIntensity"];
    manifest.reset_key = Some("notifications.cadenzaReset");
    manifest
}
