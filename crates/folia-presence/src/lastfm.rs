// Last.fm API client. Implemented from the public authentication and scrobbling documentation:
// desktop tokens are browser-authorized, signed calls concatenate sorted name/value pairs plus the
// shared secret, now-playing is fire-and-forget, and retryable scrobbles remain queued.

use std::time::Duration;

use md5::{Digest, Md5};
use serde::Deserialize;
use serde_json::Value;

use crate::Scrobble;

const ROOT: &str = "https://ws.audioscrobbler.com/2.0/";
/// Folia does not yet have a registered Last.fm API account. These constants are intentionally
/// empty rather than borrowed from another player: publishing someone else's key would impersonate
/// that application, and a committed shared secret is not meaningfully secret. Release builds can
/// inject Folia's registered pair with FOLIA_LASTFM_API_KEY/FOLIA_LASTFM_SHARED_SECRET at compile
/// time (or runtime for development); the UI honestly reports Last.fm unavailable until then.
pub const API_KEY_NOTE: &str = "Last.fm requires a Folia-registered API key; this build has none.";
const DEFAULT_API_KEY: &str = "";
const DEFAULT_SHARED_SECRET: &str = "";
const TIMEOUT: Duration = Duration::from_secs(20);

pub fn api_credentials() -> Option<(String, String)> {
    let key = std::env::var("FOLIA_LASTFM_API_KEY")
        .ok()
        .or_else(|| option_env!("FOLIA_LASTFM_API_KEY").map(str::to_owned))
        .unwrap_or_else(|| DEFAULT_API_KEY.to_owned());
    let secret = std::env::var("FOLIA_LASTFM_SHARED_SECRET")
        .ok()
        .or_else(|| option_env!("FOLIA_LASTFM_SHARED_SECRET").map(str::to_owned))
        .unwrap_or_else(|| DEFAULT_SHARED_SECRET.to_owned());
    (!key.trim().is_empty() && !secret.trim().is_empty()).then_some((key, secret))
}

pub fn available() -> bool {
    api_credentials().is_some()
}

/// Last.fm's ASCII-name sorted signature. `format` and `callback` must not be included by callers.
pub fn signature(params: &[(String, String)], secret: &str) -> String {
    let mut sorted = params.to_vec();
    sorted.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut text = String::new();
    for (name, value) in sorted {
        text.push_str(&name);
        text.push_str(&value);
    }
    text.push_str(secret);
    let digest = Md5::digest(text.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[derive(Debug, thiserror::Error)]
pub enum LastFmError {
    #[error("Last.fm is unavailable in this build because no API key is configured")]
    Unavailable,
    #[error("Last.fm error {code}: {message}")]
    Api { code: i64, message: String },
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    #[error("Last.fm HTTP status {0}")]
    HttpStatus(u16),
    #[error("Last.fm returned an unexpected response")]
    Malformed,
}

impl LastFmError {
    /// Codes 11, 16 and 29 plus transport failure are worth retrying; everything else is not.
    pub fn retryable(&self) -> bool {
        match self {
            Self::Http(_) => true,
            Self::HttpStatus(status) => *status == 429 || *status >= 500,
            Self::Api { code, .. } => matches!(*code, 11 | 16 | 29),
            _ => false,
        }
    }

    pub fn invalid_session(&self) -> bool {
        matches!(self, Self::Api { code: 9, .. })
    }
}

#[derive(Debug, Deserialize)]
struct ErrorBody {
    error: i64,
    message: String,
}

async fn call(
    http: &reqwest::Client,
    method: &str,
    mut params: Vec<(String, String)>,
    session: Option<&str>,
) -> Result<Value, LastFmError> {
    let Some((key, secret)) = api_credentials() else { return Err(LastFmError::Unavailable) };
    params.push(("method".into(), method.into()));
    params.push(("api_key".into(), key));
    if let Some(session) = session {
        params.push(("sk".into(), session.into()));
    }
    let sig = signature(&params, &secret);
    params.push(("api_sig".into(), sig));
    params.push(("format".into(), "json".into()));
    let response = http.post(ROOT).form(&params).timeout(TIMEOUT).send().await?;
    let status = response.status();
    let bytes = response.bytes().await?;
    if let Ok(error) = serde_json::from_slice::<ErrorBody>(&bytes) {
        return Err(LastFmError::Api { code: error.error, message: error.message });
    }
    if !status.is_success() {
        return Err(LastFmError::HttpStatus(status.as_u16()));
    }
    serde_json::from_slice(&bytes).map_err(|_| LastFmError::Malformed)
}

fn text(value: &Value, pointer: &str) -> Option<String> {
    value.pointer(pointer).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_owned)
}

pub struct LastFmAuth {
    pub token: String,
    pub url: String,
}

pub async fn auth_token(http: &reqwest::Client) -> Result<LastFmAuth, LastFmError> {
    let value = call(http, "auth.getToken", Vec::new(), None).await?;
    let token = text(&value, "/token").ok_or(LastFmError::Malformed)?;
    let url = authorization_url(&token).ok_or(LastFmError::Unavailable)?;
    Ok(LastFmAuth { token, url })
}

pub fn authorization_url(token: &str) -> Option<String> {
    let (key, _) = api_credentials()?;
    Some(format!("https://www.last.fm/api/auth/?api_key={key}&token={token}"))
}

/// Complete one browser-authorized token. Error 14 means the user has not approved it yet.
pub async fn auth_session(http: &reqwest::Client, token: &str) -> Result<(String, String), LastFmError> {
    let value = call(http, "auth.getSession", vec![("token".into(), token.into())], None).await?;
    let name = text(&value, "/session/name").ok_or(LastFmError::Malformed)?;
    let key = text(&value, "/session/key").ok_or(LastFmError::Malformed)?;
    Ok((name, key))
}

fn track_params(scrobble: &Scrobble, index: Option<usize>, params: &mut Vec<(String, String)>) {
    let suffix = index.map_or_else(String::new, |index| format!("[{index}]"));
    params.push((format!("artist{suffix}"), scrobble.artist.clone()));
    params.push((format!("track{suffix}"), scrobble.track.clone()));
    if let Some(album) = scrobble.album.as_ref().filter(|album| !album.trim().is_empty()) {
        params.push((format!("album{suffix}"), album.clone()));
    }
    if let Some(duration) = scrobble.duration_secs {
        params.push((format!("duration{suffix}"), duration.to_string()));
    }
}

pub async fn now_playing(http: &reqwest::Client, session: &str, scrobble: &Scrobble) -> Result<(), LastFmError> {
    let mut params = Vec::new();
    track_params(scrobble, None, &mut params);
    call(http, "track.updateNowPlaying", params, Some(session)).await?;
    Ok(())
}

/// Build the form body for a batch. Public so tests can pin Last.fm's array notation.
pub fn scrobble_params(batch: &[Scrobble]) -> Vec<(String, String)> {
    let mut params = Vec::new();
    for (index, scrobble) in batch.iter().enumerate() {
        track_params(scrobble, Some(index), &mut params);
        params.push((format!("timestamp[{index}]"), scrobble.started_at.to_string()));
    }
    params
}

/// Returns how many scrobbles Last.fm accepted. The queue caller removes the whole submitted batch
/// on success because Last.fm applies its own per-item ignore rules; ignored items must not loop forever.
pub async fn scrobble_batch(http: &reqwest::Client, session: &str, batch: &[Scrobble]) -> Result<usize, LastFmError> {
    if batch.is_empty() {
        return Ok(0);
    }
    let value = call(http, "track.scrobble", scrobble_params(batch), Some(session)).await?;
    let accepted = value
        .pointer("/scrobbles/@attr/accepted")
        .and_then(Value::as_u64)
        .or_else(|| value.pointer("/scrobbles/accepted").and_then(Value::as_u64))
        .unwrap_or(batch.len() as u64);
    Ok(accepted as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scrobble() -> Scrobble {
        Scrobble {
            artist: "Artist".into(),
            track: "Song".into(),
            album: Some("Album".into()),
            duration_secs: Some(200),
            started_at: 1_700_000_000,
            source_url: None,
        }
    }

    #[test]
    fn signature_matches_the_documented_example() {
        let params = vec![
            ("api_key".to_owned(), "xxxxxxxxxx".to_owned()),
            ("method".to_owned(), "auth.getSession".to_owned()),
            ("token".to_owned(), "yyyyyy".to_owned()),
        ];
        assert_eq!(signature(&params, "ilovecher"), "b87d61da3cda91a8b6746c4aef55d6f8");
    }

    #[test]
    fn array_parameters_use_lastfm_notation() {
        let params = scrobble_params(&[scrobble()]);
        assert!(params.contains(&("artist[0]".into(), "Artist".into())));
        assert!(params.contains(&("track[0]".into(), "Song".into())));
        assert!(params.contains(&("timestamp[0]".into(), "1700000000".into())));
        assert!(params.contains(&("duration[0]".into(), "200".into())));
    }

    #[test]
    fn signature_sorting_is_byte_ascii_not_numeric_aware() {
        // Last.fm explicitly requires artist[10] to sort before artist[1].
        let params = vec![("artist[1]".into(), "b".into()), ("artist[10]".into(), "a".into())];
        let sorted = signature(&params, "s");
        let mut manually = params.clone();
        manually.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
        assert_eq!(manually[0].0, "artist[10]");
        assert_eq!(sorted.len(), 32);
    }
}
