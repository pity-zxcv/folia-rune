// Personal star ratings: durable per-track metadata independent of platform likes.

use serde::{Deserialize, Serialize};

use crate::Domain;

pub const MIN_STARS: u8 = 1;
pub const MAX_STARS: u8 = 5;

/// One track's rating. `key` is `local:<library id>` for files in the local index, or `<provider>:<song id>` for
/// an online track; `updated_at` is unix seconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackRating {
    pub key: String,
    pub stars: u8,
    pub updated_at: i64,
}

impl Default for TrackRating {
    fn default() -> Self {
        Self { key: String::new(), stars: 0, updated_at: 0 }
    }
}

/// The ratings saved in `ratings.toml`. Ratings are personal metadata and deliberately separate from the binary
/// liked-songs list: references in both porting targets model likes, loves and stars as booleans, not as ratings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackRatings {
    pub tracks: Vec<TrackRating>,
}

impl Domain for TrackRatings {
    const FILE: &'static str = "ratings.toml";
    const SCHEMA_VERSION: u32 = 1;
}

impl TrackRatings {
    /// The track's stars, or `None` when unrated. Invalid persisted rows are ignored.
    pub fn get(&self, key: &str) -> Option<u8> {
        self.tracks.iter().find(|entry| entry.key == key).and_then(|entry| valid_stars(entry.stars))
    }

    /// Sets or clears a rating; returns whether the stored value changed. Values outside 1-5 are refused.
    pub fn set(&mut self, key: &str, stars: Option<u8>, updated_at: i64) -> bool {
        if key.trim().is_empty() || stars.is_some_and(|stars| valid_stars(stars).is_none()) {
            return false;
        }
        match self.tracks.iter().position(|entry| entry.key == key) {
            Some(index) => match stars {
                Some(stars) if self.tracks[index].stars == stars => false,
                Some(stars) => {
                    self.tracks[index].stars = stars;
                    self.tracks[index].updated_at = updated_at;
                    true
                }
                None => {
                    self.tracks.remove(index);
                    true
                }
            },
            None => {
                let Some(stars) = stars else { return false };
                self.tracks.push(TrackRating { key: key.to_owned(), stars, updated_at });
                true
            }
        }
    }

    /// Drops malformed rows and duplicate keys, keeping the newest duplicate.
    pub fn normalized(mut self) -> Self {
        let mut out = Vec::new();
        for entry in self.tracks {
            if entry.key.trim().is_empty() || valid_stars(entry.stars).is_none() {
                continue;
            }
            if let Some(existing) = out.iter_mut().find(|existing: &&mut TrackRating| existing.key == entry.key) {
                if entry.updated_at >= existing.updated_at {
                    *existing = entry;
                }
            } else {
                out.push(entry);
            }
        }
        self.tracks = out;
        self
    }
}

fn valid_stars(stars: u8) -> Option<u8> {
    (MIN_STARS..=MAX_STARS).contains(&stars).then_some(stars)
}

/// The stable identity a rating belongs to. Local files outside the library index have id zero and cannot be rated.
pub fn rating_key(track: &folia_core::Track) -> Option<String> {
    if let Some(online) = &track.online {
        return Some(format!("{}:{}", online.provider, online.id));
    }
    (track.id > 0).then(|| format!("local:{}", track.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratings_set_get_clear_and_validate() {
        let mut ratings = TrackRatings::default();
        assert!(ratings.set("local:7", Some(4), 100));
        assert_eq!(ratings.get("local:7"), Some(4));
        assert!(!ratings.set("local:7", Some(4), 200));
        assert!(ratings.set("local:7", Some(5), 200));
        assert_eq!(ratings.get("local:7"), Some(5));
        assert!(!ratings.set("local:7", Some(0), 300));
        assert!(!ratings.set("local:7", Some(6), 300));
        assert!(ratings.set("local:7", None, 300));
        assert_eq!(ratings.get("local:7"), None);
    }

    #[test]
    fn ratings_toml_round_trip() {
        let mut ratings = TrackRatings::default();
        ratings.set("local:7", Some(4), 100);
        ratings.set("netease:abc", Some(5), 200);
        let text = toml::to_string(&ratings).expect("serialize");
        let back: TrackRatings = toml::from_str(&text).expect("parse");
        assert_eq!(back, ratings);
    }

    #[test]
    fn ratings_normalization_drops_bad_rows_and_keeps_newest_duplicate() {
        let ratings = TrackRatings {
            tracks: vec![
                TrackRating { key: "a".to_owned(), stars: 2, updated_at: 1 },
                TrackRating { key: "bad".to_owned(), stars: 0, updated_at: 2 },
                TrackRating { key: "a".to_owned(), stars: 5, updated_at: 3 },
                TrackRating { key: String::new(), stars: 4, updated_at: 4 },
            ],
        }
        .normalized();
        assert_eq!(ratings.tracks.len(), 1);
        assert_eq!(ratings.get("a"), Some(5));
    }
}
