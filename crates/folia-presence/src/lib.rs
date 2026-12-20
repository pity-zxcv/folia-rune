// External listening presence: Last.fm and ListenBrainz scrobbling plus Discord Rich Presence.

mod credentials;
pub mod discord;
mod lastfm;
mod listenbrainz;
mod model;
mod queue;
mod settings;

pub use credentials::{CredentialStore, KeyringCredentials, LASTFM_ACCOUNT, LISTENBRAINZ_ACCOUNT};
pub use lastfm::{
    API_KEY_NOTE as LASTFM_API_KEY_NOTE, LastFmAuth, LastFmError, api_credentials as lastfm_api_credentials,
    auth_session as lastfm_auth_session, auth_token as lastfm_auth_token,
    authorization_url as lastfm_authorization_url, available as lastfm_available, now_playing as lastfm_now_playing,
    scrobble_batch as lastfm_scrobble_batch, signature as lastfm_signature,
};
pub use listenbrainz::{
    ListenBrainzError, listen_body as listenbrainz_listen_body, metadata as listenbrainz_metadata,
    now_playing_body as listenbrainz_now_playing_body, submit_listens as listenbrainz_submit,
    validate_token as listenbrainz_validate_token,
};
pub use model::{PresenceTrack, Scrobble, counts_as_scrobble, source_url, track_identity};
pub use queue::{QueueFile, queue_len};
pub use settings::PresenceSettings;

/// A reqwest client with a user agent that identifies Folia instead of a library default.
pub fn http_client() -> reqwest::Client {
    folia_store::apply_active_proxy(reqwest::Client::builder())
        .user_agent(concat!("Folia/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}
