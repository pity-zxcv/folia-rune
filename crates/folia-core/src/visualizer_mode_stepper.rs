//! Stateful decision model of `useVisualizerModeStepper`.

use serde_json::{Value, json};

pub const STEP_NOTIFY_DELAY_MS: f64 = 700.0;
pub const RANDOM_VISUALIZER_CHOICE: &str = "__random__";

/// Upstream `stepFrom`: wrap around the ordered choices; an unknown starting point goes to the first.
pub fn visualizer_step_from(from_mode: &str, direction: i32, modes: &[String]) -> String {
    if modes.is_empty() {
        return from_mode.to_owned();
    }
    let Some(index) = modes.iter().position(|mode| mode == from_mode) else {
        return modes[0].clone();
    };
    let len = modes.len() as isize;
    let next = (index as isize + direction.signum() as isize).rem_euclid(len) as usize;
    modes[next].clone()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VisualizerStepAction {
    SelectMode(String),
    EnableRandom,
}

/// Debounced stepping controller. Rendering, translation and the settings store are host boundaries.
pub struct VisualizerModeStepper {
    now_ms: f64,
    notify_deadline: Option<f64>,
}

impl Default for VisualizerModeStepper {
    fn default() -> Self {
        Self { now_ms: 0.0, notify_deadline: None }
    }
}

impl VisualizerModeStepper {
    /// One arrow step. Upstream writes are silent; the final notification is emitted by `advance`.
    pub fn step(
        &mut self,
        direction: i32,
        modes: &[String],
        visualizer_mode: &str,
        random_per_song: bool,
    ) -> Option<VisualizerStepAction> {
        if modes.len() < 2 {
            return None;
        }
        let from = if random_per_song { RANDOM_VISUALIZER_CHOICE } else { visualizer_mode };
        let target = visualizer_step_from(from, direction, modes);
        self.notify_deadline = Some(self.now_ms + STEP_NOTIFY_DELAY_MS);
        Some(if target == RANDOM_VISUALIZER_CHOICE {
            VisualizerStepAction::EnableRandom
        } else {
            VisualizerStepAction::SelectMode(target)
        })
    }

    /// Advances the injected clock. Like upstream, the notification reads the store at firing time,
    /// not the mode targeted when the step was started.
    pub fn advance(
        &mut self,
        elapsed_ms: f64,
        visualizer_mode: &str,
        random_per_song: bool,
        mode_label: impl FnOnce(&str) -> String,
    ) -> Option<Value> {
        self.now_ms += elapsed_ms;
        if self.notify_deadline.is_some_and(|deadline| self.now_ms >= deadline) {
            self.notify_deadline = None;
            let mode = if random_per_song { "ui.visualizerRandom".to_owned() } else { mode_label(visualizer_mode) };
            return Some(json!({
                "type":"info",
                "text":"notifications.visualizerSwitchedTitle",
                "subtitle":format!("notifications.visualizerSwitched:{mode}"),
                "channel":"visualizer-mode",
            }));
        }
        None
    }
}
