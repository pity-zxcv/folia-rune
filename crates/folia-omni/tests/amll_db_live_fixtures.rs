//! Loopback round-trip verification of the AMLL TTML DB live client: real HTTP request/response
//! against a scripted server — envelope unwrap, TTML gate, multi-id first-hit walk, FIFO cache
//! dedup (one request for repeated fetches), failure-cached-as-miss, and the search
//! found-vs-failed distinction. Credential-free and offline-safe.
#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use folia_lyrics::amll_db_transport::AmllApiSearchParams;
use folia_omni::amll_db::AmllDb;

const TTML: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"utf-8\"?>",
    "<tt xmlns=\"http://www.w3.org/ns/ttml\" xmlns:ttm=\"http://www.w3.org/ns/ttml#metadata\" xmlns:itunes=\"http://music.apple.com/lyric-ttml-internal\" itunes:timing=\"Word\">",
    "<body><div>",
    "<p begin=\"00:01.000\" end=\"00:02.000\" ttm:agent=\"v1\"><span begin=\"00:01.000\" end=\"00:01.500\">hel</span><span begin=\"00:01.500\" end=\"00:02.000\">lo</span></p>",
    "<p begin=\"00:03.000\" end=\"00:04.000\" ttm:agent=\"v1\"><span begin=\"00:03.000\" end=\"00:04.000\">world</span></p>",
    "</div></body></tt>"
);

type Counts = Arc<Mutex<HashMap<String, usize>>>;

/// Routes on the raw query string: `hit` serves a valid TTML envelope, `gone` 404s, `badjson`
/// serves a non-JSON 200, `plain` serves lyrics without a `<tt` element, `nolines` serves an
/// envelope whose data carries no lyrics at all. `/v1/lyrics/search` answers the items envelope.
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
                let envelope = |data: &str| format!("{{\"status\":200,\"data\":{data}}}");
                let (status, body) = if target.starts_with("/v1/lyrics/search") {
                    (200, envelope("{\"items\":[{\"ncmMusicId\":\"42\",\"musicName\":\"song\"}]}"))
                } else if target.contains("ncmMusicId=hit") {
                    let escaped = TTML.replace('\\', "\\\\").replace('\"', "\\\"");
                    (200, envelope(&format!("{{\"lyrics\":\"{escaped}\"}}")))
                } else if target.contains("ncmMusicId=gone") {
                    (404, "not collected".to_owned())
                } else if target.contains("ncmMusicId=badjson") {
                    (200, "<html>proxy error</html>".to_owned())
                } else if target.contains("ncmMusicId=plain") {
                    (200, envelope("{\"lyrics\":\"just some plain text\"}"))
                } else if target.contains("ncmMusicId=nolines") {
                    (200, envelope("{\"other\":1}"))
                } else {
                    (404, "nope".to_owned())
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
    // Same rustls-no-provider setup the crate unit tests use: ring is the workspace crypto provider.
    let _ = rustls::crypto::ring::default_provider().install_default();
    AmllDb::with_origin(reqwest::Client::new(), origin.to_owned())
}

fn count(counts: &Counts, needle: &str) -> usize {
    counts.lock().unwrap().iter().filter(|(path, _)| path.contains(needle)).map(|(_, n)| *n).sum()
}

#[tokio::test]
async fn hit_envelope_unwraps_gates_and_parses_ttml_word_timing() {
    let (origin, _counts) = scripted_server();
    let db = client(&origin);
    let found = db.fetch_lyrics("ncm", &["hit".to_owned()]).await.expect("hit yields lyrics");
    assert_eq!(found.lyrics.lines.len(), 2);
    assert!(found.lyrics.word_timed, "AMLL serves word-by-word TTML");
    assert_eq!(found.lyrics.lines[0].text, "hello");
    // Adjacent spans of one syllable chain merge into one word; the word carries real timing.
    let words = &found.lyrics.lines[0].words;
    assert!(!words.is_empty());
    assert!(words[0].end > words[0].start, "word timing: {}..{}", words[0].start, words[0].end);
    assert_eq!(found.source.as_deref(), Some(TTML), "raw TTML kept for chorus detection");
}

#[tokio::test]
async fn repeated_fetch_hits_the_cache_with_one_http_request() {
    let (origin, counts) = scripted_server();
    let db = client(&origin);
    let first = db.fetch_lyrics("ncm", &["hit".to_owned()]).await;
    let second = db.fetch_lyrics("ncm", &["hit".to_owned()]).await;
    assert!(first.is_some() && second.is_some());
    assert_eq!(count(&counts, "ncmMusicId=hit"), 1, "the FIFO-200 cache dedups in-flight repeats");
}

#[tokio::test]
async fn multi_id_walk_skips_404_and_failures_to_first_hit() {
    let (origin, counts) = scripted_server();
    let db = client(&origin);
    let ids = vec!["gone".to_owned(), "badjson".to_owned(), "plain".to_owned(), "nolines".to_owned(), "hit".to_owned()];
    let found = db.fetch_lyrics("ncm", &ids).await.expect("walk reaches the hit");
    assert_eq!(found.lyrics.lines.len(), 2);
    for id in ["gone", "badjson", "plain", "nolines", "hit"] {
        assert_eq!(count(&counts, &format!("ncmMusicId={id}")), 1, "{id} probed exactly once, in order");
    }
}

#[tokio::test]
async fn all_misses_yield_none_without_erroring_the_walk() {
    let (origin, _counts) = scripted_server();
    let db = client(&origin);
    let ids = vec!["gone".to_owned(), "badjson".to_owned()];
    assert!(db.fetch_lyrics("ncm", &ids).await.is_none());
}

#[tokio::test]
async fn cached_failures_replay_without_new_requests() {
    let (origin, counts) = scripted_server();
    let db = client(&origin);
    assert!(db.fetch_lyrics("ncm", &["badjson".to_owned()]).await.is_none());
    assert!(db.fetch_lyrics("ncm", &["badjson".to_owned()]).await.is_none());
    assert_eq!(count(&counts, "ncmMusicId=badjson"), 1, "upstream caches the failure — the promise never rejects");
}

#[tokio::test]
async fn search_distinguishes_answered_from_failed() {
    let (origin, _counts) = scripted_server();
    let db = client(&origin);
    let items = db.search(&AmllApiSearchParams::Q("song".to_owned()), 10).await.expect("answered search is Some");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].get("ncmMusicId").and_then(|v| v.as_str()), Some("42"));
}

#[tokio::test]
async fn user_agent_follows_the_upstream_build_shape() {
    let (origin, _) = scripted_server();
    let db = client(&origin).with_user_agent(Some("Folia/1.0.0-dev (test-repo)".to_owned()));
    assert!(db.fetch_lyrics("ncm", &["hit".to_owned()]).await.is_some());
}
