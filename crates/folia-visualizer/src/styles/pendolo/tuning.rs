// Pendolo's settings manifest, mirroring the original `pendolo/tuning.ts` and its settings panel.
use crate::tuning::{Choice, Group, Item, Manifest};

const GEAR_DECOR: &[Choice] = &[
    Choice { value: "none", label_key: "options.decorNone", requires: None },
    Choice { value: "subtle", label_key: "options.decorSubtle", requires: None },
    Choice { value: "full", label_key: "options.decorFull", requires: None },
];

const ITEMS: &[Item] = &[
    Item::Slider {
        key: "wheelCenterX",
        label_key: "options.pendoloWheelCenterX",
        hint_key: None,
        min: -0.30,
        max: 0.50,
        step: 0.01,
        default: 0.0,
    },
    Item::Slider {
        key: "wheelCenterY",
        label_key: "options.pendoloWheelCenterY",
        hint_key: None,
        min: 0.20,
        max: 0.80,
        step: 0.01,
        default: 0.50,
    },
    Item::Slider {
        key: "arcRadius",
        label_key: "options.pendoloArcRadius",
        hint_key: None,
        min: 0.25,
        max: 0.80,
        step: 0.01,
        default: 0.42,
    },
    Item::Slider {
        key: "arcAngleDeg",
        label_key: "options.pendoloArcAngleDeg",
        hint_key: None,
        min: 40.0,
        max: 160.0,
        step: 1.0,
        default: 100.0,
    },
    Item::Slider {
        key: "tickSnappiness",
        label_key: "options.pendoloTickSnappiness",
        hint_key: None,
        min: 0.5,
        max: 2.0,
        step: 0.05,
        default: 2.0,
    },
    Item::Slider {
        key: "activeScale",
        label_key: "options.pendoloActiveScale",
        hint_key: None,
        min: 1.0,
        max: 1.6,
        step: 0.01,
        default: 1.25,
    },
    Item::Select {
        key: "showGearDecor",
        label_key: "options.pendoloShowGearDecor",
        hint_key: None,
        options: GEAR_DECOR,
        default: "subtle",
    },
    Item::Switch {
        key: "showCenterGradient",
        label_key: "options.pendoloShowCenterGradient",
        hint_key: None,
        default: true,
    },
    Item::Switch {
        key: "showCoverOnWatchFace",
        label_key: "options.pendoloShowCoverOnWatchFace",
        hint_key: None,
        default: false,
    },
    Item::Switch { key: "enableLineGlow", label_key: "options.pendoloEnableLineGlow", hint_key: None, default: false },
    Item::Switch { key: "mirrorLayout", label_key: "options.pendoloMirrorLayout", hint_key: None, default: false },
    Item::Slider {
        key: "tiltDeg",
        label_key: "options.pendoloTiltDeg",
        hint_key: None,
        min: -70.0,
        max: 70.0,
        step: 1.0,
        default: 0.0,
    },
    Item::Slider {
        key: "tiltAxisDeg",
        label_key: "options.pendoloTiltAxisDeg",
        hint_key: None,
        min: -90.0,
        max: 90.0,
        step: 1.0,
        default: 0.0,
    },
    Item::Slider {
        key: "parallaxDepth",
        label_key: "options.pendoloParallaxDepth",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Switch { key: "hubView", label_key: "options.pendoloHubView", hint_key: None, default: false },
    Item::Slider {
        key: "hubViewHeight",
        label_key: "options.pendoloHubViewHeight",
        hint_key: None,
        min: 0.4,
        max: 3.0,
        step: 0.05,
        default: 1.4,
    },
    Item::Slider {
        key: "hubViewBack",
        label_key: "options.pendoloHubViewBack",
        hint_key: None,
        min: 0.2,
        max: 3.0,
        step: 0.05,
        default: 1.2,
    },
];

const GROUPS: &[Group] =
    &[Group { id: "vis-pendolo", title_key: "options.pendoloSettings", foot_key: None, items: ITEMS }];

/// The original's `DEFAULT_PENDOLO_TUNING` as data: the storage key matches the original's
/// `pendolo_tuning` so a listener's settings carry over.
pub fn manifest() -> Manifest {
    let mut manifest = Manifest::plain("pendolo_tuning", &[], GROUPS);
    manifest.reset_key = Some("notifications.pendoloReset");
    // Upstream PendoloSettingsPanel: the hub-view toggle swaps the tilt
    // sliders for the camera height/back pair; wheelCenterY is stored but
    // never surfaced.
    manifest.hidden_unless = &[("hubViewHeight", "hubView"), ("hubViewBack", "hubView")];
    manifest.hidden_when = &[("tiltDeg", "hubView"), ("tiltAxisDeg", "hubView")];
    manifest.concealed = &["wheelCenterY"];
    manifest
}

/// The tuning the geometry and motion functions read, resolved from the stored values.
pub struct Tuning {
    pub arc_radius: f32,
    pub arc_angle_deg: f32,
    pub wheel_center_x: f32,
    pub wheel_center_y: f32,
    pub tick_snappiness: f32,
    pub active_scale: f32,
    pub gear_decor: String,
    pub center_gradient: bool,
    pub cover_on_face: bool,
    pub line_glow: bool,
    pub mirror: bool,
    pub tilt_deg: f32,
    pub tilt_axis_deg: f32,
    pub parallax_depth: f32,
    pub hub_view: bool,
    pub hub_view_height: f32,
    pub hub_view_back: f32,
}

impl Tuning {
    pub fn resolve(values: &crate::tuning::Values) -> Self {
        let number = |key: &str| values.number(manifest(), key);
        let flag = |key: &str| values.flag(manifest(), key);
        Tuning {
            arc_radius: number("arcRadius"),
            arc_angle_deg: number("arcAngleDeg"),
            wheel_center_x: number("wheelCenterX"),
            wheel_center_y: number("wheelCenterY"),
            tick_snappiness: number("tickSnappiness"),
            active_scale: number("activeScale"),
            gear_decor: values.choice(manifest(), "showGearDecor").to_owned(),
            center_gradient: flag("showCenterGradient"),
            cover_on_face: flag("showCoverOnWatchFace"),
            line_glow: flag("enableLineGlow"),
            mirror: flag("mirrorLayout"),
            tilt_deg: number("tiltDeg"),
            tilt_axis_deg: number("tiltAxisDeg"),
            parallax_depth: number("parallaxDepth"),
            hub_view: flag("hubView"),
            hub_view_height: number("hubViewHeight"),
            hub_view_back: number("hubViewBack"),
        }
    }
}
