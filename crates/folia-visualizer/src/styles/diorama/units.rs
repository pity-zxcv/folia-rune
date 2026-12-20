// Port of dioramaSceneUnits.ts + the unit-splitting half of dioramaSceneLayout.ts — per-unit
// follow-sing purity (colour is a function of the playback clock, so seeks/pauses/loops are
// correct by construction), the text lifecycle, the frame-fit scale, the line orientation
// quaternion, and the active line's unit split (CJK per grapheme, latin per word).

use super::camera_path::DioramaFrame;
use super::constants::{
    GRADIENT_HOLD_SECONDS, GRADIENT_TRAIL_SECONDS, MIN_FIT_SCALE, TARGET_FRAME_WIDTH_FRACTION, TEXT_DISSOLVE_END,
    TEXT_DISSOLVE_START, TEXT_FADE_IN_END, TEXT_FADE_IN_START, clamp01, smoothstep01,
};

/// 渐变跟唱 energy for one unit at one instant: 0 before sung, easing to 1 across its own
/// span, holding, then decaying one-way to 0. Reads ONLY this unit's own times — pure, no
/// frame-to-frame state, so seeking/looping/pausing can never drift.
pub fn resolve_gradient_energy(now: f64, start_time: f64, end_time: f64) -> f64 {
    if now <= start_time {
        return 0.0;
    }
    if now < end_time {
        let span = (end_time - start_time).max(0.001);
        return smoothstep01(clamp01((now - start_time) / span));
    }
    let since_sung = now - end_time;
    if since_sung <= GRADIENT_HOLD_SECONDS {
        return 1.0;
    }
    1.0 - smoothstep01(clamp01((since_sung - GRADIENT_HOLD_SECONDS) / GRADIENT_TRAIL_SECONDS))
}

/// Whether the active line's per-unit state must reallocate: a new active line, or a lyric
/// swap under a LIVE index (late load rebuilds the corridor in place — same index, different
/// unit count; see the original's NaN-envelope cautionary tale).
pub fn should_reset_unit_state(
    previous_global_index: i64,
    global_index: i64,
    unit_state_length: Option<usize>,
    unit_count: usize,
) -> bool {
    previous_global_index != global_index || unit_state_length != Some(unit_count)
}

/// Distance lifecycle for a lyric plane, both ends — born in the far haze, dissolving as it
/// passes the lens.
pub fn resolve_text_life(distance_to_camera: f64) -> f64 {
    let far_t = clamp01((TEXT_FADE_IN_END - distance_to_camera) / (TEXT_FADE_IN_END - TEXT_FADE_IN_START));
    let near_t = clamp01((distance_to_camera - TEXT_DISSOLVE_END) / (TEXT_DISSOLVE_START - TEXT_DISSOLVE_END));
    (far_t * far_t * (3.0 - 2.0 * far_t)) * (near_t * near_t * (3.0 - 2.0 * near_t))
}

/// Uniform scale shrinking a line to at most TARGET_FRAME_WIDTH_FRACTION of the visible
/// frame width at `distance`. Vertical fov in degrees.
pub fn resolve_frame_fit_scale(rendered_width: f64, distance: f64, vertical_fov_deg: f64, aspect: f64) -> f64 {
    if rendered_width <= 0.0 || distance <= 0.0 {
        return 1.0;
    }
    let frame_width = 2.0 * distance * (vertical_fov_deg.to_radians() / 2.0).tan() * aspect;
    let target_width = frame_width * TARGET_FRAME_WIDTH_FRACTION;
    (target_width / rendered_width).clamp(MIN_FIT_SCALE, 1.0)
}

// ─── Quaternion math (minimal, three.js conventions) ───────────────────────

/// A quaternion as (x, y, z, w).
pub type Quat = [f64; 4];

fn quat_multiply(a: Quat, b: Quat) -> Quat {
    let (ax, ay, az, aw) = (a[0], a[1], a[2], a[3]);
    let (bx, by, bz, bw) = (b[0], b[1], b[2], b[3]);
    [
        ax * bw + aw * bx + ay * bz - az * by,
        ay * bw + aw * by + az * bx - ax * bz,
        az * bw + aw * bz + ax * by - ay * bx,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

fn quat_from_axis_angle(axis: [f64; 3], angle: f64) -> Quat {
    let half = angle / 2.0;
    let s = half.sin();
    [axis[0] * s, axis[1] * s, axis[2] * s, half.cos()]
}

/// Quaternion from a rotation matrix with basis vectors as COLUMNS (three.js makeBasis).
pub fn quat_from_basis_pub(right: [f64; 3], up: [f64; 3], forward: [f64; 3]) -> Quat {
    quat_from_basis(right, up, forward)
}

fn quat_from_basis(right: [f64; 3], up: [f64; 3], forward: [f64; 3]) -> Quat {
    // Matrix columns: m11 m21 m31 = right; m12 m22 m32 = up; m13 m23 m33 = forward.
    let (m11, m21, m31) = (right[0], right[1], right[2]);
    let (m12, m22, m32) = (up[0], up[1], up[2]);
    let (m13, m23, m33) = (forward[0], forward[1], forward[2]);
    let trace = m11 + m22 + m33;
    if trace > 0.0 {
        let s = 0.5 / (trace + 1.0).sqrt();
        [(m32 - m23) * s, (m13 - m31) * s, (m21 - m12) * s, 0.25 / s]
    } else if m11 > m22 && m11 > m33 {
        let s = 2.0 * (1.0 + m11 - m22 - m33).sqrt();
        [0.25 * s, (m12 + m21) / s, (m13 + m31) / s, (m32 - m23) / s]
    } else if m22 > m33 {
        let s = 2.0 * (1.0 + m22 - m11 - m33).sqrt();
        [(m12 + m21) / s, 0.25 * s, (m23 + m32) / s, (m13 - m31) / s]
    } else {
        let s = 2.0 * (1.0 + m33 - m11 - m22).sqrt();
        [(m13 + m31) / s, (m23 + m32) / s, 0.25 * s, (m21 - m12) / s]
    }
}

/// Orient a line's text to face back along the path toward the trailing camera (local +X →
/// frame right, +Y → frame up, +Z → −forward: a proper rotation, never mirrored), then stage
/// it with the placement's slight yaw and in-plane roll.
pub fn frame_quaternion(frame: &DioramaFrame, roll: f64, yaw: f64) -> Quat {
    let right = [frame.right.x, frame.right.y, frame.right.z];
    let up = [frame.up.x, frame.up.y, frame.up.z];
    let fwd = [-frame.forward.x, -frame.forward.y, -frame.forward.z];
    let mut q = quat_from_basis(right, up, fwd);
    if yaw != 0.0 {
        q = quat_multiply(q, quat_from_axis_angle([0.0, 1.0, 0.0], yaw));
    }
    if roll != 0.0 {
        q = quat_multiply(q, quat_from_axis_angle([0.0, 0.0, 1.0], roll));
    }
    q
}

/// Rotate a local vector by a quaternion — q v q*.
pub fn quat_rotate(q: Quat, v: [f64; 3]) -> [f64; 3] {
    let (qx, qy, qz, qw) = (q[0], q[1], q[2], q[3]);
    let (x, y, z) = (v[0], v[1], v[2]);
    // t = 2 * q.xyz × v
    let tx = 2.0 * (qy * z - qz * y);
    let ty = 2.0 * (qz * x - qx * z);
    let tz = 2.0 * (qx * y - qy * x);
    [x + qw * tx + (qy * tz - qz * ty), y + qw * ty + (qz * tx - qx * tz), z + qw * tz + (qx * ty - qy * tx)]
}

// ─── Active-line unit splitting ────────────────────────────────────────────

/// One "unit" of the active line, rendered as its own plane: a single grapheme for CJK, a
/// whole word for other scripts.
#[derive(Debug, Clone)]
pub struct LyricUnit {
    pub text: String,
    /// Grapheme-index range into the line's grapheme timeline.
    pub start: usize,
    pub end: usize,
    /// Byte range in the full line text — keyword colour ranges resolve against these offsets.
    pub byte_start: usize,
    pub byte_end: usize,
    pub start_time: f64,
    pub end_time: f64,
}

/// Graphemes that split per character: han, kana, compatibility ideographs, half-width kana,
/// PLUS bullets/geometric shapes (interlude countdown dots ●●● must each be their own unit).
pub fn is_cjk_grapheme(g: &str) -> bool {
    g.chars()
        .next()
        .map(|c| {
            ('\u{2e80}'..='\u{9fff}').contains(&c)
                || ('\u{3040}'..='\u{30ff}').contains(&c)
                || ('\u{f900}'..='\u{faff}').contains(&c)
                || ('\u{ff66}'..='\u{ff9f}').contains(&c)
                || c == '•'
                || c == '·'
                || ('\u{25a0}'..='\u{25ff}').contains(&c)
        })
        .unwrap_or(false)
}

/// Split the active line into units: every CJK grapheme alone, consecutive non-CJK graphemes
/// of one word together; whitespace is never a unit. `graphemes` are the line's grapheme
/// strings in order, `timeline` their (word_index, start, end) timings.
pub fn split_lyric_units(graphemes: &[String], timeline: &[(usize, f64, f64)]) -> Vec<LyricUnit> {
    let mut units = Vec::new();
    if graphemes.is_empty() || timeline.is_empty() {
        return units;
    }
    let mut byte_offsets = Vec::with_capacity(graphemes.len());
    let mut byte_cursor = 0usize;
    for grapheme in graphemes {
        byte_offsets.push(byte_cursor);
        byte_cursor += grapheme.len();
    }
    let mut push_unit = |from: usize, to: usize| {
        let text: String = graphemes[from..to].concat();
        if text.trim().is_empty() {
            return;
        }
        units.push(LyricUnit {
            text,
            start: from,
            end: to,
            byte_start: byte_offsets[from],
            byte_end: byte_offsets[to - 1] + graphemes[to - 1].len(),
            start_time: timeline[from].1,
            end_time: timeline[to - 1].2,
        });
    };
    let mut i = 0;
    while i < timeline.len().min(graphemes.len()) {
        let g = &graphemes[i];
        if g.trim().is_empty() {
            i += 1;
            continue;
        }
        if is_cjk_grapheme(g) {
            push_unit(i, i + 1);
            i += 1;
            continue;
        }
        // Non-CJK: extend across the same word, stopping at whitespace or CJK.
        let word_index = timeline[i].0;
        let mut j = i + 1;
        while j < timeline.len().min(graphemes.len())
            && timeline[j].0 == word_index
            && !graphemes[j].trim().is_empty()
            && !is_cjk_grapheme(&graphemes[j])
        {
            j += 1;
        }
        push_unit(i, j);
        i = j;
    }
    units
}

/// Bridge from a timed Line to lyric units, using the shared folia-lyrics grapheme
/// infrastructure: grapheme segmentation, per-grapheme timings, and word spans for the
/// latin-word grouping `split_lyric_units` needs.
pub fn line_lyric_units(line: &folia_core::Line) -> Vec<LyricUnit> {
    let ranges = folia_lyrics::graphemes(&line.text);
    if ranges.is_empty() {
        return Vec::new();
    }
    let grapheme_strings: Vec<String> = ranges.iter().map(|range| line.text[range.clone()].to_string()).collect();
    let timings = folia_lyrics::grapheme_timeline(line);
    let spans = folia_lyrics::word_spans(&line.text);
    let mut word_of = vec![0usize; grapheme_strings.len()];
    for (word_index, span) in spans.iter().enumerate() {
        for g in span.start..span.end.min(grapheme_strings.len()) {
            word_of[g] = word_index;
        }
    }
    let timeline: Vec<(usize, f64, f64)> = (0..grapheme_strings.len())
        .map(|i| {
            let timing =
                timings.get(i).copied().unwrap_or(folia_lyrics::GraphemeTiming { start: line.start, end: line.end });
            (word_of[i], timing.start, timing.end)
        })
        .collect();
    split_lyric_units(&grapheme_strings, &timeline)
}

/// First-strong directional scan — the line reads right-to-left when its first strong
/// letter is arabic/hebrew script. Mirroring the original's resolveLyricTextDirection.
pub fn is_rtl(text: &str) -> bool {
    for c in text.chars() {
        if !c.is_alphabetic() {
            continue;
        }
        return matches!(c as u32,
            0x0590..=0x05ff // Hebrew
            | 0x0600..=0x06ff // Arabic
            | 0x0700..=0x074f // Syriac
            | 0x0750..=0x077f // Arabic Supplement
            | 0x0780..=0x07bf // Thaana
            | 0x07c0..=0x07ff // Nko
            | 0x0800..=0x083f // Samaritan
            | 0x0840..=0x085f // Mandaic
            | 0x08a0..=0x08ff // Arabic Extended-A
            | 0xfb1d..=0xfb4f // Hebrew presentation forms
            | 0xfb50..=0xfdff // Arabic presentation forms A
            | 0xfe70..=0xfeff // Arabic presentation forms B
            | 0x10d80..=0x10d8f // Hanifi Rohingya
            | 0x10e80..=0x10ebf // Yezidi
            | 0x1e900..=0x1e94f // Adlam
        );
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::diorama::camera_path::build_diorama_path;

    #[test]
    fn gradient_energy_is_pure_and_complete() {
        assert_eq!(resolve_gradient_energy(0.9, 1.0, 2.0), 0.0, "before sung");
        let mid = resolve_gradient_energy(1.5, 1.0, 2.0);
        assert!(mid > 0.0 && mid < 1.0, "easing across the span");
        assert_eq!(resolve_gradient_energy(2.1, 1.0, 2.0), 1.0, "holding right after");
        let trailed = resolve_gradient_energy(2.0 + GRADIENT_HOLD_SECONDS + GRADIENT_TRAIL_SECONDS, 1.0, 2.0);
        assert_eq!(trailed, 0.0, "decays to exactly zero");
    }

    #[test]
    fn rtl_detection_uses_first_strong_letter() {
        assert!(is_rtl("שלום world"), "leading Hebrew makes the line rtl");
        assert!(!is_rtl("hello عالم"), "a later Arabic fragment does not flip an ltr line");
        assert!(is_rtl("123 مرحبا"), "digits are neutral and skipped");
    }

    #[test]
    fn text_life_both_ends() {
        assert_eq!(resolve_text_life(45.0), 0.0);
        assert_eq!(resolve_text_life(20.0), 1.0);
        assert_eq!(resolve_text_life(0.5), 0.0);
    }

    #[test]
    fn fit_scale_shrinks_long_lines() {
        let scale = resolve_frame_fit_scale(20.0, 5.2, 50.0, 1.6);
        assert!(scale < 1.0 && scale >= MIN_FIT_SCALE);
        assert_eq!(resolve_frame_fit_scale(0.5, 5.2, 50.0, 1.6), 1.0, "short lines untouched");
    }

    #[test]
    fn frame_quaternion_faces_the_camera() {
        let frames = build_diorama_path(4, "quat-test");
        let q = frame_quaternion(&frames[1], 0.0, 0.0);
        // The text's local +Z must point back along -forward (toward the trailing camera).
        let z = quat_rotate(q, [0.0, 0.0, 1.0]);
        let f = frames[1].forward;
        let dot = z[0] * -f.x + z[1] * -f.y + z[2] * -f.z;
        assert!(dot > 0.99, "text faces the camera: {dot}");
        // Local +X aligns with frame right.
        let x = quat_rotate(q, [1.0, 0.0, 0.0]);
        let r = frames[1].right;
        let dot_x = x[0] * r.x + x[1] * r.y + x[2] * r.z;
        assert!(dot_x > 0.99, "reading direction preserved: {dot_x}");
    }

    #[test]
    fn unit_split_cjk_alone_latin_grouped() {
        let graphemes: Vec<String> = "ab夜cd".chars().map(|c| c.to_string()).collect();
        // Two latin words' worth of graphemes in one word, then CJK, then latin again.
        let timeline = vec![(0, 0.0, 0.2), (0, 0.2, 0.4), (1, 0.4, 0.9), (2, 1.0, 1.2), (2, 1.2, 1.4)];
        let units = split_lyric_units(&graphemes, &timeline);
        assert_eq!(units.len(), 3);
        assert_eq!(units[0].text, "ab");
        assert_eq!(units[1].text, "夜");
        assert_eq!(units[2].text, "cd");
        assert_eq!(units[1].start_time, 0.4);
        assert_eq!(units[1].end_time, 0.9);
    }

    #[test]
    fn reset_detection_catches_length_and_index() {
        assert!(should_reset_unit_state(0, 1, Some(4), 4), "index moved");
        assert!(should_reset_unit_state(1, 1, Some(4), 5), "lyrics swapped under a live index");
        assert!(should_reset_unit_state(1, 1, None, 5), "first allocation");
        assert!(!should_reset_unit_state(1, 1, Some(5), 5), "steady state");
    }
}
