// Rule-based smart playlists: durable definitions, listening-stat aggregation and pure evaluation.

use std::collections::HashMap;

use icu_normalizer::DecomposingNormalizerBorrowed;
use serde::{Deserialize, Serialize};

use crate::{Domain, ListenEvent, ListeningHistory, counts_as_stream};

/// Rules over all groups kept from a malformed or very large file.
pub const MAX_RULES: usize = 40;
pub const MAX_LIMIT_SONGS: usize = 10_000;
pub const MAX_LIMIT_MINUTES: usize = 6_000;
/// A track of unknown length counts as this long for a minutes limit, as in ShadeTube.
pub const ASSUMED_TRACK_MS: i64 = 210_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RuleField {
    Title,
    #[default]
    Artist,
    Album,
    AlbumArtist,
    PlayCount,
    SkipCount,
    ListeningMinutes,
    Duration,
    Bpm,
    Rating,
    LastPlayed,
    FirstPlayed,
    Favorite,
    Playlist,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleType {
    Text,
    Number,
    Date,
    Bool,
    Set,
}

impl RuleField {
    pub fn kind(self) -> RuleType {
        match self {
            Self::Title | Self::Artist | Self::Album | Self::AlbumArtist => RuleType::Text,
            Self::PlayCount | Self::SkipCount | Self::ListeningMinutes | Self::Duration | Self::Bpm | Self::Rating => {
                RuleType::Number
            }
            Self::LastPlayed | Self::FirstPlayed => RuleType::Date,
            Self::Favorite => RuleType::Bool,
            Self::Playlist => RuleType::Set,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RuleOp {
    #[default]
    Contains,
    NotContains,
    Is,
    IsNot,
    StartsWith,
    Equals,
    NotEquals,
    Less,
    Greater,
    Between,
    Known,
    Unknown,
    InLast,
    NotInLast,
    Before,
    After,
    Never,
    Yes,
    No,
    In,
    NotIn,
}

const TEXT_OPS: &[RuleOp] = &[RuleOp::Contains, RuleOp::NotContains, RuleOp::Is, RuleOp::IsNot, RuleOp::StartsWith];
const COUNT_OPS: &[RuleOp] = &[RuleOp::Greater, RuleOp::Less, RuleOp::Between, RuleOp::Equals, RuleOp::NotEquals];
const MEASURE_OPS: &[RuleOp] = &[
    RuleOp::Greater,
    RuleOp::Less,
    RuleOp::Between,
    RuleOp::Equals,
    RuleOp::NotEquals,
    RuleOp::Known,
    RuleOp::Unknown,
];
const DATE_OPS: &[RuleOp] = &[RuleOp::InLast, RuleOp::NotInLast, RuleOp::After, RuleOp::Before, RuleOp::Never];
const BOOL_OPS: &[RuleOp] = &[RuleOp::Yes, RuleOp::No];
const SET_OPS: &[RuleOp] = &[RuleOp::In, RuleOp::NotIn];

pub fn ops_for(field: RuleField) -> &'static [RuleOp] {
    match field.kind() {
        RuleType::Text => TEXT_OPS,
        RuleType::Number => match field {
            RuleField::Duration | RuleField::Bpm | RuleField::Rating => MEASURE_OPS,
            _ => COUNT_OPS,
        },
        RuleType::Date => DATE_OPS,
        RuleType::Bool => BOOL_OPS,
        RuleType::Set => SET_OPS,
    }
}

pub fn default_op(field: RuleField) -> RuleOp {
    match field {
        RuleField::PlayCount | RuleField::SkipCount | RuleField::ListeningMinutes | RuleField::Rating => {
            RuleOp::Greater
        }
        RuleField::Favorite => RuleOp::Yes,
        RuleField::Playlist => RuleOp::In,
        RuleField::LastPlayed | RuleField::FirstPlayed => RuleOp::InLast,
        _ => ops_for(field).first().copied().unwrap_or(RuleOp::Contains),
    }
}

/// One condition. `text` is the text or playlist id; `a` is the number, days or unix seconds, and `b` the upper
/// end of an inclusive between range.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub field: RuleField,
    pub op: RuleOp,
    pub text: String,
    pub a: f64,
    pub b: f64,
}

impl Default for Rule {
    fn default() -> Self {
        Self { field: RuleField::Artist, op: RuleOp::Contains, text: String::new(), a: 0.0, b: 0.0 }
    }
}

/// A group matches all of its rules, or any of them when `any` is set.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RuleGroup {
    pub any: bool,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SortKey {
    Title,
    Artist,
    Album,
    PlayCount,
    SkipCount,
    ListeningMinutes,
    #[default]
    LastPlayed,
    FirstPlayed,
    Duration,
    Bpm,
    Rating,
    Random,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LimitKind {
    #[default]
    None,
    Songs,
    Minutes,
}

/// The whole rule-list definition. Top-level groups combine like the rules inside them: all groups by default,
/// any group when `any` is set. No valid rules means every track matches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SmartDefinition {
    pub name: String,
    pub any: bool,
    pub groups: Vec<RuleGroup>,
    pub sort: SortKey,
    pub descending: bool,
    pub limit: LimitKind,
    pub limit_value: usize,
}

impl Default for SmartDefinition {
    fn default() -> Self {
        Self {
            name: String::new(),
            any: false,
            groups: Vec::new(),
            sort: SortKey::LastPlayed,
            descending: true,
            limit: LimitKind::None,
            limit_value: 100,
        }
    }
}

impl SmartDefinition {
    /// Drops invalid rules and clamps persisted limits to the same bounds ShadeTube uses.
    pub fn normalized(mut self) -> Self {
        self.name = self.name.trim().chars().take(200).collect();
        let mut left = MAX_RULES;
        self.groups.retain_mut(|group| {
            group.rules.retain(valid);
            if group.rules.len() > left {
                group.rules.truncate(left);
            }
            left = left.saturating_sub(group.rules.len());
            !group.rules.is_empty()
        });
        let maximum = if self.limit == LimitKind::Minutes { MAX_LIMIT_MINUTES } else { MAX_LIMIT_SONGS };
        self.limit_value = self.limit_value.clamp(1, maximum);
        self
    }
}

/// One saved smart playlist.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SmartPlaylist {
    pub id: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub definition: SmartDefinition,
}

impl Default for SmartPlaylist {
    fn default() -> Self {
        Self { id: String::new(), created_at: 0, updated_at: 0, definition: SmartDefinition::default() }
    }
}

/// The smart playlists saved in `smart-playlists.toml`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SmartPlaylists {
    pub lists: Vec<SmartPlaylist>,
}

impl Domain for SmartPlaylists {
    const FILE: &'static str = "smart-playlists.toml";
    const SCHEMA_VERSION: u32 = 2;
}

#[derive(Default, Serialize, Deserialize)]
struct PreviousSmartPlaylists {
    #[serde(flatten)]
    playlists: SmartPlaylists,
}

impl Domain for PreviousSmartPlaylists {
    const FILE: &'static str = SmartPlaylists::FILE;
    const SCHEMA_VERSION: u32 = 1;
}

impl SmartPlaylists {
    /// Loads v2 directly or carries a v1 file forward unchanged; v2 only widens the rule vocabulary.
    pub fn load(store: &crate::Store) -> Result<Self, crate::StoreError> {
        match store.load::<Self>() {
            Err(crate::StoreError::SchemaVersion { found: 1, .. }) => {
                let previous: PreviousSmartPlaylists = store.load()?;
                store.save(&previous.playlists)?;
                Ok(previous.playlists)
            }
            result => result,
        }
    }

    pub fn find(&self, id: &str) -> Option<&SmartPlaylist> {
        self.lists.iter().find(|list| list.id == id)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.lists.len();
        self.lists.retain(|list| list.id != id);
        self.lists.len() != before
    }

    pub fn upsert(&mut self, playlist: SmartPlaylist) {
        if let Some(existing) = self.lists.iter_mut().find(|list| list.id == playlist.id) {
            *existing = playlist;
        } else {
            self.lists.insert(0, playlist);
        }
    }
}

/// Whether a rule is complete enough to narrow a list. Incomplete rows are ignored rather than making lists empty.
pub fn valid(rule: &Rule) -> bool {
    if !ops_for(rule.field).contains(&rule.op) {
        return false;
    }
    match rule.field.kind() {
        RuleType::Text | RuleType::Set => !rule.text.trim().is_empty(),
        RuleType::Number => {
            matches!(rule.op, RuleOp::Known | RuleOp::Unknown) || (rule.a.is_finite() && rule.b.is_finite())
        }
        RuleType::Date => match rule.op {
            RuleOp::Never => true,
            RuleOp::InLast | RuleOp::NotInLast => rule.a >= 1.0 && rule.a.is_finite(),
            _ => rule.a > 0.0 && rule.a.is_finite(),
        },
        RuleType::Bool => true,
    }
}

/// Folded text for comparisons and listening-stat keys: case, accents and Turkish dotted/dotless I are folded away.
pub fn fold(text: &str) -> String {
    let lower = text.trim().to_lowercase();
    DecomposingNormalizerBorrowed::new_nfd()
        .normalize(&lower)
        .chars()
        .filter(|character| {
            let code = *character as u32;
            !matches!(code, 0x0300..=0x036f | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x20d0..=0x20ff | 0xfe20..=0xfe2f)
        })
        .map(|character| if character == 'ı' { 'i' } else { character })
        .collect()
}

/// The identity listening statistics use for a song: title and first artist, folded.
pub fn stats_key(title: &str, artist: &str) -> String {
    format!("{}\u{1f}{}", fold(title), fold(artist))
}

/// Play facts of one track. First and last played describe streams only; skips still count toward listening time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrackPlayStats {
    pub plays: u32,
    pub skips: u32,
    pub listened_ms: i64,
    pub first_played: Option<i64>,
    pub last_played: Option<i64>,
}

/// Aggregates durable plays plus an optional still-playing event by song identity.
pub fn aggregate_listening(
    history: &ListeningHistory,
    current: Option<&ListenEvent>,
) -> HashMap<String, TrackPlayStats> {
    let mut out: HashMap<String, TrackPlayStats> = HashMap::new();
    for event in history.events.iter().chain(current.into_iter()) {
        let artist = event.track.artists.first().map_or("", |artist| artist.name.as_str());
        let key = stats_key(&event.track.title, artist);
        let stats = out.entry(key).or_default();
        stats.listened_ms = stats.listened_ms.saturating_add(event.listened_ms);
        if counts_as_stream(event.listened_ms, event.track.duration_ms) {
            stats.plays = stats.plays.saturating_add(1);
            stats.first_played = Some(stats.first_played.map_or(event.started_at, |first| first.min(event.started_at)));
            stats.last_played = Some(stats.last_played.map_or(event.started_at, |last| last.max(event.started_at)));
        } else {
            stats.skips = stats.skips.saturating_add(1);
        }
    }
    out
}

/// One library track with every fact a rule can read, already resolved by the caller.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RuleTrack {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    /// Seconds; zero or negative means unknown.
    pub duration: f64,
    pub bpm: Option<f32>,
    pub plays: u32,
    pub skips: u32,
    pub listened_ms: i64,
    pub first_played: Option<i64>,
    pub last_played: Option<i64>,
    pub favorite: bool,
    /// Personal 1-5 star rating; unrated is unknown rather than zero stars.
    pub rating: Option<u8>,
    pub playlists: Vec<i64>,
}

/// Inputs that make relative dates and seeded random orders stable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalContext {
    pub now: i64,
    pub day: i64,
    pub list_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Evaluation {
    /// Indices into the input slice, in playlist order after sorting and limiting.
    pub indexes: Vec<usize>,
    /// Matches before the limit.
    pub matched: usize,
    /// Length of the limited list; unknown lengths count as `ASSUMED_TRACK_MS`.
    pub total_ms: i64,
}

pub fn matches(definition: &SmartDefinition, track: &RuleTrack, context: &EvalContext) -> bool {
    match_groups(&definition.groups, definition.any, track, context)
}

pub fn evaluate(definition: &SmartDefinition, tracks: &[RuleTrack], context: &EvalContext) -> Evaluation {
    let mut hits: Vec<usize> = tracks
        .iter()
        .enumerate()
        .filter_map(|(index, track)| matches(definition, track, context).then_some(index))
        .collect();
    let matched = hits.len();
    sort_hits(definition, tracks, &mut hits, context);

    let mut evaluation = Evaluation { matched, ..Evaluation::default() };
    let budget = i64::try_from(definition.limit_value).unwrap_or(i64::MAX).saturating_mul(60_000);
    for index in hits {
        if definition.limit == LimitKind::Songs && evaluation.indexes.len() >= definition.limit_value {
            break;
        }
        let milliseconds = if tracks[index].duration > 0.0 {
            (tracks[index].duration * 1000.0).round() as i64
        } else {
            ASSUMED_TRACK_MS
        };
        if definition.limit == LimitKind::Minutes && evaluation.total_ms.saturating_add(milliseconds) > budget {
            break;
        }
        evaluation.total_ms = evaluation.total_ms.saturating_add(milliseconds);
        evaluation.indexes.push(index);
    }
    evaluation
}

fn match_groups(groups: &[RuleGroup], any: bool, track: &RuleTrack, context: &EvalContext) -> bool {
    let groups: Vec<&RuleGroup> = groups.iter().filter(|group| group.rules.iter().any(valid)).collect();
    if groups.is_empty() {
        return true;
    }
    let one = |group: &RuleGroup| {
        let rules: Vec<&Rule> = group.rules.iter().filter(|rule| valid(rule)).collect();
        if group.any {
            rules.into_iter().any(|rule| match_rule(rule, track, context))
        } else {
            rules.into_iter().all(|rule| match_rule(rule, track, context))
        }
    };
    if any { groups.into_iter().any(one) } else { groups.into_iter().all(one) }
}

fn match_rule(rule: &Rule, track: &RuleTrack, context: &EvalContext) -> bool {
    match rule.field {
        RuleField::Title => match_text(rule, &track.title),
        RuleField::Artist => match_text(rule, &track.artist),
        RuleField::Album => match_text(rule, &track.album),
        RuleField::AlbumArtist => match_text(rule, &track.album_artist),
        RuleField::PlayCount => match_number(rule, f64::from(track.plays), true),
        RuleField::SkipCount => match_number(rule, f64::from(track.skips), true),
        RuleField::ListeningMinutes => match_number(rule, track.listened_ms as f64 / 60_000.0, true),
        RuleField::Duration => match_number(rule, track.duration, track.duration.is_finite() && track.duration > 0.0),
        RuleField::Bpm => match_number(
            rule,
            track.bpm.map_or(0.0, f64::from),
            track.bpm.is_some_and(|bpm| bpm.is_finite() && bpm > 0.0),
        ),
        RuleField::Rating => match_number(rule, track.rating.map_or(0.0, f64::from), track.rating.is_some()),
        RuleField::LastPlayed => match_date(rule, track.last_played, context.now),
        RuleField::FirstPlayed => match_date(rule, track.first_played, context.now),
        RuleField::Favorite => track.favorite == (rule.op == RuleOp::Yes),
        RuleField::Playlist => {
            let id = rule.text.trim().parse::<i64>().ok();
            let member = id.is_some_and(|id| track.playlists.contains(&id));
            member == (rule.op == RuleOp::In)
        }
    }
}

fn match_text(rule: &Rule, haystack: &str) -> bool {
    let haystack = fold(haystack);
    let needle = fold(&rule.text);
    match rule.op {
        RuleOp::Contains => haystack.contains(&needle),
        RuleOp::NotContains => !haystack.contains(&needle),
        RuleOp::Is => haystack == needle,
        RuleOp::IsNot => haystack != needle,
        RuleOp::StartsWith => haystack.starts_with(&needle),
        _ => false,
    }
}

fn match_number(rule: &Rule, value: f64, known: bool) -> bool {
    match rule.op {
        RuleOp::Known => return known,
        RuleOp::Unknown => return !known,
        _ => {}
    }
    if !known {
        return false;
    }
    match rule.op {
        RuleOp::Equals => (value - rule.a).abs() < 0.5,
        RuleOp::NotEquals => (value - rule.a).abs() >= 0.5,
        RuleOp::Less => value < rule.a,
        RuleOp::Greater => value > rule.a,
        RuleOp::Between => value >= rule.a.min(rule.b) && value <= rule.a.max(rule.b),
        _ => false,
    }
}

fn match_date(rule: &Rule, at: Option<i64>, now: i64) -> bool {
    const DAY: i64 = 86_400;
    match rule.op {
        RuleOp::Never => at.is_none(),
        RuleOp::InLast => at.is_some_and(|at| at >= now.saturating_sub((rule.a * DAY as f64) as i64)),
        RuleOp::NotInLast => match at {
            None => true,
            Some(at) => at < now.saturating_sub((rule.a * DAY as f64) as i64),
        },
        RuleOp::Before => at.is_some_and(|at| at < rule.a as i64),
        RuleOp::After => at.is_some_and(|at| at >= rule.a as i64),
        _ => false,
    }
}

fn sort_hits(definition: &SmartDefinition, tracks: &[RuleTrack], hits: &mut [usize], context: &EvalContext) {
    let descending = definition.descending;
    match definition.sort {
        SortKey::Title => sort_text(hits, tracks, descending, |track| &track.title),
        SortKey::Artist => sort_text(hits, tracks, descending, |track| &track.artist),
        SortKey::Album => sort_text(hits, tracks, descending, |track| &track.album),
        SortKey::PlayCount => sort_count(hits, tracks, descending, |track| f64::from(track.plays)),
        SortKey::SkipCount => sort_count(hits, tracks, descending, |track| f64::from(track.skips)),
        SortKey::ListeningMinutes => sort_count(hits, tracks, descending, |track| track.listened_ms as f64),
        SortKey::LastPlayed => {
            sort_optional_number(hits, tracks, descending, |track| track.last_played.map(|value| value as f64))
        }
        SortKey::FirstPlayed => {
            sort_optional_number(hits, tracks, descending, |track| track.first_played.map(|value| value as f64))
        }
        SortKey::Duration => sort_optional_number(hits, tracks, descending, |track| {
            (track.duration.is_finite() && track.duration > 0.0).then_some(track.duration)
        }),
        SortKey::Bpm => sort_optional_number(hits, tracks, descending, |track| {
            track.bpm.filter(|bpm| bpm.is_finite() && *bpm > 0.0).map(f64::from)
        }),
        SortKey::Rating => sort_optional_number(hits, tracks, descending, |track| track.rating.map(f64::from)),
        SortKey::Random => {
            let seed = mix(fnv_pod(fnv(0xcbf2_9ce4_8422_2325, &context.list_id), &context.day));
            hits.sort_by_key(|index| {
                let track = &tracks[*index];
                let key = format!("{}\u{1f}{}", fold(&track.title), fold(&track.artist));
                (mix(seed ^ fnv(0xcbf2_9ce4_8422_2325, &key)), track.id)
            });
        }
    }
}

fn sort_count(hits: &mut [usize], tracks: &[RuleTrack], descending: bool, value: impl Fn(&RuleTrack) -> f64) {
    hits.sort_by(|a, b| {
        let order = value(&tracks[*a]).total_cmp(&value(&tracks[*b]));
        if descending { order.reverse() } else { order }
    });
}

fn sort_optional_number(
    hits: &mut [usize],
    tracks: &[RuleTrack],
    descending: bool,
    value: impl Fn(&RuleTrack) -> Option<f64>,
) {
    hits.sort_by(|a, b| {
        let left = value(&tracks[*a]);
        let right = value(&tracks[*b]);
        match (left, right) {
            (None, None) => std::cmp::Ordering::Equal,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
            (Some(left), Some(right)) => {
                let order = left.total_cmp(&right);
                if descending { order.reverse() } else { order }
            }
        }
    });
}

fn sort_text(hits: &mut [usize], tracks: &[RuleTrack], descending: bool, text: impl Fn(&RuleTrack) -> &String) {
    hits.sort_by(|a, b| {
        let left = fold(text(&tracks[*a]));
        let right = fold(text(&tracks[*b]));
        match (left.is_empty(), right.is_empty()) {
            (true, false) => std::cmp::Ordering::Greater,
            (false, true) => std::cmp::Ordering::Less,
            _ => {
                let order = left.cmp(&right);
                if descending { order.reverse() } else { order }
            }
        }
    });
}

fn fnv(mut hash: u64, text: &str) -> u64 {
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn fnv_pod(mut hash: u64, value: &i64) -> u64 {
    for byte in value.to_ne_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn mix(mut value: u64) -> u64 {
    value ^= value >> 30;
    value = value.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value ^= value >> 27;
    value = value.wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::ArtistRef;

    fn track(id: i64, title: &str, artist: &str) -> RuleTrack {
        RuleTrack {
            id,
            title: title.to_owned(),
            artist: artist.to_owned(),
            album: "Album".to_owned(),
            album_artist: artist.to_owned(),
            duration: 180.0,
            ..RuleTrack::default()
        }
    }

    fn context() -> EvalContext {
        EvalContext { now: 1_000_000, day: 12, list_id: "list".to_owned() }
    }

    fn rule(field: RuleField, op: RuleOp) -> Rule {
        Rule { field, op, ..Rule::default() }
    }

    fn definition(rules: Vec<Rule>) -> SmartDefinition {
        SmartDefinition { groups: vec![RuleGroup { any: false, rules }], ..SmartDefinition::default() }
    }

    #[test]
    fn text_rules_are_case_insensitive() {
        let song = track(1, "Midnight City", "M83");
        let mut contains = rule(RuleField::Title, RuleOp::Contains);
        contains.text = "midnight".to_owned();
        assert!(matches(&definition(vec![contains]), &song, &context()));

        let mut artist = rule(RuleField::Artist, RuleOp::IsNot);
        artist.text = "someone else".to_owned();
        assert!(matches(&definition(vec![artist]), &song, &context()));

        let mut starts = rule(RuleField::AlbumArtist, RuleOp::StartsWith);
        starts.text = "m8".to_owned();
        assert!(matches(&definition(vec![starts]), &song, &context()));

        let folded = track(2, "Şımarık", "Tarkan");
        let mut accent = rule(RuleField::Title, RuleOp::Contains);
        accent.text = "simar".to_owned();
        assert_eq!(fold("Şımarık"), "simarik");
        assert!(matches(&definition(vec![accent]), &folded, &context()));
        assert_eq!(fold("İstanbul"), fold("istanbul"));
    }

    #[test]
    fn number_operators_and_unknown_values_follow_shadetube() {
        let mut song = track(1, "Song", "Artist");
        song.plays = 10;
        song.bpm = Some(160.0);
        let mut plays = rule(RuleField::PlayCount, RuleOp::Greater);
        plays.a = 9.0;
        let mut bpm = rule(RuleField::Bpm, RuleOp::Between);
        bpm.a = 150.0;
        bpm.b = 175.0;
        assert!(matches(&definition(vec![plays, bpm]), &song, &context()));

        song.bpm = None;
        let known = rule(RuleField::Bpm, RuleOp::Known);
        assert!(!matches(&definition(vec![known]), &song, &context()));
        let unknown = rule(RuleField::Bpm, RuleOp::Unknown);
        assert!(matches(&definition(vec![unknown]), &song, &context()));
        let mut between = rule(RuleField::Bpm, RuleOp::Between);
        between.a = 1.0;
        between.b = 999.0;
        assert!(!matches(&definition(vec![between]), &song, &context()));
    }

    #[test]
    fn groups_combine_all_and_any() {
        let mut song = track(1, "Song", "Artist");
        song.plays = 20;
        let mut artist = rule(RuleField::Artist, RuleOp::Is);
        artist.text = "Artist".to_owned();
        let mut missing = rule(RuleField::Album, RuleOp::Is);
        missing.text = "Missing".to_owned();
        let mut plays = rule(RuleField::PlayCount, RuleOp::Greater);
        plays.a = 10.0;
        let def = SmartDefinition {
            any: true,
            groups: vec![
                RuleGroup { any: false, rules: vec![artist, missing] },
                RuleGroup { any: false, rules: vec![plays] },
            ],
            ..SmartDefinition::default()
        };
        assert!(matches(&def, &song, &context()));

        let and = SmartDefinition { any: false, ..def };
        assert!(!matches(&and, &song, &context()));
    }

    #[test]
    fn dates_never_and_recent_windows() {
        let now = context().now;
        let mut song = track(1, "Song", "Artist");
        song.last_played = Some(now - 2 * 86_400);
        let mut recent = rule(RuleField::LastPlayed, RuleOp::InLast);
        recent.a = 7.0;
        assert!(matches(&definition(vec![recent]), &song, &context()));

        let mut not_recent = rule(RuleField::LastPlayed, RuleOp::NotInLast);
        not_recent.a = 1.0;
        assert!(matches(&definition(vec![not_recent.clone()]), &song, &context()));
        song.last_played = None;
        let never = rule(RuleField::LastPlayed, RuleOp::Never);
        assert!(matches(&definition(vec![never]), &song, &context()));
        assert!(matches(&definition(vec![not_recent]), &song, &context()));
    }

    #[test]
    fn favorite_and_playlist_membership() {
        let mut song = track(1, "Song", "Artist");
        song.favorite = true;
        song.playlists = vec![7, 12];
        let yes = rule(RuleField::Favorite, RuleOp::Yes);
        let mut playlist = rule(RuleField::Playlist, RuleOp::In);
        playlist.text = "12".to_owned();
        assert!(matches(&definition(vec![yes, playlist]), &song, &context()));

        let mut missing = rule(RuleField::Playlist, RuleOp::NotIn);
        missing.text = "99".to_owned();
        assert!(matches(&definition(vec![missing]), &song, &context()));
    }

    #[test]
    fn empty_definition_matches_and_empty_result_is_empty() {
        let songs = vec![track(1, "One", "A"), track(2, "Two", "B")];
        let result = evaluate(&SmartDefinition::default(), &songs, &context());
        assert_eq!(result.indexes, vec![0, 1]);
        assert_eq!(result.matched, 2);

        let mut impossible = rule(RuleField::Title, RuleOp::Is);
        impossible.text = "nothing".to_owned();
        let result = evaluate(&definition(vec![impossible]), &songs, &context());
        assert!(result.indexes.is_empty());
        assert_eq!(result.matched, 0);
    }

    #[test]
    fn sorting_limits_and_unknown_values_last() {
        let mut slow = track(1, "Slow", "A");
        slow.bpm = Some(90.0);
        slow.duration = 100.0;
        let mut fast = track(2, "Fast", "B");
        fast.bpm = Some(180.0);
        fast.duration = 200.0;
        let unknown = track(3, "Unknown", "C");
        let songs = vec![unknown, slow, fast];
        let def = SmartDefinition {
            sort: SortKey::Bpm,
            descending: true,
            limit: LimitKind::Songs,
            limit_value: 2,
            ..SmartDefinition::default()
        };
        let result = evaluate(&def, &songs, &context());
        assert_eq!(result.indexes, vec![2, 1]);
        assert_eq!(result.matched, 3);
        assert_eq!(result.total_ms, 300_000);
    }

    #[test]
    fn random_order_is_seeded_and_insertion_stable() {
        let songs = vec![track(1, "One", "A"), track(2, "Two", "B"), track(3, "Three", "C")];
        let def = SmartDefinition { sort: SortKey::Random, ..SmartDefinition::default() };
        let first = evaluate(&def, &songs, &context()).indexes;
        let second = evaluate(&def, &songs, &context()).indexes;
        assert_eq!(first, second);

        let mut expanded = vec![track(4, "New", "D")];
        expanded.extend(songs.clone());
        let after = evaluate(&def, &expanded, &context()).indexes;
        let original_order: Vec<i64> =
            after.iter().filter_map(|index| (expanded[*index].id != 4).then_some(expanded[*index].id)).collect();
        let before_order: Vec<i64> = first.iter().map(|index| songs[*index].id).collect();
        assert_eq!(original_order, before_order);
    }

    #[test]
    fn listening_aggregation_counts_streams_skips_and_time() {
        let mut history = ListeningHistory::default();
        let listen = |title: &str, artist: &str| crate::ListenTrack {
            id: "id".to_owned(),
            title: title.to_owned(),
            artists: vec![ArtistRef { id: String::new(), name: artist.to_owned() }],
            album_id: String::new(),
            album: String::new(),
            cover_url: String::new(),
            duration_ms: 180_000,
        };
        history.events.push(ListenEvent { track: listen("Song", "Artist"), started_at: 100, listened_ms: 31_000 });
        history.events.push(ListenEvent { track: listen("song", "artist"), started_at: 200, listened_ms: 20_000 });
        let stats = aggregate_listening(&history, None);
        let Some(stats) = stats.get(&stats_key("Song", "Artist")) else {
            assert!(false, "missing stats");
            return;
        };
        assert_eq!(stats.plays, 1);
        assert_eq!(stats.skips, 1);
        assert_eq!(stats.listened_ms, 51_000);
        assert_eq!(stats.first_played, Some(100));
        assert_eq!(stats.last_played, Some(100));
    }

    #[test]
    fn rating_rules_and_sorting_treat_unrated_as_unknown() {
        let mut song = track(1, "Song", "Artist");
        song.rating = Some(4);
        let mut high = rule(RuleField::Rating, RuleOp::Greater);
        high.a = 3.0;
        let mut band = rule(RuleField::Rating, RuleOp::Between);
        band.a = 4.0;
        band.b = 5.0;
        assert!(matches(&definition(vec![high, band]), &song, &context()));
        assert!(matches(&definition(vec![rule(RuleField::Rating, RuleOp::Known)]), &song, &context()));

        song.rating = None;
        assert!(matches(&definition(vec![rule(RuleField::Rating, RuleOp::Unknown)]), &song, &context()));
        let mut any = rule(RuleField::Rating, RuleOp::Greater);
        any.a = 0.0;
        assert!(!matches(&definition(vec![any]), &song, &context()));

        let mut five = track(2, "Five", "A");
        five.rating = Some(5);
        let mut three = track(3, "Three", "B");
        three.rating = Some(3);
        let unrated = track(4, "Unrated", "C");
        let songs = vec![unrated, three, five];
        let def = SmartDefinition { sort: SortKey::Rating, descending: true, ..SmartDefinition::default() };
        assert_eq!(evaluate(&def, &songs, &context()).indexes, vec![2, 1, 0]);
    }

    #[test]
    fn smart_playlists_v1_file_migrates_to_v2() {
        let mut lists = SmartPlaylists::default();
        let mut complete = rule(RuleField::Artist, RuleOp::Contains);
        complete.text = "Artist".to_owned();
        lists.upsert(SmartPlaylist {
            id: "smart-1".to_owned(),
            created_at: 1,
            updated_at: 2,
            definition: definition(vec![complete]).normalized(),
        });
        let unique = format!(
            "folia-smart-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos())
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let store = crate::Store::at(&dir);
        store.save(&lists).expect("save v2 fixture");
        let path = dir.join(SmartPlaylists::FILE);
        let text = std::fs::read_to_string(&path).expect("read fixture").replacen(
            "schema_version = 2",
            "schema_version = 1",
            1,
        );
        std::fs::write(&path, text).expect("write v1 fixture");

        let migrated = SmartPlaylists::load(&store).expect("migrate");
        assert_eq!(migrated, lists);
        let direct: SmartPlaylists = store.load().expect("v2 after migration");
        assert_eq!(direct, lists);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn smart_playlist_toml_round_trips() {
        let mut lists = SmartPlaylists::default();
        let mut complete = rule(RuleField::Artist, RuleOp::Contains);
        complete.text = "Artist".to_owned();
        lists.upsert(SmartPlaylist {
            id: "smart-1".to_owned(),
            created_at: 1,
            updated_at: 2,
            definition: definition(vec![complete]).normalized(),
        });
        let Ok(text) = toml::to_string(&lists) else {
            assert!(false, "serialize");
            return;
        };
        let decoded = toml::from_str::<SmartPlaylists>(&text);
        assert!(matches!(decoded, Ok(decoded) if decoded == lists));
    }
}
