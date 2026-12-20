//! Online/native lyric-source label helpers from upstream `lyricSourceLabels.ts`.

use folia_lyrics::LyricSourceRegistry;
use serde_json::Value;

use crate::match_result::get_lyric_provider_label;

pub fn get_lyric_provider_preference_label(
    lyric_sources: &LyricSourceRegistry,
    source: &str,
    translate: &dyn Fn(&str) -> String,
) -> String {
    get_lyric_provider_label(lyric_sources, Some(source), None, translate)
}

/// `getSongNativeLyricProviderSource`: the song's own platform lyric source id, when that platform is registered.
pub fn get_song_native_lyric_provider_source<'a>(
    lyric_sources: &'a LyricSourceRegistry,
    song: Option<&Value>,
) -> Option<&'a str> {
    let source_ref = song?.get("sourceRef")?;
    if source_ref.get("kind").and_then(Value::as_str) != Some("online") {
        return None;
    }
    lyric_sources
        .platform_source(source_ref.get("providerId").and_then(Value::as_str))
        .and_then(|source| source.get("id"))
        .and_then(Value::as_str)
}

/// `getOnlineLyricSourceLabel`: matched source first, native platform source next, caller's platform label last.
pub fn get_online_lyric_source_label(
    lyric_sources: &LyricSourceRegistry,
    song: Option<&Value>,
    matched: Option<&Value>,
    provider_label: &str,
    translate: &dyn Fn(&str) -> String,
) -> String {
    let matched_source = matched.and_then(|matched| matched.get("matchedLyricsSource")).and_then(Value::as_str);
    let native = get_song_native_lyric_provider_source(lyric_sources, song);
    let source = matched_source.or(native);
    let Some(source) = source.filter(|source| !source.is_empty()) else { return provider_label.to_owned() };
    let platform = matched.and_then(|matched| matched.get("matchedLyricsProviderPlatform")).and_then(Value::as_str);
    get_lyric_provider_label(lyric_sources, Some(source), platform, translate)
}
