// Timed lyrics shared by the parsers, the player UI and the visualizers; all times are in seconds.

use serde::{Deserialize, Serialize};

/// Alternate tracks displayed inside lyric styles. The shared overlay has its own row layout.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubtitleContentMode {
    #[default]
    Translation,
    Romanization,
    Both,
    None,
}

impl SubtitleContentMode {
    pub fn single(self, line: &Line) -> Option<&str> {
        match self {
            Self::Translation | Self::Both => line.alternate_text("translation"),
            Self::Romanization => line.alternate_text("romanization"),
            Self::None => None,
        }
    }
}

fn alternate_text<'a>(direct: Option<&'a str>, texts: Option<&'a [LyricAlternateText]>, role: &str) -> Option<&'a str> {
    direct.map(str::trim).filter(|text| !text.is_empty()).or_else(|| {
        texts?.iter().find(|entry| entry.role == role && !entry.text.trim().is_empty()).map(|entry| entry.text.trim())
    })
}

/// Text of the interlude placeholder line inserted into long instrumental gaps.
pub const INTERLUDE_TEXT: &str = "......";

/// Ruby annotation timing attached to a TTML syllable, in seconds on the lyric clock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricRuby {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

/// One timed syllable inside a word. Times are absolute seconds on the lyric clock, not word-relative offsets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricSyllable {
    pub text: String,
    pub start: f64,
    pub end: f64,
    #[serde(default)]
    pub ends_with_space: Option<bool>,
    #[serde(default)]
    pub ruby: Option<Vec<LyricRuby>>,
    #[serde(default)]
    pub obscene: Option<bool>,
    #[serde(default)]
    pub empty_beat: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start: f64,
    pub end: f64,
    /// TTML syllable subspans when the source distinguishes them from whole words.
    #[serde(default)]
    pub syllables: Option<Vec<LyricSyllable>>,
}

/// A role-tagged subtitle track carried inside the lyric document itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricAlternateText {
    pub role: String,
    #[serde(default)]
    pub language: Option<String>,
    pub text: String,
    #[serde(default)]
    pub syllables: Option<Vec<LyricSyllable>>,
}

/// An independently timed TTML background voice carried by its main line.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BackgroundVocal {
    pub words: Vec<Word>,
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub translation: Option<String>,
    pub romanization: Option<String>,
    #[serde(default)]
    pub alternate_texts: Option<Vec<LyricAlternateText>>,
    #[serde(default)]
    pub agent_id: Option<String>,
}

impl BackgroundVocal {
    pub fn alternate_text(&self, role: &str) -> Option<&str> {
        let direct = if role == "translation" { self.translation.as_deref() } else { self.romanization.as_deref() };
        alternate_text(direct, self.alternate_texts.as_deref(), role)
    }

    pub fn alternate(&self, mode: SubtitleContentMode) -> Option<&str> {
        match mode {
            SubtitleContentMode::Translation | SubtitleContentMode::Both => self.alternate_text("translation"),
            SubtitleContentMode::Romanization => self.alternate_text("romanization"),
            SubtitleContentMode::None => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub words: Vec<Word>,
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub translation: Option<String>,
    pub romanization: Option<String>,
    /// Inline role-tagged subtitle tracks. Direct translation/romanization win over these for compatibility.
    #[serde(default)]
    pub alternate_texts: Option<Vec<LyricAlternateText>>,
    /// User-saved fine word boundaries whose concatenation must equal `text`; wins over automatic segmentation.
    #[serde(default, alias = "wordSegments")]
    pub word_segments: Option<Vec<String>>,
    /// Automatically derived word boundaries used when `word_segments` is absent.
    #[serde(default, alias = "autoWordSegments")]
    pub auto_word_segments: Option<Vec<String>>,
    /// The TTML `itunes:song-part` of the line's `<div>`, such as `Verse` or `Chorus`.
    #[serde(default)]
    pub song_part: Option<String>,
    /// 1-based index of the TTML `<body>` child (`<div>` or `<p>`) holding the line.
    #[serde(default)]
    pub block_index: Option<u32>,
    /// The song part is `chorus`.
    #[serde(default)]
    pub is_chorus: bool,
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub background_vocals: Vec<BackgroundVocal>,
}

impl Line {
    pub fn is_interlude(&self) -> bool {
        self.text == INTERLUDE_TEXT
    }

    /// Direct subtitle field first, then the first nonempty role-tagged inline track (`alternateText.ts`).
    pub fn alternate_text(&self, role: &str) -> Option<&str> {
        let direct = if role == "translation" { self.translation.as_deref() } else { self.romanization.as_deref() };
        alternate_text(direct, self.alternate_texts.as_deref(), role)
    }
}

/// A stretch of the song a platform marks as chorus, in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChorusRange {
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Lyrics {
    pub lines: Vec<Line>,
    pub title: Option<String>,
    pub artist: Option<String>,
    /// True when the source carried real per-word timing rather than estimated word times.
    pub word_timed: bool,
}

impl Lyrics {
    /// Index of the line sung at `time`: the last line that has started, if any.
    pub fn line_at(&self, time: f64) -> Option<usize> {
        self.lines.partition_point(|line| line.start <= time).checked_sub(1)
    }
}
