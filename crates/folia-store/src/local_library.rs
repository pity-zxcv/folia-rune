//! Local-library behaviour settings (`local_library.toml`): online metadata auto-match
//! switches. The folder auto-scan switch lives in `home.toml` (`local_library_auto_scan`).

use serde::{Deserialize, Serialize};

use crate::Domain;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalLibrarySettings {
    /// `local_library_auto_match_lyrics`, default true.
    #[serde(default = "default_true")]
    pub auto_match_lyrics: bool,
    /// `local_library_auto_match_title`, default true.
    #[serde(default = "default_true")]
    pub auto_match_title: bool,
    /// `local_library_auto_match_artists`, default true.
    pub auto_match_artists: bool,
    /// `local_library_auto_match_album`, default true.
    pub auto_match_album: bool,
    /// `local_library_auto_match_cover`, default true.
    pub auto_match_cover: bool,
}

impl Default for LocalLibrarySettings {
    fn default() -> Self {
        Self {
            auto_match_lyrics: true,
            auto_match_title: true,
            auto_match_artists: true,
            auto_match_album: true,
            auto_match_cover: true,
        }
    }
}

impl LocalLibrarySettings {
    /// Whether any metadata field (title/artist/album/cover) may be filled online.
    pub fn any_metadata_field_on(&self) -> bool {
        self.auto_match_title || self.auto_match_artists || self.auto_match_album || self.auto_match_cover
    }
}

impl Domain for LocalLibrarySettings {
    const FILE: &'static str = "local_library.toml";
    const SCHEMA_VERSION: u32 = 1;
}

#[cfg(test)]
mod tests {
    use super::LocalLibrarySettings;

    #[test]
    fn defaults_all_on_and_partial_toml_keeps_missing_fields_on() {
        let defaults = LocalLibrarySettings::default();
        assert!(defaults.auto_match_lyrics && defaults.auto_match_title && defaults.auto_match_artists);
        assert!(defaults.auto_match_album && defaults.auto_match_cover && defaults.any_metadata_field_on());
        let parsed: LocalLibrarySettings = toml::from_str("auto_match_cover = false\n").unwrap();
        assert!(parsed.auto_match_title);
        assert!(!parsed.auto_match_cover);
        assert!(parsed.any_metadata_field_on());
    }
}
