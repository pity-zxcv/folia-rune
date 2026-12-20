//! Port of `services/foliaPlaylist/trackSourceState.ts`: whether a Folia aggregate-playlist
//! row's source is still there, whether the row paints as unplayable, and the small source
//! labels/marks the mixed-source playlist shows. The portable judgement lives in folia-core
//! (`folia_playlist_availability`); this is the service adapter upstream ships as one file —
//! the deps are host-injected because the runtime registry does not carry provider display
//! names (the host knows them) and the navidrome configuration is host state.
//!
//! Subscription/versioning: upstream re-exports `omni.subscribeProviders` /
//! `omni.getProviderRegistryVersion` verbatim; here the host subscribes the same listeners on
//! `OnlineMusicProviderRegistry::subscribe` and reads `version()` — no additional layer, the
//! registry already is the store upstream closes over.
//!
//! Collection rows are always resolved out of the library when the playlist is read (rows the
//! library lost are dropped there), so upstream's `hasLocalSong` is a constant true — kept
//! verbatim, with the constant documented rather than re-queried.

use folia_core::folia_playlist_availability::{
    FoliaEntryAvailability, FoliaEntryAvailabilityDeps, resolve_folia_entry_availability,
};
use folia_core::{get_playback_source_ref, js_string, property_value};
use serde_json::Value;

use crate::provider_registry::OnlineMusicProviderRegistry;
use crate::song_availability::{get_song_unavailable_label, is_song_unavailable};

/// What the judgements ask the host. `is_source_registered` answers whether the source's mod
/// is installed and loaded (upstream: `omni.getProviderNaming(id) !== null`); the host wires it
/// to the provider registry. `provider_label` is upstream's `omni.getProviderLabel`: the
/// source's display words, never a platform trademark.
pub struct TrackSourceDeps<'a> {
    pub is_source_registered: &'a dyn Fn(&str) -> bool,
    pub is_source_switched_on: &'a dyn Fn(&str) -> bool,
    pub is_navidrome_configured: &'a dyn Fn() -> bool,
    pub provider_label: &'a dyn Fn(&str) -> String,
}

fn core_deps<'a>(deps: &'a TrackSourceDeps<'a>) -> FoliaEntryAvailabilityDeps<'a> {
    FoliaEntryAvailabilityDeps {
        // Upstream: collection rows come pre-resolved from the library; the playlist read
        // already dropped rows the library does not have, so this is a constant true.
        has_local_song: &|_| true,
        is_source_registered: deps.is_source_registered,
        is_source_switched_on: deps.is_source_switched_on,
        is_navidrome_configured: deps.is_navidrome_configured,
    }
}

/// `resolveTrackSourceAvailability`.
pub fn resolve_track_source_availability(song: &Value, deps: &TrackSourceDeps) -> FoliaEntryAvailability {
    resolve_folia_entry_availability(song, &core_deps(deps))
}

/// `isTrackSourceUnavailable`.
pub fn is_track_source_unavailable(song: &Value, deps: &TrackSourceDeps) -> bool {
    resolve_track_source_availability(song, deps) != FoliaEntryAvailability::Available
}

/// `isTrackShownUnplayable`: the platform says the song is taken down, or its source is not
/// there right now.
pub fn is_track_shown_unplayable(registry: &OnlineMusicProviderRegistry, song: &Value, deps: &TrackSourceDeps) -> bool {
    is_song_unavailable(registry, Some(song)) || is_track_source_unavailable(song, deps)
}

/// `getTrackUnplayableLabel` — the small row label saying why the row cannot play; '' when it
/// can. `t` is the host translation lookup, `unavailable_fallback` upstream's caller-supplied
/// fallback for a platform takedown without a label.
pub fn get_track_unplayable_label(
    registry: &OnlineMusicProviderRegistry,
    song: &Value,
    deps: &TrackSourceDeps,
    t: &dyn Fn(&str) -> String,
    unavailable_fallback: &str,
) -> String {
    let availability = resolve_track_source_availability(song, deps);
    if let Some(key) = availability.reason_key() {
        return t(key);
    }
    if is_song_unavailable(registry, Some(song)) {
        get_song_unavailable_label(registry, Some(song), unavailable_fallback)
    } else {
        String::new()
    }
}

/// `getTrackSourceLabel` — what the row's source is called (words only).
pub fn get_track_source_label(song: &Value, deps: &TrackSourceDeps, t: &dyn Fn(&str) -> String) -> String {
    let source = get_playback_source_ref(song);
    match source.get("kind").and_then(Value::as_str) {
        Some("online") => {
            let provider_id = js_string(source.get("providerId"));
            (deps.provider_label)(&provider_id)
        }
        Some("navidrome") => t("navidrome.title"),
        _ => t("scratchpad.sourceLocal"),
    }
}

/// `TRACK_SWAPPED_MARK` — the small mark on a row whose source was swapped at transfer time.
pub const TRACK_SWAPPED_MARK: char = '\u{21C4}';

/// `getTrackSwappedFromLabel` — the hover line naming the source a swapped row originally came
/// from; '' when it was never swapped. The original key is `online:<source>:<id>`,
/// `navidrome:<id>` or `local:<id>`. `t` takes the key plus the interpolation value for
/// `foliaTransfer.swappedFrom`'s `{source}` (None for plain keys).
pub fn get_track_swapped_from_label(
    song: &Value,
    deps: &TrackSourceDeps,
    t: &dyn Fn(&str, Option<&str>) -> String,
) -> String {
    let Some(original_key) = song.get("foliaOriginalKey").and_then(Value::as_str) else {
        return String::new();
    };
    if original_key.is_empty() {
        return String::new();
    }
    let mut parts = original_key.split(':');
    let kind = parts.next().unwrap_or("");
    let source_id = parts.next();
    let source = match (kind, source_id) {
        ("online", Some(id)) => (deps.provider_label)(id),
        ("navidrome", _) => t("navidrome.title", None),
        ("local", _) => t("scratchpad.sourceLocal", None),
        _ => String::new(),
    };
    if source.is_empty() {
        t("foliaTransfer.swappedFromUnknown", None)
    } else {
        t("foliaTransfer.swappedFrom", Some(&source))
    }
}

/// `getTrackSourceKey` — the source's identity for colouring (same source, same colour).
pub fn get_track_source_key(song: &Value) -> String {
    let source = get_playback_source_ref(song);
    let kind = property_value(Some(&source), "kind").and_then(Value::as_str).unwrap_or("");
    if kind == "online" {
        format!("online:{}", js_string(property_value(Some(&source), "providerId")))
    } else {
        kind.to_owned()
    }
}

/// `trackSourceHue` — a stable hue (0–359) computed from the source identity, deliberately not
/// any platform's brand colour. Iterates UTF-16 code units like JavaScript's charCodeAt.
pub fn track_source_hue(source_key: &str) -> u32 {
    let mut hash: u32 = 0;
    for unit in source_key.encode_utf16() {
        hash = (hash * 31 + u32::from(unit)) % 360;
    }
    hash
}
