//! Durable recent-plays store (`recent_plays.toml`) — the recording half of
//! upstream recentPlays.ts: per-scope song lists, newest first, note/forget
//! semantics verbatim. Single-library port: the only live scope is `#local:`.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::Domain;

pub const LOCAL_SCOPE: &str = "#local:";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentPlayEntry {
    pub key: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// Last played (ms); clamped to now on read upstream.
    pub at: i64,
    /// Last listening counted (0: never).
    pub heard_at: i64,
    /// (day, listenings) pairs, newest day first.
    #[serde(default)]
    pub days: Vec<(i64, i64)>,
    #[serde(default)]
    pub checked: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RecentPlays {
    /// scope key → entries newest-first.
    #[serde(default)]
    pub scopes: HashMap<String, Vec<RecentPlayEntry>>,
}

impl Domain for RecentPlays {
    const SCHEMA_VERSION: u32 = 1;
    const FILE: &'static str = "recent_plays.toml";
}

impl RecentPlays {
    /// `note` verbatim: record a play, counting a listening where handed in.
    /// Returns whether a listening was counted.
    pub fn note(
        &mut self,
        scope: &str,
        key: &str,
        title: &str,
        artist: Option<&str>,
        album: Option<&str>,
        now: i64,
        day: i64,
        listening: Option<(i64, bool)>, // (lengthMs, wentStraightOn)
    ) -> bool {
        let before = self.scopes.entry(scope.to_string()).or_default();
        before.retain(|play| folia_core::is_kept(play.at, now));
        let again_index = before.iter().position(|play| play.key == key);
        let is_counted = match listening {
            Some((length_ms, went_straight_on)) => {
                went_straight_on
                    || again_index
                        .map(|index| !folia_core::goes_on(before[index].heard_at, now, length_ms))
                        .unwrap_or(true)
            }
            None => false,
        };
        let previous = again_index.map(|index| before.remove(index));
        let entry = RecentPlayEntry {
            key: key.to_string(),
            title: title.to_string(),
            artist: artist.map(str::to_string),
            album: album.map(str::to_string),
            at: now,
            heard_at: if is_counted { now } else { previous.as_ref().map(|p| p.heard_at).unwrap_or(0) },
            days: if is_counted {
                folia_core::with_listening(previous.as_ref().map(|p| p.days.as_slice()).unwrap_or(&[]), day)
            } else {
                previous.as_ref().map(|p| p.days.clone()).unwrap_or_default()
            },
            checked: previous.as_ref().map(|p| p.checked).unwrap_or(false),
        };
        before.insert(0, entry);
        before.truncate(folia_core::MAX_RECENT_PLAYS);
        is_counted
    }

    /// `recentPlayRecordsOf`: the last seven days, newest first.
    pub fn recent_records(&self, scope: &str, now: i64) -> Vec<&RecentPlayEntry> {
        self.scopes
            .get(scope)
            .map(|plays| plays.iter().filter(|play| folia_core::is_recent(play.at, now)).collect())
            .unwrap_or_default()
    }

    /// `forgetPlays`: drop songs by key in a scope; returns how many.
    pub fn forget(&mut self, scope: &str, keys: &[String]) -> usize {
        let Some(plays) = self.scopes.get_mut(scope) else { return 0 };
        let before = plays.len();
        plays.retain(|play| !keys.iter().any(|key| key == &play.key));
        before - plays.len()
    }

    /// `replayedSongsOf` ordering — songs listened to more than once in the
    /// window, most weight first, ties by recency. Returns entry keys.
    pub fn replayed_keys(&self, scope: &str, now: i64, today: i64) -> Vec<String> {
        let Some(plays) = self.scopes.get(scope) else { return Vec::new() };
        let mut weighted: Vec<(f64, i64, &str)> = plays
            .iter()
            .filter(|play| folia_core::is_kept(play.at, now))
            .filter_map(|play| {
                let days = folia_core::counted_on(&play.days, today);
                if folia_core::listenings_in(&days) > 1 {
                    Some((folia_core::weight_of(&days, today), play.at, play.key.as_str()))
                } else {
                    None
                }
            })
            .collect();
        weighted.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then(b.1.cmp(&a.1)));
        weighted.into_iter().take(folia_core::MAX_REPLAYED_SONGS).map(|(_, _, key)| key.to_string()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_verbatim() {
        let mut plays = RecentPlays::default();
        let day0 = folia_core::day_of(10 * folia_core::HOUR_MS, 0);
        // A play, no listening.
        assert!(!plays.note(LOCAL_SCOPE, "k", "t", None, None, 10 * folia_core::HOUR_MS, day0, None));
        assert_eq!(plays.scopes[LOCAL_SCOPE][0].heard_at, 0);
        // A listening counts.
        let now = 11 * folia_core::HOUR_MS;
        assert!(plays.note(LOCAL_SCOPE, "k", "t", None, None, now, day0, Some((3 * 60_000, false))));
        // Another listening within the song's length does NOT count (goes on).
        let soon = now + 60_000;
        assert!(!plays.note(LOCAL_SCOPE, "k", "t", None, None, soon, day0, Some((3 * 60_000, false))));
        // … unless it went straight on.
        assert!(plays.note(LOCAL_SCOPE, "k", "t", None, None, soon, day0, Some((3 * 60_000, true))));
        let entry = &plays.scopes[LOCAL_SCOPE][0];
        assert_eq!(folia_core::listenings_in(&entry.days), 2);
    }

    #[test]
    fn replayed_ordering() {
        let mut plays = RecentPlays::default();
        let now = 100 * folia_core::DAY_MS;
        let today = folia_core::day_of(now, 0);
        // Song a: listened twice today. Song b: once. Only a replays.
        for _ in 0..2 {
            plays.note(LOCAL_SCOPE, "a", "a", None, None, now, today, Some((1, true)));
        }
        plays.note(LOCAL_SCOPE, "b", "b", None, None, now, today, Some((1, true)));
        let keys = plays.replayed_keys(LOCAL_SCOPE, now, today);
        assert_eq!(keys, vec!["a".to_string()]);
    }
}
