// Remembered tempo measurements for online tracks, keyed by provider song id.

use std::collections::BTreeMap;

use folia_core::{OnlineId, Track};
use serde::{Deserialize, Serialize};

use crate::Domain;

const MAX_TEMPI: usize = 2048;

/// One measured online-track tempo. Zero means audio was inspected but no steady beat was found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnlineTempo {
    pub bpm: f32,
    pub confidence: f32,
    pub measured_at: i64,
}

/// Durable online tempo memory in `online_tempos.toml`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnlineTempos {
    pub entries: BTreeMap<String, OnlineTempo>,
}

impl Domain for OnlineTempos {
    const FILE: &'static str = "online_tempos.toml";
    const SCHEMA_VERSION: u32 = 1;
}

impl OnlineTempos {
    pub fn key(online: &OnlineId) -> String {
        format!("{}:{}", online.provider, online.id)
    }

    pub fn get(&self, online: &OnlineId) -> Option<OnlineTempo> {
        self.entries.get(&Self::key(online)).copied()
    }

    /// Saves a finite measurement, including a zero no-beat answer so it is not repeated every play.
    pub fn record(&mut self, online: &OnlineId, bpm: f64, confidence: f64, now: i64) {
        let bpm = if bpm.is_finite() { bpm.clamp(0.0, 999.0) as f32 } else { 0.0 };
        let confidence = if confidence.is_finite() { confidence.clamp(0.0, 1.0) as f32 } else { 0.0 };
        self.entries.insert(Self::key(online), OnlineTempo { bpm, confidence, measured_at: now });
        while self.entries.len() > MAX_TEMPI {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by(|(a_key, a), (b_key, b)| a.measured_at.cmp(&b.measured_at).then_with(|| a_key.cmp(b_key)))
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }

    /// Applies remembered positive tempi to online tracks. Returns whether any track changed.
    pub fn apply(&self, tracks: &mut [Track]) -> bool {
        let mut changed = false;
        for track in tracks {
            if track.bpm.is_some() {
                continue;
            }
            let Some(online) = &track.online else { continue };
            if let Some(tempo) = self.get(online).filter(|tempo| tempo.bpm > 0.0) {
                track.bpm = Some(tempo.bpm);
                changed = true;
            }
        }
        changed
    }
}
