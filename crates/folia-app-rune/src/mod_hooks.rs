//! Folium `lyrics.transform` host conversion and dispatch.
//!
//! Upstream keeps executable handler objects in one JavaScript realm and hides the untransformed
//! lyric object inside a JavaScript symbol. Rust's workers are isolated, so the hook chain passes a
//! sanitized JSON event through the ordered runtime registry; unchanged-line matching is therefore
//! value equality rather than upstream object identity. The visible line reconstruction itself uses
//! the fixture-verified `folia_mods::from_folium_lines` port.

use folia_core::{BackgroundVocal, Line, LyricAlternateText, LyricRuby, LyricSyllable, Lyrics, Track, Word};
use serde_json::{Value, json};

fn finite(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|value| value.is_finite())
}

fn string(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_owned)
}

fn strings(value: Option<&Value>) -> Option<Vec<String>> {
    value.and_then(Value::as_array).map(|values| values.iter().filter_map(Value::as_str).map(str::to_owned).collect())
}

fn ruby_from_json(value: &Value) -> Option<LyricRuby> {
    Some(LyricRuby {
        text: string(value.get("text"))?,
        start: finite(value.get("startTime"))?,
        end: finite(value.get("endTime"))?,
    })
}

fn syllable_from_json(value: &Value) -> Option<LyricSyllable> {
    Some(LyricSyllable {
        text: string(value.get("text"))?,
        start: finite(value.get("startTime"))?,
        end: finite(value.get("endTime"))?,
        ends_with_space: value.get("endsWithSpace").and_then(Value::as_bool),
        ruby: value.get("ruby").and_then(Value::as_array).map(|rubies| rubies.iter().filter_map(ruby_from_json).collect()).filter(|rubies: &Vec<LyricRuby>| !rubies.is_empty()),
        obscene: value.get("obscene").and_then(Value::as_bool),
        empty_beat: finite(value.get("emptyBeat")),
    })
}

fn word_from_json(value: &Value) -> Option<Word> {
    Some(Word {
        text: string(value.get("text"))?,
        start: finite(value.get("startTime"))?,
        end: finite(value.get("endTime"))?,
        syllables: value
            .get("syllables")
            .and_then(Value::as_array)
            .map(|syllables| syllables.iter().filter_map(syllable_from_json).collect())
            .filter(|syllables: &Vec<LyricSyllable>| !syllables.is_empty()),
    })
}

fn alternate_from_json(value: &Value) -> Option<LyricAlternateText> {
    Some(LyricAlternateText {
        role: string(value.get("role"))?,
        language: string(value.get("language")),
        text: string(value.get("text"))?,
        syllables: value
            .get("syllables")
            .and_then(Value::as_array)
            .map(|syllables| syllables.iter().filter_map(syllable_from_json).collect())
            .filter(|syllables: &Vec<LyricSyllable>| !syllables.is_empty()),
    })
}

fn background_from_json(value: &Value) -> Option<BackgroundVocal> {
    Some(BackgroundVocal {
        words: value.get("words").and_then(Value::as_array).map(|words| words.iter().filter_map(word_from_json).collect()).unwrap_or_default(),
        start: finite(value.get("startTime"))?,
        end: finite(value.get("endTime"))?,
        text: string(value.get("text"))?,
        translation: string(value.get("translation")),
        romanization: string(value.get("romanization")),
        alternate_texts: value
            .get("alternateTexts")
            .and_then(Value::as_array)
            .map(|texts| texts.iter().filter_map(alternate_from_json).collect())
            .filter(|texts: &Vec<LyricAlternateText>| !texts.is_empty()),
        agent_id: string(value.get("agentId")),
    })
}

/// Host-line JSON (not yet the Folium DTO) for the typed line. Render hints are deliberately absent
/// when the typed representation does not retain them; `toFoliumLine` rebuilds them exactly upstream.
pub(crate) fn host_line_json(line: &Line) -> Value {
    json!({
        "words": line.words.iter().map(|word| json!({
            "text": word.text,
            "startTime": word.start,
            "endTime": word.end,
        })).collect::<Vec<_>>(),
        "startTime": line.start,
        "endTime": line.end,
        "fullText": line.text,
        "translation": line.translation,
        "romanization": line.romanization,
        "alternateTexts": line.alternate_texts.as_ref().map(|texts| texts.iter().map(|alternate| json!({
            "role": alternate.role,
            "language": alternate.language,
            "text": alternate.text,
        })).collect::<Vec<_>>()),
        "songPart": line.song_part,
        "blockIndex": line.block_index,
        "isChorus": line.is_chorus,
        "agentId": line.agent_id,
        "wordSegments": line.word_segments,
        "backgroundVocals": line.background_vocals.iter().map(|vocal| json!({
            "words": vocal.words.iter().map(|word| json!({"text":word.text,"startTime":word.start,"endTime":word.end})).collect::<Vec<_>>(),
            "startTime": vocal.start,
            "endTime": vocal.end,
            "text": vocal.text,
            "translation": vocal.translation,
            "romanization": vocal.romanization,
            "agentId": vocal.agent_id,
        })).collect::<Vec<_>>(),
    })
}

fn line_from_host_json(value: &Value) -> Option<Line> {
    let start = finite(value.get("startTime"))?;
    let end = finite(value.get("endTime"))?;
    Some(Line {
        words: value.get("words").and_then(Value::as_array).map(|words| words.iter().filter_map(word_from_json).collect()).unwrap_or_default(),
        start,
        end,
        text: string(value.get("fullText"))?,
        translation: string(value.get("translation")),
        romanization: string(value.get("romanization")),
        alternate_texts: value
            .get("alternateTexts")
            .and_then(Value::as_array)
            .map(|texts| texts.iter().filter_map(alternate_from_json).collect())
            .filter(|texts: &Vec<LyricAlternateText>| !texts.is_empty()),
        word_segments: strings(value.get("wordSegments")),
        auto_word_segments: strings(value.get("autoWordSegments")),
        song_part: string(value.get("songPart")),
        block_index: value.get("blockIndex").and_then(Value::as_u64).and_then(|index| u32::try_from(index).ok()),
        is_chorus: value.get("isChorus").and_then(Value::as_bool).unwrap_or(false),
        agent_id: string(value.get("agentId")),
        background_vocals: value
            .get("backgroundVocals")
            .and_then(Value::as_array)
            .map(|vocals| vocals.iter().filter_map(background_from_json).collect())
            .unwrap_or_default(),
    })
}

pub(crate) fn lines_from_host_json(value: &Value) -> Vec<Line> {
    value.as_array().map(|lines| lines.iter().filter_map(line_from_host_json).collect()).unwrap_or_default()
}

/// Runs `lyrics.transform` when any mod listens. Returns the visible lyrics plus the untransformed
/// source upstream would hide behind its symbol; callers keep that source for `lyrics.refresh()`.
pub(crate) fn apply_lyrics_transform(
    mods: &mut crate::mod_runtime::ModSupervisor,
    track: Option<&Track>,
    lyrics: Option<Lyrics>,
) -> (Option<Lyrics>, Option<Lyrics>) {
    if !mods.has_event_handlers("lyrics.transform") {
        return (lyrics, None);
    }
    let source = lyrics.unwrap_or_default();
    let original_host = Value::Array(source.lines.iter().map(host_line_json).collect());
    let original_dtos = folia_mods::to_folium_lines(Some(&original_host));
    let event = json!({
        "song": track.map(crate::mod_host::track_json).unwrap_or(Value::Null),
        "lines": original_dtos.clone(),
    });
    let Some((event, errors)) = mods.dispatch_hook_sync("lyrics.transform", event) else {
        return (Some(source), None);
    };
    for error in errors {
        tracing::warn!(%error, "folium lyrics.transform handler failed");
    }
    if event.get("lines") == Some(&original_dtos) || !event.get("lines").is_some_and(Value::is_array) {
        return (Some(source), None);
    }
    let host_lines = folia_mods::from_folium_lines(&original_host, &original_dtos, event.get("lines").unwrap_or(&Value::Null));
    let lines = lines_from_host_json(&host_lines);
    if lines.is_empty() {
        return (None, Some(source));
    }
    let transformed = Lyrics { lines, title: source.title.clone(), artist: source.artist.clone(), word_timed: source.word_timed };
    (Some(transformed), Some(source))
}

/// Runs upstream's beforePlay chain for one host track. `None` means cancellation.
/// A replacement without a resolvable host ref is ignored, exactly upstream.
pub(crate) fn apply_before_play(mods: &mut crate::mod_runtime::ModSupervisor, track: &Track) -> Option<Track> {
    if !mods.has_event_handlers("playback.beforePlay") {
        return Some(track.clone());
    }
    let event = json!({"song": crate::mod_host::track_json(track)});
    let (_, errors, state) = mods.dispatch_before_play(event)?;
    for error in errors {
        tracing::warn!(%error, "folium playback.beforePlay handler failed");
    }
    if state.get("cancelled") == Some(&Value::Bool(true)) {
        return None;
    }
    state
        .get("replacement")
        .and_then(|replacement| replacement.get("ref"))
        .and_then(crate::mod_host::track_from_ref)
        .or_else(|| Some(track.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_lines_round_trip_typed_fields() {
        let line = Line {
            words: vec![Word { text: "hello".to_owned(), start: 1.0, end: 2.0, syllables: None }],
            start: 1.0,
            end: 2.0,
            text: "hello".to_owned(),
            translation: Some("world".to_owned()),
            romanization: None,
            alternate_texts: Some(vec![LyricAlternateText { role: "translation".to_owned(), language: Some("en".to_owned()), text: "world".to_owned(), syllables: None }]),
            word_segments: Some(vec!["hello".to_owned()]),
            auto_word_segments: None,
            song_part: Some("Chorus".to_owned()),
            block_index: Some(2),
            is_chorus: true,
            agent_id: Some("v1".to_owned()),
            background_vocals: Vec::new(),
        };
        let json = json!([host_line_json(&line)]);
        let round = lines_from_host_json(&json);
        assert_eq!(round.len(), 1);
        assert_eq!(round[0].text, "hello");
        assert_eq!(round[0].translation.as_deref(), Some("world"));
        assert_eq!(round[0].song_part.as_deref(), Some("Chorus"));
        assert!(round[0].is_chorus);
    }
}
