//! Port of `library/core/foliaPlaylist/foliaPlaylistAvailability.ts`: whether
//! a Folia aggregate-playlist entry's source is still there. Songs are
//! serde_json Values, `get_playback_source_ref` resolves the source (legacy
//! snapshots without `sourceRef` included); the deps are host-assembled.

use serde_json::Value;

use crate::playback_guards::{get_playback_source_ref, property_value};
use crate::js_string;

/// `FoliaEntryAvailability` — the states of one entry's source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FoliaEntryAvailability {
    Available,
    SourceOff { source_id: String },
    SourceMissing { source_id: String },
    LocalMissing,
    NavidromeUnconfigured,
}

impl FoliaEntryAvailability {
    pub fn state(&self) -> &'static str {
        match self {
            FoliaEntryAvailability::Available => "available",
            FoliaEntryAvailability::SourceOff { .. } => "source-off",
            FoliaEntryAvailability::SourceMissing { .. } => "source-missing",
            FoliaEntryAvailability::LocalMissing => "local-missing",
            FoliaEntryAvailability::NavidromeUnconfigured => "navidrome-unconfigured",
        }
    }

    /// `SOURCE_REASON_KEYS` of the service adapter: the i18n key of the
    /// small row label for an unavailable entry.
    pub fn reason_key(&self) -> Option<&'static str> {
        match self {
            FoliaEntryAvailability::Available => None,
            FoliaEntryAvailability::SourceOff { .. } => Some("foliaPlaylist.sourceOff"),
            FoliaEntryAvailability::SourceMissing { .. } => Some("foliaPlaylist.sourceMissing"),
            FoliaEntryAvailability::LocalMissing => Some("foliaPlaylist.localMissing"),
            FoliaEntryAvailability::NavidromeUnconfigured => Some("foliaPlaylist.navidromeUnconfigured"),
        }
    }
}

/// `FoliaEntryAvailabilityDeps` — what the judgement asks the host.
pub struct FoliaEntryAvailabilityDeps<'a> {
    pub has_local_song: &'a dyn Fn(&str) -> bool,
    /// The source's mod is installed and loaded.
    pub is_source_registered: &'a dyn Fn(&str) -> bool,
    /// The source is enabled in 「设置 → 音源」 (neither off nor matching-only).
    pub is_source_switched_on: &'a dyn Fn(&str) -> bool,
    pub is_navidrome_configured: &'a dyn Fn() -> bool,
}

/// `resolveFoliaEntryAvailability`: the entry is available when its source
/// is there. The switch is checked before registration — a switched-off
/// source mod never loads, so it never registers.
pub fn resolve_folia_entry_availability(
    song: &Value,
    deps: &FoliaEntryAvailabilityDeps,
) -> FoliaEntryAvailability {
    let source = get_playback_source_ref(song);
    let kind = property_value(Some(&source), "kind").and_then(Value::as_str).unwrap_or("");
    match kind {
        "local" => {
            let media_id = js_string(property_value(Some(&source), "mediaId"));
            if (deps.has_local_song)(&media_id) {
                FoliaEntryAvailability::Available
            } else {
                FoliaEntryAvailability::LocalMissing
            }
        }
        "navidrome" => {
            if (deps.is_navidrome_configured)() {
                FoliaEntryAvailability::Available
            } else {
                FoliaEntryAvailability::NavidromeUnconfigured
            }
        }
        "online" => {
            let source_id = js_string(property_value(Some(&source), "providerId"));
            if !(deps.is_source_switched_on)(&source_id) {
                return FoliaEntryAvailability::SourceOff { source_id };
            }
            if !(deps.is_source_registered)(&source_id) {
                return FoliaEntryAvailability::SourceMissing { source_id };
            }
            FoliaEntryAvailability::Available
        }
        _ => FoliaEntryAvailability::Available,
    }
}

/// `filterPlayableFoliaEntries` — the entries that can play, order unchanged.
pub fn filter_playable_folia_entries(
    songs: &[Value],
    deps: &FoliaEntryAvailabilityDeps,
) -> Vec<Value> {
    songs
        .iter()
        .filter(|song| {
            resolve_folia_entry_availability(song, deps) == FoliaEntryAvailability::Available
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn deps<'a>(
        has_local: &'a dyn Fn(&str) -> bool,
        registered: &'a dyn Fn(&str) -> bool,
        switched_on: &'a dyn Fn(&str) -> bool,
        navidrome: &'a dyn Fn() -> bool,
    ) -> FoliaEntryAvailabilityDeps<'a> {
        FoliaEntryAvailabilityDeps {
            has_local_song: has_local,
            is_source_registered: registered,
            is_source_switched_on: switched_on,
            is_navidrome_configured: navidrome,
        }
    }

    fn online_song() -> Value {
        json!({"id": 1, "sourceRef": {"kind": "online", "providerId": "lxmusic", "mediaId": "1"}})
    }

    fn local_song() -> Value {
        json!({"id": 1, "sourceRef": {"kind": "local", "mediaId": "a"}})
    }

    fn navidrome_song() -> Value {
        json!({"id": 1, "sourceRef": {"kind": "navidrome", "mediaId": "n"}})
    }

    #[test]
    fn available_when_source_is_there() {
        let d = deps(&|_| true, &|_| true, &|_| true, &|| true);
        for song in [online_song(), local_song(), navidrome_song()] {
            assert_eq!(resolve_folia_entry_availability(&song, &d), FoliaEntryAvailability::Available);
        }
    }

    #[test]
    fn switched_off_differs_from_unregistered() {
        let off = deps(&|_| true, &|_| false, &|_| false, &|| true);
        assert_eq!(
            resolve_folia_entry_availability(&online_song(), &off),
            FoliaEntryAvailability::SourceOff { source_id: "lxmusic".into() }
        );
        let missing = deps(&|_| true, &|_| false, &|_| true, &|| true);
        assert_eq!(
            resolve_folia_entry_availability(&online_song(), &missing),
            FoliaEntryAvailability::SourceMissing { source_id: "lxmusic".into() }
        );
    }

    #[test]
    fn local_missing_and_navidrome_unconfigured() {
        let no_local = deps(&|id| id != "a", &|_| true, &|_| true, &|| true);
        assert_eq!(
            resolve_folia_entry_availability(&local_song(), &no_local),
            FoliaEntryAvailability::LocalMissing
        );
        let no_navi = deps(&|_| true, &|_| true, &|_| true, &|| false);
        assert_eq!(
            resolve_folia_entry_availability(&navidrome_song(), &no_navi),
            FoliaEntryAvailability::NavidromeUnconfigured
        );
    }

    #[test]
    fn legacy_snapshot_without_source_ref() {
        let legacy = json!({"id": 1, "isLocal": true, "localRef": {"songId": "a"}});
        let no_local = deps(&|_| false, &|_| true, &|_| true, &|| true);
        assert_eq!(
            resolve_folia_entry_availability(&legacy, &no_local),
            FoliaEntryAvailability::LocalMissing
        );
    }

    #[test]
    fn playable_filter_keeps_order() {
        let off = deps(&|_| true, &|_| true, &|_| false, &|| true);
        let songs = vec![online_song(), local_song(), navidrome_song()];
        let kept = filter_playable_folia_entries(&songs, &off);
        assert_eq!(kept, vec![local_song(), navidrome_song()]);
    }

    #[test]
    fn reason_keys_match_service_adapter() {
        assert_eq!(FoliaEntryAvailability::Available.reason_key(), None);
        assert_eq!(
            FoliaEntryAvailability::SourceOff { source_id: "x".into() }.reason_key(),
            Some("foliaPlaylist.sourceOff")
        );
        assert_eq!(
            FoliaEntryAvailability::SourceMissing { source_id: "x".into() }.reason_key(),
            Some("foliaPlaylist.sourceMissing")
        );
        assert_eq!(FoliaEntryAvailability::LocalMissing.reason_key(), Some("foliaPlaylist.localMissing"));
        assert_eq!(
            FoliaEntryAvailability::NavidromeUnconfigured.reason_key(),
            Some("foliaPlaylist.navidromeUnconfigured")
        );
    }
}
