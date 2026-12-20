//! Fixtures for the describeBravaisTrack/describeBravaisSourcedTrack assembly: the metadata
//! fallback chains (empty helper answers fall through to the track's raw fields, JS `||`
//! semantics), the artist-name ordering rule, the sourced note composition (source label, or
//! source label + unplayable reason), and the swapped-row mark/hint. Upstream ships no vitest
//! for this file; the scenarios replicate the call sites' expectations in BravaisCollection.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use folia_omni::{
    OnlineMusicProviderRegistry, ProviderRegistration, TrackSourceDeps, describe_bravais_sourced_track, describe_bravais_track,
};
use serde_json::{Value, json};

fn deps_with(states: &'static [(&str, &'static str)]) -> TrackSourceDeps<'static> {
    // Test harness: leak the lookup closures for a 'static deps object.
    TrackSourceDeps {
        is_source_registered: Box::leak(Box::new(move |id: &str| states.iter().any(|(known, _)| *known == id))),
        is_source_switched_on: Box::leak(Box::new(move |id: &str| {
            states.iter().find(|(known, _)| *known == id).map(|(_, state)| *state) != Some("off")
        })),
        is_navidrome_configured: Box::leak(Box::new(|| true)),
        provider_label: Box::leak(Box::new(|id: &str| format!("Label {id}"))),
    }
}

fn t(key: &str) -> String {
    key.to_owned()
}

fn t_swapped(key: &str, source: Option<&str>) -> String {
    match source {
        Some(source) => format!("{key}<{source}>"),
        None => key.to_owned(),
    }
}

fn online_track(provider: &str, id: &str) -> Value {
    json!({
        "id": id, "name": id,
        "artists": [{"name": "First Artist"}, {"name": "Second Artist"}],
        "album": {"id": 7, "name": "The Album", "coverUrl": "https://img/cover.jpg"},
        "durationMs": 231000,
        "sourceRef": {"kind": "online", "providerId": provider, "mediaId": id},
    })
}

#[test]
fn artists_follow_track_order_and_fallbacks_apply() {
    let registry = OnlineMusicProviderRegistry::default();
    let deps = deps_with(&[("alpha", "on")]);
    let track = online_track("alpha", "1");
    let fields = describe_bravais_track(&registry, &track, &deps);
    assert_eq!(fields.artists, vec!["First Artist".to_owned(), "Second Artist".to_owned()]);
    assert_eq!(fields.album, "The Album");
    assert_eq!(fields.cover_url.as_deref(), Some("https://img/cover.jpg"));
    assert_eq!(fields.duration_ms, 231000.0);
    assert!(!fields.unavailable);
    assert!(fields.note.is_none() && fields.hint.is_none());
    // playbackKey of an online song is the platform identity, upstream getPlaybackSongKey.
    assert_eq!(fields.playback_key, "online:alpha:1");
}

#[test]
fn empty_artist_names_fall_back_to_the_metadata_label() {
    let registry = OnlineMusicProviderRegistry::default();
    let deps = deps_with(&[("alpha", "on")]);
    // Names all empty: upstream's names.some(Boolean) is false, the label (itself the joined
    // non-empty names, here empty) leaves the list empty; with one real name the label joins it.
    let blank = json!({
        "id": "1", "artists": [{"name": ""}], "album": {"id": 0, "name": ""}, "durationMs": 1,
        "sourceRef": {"kind": "online", "providerId": "alpha", "mediaId": "1"},
    });
    assert!(describe_bravais_track(&registry, &blank, &deps).artists.is_empty());
    let no_artists = json!({
        "id": "1", "artists": [], "album": {"id": 0, "name": ""}, "durationMs": 1,
        "sourceRef": {"kind": "online", "providerId": "alpha", "mediaId": "1"},
    });
    assert!(describe_bravais_track(&registry, &no_artists, &deps).artists.is_empty());
}

#[test]
fn empty_provider_metadata_falls_through_to_the_tracks_raw_fields() {
    // The JS `||` chains: a provider whose metadata helper answers empty album/zero duration
    // lets the raw track fields through. Only visible with a provider metadata override, since
    // the default metadata copies the raw fields.
    let mut registry = OnlineMusicProviderRegistry::default();
    let mut provider = ProviderRegistration::new("alpha");
    provider.get_song_metadata = Some(Arc::new(|_song| {
        json!({"artists": [{"name": "Override Artist"}], "album": {"id": 0, "name": ""}, "durationMs": 0})
    }));
    registry.register(provider);
    let deps = deps_with(&[("alpha", "on")]);

    let track = json!({
        "id": "1", "artists": [{"name": "Track Artist"}],
        "album": {"id": 7, "name": "Raw Album", "coverUrl": "https://img/raw.jpg"}, "durationMs": 99000,
        "sourceRef": {"kind": "online", "providerId": "alpha", "mediaId": "1"},
    });
    let fields = describe_bravais_track(&registry, &track, &deps);
    // Album/duration fall through to raw; the cover likewise reads the raw album coverUrl.
    assert_eq!(fields.album, "Raw Album");
    assert_eq!(fields.duration_ms, 99000.0);
    assert_eq!(fields.cover_url.as_deref(), Some("https://img/raw.jpg"));
    // Artists: track.artists has a non-empty name, so the provider override never speaks.
    assert_eq!(fields.artists, vec!["Track Artist".to_owned()]);
    // Without track artists the provider metadata label becomes the single fallback entry.
    let bare = json!({
        "id": "1", "artists": [], "album": {"id": 0, "name": ""}, "durationMs": 1,
        "sourceRef": {"kind": "online", "providerId": "alpha", "mediaId": "1"},
    });
    assert_eq!(describe_bravais_track(&registry, &bare, &deps).artists, vec!["Override Artist".to_owned()]);
}

#[test]
fn sourced_note_is_the_source_label_or_the_reason_when_unavailable() {
    let registry = OnlineMusicProviderRegistry::default();
    let deps = deps_with(&[("alpha", "on"), ("beta", "off")]);

    let available = online_track("alpha", "1");
    let fields = describe_bravais_sourced_track(&registry, &available, &deps, &t, &t_swapped, "gone");
    assert_eq!(fields.note.as_deref(), Some("Label alpha"));
    assert!(fields.hint.is_none());

    let unavailable = online_track("beta", "2");
    let fields = describe_bravais_sourced_track(&registry, &unavailable, &deps, &t, &t_swapped, "gone");
    assert_eq!(fields.note.as_deref(), Some("Label beta · foliaPlaylist.sourceOff"));
    assert!(fields.unavailable);
}

#[test]
fn swapped_rows_carry_the_mark_in_the_note_and_the_original_source_in_the_hint() {
    let registry = OnlineMusicProviderRegistry::default();
    let deps = deps_with(&[("alpha", "on")]);
    let mut track = online_track("alpha", "9");
    track["foliaOriginalKey"] = json!("online:beta:42");

    let fields = describe_bravais_sourced_track(&registry, &track, &deps, &t, &t_swapped, "gone");
    assert_eq!(fields.note.as_deref(), Some("Label alpha \u{21C4}"));
    assert_eq!(fields.hint.as_deref(), Some("foliaTransfer.swappedFrom<Label beta>"));
}
