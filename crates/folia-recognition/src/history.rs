// Small local recognition history (`recognized.json`). It contains metadata only, never audio.

use crate::capture::Source;
use crate::shazam::Song;
use folia_core::Track;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const LIMIT: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HistoryEntry {
    pub song: Song,
    /// Catalog track when one was found; `None` means metadata-only fallback.
    pub track: Option<Track>,
    pub system_audio: bool,
    pub recognized_at: i64,
    #[serde(default)]
    pub last_source: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct History {
    #[serde(default)]
    pub entries: Vec<HistoryEntry>,
}

impl folia_store::Domain for History {
    const FILE: &'static str = "recognized.toml";
    const SCHEMA_VERSION: u32 = 1;
}

impl History {
    pub fn add(&mut self, mut entry: HistoryEntry) {
        let title = crate::matching::folded(&entry.song.title);
        let artist = crate::matching::folded(&entry.song.artist);
        self.entries.retain(|old| {
            crate::matching::folded(&old.song.title) != title || crate::matching::folded(&old.song.artist) != artist
        });
        entry.recognized_at =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64);
        self.entries.insert(0, entry);
        self.entries.truncate(LIMIT);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|body| serde_json::from_str(&body).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        let body = serde_json::to_string_pretty(self).map_err(|err| err.to_string())?;
        let temporary = temporary_path(path);
        std::fs::write(&temporary, body).map_err(|err| err.to_string())?;
        std::fs::rename(&temporary, path).map_err(|err| err.to_string())
    }
}

fn temporary_path(path: &Path) -> PathBuf {
    let mut out = path.as_os_str().to_owned();
    out.push(".tmp");
    out.into()
}

pub fn entry(song: Song, track: Option<Track>, source: Source) -> HistoryEntry {
    HistoryEntry { song, track, system_audio: source == Source::System, recognized_at: 0, last_source: None }
}
