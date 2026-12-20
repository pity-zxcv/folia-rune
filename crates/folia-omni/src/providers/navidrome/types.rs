use serde::{Deserialize, Serialize};

// The Subsonic and OpenSubsonic payload shapes the Navidrome provider consumes.

/// Connection settings for one self-hosted Subsonic-compatible server.
///
/// `password` stays out of `Debug` output and is persisted in the OS keyring by the host.
/// Raw stream plus the OpenSubsonic format fields needed by the HiFi signal path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavidromeHifiStream {
    pub url: String,
    pub file_name: Option<String>,
    pub suffix: Option<String>,
    pub content_type: Option<String>,
    pub bit_rate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub sampling_rate: Option<u32>,
    pub channel_count: Option<u32>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct NavidromeConnection {
    #[serde(rename = "serverUrl")]
    pub server_url: String,
    pub username: String,
    #[serde(rename = "passwordHash")]
    pub password: String,
    #[serde(default)]
    pub origin: String,
}

impl std::fmt::Debug for NavidromeConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NavidromeConnection")
            .field("server_url", &self.server_url)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .field("origin", &self.origin)
            .finish()
    }
}

/// One artist card on the self-hosted home; `track_count` is the server's album count, as upstream shows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NavidromeArtistCard {
    pub id: String,
    pub name: String,
    pub cover_url: Option<String>,
    pub track_count: Option<u32>,
}

/// The five-section Navidrome home overview. Albums and playlists are card-ready collections; the two virtual
/// playlists keep only their card cover/count here and are materialized by the UI with localized names.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NavidromeHomeData {
    pub albums: Vec<crate::Collection>,
    pub recently_added_albums: Vec<crate::Collection>,
    pub recently_played_albums: Vec<crate::Collection>,
    pub playlists: Vec<crate::Collection>,
    pub artists: Vec<NavidromeArtistCard>,
    pub random_cover_url: Option<String>,
    pub random_track_count: u32,
    pub favorites_cover_url: Option<String>,
    pub favorites_track_count: u32,
}

/// The server profile shown in settings (`NavidromeServerProfile`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NavidromeServerProfile {
    #[serde(rename = "fetchedAt")]
    pub fetched_at: u64,
    #[serde(rename = "apiVersion")]
    pub api_version: Option<String>,
    #[serde(rename = "serverType")]
    pub server_type: Option<String>,
    #[serde(rename = "serverVersion")]
    pub server_version: Option<String>,
    #[serde(rename = "openSubsonic")]
    pub open_subsonic: bool,
    #[serde(rename = "openSubsonicExtensions")]
    pub open_subsonic_extensions: Vec<OpenSubsonicExtension>,
    pub capabilities: NavidromeCapabilities,
    pub user: Option<NavidromeUserProfile>,
    #[serde(rename = "musicFolders")]
    pub music_folders: Vec<MusicFolder>,
    pub license: Option<NavidromeLicense>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NavidromeCapabilities {
    #[serde(rename = "openSubsonic")]
    pub open_subsonic: bool,
    #[serde(rename = "extensionVersions")]
    pub extension_versions: std::collections::BTreeMap<String, Vec<u32>>,
    #[serde(rename = "supportsApiKeyAuthentication")]
    pub supports_api_key_authentication: bool,
    #[serde(rename = "supportsFormPost")]
    pub supports_form_post: bool,
    #[serde(rename = "supportsPlaybackReport")]
    pub supports_playback_report: bool,
    #[serde(rename = "supportsSongLyrics")]
    pub supports_song_lyrics: bool,
    #[serde(rename = "supportsTranscoding")]
    pub supports_transcoding: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NavidromeUserProfile {
    pub username: String,
    pub email: Option<String>,
    pub scrobbling_enabled: bool,
    pub admin_role: bool,
    pub settings_role: bool,
    pub download_role: bool,
    pub upload_role: bool,
    pub playlist_role: bool,
    pub cover_art_role: bool,
    pub comment_role: bool,
    pub podcast_role: bool,
    pub stream_role: bool,
    pub jukebox_role: bool,
    pub share_role: bool,
    pub video_conversion_role: bool,
    pub avatar_last_changed: Option<String>,
    pub folder: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NavidromeLicense {
    pub valid: bool,
    pub email: Option<String>,
    pub license_expires: Option<String>,
    pub trial_expires: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenSubsonicExtension {
    pub name: String,
    #[serde(default)]
    pub versions: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MusicFolder {
    pub id: serde_json::Value,
    pub name: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubsonicSong {
    pub id: String,
    pub parent: Option<String>,
    pub is_dir: bool,
    pub title: String,
    pub album: Option<String>,
    pub artist: Option<String>,
    pub track: Option<u32>,
    pub year: Option<u32>,
    pub genre: Option<String>,
    pub cover_art: Option<String>,
    pub size: Option<u64>,
    pub content_type: Option<String>,
    pub suffix: Option<String>,
    pub duration: Option<f64>,
    pub bit_rate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub sampling_rate: Option<u32>,
    pub channel_count: Option<u32>,
    pub path: Option<String>,
    pub is_video: bool,
    pub user_rating: Option<u8>,
    pub average_rating: Option<f64>,
    pub play_count: Option<u32>,
    pub disc_number: Option<u32>,
    pub created: Option<String>,
    pub starred: Option<String>,
    pub album_id: Option<String>,
    pub artist_id: Option<String>,
    #[serde(rename = "type")]
    pub media_type: Option<String>,
    pub media_type_name: Option<String>,
    pub bookmark_position: Option<u64>,
    pub original_width: Option<u32>,
    pub original_height: Option<u32>,
    pub played: Option<String>,
    pub bpm: Option<u32>,
    pub comment: Option<String>,
    pub sort_name: Option<String>,
    pub music_brainz_id: Option<String>,
    pub genres: Vec<SubsonicGenre>,
    pub artists: Vec<SubsonicArtistId>,
    pub display_artist: Option<String>,
    pub album_artists: Vec<SubsonicArtistId>,
    pub display_album_artist: Option<String>,
    pub display_composer: Option<String>,
    pub replay_gain: Option<SubsonicReplayGain>,
    pub explicit_status: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SubsonicArtistId {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SubsonicGenre {
    pub value: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicReplayGain {
    pub track_gain: Option<f64>,
    pub album_gain: Option<f64>,
    pub track_peak: Option<f64>,
    pub album_peak: Option<f64>,
    pub base_gain: Option<f64>,
    pub fallback_gain: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubsonicAlbum {
    pub id: String,
    pub parent: Option<String>,
    pub is_dir: bool,
    pub title: String,
    pub name: String,
    pub album: Option<String>,
    pub artist: Option<String>,
    pub year: Option<u32>,
    pub genre: Option<String>,
    pub cover_art: Option<String>,
    pub duration: Option<f64>,
    pub play_count: Option<u32>,
    pub created: Option<String>,
    pub starred: Option<String>,
    pub artist_id: Option<String>,
    pub song_count: Option<u32>,
    pub is_video: bool,
    pub played: Option<String>,
    pub bpm: Option<u32>,
    pub comment: Option<String>,
    pub sort_name: Option<String>,
    pub music_brainz_id: Option<String>,
    pub genres: Vec<SubsonicGenre>,
    pub artists: Vec<SubsonicArtistId>,
    pub display_artist: Option<String>,
    pub album_artists: Vec<SubsonicArtistId>,
    pub display_album_artist: Option<String>,
    pub display_composer: Option<String>,
    pub original_release_date: Option<SubsonicItemDate>,
    pub release_date: Option<SubsonicItemDate>,
    pub song: Vec<SubsonicSong>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SubsonicItemDate {
    pub year: Option<u32>,
    pub month: Option<u32>,
    pub day: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubsonicArtist {
    pub id: String,
    pub name: String,
    pub cover_art: Option<String>,
    pub artist_image_url: Option<String>,
    pub album_count: Option<u32>,
    pub starred: Option<String>,
    pub user_rating: Option<u8>,
    pub average_rating: Option<f64>,
    pub music_brainz_id: Option<String>,
    pub sort_name: Option<String>,
    pub roles: Vec<String>,
    pub album: Vec<SubsonicAlbum>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubsonicPlaylist {
    pub id: String,
    pub name: String,
    pub comment: Option<String>,
    pub owner: Option<String>,
    pub public: Option<bool>,
    pub song_count: Option<u32>,
    pub duration: Option<f64>,
    pub created: Option<String>,
    pub changed: Option<String>,
    pub cover_art: Option<String>,
    pub allowed_user: Vec<String>,
    pub entry: Vec<SubsonicSong>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubsonicStructuredLyric {
    pub display_artist: Option<String>,
    pub display_title: Option<String>,
    pub lang: Option<String>,
    pub kind: Option<String>,
    pub offset: Option<f64>,
    pub synced: bool,
    pub line: Vec<SubsonicStructuredLyricLine>,
    pub cue_line: Vec<SubsonicStructuredLyricCueLine>,
    pub agents: Vec<SubsonicStructuredLyricAgent>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SubsonicStructuredLyricLine {
    pub start: Option<f64>,
    pub value: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubsonicStructuredLyricCueLine {
    pub index: usize,
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub value: String,
    pub agent_id: Option<String>,
    pub cue: Vec<SubsonicStructuredLyricCue>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubsonicStructuredLyricCue {
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub value: String,
    pub byte_start: Option<u64>,
    pub byte_end: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SubsonicStructuredLyricAgent {
    pub id: String,
    pub role: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicErrorPayload {
    pub code: i32,
    pub message: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubsonicLyrics {
    pub artist: Option<String>,
    pub title: Option<String>,
    pub value: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubsonicLyricsBySongId {
    pub artist: Option<String>,
    pub title: Option<String>,
    pub structured_lyrics: serde_json::Value,
    pub lyrics: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubsonicUser {
    pub username: Option<String>,
    pub email: Option<String>,
    pub admin_role: bool,
    pub scrobbling_enabled: bool,
    pub download_role: bool,
    pub stream_role: bool,
}
