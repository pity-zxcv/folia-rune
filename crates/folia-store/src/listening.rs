// Listening history: durable plays, stream aggregation and the position-delta recorder.

use std::collections::HashMap;

use folia_core::{ArtistRef, Track};
use serde::{Deserialize, Serialize};

use crate::Domain;

/// Plays shorter than this are not stored at all.
pub const MIN_PLAY_MS: i64 = 1_000;
/// A play counts as a stream once this much real audio was heard...
pub const STREAM_MS: i64 = 30_000;
/// ...or, for tracks shorter than this, once half of the track was heard.
pub const SHORT_TRACK_MS: i64 = 60_000;
/// Sampling jitter allowance: the position may gain 1/40 more than the wall clock.
const CLOCK_JITTER_DIV: i64 = 40;
/// Most credited for the unobserved audio just before a backward jump or a track change.
const GAP_CREDIT_MS: i64 = 5_000;
/// A jump back into the first ten seconds from further on starts a new play.
const RESTART_MS: i64 = 10_000;
/// Newest plays kept in `listening.toml`.
pub const MAX_PLAYS: usize = 10_000;

/// Whether a play counts as a stream. This is ShadeTube's rule: 30 seconds, or half of a short track.
pub fn counts_as_stream(listened_ms: i64, duration_ms: i64) -> bool {
    if duration_ms > 0 && duration_ms < SHORT_TRACK_MS {
        listened_ms >= duration_ms / 2
    } else {
        listened_ms >= STREAM_MS
    }
}

/// The track metadata a play keeps. Stats group by names, so a song heard locally and online is one entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListenTrack {
    pub id: String,
    pub title: String,
    pub artists: Vec<ArtistRef>,
    pub album_id: String,
    pub album: String,
    pub cover_url: String,
    pub duration_ms: i64,
}

impl ListenTrack {
    pub fn of(track: &Track) -> Self {
        let artists = track
            .online_info
            .as_ref()
            .filter(|info| !info.artists.is_empty())
            .map(|info| info.artists.clone())
            .or_else(|| track.artist.as_ref().map(|artist| vec![ArtistRef { id: String::new(), name: artist.clone() }]))
            .unwrap_or_default();
        let id = track.online.as_ref().map_or_else(
            || if track.id == 0 { String::new() } else { format!("local:{}", track.id) },
            |online| format!("{}:{}", online.provider, online.id),
        );
        Self {
            id,
            title: track.title.clone(),
            artists,
            album_id: track.online_info.as_ref().map_or_else(String::new, |info| info.album_id.clone()),
            album: track.album.clone().unwrap_or_default(),
            cover_url: track.cover_url.clone().unwrap_or_default(),
            duration_ms: duration_ms(track.duration),
        }
    }

    fn first_artist(&self) -> &str {
        self.artists.first().map_or("", |artist| artist.name.as_str())
    }
}

fn duration_ms(seconds: f64) -> i64 {
    if seconds.is_finite() && seconds > 0.0 { (seconds * 1000.0).round() as i64 } else { 0 }
}

fn position_ms(seconds: f64) -> i64 {
    if seconds.is_finite() && seconds > 0.0 { (seconds * 1000.0).round() as i64 } else { 0 }
}

/// One finished play: when it started and how much real audio was heard. Pauses, buffering and seeks add nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListenEvent {
    pub track: ListenTrack,
    pub started_at: i64,
    pub listened_ms: i64,
}

impl Default for ListenEvent {
    fn default() -> Self {
        Self { track: ListenTrack::default(), started_at: 0, listened_ms: 0 }
    }
}

/// Durable listening history in `listening.toml`, atomically written like every settings domain.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListeningHistory {
    pub events: Vec<ListenEvent>,
}

impl Domain for ListeningHistory {
    const FILE: &'static str = "listening.toml";
    const SCHEMA_VERSION: u32 = 1;
}

impl ListeningHistory {
    /// Stores a finished play, keeping the list time ordered and bounded.
    pub fn record(&mut self, event: ListenEvent) {
        if event.listened_ms < MIN_PLAY_MS {
            return;
        }
        let at = self.events.partition_point(|existing| existing.started_at <= event.started_at);
        self.events.insert(at, event);
        if self.events.len() > MAX_PLAYS {
            let extra = self.events.len() - MAX_PLAYS;
            self.events.drain(..extra);
        }
    }

    /// Aggregates a period ending at `now`; `current` is the play still in progress, provisionally.
    pub fn summarize(
        &self,
        period: StatsPeriod,
        now: i64,
        current: Option<&ListenEvent>,
        top_n: usize,
        recent_n: usize,
    ) -> StatsSummary {
        let start = match period {
            StatsPeriod::Week => now.saturating_sub(7 * 86_400),
            StatsPeriod::Month => now.saturating_sub(30 * 86_400),
            StatsPeriod::All => i64::MIN,
        };
        let mut summary = StatsSummary::default();
        let mut tally = Tally::default();
        let mut first = i64::MAX;
        let mut recent = Vec::new();
        let mut add = |event: &ListenEvent| {
            if event.listened_ms < MIN_PLAY_MS || event.started_at < start {
                return;
            }
            first = first.min(event.started_at);
            tally.listen(event);
            if counts_as_stream(event.listened_ms, event.track.duration_ms) {
                recent.push(event.clone());
            }
        };
        for event in &self.events {
            add(event);
        }
        if let Some(event) = current {
            add(event);
        }

        summary.period_start = match period {
            StatsPeriod::All if first != i64::MAX => first,
            StatsPeriod::All => 0,
            _ => start,
        };
        summary.listened_ms = tally.listened_ms;
        summary.streams = tally.streams;
        summary.top_tracks = tally.top_tracks(top_n);
        summary.top_artists = tally.top_artists(top_n);
        summary.top_albums = tally.top_albums(top_n);
        summary.distinct_tracks = tally.tracks.values().filter(|acc| acc.streams > 0).count();
        summary.distinct_artists = tally.artists.values().filter(|acc| acc.streams > 0).count();
        recent.sort_by(|a, b| b.started_at.cmp(&a.started_at).then_with(|| b.listened_ms.cmp(&a.listened_ms)));
        summary.recent = recent
            .into_iter()
            .take(recent_n)
            .map(|event| StatsPlay {
                track: event.track.clone(),
                started_at: event.started_at,
                listened_ms: event.listened_ms,
            })
            .collect();
        summary
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatsPeriod {
    Week,
    Month,
    All,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatsSummary {
    pub period_start: i64,
    pub listened_ms: i64,
    pub streams: u32,
    pub distinct_tracks: usize,
    pub distinct_artists: usize,
    pub top_tracks: Vec<StatsTrack>,
    pub top_artists: Vec<StatsArtist>,
    pub top_albums: Vec<StatsAlbum>,
    pub recent: Vec<StatsPlay>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatsTrack {
    pub track: ListenTrack,
    pub streams: u32,
    pub listened_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatsArtist {
    pub id: String,
    pub name: String,
    pub streams: u32,
    pub listened_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatsAlbum {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub streams: u32,
    pub listened_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatsPlay {
    pub track: ListenTrack,
    pub started_at: i64,
    pub listened_ms: i64,
}

#[derive(Default)]
struct Tally {
    listened_ms: i64,
    streams: u32,
    tracks: HashMap<String, ItemAcc<ListenTrack>>,
    artists: HashMap<String, ItemAcc<(String, String)>>,
    albums: HashMap<String, ItemAcc<(String, String, String)>>,
}

#[derive(Clone, Default)]
struct ItemAcc<T> {
    value: Option<T>,
    streams: u32,
    ms: i64,
    last: i64,
}

impl<T> ItemAcc<T> {
    fn bump(&mut self, value: T, event: &ListenEvent) {
        self.value.get_or_insert(value);
        self.streams += 1;
        self.ms += event.listened_ms;
        self.last = self.last.max(event.started_at);
    }
}

impl Tally {
    fn listen(&mut self, event: &ListenEvent) {
        self.listened_ms += event.listened_ms;
        if !counts_as_stream(event.listened_ms, event.track.duration_ms) {
            return;
        }
        self.streams += 1;
        let track_key = group_key(&event.track.title, event.track.first_artist());
        self.tracks.entry(track_key).or_default().bump(event.track.clone(), event);
        for artist in &event.track.artists {
            let name = artist.name.trim();
            if !name.is_empty() {
                let key = fold(name);
                self.artists.entry(key).or_default().bump((artist.id.clone(), name.to_owned()), event);
            }
        }
        let album = event.track.album.trim();
        if !album.is_empty() {
            let key = group_key(album, event.track.first_artist());
            let value = (event.track.album_id.clone(), album.to_owned(), event.track.first_artist().to_owned());
            self.albums.entry(key).or_default().bump(value, event);
        }
    }

    fn order<'a, T: Clone + 'a>(items: impl Iterator<Item = &'a ItemAcc<T>>) -> Vec<(T, u32, i64)> {
        let mut items: Vec<_> =
            items.filter_map(|acc| acc.value.clone().map(|value| (value, acc.streams, acc.ms, acc.last))).collect();
        items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.cmp(&a.2)).then_with(|| b.3.cmp(&a.3)));
        items.into_iter().map(|(value, streams, ms, _)| (value, streams, ms)).collect()
    }

    fn top_tracks(&self, top_n: usize) -> Vec<StatsTrack> {
        Self::order(self.tracks.values())
            .into_iter()
            .take(top_n)
            .map(|(track, streams, listened_ms)| StatsTrack { track, streams, listened_ms })
            .collect()
    }

    fn top_artists(&self, top_n: usize) -> Vec<StatsArtist> {
        Self::order(self.artists.values())
            .into_iter()
            .take(top_n)
            .map(|((id, name), streams, listened_ms)| StatsArtist { id, name, streams, listened_ms })
            .collect()
    }

    fn top_albums(&self, top_n: usize) -> Vec<StatsAlbum> {
        Self::order(self.albums.values())
            .into_iter()
            .take(top_n)
            .map(|((id, name, artist), streams, listened_ms)| StatsAlbum { id, name, artist, streams, listened_ms })
            .collect()
    }
}

fn fold(text: &str) -> String {
    text.trim().to_lowercase()
}

fn group_key(name: &str, artist: &str) -> String {
    format!("{}\n{}", fold(name), fold(artist))
}

/// A position-delta recorder for one current track. Wall time is a monotonic millisecond clock supplied by the caller.
#[derive(Default)]
pub struct ListenSession {
    current: Option<CurrentListen>,
}

struct CurrentListen {
    identity: String,
    track: ListenTrack,
    started_at: i64,
    listened_ms: i64,
    last_position_ms: i64,
    last_wall_ms: u64,
    last_playing: bool,
}

impl ListenSession {
    pub fn active(&self) -> bool {
        self.current.is_some()
    }

    /// The unfinished play, for display in statistics; nothing under one second is offered.
    pub fn current_event(&self) -> Option<ListenEvent> {
        let current = self.current.as_ref()?;
        (current.listened_ms >= MIN_PLAY_MS).then(|| ListenEvent {
            track: current.track.clone(),
            started_at: current.started_at,
            listened_ms: current.listened_ms,
        })
    }

    /// Samples the current track. The returned event is finished because the track changed or restarted.
    pub fn observe(
        &mut self,
        track: &Track,
        position_seconds: f64,
        duration_seconds: f64,
        playing: bool,
        wall_ms: u64,
        unix_now: i64,
    ) -> Option<ListenEvent> {
        let position = position_ms(position_seconds);
        let duration = duration_ms(duration_seconds);
        let identity = identity_of(track);
        let same = self.current.as_ref().is_some_and(|current| current.identity == identity);

        let finished = if same { None } else { self.finish(wall_ms) };
        if !same {
            self.current = Some(CurrentListen {
                identity,
                track: ListenTrack::of(track),
                started_at: unix_now,
                listened_ms: 0,
                last_position_ms: position,
                last_wall_ms: wall_ms,
                last_playing: playing,
            });
        }
        let current = self.current.as_mut()?;
        if duration > 0 {
            current.track.duration_ms = duration;
        }
        let delta = position - current.last_position_ms;
        let elapsed = wall_ms.saturating_sub(current.last_wall_ms) as i64;
        if playing || current.last_playing {
            if delta > 0 {
                // Audio cannot outrun the wall clock; the excess is a seek, not listening.
                current.listened_ms += delta.min(elapsed + elapsed / CLOCK_JITTER_DIV);
            } else if delta < 0 {
                // The samples before a backward jump still played; bound the gap they cover.
                current.listened_ms += elapsed.min(GAP_CREDIT_MS);
            }
        }
        let restart = delta < 0 && position < RESTART_MS && current.last_position_ms - position > RESTART_MS;
        current.last_position_ms = position;
        current.last_wall_ms = wall_ms;
        current.last_playing = playing;
        if restart {
            let finished_play = (current.listened_ms >= MIN_PLAY_MS).then(|| ListenEvent {
                track: current.track.clone(),
                started_at: current.started_at,
                listened_ms: current.listened_ms,
            });
            current.started_at = unix_now;
            current.listened_ms = 0;
            return finished_play.or(finished);
        }
        finished
    }

    /// Ends the current play, crediting the bounded tail since the last sample.
    pub fn finish(&mut self, wall_ms: u64) -> Option<ListenEvent> {
        let mut current = self.current.take()?;
        if current.last_playing {
            let mut tail = (wall_ms.saturating_sub(current.last_wall_ms) as i64).min(GAP_CREDIT_MS).max(0);
            if current.track.duration_ms > 0 {
                tail = tail.min((current.track.duration_ms - current.last_position_ms).max(0));
            }
            current.listened_ms += tail;
        }
        (current.listened_ms >= MIN_PLAY_MS).then(|| ListenEvent {
            track: current.track,
            started_at: current.started_at,
            listened_ms: current.listened_ms,
        })
    }
}

fn identity_of(track: &Track) -> String {
    if let Some(online) = &track.online {
        return format!("online:{}:{}", online.provider, online.id);
    }
    if track.id != 0 {
        return format!("local:{}", track.id);
    }
    format!("file:{}:{}", track.title, track.artist.as_deref().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, title: &str, artist: &str, album: &str, duration_ms: i64) -> ListenTrack {
        ListenTrack {
            id: id.to_owned(),
            title: title.to_owned(),
            artists: vec![ArtistRef { id: format!("artist:{artist}"), name: artist.to_owned() }],
            album_id: format!("album:{album}"),
            album: album.to_owned(),
            cover_url: String::new(),
            duration_ms,
        }
    }

    fn event(track: ListenTrack, started_at: i64, listened_ms: i64) -> ListenEvent {
        ListenEvent { track, started_at, listened_ms }
    }

    fn core_track(id: i64, title: &str, artist: &str, duration: f64) -> Track {
        Track { id, title: title.to_owned(), artist: Some(artist.to_owned()), duration, ..Track::default() }
    }

    #[test]
    fn history_toml_round_trips() {
        let mut history = ListeningHistory::default();
        history.record(event(track("one", "Song", "Artist", "Album", 180_000), 123, 31_000));
        let Ok(encoded) = toml::to_string(&history) else {
            assert!(false, "history should serialize");
            return;
        };
        let decoded = toml::from_str::<ListeningHistory>(&encoded);
        assert!(matches!(decoded, Ok(decoded) if decoded == history), "round trip failed");
    }

    #[test]
    fn stream_thresholds_follow_shadetube() {
        assert!(!counts_as_stream(29_999, 180_000));
        assert!(counts_as_stream(30_000, 180_000));
        assert!(counts_as_stream(20_000, 40_000));
        assert!(!counts_as_stream(19_999, 40_000));
        assert!(!counts_as_stream(29_999, 0));
    }

    #[test]
    fn aggregates_windows_totals_and_recent_streams() {
        let now = 1_000_000;
        let song = track("one", "Song", "Artist", "Album", 180_000);
        let mut history = ListeningHistory::default();
        history.record(event(song.clone(), now - 8 * 86_400, 90_000));
        history.record(event(song.clone(), now - 2 * 86_400, 31_000));
        history.record(event(song.clone(), now - 86_400, 10_000));

        let week = history.summarize(StatsPeriod::Week, now, None, 10, 10);
        assert_eq!(week.listened_ms, 41_000);
        assert_eq!(week.streams, 1);
        assert_eq!(week.top_tracks.len(), 1);
        assert_eq!(week.recent.len(), 1);
        assert_eq!(week.recent[0].listened_ms, 31_000);

        let all = history.summarize(StatsPeriod::All, now, None, 10, 10);
        assert_eq!(all.listened_ms, 131_000);
        assert_eq!(all.streams, 2);
        assert_eq!(all.period_start, now - 8 * 86_400);

        let month = history.summarize(StatsPeriod::Month, now, None, 10, 10);
        assert_eq!(month.streams, 2);
    }

    #[test]
    fn top_lists_merge_metadata_and_order_by_streams_time_recency() {
        let now = 1_000_000;
        let alpha = track("netease:1", "Alpha", "Artist A", "Records", 180_000);
        let mut alpha_local = track("local:9", "alpha", "artist a", "Records", 180_000);
        alpha_local.artists[0].id.clear();
        let beta = track("two", "Beta", "Artist B", "Records", 180_000);
        let mut history = ListeningHistory::default();
        history.record(event(beta.clone(), now - 100, 35_000));
        history.record(event(alpha.clone(), now - 90, 31_000));
        history.record(event(alpha_local, now - 80, 32_000));

        let stats = history.summarize(StatsPeriod::All, now, None, 10, 10);
        assert_eq!(stats.top_tracks.len(), 2);
        assert_eq!(stats.top_tracks[0].track.title, "Alpha");
        assert_eq!(stats.top_tracks[0].streams, 2);
        assert_eq!(stats.top_tracks[0].listened_ms, 63_000);
        assert_eq!(stats.top_tracks[1].streams, 1);
        assert_eq!(stats.distinct_tracks, 2);
        assert_eq!(stats.distinct_artists, 2);
        assert_eq!(stats.top_artists[0].name, "Artist A");
        assert_eq!(stats.top_albums[0].streams, 2);
    }

    #[test]
    fn top_n_limits_and_recent_is_newest_first() {
        let now = 100_000;
        let one = track("one", "One", "Artist", "Album", 180_000);
        let two = track("two", "Two", "Artist", "Album", 180_000);
        let mut history = ListeningHistory::default();
        history.record(event(one, now - 300, 31_000));
        history.record(event(two.clone(), now - 200, 35_000));
        history.record(event(two, now - 100, 32_000));

        let stats = history.summarize(StatsPeriod::All, now, None, 1, 2);
        assert_eq!(stats.top_tracks.len(), 1);
        assert_eq!(stats.top_tracks[0].track.title, "Two");
        assert_eq!(stats.recent.len(), 2);
        assert_eq!(stats.recent[0].started_at, now - 100);
        assert_eq!(stats.recent[1].started_at, now - 200);
    }

    #[test]
    fn skips_count_toward_time_but_not_streams_or_tops() {
        let now = 10_000;
        let short = track("one", "Skip", "Artist", "Album", 180_000);
        let mut history = ListeningHistory::default();
        history.record(event(short, now - 10, 29_000));
        let stats = history.summarize(StatsPeriod::All, now, None, 10, 10);
        assert_eq!(stats.listened_ms, 29_000);
        assert_eq!(stats.streams, 0);
        assert!(stats.top_tracks.is_empty());
        assert!(stats.recent.is_empty());
    }

    #[test]
    fn recorder_counts_real_position_and_not_seeks_or_pauses() {
        let track = core_track(1, "Song", "Artist", 180.0);
        let mut session = ListenSession::default();
        assert!(session.observe(&track, 0.0, 180.0, true, 0, 100).is_none());
        assert!(session.observe(&track, 10.0, 180.0, true, 10_000, 100).is_none());
        assert!(session.observe(&track, 10.0, 180.0, false, 20_000, 100).is_none());
        assert!(session.observe(&track, 15.0, 180.0, true, 30_000, 100).is_none());
        assert!(session.observe(&track, 80.0, 180.0, true, 31_000, 100).is_none());
        let finished = session.finish(32_000);
        let finished = finished.as_ref().map_or(0, |event| event.listened_ms);
        // Continuous audio plus the bounded wall-clock run-up to the seek; the 65 second jump itself is excluded.
        assert!((16_900..=17_100).contains(&finished), "listened {finished}");
    }

    #[test]
    fn recorder_restart_finishes_the_previous_play() {
        let track = core_track(1, "Song", "Artist", 180.0);
        let mut session = ListenSession::default();
        assert!(session.observe(&track, 0.0, 180.0, true, 0, 100).is_none());
        assert!(session.observe(&track, 20.0, 180.0, true, 20_000, 100).is_none());
        let restarted = session.observe(&track, 1.0, 180.0, true, 21_000, 121);
        assert!(restarted.is_some_and(|event| event.listened_ms >= 20_000));
        let current = session.current_event();
        assert!(current.is_none());
    }
}
