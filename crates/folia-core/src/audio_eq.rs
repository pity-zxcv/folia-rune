// The ten-band equalizer and the sound-effect chain, as the original's `audioEqualizer.ts` and `audioEffects.ts` define them.

use serde::{Deserialize, Serialize};

/// The ten band frequencies in Hz (`AUDIO_EQUALIZER_BANDS`).
pub const EQUALIZER_FREQUENCIES: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
/// `AUDIO_EQUALIZER_MIN_GAIN_DB` and `AUDIO_EQUALIZER_MAX_GAIN_DB`.
pub const EQUALIZER_MIN_GAIN_DB: f32 = -12.0;
pub const EQUALIZER_MAX_GAIN_DB: f32 = 12.0;
/// The Q every band uses (`audioEqualizerGraph.ts`).
pub const EQUALIZER_Q: f32 = 1.4;

/// The filter shape of a band: the first is a low shelf, the last a high shelf, the rest peaking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BandShape {
    LowShelf,
    Peaking,
    HighShelf,
}

impl BandShape {
    pub fn of(index: usize) -> BandShape {
        if index == 0 {
            BandShape::LowShelf
        } else if index + 1 == EQUALIZER_FREQUENCIES.len() {
            BandShape::HighShelf
        } else {
            BandShape::Peaking
        }
    }
}

/// `AudioEffectSettings`, in signal-flow order.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioEffects {
    pub highpass: f32,
    pub lowpass: f32,
    pub drive: f32,
    pub crush: f32,
    pub wow: f32,
    pub noise: f32,
    pub width: f32,
    pub space: f32,
    pub punch: f32,
}

impl Default for AudioEffects {
    fn default() -> Self {
        Self {
            highpass: 20.0,
            lowpass: 20000.0,
            drive: 0.0,
            crush: 0.0,
            wow: 0.0,
            noise: 0.0,
            width: 1.0,
            space: 0.0,
            punch: 0.0,
        }
    }
}

impl AudioEffects {
    /// Neutral values or in-range ones (`normalizeAudioEffects`).
    pub fn clamped(self) -> Self {
        let linear = |value: f32| if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
        Self {
            highpass: if self.highpass.is_finite() { self.highpass.clamp(20.0, 2000.0) } else { 20.0 },
            lowpass: if self.lowpass.is_finite() { self.lowpass.clamp(500.0, 20000.0) } else { 20000.0 },
            drive: linear(self.drive),
            crush: linear(self.crush),
            wow: linear(self.wow),
            noise: linear(self.noise),
            width: if self.width.is_finite() { self.width.clamp(0.0, 2.0) } else { 1.0 },
            space: linear(self.space),
            punch: linear(self.punch),
        }
    }
}

/// One custom slot's curve and effects.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EqualizerSlot {
    #[serde(default)]
    pub gains: [f32; 10],
    #[serde(default)]
    pub effects: AudioEffects,
}

impl Default for EqualizerSlot {
    fn default() -> Self {
        Self { gains: [0.0; 10], effects: AudioEffects::default() }
    }
}

/// The curve one mod placed over the listener's own sound (Folium 1.7). The base is
/// the listener-owned preset/gains/effects at the moment it was applied; a curve whose
/// base no longer matches is stale exactly as upstream's stored-curve startup check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqualizerModCurve {
    pub mod_id: String,
    pub mod_name: String,
    pub gains: [f32; 10],
    pub base_preset: String,
    pub base_gains: [f32; 10],
    pub base_effects: AudioEffects,
}

impl Default for EqualizerModCurve {
    fn default() -> Self {
        Self {
            mod_id: String::new(),
            mod_name: String::new(),
            gains: [0.0; 10],
            base_preset: "flat".to_owned(),
            base_gains: [0.0; 10],
            base_effects: AudioEffects::default(),
        }
    }
}

/// `audio_equalizer_settings`: the switch, the curve, the chosen sound and both custom slots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqualizerSettings {
    pub enabled: bool,
    pub gains: [f32; 10],
    pub preset: String,
    pub effects: AudioEffects,
    pub custom_slots: [EqualizerSlot; 2],
    /// The persistent mod curve record. Upstream stores it beside the settings under
    /// its own versioned key; the rune settings document carries the same data inline.
    pub mod_curve: Option<EqualizerModCurve>,
    /// Runtime-only hold while the owning mod is disabled or absent. Upstream explicitly
    /// does not save this bit; it is recomputed from the mod list on every start.
    #[serde(skip)]
    pub mod_curve_suspended: bool,
}

impl Default for EqualizerSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            gains: [0.0; 10],
            preset: "flat".to_owned(),
            effects: AudioEffects::default(),
            custom_slots: [EqualizerSlot::default(); 2],
            mod_curve: None,
            mod_curve_suspended: false,
        }
    }
}

impl EqualizerSettings {
    /// Ten gains clamped to ±12 dB, with anything unreadable at 0.
    pub fn normalized_gains(gains: &[f32]) -> [f32; 10] {
        let mut out = [0.0; 10];
        for (index, slot) in out.iter_mut().enumerate() {
            *slot = gains.get(index).copied().filter(|gain| gain.is_finite()).unwrap_or(0.0);
            *slot = slot.clamp(EQUALIZER_MIN_GAIN_DB, EQUALIZER_MAX_GAIN_DB);
        }
        out
    }

    pub fn clamped(mut self) -> Self {
        self.gains = Self::normalized_gains(&self.gains);
        self.effects = self.effects.clamped();
        for slot in &mut self.custom_slots {
            slot.gains = Self::normalized_gains(&slot.gains);
            slot.effects = slot.effects.clamped();
        }
        if preset(self.preset.as_str()).is_none() && !self.preset.starts_with("custom") {
            self.preset = "custom1".to_owned();
        }
        if let Some(curve) = &mut self.mod_curve {
            curve.gains = Self::normalized_mod_curve_gains(&curve.gains);
            curve.base_gains = Self::normalized_gains(&curve.base_gains);
            curve.base_effects = curve.base_effects.clamped();
        }
        let stale_curve = self.mod_curve.as_ref().is_some_and(|curve| curve.mod_id.is_empty() || !self.is_same_own_sound(curve));
        if stale_curve {
            self.mod_curve = None;
            self.mod_curve_suspended = false;
        }
        self
    }

    /// A mod's gains as the host keeps them: ten bands, missing bands zero, clamped
    /// to the window's ±12 dB and rounded to 0.1 dB. Negative zero reads as zero.
    pub fn normalized_mod_curve_gains(gains: &[f32]) -> [f32; 10] {
        let mut out = Self::normalized_gains(gains);
        for gain in &mut out {
            *gain = (*gain * 10.0).round() / 10.0;
            if *gain == 0.0 {
                *gain = 0.0;
            }
        }
        out
    }

    /// Whether the listener-owned sound still is the sound a curve went on over. The
    /// processing switch is deliberately not part of upstream's comparison.
    pub fn is_same_own_sound(&self, curve: &EqualizerModCurve) -> bool {
        self.preset == curve.base_preset && self.gains == curve.base_gains && self.effects == curve.base_effects
    }

    /// The gains actually heard after the mod-curve overlay and its suspension bit.
    pub fn heard_gains(&self) -> [f32; 10] {
        match &self.mod_curve {
            Some(curve) if !self.mod_curve_suspended => curve.gains,
            _ => self.gains,
        }
    }
}

/// A built-in sound: its curve and its effects (`AUDIO_SOUND_PRESETS`).
#[derive(Debug, Clone, Copy)]
pub struct SoundPreset {
    pub id: &'static str,
    pub gains: [f32; 10],
    pub effects: AudioEffects,
}

/// The six built-in sounds, in the original's order (`AUDIO_SOUND_PRESET_IDS`).
pub const SOUND_PRESETS: [SoundPreset; 6] = [
    SoundPreset { id: "flat", gains: [0.0; 10], effects: AudioEffects::DEFAULT_NEUTRAL },
    SoundPreset {
        id: "lofi",
        gains: [-4.0, -2.0, 0.0, 2.0, 3.0, 2.0, 0.0, -3.0, -7.0, -10.0],
        effects: AudioEffects {
            highpass: 90.0,
            lowpass: 6000.0,
            drive: 0.28,
            crush: 0.45,
            wow: 0.32,
            noise: 0.22,
            width: 0.7,
            space: 0.16,
            punch: 0.4,
        },
    },
    SoundPreset {
        id: "radio",
        gains: [-12.0, -8.0, -3.0, 2.0, 4.0, 4.0, 2.0, -3.0, -8.0, -12.0],
        effects: AudioEffects {
            highpass: 420.0,
            lowpass: 3800.0,
            drive: 0.42,
            crush: 0.3,
            wow: 0.1,
            noise: 0.2,
            width: 0.12,
            space: 0.0,
            punch: 0.6,
        },
    },
    SoundPreset {
        id: "hall",
        gains: [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0],
        effects: AudioEffects {
            lowpass: 16000.0,
            width: 1.3,
            space: 0.55,
            punch: 0.15,
            ..AudioEffects::DEFAULT_NEUTRAL
        },
    },
    SoundPreset {
        id: "vocal",
        gains: [-2.0, -1.0, 0.0, 2.0, 4.0, 4.0, 3.0, 1.0, 0.0, -1.0],
        effects: AudioEffects {
            highpass: 110.0,
            width: 0.9,
            space: 0.08,
            punch: 0.35,
            ..AudioEffects::DEFAULT_NEUTRAL
        },
    },
    SoundPreset {
        id: "bass",
        gains: [6.0, 5.0, 3.0, 1.0, 0.0, -1.0, -1.0, 0.0, 1.0, 2.0],
        effects: AudioEffects { drive: 0.1, width: 1.15, punch: 0.45, ..AudioEffects::DEFAULT_NEUTRAL },
    },
];

impl AudioEffects {
    const DEFAULT_NEUTRAL: AudioEffects = AudioEffects {
        highpass: 20.0,
        lowpass: 20000.0,
        drive: 0.0,
        crush: 0.0,
        wow: 0.0,
        noise: 0.0,
        width: 1.0,
        space: 0.0,
        punch: 0.0,
    };
}

pub fn preset(id: &str) -> Option<SoundPreset> {
    SOUND_PRESETS.iter().copied().find(|preset| preset.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mod_curve_normalization_matches_the_upstream_window_shape() {
        let gains = EqualizerSettings::normalized_mod_curve_gains(&[12.4, -12.4, 1.26, -0.04]);
        assert_eq!(gains[0], 12.0);
        assert_eq!(gains[1], -12.0);
        assert_eq!(gains[2], 1.3);
        assert_eq!(gains[3], 0.0);
        assert_eq!(gains[9], 0.0);
    }

    #[test]
    fn stale_mod_curve_is_dropped_while_a_matching_one_overlays_only_gains() {
        let mut settings = EqualizerSettings { enabled: true, gains: [1.0; 10], preset: "vocal".to_owned(), ..EqualizerSettings::default() };
        let curve = EqualizerModCurve {
            mod_id: "eq.mod".to_owned(),
            mod_name: "EQ".to_owned(),
            gains: [2.0; 10],
            base_preset: settings.preset.clone(),
            base_gains: settings.gains,
            base_effects: settings.effects,
        };
        settings.mod_curve = Some(curve);
        assert_eq!(settings.heard_gains()[0], 2.0);
        settings.mod_curve_suspended = true;
        assert_eq!(settings.heard_gains()[0], 1.0);
        settings.mod_curve_suspended = false;
        let clamped = settings.clone().clamped();
        assert!(clamped.mod_curve.is_some());
        let mut changed = settings;
        changed.effects.width = 0.7;
        assert!(changed.clamped().mod_curve.is_none());
    }
}
