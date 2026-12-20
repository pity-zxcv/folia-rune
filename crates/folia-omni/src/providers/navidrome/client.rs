use md5::{Digest, Md5};
use parking_lot::Mutex;
use reqwest::Url;
use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::OmniError;

use super::types::{
    MusicFolder, NavidromeCapabilities, NavidromeConnection, NavidromeLicense, NavidromeServerProfile,
    NavidromeUserProfile, OpenSubsonicExtension, SubsonicErrorPayload,
};

// The authenticated Subsonic REST client, including the stable salts used in long-lived media URLs.

const API_VERSION: &str = "1.16.1";
const CLIENT_NAME: &str = "Folia";
const MAX_STABLE_URL_SALT_CACHE_ENTRIES: usize = 512;

pub type QueryParams = Vec<(&'static str, Vec<String>)>;

pub fn param(name: &'static str, value: impl ToString) -> (&'static str, Vec<String>) {
    (name, vec![value.to_string()])
}

pub fn repeated_param(name: &'static str, values: Vec<String>) -> (&'static str, Vec<String>) {
    (name, values)
}

#[derive(Debug)]
pub struct NavidromeClient {
    http: reqwest::Client,
    session: Mutex<Option<NavidromeConnection>>,
    stable_salts: Mutex<Vec<(String, String)>>,
    random: SystemRandom,
}

#[derive(Debug, Deserialize)]
struct Envelope<T> {
    #[serde(rename = "subsonic-response")]
    response: Response<T>,
}

#[derive(Debug, Deserialize)]
struct Response<T> {
    status: String,
    error: Option<SubsonicErrorPayload>,
    #[serde(flatten)]
    data: T,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerMeta {
    pub version: Option<String>,
    #[serde(rename = "type")]
    pub server_type: Option<String>,
    pub server_version: Option<String>,
    pub open_subsonic: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UserPayload {
    user: Option<NavidromeUserProfile>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MusicFoldersPayload {
    music_folders: Option<MusicFolders>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MusicFolders {
    music_folder: Option<Vec<MusicFolder>>,
}

#[derive(Debug, Deserialize)]
struct LicensePayload {
    license: Option<NavidromeLicense>,
}

impl NavidromeClient {
    pub fn new(http: reqwest::Client) -> Self {
        Self { http, session: Mutex::new(None), stable_salts: Mutex::new(Vec::new()), random: SystemRandom::new() }
    }

    pub fn session(&self) -> Option<NavidromeConnection> {
        self.session.lock().clone()
    }

    pub fn configured(&self) -> bool {
        self.session.lock().is_some()
    }

    pub fn set_session(&self, session: Option<NavidromeConnection>) {
        *self.session.lock() = session;
        self.stable_salts.lock().clear();
    }

    pub fn config(&self) -> Result<NavidromeConnection, OmniError> {
        self.session().ok_or(OmniError::SignedOut)
    }

    fn normalized_base(config: &NavidromeConnection) -> Result<String, OmniError> {
        let base = config.server_url.trim().trim_end_matches('/');
        let url = Url::parse(base).map_err(|_| OmniError::Response("invalid Navidrome server URL".to_owned()))?;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
            return Err(OmniError::Response("invalid Navidrome server URL".to_owned()));
        }
        Ok(base.to_owned())
    }

    fn normalized(config: &NavidromeConnection) -> Result<NavidromeConnection, OmniError> {
        let mut normalized = config.clone();
        normalized.server_url = Self::normalized_base(config)?;
        normalized.username = normalized.username.trim().to_owned();
        if normalized.username.is_empty() || normalized.password.is_empty() {
            return Err(OmniError::Response("Navidrome username or password is empty".to_owned()));
        }
        Ok(normalized)
    }

    fn random_salt(&self) -> Result<String, OmniError> {
        let mut bytes = [0_u8; 8];
        self.random.fill(&mut bytes).map_err(|_| OmniError::Response("random salt unavailable".to_owned()))?;
        Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
    }

    fn md5_hex(text: &str) -> String {
        let digest = Md5::digest(text.as_bytes());
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn auth_params_with_salt(config: &NavidromeConnection, salt: &str) -> Vec<(String, String)> {
        vec![
            ("u".to_owned(), config.username.clone()),
            ("t".to_owned(), Self::md5_hex(&format!("{}{}", config.password, salt))),
            ("s".to_owned(), salt.to_owned()),
            ("v".to_owned(), API_VERSION.to_owned()),
            ("c".to_owned(), CLIENT_NAME.to_owned()),
            ("f".to_owned(), "json".to_owned()),
        ]
    }

    fn auth_params(&self, config: &NavidromeConnection) -> Result<Vec<(String, String)>, OmniError> {
        let salt = self.random_salt()?;
        Ok(Self::auth_params_with_salt(config, &salt))
    }

    fn stable_auth_params(
        &self,
        config: &NavidromeConnection,
        scope: &str,
    ) -> Result<Vec<(String, String)>, OmniError> {
        let identity = format!("{}\u{1f}{}\u{1f}{}", config.server_url, config.username, config.password);
        let key = format!("{}:{scope}", Self::md5_hex(&identity));
        let mut salts = self.stable_salts.lock();
        if let Some(position) = salts.iter().position(|(stored, _)| stored == &key) {
            let (_, salt) = salts.remove(position);
            salts.push((key, salt.clone()));
            return Ok(Self::auth_params_with_salt(config, &salt));
        }
        let salt = self.random_salt()?;
        salts.push((key, salt.clone()));
        while salts.len() > MAX_STABLE_URL_SALT_CACHE_ENTRIES {
            salts.remove(0);
        }
        Ok(Self::auth_params_with_salt(config, &salt))
    }

    fn url(
        base: &str,
        endpoint: &str,
        auth: Vec<(String, String)>,
        params: &[(&str, Vec<String>)],
    ) -> Result<Url, OmniError> {
        let mut url = Url::parse(&format!("{base}/rest/{endpoint}"))
            .map_err(|_| OmniError::Response("invalid Navidrome server URL".to_owned()))?;
        {
            let mut query = url.query_pairs_mut();
            for (name, value) in auth {
                query.append_pair(&name, &value);
            }
            for (name, values) in params {
                for value in values {
                    query.append_pair(name, value);
                }
            }
        }
        Ok(url)
    }

    fn strip_url(error: reqwest::Error) -> OmniError {
        OmniError::Http(error.without_url())
    }

    async fn fetch_for<T: DeserializeOwned>(
        &self,
        config: &NavidromeConnection,
        endpoint: &str,
        params: &[(&str, Vec<String>)],
    ) -> Result<T, OmniError> {
        let auth = self.auth_params(config)?;
        let url = Self::url(&Self::normalized_base(config)?, endpoint, auth, params)?;
        let response = self.http.get(url).send().await.map_err(Self::strip_url)?;
        let status = response.status();
        if !status.is_success() {
            return Err(OmniError::Response(format!("HTTP error: {}", status.as_u16())));
        }
        let envelope: Envelope<T> = response.json().await.map_err(Self::strip_url)?;
        if envelope.response.status != "ok" {
            let error = envelope.response.error;
            return Err(match error {
                Some(error) => OmniError::Response(format!("Subsonic error {}: {}", error.code, error.message)),
                None => OmniError::Response("Subsonic request failed".to_owned()),
            });
        }
        Ok(envelope.response.data)
    }

    pub async fn fetch<T: DeserializeOwned>(
        &self,
        endpoint: &str,
        params: &[(&str, Vec<String>)],
    ) -> Result<T, OmniError> {
        let config = self.config()?;
        self.fetch_for(&config, endpoint, params).await
    }

    pub async fn ping_for(&self, config: &NavidromeConnection) -> Result<ServerMeta, OmniError> {
        #[derive(Debug, Deserialize)]
        struct PingPayload {
            version: Option<String>,
            #[serde(rename = "type")]
            server_type: Option<String>,
            #[serde(rename = "serverVersion")]
            server_version: Option<String>,
            #[serde(rename = "openSubsonic", default)]
            open_subsonic: bool,
        }

        let payload: PingPayload = self.fetch_for(config, "ping", &[]).await?;
        Ok(ServerMeta {
            version: payload.version,
            server_type: payload.server_type,
            server_version: payload.server_version,
            open_subsonic: payload.open_subsonic,
        })
    }

    async fn extensions_for(&self, config: &NavidromeConnection) -> Vec<OpenSubsonicExtension> {
        #[derive(Debug, Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct ExtensionsPayload {
            open_subsonic_extensions: Option<Vec<OpenSubsonicExtension>>,
        }

        self.fetch_for::<ExtensionsPayload>(config, "getOpenSubsonicExtensions", &[])
            .await
            .ok()
            .and_then(|payload| payload.open_subsonic_extensions)
            .unwrap_or_default()
    }

    async fn user_for(&self, config: &NavidromeConnection) -> Option<NavidromeUserProfile> {
        self.fetch_for::<UserPayload>(config, "getUser", &[param("username", &config.username)])
            .await
            .ok()
            .and_then(|payload| payload.user)
    }

    async fn music_folders_for(&self, config: &NavidromeConnection) -> Vec<MusicFolder> {
        self.fetch_for::<MusicFoldersPayload>(config, "getMusicFolders", &[])
            .await
            .ok()
            .and_then(|payload| payload.music_folders)
            .and_then(|folders| folders.music_folder)
            .unwrap_or_default()
    }

    async fn license_for(&self, config: &NavidromeConnection) -> Option<NavidromeLicense> {
        self.fetch_for::<LicensePayload>(config, "getLicense", &[]).await.ok().and_then(|payload| payload.license)
    }

    fn capabilities(extensions: &[OpenSubsonicExtension], open_subsonic: bool) -> NavidromeCapabilities {
        let extension_versions = extensions
            .iter()
            .map(|extension| (extension.name.clone(), extension.versions.clone()))
            .collect::<std::collections::BTreeMap<_, _>>();
        NavidromeCapabilities {
            open_subsonic,
            supports_api_key_authentication: extension_versions.contains_key("apiKeyAuthentication"),
            supports_form_post: extension_versions.contains_key("formPost"),
            supports_playback_report: extension_versions.contains_key("playbackReport"),
            supports_song_lyrics: extension_versions.contains_key("songLyrics"),
            supports_transcoding: extension_versions.contains_key("transcoding"),
            extension_versions,
        }
    }

    pub async fn server_profile_for(&self, config: &NavidromeConnection) -> Result<NavidromeServerProfile, OmniError> {
        let ping = self.ping_for(config).await.ok();
        let extensions = self.extensions_for(config).await;
        let user = self.user_for(config).await;
        let music_folders = self.music_folders_for(config).await;
        let license = self.license_for(config).await;
        let open_subsonic = ping.as_ref().is_some_and(|meta| meta.open_subsonic) || !extensions.is_empty();
        let fetched_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or(0);
        Ok(NavidromeServerProfile {
            fetched_at,
            api_version: ping.as_ref().and_then(|meta| meta.version.clone()),
            server_type: ping.as_ref().and_then(|meta| meta.server_type.clone()),
            server_version: ping.as_ref().and_then(|meta| meta.server_version.clone()),
            open_subsonic,
            capabilities: Self::capabilities(&extensions, open_subsonic),
            open_subsonic_extensions: extensions,
            user,
            music_folders,
            license,
        })
    }

    /// Validates the credentials with `ping`, then adopts them as this client session.
    pub async fn test_and_set_session(
        &self,
        connection: NavidromeConnection,
    ) -> Result<NavidromeServerProfile, OmniError> {
        let normalized = Self::normalized(&connection)?;
        self.ping_for(&normalized).await?;
        let profile = self.server_profile_for(&normalized).await?;
        self.set_session(Some(normalized));
        Ok(profile)
    }

    pub async fn server_profile(&self) -> Result<NavidromeServerProfile, OmniError> {
        let config = self.config()?;
        self.server_profile_for(&config).await
    }

    pub fn stream_url(&self, song_id: &str, format: Option<&str>) -> Result<String, OmniError> {
        let config = self.config()?;
        self.stream_url_for(&config, song_id, format)
    }

    pub fn stream_url_for(
        &self,
        config: &NavidromeConnection,
        song_id: &str,
        format: Option<&str>,
    ) -> Result<String, OmniError> {
        let base = Self::normalized_base(config)?;
        let scope = format!("stream:{song_id}:{}", format.unwrap_or(""));
        let auth = self.stable_auth_params(config, &scope)?;
        let mut params = vec![param("id", song_id)];
        if let Some(format) = format.filter(|format| !format.is_empty()) {
            params.push(param("format", format));
        }
        Ok(Self::url(&base, "stream", auth, &params)?.to_string())
    }

    pub fn cover_url(&self, cover_art_id: &str, size: Option<u32>) -> Result<String, OmniError> {
        let config = self.config()?;
        self.cover_url_for(&config, cover_art_id, size)
    }

    pub fn cover_url_for(
        &self,
        config: &NavidromeConnection,
        cover_art_id: &str,
        size: Option<u32>,
    ) -> Result<String, OmniError> {
        let base = Self::normalized_base(config)?;
        let scope = format!("cover:{cover_art_id}:{}", size.map(|size| size.to_string()).unwrap_or_default());
        let auth = self.stable_auth_params(config, &scope)?;
        let mut params = vec![param("id", cover_art_id)];
        if let Some(size) = size.filter(|size| *size > 0) {
            params.push(param("size", size));
        }
        Ok(Self::url(&base, "getCoverArt", auth, &params)?.to_string())
    }

    /// Re-sizes a cover URL produced by this provider; other URLs are left alone by callers.
    pub fn sized_cover_url(&self, url: &str, px: u32) -> Option<String> {
        let mut parsed = Url::parse(url).ok()?;
        if !parsed.path().ends_with("/rest/getCoverArt") {
            return None;
        }
        let pairs = parsed.query_pairs().map(|(key, value)| (key.into_owned(), value.into_owned())).collect::<Vec<_>>();
        parsed.set_query(None);
        let mut wrote_size = false;
        {
            let mut query = parsed.query_pairs_mut();
            for (key, value) in pairs {
                if key == "size" {
                    if !wrote_size {
                        query.append_pair("size", &px.to_string());
                        wrote_size = true;
                    }
                } else {
                    query.append_pair(&key, &value);
                }
            }
            if !wrote_size {
                query.append_pair("size", &px.to_string());
            }
        }
        Some(parsed.to_string())
    }
}
