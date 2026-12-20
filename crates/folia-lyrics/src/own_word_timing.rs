//! `utils/lyrics/ownWordTiming.ts`: when the automatic pick may keep a song's own word timing.

pub const DEFAULT_PREFERRED_LYRIC_SOURCE: &str = "qq";

/// The first source the automatic pick asks. The song's own source is always treated as offered;
/// every other source is offered by the host's lyric participant/fallback state. `registered_ids`
/// is upstream `getLyricSourceIds()` in registry order.
pub fn first_lyric_source_asked(
    preferred_source: Option<&str>,
    own_source: Option<&str>,
    registered_ids: &[&str],
    mut offered: impl FnMut(&str) -> bool,
) -> String {
    let preferred = preferred_source.filter(|source| own_source == Some(*source) || offered(source));
    let base = preferred.unwrap_or(DEFAULT_PREFERRED_LYRIC_SOURCE);
    let mut order = vec![base];
    order.extend(registered_ids.iter().copied().filter(|source| *source != base));
    order.iter()
        .copied()
        .find(|source| own_source == Some(*source) || offered(source))
        .unwrap_or(base)
        .to_string()
}

/// Whether another source is asked before the song's own word timing is allowed to win.
pub fn asks_before_own_word_timing(
    own_source: Option<&str>,
    preferred_source: Option<&str>,
    registered_ids: &[&str],
    lines_only: impl Fn(&str) -> bool,
    offered: impl FnMut(&str) -> bool,
) -> bool {
    let first = first_lyric_source_asked(preferred_source, own_source, registered_ids, offered);
    Some(first.as_str()) != own_source && !lines_only(&first)
}

pub fn keeps_own_word_timing(own_source: Option<&str>, prefers_own: bool, lyrics_word_by_word: bool, keep_own: bool) -> bool {
    keep_own && prefers_own && own_source.is_some() && lyrics_word_by_word
}

pub fn settles_on_own_word_timing(
    own_source: Option<&str>,
    prefers_own: bool,
    lyrics_word_by_word: bool,
    keep_own: bool,
    preferred_source: Option<&str>,
    registered_ids: &[&str],
    lines_only: impl Fn(&str) -> bool,
    offered: impl FnMut(&str) -> bool,
) -> bool {
    keeps_own_word_timing(own_source, prefers_own, lyrics_word_by_word, keep_own)
        && !asks_before_own_word_timing(own_source, preferred_source, registered_ids, lines_only, offered)
}
