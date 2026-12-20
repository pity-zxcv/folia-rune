// Exact playVia counterpart conversion for the LX source and the playback shape of its rows.

use folia_core::{OnlineId, OnlineTrackInfo, Track};
use serde_json::json;

use crate::lx::MusicInfo;

/// The upstream LX source id. It is not one of the seven native providers: its rows are playable
/// only through an imported custom-source script.
pub const LX_MUSIC_PROVIDER: &str = "lxmusic";
const LX_PLATFORMS: [&str; 3] = ["wy", "tx", "kg"];

/// Why a playVia target cannot answer at all (`FoliaPlayViaUnavailable` upstream).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayViaUnavailable {
    NotRegistered,
    SwitchedOff,
    NotConfigured,
    Unsupported,
    Failed,
}

/// One source that can be chosen as a collection's playVia target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayViaTarget {
    pub source_id: String,
    pub unavailable: Option<PlayViaUnavailable>,
}

/// Aligned counterpart answers plus the batch diagnostics the transfer report carries.
#[derive(Debug, Clone, PartialEq)]
pub struct CounterpartsAnswer {
    pub tracks: Vec<Option<Track>>,
    pub unavailable: Option<PlayViaUnavailable>,
    pub asked: usize,
    pub failed: usize,
}

impl CounterpartsAnswer {
    pub fn unavailable(len: usize, reason: PlayViaUnavailable) -> Self {
        Self { tracks: vec![None; len], unavailable: Some(reason), asked: 0, failed: 0 }
    }
}

/// The LX platform key used for one built-in provider (`LX_PLATFORM_OF_SOURCE` upstream).
pub fn lx_platform_of_source(provider: &str) -> Option<&'static str> {
    match provider {
        "netease" => Some("wy"),
        "qq" => Some("tx"),
        "kugou" => Some("kg"),
        _ => None,
    }
}

fn numeric_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 20 && id.bytes().all(|byte| byte.is_ascii_digit()) && !id.starts_with('0')
}

fn qq_songmid(id: &str) -> bool {
    (8..=32).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn kugou_hash(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// The native id LX expects, and QQ's public numeric song id where the Rust media key carries it.
fn lx_native_id(track: &Track) -> Option<(&'static str, String, Option<String>)> {
    let online = track.online.as_ref()?;
    let platform = lx_platform_of_source(&online.provider)?;
    match platform {
        "wy" => numeric_id(&online.id).then(|| (platform, online.id.clone(), None)),
        "tx" => {
            let mut parts = online.id.split('-');
            let mid = parts.next().unwrap_or_default();
            let public = parts.next().unwrap_or_default();
            let public = numeric_id(public).then(|| public.to_owned());
            (qq_songmid(mid) && (public.is_some() || mid.bytes().any(|byte| byte.is_ascii_alphabetic())))
                .then(|| (platform, mid.to_owned(), public))
        }
        "kg" => {
            let hash = online.id.split('-').next().unwrap_or_default();
            kugou_hash(hash).then(|| (platform, hash.to_ascii_lowercase(), None))
        }
        _ => None,
    }
}

/// The exact LX counterpart of one built-in provider row (`counterpartOf` upstream). Conversion is
/// by identifier only; no title/artist search is ever attempted. `platforms` is the set the active
/// scripts can actually play.
pub fn lxmusic_counterpart(track: &Track, platforms: &[&str]) -> Option<Track> {
    let (platform, native, public) = lx_native_id(track)?;
    if !platforms.contains(&platform) || track.title.trim().is_empty() {
        return None;
    }
    let online = OnlineId { provider: LX_MUSIC_PROVIDER.to_owned(), id: format!("{platform}:{native}") };
    let mut info = OnlineTrackInfo {
        artists: track
            .online_info
            .as_ref()
            .map(|info| {
                info.artists
                    .iter()
                    .map(|artist| folia_core::ArtistRef { id: String::new(), name: artist.name.clone() })
                    .collect()
            })
            .unwrap_or_default(),
        ..OnlineTrackInfo::default()
    };
    if platform == "tx"
        && let Some(public) = public
    {
        // LX scripts commonly read the numeric QQ song id; the upstream contract carries it as publicId.
        info.audio_id = public;
    }
    Some(Track {
        id: online.track_id(),
        path: Default::default(),
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        album_artist: None,
        track_no: None,
        disc_no: None,
        duration: track.duration,
        mtime: 0,
        has_embedded_lyrics: false,
        online: Some(online),
        online_info: Some(info),
        cover_url: track.cover_url.clone(),
        replay_gain: None,
        bpm: None,
        explicit: track.explicit,
    })
}

/// Parses a stored LX row back into the script-facing `musicInfo` shape (`buildMusicInfo` upstream).
pub(crate) fn lxmusic_music_info(track: &Track) -> Option<MusicInfo> {
    let online = track.online.as_ref()?;
    if online.provider != LX_MUSIC_PROVIDER {
        return None;
    }
    let (platform, native) = online.id.split_once(':')?;
    let platform = LX_PLATFORMS.into_iter().find(|candidate| *candidate == platform)?;
    let valid = match platform {
        "wy" => numeric_id(native),
        "tx" => qq_songmid(native),
        "kg" => kugou_hash(native),
        _ => false,
    };
    if !valid {
        return None;
    }
    let native = if platform == "kg" { native.to_ascii_lowercase() } else { native.to_owned() };
    let mut info = MusicInfo::track(platform, track);
    let duration = track.duration.max(0.0).round() as u64;
    let album = track.album.clone().unwrap_or_default();
    info.data["title"] = json!(track.title);
    info.data["artist"] = json!(track.artist.as_deref().unwrap_or_default());
    info.data["platform"] = json!(platform);
    info.data["duration"] = json!(duration);
    info.data["album"] = json!(album);
    for key in ["songmid", "songid", "musicId", "musicid", "id", "mid", "rid", "copyrightId"] {
        info.data[key] = json!(native);
    }
    match platform {
        "tx" => {
            let public = track
                .online_info
                .as_ref()
                .map(|info| info.audio_id.as_str())
                .filter(|id| numeric_id(id))
                .unwrap_or(native.as_str());
            info.data["songId"] = json!(public);
            info.data["strMediaMid"] = json!("");
            info.data["albumMid"] = json!("");
        }
        "kg" => {
            info.data["hash"] = json!(native);
        }
        _ => {}
    }
    Some(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn online(provider: &str, id: &str) -> Track {
        Track {
            title: "Song".into(),
            artist: Some("Artist".into()),
            online: Some(OnlineId { provider: provider.into(), id: id.into() }),
            ..Track::default()
        }
    }

    #[test]
    fn exact_ids_convert_and_invalid_ids_do_not() {
        let netease = online("netease", "123456");
        let qq = online("qq", "abcdEFGH1234-78901-media");
        let kugou = online("kugou", "ABCDEF0123456789ABCDEF0123456789-album-audio");
        for (track, id) in
            [(netease, "wy:123456"), (qq, "tx:abcdEFGH1234"), (kugou, "kg:abcdef0123456789abcdef0123456789")]
        {
            let counterpart = lxmusic_counterpart(&track, &["wy", "tx", "kg"]).unwrap();
            assert_eq!(counterpart.online.as_ref().unwrap().id, id);
            assert_eq!(counterpart.online.as_ref().unwrap().provider, LX_MUSIC_PROVIDER);
        }
        assert!(lxmusic_counterpart(&online("netease", "0123"), &["wy"]).is_none());
        assert!(lxmusic_counterpart(&online("qq", "12345678--media"), &["tx"]).is_none());
        assert!(lxmusic_counterpart(&online("kugou", "not-a-hash"), &["kg"]).is_none());
        assert!(lxmusic_counterpart(&online("netease", "123456"), &["tx"]).is_none());
    }
}
