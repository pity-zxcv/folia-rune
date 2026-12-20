//! The bravais collection conversion path, upstream `BravaisCollection.tsx`'s projection half:
//! which describe variant a collection's tracks convert with, and the conversion itself into
//! the wall's input rows. `describe_bravais_track` / `describe_bravais_sourced_track` (folia-omni)
//! are upstream's `describeBravaisTrack` / `describeBravaisSourcedTrack`; `BravaisTrackInput`
//! (folia-ui-rune) is what `projectCollectionTracks` consumes. This module is the seam between
//! them the mixed/online collection surface was missing.

use folia_omni::{OnlineMusicProviderRegistry, TrackSourceDeps, describe_bravais_sourced_track, describe_bravais_track};
use folia_ui_rune::bravais::{BravaisTrackDescription, BravaisTrackInput};
use serde_json::Value;

/// Upstream `isFoliaPlaylist`: the mixed-source aggregate playlist is the local playlist with a
/// playlistId — every row's subtitle continues with its source. Anything else (online playlists,
/// albums, ranks) converts with the plain description.
pub fn is_folia_playlist(source: &str, collection_type: &str, playlist_id_present: bool) -> bool {
    source == "local" && collection_type == "playlist" && playlist_id_present
}

fn convert(fields: folia_omni::BravaisTrackFields) -> BravaisTrackDescription {
    // The two shapes are upstream's one `TrackDescription` seen from both crates; the conversion
    // is field-for-field, no loss.
    BravaisTrackDescription {
        artists: fields.artists,
        album: fields.album,
        cover_url: fields.cover_url,
        duration_ms: fields.duration_ms,
        playback_key: fields.playback_key,
        unavailable: fields.unavailable,
        note: fields.note,
        hint: fields.hint,
    }
}

/// The live surface's half of the seam: the collection rows (CollectionTrack, the refactor's
/// shape) become the upstream-shaped values the conversion path reads — `artists: [{name}]`,
/// `album: {name, coverUrl}`, the millisecond duration and the rank count — and convert with
/// the plain describe variant. Online collections never take the sourced variant upstream
/// (it is the aggregate playlist's), and the port carries no aggregate playlists yet.
///
/// Documented divergences: the provider registry is the empty default, so label resolution
/// falls through to the raw value fields exactly as upstream's helpers do for a platform
/// without custom label logic; the source deps answer registered/switched-on, which only the
/// sourced variant reads.
pub fn bravais_inputs_from_rows(tracks: &[folia_ui_rune::collection::CollectionTrack]) -> Vec<BravaisTrackInput> {
    let registry = OnlineMusicProviderRegistry::default();
    let deps = TrackSourceDeps {
        is_source_registered: &|_| true,
        is_source_switched_on: &|_| true,
        is_navidrome_configured: &|| false,
        provider_label: &|provider| provider.to_owned(),
    };
    let values: Vec<Value> = tracks
        .iter()
        .map(|track| {
            serde_json::json!({
                "name": track.title,
                "artists": track.artists.iter().map(|name| serde_json::json!({"name": name})).collect::<Vec<_>>(),
                "album": {"name": track.album.clone().unwrap_or_default(), "coverUrl": track.cover_url},
                "duration": track.duration * 1000.0,
                "listenCount": track.listen_count,
            })
        })
        .collect();
    bravais_collection_track_inputs(&registry, &deps, &values, false, &|key| key.to_owned(), &|key, _| key.to_owned(), "")
}

/// Upstream `allItems`' input half: each display track becomes the wall's input row — name,
/// listening-rank count when the collection is a rank, and the description the collection's
/// kind picks. `track_name`/`listen_count` read upstream's SongResult fields.
pub fn bravais_collection_track_inputs(
    registry: &OnlineMusicProviderRegistry,
    deps: &TrackSourceDeps,
    tracks: &[Value],
    folia_playlist: bool,
    t: &dyn Fn(&str) -> String,
    t_swapped: &dyn Fn(&str, Option<&str>) -> String,
    unavailable_fallback: &str,
) -> Vec<BravaisTrackInput> {
    tracks
        .iter()
        .map(|track| {
            let description = if folia_playlist {
                describe_bravais_sourced_track(registry, track, deps, t, t_swapped, unavailable_fallback)
            } else {
                describe_bravais_track(registry, track, deps)
            };
            BravaisTrackInput {
                name: track.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
                listen_count: track.get("listenCount").and_then(Value::as_u64),
                description: convert(description),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_omni::{ProviderRegistration, OnlineMusicProviderRegistry};
    use serde_json::json;

    fn registry() -> OnlineMusicProviderRegistry {
        let mut registry = OnlineMusicProviderRegistry::default();
        registry.register(ProviderRegistration::new("netease"));
        registry
    }

    fn deps<'a>() -> TrackSourceDeps<'a> {
        TrackSourceDeps {
            is_source_registered: &|_| true,
            is_source_switched_on: &|_| true,
            is_navidrome_configured: &|| true,
            provider_label: &|id| if id == "netease" { "NetEase".to_owned() } else { id.to_owned() },
        }
    }

    #[test]
    fn folia_playlist_detection_matches_upstream_exactly() {
        assert!(is_folia_playlist("local", "playlist", true));
        assert!(!is_folia_playlist("local", "playlist", false), "no playlistId, not aggregate");
        assert!(!is_folia_playlist("netease", "playlist", true), "online playlists describe plainly");
        assert!(!is_folia_playlist("local", "album", true));
    }

    #[test]
    fn plain_collection_rows_convert_without_source_notes() {
        let registry = registry();
        let deps = deps();
        let tracks = vec![json!({"name":"Song","artists":[{"name":"A"}],"album":{"name":"Al"},"durationMs":1000.0,"source":"netease"})];
        let rows = bravais_collection_track_inputs(&registry, &deps, &tracks, false, &|k| k.to_owned(), &|k, _| k.to_owned(), "");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "Song");
        assert_eq!(rows[0].description.artists, vec!["A".to_owned()]);
        assert!(rows[0].description.note.is_none(), "plain variant carries no source note");
    }

    #[test]
    fn mixed_playlist_rows_carry_the_source_note() {
        let registry = registry();
        let deps = deps();
        let tracks = vec![json!({"name":"Song","artists":[{"name":"A"}],"source":"netease","sourceType":"netease"})];
        let rows = bravais_collection_track_inputs(&registry, &deps, &tracks, true, &|k| k.to_owned(), &|k, _| k.to_owned(), "");
        let note = rows[0].description.note.clone().unwrap_or_default();
        assert!(note.contains("NetEase"), "the sourced variant's note names the source: {note}");
    }
}
