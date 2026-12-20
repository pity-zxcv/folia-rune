//! `utils/lyrics/matchScore.ts`: provider-neutral song/candidate scoring, including lyric-only cover timing.

use crate::match_similarity::{
    ArtistCreditForMatch, ArtistNameForMatch, are_written_alike, is_same_artist_credit, is_same_artist_name,
    normalized_text_similarity, read_artist_name, traditional_to_simplified,
};
use crate::romanize_kana_preserve_non_kana;
use regex::Regex;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

const TITLE_WEIGHT: f64 = 45.0;
const ARTIST_WEIGHT: f64 = 25.0;
const ALBUM_WEIGHT: f64 = 30.0;
const AUTO_MATCH_COMPONENT_MISS_SCORE_CAP: f64 = 74.0;
const TITLE_MATCH_MIN_SIMILARITY: f64 = 0.65;
const ARTIST_MATCH_MIN_SIMILARITY: f64 = 0.5;
const ALBUM_MATCH_MIN_SIMILARITY: f64 = 0.65;
const ALBUM_MISS_SIMILARITY: f64 = 0.5;
pub const AUTO_MATCH_MIN_SCORE: i64 = 75;
const ARTIST_ALIASES_READ_PER_ARTIST: usize = 8;
const ALIAS_MIN_LENGTH: usize = 2;
const BOTH_ALIASES_MAX_DURATION_DIFF_MS: f64 = 1000.0;
const MAX_REASONABLE_SONG_DURATION_MS: f64 = 12.0 * 60.0 * 60.0 * 1000.0;

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}
fn cached(pattern: &str) -> &'static Regex {
    static RES: OnceLock<std::sync::RwLock<HashMap<String, &'static Regex>>> = OnceLock::new();
    let map = RES.get_or_init(|| std::sync::RwLock::new(HashMap::new()));
    if let Some(regex) = map.read().unwrap().get(pattern) {
        return regex;
    }
    let regex: &'static Regex = Box::leak(Box::new(re(pattern)));
    map.write().unwrap().insert(pattern.to_string(), regex);
    regex
}

fn punctuation_symbol_re() -> &'static Regex {
    cached(r"[\p{P}\p{S}]")
}
fn whitespace_re() -> &'static Regex {
    cached(r"\s+")
}

pub fn normalize_lyric_match_duration_ms(duration: f64) -> f64 {
    if !duration.is_finite() || duration <= 0.0 {
        return 0.0;
    }
    if duration > MAX_REASONABLE_SONG_DURATION_MS { duration / 1000.0 } else { duration }
}

/// Removes punctuation and symbols while preserving letters across languages, after kana romanization
/// and traditional-to-simplified conversion.
pub fn normalize_lyric_match_text(value: &str) -> String {
    let romaji = romanize_kana_preserve_non_kana(value);
    let simplified = traditional_to_simplified(&romaji).to_lowercase();
    let no_punctuation = punctuation_symbol_re().replace_all(&simplified, "");
    whitespace_re().replace_all(&no_punctuation, " ").trim().to_string()
}

fn version_marker_re() -> &'static Regex {
    cached(
        r"(?i)(instrumental|inst|off\s*vocal|karaoke|remix|mix|version|ver\.?|cover|live|edit|arrange|伴奏|カラオケ|インスト|リミックス|remaster|remastered)",
    )
}
fn bracketed_re() -> &'static Regex {
    cached(r"[\(\[（【]([^\)\]）】]*)[\)\]）】]")
}
fn feat_bracket_re() -> &'static Regex {
    cached(r"(?i)[\(\[（【]\s*(feat|featuring|ft)\.?\s+[^\)\]）】]+[\)\]）】]")
}
fn feat_tail_re() -> &'static Regex {
    cached(r"(?i)\b(feat|featuring|ft)\.?\s+.+$")
}

fn normalize_title_for_match(value: &str) -> String {
    let no_feat_brackets = feat_bracket_re().replace_all(value, "");
    let no_feat_tail = feat_tail_re().replace_all(&no_feat_brackets, "");
    let mut stripped = String::new();
    let mut last = 0usize;
    for caps in bracketed_re().captures_iter(&no_feat_tail) {
        let whole = caps.get(0).unwrap();
        let content = caps.get(1).unwrap().as_str();
        stripped.push_str(&no_feat_tail[last..whole.start()]);
        if version_marker_re().is_match(content) {
            stripped.push_str(whole.as_str());
        }
        last = whole.end();
    }
    stripped.push_str(&no_feat_tail[last..]);
    normalize_lyric_match_text(&stripped)
}

fn title_version_patterns() -> &'static [(&'static str, Regex)] {
    static PATTERNS: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        vec![
            ("tv", re(r"\btv\b|テレビサイズ")),
            ("short", re(r"\bshort\b|ショート")),
            (
                "instrumental",
                re(r"instrumental|\binst\b|off\s*vocal|karaoke|伴奏|カラオケ|インスト|music\s*box|オルゴール|八音盒"),
            ),
            ("acoustic", re(r"acoustic|アコースティック|不插电")),
            ("piano", re(r"piano|ピアノ|钢琴")),
            ("live", re(r"\blive\b|ライブ|现场")),
            ("remix", re(r"remix|\bmix\b|リミックス")),
            ("cover", re(r"\bcover\b|カバー|翻唱")),
            ("remaster", re(r"remaster")),
            ("edit", re(r"\bedit\b")),
            ("arrange", re(r"arrange|アレンジ")),
            ("orchestra", re(r"orchestra|symphonic|オーケストラ|管弦")),
            ("tempo", re(r"sped\s*up|speed\s*up|slowed|nightcore")),
            ("demo", re(r"\bdemo\b")),
        ]
    })
}
fn generic_version_re() -> &'static Regex {
    cached(r"\bver\b\.?|\bversion\b|バージョン|版")
}
fn punctuation_symbol_space_re() -> &'static Regex {
    cached(r"[\p{P}\p{S}\s]+")
}

fn bracket_language(content: &str) -> Option<&'static str> {
    let without_generic = generic_version_re().replace_all(content, "");
    let words = punctuation_symbol_space_re().replace_all(&without_generic, "");
    for (key, pattern) in [
        ("zh", r"^(?:中文|华语|華語|国语|國語|汉语|漢語|普通话|普通話|中国語|chinese|mandarin)$"),
        ("yue", r"^(?:粤语|粵語|广东话|廣東話|cantonese)$"),
        ("en", r"^(?:英文|英语|英語|english)$"),
        ("ja", r"^(?:日文|日语|日語|日本語|japanese)$"),
        ("ko", r"^(?:韩文|韓文|韩语|韓語|韓国語|한국어|korean)$"),
    ] {
        if re(pattern).is_match(&words) {
            return Some(key);
        }
    }
    None
}

fn title_version_markers(title: &str) -> HashSet<String> {
    let text = title.nfkc().collect::<String>().to_lowercase();
    let mut markers = HashSet::new();
    for (kind, pattern) in title_version_patterns() {
        if pattern.is_match(&text) {
            markers.insert((*kind).to_string());
        }
    }
    for caps in bracketed_re().captures_iter(&text) {
        let content = caps.get(1).unwrap().as_str();
        if let Some(language) = bracket_language(content) {
            markers.insert(format!("lang:{language}"));
            continue;
        }
        if !generic_version_re().is_match(content)
            || title_version_patterns().iter().any(|(_, pattern)| pattern.is_match(content))
        {
            continue;
        }
        let stripped = generic_version_re().replace_all(content, "");
        markers.insert(format!("ver:{}", normalize_lyric_match_text(&stripped)));
    }
    let dashed = re(r"\s[-~〜–—]\s*([^-~〜–—]+?)\s*[-~〜–—]?\s*$")
        .captures(&text)
        .or_else(|| re(r"[-~〜–—]([^-~〜–—]+)[-~〜–—]\s*$").captures(&text));
    if let Some(caps) = dashed {
        if let Some(language) = bracket_language(caps.get(1).unwrap().as_str()) {
            markers.insert(format!("lang:{language}"));
        }
    }
    markers
}

fn same_markers(a: &HashSet<String>, b: &HashSet<String>) -> bool {
    a.len() == b.len() && a.iter().all(|marker| b.contains(marker))
}
pub fn is_same_title_version(a: &str, b: &str) -> bool {
    same_markers(&title_version_markers(a), &title_version_markers(b))
}
fn words_version_markers(title: &str) -> HashSet<String> {
    title_version_markers(title)
        .into_iter()
        .filter(|marker| marker == "instrumental" || marker.starts_with("lang:"))
        .collect()
}

fn artist_separator_re() -> &'static Regex {
    cached(r"(?i)[,&、/;；，／＆]|\b(?:feat|ft)\b\.?|\bfeaturing\b|与")
}
fn channel_name_re() -> &'static Regex {
    cached(r"(?i)^(.*\S)\s+ch\.\s*(.*)$")
}
fn name_identity(name: &str) -> String {
    whitespace_re().replace_all(&normalize_lyric_match_text(name), "").to_string()
}

fn artist_name_identities(text: &str) -> Vec<Vec<String>> {
    artist_separator_re()
        .split(text)
        .filter_map(|name| {
            let mut identities = Vec::<String>::new();
            let mut push = |value: &str| {
                let identity = name_identity(value);
                if !identity.is_empty() && !identities.contains(&identity) {
                    identities.push(identity);
                }
            };
            if let Some(channel) = channel_name_re().captures(name) {
                push(name);
                push(channel.get(1).unwrap().as_str());
                push(channel.get(2).unwrap().as_str());
            } else {
                push(name);
            }
            (!identities.is_empty()).then_some(identities)
        })
        .collect()
}

fn cover_word_re() -> &'static Regex {
    cached(r"(?i)\bcover(?:ed)?\b|カバー|翻唱")
}
fn collapse_spaces(text: &str) -> String {
    whitespace_re().replace_all(text, " ").trim().to_string()
}
fn names_other_version(text: &str) -> bool {
    let normalized = text.nfkc().collect::<String>().to_lowercase();
    title_version_patterns().iter().any(|(kind, pattern)| *kind != "cover" && pattern.is_match(&normalized))
        || generic_version_re().is_match(&normalized)
}

#[derive(Debug, Clone, PartialEq)]
enum CoverMark {
    Plain,
    By { name: String },
    Of { name: String, before: bool },
    Other,
}

fn read_cover_mark(content: &str) -> Option<CoverMark> {
    let text = content.trim();
    if !cover_word_re().is_match(text) {
        return None;
    }
    if re(r"(?i)^(?:cover(?:ed)?|カバー|翻唱)$").is_match(text) {
        return Some(CoverMark::Plain);
    }
    if let Some(by) = re(r"(?i)^cover(?:ed)?\s+by\s*[:：]?\s*(.+)$").captures(text) {
        return Some(CoverMark::By { name: by.get(1).unwrap().as_str().to_string() });
    }
    let after = re(r"(?i)^(?:cover|カバー|翻唱)\s*[:：]\s*(.+)$")
        .captures(text)
        .map(|caps| (caps.get(1).unwrap().as_str().to_string(), false));
    let of = after.or_else(|| {
        re(r"(?i)^(.+?)(?:\s+cover|\s*カバー|\s*翻唱)$")
            .captures(text)
            .map(|caps| (caps.get(1).unwrap().as_str().to_string(), true))
    });
    if let Some((name, before)) = of {
        if !names_other_version(&name) {
            return Some(CoverMark::Of { name, before });
        }
    }
    Some(CoverMark::Other)
}

fn remove_cover_marks(text: &str) -> String {
    let mut out = String::new();
    let mut last = 0usize;
    for caps in bracketed_re().captures_iter(text) {
        let whole = caps.get(0).unwrap();
        let content = caps.get(1).unwrap().as_str();
        out.push_str(&text[last..whole.start()]);
        if read_cover_mark(content).is_none() {
            out.push_str(whole.as_str());
        } else {
            out.push(' ');
        }
        last = whole.end();
    }
    out.push_str(&text[last..]);
    collapse_spaces(&out)
}

#[derive(Debug, Clone, PartialEq)]
pub struct SongTitleReading {
    pub title: String,
    pub performer: Option<HashSet<String>>,
    pub coverless: Option<String>,
    pub cover_singer: HashSet<String>,
    pub cover_original: HashSet<String>,
}

pub fn read_song_title(title: &str, artist: &str) -> SongTitleReading {
    let artists = artist_name_identities(artist);
    let all_names: HashSet<String> = artists.iter().flatten().cloned().collect();
    let whole_artist = name_identity(artist);
    let named_by = |text: &str| -> HashSet<String> {
        let mut named: HashSet<String> = artist_name_identities(text).into_iter().flatten().collect();
        for identities in &artists {
            if identities.iter().any(|identity| named.contains(identity)) {
                for identity in identities {
                    named.insert(identity.clone());
                }
            }
        }
        named
    };
    let names_only_song_artists = |text: &str| -> bool {
        let identity = name_identity(text);
        if identity.is_empty() {
            return false;
        }
        if identity == whole_artist {
            return true;
        }
        let names: Vec<String> =
            artist_separator_re().split(text).map(name_identity).filter(|name| !name.is_empty()).collect();
        !names.is_empty() && names.iter().all(|name| all_names.contains(name))
    };

    let mut read = title.trim().to_string();
    let mut performer: Option<HashSet<String>> = None;
    if !artists.is_empty() {
        let prefix_parts = re(r"^(.+?)\s+-\s+(.+)$").captures(&read).map(|prefix| {
            (prefix.get(1).unwrap().as_str().to_string(), prefix.get(2).unwrap().as_str().trim().to_string())
        });
        if let Some((first, tail)) = prefix_parts {
            if names_only_song_artists(&first) {
                read = tail;
                let mut names = named_by(&first);
                if name_identity(&first) == whole_artist {
                    for name in &all_names {
                        names.insert(name.clone());
                    }
                }
                performer = Some(names);
            }
        }
        let longest_singer = artist.chars().count() * 4 + 32;
        let performer_slash = re(r"\s+[/／]\s*|\s*[/／]\s+|／");
        for slash in performer_slash.find_iter(&read.clone()) {
            let before = read[..slash.start()].trim().to_string();
            let after = read[slash.end()..].to_string();
            let without_brackets = bracketed_re().replace_all(&after, "");
            if without_brackets.chars().count() > longest_singer {
                continue;
            }
            let singer = remove_cover_marks(&after);
            if before.is_empty() || !names_only_song_artists(&singer) {
                continue;
            }
            let marks: Vec<String> = bracketed_re()
                .captures_iter(&after)
                .map(|caps| caps.get(0).unwrap().as_str().to_string())
                .filter(|part| cover_word_re().is_match(part))
                .collect();
            read = if marks.is_empty() { before } else { format!("{} {}", before, marks.join(" ")) };
            let mut merged = performer.unwrap_or_default();
            for name in named_by(&singer) {
                merged.insert(name);
            }
            if name_identity(&singer) == whole_artist {
                for name in &all_names {
                    merged.insert(name.clone());
                }
            }
            performer = Some(merged);
            break;
        }
    }

    let marks: Vec<CoverMark> =
        bracketed_re().captures_iter(&read).filter_map(|caps| read_cover_mark(caps.get(1).unwrap().as_str())).collect();
    let mut cover_singer_named = HashSet::new();
    let mut cover_original = HashSet::new();
    for mark in &marks {
        match mark {
            CoverMark::By { name } | CoverMark::Of { name, .. } => {
                let named = named_by(name);
                let names_singer = matches!(mark, CoverMark::By { .. })
                    || (matches!(mark, CoverMark::Of { before: true, .. })
                        && !artists.is_empty()
                        && artists.iter().all(|identities| identities.iter().any(|identity| named.contains(identity))));
                for name in named {
                    if names_singer {
                        cover_singer_named.insert(name);
                    } else {
                        cover_original.insert(name);
                    }
                }
            }
            _ => {}
        }
    }
    let first_other_artist =
        artists.iter().find(|identities| !identities.iter().any(|identity| cover_original.contains(identity)));
    let cover_singer = performer.clone().unwrap_or_else(|| {
        if !cover_singer_named.is_empty() {
            cover_singer_named.clone()
        } else {
            first_other_artist.cloned().unwrap_or_default().into_iter().collect()
        }
    });
    let coverless = if !marks.is_empty() && marks.iter().all(|mark| !matches!(mark, CoverMark::Other)) {
        let value = remove_cover_marks(&read);
        (!value.is_empty()).then_some(value)
    } else {
        None
    };
    SongTitleReading { title: read, performer, coverless, cover_singer, cover_original }
}

fn sung_by_any_of(search_artist: &str) -> impl Fn(&HashSet<String>) -> bool + '_ {
    let search_names: Vec<String> =
        artist_separator_re().split(search_artist).map(name_identity).filter(|name| !name.is_empty()).collect();
    move |names| search_names.iter().any(|name| names.contains(name))
}
fn by_covered_original<'a>(search_artist: &'a str) -> impl Fn(&HashSet<String>) -> bool + 'a {
    let search_names = artist_name_identities(search_artist);
    move |names| search_names.iter().any(|identities| identities.iter().any(|identity| names.contains(identity)))
}

fn title_readings_for(song: &MatchTarget, search_artist: &str) -> Vec<String> {
    let reading = read_song_title(&song.title, &song.artist);
    if reading.performer.is_none() && reading.coverless.is_none() {
        return vec![song.title.clone()];
    }
    let sung_by = sung_by_any_of(search_artist);
    let mut readings = vec![song.title.clone()];
    if let Some(performer) = &reading.performer {
        if sung_by(performer) {
            readings.push(reading.title.clone());
        }
    }
    if let Some(coverless) = &reading.coverless {
        if sung_by(&reading.cover_singer) && !by_covered_original(search_artist)(&reading.cover_original) {
            readings.push(coverless.clone());
        }
    }
    readings
}

fn reads_as_cover(title: &str, artist: &str) -> bool {
    let reading = read_song_title(title, artist);
    reading.performer.is_some() || reading.coverless.is_some()
}

fn is_cover_of_title(song: &MatchTarget, search_title: &str, search_artist: &str) -> bool {
    let reading = read_song_title(&song.title, &song.artist);
    let Some(coverless) = reading.coverless else { return false };
    if !reading.cover_original.is_empty() && !by_covered_original(search_artist)(&reading.cover_original) {
        return false;
    }
    let read = normalize_title_for_match(&coverless);
    !read.is_empty()
        && read == normalize_title_for_match(search_title)
        && is_same_title_version(&coverless, search_title)
}

fn string_similarity_with(s1: &str, s2: &str, normalizer: fn(&str) -> String) -> f64 {
    normalized_text_similarity(&normalizer(s1), &normalizer(s2))
}

fn artists_of_result(result: &Value) -> Vec<(String, Option<String>)> {
    result
        .get("artists")
        .and_then(Value::as_array)
        .map(|artists| {
            artists
                .iter()
                .filter_map(|artist| {
                    let name = artist.get("name").and_then(Value::as_str)?.to_string();
                    let id = artist.get("id").map(|id| {
                        if id.is_number() {
                            id.as_f64().map(|n| n.to_string()).unwrap_or_default()
                        } else {
                            id.as_str().unwrap_or_default().to_string()
                        }
                    });
                    Some((name, id))
                })
                .collect()
        })
        .unwrap_or_default()
}
fn artist_text(result: &Value) -> String {
    artists_of_result(result).into_iter().map(|(name, _)| name).collect::<Vec<_>>().join(", ")
}
fn album_text(result: &Value) -> String {
    let album = result.get("album").and_then(|album| album.get("name")).and_then(Value::as_str).unwrap_or("");
    if re(r"(?i)^unknown album$").is_match(album.trim()) { String::new() } else { album.to_string() }
}
fn result_duration_ms(result: &Value) -> f64 {
    result.get("durationMs").and_then(Value::as_f64).filter(|duration| duration.is_finite()).unwrap_or(0.0)
}
fn string_list(result: &Value, key: &str) -> Vec<String> {
    result
        .get(key)
        .and_then(Value::as_array)
        .map(|values| values.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

fn calculate_duration_score(target_duration_ms: f64, search_duration_ms: f64) -> (f64, Option<bool>) {
    if target_duration_ms <= 0.0 || search_duration_ms <= 0.0 {
        return (0.9, None);
    }
    let diff = (target_duration_ms - search_duration_ms).abs();
    if diff <= 1000.0 {
        (1.0, Some(true))
    } else if diff <= 3000.0 {
        (0.95, Some(true))
    } else if diff <= 5000.0 {
        (0.75, Some(false))
    } else if diff <= 10000.0 {
        (0.35, Some(false))
    } else {
        (0.1, Some(false))
    }
}

fn artist_name_for_match(text: &str) -> ArtistNameForMatch {
    let written = text.trim();
    read_artist_name(written, &normalize_lyric_match_text(written))
}
fn artist_credit_for_match(artist_text: &str) -> ArtistCreditForMatch {
    let names = artist_separator_re()
        .split(artist_text)
        .map(artist_name_for_match)
        .filter(|name| !name.normalized.is_empty())
        .collect();
    ArtistCreditForMatch { names, whole: artist_name_for_match(artist_text) }
}
fn calculate_artist_similarity(target: &ArtistCreditForMatch, search: &ArtistCreditForMatch) -> f64 {
    if target.names.is_empty() || search.names.is_empty() {
        return 0.0;
    }
    let match_count =
        target.names.iter().filter(|a1| search.names.iter().any(|a2| is_same_artist_name(a1, a2))).count() as f64;
    let token_sim = match_count / target.names.len().max(search.names.len()) as f64;
    let one_name =
        is_same_artist_name(&target.names[0], &search.names[0]) || is_same_artist_credit(&target.whole, &search.whole);
    if one_name { token_sim.max(0.7) } else { token_sim }
}

fn featured_artist_re() -> &'static Regex {
    cached(r"(?i)^(?:feat|featuring|ft)\b")
}
fn title_key(title: &str) -> String {
    whitespace_re().replace_all(&normalize_title_for_match(title), "").to_string()
}

fn candidate_title_aliases(result: &Value) -> Vec<String> {
    let name = result.get("name").and_then(Value::as_str).unwrap_or("");
    let mut out: Vec<String> = bracketed_re()
        .captures_iter(name)
        .map(|caps| caps.get(1).unwrap().as_str().trim().to_string())
        .filter(|content| {
            !content.is_empty()
                && read_cover_mark(content).is_none()
                && !names_other_version(content)
                && bracket_language(&content.nfkc().collect::<String>().to_lowercase()).is_none()
                && !featured_artist_re().is_match(content)
        })
        .collect();
    out.extend(string_list(result, "translatedNames"));
    out.extend(string_list(result, "aliases"));
    out.into_iter().filter(|title| !title.trim().is_empty()).collect()
}

#[derive(Debug, Clone, Default)]
pub struct MatchAliases {
    pub artists: HashMap<String, Vec<String>>,
}

fn artist_text_with_aliases(
    target: &ArtistCreditForMatch,
    result: &Value,
    aliases: Option<&MatchAliases>,
) -> Option<String> {
    let by_id = &aliases?.artists;
    if by_id.is_empty() {
        return None;
    }
    let artists = artists_of_result(result);
    let credited: Vec<String> = artists.iter().map(|(name, _)| name_identity(name)).collect();
    let mut any = false;
    let names: Vec<String> = artists
        .iter()
        .enumerate()
        .map(|(index, (written, id))| {
            let Some(id) = id else { return written.clone() };
            let Some(listed) = by_id.get(id) else { return written.clone() };
            let usable: Vec<String> = listed
                .iter()
                .take(ARTIST_ALIASES_READ_PER_ARTIST)
                .map(|alias| alias.trim().to_string())
                .filter(|alias| name_identity(alias).chars().count() >= ALIAS_MIN_LENGTH)
                .collect();
            if usable.iter().any(|alias| {
                credited.iter().enumerate().any(|(other, name)| other != index && *name == name_identity(alias))
            }) {
                return written.clone();
            }
            let mut named = HashSet::new();
            let matching: Vec<String> = usable
                .into_iter()
                .filter(|alias| {
                    let read = artist_name_for_match(alias);
                    let mut found = false;
                    for (target_index, name) in target.names.iter().enumerate() {
                        if is_same_artist_credit(name, &read) {
                            named.insert(target_index);
                            found = true;
                        }
                    }
                    found
                })
                .collect();
            if named.len() == 1 && !matching.is_empty() {
                any = true;
                matching[0].clone()
            } else {
                written.clone()
            }
        })
        .collect();
    any.then(|| names.join(", "))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatchScorePurpose {
    Metadata,
    Lyrics,
}

#[derive(Debug, Clone)]
pub struct MatchTarget {
    pub title: String,
    pub artist: String,
    pub duration_ms: f64,
    pub album: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchScoreDetails {
    pub score: i64,
    pub title_score: f64,
    pub artist_score: f64,
    pub album_score: f64,
    pub duration_score: f64,
    pub duration_multiplier: f64,
    pub title_similarity: f64,
    pub artist_similarity: f64,
    pub album_similarity: Option<f64>,
    pub title_matched: bool,
    pub artist_matched: bool,
    pub album_matched: Option<bool>,
    pub identity_matched: bool,
    pub duration_matched: Option<bool>,
    pub artist_alias_used: bool,
    pub title_alias_used: bool,
    pub cover_timing_matched: bool,
}

pub fn calculate_match_score_details(
    song: &MatchTarget,
    result: &Value,
    purpose: MatchScorePurpose,
    aliases: Option<&MatchAliases>,
) -> MatchScoreDetails {
    let search_title = result.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let search_artist = artist_text(result);
    let search_album = album_text(result);
    let target_duration_ms = normalize_lyric_match_duration_ms(song.duration_ms);
    let search_duration_ms = normalize_lyric_match_duration_ms(result_duration_ms(result));

    let (duration_multiplier, duration_matched) = calculate_duration_score(target_duration_ms, search_duration_ms);
    let song_words_markers = words_version_markers(&song.title);
    let song_credit = artist_credit_for_match(&song.artist);
    let song_album = normalize_title_for_match(song.album.as_deref().unwrap_or(""));
    let search_credit = artist_credit_for_match(&search_artist);

    let plain_title_similarity = string_similarity_with(&song.title, &search_title, normalize_title_for_match);
    let read_title_similarity = title_readings_for(song, &search_artist)
        .into_iter()
        .skip(1)
        .map(|title| string_similarity_with(&title, &search_title, normalize_title_for_match))
        .fold(plain_title_similarity, f64::max);
    let has_target_artist = !song.artist.trim().is_empty();
    let aliases_count = duration_matched == Some(true);
    let song_title_key = if aliases_count && has_target_artist && read_title_similarity < 1.0 {
        title_key(&song.title)
    } else {
        String::new()
    };
    let title_alias_used = !song_title_key.is_empty()
        && is_same_title_version(&song.title, &search_title)
        && candidate_title_aliases(result).iter().any(|alias| title_key(alias) == song_title_key);
    let title_similarity = if title_alias_used { 1.0 } else { read_title_similarity };
    let title_score = title_similarity * TITLE_WEIGHT;

    let written_artist_similarity =
        if has_target_artist { calculate_artist_similarity(&song_credit, &search_credit) } else { 1.0 };
    let aliased_artist_text = if aliases_count && written_artist_similarity < 1.0 {
        artist_text_with_aliases(&song_credit, result, aliases)
    } else {
        None
    };
    let aliased_artist_similarity = aliased_artist_text
        .as_deref()
        .map(|text| calculate_artist_similarity(&song_credit, &artist_credit_for_match(text)))
        .unwrap_or(0.0);
    let title_only_by_alias = title_alias_used && read_title_similarity < TITLE_MATCH_MIN_SIMILARITY;
    let artist_only_by_alias = written_artist_similarity < ARTIST_MATCH_MIN_SIMILARITY
        && aliased_artist_similarity >= ARTIST_MATCH_MIN_SIMILARITY;
    let both_by_alias_too_far = title_only_by_alias
        && artist_only_by_alias
        && (target_duration_ms - search_duration_ms).abs() > BOTH_ALIASES_MAX_DURATION_DIFF_MS;
    let artist_alias_used = !both_by_alias_too_far && aliased_artist_similarity > written_artist_similarity;
    let artist_similarity = if artist_alias_used { aliased_artist_similarity } else { written_artist_similarity };
    let artist_score = artist_similarity * ARTIST_WEIGHT;
    let artist_matched = !has_target_artist || artist_similarity >= ARTIST_MATCH_MIN_SIMILARITY;

    let has_target_album = song.album.as_deref().is_some_and(|album| !album.trim().is_empty());
    let has_search_album = !search_album.trim().is_empty();
    let album_similarity = if has_target_album && has_search_album {
        Some(normalized_text_similarity(&song_album, &normalize_title_for_match(&search_album)))
    } else {
        None
    };
    let same_recording_elsewhere = has_target_artist && artist_matched && duration_matched == Some(true);
    let album_score = if !has_target_album {
        ALBUM_WEIGHT
    } else {
        (if same_recording_elsewhere {
            album_similarity.unwrap_or(0.0).max(ALBUM_MISS_SIMILARITY)
        } else {
            album_similarity.unwrap_or(0.0)
        }) * ALBUM_WEIGHT
    };

    let identity_score = title_score + artist_score + album_score;
    let title_matched = title_similarity >= TITLE_MATCH_MIN_SIMILARITY
        && same_markers(&song_words_markers, &words_version_markers(&search_title))
        && (purpose == MatchScorePurpose::Metadata
            || plain_title_similarity >= TITLE_MATCH_MIN_SIMILARITY
            || duration_matched == Some(true));
    let album_matched = if !has_target_album {
        None
    } else if has_search_album {
        Some(album_similarity.unwrap_or(0.0) >= ALBUM_MATCH_MIN_SIMILARITY)
    } else {
        None
    };
    let identity_matched =
        artist_matched || (album_matched == Some(true) && !are_written_alike(&song_credit, &search_credit));
    let cover_timing_matched = purpose == MatchScorePurpose::Lyrics
        && duration_matched == Some(true)
        && is_cover_of_title(song, &search_title, &search_artist);
    let capped_identity_score = if !title_matched || !identity_matched {
        identity_score.min(AUTO_MATCH_COMPONENT_MISS_SCORE_CAP)
    } else {
        identity_score
    };
    let final_score = capped_identity_score * duration_multiplier;

    MatchScoreDetails {
        score: final_score.round().clamp(0.0, 100.0) as i64,
        title_score,
        artist_score,
        album_score,
        duration_score: duration_multiplier * 100.0,
        duration_multiplier,
        title_similarity,
        artist_similarity,
        album_similarity,
        title_matched,
        artist_matched,
        album_matched,
        identity_matched,
        duration_matched,
        artist_alias_used,
        title_alias_used,
        cover_timing_matched,
    }
}

pub fn calculate_match_score(song: &MatchTarget, result: &Value) -> i64 {
    calculate_match_score_details(song, result, MatchScorePurpose::Metadata, None).score
}

pub fn is_same_song_title_version(song: &MatchTarget, result: &Value) -> bool {
    let search_title = result.get("name").and_then(Value::as_str).unwrap_or("");
    title_readings_for(song, &artist_text(result)).iter().any(|title| is_same_title_version(title, search_title))
}

pub fn is_cover_singers_recording(song: &MatchTarget, result: &Value) -> bool {
    reads_as_cover(&song.title, &song.artist) && title_readings_for(song, &artist_text(result)).len() > 1
}
