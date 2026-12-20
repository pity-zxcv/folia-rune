// Online metadata search and scoring for local songs, ported from `onlineMetadataSearchService`
// and `utils/lyrics/matchScore` without entering any lyric-download path.

use std::collections::HashSet;
use std::sync::OnceLock;

use ferrous_opencc::OpenCC;
use ferrous_opencc::config::BuiltinConfig;
use folia_core::Track;
use regex::Regex;
use wana_kana::ConvertJapanese;

use crate::{Omni, OmniError};

pub const METADATA_SOURCES: [&str; 3] = ["netease", "qq", "kugou"];
const TITLE_WEIGHT: f64 = 45.0;
const ARTIST_WEIGHT: f64 = 25.0;
const ALBUM_WEIGHT: f64 = 30.0;
const COMPONENT_MISS_CAP: f64 = 74.0;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MetadataTarget {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MetadataCandidate {
    pub source: String,
    pub song_id: String,
    pub title: String,
    pub artists: Vec<(String, String)>,
    pub album: Option<(String, String)>,
    pub cover_url: Option<String>,
    pub duration_ms: u64,
    pub score: u32,
    pub title_matched: bool,
    pub artist_matched: bool,
    pub duration_matched: Option<bool>,
    pub track: Track,
}

impl MetadataCandidate {
    pub fn artist_text(&self) -> String {
        self.artists.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>().join(", ")
    }
}

fn t2s(text: &str) -> String {
    static CONVERTER: OnceLock<Option<OpenCC>> = OnceLock::new();
    CONVERTER
        .get_or_init(|| OpenCC::from_config(BuiltinConfig::T2s).ok())
        .as_ref()
        .map_or_else(|| text.to_owned(), |converter| converter.convert(text))
}

fn punctuation_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\p{P}\p{S}]").unwrap())
}

fn whitespace_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+").unwrap())
}

/// `normalizeLyricMatchText`: romaji, OpenCC traditional-to-simplified, lowercase,
/// punctuation/symbol removal and whitespace collapse.
pub fn normalize_match_text(value: &str) -> String {
    let romaji = value.to_romaji();
    let simplified = t2s(&romaji).to_lowercase();
    let no_symbols = punctuation_re().replace_all(&simplified, "");
    whitespace_re().replace_all(&no_symbols, " ").trim().to_owned()
}

fn normalize_title(value: &str) -> String {
    static FEAT_BRACKET: OnceLock<Regex> = OnceLock::new();
    static FEAT_SUFFIX: OnceLock<Regex> = OnceLock::new();
    static BRACKETS: OnceLock<Regex> = OnceLock::new();
    static VERSION: OnceLock<Regex> = OnceLock::new();
    let feat_bracket = FEAT_BRACKET
        .get_or_init(|| Regex::new(r"(?iu)[\(\[（【]\s*(feat|featuring|ft)\.?\s+[^\)\]）】]+[\)\]）】]").unwrap());
    let feat_suffix = FEAT_SUFFIX.get_or_init(|| Regex::new(r"(?iu)\b(feat|featuring|ft)\.?\s+.+$").unwrap());
    let brackets = BRACKETS.get_or_init(|| Regex::new(r"(?u)[\(\[（【]([^\)\]）】]+)[\)\]）】]").unwrap());
    let version = VERSION.get_or_init(|| {
        Regex::new(
            r"(?iu)(instrumental|inst|off\s*vocal|karaoke|remix|mix|version|ver\.?|cover|live|edit|arrange|伴奏|カラオケ|インスト|リミックス|remaster|remastered)",
        )
        .unwrap()
    });
    let bracketless = feat_bracket.replace_all(value, "").to_string();
    let without_feat = feat_suffix.replace_all(&bracketless, "");
    let cleaned = brackets.replace_all(&without_feat, |captures: &regex::Captures<'_>| {
        if version.is_match(captures.get(1).map_or("", |group| group.as_str())) {
            captures.get(0).map_or("", |group| group.as_str()).to_owned()
        } else {
            String::new()
        }
    });
    normalize_match_text(&cleaned)
}

fn similarity(left: &str, right: &str, title: bool) -> f64 {
    let normalize = if title { normalize_title } else { normalize_match_text };
    let a = normalize(left);
    let b = normalize(right);
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    if a.contains(&b) || b.contains(&a) {
        return a.chars().count().min(b.chars().count()) as f64 / a.chars().count().max(b.chars().count()) as f64;
    }
    let sa: HashSet<char> = a.chars().collect();
    let sb: HashSet<char> = b.chars().collect();
    let both = sa.intersection(&sb).count();
    let all = sa.union(&sb).count();
    if all == 0 { 0.0 } else { both as f64 / all as f64 }
}

fn split_artists(value: &str) -> Vec<String> {
    static SPLIT: OnceLock<Regex> = OnceLock::new();
    SPLIT
        .get_or_init(|| Regex::new(r"(?i)[,&、/]|feat\.?|ft\.?|featuring|与").unwrap())
        .split(value)
        .map(normalize_match_text)
        .filter(|part| !part.is_empty())
        .collect()
}

fn artist_similarity(target: &str, search: &str) -> f64 {
    let target_parts = split_artists(target);
    let search_parts = split_artists(search);
    if target_parts.is_empty() || search_parts.is_empty() {
        return similarity(target, search, false);
    }
    let mut matches = 0usize;
    for left in &target_parts {
        if search_parts.iter().any(|right| {
            left == right
                || (left.chars().count() >= 3 && right.contains(left))
                || (right.chars().count() >= 3 && left.contains(right))
        }) {
            matches += 1;
        }
    }
    let token = matches as f64 / target_parts.len().max(search_parts.len()) as f64;
    let main = match (target_parts.first(), search_parts.first()) {
        (Some(left), Some(right))
            if left == right
                || (left.chars().count() >= 3 && right.contains(left))
                || (right.chars().count() >= 3 && left.contains(right)) =>
        {
            token.max(0.7)
        }
        _ => token,
    };
    main.max(similarity(target, search, false))
}

fn duration_score(target_ms: u64, search_ms: u64) -> (f64, Option<bool>) {
    if target_ms == 0 || search_ms == 0 {
        return (0.9, None);
    }
    let diff = target_ms.abs_diff(search_ms);
    if diff <= 1000 {
        (1.0, Some(true))
    } else if diff <= 3000 {
        (0.95, Some(true))
    } else if diff <= 5000 {
        (0.75, Some(false))
    } else if diff <= 10000 {
        (0.35, Some(false))
    } else {
        (0.1, Some(false))
    }
}

/// `calculateMatchScoreDetails`: weighted title/artist/album identity, protected by component-miss
/// caps and then scaled by duration agreement.
pub fn score_candidate(target: &MetadataTarget, result: &Track) -> (u32, bool, bool, Option<bool>) {
    let search_title = result.title.as_str();
    let search_artist = result
        .online_info
        .as_ref()
        .map(|info| info.artists.iter().map(|artist| artist.name.as_str()).collect::<Vec<_>>().join(", "))
        .filter(|artists| !artists.is_empty())
        .or_else(|| result.artist.clone())
        .unwrap_or_default();
    let search_album =
        result.album.clone().filter(|album| !album.eq_ignore_ascii_case("unknown album")).unwrap_or_default();
    let title_similarity = similarity(&target.title, search_title, true);
    let artist_similarity =
        if target.artist.trim().is_empty() { 1.0 } else { artist_similarity(&target.artist, &search_artist) };
    let target_album = !target.album.trim().is_empty();
    let search_has_album = !search_album.trim().is_empty();
    let album_similarity = (target_album && search_has_album).then(|| similarity(&target.album, &search_album, true));
    let album_score =
        album_similarity.map_or(if target_album { 0.0 } else { ALBUM_WEIGHT }, |score| score * ALBUM_WEIGHT);
    let identity = title_similarity * TITLE_WEIGHT + artist_similarity * ARTIST_WEIGHT + album_score;
    let title_matched = title_similarity >= 0.65;
    let artist_matched = target.artist.trim().is_empty() || artist_similarity >= 0.5;
    let album_matched = album_similarity.is_some_and(|score| score >= 0.65);
    let reliable = artist_matched || album_matched;
    let identity = if !title_matched || !reliable { identity.min(COMPONENT_MISS_CAP) } else { identity };
    let target_ms = target.duration_ms;
    let search_ms = (result.duration * 1000.0).round().max(0.0) as u64;
    let (multiplier, duration_matched) = duration_score(target_ms, search_ms);
    ((identity * multiplier).clamp(0.0, 100.0).round() as u32, title_matched, artist_matched, duration_matched)
}

fn strip_audio_extension(file_name: &str) -> String {
    static EXT: OnceLock<Regex> = OnceLock::new();
    EXT.get_or_init(|| Regex::new(r"(?i)\.(mp3|flac|m4a|wav|ogg|opus|aac)$").unwrap())
        .replace(file_name, "")
        .to_string()
}

/// Imported-or-online identity from which both automatic and manual metadata searches start.
pub fn target_for(
    track: &Track,
    imported_title: &str,
    imported_artist: Option<&str>,
    imported_album: Option<&str>,
) -> MetadataTarget {
    let file_title =
        track.path.file_name().and_then(|name| name.to_str()).map(strip_audio_extension).unwrap_or_default();
    let title = if track.title.trim().is_empty() {
        if imported_title.trim().is_empty() { file_title } else { imported_title.to_owned() }
    } else {
        track.title.clone()
    };
    MetadataTarget {
        title,
        artist: track.artist.clone().or_else(|| imported_artist.map(str::to_owned)).unwrap_or_default(),
        album: track.album.clone().or_else(|| imported_album.map(str::to_owned)).unwrap_or_default(),
        duration_ms: (track.duration * 1000.0).round().max(0.0) as u64,
    }
}

fn normalize_artist_identity(value: &str) -> String {
    normalize_match_text(value).split_whitespace().collect()
}

fn normalize_title_for_query(title: &str, artist: &str) -> String {
    let title = title.trim();
    let artist = artist.trim();
    if title.is_empty() || artist.is_empty() {
        return title.to_owned();
    }
    static SEPARATOR: OnceLock<Regex> = OnceLock::new();
    let separator = SEPARATOR.get_or_init(|| Regex::new(r"(?u)^(.+?)\s+-\s+(.+)$").unwrap());
    separator
        .captures(title)
        .filter(|captures| normalize_artist_identity(&captures[1]) == normalize_artist_identity(artist))
        .map_or_else(|| title.to_owned(), |captures| captures[2].trim().to_owned())
}

fn normalize_album_for_query(album: &str) -> Option<String> {
    const MAX: usize = 48;
    let album = album.trim();
    if album.is_empty() {
        return None;
    }
    if album.chars().count() <= MAX {
        return Some(album.to_owned());
    }
    static NOTE: OnceLock<Regex> = OnceLock::new();
    static CREDIT: OnceLock<Regex> = OnceLock::new();
    let compact = NOTE.get_or_init(|| Regex::new(r"(?u)\s*※.*$").unwrap()).replace(album, "").to_string();
    let compact = CREDIT
        .get_or_init(|| Regex::new(r"(?iu)\s*(歌|歌唱|アーティスト|Artist)\s*[:：]?\s*.+$").unwrap())
        .replace(&compact, "")
        .trim()
        .to_owned();
    if compact.chars().count() <= MAX {
        return (!compact.is_empty()).then_some(compact);
    }
    Some(compact.chars().take(MAX).collect::<String>().trim().to_owned())
}

/// `buildLyricSearchQuery`: normalized `title - artist - album`, the album compacted at 48 chars.
pub fn search_query(title: &str, artist: &str, album: &str) -> String {
    [
        normalize_title_for_query(title, artist),
        artist.trim().to_owned(),
        normalize_album_for_query(album).unwrap_or_default(),
    ]
    .into_iter()
    .map(|part| part.trim().to_owned())
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" - ")
}

pub fn query_for_target(target: &MetadataTarget) -> String {
    search_query(&target.title, &target.artist, &target.album)
}

/// Converts one provider search hit into the normalized candidate the dialog stores.
pub fn normalize_candidate(source: &str, track: Track, target: &MetadataTarget) -> MetadataCandidate {
    let (score, title_matched, artist_matched, duration_matched) = score_candidate(target, &track);
    let artists = track
        .online_info
        .as_ref()
        .map(|info| info.artists.iter().map(|artist| (artist.id.clone(), artist.name.clone())).collect())
        .unwrap_or_else(|| {
            track.artist.as_deref().map(|name| vec![(String::new(), name.to_owned())]).unwrap_or_default()
        });
    let album = track
        .album
        .clone()
        .filter(|name| !name.trim().is_empty())
        .map(|name| (track.online_info.as_ref().map(|info| info.album_id.clone()).unwrap_or_default(), name));
    MetadataCandidate {
        source: source.to_owned(),
        song_id: track.online.as_ref().map(|online| online.id.clone()).unwrap_or_else(|| track.id.to_string()),
        title: track.title.clone(),
        artists,
        album,
        cover_url: track.cover_url.as_deref().map(|url| url.replacen("http:", "https:", 1)),
        duration_ms: (track.duration * 1000.0).round().max(0.0) as u64,
        score,
        title_matched,
        artist_matched,
        duration_matched,
        track,
    }
}

/// The compiled metadata sources in upstream order (NetEase, QQ, KuGou); a source with no
/// compiled platform never gets a tab upstream either.
pub fn metadata_sources(omni: &Omni) -> Vec<String> {
    METADATA_SOURCES
        .into_iter()
        .filter(|source| omni.platforms().iter().any(|platform| platform.id == *source && platform.available))
        .map(str::to_owned)
        .collect()
}

/// The automatic acceptance gate over a normalized candidate.
pub fn accepts_automatic_candidate(target:&MetadataTarget,candidate:&MetadataCandidate)->bool{
    let has_artist=!target.artist.trim().is_empty();
    let has_album=!target.album.trim().is_empty();
    if !candidate.title_matched{return false}
    if has_artist&&!candidate.artist_matched{return false}
    if candidate.duration_matched==Some(false){return false}
    if !has_artist&&!has_album&&candidate.duration_matched!=Some(true){return false}
    candidate.score>=AUTO_MATCH_MIN_SCORE
}

#[derive(Debug,Clone,PartialEq,Eq)]
pub struct AutomaticMetadataRequest{pub source:String,pub query:String}

#[derive(Debug,Clone,PartialEq)]
pub enum AutomaticMetadataStep{
    Request(AutomaticMetadataRequest),
    Accepted(MetadataCandidate),
    NoMatch,
    Failed,
}

/// The source/query control flow of `findAutomaticOnlineMetadataCandidate`, host-injected so tests can
/// replay upstream exactly: each source is tried with the album query, then once albumless when that
/// differs; a non-abort failure hands on except at the last source.
pub struct AutomaticMetadataSearchPlan{
    target:MetadataTarget,
    sources:Vec<String>,
    query:String,
    albumless:Option<String>,
    source_index:usize,
    without_album:bool,
}

impl AutomaticMetadataSearchPlan{
    pub fn new(target:MetadataTarget,sources:Vec<String>)->Self{
        let query=query_for_target(&target);
        let albumless_query=search_query(&target.title,&target.artist,"");
        let albumless=(albumless_query!=query).then_some(albumless_query);
        Self{target,sources,query,albumless,source_index:0,without_album:false}
    }
    fn request(&self)->Option<AutomaticMetadataRequest>{
        let source=self.sources.get(self.source_index)?.clone();
        let query=if self.without_album{self.albumless.clone().unwrap_or_else(||self.query.clone())}else{self.query.clone()};
        Some(AutomaticMetadataRequest{source,query})
    }
    pub fn next_step(&self)->AutomaticMetadataStep{
        self.request().map(AutomaticMetadataStep::Request).unwrap_or(AutomaticMetadataStep::NoMatch)
    }
    fn advance(&mut self){
        if !self.without_album&&self.albumless.is_some(){self.without_album=true}else{self.without_album=false;self.source_index+=1}
    }
    pub fn note_success(&mut self,candidates:&[MetadataCandidate])->AutomaticMetadataStep{
        if let Some(candidate)=candidates.iter().find(|candidate|accepts_automatic_candidate(&self.target,candidate)){
            return AutomaticMetadataStep::Accepted(candidate.clone())
        }
        self.advance();
        self.next_step()
    }
    /// `aborted` always ends in failure upstream; otherwise only the last source's failure is the answer.
    pub fn note_failure(&mut self,aborted:bool)->AutomaticMetadataStep{
        if aborted||self.source_index+1>=self.sources.len(){return AutomaticMetadataStep::Failed}
        self.source_index+=1;
        self.without_album=false;
        self.next_step()
    }
}

/// `searchOnlineMetadata`: one source, ten scored hits descending.
pub async fn search_online_metadata(
    omni: Omni,
    source: &str,
    query: &str,
    target: MetadataTarget,
    limit: u32,
) -> Result<Vec<MetadataCandidate>, OmniError> {
    let safe = query.trim();
    if safe.is_empty() {
        return Ok(Vec::new());
    }
    let page = omni.search(source, safe, limit, 0).await?;
    let mut candidates: Vec<MetadataCandidate> =
        page.items.into_iter().map(|track| normalize_candidate(source, track, &target)).collect();
    candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.score));
    candidates.truncate(limit as usize);
    Ok(candidates)
}


/// `AUTO_MATCH_MIN_SCORE` in upstream metadata matching.
pub const AUTO_MATCH_MIN_SCORE:u32=75;

/// `buildLocalSongMetadataSearchTarget` for the host's JSON song DTO: shown artists/album win,
/// otherwise imported metadata; never a stored online match.
pub fn local_song_metadata_search_target_json(song:&serde_json::Value,shown:Option<&serde_json::Value>)->serde_json::Value{
    let title=song.get("title").and_then(serde_json::Value::as_str).filter(|title|!title.is_empty()).map(str::to_owned).unwrap_or_else(||{
        strip_audio_extension(song.get("fileName").and_then(serde_json::Value::as_str).unwrap_or(""))
    });
    let artist=shown.and_then(|shown|shown.get("artists").and_then(serde_json::Value::as_array)).map(|artists|artists.iter().filter_map(serde_json::Value::as_str).collect::<Vec<_>>().join(", "))
        .or_else(||song.pointer("/importedMetadata/artistNames").and_then(serde_json::Value::as_array).map(|artists|artists.iter().filter_map(serde_json::Value::as_str).collect::<Vec<_>>().join(", "))).unwrap_or_default();
    let album=shown.and_then(|shown|shown.get("album").and_then(serde_json::Value::as_str)).map(str::to_owned)
        .or_else(||song.pointer("/importedMetadata/albumName").and_then(serde_json::Value::as_str).map(str::to_owned)).unwrap_or_default();
    serde_json::json!({"title":title,"artist":artist,"album":album,"durationMs":song.get("duration").and_then(serde_json::Value::as_f64).unwrap_or(0.0)})
}

/// `acceptsAutomaticMetadataCandidate`'s independent gate, with the same scalar values the candidate carries.
pub fn accepts_automatic_metadata_candidate(target:&serde_json::Value,score:u32,title_matched:bool,artist_matched:bool,duration_matched:Option<bool>)->bool{
    let has_artist=target.get("artist").and_then(serde_json::Value::as_str).is_some_and(|artist|!artist.trim().is_empty());
    let has_album=target.get("album").and_then(serde_json::Value::as_str).is_some_and(|album|!album.trim().is_empty());
    if !title_matched{return false}
    if has_artist&&!artist_matched{return false}
    if duration_matched==Some(false){return false}
    if !has_artist&&!has_album&&duration_matched!=Some(true){return false}
    score>=AUTO_MATCH_MIN_SCORE
}

/// `findAutomaticOnlineMetadataCandidate`: NetEase, QQ then KuGou; the first source whose best hit
/// matches the title wins, while an earlier source failure falls through to the next.
pub async fn find_automatic_candidate(
    omni: Omni,
    target: MetadataTarget,
    query: &str,
) -> Result<Option<MetadataCandidate>, OmniError> {
    let available: Vec<&'static str> = METADATA_SOURCES
        .into_iter()
        .filter(|source| omni.platforms().iter().any(|platform| platform.id == *source && platform.available))
        .collect();
    for (index, source) in available.iter().enumerate() {
        match search_online_metadata(omni.clone(), source, query, target.clone(), 10).await {
            Ok(candidates) => {
                if let Some(best) = candidates.iter().find(|candidate| accepts_automatic_candidate(&target, candidate)) {
                    return Ok(Some(best.clone()));
                }
                let albumless = search_query(&target.title, &target.artist, "");
                if albumless != query {
                    match search_online_metadata(omni.clone(), source, &albumless, target.clone(), 10).await {
                        Ok(candidates) => {
                            if let Some(best) = candidates.iter().find(|candidate| accepts_automatic_candidate(&target, candidate)) {
                                return Ok(Some(best.clone()));
                            }
                        }
                        Err(error) if index + 1 == available.len() => return Err(error),
                        Err(_) => {}
                    }
                }
            }
            // Upstream falls through to the next source on failure and rethrows only the last one's error.
            Err(error) if index + 1 == available.len() => return Err(error),
            Err(_) => {}
        }
    }
    Ok(None)
}
