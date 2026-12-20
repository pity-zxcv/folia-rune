// Track descriptions shared by the external services.

use folia_core::Track;
use serde::{Deserialize, Serialize};

/// Last.fm does not count songs whose length is thirty seconds or less.
pub const MIN_TRACK_MS: i64 = 30_000;
/// Long songs count after four minutes even when that is before their halfway point.
pub const LONG_THRESHOLD_MS: i64 = 240_000;

/// The official scrobble rule: more than thirty seconds long, then half the song or four minutes,
/// whichever comes first. With an unknown length the four-minute fallback is used.
pub fn counts_as_scrobble(listened_ms: i64, duration_ms: i64) -> bool {
    if duration_ms > 0 && duration_ms <= MIN_TRACK_MS {
        return false;
    }
    let threshold = if duration_ms > 0 { (duration_ms / 2).min(LONG_THRESHOLD_MS) } else { LONG_THRESHOLD_MS };
    listened_ms >= threshold
}

/// Metadata in the shape both scrobbling services need.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scrobble {
    pub artist: String,
    pub track: String,
    pub album: Option<String>,
    pub duration_secs: Option<u32>,
    /// Unix seconds at which playback started.
    pub started_at: i64,
    /// A public page for this song when the source platform has one.
    pub source_url: Option<String>,
}

impl Default for Scrobble {
    fn default() -> Self {
        Self {
            artist: String::new(),
            track: String::new(),
            album: None,
            duration_secs: None,
            started_at: 0,
            source_url: None,
        }
    }
}

/// The currently playing song, including presentation-only fields Discord uses.
#[derive(Debug, Clone, PartialEq)]
pub struct PresenceTrack {
    pub scrobble: Scrobble,
    pub artists_line: String,
    pub cover_url: Option<String>,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub paused: bool,
}

/// One playback attempt; restarts of the same song deliberately get a different identity when the
/// caller includes the player request/generation in `request`.
pub fn track_identity(track: &Track, request: u64) -> String {
    let source = track
        .online
        .as_ref()
        .map_or_else(|| format!("local:{}", track.id), |online| format!("{}:{}", online.provider, online.id));
    format!("{source}:{request}")
}

fn artists_line(track: &Track) -> String {
    track
        .online_info
        .as_ref()
        .filter(|info| !info.artists.is_empty())
        .map(|info| info.artists.iter().map(|artist| artist.name.as_str()).collect::<Vec<_>>().join(" / "))
        .or_else(|| track.artist.clone())
        .unwrap_or_default()
}

fn primary_artist(track: &Track, line: &str) -> String {
    track
        .online_info
        .as_ref()
        .and_then(|info| info.artists.first())
        .map(|artist| artist.name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| line.to_owned())
}

/// A public song URL for platforms Folia already knows. Unknown platforms simply have no button/link.
pub fn source_url(track: &Track) -> Option<String> {
    let online = track.online.as_ref()?;
    match online.provider.as_str() {
        "ytm" => Some(format!("https://music.youtube.com/watch?v={}", online.id)),
        "spotify" => Some(format!("https://open.spotify.com/track/{}", online.id)),
        "netease" => Some(format!("https://music.163.com/song?id={}", online.id)),
        "qq" => Some(format!("https://y.qq.com/n/ryqq/songDetail/{}", online.id)),
        _ => None,
    }
}

impl PresenceTrack {
    /// Capture metadata once for the current position. `speed` corrects the real time at which the
    /// song started when playback is not at 1x.
    pub fn capture(track: &Track, position_secs: f64, speed: f64, paused: bool, unix_now: i64) -> Option<Self> {
        if track.title.trim().is_empty() {
            return None;
        }
        let line = artists_line(track);
        let artist = primary_artist(track, &line);
        let duration_ms = if track.duration.is_finite() && track.duration > 0.0 {
            (track.duration * 1000.0).round() as i64
        } else {
            0
        };
        let position_ms =
            if position_secs.is_finite() && position_secs > 0.0 { (position_secs * 1000.0).round() as i64 } else { 0 };
        let speed = if speed.is_finite() && speed > 0.0 { speed } else { 1.0 };
        let started_at = unix_now.saturating_sub((position_secs.max(0.0) / speed).round() as i64);
        let album = track.album.clone().filter(|album| !album.trim().is_empty());
        let scrobble = Scrobble {
            artist,
            track: track.title.clone(),
            album,
            duration_secs: (duration_ms > 0).then_some((duration_ms / 1000) as u32),
            started_at,
            source_url: source_url(track),
        };
        Some(Self {
            scrobble,
            artists_line: line,
            cover_url: track.cover_url.clone().filter(|url| url.starts_with("https://")),
            position_ms,
            duration_ms,
            paused,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrobble_rule_uses_half_or_four_minutes() {
        assert!(!counts_as_scrobble(30_000, 30_000));
        assert!(!counts_as_scrobble(14_999, 31_000));
        assert!(counts_as_scrobble(15_500, 31_000));
        assert!(counts_as_scrobble(30_000, 60_000));
        assert!(counts_as_scrobble(120_000, 240_000));
        assert!(counts_as_scrobble(240_000, 600_000));
        assert!(!counts_as_scrobble(239_999, 600_000));
        assert!(counts_as_scrobble(240_000, 0));
    }

    #[test]
    fn capture_estimates_start_and_omits_incomplete_metadata() {
        let track = Track { title: "Song".into(), artist: Some("Artist".into()), duration: 200.0, ..Track::default() };
        let captured = PresenceTrack::capture(&track, 50.0, 2.0, false, 1_000).expect("captured");
        assert_eq!(captured.scrobble.started_at, 975);
        assert_eq!(captured.scrobble.duration_secs, Some(200));
        assert!(PresenceTrack::capture(&Track::default(), 0.0, 1.0, false, 1_000).is_none());
    }
}
