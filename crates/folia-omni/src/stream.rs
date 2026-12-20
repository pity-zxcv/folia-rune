// Picking a playable stream out of a platform's format list, as pure data so tests need no network.

use folia_core::{AudioQuality, ReplayGain};
use serde_json::Value;

/// One YouTube audio format chosen out of InnerTube's list. It is directly addressable when
/// `signature_cipher` is absent; a ciphered choice has an empty `url` until the provider solves it.
#[derive(Debug, Clone, PartialEq)]
pub struct YtmAudio {
    pub url: String,
    pub extension: &'static str,
    pub bitrate: u64,
    /// The format's own loudness figure, when YouTube put one on it.
    pub loudness_db: Option<f32>,
    pub signature_cipher: Option<String>,
    pub(crate) format_index: usize,
}

#[derive(Debug, Clone)]
struct Candidate {
    url: Option<String>,
    signature_cipher: Option<String>,
    extension: &'static str,
    bitrate: u64,
    itag: Option<u64>,
    loudness_db: Option<f32>,
    index: usize,
}

fn candidates(formats: &Value) -> Vec<Candidate> {
    let Some(entries) = formats.as_array() else { return Vec::new() };
    entries
        .iter()
        .enumerate()
        .filter_map(|(index, format)| {
            let mime = format.get("mimeType").and_then(Value::as_str)?;
            let extension = if mime.starts_with("audio/mp4") {
                "m4a"
            } else if mime.starts_with("audio/webm") {
                "webm"
            } else {
                return None;
            };
            let url =
                format.get("url").and_then(Value::as_str).filter(|url| url.starts_with("https://")).map(str::to_owned);
            let signature_cipher = format
                .get("signatureCipher")
                .and_then(Value::as_str)
                .filter(|cipher| !cipher.is_empty())
                .map(str::to_owned);
            if url.is_none() && signature_cipher.is_none() {
                return None;
            }
            let bitrate = format
                .get("averageBitrate")
                .and_then(Value::as_u64)
                .or_else(|| format.get("bitrate").and_then(Value::as_u64))
                .unwrap_or(0);
            let loudness_db = number(format.get("loudnessDb")).or_else(|| number(format.get("loudness_db")));
            let itag = format.get("itag").and_then(Value::as_u64);
            Some(Candidate { url, signature_cipher, extension, bitrate, itag, loudness_db, index })
        })
        .collect()
}

fn number(value: Option<&Value>) -> Option<f32> {
    value.and_then(Value::as_f64).filter(|n| n.is_finite()).map(|n| n as f32)
}

fn into_audio(candidate: Candidate) -> YtmAudio {
    YtmAudio {
        url: candidate.url.unwrap_or_default(),
        extension: candidate.extension,
        bitrate: candidate.bitrate,
        loudness_db: candidate.loudness_db,
        signature_cipher: candidate.signature_cipher,
        format_index: candidate.index,
    }
}

/// The standard guest tier: YouTube's roughly 64 kbit/s Opus stream. Itag 250 is that tier where
/// YouTube labels it; without the label the Opus nearest 64 kbit/s wins, and without Opus the
/// nearest audio format of any container. AAC is not preferred here even at a similar bitrate:
/// Opus is the more efficient codec and the tier's defining stream is Opus.
fn standard_audio(entries: Vec<Candidate>) -> Option<YtmAudio> {
    let mut opus: Vec<Candidate> =
        entries.iter().filter(|entry| entry.extension == "webm" && entry.bitrate >= 40_000).cloned().collect();
    if let Some(exact) = opus.iter().find(|entry| entry.itag == Some(250)) {
        return Some(into_audio(exact.clone()));
    }
    opus.sort_by_key(|entry| entry.bitrate.abs_diff(64_000));
    if let Some(best) = opus.into_iter().next() {
        return Some(into_audio(best));
    }
    let mut entries = entries;
    entries.sort_by_key(|entry| entry.bitrate.abs_diff(64_000));
    entries.into_iter().next().map(into_audio)
}

/// The high guest tier: the best-sounding stream, with AAC in MP4 preferred at near parity because
/// its seek table is the reliable one in every player Folia targets. WebM/Opus must carry a real
/// bitrate margin (25%) before its codec advantage outweighs that container choice.
fn high_audio(entries: Vec<Candidate>) -> Option<YtmAudio> {
    let mut mp4: Option<Candidate> = None;
    let mut webm: Option<Candidate> = None;
    for entry in entries {
        let slot = if entry.extension == "m4a" { &mut mp4 } else { &mut webm };
        if slot.as_ref().is_none_or(|best| entry.bitrate > best.bitrate) {
            *slot = Some(entry);
        }
    }
    match (mp4, webm) {
        (Some(mp4), Some(webm)) if webm.bitrate > mp4.bitrate * 5 / 4 => Some(into_audio(webm)),
        (Some(mp4), _) => Some(into_audio(mp4)),
        (None, webm) => webm.map(into_audio),
    }
}

/// The stream of `quality` in a YouTube InnerTube `adaptiveFormats` list. Cipher-only entries are
/// candidates here; callers either solve `signature_cipher` or fall through to a direct-URL entry.
pub fn ytm_audio_for_quality(formats: &Value, quality: AudioQuality) -> Option<YtmAudio> {
    select_audio(formats, quality, &std::collections::BTreeSet::new())
}

/// Same picker with formats already tried and rejected removed. The index is the entry's position
/// in InnerTube's original `adaptiveFormats` array, so it survives duplicate bitrates or ciphers.
pub(crate) fn ytm_audio_for_quality_skipping(
    formats: &Value,
    quality: AudioQuality,
    skip: &std::collections::BTreeSet<usize>,
) -> Option<YtmAudio> {
    select_audio(formats, quality, skip)
}

fn select_audio(formats: &Value, quality: AudioQuality, skip: &std::collections::BTreeSet<usize>) -> Option<YtmAudio> {
    let entries: Vec<Candidate> =
        candidates(formats).into_iter().filter(|entry| !skip.contains(&entry.index)).collect();
    match quality {
        AudioQuality::Standard => standard_audio(entries),
        _ => high_audio(entries),
    }
}

/// Back-compatible form of the high-tier picker used by the original stream-probe tests.
pub fn ytm_best_audio(formats: &Value) -> Option<(String, &'static str, u64)> {
    ytm_audio_for_quality(formats, AudioQuality::High)
        .filter(|audio| audio.signature_cipher.is_none())
        .map(|audio| (audio.url, audio.extension, audio.bitrate))
}

/// YouTube's loudness for the selected format, in dB above its playback target. The format's own
/// figure wins; otherwise the player config's track loudness is compared with its target (default
/// YouTube Music's -14 LUFS). Both camelCase InnerTube keys and youtubei.js's snake-case forms are
/// accepted because the client chain's answer shape has changed before.
pub fn ytm_loudness_db(player: &Value, format_loudness: Option<f32>) -> Option<f32> {
    if format_loudness.is_some_and(|loudness| loudness.is_finite()) {
        return format_loudness;
    }
    let audio = player
        .get("playerConfig")
        .or_else(|| player.get("player_config"))?
        .get("audioConfig")
        .or_else(|| player.get("playerConfig").or_else(|| player.get("player_config"))?.get("audio_config"))?;
    let track = number(audio.get("trackAbsoluteLoudnessLkfs"))
        .or_else(|| number(audio.get("track_absolute_loudness_lkfs")))
        .or_else(|| number(audio.get("perceptualLoudnessDb")))
        .or_else(|| number(audio.get("perceptual_loudness_db")))?;
    let target =
        number(audio.get("loudnessTargetLkfs")).or_else(|| number(audio.get("loudness_target_lkfs"))).unwrap_or(-14.0);
    Some(track - target)
}

/// The ReplayGain form of YouTube's loudness figure. YouTube turns louder-than-target tracks down
/// and leaves quieter ones unboosted because no true peak is supplied; mirror that exactly.
pub fn ytm_replay_gain(loudness_db: Option<f32>) -> Option<ReplayGain> {
    loudness_db.filter(|db| db.is_finite()).map(|db| ReplayGain {
        track_db: Some((-db).min(0.0)),
        album_db: None,
        track_peak: None,
        album_peak: None,
    })
}

/// `(start, end, total)` of a `Content-Range: bytes start-end/total` answer, or nothing when
/// the header is missing or malformed (`*` ranges and totals included).
pub(crate) fn content_range(header: &str) -> Option<(u64, u64, u64)> {
    let (range, total) = header.trim().strip_prefix("bytes ")?.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let (start, end, total) = (start.parse().ok()?, end.parse().ok()?, total.parse().ok()?);
    (end >= start).then_some((start, end, total))
}

/// The total length of a `Content-Range: bytes start-end/total` answer, or nothing when the
/// header is missing or malformed (`*` ranges and totals included).
pub fn content_range_total(header: &str) -> Option<u64> {
    content_range(header).map(|(_, _, total)| total)
}
