// The style-specific quick controls the player panel shows under the lyric style row (`entry.tsx`'s
// `renderQuickControls`), read from and written to each style's saved values.

use crate::registry::Style;
use crate::tuning::Values;

/// How a control looks and acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickKind {
    /// A lit icon button that flips one switch.
    Toggle { on: bool },
    /// A chip that cycles a small list and names the value it lands on.
    Cycle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuickControl {
    /// Stable id the panel sends back when it is pressed.
    pub key: &'static str,
    /// The words under or in the control.
    pub label_key: &'static str,
    /// The hover tip's first half.
    pub tip_key: &'static str,
    pub glyph: &'static str,
    pub kind: QuickKind,
}

/// `appear` presets and their labels (`APPEAR_PRESETS`).
const NEBBIA_APPEAR: [(&[&str], &str); 4] = [
    (&["write", "fade"], "options.nebbiaAppearAuto"),
    (&["write"], "options.nebbiaAppearWrite"),
    (&["fade"], "options.nebbiaAppearFade"),
    (&["fade", "breath"], "options.nebbiaAppearBreath"),
];
const NEBBIA_FADE: [(&[&str], &str); 3] = [
    (&["fog"], "options.nebbiaFadeFog"),
    (&["fingers"], "options.nebbiaFadeFingers"),
    (&["fog", "fingers"], "options.nebbiaFadeMix"),
];

/// The controls of one style, in the order the original renders them.
pub fn quick_controls(style: Style, values: &Values) -> Vec<QuickControl> {
    let manifest = style.manifest();
    let toggle = |key: &'static str, label_key: &'static str, glyph: &'static str| QuickControl {
        key,
        label_key,
        tip_key: label_key,
        glyph,
        kind: QuickKind::Toggle { on: values.flag(manifest, key) },
    };
    match style {
        Style::Classic => vec![toggle("enableWordRotation", "options.classicWordRotation", "rotate")],
        Style::Tune => vec![
            QuickControl {
                key: "character",
                label_key: tune_character_label(values.choice(manifest, "character")),
                tip_key: "options.tuneCharacter",
                glyph: "person",
                kind: QuickKind::Cycle,
            },
            QuickControl {
                key: "scene",
                label_key: tune_scene_label(values.choice(manifest, "scene")),
                tip_key: "options.tuneSceneNext",
                glyph: "scene",
                kind: QuickKind::Cycle,
            },
        ],
        Style::Partita => vec![toggle("showGuideLines", "options.partitaGuideLines", "spline")],
        Style::Tilt => {
            let current = values.choice(manifest, "colorScheme");
            let label = manifest
                .items()
                .find_map(|item| match item {
                    crate::tuning::Item::Select { key: "colorScheme", options, .. } => {
                        options.iter().find(|choice| choice.value == current).map(|choice| choice.label_key)
                    }
                    _ => None,
                })
                .unwrap_or("options.tiltColorScheme");
            vec![QuickControl {
                key: "colorScheme",
                label_key: label,
                tip_key: "options.tiltColorScheme",
                glyph: "palette",
                kind: QuickKind::Cycle,
            }]
        }
        Style::Claddagh => vec![toggle("showAxisLine", "options.claddaghShowAxisLine", "separator")],
        Style::Lumiere => vec![
            toggle("overlayFrame", "options.lumiereOverlayFrame", "frame"),
            toggle("hideTrails", "options.lumiereHideTrails", "eye-off"),
        ],
        Style::Monet => {
            let visibility = |key, choice, tip_key, glyph| {
                let value = values.choice(manifest, choice);
                QuickControl {
                    key,
                    label_key: match value {
                        "always" => "options.monetChromeVisibilityAlways",
                        "hidden" => "options.monetChromeVisibilityHidden",
                        _ => "options.monetChromeVisibilityAuto",
                    },
                    tip_key,
                    glyph,
                    kind: QuickKind::Toggle { on: value != "hidden" },
                }
            };
            vec![
                visibility("showDescription", "descriptionVisibility", "options.monetShowDescription", "align-left"),
                visibility(
                    "showPortraitDragHanger",
                    "portraitHangerVisibility",
                    "options.monetPortraitDragHanger",
                    "move",
                ),
                toggle("showAudioVisualization", "options.monetShowAudioVisualization", "audio"),
            ]
        }
        Style::Nebbia => vec![
            QuickControl {
                key: "appear",
                label_key: nebbia_label(&NEBBIA_APPEAR, values, "appear"),
                tip_key: "options.nebbiaAppear",
                glyph: "text",
                kind: QuickKind::Cycle,
            },
            QuickControl {
                key: "fade",
                label_key: nebbia_label(&NEBBIA_FADE, values, "fade"),
                tip_key: "options.nebbiaFade",
                glyph: "fog",
                kind: QuickKind::Cycle,
            },
        ],
        Style::Fume => vec![toggle("hidePrintSymbols", "options.fumeHidePrintSymbols", "eye-off")],
        Style::Pendolo => vec![],
        Style::Sonnet => vec![
            toggle("showOnlyText", "options.sonnetShowOnlyText", "text"),
            toggle("postProcessEnabled", "options.sonnetPostProcessEnabled", "contrast"),
        ],
        Style::Tempera => vec![
            toggle("showBlocks", "options.temperaShowBlocks", "frame"),
            toggle("textInversion", "options.temperaTextInversion", "contrast"),
        ],
        Style::Hanabi => vec![toggle("launches", "options.hanabiLaunches", "sparkle")],
        Style::Diorama => vec![toggle("glowEnabled", "options.dioramaGlow", "sparkles")],
        Style::Machi => [
            ("scene", "options.machiScene", "buildings"),
            ("timeOfDay", "options.machiTimeOfDay", "clock"),
            ("weather", "options.machiWeather", "cloud-rain"),
            ("camera", "options.machiCamera", "camera"),
        ]
        .into_iter()
        .map(|(key, tip, glyph)| QuickControl {
            key,
            label_key: choice_label(manifest, key, values.choice(manifest, key)).unwrap_or(tip),
            tip_key: tip,
            glyph,
            kind: QuickKind::Cycle,
        })
        .collect(),

        Style::Metaphor => vec![
            toggle("flip", "options.metaphorFlip", "contrast"),
            toggle("transitions", "options.metaphorTransitions", "scissors"),
        ],
        Style::Cappella => {
            let current = values.choice(manifest, "avatarSource");
            let label = match current {
                "builtin" => "options.cappellaAvatarSourceBuiltin",
                "color" => "options.cappellaAvatarSourceColor",
                "custom" => "options.cappellaAvatarSourceCustom",
                _ => "options.cappellaAvatarSourceCover",
            };
            vec![
                QuickControl {
                    key: "avatarSource",
                    label_key: label,
                    tip_key: "options.cappellaAvatarSource",
                    glyph: "palette",
                    kind: QuickKind::Cycle,
                },
                toggle("showEmoMessages", "options.cappellaShowEmoMessages", "smile"),
            ]
        }
        Style::Cadenza | Style::Still => Vec::new(),
    }
}

fn tune_character_label(current: &str) -> &'static str {
    match current {
        "chatgpt" => "options.tuneName_chatgpt",
        "claude" => "options.tuneName_claude",
        "deepseek" => "options.tuneName_deepseek",
        "gemini" => "options.tuneName_gemini",
        "folia" => "options.tuneName_folia",
        "kimi" => "options.tuneName_kimi",
        "glm" => "options.tuneName_glm",
        _ => "options.tuneName_original",
    }
}

fn tune_scene_label(current: &str) -> &'static str {
    match current {
        "flight" => "options.tuneScene_flight",
        "hills" => "options.tuneScene_hills",
        "room" => "options.tuneScene_room",
        "snow" => "options.tuneScene_snow",
        _ => "options.tuneScene_auto",
    }
}

fn tune_next_character(current: &str) -> &'static str {
    match current {
        "original" => "chatgpt",
        "chatgpt" => "claude",
        "claude" => "deepseek",
        "deepseek" => "gemini",
        "gemini" => "folia",
        "folia" => "kimi",
        "kimi" => "glm",
        _ => "original",
    }
}

fn tune_next_scene(current: &str) -> &'static str {
    #[cfg(feature = "style-tune")]
    if current == "auto" {
        return match crate::styles::tune::shown_scene::shown_scene().map(|scene| (scene + 1) % 4) {
            Some(0) => "flight",
            Some(1) => "hills",
            Some(2) => "room",
            Some(3) => "snow",
            _ => "flight",
        };
    }
    match current {
        "flight" => "hills",
        "hills" => "room",
        "room" => "snow",
        "snow" => "auto",
        _ => "auto",
    }
}

fn nebbia_label(
    presets: &'static [(&'static [&'static str], &'static str)],
    values: &Values,
    key: &str,
) -> &'static str {
    let manifest = Style::Nebbia.manifest();
    // Each option once, in first-seen order: the presets repeat options, so a flat list would never match one.
    let mut on: Vec<&str> = Vec::new();
    for entry in presets.iter().flat_map(|(entries, _)| entries.iter().copied()) {
        if !on.contains(&entry) && values.member(manifest, key, entry) {
            on.push(entry);
        }
    }
    presets
        .iter()
        .find(|(entries, _)| entries.iter().copied().eq(on.iter().copied()))
        .map_or("options.nebbiaCustom", |(_, label)| *label)
}

fn choice_label(manifest: crate::tuning::Manifest, key: &str, current: &str) -> Option<&'static str> {
    manifest.items().find_map(|item| match item {
        crate::tuning::Item::Select { key: item_key, options, .. } if item_key == key => {
            options.iter().find(|choice| choice.value == current).map(|choice| choice.label_key)
        }
        _ => None,
    })
}

fn cycle_choice(style: Style, values: &mut Values, key: &str) -> bool {
    let manifest = style.manifest();
    let Some(options) = manifest.items().find_map(|item| match item {
        crate::tuning::Item::Select { key: item_key, options, .. } if item_key == key => Some(options),
        _ => None,
    }) else {
        return false;
    };
    let current = values.choice(manifest, key);
    let next = options.iter().position(|choice| choice.value == current).map_or(0, |index| (index + 1) % options.len());
    if let Some(choice) = options.get(next) {
        values.set_choice(manifest, key, choice.value);
    }
    true
}

/// Applies a press to the style's values; returns false where the key is not one of its controls.
pub fn apply_quick(style: Style, values: &mut Values, key: &str) -> bool {
    let manifest = style.manifest();
    match (style, key) {
        (Style::Tune, "character") => {
            let next = tune_next_character(values.choice(manifest, "character"));
            values.set_choice(manifest, "character", next);
            true
        }
        (Style::Tune, "scene") => {
            let next = tune_next_scene(values.choice(manifest, "scene"));
            values.set_choice(manifest, "scene", next);
            true
        }
        (Style::Monet, "showDescription" | "showPortraitDragHanger") => {
            let choice = if key == "showDescription" { "descriptionVisibility" } else { "portraitHangerVisibility" };
            let next = match values.choice(manifest, choice) {
                "auto" => "always",
                "always" => "hidden",
                _ => "auto",
            };
            values.set_choice(manifest, choice, next);
            true
        }
        (Style::Tilt, "colorScheme") => {
            let options: Vec<&str> = manifest
                .items()
                .find_map(|item| match item {
                    crate::tuning::Item::Select { key: "colorScheme", options, .. } => {
                        Some(options.iter().map(|choice| choice.value).collect())
                    }
                    _ => None,
                })
                .unwrap_or_default();
            let current = values.choice(manifest, "colorScheme");
            let next =
                options.iter().position(|option| *option == current).map_or(0, |index| (index + 1) % options.len());
            if let Some(option) = options.get(next) {
                values.set_choice(manifest, "colorScheme", option);
            }
            true
        }
        (Style::Machi, "scene" | "timeOfDay" | "weather" | "camera") => cycle_choice(style, values, key),
        (Style::Nebbia, "appear") => {
            cycle_members(values, &NEBBIA_APPEAR, "appear");
            true
        }
        (Style::Nebbia, "fade") => {
            cycle_members(values, &NEBBIA_FADE, "fade");
            true
        }
        (_, key)
            if matches!(manifest.items().find(|item| item.key() == key), Some(crate::tuning::Item::Switch { .. })) =>
        {
            let on = values.flag(manifest, key);
            values.set_flag(manifest, key, !on);
            true
        }
        _ => false,
    }
}

fn cycle_members(values: &mut Values, presets: &'static [(&'static [&'static str], &'static str)], key: &str) {
    let manifest = Style::Nebbia.manifest();
    // Each option once, in first-seen order: the presets repeat options, so a flat list would never match one.
    let mut on: Vec<&str> = Vec::new();
    for entry in presets.iter().flat_map(|(entries, _)| entries.iter().copied()) {
        if !on.contains(&entry) && values.member(manifest, key, entry) {
            on.push(entry);
        }
    }
    let next = presets
        .iter()
        .position(|(entries, _)| entries.iter().copied().eq(on.iter().copied()))
        .map_or(0, |index| (index + 1) % presets.len());
    values.set_members(manifest, key, presets[next].0);
}
