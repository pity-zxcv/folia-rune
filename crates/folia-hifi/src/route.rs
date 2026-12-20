// Playback-kind and route decisions for the HiFi second engine, mirroring hifiEligibility.ts.

use folia_core::{PlaybackRoute, Track};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackKind {
    Local,
    Navidrome,
    Online,
    Stage,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HifiRouteContext {
    /// The host can run an mpv child process and control it through IPC.
    pub supported: bool,
    /// The listener enabled HiFi.
    pub enabled: bool,
    /// The listener allowed Navidrome songs to use HiFi.
    pub navidrome_enabled: bool,
    /// A supported mpv executable was detected.
    pub runtime_available: bool,
    /// Repeated mpv crashes opened this session's circuit breaker.
    pub circuit_open: bool,
    /// This song already failed on HiFi and is pinned to Web for this session.
    pub forced_web: bool,
}

/// Stage is checked first upstream because Stage-injected songs may carry local-looking metadata.
/// In the Rust model a Stage song is represented by the reserved `stage` provider; local files have no OnlineId.
pub fn playback_kind_of_track(track: &Track) -> PlaybackKind {
    if track.online.as_ref().is_some_and(|online| online.provider == "stage") {
        return PlaybackKind::Stage;
    }
    if track.online.as_ref().is_some_and(|online| online.provider == "navidrome") {
        return PlaybackKind::Navidrome;
    }
    if track.online.is_none() && !track.path.as_os_str().is_empty() {
        return PlaybackKind::Local;
    }
    PlaybackKind::Online
}

/// Routes only local and optionally Navidrome songs to mpv; online and Stage songs remain on the existing engine.
pub fn resolve_playback_route(kind: PlaybackKind, context: HifiRouteContext) -> PlaybackRoute {
    if !context.supported
        || !context.enabled
        || !context.runtime_available
        || context.circuit_open
        || context.forced_web
    {
        return PlaybackRoute::Web;
    }
    match kind {
        PlaybackKind::Local => PlaybackRoute::Hifi,
        PlaybackKind::Navidrome if context.navidrome_enabled => PlaybackRoute::Hifi,
        _ => PlaybackRoute::Web,
    }
}

pub fn resolve_track_route(track: &Track, context: HifiRouteContext) -> PlaybackRoute {
    resolve_playback_route(playback_kind_of_track(track), context)
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::OnlineId;

    fn context() -> HifiRouteContext {
        HifiRouteContext {
            supported: true,
            enabled: true,
            navidrome_enabled: true,
            runtime_available: true,
            circuit_open: false,
            forced_web: false,
        }
    }

    #[test]
    fn local_and_navidrome_are_the_only_hifi_candidates() {
        let local = Track { path: "song.flac".into(), ..Default::default() };
        let navidrome =
            Track { online: Some(OnlineId { provider: "navidrome".into(), id: "1".into() }), ..Default::default() };
        let online =
            Track { online: Some(OnlineId { provider: "netease".into(), id: "1".into() }), ..Default::default() };
        assert_eq!(resolve_track_route(&local, context()), PlaybackRoute::Hifi);
        assert_eq!(resolve_track_route(&navidrome, context()), PlaybackRoute::Hifi);
        assert_eq!(resolve_track_route(&online, context()), PlaybackRoute::Web);
    }

    #[test]
    fn runtime_circuit_forced_web_and_navidrome_preference_gate_the_route() {
        let navidrome =
            Track { online: Some(OnlineId { provider: "navidrome".into(), id: "1".into() }), ..Default::default() };
        let mut off = context();
        off.navidrome_enabled = false;
        assert_eq!(resolve_track_route(&navidrome, off), PlaybackRoute::Web);
        off = context();
        off.circuit_open = true;
        assert_eq!(resolve_track_route(&navidrome, off), PlaybackRoute::Web);
        off = context();
        off.forced_web = true;
        assert_eq!(resolve_track_route(&navidrome, off), PlaybackRoute::Web);
        off = context();
        off.runtime_available = false;
        assert_eq!(resolve_track_route(&navidrome, off), PlaybackRoute::Web);
    }
}
