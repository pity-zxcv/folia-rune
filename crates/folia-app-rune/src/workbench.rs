//! The workbench overlay: rune port of the original visualizer tuning
//! studio (`folia-ui/src/workbench.rs`). Slice scope:
//!
//! - the **Lyrics** tab — per-style tuning rows generated data-driven from
//!   the style's `Manifest` (sliders, switches, selects, members), exactly
//!   the rows the original builds by hand per style;
//! - the **Global** tab's smart-beat block — mode chooser plus the active
//!   style's effect toggles, the same per-style effect table
//!   `folia-ui/src/smart_beat.rs` drives;
//! - write-through persistence: every edit validates through the `Values`
//!   manifest API, mirrors into `visualizer.toml`'s in-memory copy and
//!   commits, matching `hold_tuning`/`store_tuning` semantics.
//!
//! Simplifications flagged for later slices: select rows are chip cycles
//! (rune has no drag-slider widget — toolkit gap), Text/Button/Picture
//! items and the Font/Background/Subtitle tabs are placeholders, and there
//! is no draft/held distinction — edits commit immediately.

use folia_visualizer::Item;
use folia_visualizer::Style;
use rune::{Cx, El, Tx, col, el, row, text};
use rune::{Color, TextStyle};

use crate::state::AppState;

const PANEL_WIDTH: f32 = 340.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkbenchTab {
    Lyrics,
    Background,
    Font,
    Subtitle,
    Global,
}

impl WorkbenchTab {
    pub const ALL: [Self; 5] = [Self::Lyrics, Self::Background, Self::Font, Self::Subtitle, Self::Global];

    pub fn id(self) -> &'static str {
        match self {
            Self::Lyrics => "lyrics",
            Self::Background => "background",
            Self::Font => "font",
            Self::Subtitle => "subtitle",
            Self::Global => "global",
        }
    }

    /// The original's tab label keys (`workbench.rs`).
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Lyrics => "options.previewVisualizerSettings",
            Self::Background => "options.previewBackgroundSettings",
            Self::Font => "options.previewCommonSettings",
            Self::Subtitle => "options.previewSubtitleSettings",
            Self::Global => "options.previewGlobalSettings",
        }
    }
}

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

fn label_style() -> TextStyle {
    TextStyle::new(13.0, 400.0)
}

fn chip(key: String, label: String, selected: bool, f: impl Fn(&mut AppState, &mut Tx) + 'static) -> El {
    // Upstream Chips.tsx active:scale-[0.97] + st-t-fast — shared micro-motion.
    folia_ui_rune::micro_motion::pressable(el().key(key)
        .role("button")
        .h(26.0)
        .px(10.0)
        .center()
        .radius(13.0)
        .fill(if selected { srgba(0x7c5cff, 0.85) } else { srgba(0xffffff, 0.08) })
        .hover_fill(if selected { srgba(0x7c5cff, 1.0) } else { srgba(0xffffff, 0.14) })
        .on_press(f)
        .child(text(label).font(TextStyle::new(11.5, 500.0)).color(srgba(0xffffff, 0.9))))
}

fn row_shell(key: String, label: String, control: El) -> El {
    row().key(key)
        .w_full()
        .h(38.0)
        .items_center()
        .child(text(label).font(label_style()).color(srgba(0xffffff, 0.85)))
        .child(el().grow(1.0))
        .child(control)
}

fn toggle(key: String, on: bool, f: impl Fn(&mut AppState, &mut Tx) + 'static) -> El {
    el().key(key)
        .role("switch")
        .checked(on)
        .w(40.0)
        .h(22.0)
        .radius(11.0)
        .fill(if on { srgba(0x7c5cff, 0.9) } else { srgba(0xffffff, 0.15) })
        .on_press(f)
        .child(
            el().w(16.0)
                .h(16.0)
                .radius(8.0)
                .fill(srgba(0xffffff, 0.95))
                .absolute(if on { 21.0 } else { 3.0 }, 3.0),
        )
}

/// A live-tuning slider row: the workbench's whole point is immediate
/// visual feedback, so both `on_change` and `on_release` write through the
/// manifest-validated path (matching the iced workbench's slider wiring).
fn tuning_slider(key: String, value: f32, step: f32, min: f32, max: f32, style: Style, item_key: &'static str) -> El {
    let label = format!("{value:.2}");
    row().gap(8.0)
        .items_center()
        .child(
            el().w(160.0).h(24.0).child(crate::widgets::slider(
                key,
                min,
                max,
                Some(step),
                value,
                crate::widgets::SliderStyle::default(),
                move |s: &mut AppState, v: f32, _tx: &mut Tx| {
                    s.workbench_set_number(style, item_key, v);
                },
                move |s: &mut AppState, v: f32, _tx: &mut Tx| {
                    s.workbench_set_number(style, item_key, v);
                },
            )),
        )
        .child(text(label).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.9)))
}

/// The per-style effect table from `folia-ui/src/smart_beat.rs`: id, name
/// key, description key. Parts UI is a later slice; the master strength
/// stepper covers the coarse control.
fn smart_beat_effects(style: Style) -> &'static [(&'static str, &'static str)] {
    use folia_store::{
        HANABI_BEAT_BURSTS, HANABI_BEAT_PULSE, MACHI_DRUM_RIPPLE, MACHI_NEON_PULSE, MACHI_SCREEN_FLASH,
        METAPHOR_ANNIHILATION, NEBBIA_AQUA_BEAT, NEBBIA_DRIZZLE_RIDE, PENDOLO_DRUMHEAD, TEMPERA_INK_FLASH, TUNE_ACTOR_BEAT,
    };
    match style {
        Style::Tune => &[(TUNE_ACTOR_BEAT, "options.beatEffect_tuneActorBeat")],
        Style::Metaphor => &[(METAPHOR_ANNIHILATION, "options.beatEffect_metaphorAnnihilation")],
        Style::Pendolo => &[(PENDOLO_DRUMHEAD, "options.beatEffect_pendoloDrumhead")],
        Style::Tempera => &[(TEMPERA_INK_FLASH, "options.beatEffect_temperaInkFlash")],
        Style::Hanabi => &[
            (HANABI_BEAT_BURSTS, "options.beatEffect_hanabiBeatBursts"),
            (HANABI_BEAT_PULSE, "options.beatEffect_hanabiBeatPulse"),
        ],
        Style::Machi => &[
            (MACHI_NEON_PULSE, "options.beatEffect_machiNeonPulse"),
            (MACHI_DRUM_RIPPLE, "options.beatEffect_machiDrumRipple"),
            (MACHI_SCREEN_FLASH, "options.beatEffect_machiScreenFlash"),
        ],
        Style::Nebbia => &[
            (NEBBIA_DRIZZLE_RIDE, "options.beatEffect_nebbiaDrizzleRide"),
            (NEBBIA_AQUA_BEAT, "options.beatEffect_nebbiaAquaBeat"),
        ],
        _ => &[],
    }
}

/// Pendolo's preset row (`PendoloSettingsPanel.tsx`): four quiet buttons —
/// default plus the three view presets — each patching only their own keys,
/// greyed while the tuning already matches. Keys not in a preset keep the
/// listener's values (mirrorLayout survives presets; only the default row
/// restores it).
fn pendolo_presets_row(s: &AppState, style: Style) -> Option<El> {
    if style != Style::Pendolo {
        return None;
    }
    let manifest = style.manifest();
    let tuning = &s.config.tuning;
    // (label_key, patches): number keys upstream sets; bools alongside.
    let presets: [(&str, Vec<(&'static str, f64)>); 4] = [
        ("options.pendoloPresetDefault", vec![
            ("wheelCenterX", 0.0), ("wheelCenterY", 0.5), ("arcRadius", 0.42), ("arcAngleDeg", 100.0),
            ("tickSnappiness", 2.0), ("activeScale", 1.25), ("tiltDeg", 0.0), ("tiltAxisDeg", 0.0),
            ("parallaxDepth", 1.0), ("hubViewHeight", 1.4), ("hubViewBack", 1.2),
        ]),
        ("options.pendoloPreset1", vec![
            ("arcRadius", 0.5), ("wheelCenterX", 0.3), ("tickSnappiness", 1.8),
            ("tiltDeg", 40.0), ("tiltAxisDeg", -10.0), ("parallaxDepth", 2.0),
        ]),
        ("options.pendoloPreset2", vec![
            ("arcRadius", 0.5), ("wheelCenterX", 0.3),
            ("tiltDeg", -53.0), ("tiltAxisDeg", 66.0), ("parallaxDepth", 1.65),
        ]),
        ("options.pendoloPreset3", vec![
            ("hubViewHeight", 1.4), ("hubViewBack", 1.2), ("parallaxDepth", 1.0),
        ]),
    ];
    // Preset 3 also turns hubView on; the default restores the flags too.
    let flag_patches: [Vec<(&'static str, bool)>; 4] = [
        vec![
            ("hubView", false), ("mirrorLayout", false), ("showCenterGradient", true),
            ("showCoverOnWatchFace", false), ("enableLineGlow", false),
        ],
        vec![],
        vec![],
        vec![("hubView", true)],
    ];
    let matches = |numbers: &[(&'static str, f64)], flags: &[(&'static str, bool)]| -> bool {
        numbers.iter().all(|(key, expected)| (tuning.number(manifest, key) as f64 - expected).abs() < 1e-6)
            && flags.iter().all(|(key, expected)| tuning.flag(manifest, key) == *expected)
    };
    let mut chips = row().gap(4.0).items_center();
    for (index, (label_key, numbers)) in presets.iter().enumerate() {
        let flags = flag_patches[index].clone();
        let matches_now = matches(numbers, &flags);
        let numbers = numbers.clone();
        chips = chips.child(chip(
            format!("wb_preset_{index}"),
            s.i18n.t(label_key).to_owned(),
            matches_now,
            move |s: &mut AppState, _tx: &mut Tx| {
                for (key, value) in &numbers {
                    s.workbench_set_number(style, key, *value as f32);
                }
                for (key, on) in &flags {
                    s.workbench_set_flag(style, key, *on);
                }
            },
        ));
    }
    Some(row_shell(
        "wb_pendolo_presets".to_string(),
        s.i18n.t("options.pendoloSettings").to_owned(),
        chips,
    ))
}

fn toggle_disabled(key: String, on: bool, disabled: bool, f: impl Fn(&mut AppState, &mut Tx) + 'static) -> El {
    let base = el()
        .key(key)
        .w(40.0)
        .h(22.0)
        .radius(11.0)
        .fill(if disabled {
            srgba(0xffffff, 0.07)
        } else if on {
            srgba(0x7c5cff, 0.9)
        } else {
            srgba(0xffffff, 0.15)
        })
        .child(
            el().w(16.0)
                .h(16.0)
                .radius(8.0)
                .fill(if disabled { srgba(0xffffff, 0.35) } else { srgba(0xffffff, 0.95) })
                .absolute(if on { 21.0 } else { 3.0 }, 3.0),
        );
    if disabled { base } else { base.on_press(f) }
}

/// Tempera image-layer pool widget (`TemperaImageLayerControls.tsx`).
fn tempera_image_layers_section(s: &AppState, tuning: &folia_visualizer::Values) -> El {
    use folia_visualizer::styles::tempera::layer_images::{MAX_LAYER_IMAGES, layer_images_from_toml};
    let pool = layer_images_from_toml(tuning.opaque("layerImages"));
    let mut header = row()
        .key("wb_tempera_layers_hdr")
        .w_full()
        .items_center()
        .gap(6.0)
        .child(
            text(format!("{} ({}/{})", s.i18n.t("options.temperaImageSection"), pool.len(), MAX_LAYER_IMAGES))
                .font(TextStyle::new(12.0, 600.0))
                .color(srgba(0xffffff, 0.85)),
        )
        .child(el().grow(1.0));
    if pool.len() < MAX_LAYER_IMAGES {
        header = header.child(chip(
            "wb_tempera_add_img".into(),
            "+ Image".into(),
            false,
            |s: &mut AppState, _tx: &mut Tx| s.workbench_add_tempera_layer_images(),
        ));
    }
    if !pool.is_empty() {
        header = header.child(chip(
            "wb_tempera_clear_img".into(),
            "Clear".into(),
            false,
            |s: &mut AppState, _tx: &mut Tx| s.workbench_clear_tempera_layer_images(),
        ));
    }
    let mut box_col = col()
        .key("wb_tempera_layers")
        .w_full()
        .padding(8.0)
        .gap(4.0)
        .radius(8.0)
        .fill(srgba(0xffffff, 0.04))
        .child(header);
    for (idx, img) in pool.iter().enumerate() {
        box_col = box_col.child(
            row()
                .key(format!("wb_tempera_img_{idx}"))
                .w_full()
                .h(26.0)
                .items_center()
                .gap(6.0)
                .child(
                    text(img.name.clone())
                        .font(TextStyle::new(11.5, 400.0))
                        .color(srgba(0xffffff, 0.8)),
                )
                .child(el().grow(1.0))
                .child(
                    el().key(format!("wb_tempera_rm_{idx}"))
                        .px(6.0)
                        .h(20.0)
                        .center()
                        .radius(4.0)
                        .fill(srgba(0xffffff, 0.08))
                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                            s.workbench_remove_tempera_layer_image(idx);
                        })
                        .child(text("×").font(TextStyle::new(11.0, 600.0)).color(srgba(0xffffff, 0.8))),
                ),
        );
    }
    box_col
}

/// Cappella custom emoji / avatar 5-slot pack widget (`CappellaSettingsPanel`).
fn cappella_custom_packs_section(_s: &AppState, tuning: &folia_visualizer::Values) -> El {
    let render_pack = |key: &'static str, title: &'static str, round: bool| {
        let paths: Vec<String> = match tuning.opaque(key) {
            Some(toml::Value::Array(items)) => items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect(),
            _ => Vec::new(),
        };
        let slot_count = paths.len().max(5);
        let mut slots = row().key(format!("wb_cap_slots_{key}")).gap(4.0).items_center();
        for idx in 0..slot_count.min(10) {
            let label = paths
                .get(idx)
                .and_then(|p| std::path::Path::new(p).file_name())
                .map(|n| n.to_string_lossy().chars().take(4).collect::<String>())
                .unwrap_or_else(|| (idx + 1).to_string());
            let filled = idx < paths.len();
            slots = slots.child(
                el().key(format!("wb_cap_slot_{key}_{idx}"))
                    .w(28.0)
                    .h(28.0)
                    .center()
                    .radius(if round { 14.0 } else { 6.0 })
                    .fill(if filled { srgba(0x7c5cff, 0.35) } else { srgba(0xffffff, 0.06) })
                    .child(text(label).font(TextStyle::new(10.0, 500.0)).color(srgba(0xffffff, 0.85))),
            );
        }
        let mut hdr = row()
            .w_full()
            .items_center()
            .gap(6.0)
            .child(text(format!("{title} ({})", paths.len())).font(TextStyle::new(12.0, 600.0)).color(srgba(0xffffff, 0.85)))
            .child(el().grow(1.0))
            .child(chip(
                format!("wb_cap_imp_{key}"),
                "Import".into(),
                false,
                move |s: &mut AppState, _tx: &mut Tx| s.workbench_import_cappella_pack(key),
            ));
        if !paths.is_empty() {
            hdr = hdr.child(chip(
                format!("wb_cap_clr_{key}"),
                "Clear".into(),
                false,
                move |s: &mut AppState, _tx: &mut Tx| s.workbench_clear_cappella_pack(key),
            ));
        }
        col().key(format!("wb_cap_pack_{key}"))
            .w_full()
            .padding(8.0)
            .gap(6.0)
            .radius(8.0)
            .fill(srgba(0xffffff, 0.04))
            .child(hdr)
            .child(slots)
    };
    col().key("wb_cappella_packs")
        .w_full()
        .gap(6.0)
        .child(render_pack("cappellaCustomEmojiPack", "Custom Emoji Pack", false))
        .child(render_pack("cappellaCustomAvatarPack", "Custom Avatar Pack", true))
}

fn lyrics_tab(s: &AppState) -> El {
    let style = s.config.style;
    let manifest = style.manifest();
    let tuning = &s.config.tuning;
    let mut page = col().key("workbench_page_lyrics").w_full().padding(16.0).gap(4.0);

    if let Some(presets) = pendolo_presets_row(s, style) {
        page = page.child(presets);
    }
    if style == Style::Tempera {
        page = page.child(tempera_image_layers_section(s, tuning));
    }
    if style == Style::Cappella {
        page = page.child(cappella_custom_packs_section(s, tuning));
    }

    // Upstream PendoloSettingsPanel conditional rows: the hub-view toggle
    // swaps the tilt sliders for the camera height/back pair, and the
    // mirrored layout flips the wheelCenterX label.
    let pendolo_mirror = style == folia_visualizer::Style::Pendolo && tuning.flag(manifest, "mirrorLayout");

    // Upstream NebbiaSettingsPanel conditional labels & disabled guards:
    // aquarium swaps scenery/rain label families; backdrop disables all scenery
    // switches except spot; rain is disabled on backdrop or when night/snow/no-spot;
    // appear/fade/layouts refuse to turn off the last remaining enabled item.
    let is_nebbia = style == Style::Nebbia;
    let nebbia_aquarium = is_nebbia && tuning.choice(manifest, "behind") == "aquarium";
    let nebbia_backdrop = is_nebbia && tuning.choice(manifest, "behind") == "backdrop";
    let nebbia_rain_disabled = is_nebbia
        && (nebbia_backdrop
            || (!nebbia_aquarium
                && (tuning.choice(manifest, "glass") == "snow"
                    || !tuning.member(manifest, "scenery", "spot")
                    || tuning.number(manifest, "spot") <= 0.0)));
    let nebbia_group_on_count = |group_key: &str| -> usize {
        manifest
            .items()
            .filter(|it| matches!(it, Item::Member { key, .. } if *key == group_key))
            .filter(|it| match it {
                Item::Member { key, option, .. } => tuning.member(manifest, key, option),
                _ => false,
            })
            .count()
    };

    // Row visibility is manifest-driven (hidden_when/hidden_unless/
    // hidden_choices/concealed), declared per style from the upstream
    // hand-written panels.
    for item in manifest.items() {
        match item {
            Item::Slider { key, label_key, min, max, step, .. } => {
                if manifest.hidden(tuning, key) {
                    continue;
                }
                let value = tuning.number(manifest, key);
                let label = if pendolo_mirror && key == "wheelCenterX" {
                    s.i18n.t("options.pendoloWheelCenterXMirrored").to_owned()
                } else {
                    s.i18n.t(label_key).to_owned()
                };
                page = page.child(row_shell(
                    format!("wb_row_{key}"),
                    label,
                    tuning_slider(format!("wb_slider_{key}"), value, step, min, max, style, key),
                ));
            }
            Item::Switch { key, label_key, .. } => {
                if manifest.hidden(tuning, key) {
                    continue;
                }
                // Upstream FumeSettingsPanel: "the switch shows the shapes;
                // the stored value says whether they are off" — the only
                // inverted-display switch across the panels.
                let inverted = key == "disableGeometricBackground";
                let on = tuning.flag(manifest, key) != inverted;
                let label = s.i18n.t(label_key).to_owned();
                page = page.child(row_shell(
                    format!("wb_switch_{key}"),
                    label,
                    toggle(format!("wb_switch_{key}"), on, move |s: &mut AppState, _tx: &mut Tx| {
                        // `on` is display-side; store the raw value.
                        s.workbench_set_flag(style, key, if inverted { on } else { !on });
                    }),
                ));
            }
            Item::Select { key, label_key, options, .. } => {
                if manifest.hidden(tuning, key) {
                    continue;
                }
                let current = tuning.choice(manifest, key);
                let is_nebbia_rain = is_nebbia && key == "rain";
                let label = if is_nebbia_rain && nebbia_aquarium {
                    s.i18n.t("options.nebbiaAquaRain").to_owned()
                } else {
                    s.i18n.t(label_key).to_owned()
                };
                let disabled = is_nebbia_rain && nebbia_rain_disabled;
                let mut chips = row().gap(4.0);
                for option in options {
                    let value = option.value;
                    let opt_label = if is_nebbia_rain && nebbia_aquarium {
                        s.i18n.t(&format!("options.nebbiaAquaRain_{value}")).to_owned()
                    } else {
                        s.i18n.t(option.label_key).to_owned()
                    };
                    if disabled {
                        chips = chips.child(
                            el().key(format!("wb_select_{key}_{value}"))
                                .h(26.0)
                                .px(10.0)
                                .center()
                                .radius(13.0)
                                .fill(srgba(0xffffff, 0.04))
                                .child(text(opt_label).font(TextStyle::new(11.5, 500.0)).color(srgba(0xffffff, 0.35))),
                        );
                    } else {
                        chips = chips.child(chip(
                            format!("wb_select_{key}_{value}"),
                            opt_label,
                            current == value,
                            move |s: &mut AppState, _tx: &mut Tx| {
                                s.workbench_set_choice(style, key, value);
                            },
                        ));
                    }
                }
                page = page.child(row_shell(format!("wb_select_{key}"), label, chips));
            }
            Item::Member { key, option, label_key, .. } => {
                if manifest.hidden(tuning, key) {
                    continue;
                }
                let on = tuning.member(manifest, key, option);
                let label = if is_nebbia && key == "scenery" && nebbia_aquarium {
                    s.i18n.t(&format!("options.nebbiaAquaScenery_{option}")).to_owned()
                } else {
                    s.i18n.t(label_key).to_owned()
                };
                let disabled = if is_nebbia && key == "scenery" {
                    nebbia_backdrop && option != "spot"
                } else if is_nebbia && matches!(key, "appear" | "fade" | "layouts") {
                    on && nebbia_group_on_count(key) <= 1
                } else {
                    false
                };
                page = page.child(row_shell(
                    format!("wb_member_{key}_{option}"),
                    label,
                    toggle_disabled(format!("wb_member_{key}_{option}"), on, disabled, move |s: &mut AppState, _tx: &mut Tx| {
                        s.workbench_toggle_member(style, key, option, !on);
                    }),
                ));
            }
            Item::Text { key, label_key, max_length, .. } => {
                if manifest.hidden(tuning, key) {
                    continue;
                }
                let map_key = format!("{}:{key}", style.id());
                let Some(edit_state) = s.workbench_text_edits.get(&map_key) else { continue };
                let label = s.i18n.t(label_key).to_owned();
                let input = rune::text_input(edit_state, TextStyle::new(12.5, 400.0))
                    .key(format!("wb_text_{key}"))
                    .single_line()
                    .w(180.0)
                    .padding(5.0)
                    .radius(6.0)
                    .fill(srgba(0xffffff, 0.07))
                    .color(srgba(0xffffff, 0.92))
                    .on_edit(move |s: &mut AppState| {
                        s.workbench_text_edits.entry(map_key.clone()).or_insert_with(|| rune::TextEdit::new(String::new()));
                        s.workbench_text_edits.get_mut(&map_key).unwrap()
                    })
                    .on_input_change(move |s: &mut AppState, _tx: &mut Tx| {
                        let text_value = s.workbench_text_edits.get(&format!("{}:{key}", style.id())).map(|e| e.text.clone()).unwrap_or_default();
                        let trimmed: String = text_value.chars().take(max_length).collect();
                        s.workbench_set_text(style, key, &trimmed);
                    });
                page = page.child(row_shell(format!("wb_textrow_{key}"), label, input));
            }
            Item::Button { key, label_key, path_key } => {
                if manifest.hidden(tuning, key) {
                    continue;
                }
                let label = s.i18n.t(label_key).to_owned();
                // Upstream: the button shows the saved path's file name as its hint.
                let hint = path_key.map(|pk| {
                    let stored = tuning.text(pk);
                    std::path::Path::new(stored)
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_default()
                });
                let button_label = match hint.as_deref() {
                    Some(name) if !name.is_empty() => format!("{label} — {name}"),
                    _ => label,
                };
                let button = folia_ui_rune::micro_motion::pressable(el().key(format!("wb_button_{key}"))
                    .h(26.0)
                    .px(10.0)
                    .center()
                    .radius(13.0)
                    .fill(srgba(0xffffff, 0.08))
                    .hover_fill(srgba(0xffffff, 0.14))
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        if key == "uploadPortrait" {
                            s.workbench_pick_portrait_image(style);
                        } else if key == "clearPortrait" {
                            s.workbench_clear_portrait(style);
                        }
                    })
                    .child(text(button_label).font(TextStyle::new(11.5, 500.0)).color(srgba(0xffffff, 0.9))));
                page = page.child(row_shell(format!("wb_buttonrow_{key}"), String::new(), button));
            }
            Item::Picture { key, label_key, options, .. } => {
                if manifest.hidden(tuning, key) {
                    continue;
                }
                // The picture painting is a documented approximation: labelled
                // chips carry the same choices until rune can host the
                // `Frame`-painting previews inside an element.
                let current = tuning.choice(manifest, key);
                let label = s.i18n.t(label_key).to_owned();
                let mut chips = row().gap(4.0);
                for option in options {
                    let value = option.value;
                    chips = chips.child(chip(
                        format!("wb_picture_{key}_{value}"),
                        s.i18n.t(option.label_key).to_owned(),
                        current == value,
                        move |s: &mut AppState, _tx: &mut Tx| {
                            s.workbench_set_choice(style, key, value);
                        },
                    ));
                }
                page = page.child(row_shell(format!("wb_picture_{key}"), label, chips));
            }
            _ => {}
        }
    }
    page
}

/// A simple slider row used outside the manifest-driven lyrics tab (subtitle/font rows).
fn plain_slider(key: String, value: f32, step: f32, min: f32, max: f32, write: impl Fn(&mut AppState, f32) + 'static + Copy) -> El {
    let label = format!("{:.0}%", value * 100.0);
    row().gap(8.0)
        .items_center()
        .child(
            el().w(140.0).h(24.0).child(crate::widgets::slider(
                key,
                min,
                max,
                Some(step),
                value,
                crate::widgets::SliderStyle::default(),
                move |s: &mut AppState, v: f32, _tx: &mut Tx| write(s, v),
                move |s: &mut AppState, v: f32, _tx: &mut Tx| write(s, v),
            )),
        )
        .child(text(label).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.9)))
}

fn select_chips(s: &AppState, key_prefix: String, options: &[(&'static str, &'static str)], current: &str, write: impl Fn(&mut AppState, &'static str) + 'static + Copy) -> El {
    let mut chips = row().gap(4.0);
    for (value, label_key) in options {
        let value = *value;
        chips = chips.child(chip(
            format!("{key_prefix}_{value}"),
            s.i18n.t(label_key).to_owned(),
            current == value,
            move |s: &mut AppState, _tx: &mut Tx| write(s, value),
        ));
    }
    chips
}

/// The subtitle tab, row for row the original's (`VisPlaygroundSettingsPanel.tsx` subtitle section).
fn subtitle_tab(s: &AppState) -> El {
    use folia_store::{RowSource, SubtitleLayout};

    let subtitle = &s.settings.appearance.subtitle;
    let mut page = col().key("workbench_page_subtitle").w_full().padding(16.0).gap(4.0);

    // hidePlayerTranslationSubtitle
    let hide = subtitle.hide_translation;
    page = page.child(row_shell(
        "wb_sub_hide".into(),
        s.i18n.t("options.hidePlayerTranslationSubtitle").to_owned(),
        toggle("wb_sub_hide".into(), hide, move |s: &mut AppState, _tx: &mut Tx| {
            s.set_subtitle_hide_translation(!hide);
        }),
    ));

    // Rows count + per-row source, exactly `SubtitleOverlayRowsSetting`.
    let layout = subtitle.layout.clone();
    let count = layout.count() as u8;
    page = page.child(row_shell(
        "wb_sub_rows".into(),
        s.i18n.t("options.subtitleOverlayRows").to_owned(),
        {
            let mut chips = row().gap(4.0);
            for (n, key) in [(1u8, "options.subtitleOverlayRowsOne"), (2, "options.subtitleOverlayRowsTwo"), (3, "options.subtitleOverlayRowsThree")] {
                let layout = layout.clone();
                chips = chips.child(chip(
                    format!("wb_sub_rows_{n}"),
                    s.i18n.t(key).to_owned(),
                    count == n,
                    move |s: &mut AppState, _tx: &mut Tx| {
                        let next = layout.with_count(n);
                        s.set_subtitle_layout(next);
                    },
                ));
            }
            chips
        },
    ));

    let rows = layout.rows();
    let single_options: [(RowSource, &str); 3] = [
        (RowSource::Current, "options.subtitleOverlaySourceCurrent"),
        (RowSource::Translation, "options.subtitleContentTranslation"),
        (RowSource::Romanization, "options.subtitleContentRomanization"),
    ];
    let follow_options: [(RowSource, &str); 3] = [
        (RowSource::Next, "options.subtitleOverlaySourceNext"),
        (RowSource::Translation, "options.subtitleContentTranslation"),
        (RowSource::Romanization, "options.subtitleContentRomanization"),
    ];
    let row_label_keys = ["options.subtitleOverlayRow1", "options.subtitleOverlayRow2", "options.subtitleOverlayRow3"];
    for index in 0..rows.len() {
        let options = if index == 0 { &single_options } else { &follow_options };
        let current = rows[index];
        let layout_for_row = layout.clone();
        let mut chips = row().gap(4.0);
        for (source, label_key) in options {
            let source = *source;
            let layout = layout_for_row.clone();
            chips = chips.child(chip(
                format!("wb_sub_row{index}_{}", source_id(source)),
                s.i18n.t(label_key).to_owned(),
                current == source,
                move |s: &mut AppState, _tx: &mut Tx| {
                    let next = layout.with_row(index, source);
                    s.set_subtitle_layout(next);
                },
            ));
        }
        page = page.child(row_shell(
            format!("wb_sub_row{index}"),
            s.i18n.t(row_label_keys[index]).to_owned(),
            chips,
        ));
    }

    // The upcoming-preview fallback toggle shows only when the first row is not the current line.
    if rows.first() != Some(&RowSource::Current) {
        let previews = layout.previews_upcoming();
        let layout_for_toggle = layout.clone();
        page = page.child(row_shell(
            "wb_sub_preview".into(),
            s.i18n.t("options.subtitleOverlayUpcomingFallback").to_owned(),
            toggle("wb_sub_preview".into(), previews, move |s: &mut AppState, _tx: &mut Tx| {
                let next = layout_for_toggle.with_upcoming_preview(!previews);
                s.set_subtitle_layout(next);
            }),
        ));
    }

    // Content mode select.
    use folia_core::SubtitleContentMode as Mode;
    let mode_value = match subtitle.content_mode {
        Mode::Translation => "translation",
        Mode::Romanization => "romanization",
        Mode::Both => "both",
        Mode::None => "none",
    };
    page = page.child(row_shell(
        "wb_sub_mode".into(),
        s.i18n.t("options.subtitleContentMode").to_owned(),
        select_chips(
            s,
            "wb_sub_mode".into(),
            &[
                ("translation", "options.subtitleContentTranslation"),
                ("romanization", "options.subtitleContentRomanization"),
                ("both", "options.subtitleContentBoth"),
                ("none", "options.subtitleContentNone"),
            ],
            mode_value,
            |s: &mut AppState, value| {
                let mode = match value {
                    "romanization" => Mode::Romanization,
                    "both" => Mode::Both,
                    "none" => Mode::None,
                    _ => Mode::Translation,
                };
                s.set_subtitle_content_mode(mode);
            },
        ),
    ));

    // Opacity slider.
    let opacity = subtitle.opacity;
    page = page.child(row_shell(
        "wb_sub_opacity".into(),
        s.i18n.t("options.subtitleOverlayOpacity").to_owned(),
        plain_slider("wb_sub_opacity_slider".into(), opacity, 0.05, 0.2, 1.0, |s, v| s.set_subtitle_opacity(v)),
    ));

    // Background + upcoming blur toggles.
    let background = subtitle.background;
    page = page.child(row_shell(
        "wb_sub_background".into(),
        s.i18n.t("options.subtitleOverlayBackground").to_owned(),
        toggle("wb_sub_background".into(), background, move |s: &mut AppState, _tx: &mut Tx| {
            s.set_subtitle_background(!background);
        }),
    ));
    let blur = subtitle.upcoming_blur;
    page = page.child(row_shell(
        "wb_sub_blur".into(),
        s.i18n.t("options.subtitleUpcomingLyricsBlur").to_owned(),
        toggle("wb_sub_blur".into(), blur, move |s: &mut AppState, _tx: &mut Tx| {
            s.set_subtitle_upcoming_blur(!blur);
        }),
    ));

    // Harmony group.
    let harmony = subtitle.show_harmony;
    page = page.child(row_shell(
        "wb_sub_harmony".into(),
        s.i18n.t("options.showHarmonySubtitle").to_owned(),
        toggle("wb_sub_harmony".into(), harmony, move |s: &mut AppState, _tx: &mut Tx| {
            s.set_subtitle_show_harmony(!harmony);
        }),
    ));
    if harmony {
        let harmony_bg = subtitle.harmony_background;
        page = page.child(row_shell(
            "wb_sub_harmony_bg".into(),
            s.i18n.t("options.harmonySubtitleBackground").to_owned(),
            toggle("wb_sub_harmony_bg".into(), harmony_bg, move |s: &mut AppState, _tx: &mut Tx| {
                s.set_subtitle_harmony_background(!harmony_bg);
            }),
        ));
    }

    // Subtitle font group: inherits toggle; when off, the own style tiles + weight; scale always.
    let inherits = subtitle.font_inherits_lyrics;
    page = page.child(row_shell(
        "wb_sub_inherits".into(),
        s.i18n.t("options.subtitleFontInheritsLyrics").to_owned(),
        toggle("wb_sub_inherits".into(), inherits, move |s: &mut AppState, _tx: &mut Tx| {
            s.set_subtitle_font_inherits(!inherits);
        }),
    ));
    if !inherits {
        use folia_store::FontStyle;
        let current_style = if subtitle.font.family.is_some() { "custom" } else { font_style_id(subtitle.font.style) };
        page = page.child(row_shell(
            "wb_sub_fontfamily".into(),
            s.i18n.t("options.subtitleFontFamily").to_owned(),
            select_chips(
                s,
                "wb_sub_font".into(),
                &[
                    ("sans", "options.fontStyleSans"),
                    ("serif", "options.fontStyleSerif"),
                    ("mono", "options.fontStyleMono"),
                ],
                current_style,
                |s: &mut AppState, value| {
                    let style = match value {
                        "serif" => FontStyle::Serif,
                        "mono" => FontStyle::Mono,
                        _ => FontStyle::Sans,
                    };
                    s.set_subtitle_font_style(style);
                },
            ),
        ));
        let weight_auto = subtitle.font.weight.is_none();
        page = page.child(row_shell(
            "wb_sub_weightauto".into(),
            s.i18n.t("options.fontWeightAuto").to_owned(),
            toggle("wb_sub_weightauto".into(), weight_auto, move |s: &mut AppState, _tx: &mut Tx| {
                s.set_subtitle_font_weight(if weight_auto { Some(400) } else { None });
            }),
        ));
        if let Some(weight) = subtitle.font.weight {
            page = page.child(row_shell(
                "wb_sub_weight".into(),
                s.i18n.t("options.subtitleFontWeight").to_owned(),
                plain_slider("wb_sub_weight_slider".into(), weight as f32 / 900.0, 10.0 / 900.0, 100.0 / 900.0, 1.0, move |s, v| {
                    s.set_subtitle_font_weight(Some((v * 900.0).round().clamp(100.0, 900.0) as u16));
                }),
            ));
        }
    }
    let scale = subtitle.font_scale;
    page = page.child(row_shell(
        "wb_sub_fontscale".into(),
        s.i18n.t("options.subtitleFontScale").to_owned(),
        plain_slider("wb_sub_fontscale_slider".into(), scale, 0.05, 0.85, 1.4, |s, v| s.set_subtitle_font_scale(v)),
    ));

    page
}

fn source_id(source: folia_store::RowSource) -> &'static str {
    use folia_store::RowSource;
    match source {
        RowSource::Current => "current",
        RowSource::Next => "next",
        RowSource::Translation => "translation",
        RowSource::Romanization => "romanization",
    }
}

fn font_style_id(style: folia_store::FontStyle) -> &'static str {
    use folia_store::FontStyle;
    match style {
        FontStyle::Sans => "sans",
        FontStyle::Serif => "serif",
        FontStyle::Mono => "mono",
        FontStyle::Custom => "custom",
    }
}

/// The common (font) tab, row for row the original's common section.
fn font_tab(s: &AppState) -> El {
    use folia_store::FontStyle;

    let appearance = &s.settings.appearance;
    let mut page = col().key("workbench_page_font").w_full().padding(16.0).gap(4.0);

    // Font family tiles (the system-font picker is a later slice; custom shows when already set).
    let current_style = if appearance.lyrics_font.family.is_some() { "custom" } else { font_style_id(appearance.lyrics_font.style) };
    page = page.child(row_shell(
        "wb_font_family".into(),
        s.i18n.t("options.fontFamily").to_owned(),
        select_chips(
            s,
            "wb_font".into(),
            &[
                ("sans", "options.fontStyleSans"),
                ("serif", "options.fontStyleSerif"),
                ("mono", "options.fontStyleMono"),
            ],
            current_style,
            |s: &mut AppState, value| {
                let style = match value {
                    "serif" => FontStyle::Serif,
                    "mono" => FontStyle::Mono,
                    _ => FontStyle::Sans,
                };
                s.set_lyrics_font_style(style);
            },
        ),
    ));

    // Font size slider (upstream 0.85..=1.4 step 0.05, percent format).
    let scale = appearance.lyrics_font_scale;
    page = page.child(row_shell(
        "wb_font_size".into(),
        s.i18n.t("options.fontSize").to_owned(),
        plain_slider("wb_font_size_slider".into(), scale, 0.05, 0.85, 1.4, |s, v| s.set_lyrics_font_scale(v)),
    ));

    // Weight auto + manual slider.
    let weight_auto = appearance.lyrics_font.weight.is_none();
    page = page.child(row_shell(
        "wb_font_weightauto".into(),
        s.i18n.t("options.fontWeightAuto").to_owned(),
        toggle("wb_font_weightauto".into(), weight_auto, move |s: &mut AppState, _tx: &mut Tx| {
            s.set_lyrics_font_weight(if weight_auto { Some(400) } else { None });
        }),
    ));
    if let Some(weight) = appearance.lyrics_font.weight {
        page = page.child(row_shell(
            "wb_font_weight".into(),
            s.i18n.t("options.fontWeight").to_owned(),
            plain_slider("wb_font_weight_slider".into(), weight as f32 / 900.0, 10.0 / 900.0, 100.0 / 900.0, 1.0, move |s, v| {
                s.set_lyrics_font_weight(Some((v * 900.0).round().clamp(100.0, 900.0) as u16));
            }),
        ));
    }

    // Visualizer opacity.
    let opacity = appearance.visualizer_opacity;
    page = page.child(row_shell(
        "wb_vis_opacity".into(),
        s.i18n.t("options.visualizerOpacity").to_owned(),
        plain_slider("wb_vis_opacity_slider".into(), opacity, 0.05, 0.2, 1.0, |s, v| s.set_visualizer_opacity(v)),
    ));

    page
}

fn global_tab(s: &AppState) -> El {
    use crate::settings::SmartBeatChange;
    use folia_store::SmartBeatMode;

    let settings = s.settings.smart_beat().clone();
    let mut page = col().key("workbench_page_global").w_full().padding(16.0).gap(4.0);

    // Mode chooser: the original's three-way (`smartBeatMode`).
    let mode_row = {
        let mut chips = row().gap(4.0);
        for (mode, key) in [
            (SmartBeatMode::Off, "options.smartBeatOff"),
            (SmartBeatMode::Cached, "options.smartBeatCached"),
            (SmartBeatMode::On, "options.smartBeatOn"),
        ] {
            chips = chips.child(chip(
                format!("wb_smartbeat_mode_{key}"),
                s.i18n.t(key).to_owned(),
                settings.mode == mode,
                move |s: &mut AppState, _tx: &mut Tx| s.change_smart_beat(SmartBeatChange::Mode(mode)),
            ));
        }
        row_shell("wb_smartbeat_mode".into(), s.i18n.t("options.smartBeatMode").to_owned(), chips)
    };
    page = page.child(mode_row);

    // The active style's effects, exactly as the original scopes them.
    for (id, name_key) in smart_beat_effects(s.config.style) {
        let on = settings.effect(id).on;
        let label = s.i18n.t(name_key).to_owned();
        page = page.child(row_shell(
            format!("wb_smartbeat_{id}"),
            label,
            toggle(format!("wb_smartbeat_{id}"), on, move |s: &mut AppState, _tx: &mut Tx| {
                s.change_smart_beat(SmartBeatChange::Enabled(id, !on));
            }),
        ));
    }
    page
}

/// The workbench overlay layer, docked right like the original studio.
pub fn workbench_overlay(s: &AppState, _cx: &mut Cx<AppState>) -> Option<El> {
    let tab = s.workbench_open?;

    let mut tabs = row().gap(4.0).px(12.0).pt(10.0);
    for t in WorkbenchTab::ALL {
        tabs = tabs.child(chip(
            format!("workbench_tab_{}", t.id()),
            s.i18n.t(t.label_key()).to_owned(),
            t == tab,
            move |s: &mut AppState, _tx: &mut Tx| s.select_workbench_tab(t),
        ));
    }

    let page = match tab {
        WorkbenchTab::Lyrics => lyrics_tab(s),
        WorkbenchTab::Global => global_tab(s),
        WorkbenchTab::Subtitle => subtitle_tab(s),
        WorkbenchTab::Font => font_tab(s),
        other => col().key(format!("workbench_page_{}", other.id())).w_full().padding(16.0).child(
            text("not yet ported").font(label_style()).color(srgba(0xffffff, 0.5)),
        ),
    };

    Some(
        el().key("workbench_overlay")
            // Docked to the right edge; pinning both vertical edges makes the
            // panel exactly the height below the titlebar.
            .pin(None, Some(crate::view::TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
            .w(PANEL_WIDTH)
            .fill(srgba(0x101016, 0.96))
            .border(1.0, srgba(0xffffff, 0.08))
            .on_press(|_s: &mut AppState, _tx: &mut Tx| {})
            .child(col().w_full().child(tabs).child(page)),
    )
}

/// The tuning affordance. Placeholder placement next to the settings gear
/// until the player chrome exists.
pub fn workbench_gear() -> El {
    el().key("workbench_gear")
        .role("button")
        .label("Open visualizer tuning")
        .w(46.0)
        .h(crate::view::TITLEBAR_HEIGHT)
        .center()
        // Right of the settings gear, still clear of the caption buttons.
        .pin(None, Some(0.0), Some(184.0), None)
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            if s.workbench_open.is_some() {
                s.close_workbench();
            } else {
                s.open_workbench();
            }
        })
        .child(text("tune").font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.7)))
}
