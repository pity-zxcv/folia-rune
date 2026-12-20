// Immutable model-derived music timelines and the selected effects consumed by a visualizer frame.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnalysisSources {
    pub beats: bool,
    pub stems: bool,
}

impl AnalysisSources {
    pub fn any(self) -> bool {
        self.beats || self.stems
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BeatEvent {
    pub time: f64,
    pub downbeat: bool,
    pub impact: Option<f32>,
    pub rhythmic: Option<bool>,
    /// Low/mid/high band shares of this hit (approximately sum 1), when accents were measured.
    #[serde(default)]
    pub tone_low: Option<f32>,
    #[serde(default)]
    pub tone_mid: Option<f32>,
    #[serde(default)]
    pub tone_high: Option<f32>,
    /// Beats since the last downbeat (0 on the downbeat); absent before the first bar.
    #[serde(default)]
    pub bar_pos: Option<u32>,
    /// Whole-track dynamics scale measured with the accents; repeated on accented events so
    /// the existing event-list analysis contract can carry it without a wrapper type.
    #[serde(default)]
    pub track_scale: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DrumHits {
    pub times: Vec<f64>,
    pub strengths: Vec<f32>,
    /// Kick, snare and hat are 0, 1 and 2 respectively.
    pub kinds: Vec<u8>,
    /// Upstream drumHits.ts: a partial list — one still separating — carries
    /// the time its hits reach. Past it (a seek ahead of the analysis) the
    /// list does not play. `None` for a finished pass (upstream undefined).
    #[serde(default)]
    pub until: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VocalEnvelope {
    pub fps: u32,
    /// Levels beginning at `from`, with one value per frame.
    pub db: Vec<f32>,
    pub top: f32,
    pub onsets: Vec<u32>,
    /// First analysed frame in whole-track coordinates. Onsets use the same coordinate system.
    #[serde(default)]
    pub from: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StemAnalysis {
    /// None when the analysed stem has too little drum coverage to drive rhythmic effects.
    pub drums: Option<DrumHits>,
    pub vocal: VocalEnvelope,
}

#[derive(Clone, Copy, Debug)]
pub struct SmartBeat<'a> {
    pub beats: Option<&'a [BeatEvent]>,
    pub drums: Option<&'a DrumHits>,
    pub vocal: Option<&'a VocalEnvelope>,
    pub heard: f64,
    pub rain_strength: f32,
    pub bump_strength: f32,
    /// Jelly, weed, bubble and spotlight, in the original effect's order.
    pub aqua_strength: [f32; 4],
    /// Metaphor's annihilation effect strength, 0 when it does not play.
    pub annihilation_strength: f32,
    /// Pendolo's drumhead effect strengths, plain beat and downbeat, 0 when it does not play.
    pub drumhead_strength: [f32; 2],
    /// Sonnet's 推镜裂光 effect strengths, plain beat and downbeat, 0 when it does not play.
    pub lens_tear_strength: [f32; 2],
    /// Diorama's ripple effect strength, 0 when it does not play.
    pub diorama_strength: f32,
    /// Tempera's 墨染奥行 ink/depth effect strength, 0 when it does not play.
    pub tempera_ink_strength: f32,
    /// Hanabi's 随拍开花 shell strength, 0 when it does not play.
    pub hanabi_beat_bursts_strength: f32,
    /// Hanabi's 随拍推镜 camera-pulse strength, 0 when it does not play.
    pub hanabi_beat_pulse_strength: f32,
    /// Machi's 霓虹随拍 strength, 0 when it does not play.
    pub machi_neon_pulse_strength: f32,
    /// Machi's 鼓点涟漪 strength, 0 when it does not play.
    pub machi_drum_ripple_strength: f32,
    /// Machi's 大屏闪拍 strength, 0 when it does not play.
    pub machi_screen_flash_strength: f32,
    /// Tune's 角色随拍 strength, 0 when it does not play.
    pub tune_actor_beat_strength: f32,
    /// Whether Tune's 角色随拍 effect itself is enabled. Strength alone cannot
    /// distinguish "off" from a playing strength of zero; upstream does.
    pub tune_actor_beat_playing: bool,
}

impl Default for SmartBeat<'_> {
    fn default() -> Self {
        Self {
            beats: None,
            drums: None,
            vocal: None,
            heard: 0.0,
            rain_strength: 1.0,
            bump_strength: 1.0,
            aqua_strength: [0.0; 4],
            annihilation_strength: 0.0,
            drumhead_strength: [0.0; 2],
            lens_tear_strength: [0.0; 2],
            diorama_strength: 0.0,
            tempera_ink_strength: 0.0,
            hanabi_beat_bursts_strength: 0.0,
            hanabi_beat_pulse_strength: 0.0,
            machi_neon_pulse_strength: 0.0,
            machi_drum_ripple_strength: 0.0,
            machi_screen_flash_strength: 0.0,
            tune_actor_beat_strength: 0.0,
            tune_actor_beat_playing: false,
        }
    }
}
