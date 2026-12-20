//! Port of `library/suites/bravais/describeBravaisTrack.ts`: the display fields of one track on
//! a bravais tile, taken from the same metadata helpers Lattice uses — and the mixed-source
//! variant whose note carries the source label (or the unplayable reason) and whose hover hint
//! names the original source of a swapped row. The struct mirrors upstream's `TrackDescription`
//! field-for-field; the host seam layer (folia-ui-rune's bravais surface) converts it into its
//! own `BravaisTrackDescription` shape, which carries the same fields.

use folia_core::get_playback_song_key;
use serde_json::Value;

use crate::provider_registry::OnlineMusicProviderRegistry;
use crate::song_metadata::{get_song_album_label, get_song_artist_label, get_song_cover_url, get_song_duration_ms};
use crate::track_source_state::{
    TRACK_SWAPPED_MARK, TrackSourceDeps, get_track_source_label, get_track_swapped_from_label, get_track_unplayable_label,
    is_track_shown_unplayable, is_track_source_unavailable,
};

/// `TrackDescription` of bravaisProjection.ts. `note`/`hint` are upstream's optional extra
/// fields of the sourced variant (absent = None).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BravaisTrackFields {
    pub artists: Vec<String>,
    pub album: String,
    pub cover_url: Option<String>,
    pub duration_ms: f64,
    pub playback_key: String,
    pub unavailable: bool,
    pub note: Option<String>,
    pub hint: Option<String>,
}

/// `describeBravaisTrack`. Artist names follow `track.artists` order — the focus card's i-th
/// artist link lines up with the core's resolveTrackArtistLinks(track)[i]; a track without
/// artists falls back to the metadata label.
pub fn describe_bravais_track(registry: &OnlineMusicProviderRegistry, track: &Value, deps: &TrackSourceDeps) -> BravaisTrackFields {
    let names: Vec<String> = track
        .get("artists")
        .and_then(Value::as_array)
        .map(|artists| {
            artists
                .iter()
                .map(|artist| artist.get("name").and_then(Value::as_str).unwrap_or("").to_owned())
                .collect()
        })
        .unwrap_or_default();
    let label = get_song_artist_label(registry, Some(track), None);
    BravaisTrackFields {
        artists: if names.iter().any(|name| !name.is_empty()) {
            names
        } else if label.is_empty() {
            Vec::new()
        } else {
            vec![label]
        },
        // JS `||` chains: the metadata helper's empty answer falls through to the raw field.
        album: {
            let label = get_song_album_label(registry, Some(track), None);
            if !label.is_empty() {
                label
            } else {
                track
                    .get("album")
                    .and_then(|album| album.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned()
            }
        },
        cover_url: get_song_cover_url(registry, Some(track), None).or_else(|| {
            track
                .get("album")
                .and_then(|album| album.get("coverUrl"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        }),
        duration_ms: {
            let label = get_song_duration_ms(registry, Some(track), None);
            if label != 0.0 {
                label
            } else {
                track.get("durationMs").and_then(Value::as_f64).unwrap_or(0.0)
            }
        },
        playback_key: get_playback_song_key(track),
        unavailable: is_track_shown_unplayable(registry, track, deps),
        note: None,
        hint: None,
    }
}

/// `describeBravaisSourcedTrack` — one row of a mixed-source (Folia aggregate) playlist: the
/// subtitle continues with the source's name; when the source is not there it continues with
/// the reason instead. A swapped row's source name carries the small mark, and the hover names
/// the original source. `t` is the plain lookup, `t_swapped` the interpolating one.
pub fn describe_bravais_sourced_track(
    registry: &OnlineMusicProviderRegistry,
    track: &Value,
    deps: &TrackSourceDeps,
    t: &dyn Fn(&str) -> String,
    t_swapped: &dyn Fn(&str, Option<&str>) -> String,
    unavailable_fallback: &str,
) -> BravaisTrackFields {
    let swapped_from = get_track_swapped_from_label(track, deps, t_swapped);
    let label = get_track_source_label(track, deps, t);
    let source = if swapped_from.is_empty() {
        label
    } else {
        format!("{label} {TRACK_SWAPPED_MARK}")
    };
    let mut fields = describe_bravais_track(registry, track, deps);
    fields.note = Some(if is_track_source_unavailable(track, deps) {
        format!("{} · {}", source, get_track_unplayable_label(registry, track, deps, t, unavailable_fallback))
    } else {
        source
    });
    if !swapped_from.is_empty() {
        fields.hint = Some(swapped_from);
    }
    fields
}
