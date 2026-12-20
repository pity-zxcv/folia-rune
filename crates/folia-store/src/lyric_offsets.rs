// Per-track lyric timing offsets: small personal timing corrections durable across sessions.

use serde::{Deserialize, Serialize};

use crate::Domain;
use crate::ratings::rating_key;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LyricOffset {
    pub key: String,
    pub seconds: f64,
    pub updated_at: i64,
}

impl Default for LyricOffset {
    fn default() -> Self {
        Self { key: String::new(), seconds: 0.0, updated_at: 0 }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LyricOffsets {
    pub tracks: Vec<LyricOffset>,
}

impl Domain for LyricOffsets {
    const FILE: &'static str = "lyric_offsets.toml";
    const SCHEMA_VERSION: u32 = 1;
}

impl LyricOffsets {
    pub fn get(&self, key: &str) -> Option<f64> {
        self.tracks.iter().find(|entry| entry.key == key).map(|entry| entry.seconds)
    }

    /// Sets an offset in seconds. Zero removes the row; implausible or non-finite values are refused.
    pub fn set(&mut self, key: &str, seconds: f64, updated_at: i64) -> bool {
        if key.trim().is_empty() || !seconds.is_finite() || seconds.abs() > 30.0 {
            return false;
        }
        match self.tracks.iter().position(|entry| entry.key == key) {
            Some(index) if seconds == 0.0 => {
                self.tracks.remove(index);
                true
            }
            Some(index) => {
                if self.tracks[index].seconds == seconds {
                    return false;
                }
                self.tracks[index].seconds = seconds;
                self.tracks[index].updated_at = updated_at;
                true
            }
            None if seconds == 0.0 => false,
            None => {
                self.tracks.push(LyricOffset { key: key.to_owned(), seconds, updated_at });
                true
            }
        }
    }

    /// Drops malformed rows and duplicate keys, keeping the newest duplicate.
    pub fn normalized(mut self) -> Self {
        let mut out = Vec::new();
        for entry in self.tracks {
            if entry.key.trim().is_empty()
                || !entry.seconds.is_finite()
                || entry.seconds.abs() > 30.0
                || entry.seconds == 0.0
            {
                continue;
            }
            if let Some(existing) = out.iter_mut().find(|existing: &&mut LyricOffset| existing.key == entry.key) {
                if entry.updated_at >= existing.updated_at {
                    *existing = entry;
                }
            } else {
                out.push(entry);
            }
        }
        self.tracks = out;
        self
    }
}

pub fn lyric_offset_key(track: &folia_core::Track) -> Option<String> {
    rating_key(track)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_set_get_reset_and_validate() {
        let mut offsets = LyricOffsets::default();
        assert!(offsets.set("local:4", 0.25, 10));
        assert_eq!(offsets.get("local:4"), Some(0.25));
        assert!(!offsets.set("local:4", f64::NAN, 11));
        assert!(!offsets.set("local:4", 31.0, 11));
        assert!(offsets.set("local:4", 0.0, 12));
        assert_eq!(offsets.get("local:4"), None);
    }

    #[test]
    fn offsets_toml_round_trip() {
        let mut offsets = LyricOffsets::default();
        offsets.set("local:4", 0.25, 10);
        offsets.set("netease:abc", -0.5, 20);
        let text = toml::to_string(&offsets).expect("serialize");
        let back: LyricOffsets = toml::from_str(&text).expect("parse");
        assert_eq!(back, offsets);
    }

    #[test]
    fn offsets_normalization_drops_bad_rows_and_keeps_newest_duplicate() {
        let offsets = LyricOffsets {
            tracks: vec![
                LyricOffset { key: "a".to_owned(), seconds: 0.25, updated_at: 1 },
                LyricOffset { key: "bad".to_owned(), seconds: f64::NAN, updated_at: 2 },
                LyricOffset { key: "a".to_owned(), seconds: -0.5, updated_at: 3 },
                LyricOffset { key: String::new(), seconds: 0.5, updated_at: 4 },
                LyricOffset { key: "zero".to_owned(), seconds: 0.0, updated_at: 5 },
            ],
        }
        .normalized();
        assert_eq!(offsets.tracks.len(), 1);
        assert_eq!(offsets.get("a"), Some(-0.5));
    }
}
