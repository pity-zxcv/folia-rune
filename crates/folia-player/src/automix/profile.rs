// The player-side copy of the measured transition evidence used by the automix decision layer.

/// Key estimate for one region of a track. `key` is -1 when no key could be estimated.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct KeyEstimate {
    pub key: i32,
    pub major: bool,
    pub confidence: f64,
}

/// The transition evidence one track carries, mirroring the browser player's profile version 10.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TrackProfile {
    pub partial: bool,
    pub duration: f64,
    pub lead_in: f64,
    pub vocal_start: Option<f64>,
    pub section_start: Option<f64>,
    pub sections: Vec<f64>,
    pub lead_out: Option<f64>,
    pub body_out: Option<f64>,
    pub starts_hot: bool,
    pub ends_hot: Option<bool>,
    pub intro_slope: f64,
    pub outro_slope: Option<f64>,
    pub loudness: f64,
    pub program_loudness: Option<f64>,
    pub peak: Option<f64>,
    pub head_db: f64,
    pub tail_db: Option<f64>,
    pub intro_tone: [f64; 3],
    pub outro_tone: Option<[f64; 3]>,
    pub bpm: Option<f64>,
    pub outro_bpm: Option<f64>,
    pub beat_offset: f64,
    pub downbeat_offset: Option<f64>,
    pub head_downbeat_offset: Option<f64>,
    pub beats_per_bar: u32,
    pub key: i32,
    pub major: bool,
    pub key_confidence: f64,
    pub intro_key: KeyEstimate,
    pub outro_key: Option<KeyEstimate>,
}

impl TrackProfile {
    /// Profile of a track about which nothing rhythmic or tonal is known yet.
    pub fn unknown(duration: f64) -> Self {
        Self {
            partial: true,
            duration,
            lead_in: 0.0,
            vocal_start: None,
            section_start: None,
            sections: Vec::new(),
            lead_out: None,
            body_out: None,
            starts_hot: false,
            ends_hot: None,
            intro_slope: 0.0,
            outro_slope: None,
            loudness: -14.0,
            program_loudness: None,
            peak: None,
            head_db: -14.0,
            tail_db: None,
            intro_tone: [1.0 / 3.0; 3],
            outro_tone: None,
            bpm: None,
            outro_bpm: None,
            beat_offset: 0.0,
            downbeat_offset: None,
            head_downbeat_offset: None,
            beats_per_bar: 4,
            key: -1,
            major: true,
            key_confidence: 0.0,
            intro_key: KeyEstimate::default(),
            outro_key: None,
        }
    }

    /// The settled tempo, accepting the outro measurement only when it is the same pulse octave-folded.
    pub fn settled_bpm(&self) -> Option<f64> {
        super::musical_time::settled_bpm(self.bpm, self.outro_bpm)
    }
}
