//! Fixtures for the trackSourceState service adapter, replicating the upstream vitest vectors
//! of `test/unit/foliaPlaylist/trackSourceState.test.ts` verbatim: a song of a switched-on
//! source plays, off or missing does not and says why; navidrome needs a configured server;
//! local rows always count as there; labels are words only; the hue is stable and in range.
//! Added coverage: the swapped-from label chain and exact hue constants (computed from the
//! upstream hash by hand), which the upstream test only range-checks.
#![allow(clippy::unwrap_used)]

use folia_omni::{
    OnlineMusicProviderRegistry, TrackSourceDeps, get_track_source_key, get_track_source_label, get_track_swapped_from_label,
    get_track_unplayable_label, is_track_shown_unplayable, is_track_source_unavailable, track_source_hue,
};
use serde_json::{Value, json};

fn online(provider: &str, id: &str) -> Value {
    json!({
        "id": id, "name": id, "artists": [], "album": {"id": 0, "name": ""}, "durationMs": 1,
        "sourceRef": {"kind": "online", "providerId": provider, "mediaId": id},
    })
}

fn navidrome(id: &str) -> Value {
    json!({
        "id": id, "name": id, "artists": [], "album": {"id": 0, "name": ""}, "durationMs": 1,
        "sourceRef": {"kind": "navidrome", "mediaId": id},
    })
}

fn local(song_id: &str) -> Value {
    json!({
        "id": format!("local-{song_id}"), "name": song_id, "artists": [], "album": {"id": 0, "name": ""}, "durationMs": 1,
        "sourceRef": {"kind": "local", "mediaId": song_id}, "localRef": {"songId": song_id},
    })
}

/// The host wiring of upstream's mocked omni/navidrome state: `states` maps source id to "on"
/// or "off"; an id absent from the map is not installed at all.
struct Harness {
    registered: Box<dyn Fn(&str) -> bool>,
    switched_on: Box<dyn Fn(&str) -> bool>,
    navidrome_configured: Box<dyn Fn() -> bool>,
    label: Box<dyn Fn(&str) -> String>,
}

impl Harness {
    fn deps(&self) -> TrackSourceDeps<'_> {
        TrackSourceDeps {
            is_source_registered: &*self.registered,
            is_source_switched_on: &*self.switched_on,
            is_navidrome_configured: &*self.navidrome_configured,
            provider_label: &*self.label,
        }
    }
}

fn harness(states: &[(&str, &'static str)], navidrome_configured: bool) -> Harness {
    let owned: Vec<(String, &'static str)> = states.iter().map(|(id, state)| ((*id).to_owned(), *state)).collect();
    let registered_states = owned.clone();
    let switched_states = owned;
    Harness {
        registered: Box::new(move |id| registered_states.iter().any(|(known, _)| known == id)),
        switched_on: Box::new(move |id| {
            switched_states.iter().find(|(known, _)| known == id).map(|(_, state)| *state) != Some("off")
        }),
        navidrome_configured: Box::new(move || navidrome_configured),
        label: Box::new(|id| format!("Label {id}")),
    }
}

/// Upstream's identity `t`.
fn t(key: &str) -> String {
    key.to_owned()
}

#[test]
fn switched_on_plays_off_or_missing_does_not_and_says_why() {
    let harness = harness(&[("alpha", "on"), ("beta", "off")], false);
    let deps = harness.deps();
    let registry = OnlineMusicProviderRegistry::default();

    assert!(!is_track_shown_unplayable(&registry, &online("alpha", "1"), &deps));
    assert!(is_track_source_unavailable(&online("beta", "2"), &deps));
    assert_eq!(
        get_track_unplayable_label(&registry, &online("beta", "2"), &deps, &t, "gone"),
        "foliaPlaylist.sourceOff"
    );
    assert_eq!(
        get_track_unplayable_label(&registry, &online("gamma", "3"), &deps, &t, "gone"),
        "foliaPlaylist.sourceMissing"
    );
    assert_eq!(get_track_unplayable_label(&registry, &online("alpha", "1"), &deps, &t, "gone"), "");
}

#[test]
fn navidrome_needs_a_configured_server_and_local_always_counts_as_there() {
    let registry = OnlineMusicProviderRegistry::default();

    let unconfigured = harness(&[], false);
    let deps = unconfigured.deps();
    assert_eq!(
        get_track_unplayable_label(&registry, &navidrome("n1"), &deps, &t, "gone"),
        "foliaPlaylist.navidromeUnconfigured"
    );

    let configured = harness(&[], true);
    let deps = configured.deps();
    assert!(!is_track_shown_unplayable(&registry, &navidrome("n1"), &deps));
    assert!(!is_track_shown_unplayable(&registry, &local("s1"), &deps));
}

#[test]
fn labels_are_words_only_and_the_colour_comes_from_the_source_identity() {
    let harness = harness(&[("alpha", "on")], false);
    let deps = harness.deps();

    assert_eq!(get_track_source_label(&online("alpha", "1"), &deps, &t), "Label alpha");
    assert_eq!(get_track_source_label(&navidrome("n1"), &deps, &t), "navidrome.title");
    assert_eq!(get_track_source_label(&local("s1"), &deps, &t), "scratchpad.sourceLocal");
    assert_eq!(get_track_source_key(&online("alpha", "1")), "online:alpha");
    assert_eq!(get_track_source_key(&local("s1")), "local");
    let hue = track_source_hue("online:alpha");
    assert_eq!(hue, track_source_hue("online:alpha"));
    assert!(hue < 360);
}

#[test]
fn exact_hue_constants_computed_from_the_upstream_hash() {
    // hash = (hash * 31 + charCodeAt(i)) % 360 over UTF-16 code units, computed by hand.
    assert_eq!(track_source_hue("online:alpha"), 111);
    assert_eq!(track_source_hue("local"), 283);
    assert_eq!(track_source_hue("navidrome"), 275);
}

#[test]
fn swapped_from_label_names_the_original_source_or_unknown() {
    let harness = harness(&[("alpha", "on")], false);
    let deps = harness.deps();
    // Interpolation made visible: upstream's t('foliaTransfer.swappedFrom', { source }) renders
    // the source words into the sentence; the fixture mock keeps the pair inspectable.
    let t_interp = |key: &str, source: Option<&str>| match source {
        Some(source) => format!("{key}<{source}>"),
        None => key.to_owned(),
    };

    let plain = online("alpha", "1");
    assert_eq!(get_track_swapped_from_label(&plain, &deps, &t_interp), "");

    let swapped_online = json!({
        "id": "9", "sourceRef": {"kind": "online", "providerId": "alpha", "mediaId": "9"},
        "foliaOriginalKey": "online:beta:42",
    });
    assert_eq!(
        get_track_swapped_from_label(&swapped_online, &deps, &t_interp),
        "foliaTransfer.swappedFrom<Label beta>"
    );

    let swapped_navidrome = json!({
        "id": "9", "sourceRef": {"kind": "online", "providerId": "alpha", "mediaId": "9"},
        "foliaOriginalKey": "navidrome:n5",
    });
    assert_eq!(
        get_track_swapped_from_label(&swapped_navidrome, &deps, &t_interp),
        "foliaTransfer.swappedFrom<navidrome.title>"
    );

    let swapped_local = json!({
        "id": "9", "sourceRef": {"kind": "online", "providerId": "alpha", "mediaId": "9"},
        "foliaOriginalKey": "local:s2",
    });
    assert_eq!(
        get_track_swapped_from_label(&swapped_local, &deps, &t_interp),
        "foliaTransfer.swappedFrom<scratchpad.sourceLocal>"
    );

    // A kind the label chain does not know is upstream's '' source, falling to the unknown key.
    let swapped_strange = json!({
        "id": "9", "sourceRef": {"kind": "online", "providerId": "alpha", "mediaId": "9"},
        "foliaOriginalKey": "strange",
    });
    assert_eq!(
        get_track_swapped_from_label(&swapped_strange, &deps, &t_interp),
        "foliaTransfer.swappedFromUnknown"
    );
}

#[test]
fn unplayable_label_prefers_the_source_reason_over_a_platform_takedown() {
    // Upstream's order: availability is resolved first and a non-available state returns the
    // source reason without ever asking the platform's availability — the row greys for the
    // source it cannot reach, not for a song state it cannot know.
    let harness = harness(&[("beta", "off")], false);
    let deps = harness.deps();
    let registry = OnlineMusicProviderRegistry::default();
    assert_eq!(
        get_track_unplayable_label(&registry, &online("beta", "2"), &deps, &t, "gone"),
        "foliaPlaylist.sourceOff"
    );
}
