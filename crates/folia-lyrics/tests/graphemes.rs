//! Grapheme timeline semantics audited against Electron
//! `src/utils/lyrics/graphemeTiming.ts` (full read, function-for-function).

use folia_core::{Line, Word};
use folia_lyrics::grapheme_timeline_indexed;

fn line_with_words(text: &str, words: Vec<Word>) -> Line {
    Line {
        text: text.to_owned(),
        start: 0.0,
        end: 10.0,
        words,
        ..Line::default()
    }
}

#[test]
fn gap_graphemes_belong_to_no_word() {
    // Electron audit: the gap fill in buildLineGraphemeTimeline is a fresh
    // `{char, startTime, endTime}` literal with NO wordIndex — whitespace and
    // punctuation before a word do not belong to it. A previous version of
    // the port assigned Some(word_index) here; this is the regression test.
    let line = line_with_words(
        "hello world",
        vec![
            Word { text: "hello".to_owned(), start: 1.0, end: 3.0, syllables: None },
            Word { text: "world".to_owned(), start: 4.0, end: 6.0, syllables: None },
        ],
    );
    let timeline = grapheme_timeline_indexed(&line);
    assert_eq!(timeline.len(), 11);
    // The space at index 5 precedes "world": zero-length slot at its start,
    // and — critically — no word index.
    let space = timeline[5];
    assert_eq!(space.timing.start, 4.0);
    assert_eq!(space.timing.end, 4.0);
    assert_eq!(space.word_index, None, "Electron assigns no wordIndex to gap graphemes");
    // Covered graphemes do belong: 'w' is word 1.
    assert_eq!(timeline[6].word_index, Some(1));
    assert_eq!(timeline[0].word_index, Some(0));
}

#[test]
fn trailing_graphemes_take_last_resolved_time_and_no_word() {
    let line = line_with_words(
        "ab!",
        vec![Word { text: "ab".to_owned(), start: 1.0, end: 2.0, syllables: None }],
    );
    let timeline = grapheme_timeline_indexed(&line);
    let bang = timeline[2];
    assert_eq!(bang.timing.start, 2.0, "last resolved time is the word's end");
    assert_eq!(bang.timing.end, 2.0);
    assert_eq!(bang.word_index, None);
}

#[test]
fn untimed_lines_divide_evenly() {
    let line = line_with_words("abcd", vec![]);
    let timeline = grapheme_timeline_indexed(&line);
    assert_eq!(timeline.len(), 4);
    assert_eq!(timeline[0].timing.start, 0.0);
    assert_eq!(timeline[0].timing.end, 2.5);
    // The last grapheme's end is the line end exactly (Electron: last index
    // gets endTime verbatim, not the accumulated product).
    assert_eq!(timeline[3].timing.end, 10.0);
    assert!(timeline.iter().all(|g| g.word_index.is_none()));
}
