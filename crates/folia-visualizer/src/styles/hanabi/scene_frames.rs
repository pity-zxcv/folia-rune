// Original hanabi/hanabiSceneFrames.ts: which paragraph scenes draw at a moment and with what
// frame (alpha / scale / blur / vertical offset). Pure function of program and time. Paragraphs
// tile the timeline end to end, so at any moment only the current paragraph plays — plus, in
// the enter window after a boundary, the previous paragraph still exiting beneath it: the exit
// keeps running past progress 1 (the old picture slides on at its boundary velocity instead of
// freezing), crossfaded by the enter weight, so there's no hard cut.
use super::program::{Program, paragraph_index_at};
use super::transitions::{TransitionFrame, enter_duration, resolve_frame};
pub struct HanabiLayerFrame {
    pub index: usize,
    pub frame: TransitionFrame,
}
pub struct SceneFrames {
    /// The current paragraph (the scene cache centres on it).
    pub active_index: i32,
    /// Layers bottom-to-top; usually one, two inside enter windows (the previous below).
    pub layers: Vec<HanabiLayerFrame>,
}
const IDLE: TransitionFrame = TransitionFrame { alpha: 1.0, scale: 1.0, blur: 0.0, y: 0.0, rotation: 0.0 };
fn smooth(value: f64) -> f64 {
    let t = value.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// The exit frame of a paragraph, progress optionally running past 1 beyond the boundary.
fn exit_frame_of(program: &Program, index: usize, time: f64, beyond_boundary: bool) -> TransitionFrame {
    let Some(out) = program.paragraphs.get(index).and_then(|p| p.transition_out) else { return IDLE };
    if time < out.start_time {
        return IDLE;
    }
    let progress = (time - out.start_time) / (out.end_time - out.start_time).max(1e-3);
    resolve_frame(out.kind, false, if beyond_boundary { progress } else { progress.min(1.0) })
}
/// transitions_enabled false (static mode) hard-cuts between paragraphs. Empty program → no
/// layers.
pub fn resolve_scene_frames(program: &Program, time: f64, transitions_enabled: bool) -> SceneFrames {
    if program.paragraphs.is_empty() {
        return SceneFrames { active_index: -1, layers: Vec::new() };
    }
    let active_index = paragraph_index_at(program, time);
    if !transitions_enabled {
        return SceneFrames {
            active_index: active_index as i32,
            layers: vec![HanabiLayerFrame { index: active_index, frame: IDLE }],
        };
    }
    let paragraph = &program.paragraphs[active_index];
    let current = exit_frame_of(program, active_index, time, false);
    let mut layers: Vec<HanabiLayerFrame> = Vec::new();
    let previous_out = if active_index > 0 { program.paragraphs[active_index - 1].transition_out } else { None };
    if let Some(out) = previous_out {
        let enter_len = enter_duration(out.kind, out.start_time, out.end_time);
        let progress = (time - paragraph.start_time) / enter_len;
        if (0.0..1.0).contains(&progress) {
            let enter = resolve_frame(out.kind, true, progress);
            let weight = smooth(progress);
            // The previous exit keeps running (sliding and turning on at its boundary speed),
            // fading with the enter progress.
            let leaving = exit_frame_of(program, active_index - 1, time, true);
            if leaving.alpha * (1.0 - weight) > 0.002 {
                let mut faded = leaving;
                faded.alpha *= 1.0 - weight;
                layers.push(HanabiLayerFrame { index: active_index - 1, frame: faded });
            }
            layers.push(HanabiLayerFrame {
                index: active_index,
                frame: TransitionFrame {
                    alpha: enter.alpha.min(weight) * current.alpha,
                    scale: enter.scale * current.scale,
                    blur: enter.blur.max(current.blur),
                    y: enter.y + current.y,
                    rotation: enter.rotation + current.rotation,
                },
            });
            return SceneFrames { active_index: active_index as i32, layers };
        }
    }
    layers.push(HanabiLayerFrame { index: active_index, frame: current });
    SceneFrames { active_index: active_index as i32, layers }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::hanabi::program::{DEFAULT_PARAMS, compile};
    use folia_core::{Line, Word};
    fn line(text: &str, start: f64, end: f64) -> Line {
        Line {
            words: vec![Word { text: text.to_string(), start, end, syllables: None }],
            start,
            end,
            text: text.to_string(),
            translation: None,
            romanization: None,
            alternate_texts: None,
            word_segments: None,
            auto_word_segments: None,
            song_part: None,
            block_index: None,
            agent_id: None,
            background_vocals: Vec::new(),
            is_chorus: false,
        }
    }
    fn two_paragraph_program() -> Program {
        let lines = vec![line("first line", 1.0, 4.0), line("second line", 12.0, 15.0), line("third line", 15.5, 18.0)];
        compile(&lines, "frames-test", &DEFAULT_PARAMS, Some(24.0))
    }
    #[test]
    fn mid_paragraph_single_idle_layer() {
        let program = two_paragraph_program();
        let frames = resolve_scene_frames(&program, 2.0, true);
        assert_eq!(frames.layers.len(), 1);
        assert!((frames.layers[0].frame.alpha - 1.0).abs() < 1e-9, "untouched mid-paragraph");
    }
    #[test]
    fn enter_windows_crossfade() {
        let program = two_paragraph_program();
        let boundary = program.paragraphs[1].start_time;
        let frames = resolve_scene_frames(&program, boundary + 0.1, true);
        assert!(!frames.layers.is_empty());
        if frames.layers.len() == 2 {
            assert_eq!(frames.layers[0].index + 1, frames.layers[1].index, "previous below current");
            assert!(frames.layers[1].frame.alpha < 1.0, "the entering paragraph fades in");
        }
    }
    #[test]
    fn static_mode_hard_cuts() {
        let program = two_paragraph_program();
        let boundary = program.paragraphs[1].start_time;
        let frames = resolve_scene_frames(&program, boundary + 0.1, false);
        assert_eq!(frames.layers.len(), 1);
        assert!((frames.layers[0].frame.alpha - 1.0).abs() < 1e-9);
    }
    #[test]
    fn exit_runs_past_the_boundary() {
        let program = two_paragraph_program();
        let boundary = program.paragraphs[1].start_time;
        let frames = resolve_scene_frames(&program, boundary + 0.15, true);
        if frames.layers.len() == 2 {
            assert!(frames.layers[0].frame.alpha < 1.0, "the old scene's exit fades but keeps moving");
        }
    }
}
