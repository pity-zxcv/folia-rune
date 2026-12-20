//! Golden test: serialize_enhanced_lrc against upstream's enhancedLrcSerializer
//! executing in node. Byte-exact — the fixture is the upstream output verbatim.

use folia_core::{Line, Lyrics, Word};

fn line(start: f64, end: f64, text: &str, words: &[(&str, f64, f64)], translation: Option<&str>, romanization: Option<&str>) -> Line {
    Line {
        words: words
            .iter()
            .map(|(text, ws, we)| Word { text: text.to_string(), start: *ws, end: *we, syllables: None })
            .collect(),
        start,
        end,
        text: text.to_string(),
        translation: translation.map(str::to_owned),
        romanization: romanization.map(str::to_owned),
        ..Default::default()
    }
}

fn compare(name: &str, lyrics: &Lyrics, metadata: &folia_lyrics::export::EnhancedLrcMetadata, expected: &std::collections::BTreeMap<String, String>) {
    let actual = folia_lyrics::export::serialize_enhanced_lrc(lyrics, metadata);
    assert_eq!(&actual, &expected[name], "case {name}");
}

#[test]
fn enhanced_lrc_byte_exact() {
    let expected: std::collections::BTreeMap<String, String> =
        serde_json::from_str(include_str!("fixtures/export_enhanced_lrc.json")).expect("fixture json");

    compare(
        "word-timed-western",
        &Lyrics {
            lines: vec![
                line(1.0, 4.0, "Hello world again", &[("Hello", 1.0, 1.5), ("world", 1.6, 2.2), ("again", 2.3, 4.0)], Some("你好世界"), Some("ni hao")),
                line(5.0, 8.5, "Second line here", &[("Second", 5.0, 5.5), ("line", 5.6, 6.0), ("here", 6.2, 8.5)], None, None),
            ],
            title: Some("Song Title".to_owned()),
            artist: Some("An Artist".to_owned()),
            word_timed: true,
        },
        &folia_lyrics::export::EnhancedLrcMetadata { album: Some("The Album"), duration_ms: Some(234000.0), ..Default::default() },
        &expected,
    );
    compare(
        "line-timed-cjk",
        &Lyrics {
            lines: vec![
                line(10.0, 14.0, "夜の歌を歌う", &[("夜の", 10.0, 11.0), ("歌を", 11.0, 12.0), ("歌う", 12.0, 14.0)], None, None),
                line(14.0, 14.5, "same tag collision", &[("same", 14.0, 14.5)], None, None),
            ],
            title: None,
            artist: None,
            word_timed: false,
        },
        &Default::default(),
        &expected,
    );
    compare(
        "interlude-and-gap",
        &Lyrics {
            lines: vec![
                line(0.0, 2.0, "First", &[("First", 0.0, 2.0)], None, None),
                line(2.0, 9.0, "......", &[], None, None),
                line(10.0, 12.0, "After gap words", &[("After", 10.0, 10.5), ("gap", 11.4, 11.8), ("words", 11.9, 12.0)], None, None),
                line(13.0, 13.5, "   ", &[], None, None),
            ],
            title: None,
            artist: None,
            word_timed: true,
        },
        &folia_lyrics::export::EnhancedLrcMetadata { duration_ms: Some(60000.0), ..Default::default() },
        &expected,
    );
    compare(
        "multiline-collapse",
        &Lyrics {
            lines: vec![line(1.0, 3.0, "one\ntwo\r\nthree", &[("one two three", 1.0, 3.0)], Some("trans\nlation"), None)],
            title: None,
            artist: None,
            word_timed: false,
        },
        &Default::default(),
        &expected,
    );
    compare(
        "metadata-sanitize",
        &Lyrics {
            lines: vec![line(0.0, 1.0, "x", &[("x", 0.0, 1.0)], None, None)],
            title: Some("ti]tle\nwith".to_owned()),
            artist: Some("art]ist".to_owned()),
            word_timed: true,
        },
        &Default::default(),
        &expected,
    );
    compare(
        "misaligned-words",
        &Lyrics {
            lines: vec![
                line(1.0, 4.0, "Hello,  world!", &[("Hello", 1.0, 1.5), ("world", 1.6, 4.0)], None, None),
                line(5.0, 7.0, "unmatchable text", &[("zzz", 5.0, 6.0)], None, None),
            ],
            title: None,
            artist: None,
            word_timed: true,
        },
        &Default::default(),
        &expected,
    );
}
