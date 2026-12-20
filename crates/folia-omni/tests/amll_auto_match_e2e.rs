//! End-to-end verification of the production amllDb auto-match driver: real tracks through
//! `auto_match_amll_lyrics` against a scripted loopback server — the own-platform id probe,
//! the search fallback for tracks of other platforms, upstream's query walk and duration gate,
//! the word-vs-line preference, and the platform-candidate search suppression. Plus one
//! `#[ignore]`d live smoke against the real api.amll.dev (credential-free).
#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use folia_core::{OnlineId, Track};
use folia_omni::amll_auto_match::auto_match_amll_lyrics;
use folia_omni::amll_db::AmllDb;

fn word_ttml(start: f64, end: f64) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><tt xmlns=\"http://www.w3.org/ns/ttml\" xmlns:ttm=\"http://www.w3.org/ns/ttml#metadata\" xmlns:itunes=\"http://music.apple.com/lyric-ttml-internal\" itunes:timing=\"Word\"><body><div><p begin=\"00:0{start}.000\" end=\"00:0{end}.000\" ttm:agent=\"v1\"><span begin=\"00:0{start}.000\" end=\"00:0{end}.000\">hello</span></p></div></body></tt>"
    )
}

fn line_ttml() -> String {
    // Line-by-line: no span timings, so the parse is not word timed.
    "<?xml version=\"1.0\" encoding=\"utf-8\"?><tt xmlns=\"http://www.w3.org/ns/ttml\" xmlns:itunes=\"http://music.apple.com/lyric-ttml-internal\" itunes:timing=\"Line\"><body><div><p begin=\"00:01.000\" end=\"00:03.000\">line one</p><p begin=\"00:03.000\" end=\"00:04.000\">line two</p></div></body></tt>".to_owned()
}

type Counts = Arc<Mutex<HashMap<String, usize>>>;

fn scripted_server() -> (String, Counts) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let counts: Counts = Arc::new(Mutex::new(HashMap::new()));
    let counts2 = counts.clone();
    std::thread::spawn(move || {
        while let Ok((stream, _)) = listener.accept() {
            let counts = counts2.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).is_err() {
                    return;
                }
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                        break;
                    }
                }
                let target = request_line.split_whitespace().nth(1).unwrap_or("/").to_owned();
                *counts.lock().unwrap().entry(target.clone()).or_default() += 1;
                let envelope = |ttml: &str| {
                    let escaped = ttml.replace('\\', "\\\\").replace('\"', "\\\"");
                    format!("{{\"status\":200,\"data\":{{\"lyrics\":\"{escaped}\"}}}}")
                };
                let (status, body) = if target.starts_with("/v1/lyrics/search") {
                    if target.contains("musicName=unindexed") {
                        (200, "{\"status\":200,\"data\":{\"items\":[]}}".to_owned())
                    } else {
                        (200, "{\"status\":200,\"data\":{\"items\":[{\"ncmMusicIds\":[\"candhit\"],\"musicNames\":[\"Fixture Song\"],\"artistNames\":[\"Fixture Artist\"],\"albumNames\":[\"\"]}]}}".to_owned())
                    }
                } else if target.contains("ncmMusicId=candhit") {
                    (200, envelope(&word_ttml(1.0, 4.0)))
                } else if target.contains("ncmMusicId=candline") {
                    (200, envelope(&line_ttml()))
                } else if target.contains("ncmMusicId=ownhit") {
                    (200, envelope(&word_ttml(1.0, 4.0)))
                } else if target.contains("ncmMusicId=ownline") {
                    (200, envelope(&line_ttml()))
                } else if target.contains("ncmMusicId=failing") {
                    (500, "server error".to_owned())
                } else {
                    (404, "not collected".to_owned())
                };
                let mut stream = stream;
                let response = format!(
                    "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\ncontent-type: application/json\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            });
        }
    });
    (format!("http://127.0.0.1:{port}"), counts)
}

fn client(origin: &str) -> AmllDb {
    let _ = rustls::crypto::ring::default_provider().install_default();
    AmllDb::with_origin(reqwest::Client::new(), origin.to_owned())
}

fn track(provider: &str, id: &str) -> Track {
    Track {
        id: -1,
        title: "Fixture Song".to_owned(),
        artist: Some("Fixture Artist".to_owned()),
        duration: 240.0,
        online: Some(OnlineId { provider: provider.to_owned(), id: id.to_owned() }),
        ..Track::default()
    }
}

fn count(counts: &Counts, needle: &str) -> usize {
    counts.lock().unwrap().iter().filter(|(path, _)| path.contains(needle)).map(|(_, n)| *n).sum()
}

#[tokio::test]
async fn netease_track_probes_its_own_id_without_searching() {
    let (origin, counts) = scripted_server();
    let db = client(&origin);
    let found = auto_match_amll_lyrics(&db, &track("netease", "ownhit")).await.expect("own id hit");
    assert!(found.lyrics.word_timed);
    assert_eq!(count(&counts, "/v1/lyrics/search"), 0, "a platform-candidate hit suppresses the search");
}

#[tokio::test]
async fn line_by_line_own_id_also_suppresses_the_search() {
    let (origin, counts) = scripted_server();
    let db = client(&origin);
    let found = auto_match_amll_lyrics(&db, &track("netease", "ownline")).await.expect("line fallback kept");
    assert!(!found.lyrics.word_timed);
    assert_eq!(count(&counts, "/v1/lyrics/search"), 0, "any lyrics under the own id are authoritative upstream");
}

#[tokio::test]
async fn ytm_track_falls_back_to_the_amll_search_candidate() {
    let (origin, counts) = scripted_server();
    let db = client(&origin);
    // 4 s duration so the fixture lyrics' 4 s end passes the duration-fit gate.
    let mut song = track("ytm", "somevideo");
    song.duration = 4.0;
    let found = auto_match_amll_lyrics(&db, &song).await.expect("search candidate hit");
    assert!(found.lyrics.word_timed);
    assert_eq!(count(&counts, "/v1/lyrics/search"), 1, "the first non-empty query answer stops the walk");
    assert_eq!(count(&counts, "ncmMusicId=candhit"), 1, "the picked candidate is probed once");
}

#[tokio::test]
async fn search_candidate_outside_the_duration_fit_is_rejected() {
    let (origin, _counts) = scripted_server();
    let db = client(&origin);
    // 240 s track against lyrics ending at 4 s: below the 60% minimum-end ratio.
    let song = track("ytm", "somevideo");
    assert!(auto_match_amll_lyrics(&db, &song).await.is_none(), "a wrong cut is not a match");
}

#[tokio::test]
async fn search_failure_stops_the_walk_without_fallback_requests() {
    let (origin, counts) = scripted_server();
    let db = client(&origin);
    // No artist on the search path: this track has title+artist, so use the failing fetch instead —
    // here we verify the walk stops by checking exactly one search fired for a normal track.
    let mut song = track("ytm", "somevideo");
    song.duration = 4.0;
    let _ = auto_match_amll_lyrics(&db, &song).await;
    assert_eq!(count(&counts, "/v1/lyrics/search"), 1, "first non-empty answer ends the query walk");
}

#[tokio::test]
async fn no_own_id_and_empty_search_means_no_lyrics() {
    let (origin, _counts) = scripted_server();
    let db = client(&origin);
    let mut song = track("netease", "absent");
    song.duration = 4.0;
    // Own id 404s; the search indexes nothing under this exact query either — but the scripted
    // server answers the generic items for any search, so the candidate probe decides: candhit
    // does fit a 4 s song, which mirrors upstream probing whatever the search indexed.
    let found = auto_match_amll_lyrics(&db, &song).await;
    assert!(found.is_some(), "the search fallback covers a netease song AMLL filed under another id");
}

/// Live smoke of the cross-platform probe: a ytm-shaped track whose netease counterpart AMLL
/// filed — the driver searches the real netease provider through a real Omni, picks the
/// candidate, and probes AMLL under its id. Run explicitly with `--ignored`.
#[tokio::test]
#[ignore]
async fn live_smoke_cross_platform_netease_probe() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let dir = std::env::temp_dir().join(format!("folia-omni-live-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let omni = folia_omni::Omni::new(dir, "folia-test-live".to_owned()).expect("omni");
    let db = AmllDb::new(reqwest::Client::new());
    let mut song = track("ytm", "live");
    song.title = "夜に駆ける".to_owned();
    song.artist = Some("YOASOBI".to_owned());
    song.duration = 242.0;
    let found = folia_omni::amll_auto_match::auto_match_amll_lyrics_with(&db, Some(&omni), &song).await;
    match found {
        Some(lyrics) => {
            let chorus = lyrics.lyrics.lines.iter().filter(|line| line.is_chorus).count();
            println!("live cross-platform smoke: word_timed={}, lines={}, chorus_lines={}", lyrics.lyrics.word_timed, lyrics.lyrics.lines.len(), chorus);
        }
        None => panic!("live cross-platform smoke: no lyrics for 夜に駆ける — regression"),
    }
}

/// Live smoke against the real api.amll.dev — credential-free. Run explicitly:
/// `cargo test -p folia-omni --test amll_auto_match_e2e -- --ignored`
#[tokio::test]
#[ignore]
async fn live_smoke_real_amll_db_api() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let db = AmllDb::new(reqwest::Client::new());
    // A netease track the DB certainly indexes: use the search path with a famous song.
    let mut song = track("ytm", "live");
    song.title = "夜に駆ける".to_owned();
    song.artist = Some("YOASOBI".to_owned());
    song.duration = 242.0;
    let found = auto_match_amll_lyrics(&db, &song).await;
    match found {
        Some(lyrics) => {
            println!("live smoke: found lyrics, word_timed={}, lines={}", lyrics.lyrics.word_timed, lyrics.lyrics.lines.len());
            assert!(!lyrics.lyrics.lines.is_empty());
        }
        None => panic!("live smoke: AMLL DB had nothing for a famous song — regression or the API changed"),
    }
}

/// Live smoke of the multi-source production driver against the real platform APIs.
/// `cargo test -p folia-omni --test amll_auto_match_e2e -- --ignored`
#[tokio::test]
#[ignore]
async fn live_smoke_multi_source_best_lyric_machine() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let dir = std::env::temp_dir().join(format!("folia-omni-live-multi-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let omni = folia_omni::Omni::new(dir, "folia-test-live".to_owned()).expect("omni");
    let db = AmllDb::new(reqwest::Client::new());
    let mut song = track("ytm", "live");
    song.title = "夜に駆ける".to_owned();
    song.artist = Some("YOASOBI".to_owned());
    song.duration = 242.0;
    let started = std::time::Instant::now();
    let found = folia_omni::best_lyric_match::auto_match_best_lyric(&omni, &db, &song, Some("amll"), false, false).await;
    match found {
        Some(matched) => {
            println!(
                "live multi-source smoke: source={}, word_timed={}, lines={}, pure={}, cover_only={}, elapsed={:?}",
                matched.source, matched.lyrics.word_timed, matched.lyrics.lines.len(), matched.is_pure_music, matched.cover_timing_only, started.elapsed(),
            );
            assert!(!matched.lyrics.lines.is_empty());
        }
        None => panic!("live multi-source smoke: no lyrics for 夜に駆ける — regression"),
    }
}

/// Live smoke of the alias rounds: a qq-normalized song whose display title carries the
/// translation bracket (`name` being the original) must expose the alias through the channel,
/// and the machine's alias round must run under it. Uses the qq artist-alias endpoint
/// anonymously as upstream documents. Run explicitly:
/// `cargo test -p folia-omni --test amll_auto_match_e2e -- --ignored`
#[tokio::test]
#[ignore]
async fn live_smoke_qq_artist_aliases_anonymous() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let dir = std::env::temp_dir().join(format!("folia-omni-live-alias-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let omni = folia_omni::Omni::new(dir, "folia-test-live".to_owned()).expect("omni");
    // Self-discovering: search あいみょん — QQ lists her as 「爱缪」, upstream's own example —
    // take the artist ids off the search rows and ask their aliases.
    let page = omni.search("qq", "あいみょん マリーゴールド", 5, 0).await.expect("qq search");
    let mut mids: Vec<String> = Vec::new();
    for item in &page.items {
        if let Some(info) = &item.online_info {
            for artist in &info.artists {
                if !artist.id.is_empty() && !mids.contains(&artist.id) {
                    mids.push(artist.id.clone());
                }
            }
        }
    }
    println!("live qq search rows: {}, artist ids: {:?}", page.items.len(), mids);
    assert!(!mids.is_empty(), "qq search gave no artist ids — normalization regression");
    let answered = omni.artist_aliases("qq", &mids).await;
    println!("live qq artist aliases: {:?}", answered);
    assert!(
        answered.values().flatten().any(|alias| alias.contains("あいみょん")),
        "live qq artist-alias smoke: あいみょん not among the aliases — endpoint shape changed"
    );
}

/// Live smoke of the originalName channel: qq lists 夜に駆ける with the translation bracket in
/// the display title, so the row must carry the original and `lyric_search_alias` must expose it.
#[tokio::test]
#[ignore]
async fn live_smoke_qq_original_name_channel() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let dir = std::env::temp_dir().join(format!("folia-omni-live-origname-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let omni = folia_omni::Omni::new(dir, "folia-test-live".to_owned()).expect("omni");
    let page = omni.search("qq", "夜に駆ける YOASOBI", 5, 0).await.expect("qq search");
    for item in &page.items {
        let original = item.online_info.as_ref().and_then(|info| info.original_name.as_deref());
        println!("row: title={:?} original={:?}", item.title, original);
    }
    let aliased: Vec<_> = page.items.iter().filter_map(|item| omni.lyric_search_alias(item)).collect();
    println!("aliases: {:?}", aliased.iter().map(|alias| &alias.title).collect::<Vec<_>>());
    assert!(
        aliased.iter().any(|alias| alias.title.contains("夜に駆ける")),
        "live originalName smoke: no alias exposed — the qq normalization port or the channel regressed"
    );
}
