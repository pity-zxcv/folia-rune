//! Folia-side custom widgets rune does not ship. The slider is the
//! foundational settings control — every numeric row in the original's
//! seventeen sections uses one.
//!
//! Semantics match the production iced slider (`folia-ui` style):
//! - pressing anywhere on the track jumps the value to that position;
//! - dragging continuously reports `on_change` (Down and Move phases);
//! - releasing reports `on_release` once (Up phase) — the commit point for
//!   settings that apply on drop rather than live;
//! - an optional `step` snaps values, same as iced's `slider::step`.
//!
//! Rendering is composed from flexbox primitives — rune has no canvas paint
//! API, so the track fill and the knob position are expressed as pairs of
//! `grow(f)` / `grow(1-f)` spacers, which the flex solver distributes
//! proportionally at any width.

use rune::{el, row, Color, Drag, El, Key, Phase, Tx};

/// Colors of the slider pieces, in linear RGBA (rune `Color`).
#[derive(Debug, Clone, Copy)]
pub struct SliderStyle {
    pub track: Color,
    pub active: Color,
    pub knob: Color,
}

impl Default for SliderStyle {
    fn default() -> Self {
        Self {
            track: Color { r: 1.0, g: 1.0, b: 1.0, a: 0.14 },
            active: Color { r: 0.42, g: 0.32, b: 1.0, a: 0.9 },
            knob: Color { r: 1.0, g: 1.0, b: 1.0, a: 0.95 },
        }
    }
}

const HEIGHT: f32 = 24.0;
const TRACK_HEIGHT: f32 = 4.0;
const KNOB: f32 = 16.0;

fn snap(min: f32, max: f32, step: Option<f32>, v: f32) -> f32 {
    let v = v.clamp(min, max);
    match step {
        Some(s) if s > 0.0 => (min + ((v - min) / s).round() * s).clamp(min, max),
        _ => v,
    }
}

/// A horizontal slider over `min..=max` showing `value`.
///
/// `on_change` fires continuously while dragging (iced `on_change`);
/// `on_release` fires once when the gesture ends (iced `on_release`).
pub fn slider<S: 'static>(
    key: impl Into<String>,
    min: f32,
    max: f32,
    step: Option<f32>,
    value: f32,
    style: SliderStyle,
    on_change: impl Fn(&mut S, f32, &mut Tx) + 'static,
    on_release: impl Fn(&mut S, f32, &mut Tx) + 'static,
) -> El {
    let span = (max - min).max(f32::EPSILON);
    let frac = ((value - min) / span).clamp(0.0, 1.0);
    // Taffy treats grow(0) as zero-size, which is exactly the end positions.
    let before = frac.max(0.0001).min(0.9999);
    let after = (1.0 - frac).max(0.0001).min(0.9999);
    // Exact endpoints: 0-length spacers are correct there.
    let (grow_before, grow_after) = if frac <= 0.0 {
        (0.0, 1.0)
    } else if frac >= 1.0 {
        (1.0, 0.0)
    } else {
        (before, after)
    };

    // Upstream Slider.tsx: the thumb is 16px and its centre stops THUMB_INSET (8px)
    // inside each end of the track — the value maps across the thumb's travel,
    // not the full width. `d.x` is the pointer position inside the widget.
    let value_at = move |d: &Drag| {
        let travel = (d.w - 2.0 * 8.0).max(1.0);
        let frac = ((d.x - 8.0) / travel).clamp(0.0, 1.0);
        snap(min, max, step, min + frac * span)
    };

    let on_change = std::rc::Rc::new(on_change);
    let on_release = std::rc::Rc::new(on_release);

    let track = row()
        .absolute(0.0, (HEIGHT - TRACK_HEIGHT) / 2.0)
        .w_full()
        .h(TRACK_HEIGHT)
        .child(el().grow(frac.max(0.0001)).h_full().fill(style.active))
        .child(el().grow((1.0 - frac).max(0.0001)).h_full().fill(style.track));

    let knob_row = row()
        .absolute(0.0, 0.0)
        .w_full()
        .h(HEIGHT)
        .items_center()
        .child(el().grow(grow_before).h(1.0))
        .child(el().w(KNOB).h(KNOB).radius(KNOB / 2.0).fill(style.knob).shrink())
        .child(el().grow(grow_after).h(1.0));

    let drag_change = std::rc::Rc::clone(&on_change);
    let drag_release = std::rc::Rc::clone(&on_release);
    let key_change = std::rc::Rc::clone(&on_change);
    let key_release = std::rc::Rc::clone(&on_release);
    let key_step = step.unwrap_or((max - min).max(f32::EPSILON) / 100.0).max(f32::EPSILON);
    el().key(key.into())
        .role("slider")
        .focusable(true)
        .range_value(value as f64, min as f64, max as f64)
        .range_step(key_step as f64)
        .w_full()
        .h(HEIGHT)
        .child(track)
        .child(knob_row)
        .on_drag(move |s: &mut S, d: &mut Drag, tx: &mut Tx| {
            let v = value_at(d);
            match d.phase {
                Phase::Down | Phase::Move => drag_change(s, v, tx),
                Phase::Up => drag_release(s, v, tx),
            }
        })
        .on_key(move |s: &mut S, ev: &rune::KeyEvent, tx: &mut Tx| {
            let next = match ev.key {
                Key::Left | Key::Down => Some(value - key_step),
                Key::Right | Key::Up => Some(value + key_step),
                Key::Home => Some(min),
                Key::End => Some(max),
                _ => None,
            };
            let Some(raw) = next else { return false; };
            let v = snap(min, max, step, raw);
            key_change(s, v, tx);
            key_release(s, v, tx);
            true
        })
}

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

/// The settings switch: a 40x22 pill with the knob animating between its
/// two ends, matching the original's kit toggle proportions.
pub fn toggle<S: 'static>(
    key: impl Into<String>,
    on: bool,
    f: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    use folia_ui_rune::tokens_upstream::settings as st;
    el().key(key.into())
        .role("switch")
        .checked(on)
        .w(40.0)
        .h(24.0)
        .radius(12.0)
        .fill(if on { st::accent_dark() } else { st::track() })
        .on_press(f)
        .child(
            el().w(18.0)
                .h(18.0)
                .radius(9.0)
                .fill(if on { st::on_accent_dark() } else { st::knob_dark() })
                .absolute(if on { 19.0 } else { 3.0 }, 3.0),
        )
}
