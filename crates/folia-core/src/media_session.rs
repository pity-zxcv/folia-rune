// Pure Media Session publication decisions shared by platform adapters.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSessionTrackMetadata {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork_url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSessionAudioState {
    pub current_src: Option<String>,
    pub ready_state: u32,
    pub duration: f64,
    pub current_time: f64,
    pub playback_rate: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaPositionState {
    pub duration: f64,
    pub playback_rate: f64,
    pub position: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaMetadataInit {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork: Vec<MediaImageInit>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaImageInit {
    pub src: String,
}

pub trait MediaSessionSink {
    fn set_position_state(&mut self, state: MediaPositionState);
    fn set_metadata(&mut self, metadata: Value);
}

fn usable_base(base_url: Option<&str>) -> Option<&str> {
    base_url.filter(|base| !base.is_empty())
}

fn normalize_source_url(source: &str, base_url: Option<&str>) -> String {
    let parsed = match usable_base(base_url) {
        Some(base) => Url::parse(base).ok().and_then(|base| base.join(source).ok()),
        None => Url::parse(source).ok(),
    };
    parsed.map(|url| url.to_string()).unwrap_or_else(|| source.to_owned())
}

pub fn get_supported_media_session_artwork_url(source: &str, base_url: Option<&str>) -> String {
    let trimmed_source = source.trim();
    if trimmed_source.is_empty() {
        return String::new();
    }
    let base = usable_base(base_url);
    let parsed = match base {
        Some(base) => Url::parse(base).ok().and_then(|base| base.join(trimmed_source).ok()),
        None => Url::parse(trimmed_source).ok(),
    };
    match parsed {
        Some(url) if matches!(url.scheme(), "http" | "https" | "data" | "blob") => {
            if base.is_some() {
                url.to_string()
            } else {
                trimmed_source.to_owned()
            }
        }
        Some(_) => String::new(),
        None => {
            if base.is_some() {
                String::new()
            } else {
                trimmed_source.to_owned()
            }
        }
    }
}

/// Reject late events from a previous source and sources whose timeline is not usable yet.
pub fn is_media_session_source_ready(
    current_src: &str,
    ready_state: u32,
    duration: f64,
    expected_source: &str,
    base_url: Option<&str>,
) -> bool {
    if ready_state < 1 || !duration.is_finite() || duration <= 0.0 {
        return false;
    }
    if current_src.is_empty() {
        return false;
    }
    normalize_source_url(current_src, base_url) == normalize_source_url(expected_source, base_url)
}

pub fn create_media_session_position_state(
    current_time: f64,
    duration: f64,
    playback_rate: f64,
) -> Option<MediaPositionState> {
    if !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let position = if current_time.is_finite() { current_time.clamp(0.0, duration) } else { 0.0 };
    let playback_rate = if playback_rate.is_finite() && playback_rate > 0.0 { playback_rate } else { 1.0 };
    Some(MediaPositionState { duration, playback_rate, position })
}

/// Position is published before metadata; Chromium otherwise clears the platform session.
pub fn publish_media_session_track(
    media_session: &mut dyn MediaSessionSink,
    audio_current_time: f64,
    audio_duration: f64,
    audio_playback_rate: f64,
    track: &MediaSessionTrackMetadata,
    create_metadata: impl Fn(MediaMetadataInit) -> Value,
) -> bool {
    let Some(position_state) =
        create_media_session_position_state(audio_current_time, audio_duration, audio_playback_rate)
    else {
        return false;
    };
    media_session.set_position_state(position_state);
    let artwork_url = get_supported_media_session_artwork_url(&track.artwork_url, None);
    let artwork = if artwork_url.is_empty() { Vec::new() } else { vec![MediaImageInit { src: artwork_url }] };
    media_session.set_metadata(create_metadata(MediaMetadataInit {
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        artwork,
    }));
    true
}
