//! TTML parse regression fixtures, verified field-by-field against the
//! upstream pipeline (AMLL TTMLParser + folia ttmlConversion.ts +
//! finalizeParsedLyricLines) running under node in lyric-dump. The fixture
//! files are the exact inputs; the assertions below are the exact upstream
//! outputs.

use folia_lyrics::parse_file;

#[test]
fn word_timed_structure_matches_upstream() {
    let content = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/word_timed.ttml")).unwrap();
    let lyrics = parse_file("ttml", &content, "");
    assert_eq!(lyrics.lines.len(), 3);
    assert!(lyrics.word_timed);

    let line = &lyrics.lines[0];
    assert_eq!(line.text, "Hello world karaoke");
    // Upstream splits words at endsWithSpace syllable boundaries: 3 words,
    // not one merged box.
    assert_eq!(line.words.len(), 3);
    assert_eq!(line.words[0].text, "Hello");
    assert_eq!((line.words[0].start, line.words[0].end), (1.0, 1.5));
    assert_eq!(line.words[2].text, "karaoke");
    // Syllable whitespace: trimmed text, endsWithSpace flag — upstream's exact
    // representation.
    let syls = line.words[0].syllables.as_ref().unwrap();
    assert_eq!(syls[0].text, "Hello");
    assert_eq!(syls[0].ends_with_space, Some(true));
    let syls = line.words[2].syllables.as_ref().unwrap();
    assert_eq!(syls[0].ends_with_space, None);

    // songPart chorus marking, agents.
    assert_eq!(lyrics.lines[2].song_part.as_deref(), Some("Chorus"));
    assert!(lyrics.lines[2].is_chorus);
    assert!(!lyrics.lines[0].is_chorus);
    assert_eq!(lyrics.lines[0].agent_id.as_deref(), Some("v1"));

    // Head-carried translations and romanizations.
    assert_eq!(lyrics.lines[0].translation.as_deref(), Some("你好世界"));
    assert_eq!(lyrics.lines[0].romanization.as_deref(), Some("hello sekai"));
    assert_eq!(lyrics.lines[1].translation.as_deref(), Some("第二行"));
}

#[test]
fn deep_structures_match_upstream() {
    let content = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/deep_structures.ttml")).unwrap();
    let lyrics = parse_file("ttml", &content, "");
    assert_eq!(lyrics.lines.len(), 2);

    let line = &lyrics.lines[0];
    assert_eq!(line.text, "unbelievable day");
    // Western syllable chains without spaces merge into one word with all
    // syllables kept: 'un be liev able ' is ONE word of 4 syllables.
    assert_eq!(line.words.len(), 2);
    assert_eq!(line.words[0].text, "unbelievable");
    assert_eq!(line.words[0].syllables.as_ref().unwrap().len(), 4);
    assert_eq!((line.words[0].start, line.words[0].end), (1.0, 2.6));

    // x-bg background vocal: parens stripped from the text and edge words.
    let bg = &line.background_vocals[0];
    assert_eq!(bg.text, "oh yeah");
    assert_eq!(bg.words[0].text, "oh");
    assert_eq!(bg.words[1].text, "yeah");
    assert_eq!((bg.start, bg.end), (3.0, 3.5));

    // Inline x-translation / x-roman roles land in the line's fields.
    let line2 = &lyrics.lines[1];
    assert_eq!(line2.translation.as_deref(), Some("second line"));
    assert_eq!(line2.romanization.as_deref(), Some("dì èr háng"));
    // CJK syllables never merge even without spaces upstream; here the space
    // after 第二 splits regardless — two words.
    assert_eq!(line2.words.len(), 2);
}

#[test]
fn plain_lrc_matches_upstream() {
    // Verified field-by-field against upstream parseLRC under node
    // (lyric-dump/dumplrc.mjs): sort-by-start, endTime estimation, interlude
    // insertion, proportional word timing, nearest-start translation matching.
    let content = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/plain.lrc")).unwrap();
    let translation = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/plain.t.lrc")).unwrap();
    let lyrics = parse_file("lrc", &content, &translation);
    assert!(!lyrics.word_timed);
    assert_eq!(lyrics.lines.len(), 6, "five entries plus the inserted interlude");
    // Sorted despite the out-of-order file.
    assert_eq!(lyrics.lines[0].start, 1.0);
    assert_eq!(lyrics.lines[0].text, "Zero line out of order");
    // End time estimation: next start minus the half-second gap.
    assert_eq!(lyrics.lines[1].end, 19.5);
    // Interlude insertion fills the long gap with the dot line upstream inserts.
    assert_eq!(lyrics.lines[3].text, "......");
    assert_eq!(lyrics.lines[3].start, 24.55);
    // Proportional word timing: first word of line one ends at exactly the
    // upstream-computed fraction of the line span.
    let w = &lyrics.lines[0].words[0];
    assert!((w.end - 2.683).abs() < 0.001, "word timing distribution matches");
    // Translation matched by nearest start time.
    assert_eq!(lyrics.lines[1].translation.as_deref(), Some("第一行翻译"));
}

#[test]
fn enhanced_lrc_matches_upstream() {
    // Verified against upstream parseEnhancedLRC: leading interlude, per-word
    // timestamps, last word extended to the next line start, isWordByWord.
    let content = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/enhanced.lrc")).unwrap();
    let lyrics = parse_file("lrc", &content, "");
    assert!(lyrics.word_timed);
    assert_eq!(lyrics.lines.len(), 3);
    assert_eq!(lyrics.lines[0].text, "......");
    assert_eq!(lyrics.lines[0].start, 0.5);
    let line = &lyrics.lines[1];
    assert_eq!(line.words.len(), 4);
    assert_eq!((line.words[0].start, line.words[0].end), (10.0, 11.0));
    assert_eq!((line.words[3].start, line.words[3].end), (13.0, 20.0));
    let line2 = &lyrics.lines[2];
    assert_eq!((line2.words[1].start, line2.words[1].end), (21.5, 23.0));
}

#[test]
fn vtt_matches_upstream() {
    // Verified against upstream parseVTT: cue timings become the line span
    // directly, words distributed proportionally inside it, leading interlude.
    let content = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/plain.vtt")).unwrap();
    let lyrics = parse_file("vtt", &content, "");
    assert_eq!(lyrics.lines.len(), 3);
    assert_eq!(lyrics.lines[0].text, "......");
    let line = &lyrics.lines[1];
    assert_eq!((line.start, line.end), (10.0, 14.0));
    assert!((line.words[0].end - 11.312).abs() < 0.001);
    let line2 = &lyrics.lines[2];
    assert!((line2.words[1].end - 17.841).abs() < 0.001);
}

#[test]
fn yrc_matches_upstream() {
    // Verified against upstream parseYRC, including its quirk: the word
    // timestamps are the raw tag values (document milliseconds), NOT
    // line-relative — both sides reproduce 'First' at 1.0s inside a line
    // starting at 10s.
    let content = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tagged.yrc")).unwrap();
    let lyrics = parse_file("yrc", &content, "");
    let line = lyrics.lines.iter().find(|line| line.text == "First word here").unwrap();
    assert_eq!((line.start, line.end), (10.0, 14.0));
    assert_eq!((line.words[0].start, line.words[0].end), (1.0, 1.5));
    assert_eq!((line.words[1].start, line.words[1].end), (1.5, 2.1));
}

#[test]
fn qrc_matches_upstream() {
    // Verified against upstream parseQRC, including the text-attachment
    // heuristic: text after each tag normally, but a line whose text leads
    // the tags attaches the leading chunk to the first tag instead.
    let content = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tagged.qrc")).unwrap();
    let lyrics = parse_file("qrc", &content, "");
    let line = lyrics.lines.iter().find(|line| line.text.starts_with("First")).unwrap();
    assert_eq!((line.start, line.end), (10.0, 14.0));
    assert_eq!((line.words[0].start, line.words[0].end), (10.0, 10.5));
    assert_eq!(line.words[0].text, "First ");
    let lead = lyrics.lines.iter().find(|line| line.text == "Leadtext").unwrap();
    assert_eq!(lead.words.len(), 2);
    assert_eq!(lead.words[0].text, "Lead");
    assert_eq!((lead.words[1].start, lead.words[1].end), (20.7, 21.5));
}

#[test]
fn krc_matches_upstream_including_embedded_language() {
    // Verified against upstream parseKRC: line-relative word offsets and the
    // base64 [language:…] embedded translation/romanization tracks.
    let content = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tagged.krc")).unwrap();
    let lyrics = parse_file("krc", &content, "");
    let line = lyrics.lines.iter().find(|line| line.text == "First word").unwrap();
    assert_eq!((line.words[0].start, line.words[0].end), (10.0, 10.5));
    assert_eq!(line.translation.as_deref(), Some("第一行翻译"));
    assert_eq!(line.romanization.as_deref(), Some("romaji one"));
    let line2 = lyrics.lines.iter().find(|line| line.text == "Second line").unwrap();
    assert_eq!(line2.translation.as_deref(), Some("第二行翻译"));
}
