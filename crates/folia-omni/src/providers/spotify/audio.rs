// Spotify's own audio through librespot (MIT): an access-point session with the account's token,
// the track's Ogg Vorbis file from the CDN, decrypted with its audio key in publishable chunks.

use std::collections::{HashSet, VecDeque};
use std::io::Read;

use folia_core::AudioQuality;
use librespot_audio::{AudioDecrypt, AudioFile};
use librespot_core::authentication::Credentials;
use librespot_core::{Session, SessionConfig, SpotifyId, SpotifyUri};
use librespot_metadata::audio::AudioFileFormat;
use librespot_metadata::{Metadata, Track};

use crate::{AudioChunkSink, OmniError, StreamingAudioFile};

/// `BITRATES`: `standard` prefers 160 kbit/s and `high` 320; 96 remains the floor rather than a failure.
const STANDARD: [AudioFileFormat; 2] = [AudioFileFormat::OGG_VORBIS_160, AudioFileFormat::OGG_VORBIS_96];
const HIGH: [AudioFileFormat; 3] =
    [AudioFileFormat::OGG_VORBIS_320, AudioFileFormat::OGG_VORBIS_160, AudioFileFormat::OGG_VORBIS_96];
const CHUNK: usize = 64 * 1024;
const MAX_ALTERNATIVES: usize = 8;
const OGG_MAGIC_WINDOW: usize = 4096;
/// Spotify encrypts and carries a fixed 167-byte non-Ogg lead before the first Vorbis page.
const SPOTIFY_OGG_LEAD: u64 = 0xa7;

fn formats(quality: AudioQuality) -> &'static [AudioFileFormat] {
    match quality {
        AudioQuality::Standard => &STANDARD,
        _ => &HIGH,
    }
}

fn bitrate(format: AudioFileFormat) -> usize {
    match format {
        AudioFileFormat::OGG_VORBIS_320 => 320,
        AudioFileFormat::OGG_VORBIS_160 => 160,
        _ => 96,
    }
}

fn level(format: AudioFileFormat) -> AudioQuality {
    if format == AudioFileFormat::OGG_VORBIS_320 { AudioQuality::High } else { AudioQuality::Standard }
}

fn file_of(track: &Track, quality: AudioQuality) -> Option<(AudioFileFormat, librespot_core::FileId)> {
    formats(quality).iter().find_map(|format| track.files.get(format).map(|file| (*format, *file)))
}

/// The requested track first, then Spotify's alternative versions breadth-first. Regional and
/// reuploaded Spotify tracks often carry no file on the canonical id while linking the playable one.
async fn select_file(
    session: &Session,
    first: SpotifyId,
    quality: AudioQuality,
) -> Result<(SpotifyId, AudioFileFormat, librespot_core::FileId), OmniError> {
    let mut pending = VecDeque::from([first]);
    let mut seen = HashSet::new();
    while let Some(id) = pending.pop_front() {
        if !seen.insert(id) || seen.len() > MAX_ALTERNATIVES {
            continue;
        }
        let track = Track::get(session, &SpotifyUri::Track { id }).await.map_err(spotify_error)?;
        if let Some((format, file)) = file_of(&track, quality) {
            return Ok((id, format, file));
        }
        for alternative in track.alternatives.iter() {
            if let SpotifyUri::Track { id } = alternative {
                pending.push_back(*id);
            }
        }
    }
    Err(OmniError::Unavailable)
}

/// Strips Spotify's small non-Ogg lead while streaming. Until the first `OggS` magic arrives only
/// a bounded prefix is remembered; after it every byte passes straight through without a copy.
struct OggTrim {
    pending: Vec<u8>,
    open: bool,
}

impl OggTrim {
    fn new() -> Self {
        Self { pending: Vec::new(), open: false }
    }

    fn feed(&mut self, chunk: &[u8], sink: &mut dyn AudioChunkSink) -> Result<(), OmniError> {
        if self.open {
            return sink.write_chunk(chunk);
        }
        self.pending.extend_from_slice(chunk);
        if let Some(at) = self.pending.windows(4).position(|magic| magic == b"OggS") {
            let rest = self.pending.split_off(at);
            self.pending.clear();
            self.open = true;
            return sink.write_chunk(&rest);
        }
        if self.pending.len() > OGG_MAGIC_WINDOW {
            let keep = self.pending.len() - 3;
            let flush: Vec<u8> = self.pending.drain(..keep).collect();
            sink.write_chunk(&flush)?;
        }
        Ok(())
    }

    fn finish(mut self, sink: &mut dyn AudioChunkSink) -> Result<(), OmniError> {
        if !self.pending.is_empty() {
            let pending = std::mem::take(&mut self.pending);
            sink.write_chunk(&pending)?;
        }
        Ok(())
    }
}

fn produce_decrypted(
    encrypted: AudioFile,
    key: librespot_core::audio_key::AudioKey,
    sink: &mut dyn AudioChunkSink,
) -> Result<(), OmniError> {
    let mut decrypted = AudioDecrypt::new(Some(key), encrypted);
    let mut trim = OggTrim::new();
    let mut chunk = vec![0_u8; CHUNK];
    loop {
        let read = decrypted
            .read(&mut chunk)
            .map_err(|err| OmniError::Response(format!("spotify audio did not download: {err}")))?;
        if read == 0 {
            break;
        }
        trim.feed(&chunk[..read], sink)?;
    }
    trim.finish(sink)
}

/// One connected session, kept while its token is the one it was opened with.
pub struct Player {
    session: tokio::sync::Mutex<Option<(String, Session)>>,
}

impl Default for Player {
    fn default() -> Self {
        Self { session: tokio::sync::Mutex::new(None) }
    }
}

impl Player {
    /// Drops the session (sign-in, sign-out).
    pub async fn clear(&self) {
        if let Some((_, session)) = self.session.lock().await.take() {
            session.shutdown();
        }
    }

    /// Opens the decrypted file as a blocking chunk producer at `quality` or the nearest file Spotify has.
    pub async fn stream(&self, token: &str, id: &str, quality: AudioQuality) -> Result<StreamingAudioFile, OmniError> {
        let session = self.connect(token).await?;
        let track_id =
            SpotifyId::from_base62(id).map_err(|err| OmniError::Response(format!("not a Spotify track: {err}")))?;
        let (track_id, format, file_id) = select_file(&session, track_id, quality).await?;
        let key = session.audio_key().request(track_id, file_id).await.map_err(spotify_error)?;
        let encrypted = AudioFile::open(&session, file_id, bitrate(format) * 1024 / 8).await.map_err(spotify_error)?;
        let total = encrypted
            .get_stream_loader_controller()
            .ok()
            .map(|controller| (controller.len() as u64).saturating_sub(SPOTIFY_OGG_LEAD));
        let actual = level(format);
        tracing::info!(bitrate = bitrate(format), level = actual.id(), bytes = total, "spotify audio stream opened");
        Ok(StreamingAudioFile {
            extension: "ogg".to_owned(),
            level: actual,
            total,
            produce: Box::new(move |sink| produce_decrypted(encrypted, key, sink)),
        })
    }

    /// The recording ISRC from Spotify's metadata service. Catalogue reads do not always carry it.
    pub async fn track_isrc(&self, token: &str, id: &str) -> Result<Option<String>, OmniError> {
        let session = self.connect(token).await?;
        let track_id =
            SpotifyId::from_base62(id).map_err(|err| OmniError::Response(format!("not a Spotify track: {err}")))?;
        let track = Track::get(&session, &SpotifyUri::Track { id: track_id }).await.map_err(spotify_error)?;
        Ok(track
            .external_ids
            .iter()
            .find(|external| external.external_type.eq_ignore_ascii_case("isrc"))
            .map(|external| external.id.clone())
            .filter(|id| !id.trim().is_empty()))
    }

    /// A session connected with `token`, reused while the token stands.
    async fn connect(&self, token: &str) -> Result<Session, OmniError> {
        let mut kept = self.session.lock().await;
        if let Some((held, session)) = kept.as_ref()
            && held == token
            && !session.is_invalid()
        {
            return Ok(session.clone());
        }
        if let Some((_, old)) = kept.take() {
            old.shutdown();
        }
        let config = SessionConfig { client_id: super::signin::CLIENT_ID.to_owned(), ..SessionConfig::default() };
        let session = Session::new(config, None);
        session.connect(Credentials::with_access_token(token), false).await.map_err(spotify_error)?;
        tracing::info!("spotify audio session connected");
        *kept = Some((token.to_owned(), session.clone()));
        Ok(session)
    }
}

fn spotify_error(err: librespot_core::Error) -> OmniError {
    tracing::warn!(error = %err, "spotify audio refused");
    OmniError::Response(format!("Spotify audio: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sink {
        chunks: Vec<Vec<u8>>,
    }

    impl AudioChunkSink for Sink {
        fn write_chunk(&mut self, chunk: &[u8]) -> Result<(), OmniError> {
            self.chunks.push(chunk.to_vec());
            Ok(())
        }
    }

    #[test]
    fn format_fallbacks_include_the_96kbps_floor() {
        assert_eq!(formats(AudioQuality::Standard).last(), Some(&AudioFileFormat::OGG_VORBIS_96));
        assert_eq!(formats(AudioQuality::High).last(), Some(&AudioFileFormat::OGG_VORBIS_96));
        assert_eq!(level(AudioFileFormat::OGG_VORBIS_96), AudioQuality::Standard);
    }

    #[test]
    fn ogg_lead_is_trimmed_across_chunk_boundaries() -> Result<(), OmniError> {
        let mut trim = OggTrim::new();
        let mut sink = Sink { chunks: Vec::new() };
        trim.feed(b"spotify-lead-Og", &mut sink)?;
        trim.feed(b"gSfirst", &mut sink)?;
        trim.feed(b"second", &mut sink)?;
        trim.finish(&mut sink)?;
        assert_eq!(sink.chunks.concat(), b"OggSfirstsecond");
        Ok(())
    }

    #[test]
    fn a_stream_without_ogg_magic_still_passes_its_bytes() -> Result<(), OmniError> {
        let mut trim = OggTrim::new();
        let mut sink = Sink { chunks: Vec::new() };
        trim.feed(b"abc", &mut sink)?;
        trim.finish(&mut sink)?;
        assert_eq!(sink.chunks.concat(), b"abc");
        Ok(())
    }
}
