// Shazam's keyless recognition endpoint and its answer parsing.

use crate::signature::Signature;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const ENDPOINT: &str = "https://amp.shazam.com/discovery/v5/en-US/US/iphone/-/tag";
static FALLBACK_ID: AtomicU64 = AtomicU64::new(0x9e37_79b9_7f4a_7c15);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub isrc: Option<String>,
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Match { song: Song, time_skew: f64, frequency_skew: f64 },
    NoMatch,
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum ServiceError {
    #[error("recognition service is rate limiting requests")]
    RateLimited,
    #[error("recognition service returned HTTP {0}")]
    Service(u16),
    #[error("recognition request failed: {0}")]
    Network(String),
    #[error("recognition service returned an unreadable answer")]
    Invalid,
}

pub fn random_uuid() -> String {
    let mut bytes = [0u8; 16];
    if SystemRandom::new().fill(&mut bytes).is_err() {
        let now =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos() as u64);
        let mut seed = now ^ FALLBACK_ID.fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed);
        for byte in &mut bytes {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *byte = seed as u8;
        }
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32]).to_uppercase()
}

pub fn build_url() -> String {
    format!(
        "{ENDPOINT}/{}/{}?sync=true&webv3=true&sampling=true&connected=&shazamapiversion=v3&sharehub=true&hubv5minorversion=v5.1&hidelb=true&video=v3",
        random_uuid(),
        random_uuid()
    )
}

/// The privacy-relevant body: only the opaque spectral-peak fingerprint, its duration and a
/// timestamp. Timezone is fixed, geolocation is empty and no device/account identity is present.
pub fn build_body(signature: &Signature) -> String {
    json!({
        "timezone": "Europe/London",
        "signature": {
            "uri": signature.data_uri(),
            "samplems": signature.samples.saturating_mul(1_000) / signature.sample_rate.max(1),
        },
        "timestamp": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64),
        "context": {},
        "geolocation": {},
    })
    .to_string()
}

pub async fn identify(signature: &Signature) -> Result<Answer, ServiceError> {
    // The recognition upload can run before any other reqwest client is built;
    // install the process crypto provider explicitly so TLS certificate
    // validation never depends on another subsystem's initialization order.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = folia_store::apply_active_proxy(reqwest::Client::builder())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|err| ServiceError::Network(err.to_string()))?;
    identify_with(&client, signature).await
}

pub async fn identify_with(client: &reqwest::Client, signature: &Signature) -> Result<Answer, ServiceError> {
    let response = client
        .post(build_url())
        .header("X-Shazam-Platform", "IPHONE")
        .header("X-Shazam-AppVersion", "14.1.0")
        .header("User-Agent", "Dalvik/2.1.0 (Linux; U; Android 6.0.1; SM-G920F Build/MMB29K)")
        .header("Accept-Language", "en-US")
        .header("Content-Type", "application/json")
        .body(build_body(signature))
        .send()
        .await
        .map_err(|err| ServiceError::Network(err.to_string()))?;
    let status = response.status();
    if status.as_u16() == 429 {
        return Err(ServiceError::RateLimited);
    }
    if !status.is_success() {
        return Err(ServiceError::Service(status.as_u16()));
    }
    let body = response.text().await.map_err(|err| ServiceError::Network(err.to_string()))?;
    parse_answer(&body)
}

pub fn parse_answer(body: &str) -> Result<Answer, ServiceError> {
    let value: Value = serde_json::from_str(body).map_err(|_| ServiceError::Invalid)?;
    if let Some(matches) = value.get("matches").and_then(Value::as_array)
        && matches.is_empty()
    {
        return Ok(Answer::NoMatch);
    }
    let track = value.get("track").filter(|track| track.get("title").and_then(Value::as_str).is_some());
    let Some(track) = track else {
        return if value.get("tagid").is_some() { Ok(Answer::NoMatch) } else { Err(ServiceError::Invalid) };
    };
    let title = track.get("title").and_then(Value::as_str).ok_or(ServiceError::Invalid)?.trim().to_owned();
    if title.is_empty() {
        return Err(ServiceError::Invalid);
    }
    let subtitle = track.get("subtitle").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
    let sections = track.get("sections").and_then(Value::as_array);
    let mut artist = if subtitle.is_empty() { None } else { Some(subtitle) };
    let mut album = None;
    let mut year = None;
    let mut genre = None;
    let mut isrc = None;
    for metadata in
        sections.into_iter().flatten().filter_map(|section| section.get("metadata").and_then(Value::as_array)).flatten()
    {
        let name = metadata.get("title").and_then(Value::as_str).unwrap_or_default().to_ascii_lowercase();
        let text = metadata.get("text").and_then(Value::as_str).unwrap_or_default().trim();
        if text.is_empty() {
            continue;
        }
        match name.as_str() {
            "artist" if artist.is_none() => artist = Some(text.to_owned()),
            "album" => album = Some(text.to_owned()),
            "released" => year = text.get(..4).and_then(|digits| digits.parse().ok()),
            "genre" => genre = Some(text.to_owned()),
            "isrc" => isrc = Some(text.to_owned()),
            _ => {}
        }
    }
    let cover_url = track
        .get("images")
        .and_then(|images| {
            images.get("coverart").or_else(|| images.get("coverarthq")).or_else(|| images.get("background"))
        })
        .and_then(Value::as_str)
        .map(str::to_owned);
    let (mut time_skew, mut frequency_skew) = (0.0, 0.0);
    if let Some(first) = value.get("matches").and_then(Value::as_array).and_then(|matches| matches.first()) {
        time_skew = first.get("timeSkew").and_then(Value::as_f64).unwrap_or_default();
        frequency_skew = first.get("frequencySkew").and_then(Value::as_f64).unwrap_or_default();
    }
    Ok(Answer::Match {
        song: Song { title, artist: artist.unwrap_or_default(), album, year, genre, isrc, cover_url },
        time_skew,
        frequency_skew,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_match() {
        let body = r#"{"tagid":"id","matches":[{"timeSkew":0.0001,"frequencySkew":-0.0002}],"track":{"title":"Song","subtitle":"Artist","images":{"coverart":"https://img/cover.jpg"},"sections":[{"metadata":[{"title":"Album","text":"Album"},{"title":"Released","text":"2020"},{"title":"Genre","text":"Pop"},{"title":"ISRC","text":"ABC123"}]}]}}"#;
        let Answer::Match { song, time_skew, frequency_skew } = parse_answer(body).unwrap() else {
            panic!("not a match")
        };
        assert_eq!(song.title, "Song");
        assert_eq!(song.artist, "Artist");
        assert_eq!(song.album.as_deref(), Some("Album"));
        assert_eq!(song.year, Some(2020));
        assert_eq!(song.isrc.as_deref(), Some("ABC123"));
        assert_eq!(time_skew, 0.0001);
        assert_eq!(frequency_skew, -0.0002);
    }

    #[test]
    fn parses_no_match_and_rejects_malformed_shapes() {
        assert_eq!(parse_answer(r#"{"tagid":"id","matches":[]}"#), Ok(Answer::NoMatch));
        assert_eq!(parse_answer("not json"), Err(ServiceError::Invalid));
        assert_eq!(parse_answer(r#"{"track":{"subtitle":"Artist"}}"#), Err(ServiceError::Invalid));
    }

    #[test]
    fn body_contains_no_audio_or_location() {
        let signature = Signature::default();
        let body = build_body(&signature);
        assert!(body.contains("data:audio/vnd.shazam.sig;base64,"));
        assert!(body.contains("\"geolocation\":{}"));
        assert!(!body.contains("pcm"));
    }
}
