// A playable track, local or from an online platform.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A credited artist identified within the track's platform, in the original credit order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtistRef {
    pub id: String,
    pub name: String,
}

/// Optional platform metadata retained for external address resolvers; never contains account credentials.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnlineTrackInfo {
    pub album_id: String,
    pub artists: Vec<ArtistRef>,
    pub audio_id: String,
    /// International Standard Recording Code when the provider exposes one.
    #[serde(default)]
    pub isrc: Option<String>,
    /// The name the platform lists the song under without translations or version marks —
    /// upstream data.originalName (qq reads `name` beside the display `title`, kugou
    /// OriSongName or the suffix-stripped title, bodian `name` beside `songName`). The lyric
    /// match searches it when the display title finds nothing.
    #[serde(default)]
    pub original_name: Option<String>,
    pub quality_hashes: std::collections::BTreeMap<crate::AudioQuality, String>,
}

/// How online playback may look beyond a track's own provider for a playable source.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrossProviderMode {
    /// Never substitute audio from another provider.
    Off,
    /// Substitute only after the track's own provider says a subscription is required.
    #[default]
    Fallback,
    /// Try the cross-provider source before the track's own provider.
    PreferYtm,
    /// Search usable providers in quality order before falling back to the track's own provider.
    BestQuality,
}

/// Where an online track lives: a platform id such as `netease` and the platform's song id.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OnlineId {
    pub provider: String,
    pub id: String,
}

impl OnlineId {
    /// A stable negative id, so online tracks never collide with the library's positive row ids.
    pub fn track_id(&self) -> i64 {
        let mut hasher = DefaultHasher::new();
        self.hash(&mut hasher);
        -((hasher.finish() >> 1) as i64) - 1
    }
}

/// The gains a file's ReplayGain tags carry, in dB.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ReplayGain {
    pub track_db: Option<f32>,
    pub album_db: Option<f32>,
    /// Linear peak amplitudes as the tags write them; absent on files scanned
    /// before the peaks were read.
    #[serde(default)]
    pub track_peak: Option<f32>,
    #[serde(default)]
    pub album_peak: Option<f32>,
}

impl ReplayGain {
    /// What the mode applies: the track gain, the album gain falling back to the track gain, or none.
    pub fn gain_db(self, album: bool) -> Option<f32> {
        if album { self.album_db.or(self.track_db) } else { self.track_db }
    }

    /// The peak the mode reads, upstream's `albumPeak ?? trackPeak` / `trackPeak`.
    pub fn peak(self, album: bool) -> Option<f32> {
        if album { self.album_peak.or(self.track_peak) } else { self.track_peak }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: i64,
    /// The local file, or the cached download of an online track (empty until downloaded).
    pub path: PathBuf,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    /// Length in seconds; zero when the source did not say.
    pub duration: f64,
    #[serde(default)]
    pub online: Option<OnlineId>,
    #[serde(default)]
    pub online_info: Option<OnlineTrackInfo>,
    /// Cover image address from an online search, when the platform sent one.
    #[serde(default)]
    pub cover_url: Option<String>,
    /// Gains the file's tags carry; online platforms do not hand any out.
    #[serde(default)]
    pub replay_gain: Option<ReplayGain>,
    /// Tempo in beats per minute, from the file's tag or this PC's measurement.
    #[serde(default)]
    pub bpm: Option<f32>,
    /// Marked explicit by the provider or file metadata. Absent metadata means false, not known-clean.
    #[serde(default)]
    pub explicit: bool,
    /// File modification time in unix seconds, recorded at scan time; zero when unknown.
    #[serde(default)]
    pub mtime: i64,
    /// The scan saw renderable unsynchronised lyrics embedded in the file tags
    /// (upstream `hasEmbeddedLyrics`). Online snapshots default false.
    #[serde(default)]
    pub has_embedded_lyrics: bool,
}

impl Track {
    /// `Artist - Title` when the artist is known, otherwise the title alone.
    pub fn display_name(&self) -> String {
        match &self.artist {
            Some(artist) => format!("{artist} - {}", self.title),
            None => self.title.clone(),
        }
    }
}
