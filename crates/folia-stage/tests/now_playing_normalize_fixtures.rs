use folia_stage::{NowPlayingLyricPayload, NowPlayingTrackSnapshot, normalize_now_playing_lyric, normalize_now_playing_track};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/now-playing-normalize-fixture.json")).unwrap()
}

fn track_json(track: &NowPlayingTrackSnapshot) -> Value {
    json!({
        "id": track.id,
        "title": track.title,
        "artist": track.artist,
        "album": track.album,
        "coverUrl": track.cover_url,
        "durationMs": track.duration_ms,
    })
}

fn lyric_json(lyric: &NowPlayingLyricPayload) -> Value {
    json!({
        "source": lyric.source,
        "title": lyric.title,
        "artist": lyric.artist,
        "durationMs": lyric.duration_ms,
        "hasLyric": lyric.has_lyric,
        "hasTranslatedLyric": lyric.has_translated_lyric,
        "hasKaraokeLyric": lyric.has_karaoke_lyric,
        "lrc": lyric.lrc,
        "translatedLyric": lyric.translated_lyric,
        "karaokeLyric": lyric.karaoke_lyric,
    })
}

#[test]
fn now_playing_normalization_matches_upstream_fixture() {
    let fixture = fixture();
    for (index, row) in fixture["tracks"].as_array().unwrap().iter().enumerate() {
        let actual = normalize_now_playing_track(&row["input"]).as_ref().map(track_json).unwrap_or(Value::Null);
        assert_eq!(actual, row["output"], "track row {index}");
    }
    for (index, row) in fixture["lyrics"].as_array().unwrap().iter().enumerate() {
        let actual = normalize_now_playing_lyric(&row["input"]).as_ref().map(lyric_json).unwrap_or(Value::Null);
        assert_eq!(actual, row["output"], "lyric row {index}");
    }
}
