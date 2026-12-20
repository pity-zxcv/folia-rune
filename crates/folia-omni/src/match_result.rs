//! Lyric/metadata match-result normalization from upstream `utils/lyrics/matchResult.ts`.

use folia_lyrics::LyricSourceRegistry;
use serde_json::Value;

use crate::OnlineMusicProviderRegistry;
use crate::song_metadata::get_provider_song_metadata;

fn source_name(
    lyric_sources: &LyricSourceRegistry,
    source: Option<&str>,
    translate: &dyn Fn(&str) -> String,
) -> String {
    let source = source.filter(|source| lyric_sources.is_registered_source(source)).unwrap_or("netease");
    lyric_sources
        .get(source)
        .and_then(|entry| entry.get("labelKey"))
        .and_then(Value::as_str)
        .map(translate)
        .unwrap_or_default()
}

pub fn get_amll_db_platform_label(
    lyric_sources: &LyricSourceRegistry,
    platform: Option<&str>,
    translate: &dyn Fn(&str) -> String,
) -> String {
    source_name(lyric_sources, Some(if platform == Some("qq") { "qq" } else { "netease" }), translate)
}

pub fn get_lyric_provider_label(
    lyric_sources: &LyricSourceRegistry,
    source: Option<&str>,
    platform: Option<&str>,
    translate: &dyn Fn(&str) -> String,
) -> String {
    if source == Some("amll") && platform.is_some_and(|platform| !platform.is_empty()) {
        let platform_label = get_amll_db_platform_label(lyric_sources, platform, translate);
        let amll = source_name(lyric_sources, source, translate);
        return if platform_label.is_empty() { amll } else { format!("{amll} · {platform_label}") };
    }
    source_name(lyric_sources, source, translate)
}

pub fn get_lyric_match_source_label(
    lyric_sources: &LyricSourceRegistry,
    source: &str,
    platform: Option<&str>,
    translate: &dyn Fn(&str) -> String,
) -> String {
    get_lyric_provider_label(lyric_sources, Some(source), platform, translate)
}

pub fn get_match_result_artists(providers: &OnlineMusicProviderRegistry, result: Option<&Value>) -> String {
    let Some(result) = result else { return String::new() };
    get_provider_song_metadata(providers, Some(result), None)
        .get("artists")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|artist| artist.get("name").and_then(Value::as_str))
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn get_match_result_artist_entities(providers: &OnlineMusicProviderRegistry, result: Option<&Value>) -> Vec<Value> {
    result
        .map(|result| {
            get_provider_song_metadata(providers, Some(result), None)
                .get("artists")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

pub fn get_match_result_album_name(providers: &OnlineMusicProviderRegistry, result: Option<&Value>) -> String {
    result
        .map(|result| {
            get_provider_song_metadata(providers, Some(result), None)
                .get("album")
                .and_then(|album| album.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        })
        .unwrap_or_default()
}

pub fn get_match_result_album_id(providers: &OnlineMusicProviderRegistry, result: Option<&Value>) -> Option<Value> {
    let result = result?;
    get_provider_song_metadata(providers, Some(result), None).get("album").and_then(|album| album.get("id")).cloned()
}

pub fn get_match_result_cover_url(
    providers: &OnlineMusicProviderRegistry,
    lyric_sources: &LyricSourceRegistry,
    result: Option<&Value>,
    source: &str,
) -> Option<String> {
    let result = result?;
    let platform_id =
        lyric_sources.platform_source(Some(source)).and_then(|source| source.get("id")).and_then(Value::as_str);
    let metadata = get_provider_song_metadata(providers, Some(result), platform_id);
    let cover = metadata.get("coverUrl").and_then(Value::as_str)?;
    (!cover.is_empty()).then(|| cover.replacen("http:", "https:", 1))
}

pub fn source_supports_cover(
    providers: &OnlineMusicProviderRegistry,
    lyric_sources: &LyricSourceRegistry,
    source: &str,
    result: Option<&Value>,
) -> bool {
    get_match_result_cover_url(providers, lyric_sources, result, source).is_some()
}

pub fn source_provides_song_metadata(source: &str) -> bool {
    source != "amll"
}
