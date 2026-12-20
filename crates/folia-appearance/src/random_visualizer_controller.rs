use crate::pick_random_visualizer_mode_with;

#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingChoice {
    song_id: Option<String>,
    from: String,
    modes: Vec<String>,
    modes_identity: u64,
}

/// Stateful decision model of `useRandomVisualizerMode`: the React effect timer/render shell is a
/// host boundary, while song-change observation, pending-choice reuse and pool membership are exact.
#[derive(Default)]
pub struct RandomVisualizerModeController {
    observed_song_id: Option<String>,
    pending_choice: Option<PendingChoice>,
}

impl RandomVisualizerModeController {
    /// Applies one upstream effect pass. Returns `Some((mode, options))` when upstream would call
    /// `setVisualizerMode(mode, { notify: false, preserveRandom: true })`.
    pub fn apply_effect(
        &mut self,
        song_id: Option<&str>,
        enabled: bool,
        visualizer_mode: &str,
        modes: &[String],
        modes_identity: u64,
        random: impl FnMut() -> f64,
    ) -> Option<String> {
        if !enabled {
            self.observed_song_id = song_id.map(str::to_owned);
            self.pending_choice = None;
            return None;
        }

        let song_changed =
            song_id.is_some() && self.observed_song_id.is_some() && self.observed_song_id.as_deref() != song_id;
        if let Some(song_id) = song_id {
            self.observed_song_id = Some(song_id.to_owned());
        }

        if !song_changed && modes.iter().any(|mode| mode == visualizer_mode) {
            self.pending_choice = None;
            return None;
        }

        let pending = PendingChoice {
            song_id: song_id.map(str::to_owned),
            from: visualizer_mode.to_owned(),
            modes: modes.to_vec(),
            modes_identity,
        };
        if self.pending_choice.as_ref() == Some(&pending) {
            return None;
        }
        self.pending_choice = Some(pending);

        let next_mode = pick_random_visualizer_mode_with(modes, visualizer_mode, random);
        if next_mode == visualizer_mode { None } else { Some(next_mode) }
    }
}

/// The exact upstream options object passed with every hook-initiated mode write.
pub fn random_visualizer_mode_write_options() -> serde_json::Value {
    serde_json::json!({"notify":false,"preserveRandom":true})
}
