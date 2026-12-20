//! Golden test: serialize_fia_document against upstream's foliaLyricDocument
//! executing in node. Byte-exact — the fixture is the upstream output verbatim.

use folia_core::{BackgroundVocal, Line, Lyrics, Word};
use folia_lyrics::export::{FiaDocumentMeta, serialize_fia_document};

fn word(text: &str, start: f64, end: f64) -> Word {
    Word { text: text.to_string(), start, end, syllables: None }
}

fn line(start: f64, end: f64, text: &str, words: Vec<Word>) -> Line {
    Line { words, start, end, text: text.to_string(), ..Default::default() }
}

fn compare(name: &str, lyrics: &Lyrics, meta: &FiaDocumentMeta, expected: &std::collections::BTreeMap<String, String>) {
    let actual = serialize_fia_document(lyrics, meta);
    assert_eq!(&actual, &expected[name], "case {name}");
}

#[test]
fn fia_byte_exact() {
    let expected: std::collections::BTreeMap<String, String> =
        serde_json::from_str(include_str!("fixtures/export_fia.json")).expect("fixture json");

    let mut full_line = line(1.0, 4.5, "Hello world", vec![word("Hello", 1.0, 1.5), word("world", 1.6, 4.5)]);
    full_line.translation = Some("你好世界".to_owned());
    full_line.romanization = Some("ni hao".to_owned());
    full_line.word_segments = Some(vec!["Hello ".to_owned(), "world".to_owned()]);
    full_line.song_part = Some("Chorus".to_owned());
    full_line.block_index = Some(2);
    full_line.is_chorus = true;
    full_line.agent_id = Some("v1".to_owned());
    full_line.background_vocals = vec![BackgroundVocal {
        words: vec![word("ooh", 2.0, 3.0)],
        start: 2.0,
        end: 3.0,
        text: "ooh".to_owned(),
        ..Default::default()
    }];
    compare(
        "full-song",
        &Lyrics {
            lines: vec![full_line, line(5.0, 8.25, "Second 行", vec![word("Second", 5.0, 5.5), word("行", 5.6, 8.25)])],
            title: Some("Song Title".to_owned()),
            artist: Some("An Artist".to_owned()),
            word_timed: true,
        },
        &FiaDocumentMeta {
            key: Some("local:x"),
            title: Some("Song Title"),
            artist: Some("An Artist"),
            album: Some("The Album"),
            duration_ms: Some(234567.4),
            source: Some("local"),
            offset_ms: Some(250.6),
            exported_at: "2024-06-01T12:34:56.789Z",
        },
        &expected,
    );

    compare(
        "minimal",
        &Lyrics { lines: vec![line(0.0, 1.0, "x", vec![word("x", 0.0, 1.0)])], title: None, artist: None, word_timed: false },
        &FiaDocumentMeta { exported_at: "2024-01-01T00:00:00.000Z", ..Default::default() },
        &expected,
    );

    compare(
        "zero-offset-empty-song",
        &Lyrics { lines: vec![], title: None, artist: None, word_timed: false },
        &FiaDocumentMeta { offset_ms: Some(0.0), exported_at: "2024-01-01T00:00:00.000Z", ..Default::default() },
        &expected,
    );

    compare(
        "escapes",
        &Lyrics {
            lines: vec![line(
                0.0,
                1.0,
                "quote\" backslash\ttab\nnewline\u{1}ctrl",
                vec![word("q\"\\t\n\u{1}", 0.0, 1.0)],
            )],
            title: None,
            artist: None,
            word_timed: false,
        },
        &FiaDocumentMeta { exported_at: "2024-01-01T00:00:00.000Z", ..Default::default() },
        &expected,
    );
}

/// The writer round-trips through the rust parser: every timed fact survives.
#[test]
fn fia_write_parse_roundtrip() {
    let mut line = Line {
        words: vec![Word { text: "Hello".to_owned(), start: 1.0, end: 1.5, syllables: None }, Word { text: "world".to_owned(), start: 1.6, end: 4.5, syllables: None }],
        start: 1.0,
        end: 4.5,
        text: "Hello world".to_owned(),
        ..Default::default()
    };
    line.translation = Some("你好世界".to_owned());
    line.word_segments = Some(vec!["Hello ".to_owned(), "world".to_owned()]);
    line.is_chorus = true;
    let lyrics = Lyrics { lines: vec![line.clone()], title: Some("T".to_owned()), artist: Some("A".to_owned()), word_timed: true };
    let text = serialize_fia_document(
        &lyrics,
        &FiaDocumentMeta { key: Some("local:1"), title: Some("T"), duration_ms: Some(1000.0), exported_at: "2024-01-01T00:00:00.000Z", ..Default::default() },
    );
    assert!(folia_lyrics::looks_like_folia_document(&text));
    let parsed = folia_lyrics::parse_fia(&text).expect("round trip parses");
    assert_eq!(parsed.lines.len(), 1);
    let parsed_line = &parsed.lines[0];
    assert_eq!(parsed_line.text, line.text);
    assert_eq!(parsed_line.start, line.start);
    assert_eq!(parsed_line.end, line.end);
    assert_eq!(parsed_line.translation.as_deref(), Some("你好世界"));
    assert_eq!(parsed_line.word_segments.as_deref(), Some(&["Hello ".to_owned(), "world".to_owned()][..]));
    assert_eq!(parsed_line.words.len(), 2);
    assert_eq!(parsed_line.words[0].text, "Hello");
    assert_eq!(parsed_line.words[1].end, 4.5);
}
