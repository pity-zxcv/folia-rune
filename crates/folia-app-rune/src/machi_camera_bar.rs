//! Machi's viewfinder bar — upstream MachiCameraBar.tsx (276 lines) ported.
//!
//! The photo-mode overlay over the player page while the machi style draws:
//! the viewfinder frame (corner brackets, rule-of-thirds lines, the centre
//! crosshair the "focus: centre" mode aims at) and a dark-glass bar at the
//! subtitle line with three tabs — view (the five custom-composition
//! sliders), lens (aperture/focus/depth of field), motion (camera drift).
//! Slider drags preview live and persist on release (upstream's
//! window-level pointerup commit); choices, toggles and resets persist at
//! once. Colours are fixed light-on-dark-glass — they do not follow the
//! theme's daylight mode, exactly like the original's hardcoded tokens.

use rune::{col, el, row, text, Color, El, TextStyle, Tx};

use crate::state::{AppState, MachiCameraBarTab, MachiViewComponent};

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

/// Light text on the dark glass — upstream hardcodes `--text-primary:
/// #f4f4f5` and the secondary/tertiary tokens of the dark kit.
fn t1() -> Color {
    srgba(0xf4f4f5, 1.0)
}
fn t2() -> Color {
    srgba(0xf4f4f5, 0.62)
}

/// The viewfinder frame (upstream `Viewfinder`): four corner brackets 28px
/// in white/70 at 24px insets, the rule-of-thirds lines in white/15, and the
/// centre crosshair — a 24px ring in white/60 with 12px hairs in white/80.
fn viewfinder() -> El {
    let line_v = |left: f32| {
        el().key(format!("vf_third_v{left}"))
            .absolute(left, 0.0)
            .w(1.0)
            .h_full()
            .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.15 })
    };
    let line_h = |top: f32| {
        el().key(format!("vf_third_h{top}"))
            .absolute(0.0, top)
            .w_full()
            .h(1.0)
            .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.15 })
    };
    // The thirds are fractional positions of the viewport: rune positions in
    // points, so the overlay uses proportional spacers in a row/col grid
    // rather than absolute offsets. A pin frame covers the viewport; the
    // fractional lines are built from grow-spacers.
    let thirds_v = row().key("vf_thirds_v").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(el().grow(1.0))
        .child(el().w(1.0).h_full().fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.15 }))
        .child(el().grow(1.0))
        .child(el().w(1.0).h_full().fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.15 }))
        .child(el().grow(1.0));
    let thirds_h = col().key("vf_thirds_h").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(el().grow(1.0))
        .child(el().h(1.0).w_full().fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.15 }))
        .child(el().grow(1.0))
        .child(el().h(1.0).w_full().fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.15 }))
        .child(el().grow(1.0));
    let _ = (line_v, line_h);

    // Corner brackets: each a 28x28 square made of two 2px bars.
    let bracket = |key: &str, x: Option<f32>, y: Option<f32>, right: bool, bottom: bool| {
        let white = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.7 };
        let horiz = el().key(format!("{key}_h"))
            .absolute(if right { 0.0 } else { 0.0 }, if bottom { 26.0 } else { 0.0 })
            .w(28.0)
            .h(2.0)
            .fill(white);
        let vert = el().key(format!("{key}_v"))
            .absolute(if right { 26.0 } else { 0.0 }, 0.0)
            .w(2.0)
            .h(28.0)
            .fill(white);
        el().key(key.to_string())
            .pin(x, y, if x.is_some() { None } else { Some(24.0) }, if y.is_some() { None } else { Some(24.0) })
            .w(28.0)
            .h(28.0)
            .child(horiz)
            .child(vert)
    };

    // Centre crosshair: the ring plus the two hairs, centred — a pin frame
    // at the viewport centre with the pieces offset around it.
    let ring = el().key("vf_ring")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .child(
            el().key("vf_ring_inner")
                .w(24.0)
                .h(24.0)
                .radius(12.0)
                .border(1.0, Color { r: 1.0, g: 1.0, b: 1.0, a: 0.6 }),
        );
    let hairs = el().key("vf_hairs")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .child(
            el().key("vf_hair_stack")
                .w(12.0)
                .h(12.0)
                .child(el().key("vf_hair_h").absolute(0.0, 5.5).w(12.0).h(1.0).fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.8 }))
                .child(el().key("vf_hair_v").absolute(5.5, 0.0).w(1.0).h(12.0).fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.8 })),
        );

    el().key("machi_viewfinder")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(thirds_v)
        .child(thirds_h)
        .child(bracket("vf_tl", Some(24.0), Some(24.0), false, false))
        .child(bracket("vf_tr", None, Some(24.0), true, false))
        .child(bracket("vf_bl", Some(24.0), None, false, true))
        .child(bracket("vf_br", None, None, true, true))
        .child(ring)
        .child(hairs)
}

/// One labelled slider cell (upstream `BarSlider`): the label and readout
/// above the track. The port's slider widget fires `on_change` continuously
/// (the preview) and `on_release` once (the commit), which is exactly the
/// upstream drag/pointer-up split.
fn bar_slider(
    s: &AppState,
    key: &'static str,
    label_key: &'static str,
    min: f32,
    max: f32,
    step: f32,
    value: f32,
    format: impl Fn(f32) -> String,
    disabled: bool,
    on_change: impl Fn(&mut AppState, f32, &mut Tx) + 'static,
) -> El {
    let alpha = if disabled { 0.4 } else { 1.0 };
    let label = text(s.i18n.t(label_key)).font(TextStyle::new(12.0, 400.0)).color(Color { a: t2().a * alpha, ..t2() });
    let readout = text(format(value)).font(TextStyle::new(13.0, 400.0)).color(Color { a: t1().a * alpha, ..t1() });
    let head = row().key(format!("{key}_head"))
        .w_full()
        .child(label)
        .child(el().grow(1.0))
        .child(readout);
    let track = el().key(format!("{key}_track"))
        .w_full()
        .child(crate::widgets::slider(
            key,
            min,
            max,
            Some(step),
            value,
            crate::widgets::SliderStyle {
                track: Color { r: 1.0, g: 1.0, b: 1.0, a: 0.18 },
                active: Color { r: 0.55, g: 0.55, b: 0.95, a: 0.95 },
                knob: Color { r: 1.0, g: 1.0, b: 1.0, a: 0.98 },
            },
            move |s: &mut AppState, v: f32, tx: &mut Tx| {
                if !disabled {
                    on_change(s, v, tx);
                }
            },
            |s: &mut AppState, _v: f32, _tx: &mut Tx| {
                s.machi_camera_bar_commit();
            },
        ));
    col().key(key)
        .w(200.0)
        .gap(2.0)
        .child(head)
        .child(track)
}

/// One labelled choice cell (upstream `BarChoice`): the label above a row of
/// segmented chips or a toggle.
fn bar_choice(s: &AppState, key: &'static str, label_key: &'static str, control: El) -> El {
    col().key(key)
        .gap(6.0)
        .child(text(s.i18n.t(label_key)).font(TextStyle::new(12.0, 400.0)).color(t2()))
        .child(control)
}

fn seg_chip(key: String, label: String, selected: bool, f: impl Fn(&mut AppState, &mut Tx) + 'static) -> El {
    folia_ui_rune::micro_motion::pressable(el().key(key)
        .h(26.0)
        .px(10.0)
        .center()
        .radius(6.0)
        .fill(if selected { srgba(0xffffff, 0.16) } else { srgba(0xffffff, 0.05) })
        .hover_fill(srgba(0xffffff, 0.2))
        .on_press(f)
        .child(text(label).font(TextStyle::new(12.0, 500.0)).color(t1())))
}

/// The whole overlay: viewfinder plus the bar. Returns nothing unless the
/// bar is open AND available — upstream renders neither otherwise, and the
/// open flag itself is dropped when the player page or the machi runtime is
/// left (enforced in `sync`).
pub fn machi_camera_bar_overlay(s: &AppState) -> Option<El> {
    if !s.machi_camera_bar_open || !s.machi_camera_bar_available() {
        return None;
    }
    use folia_visualizer::styles::machi::camera_controls::{aperture_readout, machi_aperture_from_track, machi_aperture_to_track, signed_readout, MACHI_APERTURE_TRACK_MAX};
    use folia_visualizer::styles::machi::types::{DOF_LIMIT_DOF, DOF_LIMIT_DOF_RANGE, DOF_LIMIT_FOCUS_OFFSET, DOF_LIMIT_TILT_SHIFT, MOTION_SPEED_LIMITS, VIEW_LIMIT_AZIMUTH, VIEW_LIMIT_ELEVATION, VIEW_LIMIT_PAN_X, VIEW_LIMIT_PAN_Z, VIEW_LIMIT_ZOOM};

    let values = s.settings.tuning_of(folia_visualizer::Style::Machi);
    let manifest = folia_visualizer::Style::Machi.manifest();
    let camera = values.choice(manifest, "camera").to_string();
    let focus = values.choice(manifest, "focus").to_string();
    let motion = values.flag(manifest, "motion");
    let motion_speed = values.number(manifest, "motionSpeed");
    let aperture = values.number(manifest, "aperture") as f64;
    let dof = values.number(manifest, "dof");
    let dof_range = values.number(manifest, "dofRange");
    let tilt_shift = values.number(manifest, "tiltShift");
    let focus_offset = values.number(manifest, "focusOffset");
    let dof_off = dof == 0.0;
    let (_scene, view, _custom) = s.machi_bar_view();

    // Tab strip with the reset/close actions at its end (upstream Tabs +
    // the two quiet buttons).
    let tab_chip = |tab: MachiCameraBarTab, key: &'static str, label_key: &'static str| {
        let selected = s.machi_camera_bar_tab == tab;
        el().key(key)
            .h(32.0)
            .px(12.0)
            .center()
            .radius(8.0)
            .fill(if selected { srgba(0xffffff, 0.14) } else { srgba(0xffffff, 0.0) })
            .hover_fill(srgba(0xffffff, 0.1))
            .on_press(move |s: &mut AppState, _tx: &mut Tx| s.select_machi_camera_bar_tab(tab))
            .child(text(s.i18n.t(label_key)).font(TextStyle::new(13.0, if selected { 600.0 } else { 400.0 })).color(if selected { t1() } else { t2() }))
    };
    let tabs = row().key("mcb_tabs")
        .w_full()
        .h(44.0)
        .items_center()
        .gap(4.0)
        .px(12.0)
        .child(tab_chip(MachiCameraBarTab::View, "mcb_tab_view", "options.machiCameraBarView"))
        .child(tab_chip(MachiCameraBarTab::Lens, "mcb_tab_lens", "options.machiCameraBarLens"))
        .child(tab_chip(MachiCameraBarTab::Motion, "mcb_tab_motion", "options.machiCameraBarMotion"))
        .child(el().grow(1.0))
        .child(
            el().key("mcb_reset")
                .h(28.0)
                .px(10.0)
                .center()
                .radius(6.0)
                .fill(srgba(0xffffff, 0.0))
                .hover_fill(srgba(0xffffff, 0.1))
                .on_press(|s: &mut AppState, _tx: &mut Tx| s.machi_camera_bar_reset())
                .child(text(format!("{}{}", "\u{21BA} ", s.i18n.t("options.machiCameraBarReset"))).font(TextStyle::new(12.0, 400.0)).color(t2())),
        )
        .child(
            el().key("mcb_close")
                .w(28.0)
                .h(28.0)
                .center()
                .radius(6.0)
                .fill(srgba(0xffffff, 0.0))
                .hover_fill(srgba(0xffffff, 0.1))
                .on_press(|s: &mut AppState, _tx: &mut Tx| s.close_machi_camera_bar())
                .child(text("\u{2715}").font(TextStyle::new(13.0, 400.0)).color(t2())),
        );

    // The tab's controls in a wrapping row (upstream's auto-fill grid at
    // 200px minimum columns, 24px column gap).
    let percent = |v: f32| format!("{}%", (v * 100.0).round() as i32);
    let times = |v: f32| {
        let text = format!("{v:.2}");
        let trimmed = text.trim_end_matches('0').trim_end_matches('.');
        format!("{trimmed}×")
    };
    let mut controls = row().key("mcb_controls").w_full().gap(24.0).px(20.0).pb(16.0).pt(12.0);
    match s.machi_camera_bar_tab {
        MachiCameraBarTab::View => {
            let camera_row = row().gap(4.0)
                .child(seg_chip("mcb_cam_default".into(), s.i18n.t("options.machiCameraDefault").to_string(), camera == "default", |s: &mut AppState, _tx: &mut Tx| {
                    s.machi_bar_set_choice("camera", "default");
                }))
                .child(seg_chip("mcb_cam_custom".into(), s.i18n.t("options.machiCameraCustom").to_string(), camera == "custom", |s: &mut AppState, _tx: &mut Tx| {
                    s.machi_bar_set_choice("camera", "custom");
                }));
            controls = controls.child(bar_choice(s, "mcb_camera_choice", "options.machiCameraMode", camera_row));
            let sliders: [(MachiViewComponent, &'static str, (f64, f64), f32, f64); 5] = [
                (MachiViewComponent::Azimuth, "options.machiViewAzimuth", VIEW_LIMIT_AZIMUTH, 1.0, view.azimuth),
                (MachiViewComponent::Elevation, "options.machiViewElevation", VIEW_LIMIT_ELEVATION, 1.0, view.elevation),
                (MachiViewComponent::Zoom, "options.machiViewZoom", VIEW_LIMIT_ZOOM, 0.05, view.zoom),
                (MachiViewComponent::PanX, "options.machiViewPanX", VIEW_LIMIT_PAN_X, 0.1, view.pan_x),
                (MachiViewComponent::PanZ, "options.machiViewPanZ", VIEW_LIMIT_PAN_Z, 0.1, view.pan_z),
            ];
            for (component, label_key, limits, step, value) in sliders {
                let signed = matches!(component, MachiViewComponent::Azimuth | MachiViewComponent::Elevation);
                let metres = matches!(component, MachiViewComponent::PanX | MachiViewComponent::PanZ);
                controls = controls.child(bar_slider(
                    s,
                    match component {
                        MachiViewComponent::Azimuth => "mcb_azimuth",
                        MachiViewComponent::Elevation => "mcb_elevation",
                        MachiViewComponent::Zoom => "mcb_zoom",
                        MachiViewComponent::PanX => "mcb_panx",
                        MachiViewComponent::PanZ => "mcb_panz",
                    },
                    label_key,
                    limits.0 as f32,
                    limits.1 as f32,
                    step,
                    value as f32,
                    move |v| {
                        let v = f64::from(v);
                        if signed {
                            signed_readout(v, "°", 0)
                        } else if metres {
                            signed_readout(v, " m", 1)
                        } else {
                            let text = format!("{v:.2}");
                            let trimmed = text.trim_end_matches('0').trim_end_matches('.');
                            format!("{trimmed}×")
                        }
                    },
                    false,
                    move |s: &mut AppState, v: f32, _tx: &mut Tx| {
                        s.machi_bar_preview_view_component(component, f64::from(v));
                    },
                ));
            }
        }
        MachiCameraBarTab::Lens => {
            let track_index = machi_aperture_to_track(aperture) as f32;
            controls = controls.child(bar_slider(
                s,
                "mcb_aperture",
                "options.machiAperture",
                0.0,
                MACHI_APERTURE_TRACK_MAX as f32,
                1.0,
                track_index,
                move |index| aperture_readout(machi_aperture_from_track(f64::from(index))),
                dof_off,
                |s: &mut AppState, index: f32, _tx: &mut Tx| {
                    let aperture = machi_aperture_from_track(f64::from(index));
                    s.machi_bar_preview_number("aperture", aperture as f32);
                },
            ));
            let focus_row = row().gap(4.0)
                .child(seg_chip("mcb_focus_center".into(), s.i18n.t("options.machiFocusCenter").to_string(), focus == "center", |s: &mut AppState, _tx: &mut Tx| {
                    s.machi_bar_set_choice("focus", "center");
                }))
                .child(seg_chip("mcb_focus_lyrics".into(), s.i18n.t("options.machiFocusLyrics").to_string(), focus == "lyrics", |s: &mut AppState, _tx: &mut Tx| {
                    s.machi_bar_set_choice("focus", "lyrics");
                }))
                .child(seg_chip("mcb_focus_manual".into(), s.i18n.t("options.machiFocusManual").to_string(), focus == "manual", |s: &mut AppState, _tx: &mut Tx| {
                    s.machi_bar_set_choice("focus", "manual");
                }));
            controls = controls.child(bar_choice(s, "mcb_focus_choice", "options.machiFocus", focus_row));
            controls = controls.child(bar_slider(
                s,
                "mcb_focus_offset",
                "options.machiFocusOffset",
                DOF_LIMIT_FOCUS_OFFSET.0 as f32,
                DOF_LIMIT_FOCUS_OFFSET.1 as f32,
                0.1,
                focus_offset,
                |v| signed_readout(f64::from(v), " m", 1),
                focus != "manual",
                |s: &mut AppState, v: f32, _tx: &mut Tx| {
                    s.machi_bar_preview_number("focusOffset", v);
                },
            ));
            controls = controls.child(bar_slider(
                s,
                "mcb_dof_range",
                "options.machiDofRange",
                DOF_LIMIT_DOF_RANGE.0 as f32,
                DOF_LIMIT_DOF_RANGE.1 as f32,
                0.05,
                dof_range,
                move |v| {
                    let text = format!("{v:.2}");
                    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
                    format!("{trimmed}×")
                },
                dof_off,
                |s: &mut AppState, v: f32, _tx: &mut Tx| {
                    s.machi_bar_preview_number("dofRange", v);
                },
            ));
            controls = controls.child(bar_slider(
                s,
                "mcb_dof",
                "options.machiDof",
                DOF_LIMIT_DOF.0 as f32,
                DOF_LIMIT_DOF.1 as f32,
                0.05,
                dof,
                percent,
                false,
                |s: &mut AppState, v: f32, _tx: &mut Tx| {
                    s.machi_bar_preview_number("dof", v);
                },
            ));
            controls = controls.child(bar_slider(
                s,
                "mcb_tilt_shift",
                "options.machiTiltShift",
                DOF_LIMIT_TILT_SHIFT.0 as f32,
                DOF_LIMIT_TILT_SHIFT.1 as f32,
                0.05,
                tilt_shift,
                percent,
                false,
                |s: &mut AppState, v: f32, _tx: &mut Tx| {
                    s.machi_bar_preview_number("tiltShift", v);
                },
            ));
        }
        MachiCameraBarTab::Motion => {
            let toggle_row = row().child(crate::widgets::toggle("mcb_motion_toggle", motion, |s: &mut AppState, _tx: &mut Tx| {
                let values = s.settings.tuning_of(folia_visualizer::Style::Machi);
                let manifest = folia_visualizer::Style::Machi.manifest();
                let on = !values.flag(manifest, "motion");
                s.machi_bar_set_flag("motion", on);
            }));
            controls = controls.child(bar_choice(s, "mcb_motion_choice", "options.machiCameraMotion", toggle_row));
            controls = controls.child(bar_slider(
                s,
                "mcb_motion_speed",
                "options.machiCameraMotionSpeed",
                MOTION_SPEED_LIMITS.0 as f32,
                MOTION_SPEED_LIMITS.1 as f32,
                0.05,
                motion_speed,
                times,
                !motion,
                |s: &mut AppState, v: f32, _tx: &mut Tx| {
                    s.machi_bar_preview_number("motionSpeed", v);
                },
            ));
        }
    }

    // The bar itself: dark glass, max 920 wide, centred horizontally, at the
    // subtitle line. Upstream positions it at `usePlayerSubtitleBottomPx` —
    // above the bottom control bar with the chrome's clearance. The port's
    // subtitle row lives at the same place upstream's does, so the bar takes
    // the player bar's base offset plus its height and margin.
    let bottom = folia_ui_rune::playerbar::PLAYER_BOTTOM_BAR_BASE_OFFSET_PX + 56.0 + 12.0;
    let panel = col().key("mcb_panel")
        .w(920.0)
        .max_w(920.0)
        .radius(16.0)
        .fill(srgba(0x121214, 0.74))
        .border(1.0, srgba(0xffffff, 0.1))
        .child(tabs)
        .child(controls);
    let positioned = col().key("mcb_positioned")
        .pin(Some(0.0), None, Some(0.0), Some(bottom as f32))
        .items_center()
        .child(panel);

    Some(
        el().key("machi_camera_bar")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .child(viewfinder())
            .child(positioned),
    )
}
