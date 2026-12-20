//! Persistent playback lyric cache for online tracks — the cache-write/read half of upstream's
//! online-lyrics state layer. Upstream caches the lyric data of a song so a replay shows lyrics
//! immediately while the providers answer; the port keys the cache on the song's online identity
//! (`<provider>/<id>`, after upstream's per-song keying) and stores the parsed document as JSON,
//! one file per song under `<cache dir>/lyrics/`. Corruption and schema drift are a miss, never
//! an error — the providers simply answer again.

use std::path::{Path, PathBuf};

use folia_core::{Lyrics, Track};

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

pub fn lyric_cache_path(cache_dir: &Path, track: &Track) -> Option<PathBuf> {
    Some(cache_dir.join("lyrics").join(format!("{}.json", key_of(track)?)))
}

/// The cached lyrics of a song when the file exists and parses; anything else is a cache miss.
pub fn read_cached_lyrics(cache_dir: &Path, track: &Track) -> Option<Lyrics> {
    let path = lyric_cache_path(cache_dir, track)?;
    let bytes = std::fs::read(path).ok()?;
    let lyrics: Lyrics = serde_json::from_slice(&bytes).ok()?;
    // An empty document is no better than no cache: the fetch path would run anyway.
    if lyrics.lines.is_empty() {
        return None;
    }
    Some(lyrics)
}

/// Writes the landed lyrics; returns the path written so the caller can log or test it.
/// Failures are silent upstream-style: a cache that cannot write degrades to a fetch per play.
pub fn write_cached_lyrics(cache_dir: &Path, track: &Track, lyrics: &Lyrics) -> Option<PathBuf> {
    if lyrics.lines.is_empty() {
        return None;
    }
    let path = lyric_cache_path(cache_dir, track)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok()?;
    }
    let bytes = serde_json::to_vec(lyrics).ok()?;
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::{Line, OnlineId};

    fn track(provider: &str, id: &str) -> Track {
        Track {
            online: Some(OnlineId { provider: provider.to_owned(), id: id.to_owned() }),
            ..Track::default()
        }
    }

    fn lyrics() -> Lyrics {
        Lyrics { lines: vec![Line { text: "hello".to_owned(), start: 1.0, end: 2.0, ..Line::default() }], ..Lyrics::default() }
    }

    #[test]
    fn roundtrip_and_miss_semantics() {
        let dir = std::env::temp_dir().join(format!("folia-lyric-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let song = track("netease", "1409311773");
        assert!(read_cached_lyrics(&dir, &song).is_none(), "no file is a miss");
        let path = write_cached_lyrics(&dir, &song, &lyrics()).expect("write succeeds");
        assert!(path.exists());
        let read = read_cached_lyrics(&dir, &song).expect("roundtrip hits");
        assert_eq!(read.lines.len(), 1);
        assert_eq!(read.lines[0].text, "hello");
        assert!((read.lines[0].start - 1.0).abs() < 1e-9);
        // Corruption is a miss, not an error.
        std::fs::write(&path, b"not json").unwrap();
        assert!(read_cached_lyrics(&dir, &song).is_none());
        // Empty lyrics are never written.
        assert!(write_cached_lyrics(&dir, &song, &Lyrics::default()).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keys_distinguish_providers_and_songs() {
        let dir = Path::new("x");
        assert_ne!(lyric_cache_path(dir, &track("netease", "1")), lyric_cache_path(dir, &track("qq", "1")));
        assert_ne!(lyric_cache_path(dir, &track("netease", "1")), lyric_cache_path(dir, &track("netease", "2")));
        // Unsafe characters flatten instead of escaping the directory.
        let path = lyric_cache_path(dir, &track("netease", "../evil")).unwrap();
        assert!(path.parent().unwrap().ends_with("lyrics"), "{path:?}");
        // A local track has no cache identity.
        assert!(lyric_cache_path(dir, &Track::default()).is_none());
    }
}
