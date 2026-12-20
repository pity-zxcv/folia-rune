// ListenBrainz client implemented from the public JSON API: token validation, playing-now
// notifications, and single-import listen submission.

use std::time::Duration;

use serde_json::{Value, json};

use crate::Scrobble;

const VALIDATE: &str = "https://api.listenbrainz.org/1/validate-token";
const SUBMIT: &str = "https://api.listenbrainz.org/1/submit-listens";
const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, thiserror::Error)]
pub enum ListenBrainzError {
    #[error("ListenBrainz rejected the token")]
    Unauthorized,
    #[error("ListenBrainz is temporarily unavailable or rate-limiting requests")]
    Retryable,
    #[error("ListenBrainz HTTP status {0}")]
    Http(u16),
    #[error(transparent)]
    Transport(#[from] reqwest::Error),
    #[error("ListenBrainz returned an unexpected response")]
    Malformed,
}

impl ListenBrainzError {
    pub fn retryable(&self) -> bool {
        matches!(self, Self::Transport(_) | Self::Retryable)
    }
}

fn track_metadata(scrobble: &Scrobble) -> Value {
    let mut additional = serde_json::Map::new();
    if let Some(duration) = scrobble.duration_secs {
        additional.insert("duration".into(), duration.into());
    }
    if let Some(url) = scrobble.source_url.as_ref() {
        additional.insert("origin_url".into(), url.clone().into());
    }
    additional.insert("media_player".into(), "Folia".into());
    additional.insert("submission_client".into(), "Folia".into());
    let mut metadata = serde_json::Map::new();
    metadata.insert("artist_name".into(), scrobble.artist.clone().into());
    metadata.insert("track_name".into(), scrobble.track.clone().into());
    if let Some(album) = scrobble.album.as_ref().filter(|album| !album.trim().is_empty()) {
        metadata.insert("release_name".into(), album.clone().into());
    }
    metadata.insert("additional_info".into(), Value::Object(additional));
    Value::Object(metadata)
}

pub fn metadata(scrobble: &Scrobble) -> Value {
    track_metadata(scrobble)
}

pub fn now_playing_body(scrobble: &Scrobble) -> Value {
    json!({
        "listen_type": "playing_now",
        "payload": [{ "track_metadata": track_metadata(scrobble) }]
    })
}

pub fn listen_body(scrobble: &Scrobble) -> Value {
    json!({
        "listen_type": "single",
        "payload": [{
            "listened_at": scrobble.started_at,
            "track_metadata": track_metadata(scrobble)
        }]
    })
}

async fn parse_error(response: reqwest::Response) -> ListenBrainzError {
    match response.status().as_u16() {
        401 | 403 => ListenBrainzError::Unauthorized,
        429 | 500 | 502 | 503 | 504 => ListenBrainzError::Retryable,
        status => ListenBrainzError::Http(status),
    }
}

/// Validate a user token and return the user name it belongs to.
pub async fn validate_token(http: &reqwest::Client, token: &str) -> Result<String, ListenBrainzError> {
    let response = http.get(VALIDATE).header("Authorization", format!("Token {token}")).timeout(TIMEOUT).send().await?;
    if !response.status().is_success() {
        return Err(parse_error(response).await);
    }
    let body: Value = response.json().await.map_err(ListenBrainzError::Transport)?;
    if !body.get("valid").and_then(Value::as_bool).unwrap_or(false) {
        return Err(ListenBrainzError::Unauthorized);
    }
    body.get("user_name").and_then(Value::as_str).map(str::to_owned).ok_or(ListenBrainzError::Malformed)
}

/// Submit one playing-now notification or completed listen.
pub async fn submit_listens(http: &reqwest::Client, token: &str, body: &Value) -> Result<(), ListenBrainzError> {
    let response =
        http.post(SUBMIT).header("Authorization", format!("Token {token}")).json(body).timeout(TIMEOUT).send().await?;
    if response.status().is_success() { Ok(()) } else { Err(parse_error(response).await) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_shapes_match_submit_listens() {
        let scrobble = Scrobble {
            artist: "Artist".into(),
            track: "Song".into(),
            album: Some("Album".into()),
            duration_secs: Some(180),
            started_at: 42,
            source_url: Some("https://music.youtube.com/watch?v=id".into()),
        };
        let now = now_playing_body(&scrobble);
        assert_eq!(now["listen_type"], "playing_now");
        assert_eq!(now["payload"][0]["track_metadata"]["artist_name"], "Artist");
        assert_eq!(now["payload"][0]["track_metadata"]["track_name"], "Song");
        assert_eq!(now["payload"][0]["track_metadata"]["release_name"], "Album");
        assert!(now["payload"][0].get("listened_at").is_none());
        let listen = listen_body(&scrobble);
        assert_eq!(listen["listen_type"], "single");
        assert_eq!(listen["payload"][0]["listened_at"], 42);
        assert_eq!(listen["payload"][0]["track_metadata"]["additional_info"]["duration"], 180);
        assert_eq!(
            listen["payload"][0]["track_metadata"]["additional_info"]["origin_url"],
            "https://music.youtube.com/watch?v=id"
        );
    }
}
