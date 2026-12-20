//! `.fia` parse regression fixture, verified field-by-field against the
//! upstream pipeline (buildFoliaLyricDocument + parseFoliaLyricDocument
//! running under node/jiti in folia-major). The fixture file is the exact
//! document upstream built; the assertions below are the exact upstream
//! round-trip outputs.

use folia_lyrics::parse_fia;

fn lyrics() -> folia_core::Lyrics {
    let content = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fia/sample.fia")).unwrap();
    parse_fia(&content).expect("fixture parses")
}

#[test]
fn envelope_and_sorting_match_upstream() {
    let lyrics = lyrics();
    assert_eq!(lyrics.title.as_deref(), Some("T"));
    assert_eq!(lyrics.artist.as_deref(), Some("A"));
    assert!(lyrics.word_timed);
    // Upstream sorts lines by startTime on import: 'first line' first even
    // though the document lists it second.
    assert_eq!(lyrics.lines.len(), 2);
    assert_eq!(lyrics.lines[0].text, "first line");
    assert_eq!(lyrics.lines[1].text, "second line");
}

#[test]
fn sanitization_matches_upstream() {
    let lyrics = lyrics();
    let first = &lyrics.lines[0];
    // Invalid wordSegments ('BAD','SEGMENTS' doesn't concatenate to the text)
    // drop the whole field, exactly as upstream.
    assert_eq!(first.word_segments, None);
    // Non-array syllables drop the syllables field, keeping the bare word.
    assert_eq!(first.words[1].syllables, None);

    let second = &lyrics.lines[1];
    assert_eq!(second.word_segments.as_deref(), Some(&["second ".to_string(), "line".to_string()][..]));
    // Only the valid {text, role} alternate text survives; bad entries drop.
    let alt = second.alternate_texts.as_ref().unwrap();
    assert_eq!(alt.len(), 1);
    assert_eq!((alt[0].role.as_str(), alt[0].text.as_str()), ("x-alternate", "alt"));
    assert_eq!(second.translation.as_deref(), Some("二行目"));
    assert_eq!(second.romanization.as_deref(), Some("second line"));
    assert_eq!(second.agent_id.as_deref(), Some("v1"));
    assert_eq!(second.song_part.as_deref(), Some("verse"));
}

#[test]
fn words_syllables_and_vocals_match_upstream() {
    let lyrics = lyrics();
    let second = &lyrics.lines[1];
    assert_eq!(second.words.len(), 2);
    assert_eq!(second.words[0].text, "second ");
    assert_eq!((second.words[0].start, second.words[0].end), (5.0, 7.0));
    let syls = second.words[0].syllables.as_ref().unwrap();
    assert_eq!(syls.len(), 2);
    assert_eq!((syls[0].text.as_str(), syls[0].start, syls[0].end), ("sec", 5.0, 6.0));
    assert_eq!((syls[1].text.as_str(), syls[1].start, syls[1].end), ("ond ", 6.0, 7.0));

    // Upstream keeps a singular `backgroundVocal` field separate from the
    // `backgroundVocals` array; the rust model carries only the array, so the
    // singular vocal prepends it (same downstream data). The invalid
    // 'bad-vocal' entry drops in both.
    let vocals = &second.background_vocals;
    assert_eq!(vocals.len(), 2);
    assert_eq!(vocals[0].text, "(ooh)");
    assert_eq!((vocals[0].start, vocals[0].end), (5.5, 8.5));
    assert_eq!(vocals[0].translation.as_deref(), Some("woo"));
    assert_eq!(vocals[1].text, "bg1");
    assert_eq!((vocals[1].start, vocals[1].end), (6.0, 7.0));
    assert_eq!(vocals[1].words.len(), 1);
}
