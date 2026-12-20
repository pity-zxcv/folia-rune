// Cross-provider audio resolution matching and its persistent positive/negative result cache.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use folia_core::{OnlineId, Track};
use icu_normalizer::DecomposingNormalizerBorrowed;
use rusqlite::OptionalExtension;

use crate::OmniError;
use crate::audio_cache::file_io;

pub const TARGET_PROVIDER: &str = "ytm";
pub const SEARCH_LIMIT: u32 = 8;
pub const MATCH_THRESHOLD: u32 = 85;
const NEGATIVE_TTL_SECONDS: i64 = 6 * 60 * 60;
const CACHE_SCHEMA_VERSION: i32 = 2;
const METADATA_KEY_VERSION: &str = "m1";
const VERSION_TAGS: [&str; 12] = [
    "remix",
    "live",
    "acoustic",
    "remaster",
    "remastered",
    "edit",
    "cover",
    "karaoke",
    "instrumental",
    "demo",
    "version",
    "mix",
];

/// How well one candidate recording matches the unavailable source track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchScore {
    pub score: u32,
    pub isrc: bool,
    pub duration_delta: Option<f64>,
}

impl MatchScore {
    pub fn accepted(self) -> bool {
        self.score >= MATCH_THRESHOLD
    }
}

/// Fold case and accents for metadata comparisons.
pub fn folded(text: &str) -> String {
    let lower = text.trim().to_lowercase();
    let normalized = DecomposingNormalizerBorrowed::new_nfd().normalize(&lower);
    let mut out = String::new();
    for character in normalized.chars() {
        let code = character as u32;
        if matches!(code, 0x0300..=0x036f | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x20d0..=0x20ff | 0xfe20..=0xfe2f) {
            continue;
        }
        match character {
            'ı' => out.push('i'),
            'ø' => out.push('o'),
            'đ' | 'ð' => out.push('d'),
            'ł' => out.push('l'),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'ß' => out.push_str("ss"),
            'þ' => out.push_str("th"),
            _ => out.push(character),
        }
    }
    out
}

fn comparable(text: &str) -> String {
    folded(text).chars().filter(|character| character.is_alphanumeric()).collect()
}

fn token_spans(text: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut start = 0usize;
    for (index, character) in text.char_indices() {
        if character.is_alphanumeric() {
            if current.is_empty() {
                start = index;
            }
            current.push(character);
        } else if !current.is_empty() {
            out.push((std::mem::take(&mut current), start));
        }
    }
    if !current.is_empty() {
        out.push((current, start));
    }
    out
}

fn tokens(text: &str) -> Vec<String> {
    token_spans(&folded(text)).into_iter().map(|(token, _)| token).collect()
}

/// The lead artist in the joined display strings providers expose.
pub fn first_artist(artist: &str) -> String {
    let mut parts: Vec<&str> = vec![artist];
    for separator in
        [", ", " / ", "; ", " feat. ", " feat ", " ft. ", " ft ", " featuring ", " with ", " & ", " x ", " X "]
    {
        let mut next = Vec::new();
        for part in parts {
            next.extend(part.split(separator));
        }
        parts = next;
    }
    parts.into_iter().map(str::trim).find(|part| !part.is_empty()).unwrap_or(artist).to_owned()
}

fn strip_bracketed(title: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for character in title.chars() {
        match character {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(character),
            _ => {}
        }
    }
    if out.trim().is_empty() { title.to_owned() } else { out }
}

fn cut_feature_suffix(text: &str) -> String {
    let folded = folded(text);
    let cut = token_spans(&folded)
        .into_iter()
        .find_map(|(token, start)| matches!(token.as_str(), "feat" | "ft" | "featuring").then_some(start));
    cut.map_or_else(|| folded.trim().to_owned(), |cut| folded[..cut].trim().to_owned())
}

fn cut_version_suffix(text: &str) -> String {
    let mut out = text.to_owned();
    for (index, _) in text.match_indices(" - ") {
        let suffix = &text[index + 3..];
        let words = tokens(suffix);
        if words.iter().any(|word| VERSION_TAGS.contains(&word.as_str()))
            || words.iter().any(|word| matches!(word.as_str(), "feat" | "ft" | "featuring"))
        {
            out = text[..index].to_owned();
            break;
        }
    }
    out
}

fn clean_title(title: &str) -> String {
    let stripped = strip_bracketed(title);
    let stripped = cut_version_suffix(&stripped);
    cut_feature_suffix(&stripped)
}

/// Canonical title key used by the matcher: folded, without feature/version decoration or symbols.
pub fn normalized_title(title: &str) -> String {
    comparable(&clean_title(title))
}

fn canonical_artist(text: &str) -> String {
    comparable(&first_artist(text))
}

fn track_artist(track: &Track) -> Option<String> {
    track
        .online_info
        .as_ref()
        .and_then(|info| info.artists.first())
        .map(|artist| artist.name.clone())
        .or_else(|| track.artist.clone())
}

fn canonical_track_artist(track: &Track) -> String {
    track_artist(track).as_deref().map(canonical_artist).unwrap_or_default()
}

fn normalized_isrc(isrc: &str) -> String {
    isrc.chars().filter(|character| character.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect()
}

fn track_isrc(track: &Track) -> Option<String> {
    let isrc = track.online_info.as_ref().and_then(|info| info.isrc.as_deref())?;
    let normalized = normalized_isrc(isrc);
    (normalized.len() >= 8).then_some(normalized)
}

fn version_tags(title: &str) -> Vec<String> {
    tokens(title)
        .into_iter()
        .filter_map(|word| {
            if word == "remastered" {
                Some("remaster".to_owned())
            } else {
                VERSION_TAGS.contains(&word.as_str()).then_some(word)
            }
        })
        .collect()
}

fn versions_compatible(source: &Track, candidate: &Track) -> bool {
    let mut source_tags = version_tags(&source.title);
    source_tags.sort();
    source_tags.dedup();
    let mut candidate_tags = version_tags(&candidate.title);
    candidate_tags.sort();
    candidate_tags.dedup();
    if source_tags.is_empty() {
        return candidate_tags.is_empty();
    }
    source_tags.iter().any(|tag| candidate_tags.contains(tag))
}

fn artist_score(source: &str, candidate: &str) -> Option<u32> {
    if source.is_empty() || candidate.is_empty() {
        return None;
    }
    if source == candidate {
        return Some(30);
    }
    let short = source.len().min(candidate.len());
    (short >= 4 && (source.contains(candidate) || candidate.contains(source))).then_some(18)
}

/// Scores a candidate conservatively. `None` means a hard mismatch; a returned score can still be
/// below [`MATCH_THRESHOLD`]. Exact ISRCs are decisive, and contradictory ISRCs or durations are rejected.
pub fn score_candidate(source: &Track, candidate: &Track) -> Option<MatchScore> {
    let source_isrc = track_isrc(source);
    let candidate_isrc = track_isrc(candidate);
    if let (Some(source_isrc), Some(candidate_isrc)) = (&source_isrc, &candidate_isrc) {
        if source_isrc != candidate_isrc {
            return None;
        }
        return Some(MatchScore { score: 100, isrc: true, duration_delta: duration_delta(source, candidate) });
    }
    let title = normalized_title(&source.title);
    if title.is_empty() || title != normalized_title(&candidate.title) {
        return None;
    }
    if !versions_compatible(source, candidate) {
        return None;
    }
    let artist = artist_score(&canonical_track_artist(source), &canonical_track_artist(candidate))?;
    let delta = duration_delta(source, candidate);
    if delta.is_some_and(|delta| delta > 2.0) {
        return None;
    }
    let mut score = 45 + artist;
    score += if delta.is_some() { 20 } else { 4 };
    score += match (&source.album, &candidate.album) {
        (Some(source), Some(candidate)) if comparable(source) == comparable(candidate) => 5,
        (Some(_), Some(_)) => 0,
        _ => 2,
    };
    Some(MatchScore { score, isrc: false, duration_delta: delta })
}

fn duration_delta(source: &Track, candidate: &Track) -> Option<f64> {
    (source.duration.is_finite() && candidate.duration.is_finite() && source.duration > 0.0 && candidate.duration > 0.0)
        .then(|| (source.duration - candidate.duration).abs())
}

fn better_score(score: MatchScore, current: MatchScore) -> bool {
    if score.isrc != current.isrc {
        return score.isrc;
    }
    if score.score != current.score {
        return score.score > current.score;
    }
    match (score.duration_delta, current.duration_delta) {
        (Some(new), Some(old)) => new < old,
        (Some(_), None) => true,
        _ => false,
    }
}

/// Chooses the best acceptable candidate in provider ranking order, never a same-id substitute.
pub fn select_cross_provider_match(source: &Track, candidates: &[Track]) -> Option<(Track, MatchScore)> {
    let mut best: Option<(Track, MatchScore)> = None;
    for candidate in candidates {
        if candidate.online.is_some() && candidate.online == source.online {
            continue;
        }
        let Some(score) = score_candidate(source, candidate).filter(|score| score.accepted()) else { continue };
        if best.as_ref().is_none_or(|(_, current)| better_score(score, *current)) {
            best = Some((candidate.clone(), score));
        }
    }
    best
}

/// Query text for the fallback catalog: lead artist plus the undecorated title.
pub fn search_query(track: &Track) -> String {
    let title = clean_title(&track.title);
    match track_artist(track).as_deref().map(first_artist) {
        Some(artist) if !artist.trim().is_empty() => format!("{} {}", artist.trim(), title.trim()),
        _ => title.trim().to_owned(),
    }
}

/// Stable metadata fingerprint for one resolution attempt. The cache key deliberately includes
/// every mutable field the matcher uses: a queue restored with stale duration or incomplete
/// credits must not poison later resolutions of the same platform id once fresh metadata arrives.
pub(crate) fn resolution_metadata_key(track: &Track) -> String {
    fn part(hash: &mut u64, text: &str) {
        for byte in text.as_bytes() {
            *hash ^= u64::from(*byte);
            *hash = hash.wrapping_mul(0x100000001b3);
        }
        *hash ^= 0x1f;
        *hash = hash.wrapping_mul(0x100000001b3);
    }

    let mut hash = 0xcbf29ce484222325_u64;
    part(&mut hash, &normalized_title(&track.title));
    part(&mut hash, &canonical_track_artist(track));
    part(&mut hash, &track.album.as_deref().map(comparable).unwrap_or_default());
    part(&mut hash, &track_isrc(track).unwrap_or_default());
    let duration =
        (track.duration.is_finite() && track.duration > 0.0).then(|| track.duration.round() as i64).unwrap_or(0);
    part(&mut hash, &duration.to_string());
    format!("{METADATA_KEY_VERSION}:{hash:016x}")
}

pub fn provider_quality_rank(provider: &str, quality: folia_core::AudioQuality) -> u16 {
    use folia_core::AudioQuality;
    let base = match quality {
        AudioQuality::Standard => 100,
        AudioQuality::High => 200,
        AudioQuality::Ultra => 300,
        AudioQuality::Lossless => 400,
        AudioQuality::Hires => 500,
    };
    let adjustment = match (quality, provider) {
        (AudioQuality::Hires, "netease") => 35,
        (AudioQuality::Lossless, "bodian") => 30,
        (AudioQuality::Lossless, "netease") => 20,
        (AudioQuality::Lossless, "kugou") => 10,
        (AudioQuality::High, "spotify") => 35,
        (AudioQuality::High, "netease") => 25,
        (AudioQuality::High, "kugou") => 20,
        (AudioQuality::High, "qq") => 15,
        (AudioQuality::High, "bodian") => 10,
        (AudioQuality::High, "ytm") => 5,
        (AudioQuality::Standard, "qishui") => 10,
        _ => 0,
    };
    base + adjustment
}

/// A cached resolution answer for one source id and target provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CachedResolution {
    Positive(OnlineId),
    Negative,
}

fn now_seconds() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_secs() as i64)
}

fn cache_file(cache_root: &Path) -> PathBuf {
    cache_root.join("audio").join("cross-provider-resolutions.sqlite")
}

fn connect(path: PathBuf) -> std::io::Result<rusqlite::Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let connection = rusqlite::Connection::open(path).map_err(std::io::Error::other)?;
    connection.busy_timeout(std::time::Duration::from_millis(250)).map_err(std::io::Error::other)?;
    let version =
        connection.query_row("PRAGMA user_version", [], |row| row.get::<_, i32>(0)).map_err(std::io::Error::other)?;
    if version != CACHE_SCHEMA_VERSION {
        // Version 1 keys did not include the source metadata fingerprint, so a negative answer
        // produced from stale queue metadata could hide the same song's corrected metadata for six
        // hours. Resolution rows are cache, not user data: drop them once and re-resolve on demand.
        connection
            .execute_batch(&format!(
                "DROP TABLE IF EXISTS cross_provider_resolution;
                 PRAGMA user_version = {CACHE_SCHEMA_VERSION};"
            ))
            .map_err(std::io::Error::other)?;
    }
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS cross_provider_resolution (
                source_provider TEXT NOT NULL,
                source_id TEXT NOT NULL,
                target_provider TEXT NOT NULL,
                metadata_key TEXT NOT NULL,
                target_id TEXT NOT NULL,
                score INTEGER NOT NULL,
                created_at INTEGER NOT NULL,
                expires_at INTEGER NOT NULL,
                PRIMARY KEY (source_provider, source_id, target_provider, metadata_key)
            );",
        )
        .map_err(std::io::Error::other)?;
    Ok(connection)
}

pub(crate) async fn lookup_resolution(
    cache_root: &Path,
    source: &OnlineId,
    target_provider: &str,
    metadata_key: &str,
) -> Result<Option<CachedResolution>, OmniError> {
    let path = cache_file(cache_root);
    let source = source.clone();
    let target_provider = target_provider.to_owned();
    let metadata_key = metadata_key.to_owned();
    file_io(move || {
        let connection = connect(path)?;
        let row = connection
            .query_row(
                "SELECT target_id, expires_at FROM cross_provider_resolution
                 WHERE source_provider = ?1 AND source_id = ?2 AND target_provider = ?3 AND metadata_key = ?4",
                rusqlite::params![source.provider, source.id, target_provider, metadata_key],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()
            .map_err(std::io::Error::other)?;
        let now = now_seconds();
        Ok(row.and_then(|(target_id, expires_at)| {
            if target_id.is_empty() {
                (expires_at > now).then_some(CachedResolution::Negative)
            } else {
                Some(CachedResolution::Positive(OnlineId { provider: target_provider, id: target_id }))
            }
        }))
    })
    .await
    .map_err(|err| OmniError::Response(format!("cross-provider resolution cache: {err}")))
}

pub(crate) async fn store_resolution(
    cache_root: &Path,
    source: &OnlineId,
    metadata_key: &str,
    resolved: Option<(&OnlineId, u32)>,
) -> Result<(), OmniError> {
    let path = cache_file(cache_root);
    let source = source.clone();
    let metadata_key = metadata_key.to_owned();
    let target = resolved.map(|(id, score)| (id.clone(), score));
    file_io(move || {
        let connection = connect(path)?;
        let now = now_seconds();
        let (provider, target_id, score, expires_at) = match target {
            Some((id, score)) => (id.provider, id.id, i64::from(score), 0),
            None => (TARGET_PROVIDER.to_owned(), String::new(), 0, now + NEGATIVE_TTL_SECONDS),
        };
        connection
            .execute(
                "INSERT INTO cross_provider_resolution
                    (source_provider, source_id, target_provider, metadata_key, target_id, score, created_at, expires_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(source_provider, source_id, target_provider, metadata_key) DO UPDATE SET
                    target_id = excluded.target_id,
                    score = excluded.score,
                    created_at = excluded.created_at,
                    expires_at = excluded.expires_at",
                rusqlite::params![source.provider, source.id, provider, metadata_key, target_id, score, now, expires_at],
            )
            .map_err(std::io::Error::other)?;
        Ok(())
    })
    .await
    .map_err(|err| OmniError::Response(format!("cross-provider resolution cache: {err}")))
}

pub(crate) async fn store_negative_resolution(
    cache_root: &Path,
    source: &OnlineId,
    metadata_key: &str,
    target_provider: &str,
) -> Result<(), OmniError> {
    let path = cache_file(cache_root);
    let source = source.clone();
    let metadata_key = metadata_key.to_owned();
    let target_provider = target_provider.to_owned();
    file_io(move || {
        let connection = connect(path)?;
        let now = now_seconds();
        connection
            .execute(
                "INSERT INTO cross_provider_resolution
                    (source_provider, source_id, target_provider, metadata_key, target_id, score, created_at, expires_at)
                 VALUES (?1, ?2, ?3, ?4, '', 0, ?5, ?6)
                 ON CONFLICT(source_provider, source_id, target_provider, metadata_key) DO UPDATE SET
                    target_id = '',
                    score = 0,
                    created_at = excluded.created_at,
                    expires_at = excluded.expires_at",
                rusqlite::params![source.provider, source.id, target_provider, metadata_key, now, now + NEGATIVE_TTL_SECONDS],
            )
            .map_err(std::io::Error::other)?;
        Ok(())
    })
    .await
    .map_err(|err| OmniError::Response(format!("cross-provider resolution cache: {err}")))
}

pub(crate) async fn remove_resolution(
    cache_root: &Path,
    source: &OnlineId,
    target_provider: &str,
    metadata_key: &str,
) -> Result<(), OmniError> {
    let path = cache_file(cache_root);
    let source = source.clone();
    let target_provider = target_provider.to_owned();
    let metadata_key = metadata_key.to_owned();
    file_io(move || {
        let connection = connect(path)?;
        connection
            .execute(
                "DELETE FROM cross_provider_resolution
                 WHERE source_provider = ?1 AND source_id = ?2 AND target_provider = ?3 AND metadata_key = ?4",
                rusqlite::params![source.provider, source.id, target_provider, metadata_key],
            )
            .map_err(std::io::Error::other)?;
        Ok(())
    })
    .await
    .map_err(|err| OmniError::Response(format!("cross-provider resolution cache: {err}")))
}
