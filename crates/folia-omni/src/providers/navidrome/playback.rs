use folia_core::{AudioQuality, Line, Lyrics, OnlineId, Word};
use serde::Deserialize;

use crate::{AudioSource, OmniError, ProviderLyrics};

use super::catalog;
use super::client::{NavidromeClient, param};
use super::types::{SubsonicSong, SubsonicStructuredLyric};

// Stream resolution, ReplayGain and OpenSubsonic structured lyrics.

#[derive(Debug, Deserialize)]
struct SongPayload {
    song: Option<SubsonicSong>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LyricsPayload {
    lyrics_list: Option<LyricsList>,
    lyrics: Option<LegacyLyrics>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LyricsList {
    structured_lyrics: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct LegacyLyrics {
    value: Option<String>,
}

pub async fn song(client: &NavidromeClient, id: &str) -> Result<SubsonicSong, OmniError> {
    let payload: SongPayload = client.fetch("getSong", &[param("id", id)]).await?;
    payload.song.ok_or(OmniError::Unavailable)
}

fn lossless_suffix(suffix: &str) -> bool {
    matches!(
        suffix.to_ascii_lowercase().as_str(),
        "flac" | "alac" | "wav" | "wave" | "aiff" | "aif" | "ape" | "dsf" | "dff"
    )
}

fn quality_of(song: &SubsonicSong) -> AudioQuality {
    let bit_depth = song.bit_depth.unwrap_or(0);
    let sampling_rate = song.sampling_rate.unwrap_or(0);
    if bit_depth > 16 || sampling_rate > 48_000 {
        return AudioQuality::Hires;
    }
    if song.suffix.as_deref().is_some_and(lossless_suffix) {
        return AudioQuality::Lossless;
    }
    if song.bit_rate.unwrap_or(0) >= 256 { AudioQuality::High } else { AudioQuality::Standard }
}

fn replay_gain(song: &SubsonicSong) -> Option<folia_core::ReplayGain> {
    song.replay_gain.as_ref().and_then(|gain| {
        let track_db = gain.track_gain.map(|gain| gain as f32);
        let album_db = gain.album_gain.map(|gain| gain as f32);
        (track_db.is_some() || album_db.is_some()).then_some(folia_core::ReplayGain {
            track_db,
            album_db,
            track_peak: gain.track_peak.map(|peak| peak as f32),
            album_peak: gain.album_peak.map(|peak| peak as f32),
        })
    })
}

pub async fn audio_source(client: &NavidromeClient, song_id: &OnlineId) -> Result<AudioSource, OmniError> {
    if song_id.provider != catalog::ID {
        return Err(OmniError::Unsupported("a song from another provider"));
    }
    let song = song(client, &song_id.id).await?;
    if song.is_video {
        return Err(OmniError::Unavailable);
    }
    let url = client.stream_url(&song.id, None)?;
    Ok(AudioSource {
        url,
        extension: song.suffix.clone().unwrap_or_else(|| "mp3".to_owned()).trim_start_matches('.').to_ascii_lowercase(),
        preview: false,
                clip_start_ms: None,
        level: quality_of(&song),
        replay_gain: replay_gain(&song),
    })
}

fn finite_ms(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite()).map(|value| value / 1000.0)
}

fn offset_seconds(lyrics: &SubsonicStructuredLyric) -> f64 {
    finite_ms(lyrics.offset).unwrap_or(0.0)
}

fn adjusted(value: Option<f64>, lyrics: &SubsonicStructuredLyric) -> Option<f64> {
    finite_ms(value).map(|value| value + offset_seconds(lyrics))
}

fn nonempty(lyrics: &SubsonicStructuredLyric) -> bool {
    lyrics.line.iter().any(|line| !line.value.trim().is_empty())
}

fn has_cue_timing(lyrics: &SubsonicStructuredLyric) -> bool {
    lyrics.cue_line.iter().any(|line| line.cue.iter().any(|cue| finite_ms(cue.start).is_some()))
}

fn enhanced_text(text: &str) -> bool {
    folia_lyrics::Format::detect(text) == folia_lyrics::Format::EnhancedLrc
}

fn has_enhanced_line_timing(lyrics: &SubsonicStructuredLyric) -> bool {
    lyrics.line.iter().any(|line| enhanced_text(&line.value))
}

fn select_preferred<'a>(items: &'a [SubsonicStructuredLyric], kind: &str) -> Option<&'a SubsonicStructuredLyric> {
    let candidates =
        items.iter().filter(|item| item.kind.as_deref() == Some(kind) && nonempty(item)).collect::<Vec<_>>();
    if kind == "main" {
        let fallback = items.iter().filter(|item| nonempty(item)).collect::<Vec<_>>();
        return candidates
            .iter()
            .copied()
            .find(|item| has_cue_timing(item))
            .or_else(|| candidates.iter().copied().find(|item| has_enhanced_line_timing(item)))
            .or_else(|| candidates.iter().copied().find(|item| item.synced))
            .or_else(|| candidates.first().copied())
            .or_else(|| fallback.iter().copied().find(|item| has_cue_timing(item)))
            .or_else(|| fallback.iter().copied().find(|item| has_enhanced_line_timing(item)))
            .or_else(|| fallback.iter().copied().find(|item| item.synced))
            .or_else(|| fallback.first().copied());
    }
    candidates.iter().copied().find(|item| item.synced).or_else(|| candidates.first().copied())
}

fn pick_main_cue_lines(lyrics: &SubsonicStructuredLyric) -> Vec<&super::types::SubsonicStructuredLyricCueLine> {
    let main_agents = lyrics
        .agents
        .iter()
        .filter(|agent| agent.role.as_deref() == Some("main"))
        .map(|agent| agent.id.as_str())
        .collect::<std::collections::HashSet<_>>();
    let mut by_index = std::collections::BTreeMap::<usize, &super::types::SubsonicStructuredLyricCueLine>::new();
    for cue_line in &lyrics.cue_line {
        let replace = match by_index.get(&cue_line.index) {
            None => true,
            Some(existing) => {
                let cue_main = cue_line.agent_id.as_deref().is_some_and(|id| main_agents.contains(id));
                let existing_main = existing.agent_id.as_deref().is_some_and(|id| main_agents.contains(id));
                cue_main && !existing_main
            }
        };
        if replace {
            by_index.insert(cue_line.index, cue_line);
        }
    }
    by_index.into_values().collect()
}

fn inline_alternates(
    lyrics: &SubsonicStructuredLyric,
    cue_line: &super::types::SubsonicStructuredLyricCueLine,
) -> (Option<String>, Option<String>) {
    let Some(main_line) = lyrics.line.get(cue_line.index) else { return (None, None) };
    let mut alternates = Vec::new();
    let mut index = cue_line.index + 1;
    while index < lyrics.line.len()
        && lyrics.line[index].start == main_line.start
        && !lyrics.cue_line.iter().any(|candidate| candidate.index == index)
    {
        let value = lyrics.line[index].value.trim();
        if !value.is_empty() && value != cue_line.value.trim() {
            alternates.push(value.to_owned());
        }
        index += 1;
    }
    match alternates.len() {
        0 => (None, None),
        1 => (Some(alternates.remove(0)), None),
        _ => (Some(alternates[0].clone()), alternates.get(1).cloned()),
    }
}

fn timed_entries(lyrics: Option<&SubsonicStructuredLyric>) -> Vec<(f64, String)> {
    let Some(lyrics) = lyrics else { return Vec::new() };
    let mut entries = lyrics
        .line
        .iter()
        .filter_map(|line| {
            let text = line.value.trim();
            (!text.is_empty()).then(|| adjusted(line.start, lyrics).map(|start| (start, text.to_owned())))?
        })
        .collect::<Vec<_>>();
    entries.sort_by(|left, right| left.0.total_cmp(&right.0));
    entries
}

fn nearest_entries(lines: &[Line], entries: &[(f64, String)]) -> Vec<Option<String>> {
    let mut used = vec![false; entries.len()];
    lines
        .iter()
        .map(|line| {
            let found = entries
                .iter()
                .enumerate()
                .filter(|(index, _)| !used[*index])
                .min_by(|(_, left), (_, right)| (left.0 - line.start).abs().total_cmp(&(right.0 - line.start).abs()))
                .filter(|(_, (start, _))| (start - line.start).abs() <= 0.5)
                .map(|(index, (_, text))| (index, text.clone()));
            if let Some((index, _)) = found {
                used[index] = true;
            }
            found.map(|(_, text)| text)
        })
        .collect()
}

fn parse_line_lyrics(lyrics: &SubsonicStructuredLyric) -> Option<Lyrics> {
    if !lyrics.synced || has_enhanced_line_timing(lyrics) {
        return None;
    }
    let entries = timed_entries(Some(lyrics));
    if entries.is_empty() || entries.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return None;
    }
    let lrc = entries
        .iter()
        .map(|(start, text)| {
            let minutes = (start.max(0.0) / 60.0).floor() as u32;
            let seconds = start.max(0.0) - minutes as f64 * 60.0;
            format!("[{minutes:02}:{seconds:05.2}]{text}")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let mut parsed = folia_lyrics::parse(folia_lyrics::Format::Lrc, &lrc, "", "");
    parsed.title = lyrics.display_title.clone();
    parsed.artist = lyrics.display_artist.clone();
    Some(parsed)
}

/// Converts OpenSubsonic cue timing into native word timing, milliseconds to seconds plus the track offset.
pub fn parse_structured(lyrics: &SubsonicStructuredLyric) -> Option<Lyrics> {
    let cue_lines = pick_main_cue_lines(lyrics)
        .into_iter()
        .filter(|cue_line| cue_line.cue.iter().any(|cue| finite_ms(cue.start).is_some()))
        .collect::<Vec<_>>();
    if cue_lines.is_empty() {
        return parse_line_lyrics(lyrics);
    }
    let mut lines = Vec::new();
    for (line_index, cue_line) in cue_lines.iter().enumerate() {
        let start = adjusted(cue_line.start, lyrics)
            .or_else(|| adjusted(cue_line.cue.first().and_then(|cue| cue.start), lyrics))
            .unwrap_or(0.0);
        let next_line_start = cue_lines.get(line_index + 1).and_then(|line| adjusted(line.start, lyrics));
        let explicit_end = adjusted(cue_line.end, lyrics);
        let fallback_end = explicit_end.or(next_line_start).unwrap_or(start + 5.0);
        let mut words = Vec::new();
        for (word_index, cue) in cue_line.cue.iter().enumerate() {
            let Some(word_start) = adjusted(cue.start, lyrics) else { continue };
            let next_word_start = cue_line.cue.get(word_index + 1).and_then(|next| adjusted(next.start, lyrics));
            let word_end =
                adjusted(cue.end, lyrics).or(next_word_start).unwrap_or(fallback_end).max(word_start + 0.001);
            words.push(Word { text: cue.value.clone(), start: word_start, end: word_end, syllables: None });
        }
        if words.is_empty() {
            continue;
        }
        let end = explicit_end.or_else(|| words.last().map(|word| word.end)).unwrap_or(fallback_end).max(start + 0.001);
        let (translation, romanization) = inline_alternates(lyrics, cue_line);
        lines.push(Line {
            text: if cue_line.value.is_empty() {
                words.iter().map(|word| word.text.as_str()).collect()
            } else {
                cue_line.value.clone()
            },
            words,
            start,
            end,
            translation,
            romanization,
            ..Default::default()
        });
    }
    (!lines.is_empty()).then(|| Lyrics {
        lines,
        title: lyrics.display_title.clone(),
        artist: lyrics.display_artist.clone(),
        word_timed: true,
    })
}

fn parse_collection(items: &[SubsonicStructuredLyric]) -> Option<Lyrics> {
    let main = select_preferred(items, "main")?;
    let mut parsed = parse_structured(main)?;
    let translations = nearest_entries(&parsed.lines, &timed_entries(select_preferred(items, "translation")));
    let romanizations = nearest_entries(&parsed.lines, &timed_entries(select_preferred(items, "pronunciation")));
    for ((line, translation), romanization) in parsed.lines.iter_mut().zip(translations).zip(romanizations) {
        if line.translation.is_none() {
            line.translation = translation;
        }
        if line.romanization.is_none() {
            line.romanization = romanization;
        }
    }
    Some(parsed)
}

fn structured_items(value: &serde_json::Value) -> Option<Vec<SubsonicStructuredLyric>> {
    if let Ok(items) = serde_json::from_value::<Vec<SubsonicStructuredLyric>>(value.clone())
        && items.iter().all(|item| !item.line.is_empty() || !item.cue_line.is_empty())
    {
        return Some(items);
    }
    if let Ok(item) = serde_json::from_value::<SubsonicStructuredLyric>(value.clone())
        && (!item.line.is_empty() || !item.cue_line.is_empty())
    {
        return Some(vec![item]);
    }
    None
}

fn embedded_parse(items: &[SubsonicStructuredLyric]) -> Option<Lyrics> {
    let main = select_preferred(items, "main")?;
    let main_text = main.line.iter().map(|line| line.value.as_str()).collect::<Vec<_>>().join("\n");
    if main_text.trim().is_empty() {
        return None;
    }
    let translation = select_preferred(items, "translation")
        .map(|track| track.line.iter().map(|line| line.value.as_str()).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default();
    let format = folia_lyrics::Format::detect(&main_text);
    let mut parsed = folia_lyrics::parse(format, &main_text, &translation, "");
    parsed.title = main.display_title.clone().or(parsed.title);
    parsed.artist = main.display_artist.clone().or(parsed.artist);
    (!parsed.lines.is_empty()).then_some(parsed)
}

fn plain_parse(text: &str) -> Option<Lyrics> {
    let format = folia_lyrics::Format::detect(text);
    let parsed = folia_lyrics::parse(format, text, "", "");
    (!parsed.lines.is_empty()).then_some(parsed)
}

pub async fn lyrics(client: &NavidromeClient, song_id: &OnlineId) -> Result<Option<ProviderLyrics>, OmniError> {
    if song_id.provider != catalog::ID {
        return Err(OmniError::Unsupported("lyrics for a song from another provider"));
    }
    let payload: LyricsPayload =
        client.fetch("getLyricsBySongId", &[param("id", &song_id.id), param("enhanced", true)]).await?;
    if let Some(list) = payload.lyrics_list
        && let Some(items) = structured_items(&list.structured_lyrics)
    {
        if let Some(lyrics) = parse_collection(&items).or_else(|| embedded_parse(&items)) {
            return Ok(Some(ProviderLyrics { is_pure_music: false, lyrics, source: Some("navidrome".to_owned()) }));
        }
    }
    if let Some(value) = payload.lyrics.and_then(|lyrics| lyrics.value).filter(|value| !value.trim().is_empty())
        && let Some(lyrics) = plain_parse(&value)
    {
        return Ok(Some(ProviderLyrics { is_pure_music: false, lyrics, source: Some("navidrome".to_owned()) }));
    }
    // Older Subsonic servers only have the artist/title lookup endpoint.
    let metadata = song(client, &song_id.id).await.ok();
    let artist = metadata.as_ref().and_then(|song| song.artist.clone()).unwrap_or_default();
    let title = metadata.as_ref().map(|song| song.title.clone()).unwrap_or_default();
    if !artist.is_empty() && !title.is_empty() {
        #[derive(Debug, Deserialize)]
        struct LegacyPayload {
            lyrics: Option<LegacyLyrics>,
        }
        let legacy: LegacyPayload =
            client.fetch("getLyrics", &[param("artist", artist), param("title", title)]).await?;
        if let Some(value) = legacy.lyrics.and_then(|lyrics| lyrics.value).filter(|value| !value.trim().is_empty())
            && let Some(lyrics) = plain_parse(&value)
        {
            return Ok(Some(ProviderLyrics { is_pure_music: false, lyrics, source: Some("navidrome".to_owned()) }));
        }
    }
    Ok(None)
}
