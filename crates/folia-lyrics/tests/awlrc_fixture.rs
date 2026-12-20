//! awlrc parse regression fixture, verified against upstream parserCore.ts
//! parseAwlrc running under node/jiti in folia-major. Inputs are the exact
//! fixture files; assertions are the exact upstream outputs, which include
//! the millisecond-remainder timestamp semantics (`[00:01.5]` is 1.005s, not
//! 1.5s), cursor repair of zero-duration/backwards syllable markers, end
//! clamping to the next line, exact-millisecond-keyed alternate tracks, and
//! credit lines sorting by true time rather than fraction digits.

use folia_lyrics::parse_awlrc;

fn lyrics() -> folia_core::Lyrics {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
    let main = std::fs::read_to_string(format!("{root}awlrc_main.lrc")).unwrap();
    let trans = std::fs::read_to_string(format!("{root}awlrc_trans.lrc")).unwrap();
    let rom = std::fs::read_to_string(format!("{root}awlrc_rom.lrc")).unwrap();
    parse_awlrc(&main, &trans, &rom)
}

#[test]
fn structure_and_metadata_match_upstream() {
    let lyrics = lyrics();
    assert_eq!(lyrics.title.as_deref(), Some("Song Title"));
    assert_eq!(lyrics.artist.as_deref(), Some("Artist Name"));
    assert!(lyrics.word_timed);
    assert_eq!(lyrics.lines.len(), 8);
}

#[test]
fn timestamps_words_and_repairs_match_upstream() {
    let lyrics = lyrics();
    let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
    // [00:01.5] — the fraction is a verbatim ms count: 1.005, not 1.5.
    assert!(close(lyrics.lines[0].start, 1.005));
    assert!(close(lyrics.lines[0].end, 2.005));
    assert_eq!(lyrics.lines[0].text, "hello world");
    assert_eq!(lyrics.lines[0].words.len(), 3);
    // Interlude insertion identical to upstream finalize.
    assert_eq!(lyrics.lines[1].text, "......");
    assert!(close(lyrics.lines[1].start, 2.055));
    assert!(close(lyrics.lines[1].end, 5.131));
    assert_eq!(lyrics.lines[2].text, "second line");
    // First syllable starts at 500ms offset — line end derives from the last syllable.
    assert_eq!(lyrics.lines[3].text, "starts at 500ms");
    assert!(close(lyrics.lines[3].end, 9.8));
    // Backwards marker repair: <0,500> then <200,300> — the offset clamps up
    // to the cursor, so the second word runs 12.5..12.8 (upstream exact).
    assert_eq!(lyrics.lines[4].text, "backwardrepair");
    let second = &lyrics.lines[4].words[1];
    assert!(close(second.start, 12.5) && close(second.end, 12.8), "{second:?}");
    // Zero-duration repair: duration clamps to 1ms.
    assert!(close(lyrics.lines[5].end - lyrics.lines[5].start, 0.001));
    // Credit line ordering: [02:43.97] sorts by true time — last, after the
    // interlude that fills the long gap.
    assert_eq!(lyrics.lines[6].text, "......");
    assert_eq!(lyrics.lines[7].text, "credits");
    assert!(close(lyrics.lines[7].start, 163.097));
    assert!(close(lyrics.lines[7].end, 163.597));
}

#[test]
fn exact_keyed_alternates_match_upstream() {
    let lyrics = lyrics();
    // Exact millisecond hits prove the track is keyed — lookups stay exact.
    assert_eq!(lyrics.lines[0].translation.as_deref(), Some("こんにちは世界"));
    assert_eq!(lyrics.lines[0].romanization.as_deref(), Some("konnichiwa sekai"));
    assert_eq!(lyrics.lines[2].translation.as_deref(), Some("二行目"));
    // The romanization track is exact-keyed and 12.0 has no entry: undefined
    // even though nearest-neighbour would have matched within 1s.
    assert_eq!(lyrics.lines[4].translation.as_deref(), Some("後退修復"));
    assert_eq!(lyrics.lines[4].romanization, None);
    assert_eq!(lyrics.lines[7].translation.as_deref(), Some("クレジット"));
    // Interludes never carry alternates.
    assert_eq!(lyrics.lines[1].translation, None);
}
