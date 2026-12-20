// Diorama's tuning manifest — the original's camera/audio sliders plus the glow and mote
// toggles. Runtime normalisation mirrors resolveStoredDioramaTuning's clamps.

use crate::tuning::{Group, Item, Manifest};

const GEOMETRY_MODES: &[crate::tuning::Choice] = &[
    crate::tuning::Choice { value: "clouds", label_key: "options.dioramaGeometryModeClouds", requires: None },
    crate::tuning::Choice { value: "corridor", label_key: "options.dioramaGeometryModeCorridor", requires: None },
];

const ITEMS: &[Item] = &[
    Item::Slider {
        key: "cameraSpeed",
        label_key: "options.dioramaCameraSpeed",
        hint_key: None,
        min: 0.55,
        max: 1.85,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "motionAmount",
        label_key: "options.dioramaMotionAmount",
        hint_key: None,
        min: 0.4,
        max: 1.6,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "audioReactivity",
        label_key: "options.dioramaAudioReactivity",
        hint_key: None,
        min: 0.0,
        max: 1.5,
        step: 0.05,
        default: 1.0,
    },
    Item::Switch { key: "glowEnabled", label_key: "options.dioramaGlowEffect", hint_key: None, default: true },
    Item::Slider {
        key: "glowIntensity",
        label_key: "options.dioramaEffectStrength",
        hint_key: None,
        min: 0.1,
        max: 1.5,
        step: 0.05,
        default: 1.0,
    },
    Item::Switch { key: "soulEnabled", label_key: "options.dioramaSoulEffect", hint_key: None, default: true },
    Item::Slider {
        key: "soulIntensity",
        label_key: "options.dioramaEffectStrength",
        hint_key: None,
        min: 0.1,
        max: 1.5,
        step: 0.05,
        default: 1.0,
    },
    Item::Switch {
        key: "soulActiveEnabled",
        label_key: "options.dioramaSoulActiveEffect",
        hint_key: None,
        default: false,
    },
    Item::Switch { key: "gradientEnabled", label_key: "options.dioramaGradientEffect", hint_key: None, default: false },
    Item::Slider {
        key: "gradientIntensity",
        label_key: "options.dioramaEffectStrength",
        hint_key: None,
        min: 0.1,
        max: 1.5,
        step: 0.05,
        default: 1.0,
    },
    Item::Switch {
        key: "keywordColoringEnabled",
        label_key: "options.dioramaKeywordColoring",
        hint_key: None,
        default: true,
    },
    Item::Switch {
        key: "particleGlowEnabled",
        label_key: "options.dioramaParticleGlow",
        hint_key: None,
        default: true,
    },
    Item::Slider {
        key: "particleGlowIntensity",
        label_key: "options.dioramaParticleGlowIntensity",
        hint_key: None,
        min: 0.1,
        max: 1.5,
        step: 0.05,
        default: 0.65,
    },
    Item::Switch { key: "showParticles", label_key: "options.dioramaShowParticles", hint_key: None, default: true },
    Item::Slider {
        key: "backgroundParticleCircumference",
        label_key: "options.dioramaMoteCircumference",
        hint_key: None,
        min: 4.0,
        max: 48.0,
        step: 2.0,
        default: 28.0,
    },
    Item::Slider {
        key: "backgroundParticleRadial",
        label_key: "options.dioramaMoteRadial",
        hint_key: None,
        min: 1.0,
        max: 4.0,
        step: 1.0,
        default: 2.0,
    },
    Item::Switch { key: "geometryEnabled", label_key: "options.dioramaGeometry", hint_key: None, default: true },
    Item::Select {
        key: "geometryMode",
        label_key: "options.dioramaGeometryMode",
        hint_key: None,
        options: GEOMETRY_MODES,
        default: "clouds",
    },
    Item::Switch { key: "geometryStrands", label_key: "options.dioramaGeometryStrands", hint_key: None, default: true },
    Item::Switch { key: "geometryBlobs", label_key: "options.dioramaGeometryBlobs", hint_key: None, default: true },
    Item::Switch { key: "geometryRibbons", label_key: "options.dioramaGeometryRibbons", hint_key: None, default: true },
    Item::Switch { key: "geometryRings", label_key: "options.dioramaGeometryRings", hint_key: None, default: true },
    Item::Slider {
        key: "particleDensity",
        label_key: "options.dioramaParticleDensity",
        hint_key: None,
        min: 96.0,
        max: 1536.0,
        step: 24.0,
        default: 576.0,
    },
    Item::Slider {
        key: "particleScale",
        label_key: "options.dioramaParticleScale",
        hint_key: None,
        min: 0.65,
        max: 1.6,
        step: 0.05,
        default: 1.0,
    },
];

const GROUPS: &[Group] =
    &[Group { id: "vis-diorama", title_key: "options.dioramaSettings", foot_key: None, items: ITEMS }];

pub fn manifest() -> Manifest {
    let mut manifest = Manifest::plain("diorama_tuning", &[], GROUPS);
    manifest.hidden_choices = &[
        ("geometryStrands", "geometryMode", "corridor"),
        ("geometryBlobs", "geometryMode", "corridor"),
        ("geometryRibbons", "geometryMode", "corridor"),
        ("geometryRings", "geometryMode", "corridor"),
    ];
    manifest.hidden_unless = &[
        ("glowIntensity", "glowEnabled"),
        ("soulIntensity", "soulEnabled"),
        ("soulActiveEnabled", "soulEnabled"),
        ("gradientIntensity", "gradientEnabled"),
        ("particleGlowIntensity", "particleGlowEnabled"),
        ("backgroundParticleCircumference", "showParticles"),
        ("backgroundParticleRadial", "showParticles"),
        ("geometryMode", "geometryEnabled"),
        ("geometryStrands", "geometryEnabled"),
        ("geometryBlobs", "geometryEnabled"),
        ("geometryRibbons", "geometryEnabled"),
        ("geometryRings", "geometryEnabled"),
        ("particleDensity", "geometryEnabled"),
        ("particleScale", "geometryEnabled"),
    ];
    manifest.indented = &[
        "glowIntensity",
        "soulIntensity",
        "soulActiveEnabled",
        "gradientIntensity",
        "particleGlowIntensity",
        "backgroundParticleCircumference",
        "backgroundParticleRadial",
        "geometryMode",
        "geometryStrands",
        "geometryBlobs",
        "geometryRibbons",
        "geometryRings",
        "particleDensity",
        "particleScale",
    ];
    manifest
}

/// One frame's resolved tuning, clamps applied — the manifest's defaults fill gaps.
pub struct DioramaTuning {
    pub camera_speed: f32,
    pub motion_amount: f32,
    pub audio_reactivity: f32,
    pub glow_enabled: bool,
    pub glow_intensity: f32,
    pub soul_enabled: bool,
    pub soul_intensity: f32,
    pub soul_active_enabled: bool,
    pub gradient_enabled: bool,
    pub gradient_intensity: f32,
    pub keyword_coloring_enabled: bool,
    pub particle_glow_enabled: bool,
    pub particle_glow_intensity: f32,
    pub show_particles: bool,
    pub mote_circumference: usize,
    pub mote_radial: usize,
    pub geometry_enabled: bool,
    pub geometry_clouds: bool,
    pub geometry_strands: bool,
    pub geometry_blobs: bool,
    pub geometry_ribbons: bool,
    pub geometry_rings: bool,
    pub particle_density: usize,
    pub particle_scale: f32,
}

pub fn read(values: &crate::tuning::Values) -> DioramaTuning {
    let manifest = manifest();
    DioramaTuning {
        camera_speed: values.number(manifest, "cameraSpeed"),
        motion_amount: values.number(manifest, "motionAmount"),
        audio_reactivity: values.number(manifest, "audioReactivity"),
        glow_enabled: values.flag(manifest, "glowEnabled"),
        glow_intensity: values.number(manifest, "glowIntensity"),
        soul_enabled: values.flag(manifest, "soulEnabled"),
        soul_intensity: values.number(manifest, "soulIntensity"),
        soul_active_enabled: values.flag(manifest, "soulActiveEnabled"),
        gradient_enabled: values.flag(manifest, "gradientEnabled"),
        gradient_intensity: values.number(manifest, "gradientIntensity"),
        keyword_coloring_enabled: values.flag(manifest, "keywordColoringEnabled"),
        particle_glow_enabled: values.flag(manifest, "particleGlowEnabled"),
        particle_glow_intensity: values.number(manifest, "particleGlowIntensity"),
        show_particles: values.flag(manifest, "showParticles"),
        mote_circumference: values.number(manifest, "backgroundParticleCircumference").round() as usize,
        mote_radial: values.number(manifest, "backgroundParticleRadial").round() as usize,
        geometry_enabled: values.flag(manifest, "geometryEnabled"),
        geometry_clouds: values.choice(manifest, "geometryMode") != "corridor",
        geometry_strands: values.flag(manifest, "geometryStrands"),
        geometry_blobs: values.flag(manifest, "geometryBlobs"),
        geometry_ribbons: values.flag(manifest, "geometryRibbons"),
        geometry_rings: values.flag(manifest, "geometryRings"),
        particle_density: values.number(manifest, "particleDensity").round() as usize,
        particle_scale: values.number(manifest, "particleScale"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tuning::{Item, Values};

    fn slider(key: &str) -> (f32, f32, f32, f32) {
        manifest()
            .items()
            .find_map(|item| match item {
                Item::Slider { key: item_key, min, max, step, default, .. } if item_key == key => {
                    Some((min, max, step, default))
                }
                _ => None,
            })
            .expect("slider exists")
    }

    fn switch(key: &str) -> bool {
        manifest()
            .items()
            .find_map(|item| match item {
                Item::Switch { key: item_key, default, .. } if item_key == key => Some(default),
                _ => None,
            })
            .expect("switch exists")
    }

    #[test]
    fn particle_glow_and_soul_surface_matches_the_original() {
        assert!(switch("particleGlowEnabled"), "particle glow defaults on");
        assert_eq!(slider("particleGlowIntensity"), (0.1, 1.5, 0.05, 0.65));
        assert!(switch("soulEnabled"), "soul defaults on");
        assert_eq!(slider("soulIntensity"), (0.1, 1.5, 0.05, 1.0));
        assert!(!switch("soulActiveEnabled"), "active-word drift defaults off");
        assert!(switch("keywordColoringEnabled"), "keyword colouring defaults on");
    }

    #[test]
    fn effect_sliders_are_nested_under_their_switches() {
        let manifest = manifest();
        assert!(manifest.hidden_unless.contains(&("particleGlowIntensity", "particleGlowEnabled")));
        assert!(manifest.hidden_unless.contains(&("soulIntensity", "soulEnabled")));
        assert!(manifest.hidden_unless.contains(&("soulActiveEnabled", "soulEnabled")));
        assert!(manifest.indented.contains(&"particleGlowIntensity"));
        assert!(manifest.indented.contains(&"soulIntensity"));
        assert!(manifest.indented.contains(&"soulActiveEnabled"));
    }

    #[test]
    fn defaults_read_exactly_like_default_diorama_tuning() {
        let tuning = read(&Values::default());
        assert_eq!(tuning.camera_speed, 1.0);
        assert_eq!(tuning.motion_amount, 1.0);
        assert_eq!(tuning.audio_reactivity, 1.0);
        assert!(tuning.particle_glow_enabled);
        assert_eq!(tuning.particle_glow_intensity, 0.65);
        assert!(tuning.soul_enabled);
        assert_eq!(tuning.soul_intensity, 1.0);
        assert!(!tuning.soul_active_enabled);
        assert!(!tuning.gradient_enabled);
        assert_eq!(tuning.gradient_intensity, 1.0);
        assert!(tuning.keyword_coloring_enabled);
    }
}
