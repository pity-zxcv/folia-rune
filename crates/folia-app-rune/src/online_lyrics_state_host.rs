//! Persistent per-song online-lyrics state — upstream `utils/onlineLyricsState.ts`'s storage
//! half. The pure decisions live in `folia_omni::online_lyrics_state`; this host keeps the JSON
//! document per song next to the lyric cache (`<cache dir>/lyrics/<provider>_<id>.state.json`),
//! same corruption-as-miss rules as the lyric cache. The override lyrics themselves are not
//! duplicated into the state document: upstream's `onlineOverrideLyrics` payload is the lyric
//! cache file this port already writes, and `resolve_online_lyrics` reads it back through the
//! cache — documented divergence from upstream's single-document layout, same observable behavior.

use std::path::{Path, PathBuf};

use folia_core::Track;
use serde_json::{Value, json};

fn key_of(track: &Track) -> Option<String> {
    let online = track.online.as_ref()?;
    let sanitize = |text: &str| -> String {
        text.chars().map(|ch| if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') { ch } else { '_' }).collect()
    };
    let id = sanitize(&online.id);
    if id.is_empty() {
        return None;
    }
    Some(format!("{}_{id}", sanitize(&online.provider)))
}

pub fn state_path(cache_dir: &Path, track: &Track) -> Option<PathBuf> {
    Some(cache_dir.join("lyrics").join(format!("{}.state.json", key_of(track)?)))
}

pub fn load_online_lyrics_state(cache_dir: &Path, track: &Track) -> Option<Value> {
    let path = state_path(cache_dir, track)?;
    let bytes = std::fs::read(path).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    value.as_object()?;
    Some(value)
}

pub fn save_online_lyrics_state(cache_dir: &Path, track: &Track, state: &Value) -> Option<PathBuf> {
    let path = state_path(cache_dir, track)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok()?;
    }
    std::fs::write(&path, serde_json::to_vec(state).ok()?).ok()?;
    Some(path)
}

/// Whether the stored selection is authoritative — upstream's gate on running auto-match at all:
/// an imported file or a recorded online override means the listener (or a concluded match)
/// already decided this song.
pub fn has_authoritative_selection(state: Option<&Value>) -> bool {
    let Some(state) = state else { return false };
    let imported = state.get("lyricsSource").and_then(Value::as_str) == Some("imported");
    let override_marked = state.get("hasOnlineOverride").is_some_and(|value| {
        match value {
            Value::Bool(value) => *value,
            Value::Number(number) => number.as_f64() != Some(0.0),
            Value::String(text) => !text.is_empty(),
            Value::Null => false,
            _ => true,
        }
    });
    imported || override_marked
}

/// The state recorded when an auto-match lands: upstream's override write — the song id and
/// source of the match, the override flag, and the pure-music verdict when concluded. The
/// override lyrics payload goes to the lyric cache file by the caller.
pub fn matched_state(source: &str, song_id: &str, provider_platform: Option<&str>) -> Value {
    json!({
        "lyricsSource": "online",
        "matchedSongId": song_id,
        "hasOnlineOverride": true,
        "matchedLyricsSource": source,
        "matchedLyricsProviderPlatform": provider_platform.map(Value::from).unwrap_or(Value::Null),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::OnlineId;

    fn track() -> Track {
        Track {
            online: Some(OnlineId { provider: "netease".to_owned(), id: "1409311773".to_owned() }),
            ..Track::default()
        }
    }

    #[test]
    fn roundtrip_miss_and_corruption() {
        let dir = std::env::temp_dir().join(format!("folia-lyric-state-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(load_online_lyrics_state(&dir, &track()).is_none());
        let state = matched_state("amll", "1409311773", Some("ncm"));
        save_online_lyrics_state(&dir, &track(), &state).expect("write");
        let loaded = load_online_lyrics_state(&dir, &track()).expect("roundtrip");
        assert_eq!(loaded.get("matchedLyricsSource").and_then(Value::as_str), Some("amll"));
        assert!(has_authoritative_selection(Some(&loaded)));
        assert!(has_authoritative_selection(Some(&json!({"lyricsSource":"imported"}))));
        assert!(!has_authoritative_selection(Some(&json!({"lyricsSource":"online"}))));
        assert!(!has_authoritative_selection(None));
        std::fs::write(state_path(&dir, &track()).unwrap(), b"junk").unwrap();
        assert!(load_online_lyrics_state(&dir, &track()).is_none(), "corruption is a miss");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
