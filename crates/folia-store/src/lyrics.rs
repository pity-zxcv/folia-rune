// Lyrics lookup, timing and filtering preferences (`lyrics.toml`).

use serde::{Deserialize, Serialize};

use crate::Domain;

fn default_true() -> bool { true }

fn default_staff_policy() -> String { "smart".to_owned() }
fn default_staff_absorb() -> String { "off".to_owned() }
fn default_staff_dwell() -> f64 { 1.5 }

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LocalLyricsPriority {
    #[default]
    Local,
    Online,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum LocalLyricFormat {
    #[default]
    Lrc,
    Vtt,
    Ttml,
    Qrc,
    Yrc,
    Krc,
}

impl LocalLyricFormat {
    pub const ALL: [Self; 6] = [Self::Lrc, Self::Vtt, Self::Ttml, Self::Qrc, Self::Yrc, Self::Krc];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Lrc => "lrc",
            Self::Vtt => "vtt",
            Self::Ttml => "ttml",
            Self::Qrc => "qrc",
            Self::Yrc => "yrc",
            Self::Krc => "krc",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LyricsSettings {
    /// `auto_use_best_lyric`: search ranked lyric sources by itself when no manual source was chosen.
    pub auto_use_best_lyric: bool,
    /// `preferred_alternative_lyric_source_v2`; QQ is the original default because its match quality is strongest.
    pub preferred_alternative_source: String,
    /// `keep_provider_word_timing`: do not replace platform word-timed lyrics with line-timed alternatives.
    pub keep_provider_word_timing: bool,
    /// `local_lyrics_priority`: whether sidecar/embedded or matched online lyrics come first for local songs.
    pub local_priority: LocalLyricsPriority,
    /// `local_lyric_format_order`; `.fia` always outranks every sidecar format and is not orderable.
    pub local_format_order: Vec<LocalLyricFormat>,
    /// `global_lyric_timeline_offset` in milliseconds, clamped to ±2000 by the UI.
    pub global_timeline_offset_ms: i32,
    /// Serialized `lyric_filter_regex` rules. The detailed rule editor is not part of this first page pass.
    pub filter_rules_json: String,
    /// `lyric_title_credit_filter`: whether opening title/credit lines are filtered.
    pub title_credit_filter: bool,
    /// `lyric_staff_policy`: how the opening credit block is handled —
    /// keep / smart (the time-budget decision) / hide. Upstream cycles
    /// keep → smart → hide.
    #[serde(default = "default_staff_policy")]
    pub staff_policy: String,
    /// `lyric_staff_absorb_mode`: neighbouring short lines folded into the
    /// block — off / before / both, cycled in that order upstream.
    #[serde(default = "default_staff_absorb")]
    pub staff_absorb_mode: String,
    /// `lyric_staff_min_dwell_seconds`, clamped 0.6..=4 upstream.
    #[serde(default = "default_staff_dwell")]
    pub staff_min_dwell_seconds: f64,
    /// `auto_ai_lyric_segmentation`.
    pub auto_ai_segmentation: bool,
    /// `LYRIC_API_ENABLED`: serve the sanitized current-lyrics snapshot on
    /// 127.0.0.1:32109 for trusted local clients. Default off, upstream-exact.
    #[serde(default)]
    pub lyric_api_enabled: bool,
    /// `lyric_fallback_enabled` (upstream reads `lyric_fallback_enabled`, default on).
    #[serde(default = "default_true")]
    pub lyric_fallback_enabled: bool,
}

impl Default for LyricsSettings {
    fn default() -> Self {
        Self {
            auto_use_best_lyric: true,
            preferred_alternative_source: "qq".to_string(),
            keep_provider_word_timing: true,
            local_priority: LocalLyricsPriority::Local,
            local_format_order: LocalLyricFormat::ALL.to_vec(),
            global_timeline_offset_ms: 0,
            filter_rules_json: String::new(),
            title_credit_filter: true,
            auto_ai_segmentation: false,
            lyric_api_enabled: false,
            lyric_fallback_enabled: true,
            staff_policy: default_staff_policy(),
            staff_absorb_mode: default_staff_absorb(),
            staff_min_dwell_seconds: default_staff_dwell(),
        }
    }
}

impl LyricsSettings {
    pub fn normalized(mut self) -> Self {
        self.global_timeline_offset_ms = self.global_timeline_offset_ms.clamp(-2000, 2000);
        // Upstream LYRIC_STAFF_MIN_DWELL_RANGE.
        self.staff_min_dwell_seconds = self.staff_min_dwell_seconds.clamp(0.6, 4.0);
        let mut order = Vec::with_capacity(LocalLyricFormat::ALL.len());
        for format in self.local_format_order {
            if !order.contains(&format) {
                order.push(format);
            }
        }
        for format in LocalLyricFormat::ALL {
            if !order.contains(&format) {
                order.push(format);
            }
        }
        self.local_format_order = order;
        if !matches!(self.preferred_alternative_source.as_str(), "amll" | "qq" | "kugou") {
            self.preferred_alternative_source = "qq".to_string();
        }
        self
    }
}

impl Domain for LyricsSettings {
    const FILE: &'static str = "lyrics.toml";
    const SCHEMA_VERSION: u32 = 1;
}
