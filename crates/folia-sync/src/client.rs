use serde_json::{Value, json};
use thiserror::Error;

use crate::schema::{
    parse_sync_remote_state, parse_sync_theme_manifest, parse_synced_settings_record, parse_synced_theme_records,
};
use crate::types::{
    SyncProviderConfig, SyncRemoteState, SyncThemeManifest, SyncedSettingsRecord, SyncedThemeRecord,
    WorkerHealthResponse,
};

#[derive(Debug, Error)]
pub enum SyncClientError {
    #[error("Sync request failed: {status}")]
    Status { status: u16 },
    #[error("sync request transport failed")]
    Transport,
    #[error("sync response was not valid JSON")]
    InvalidJson,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThemeListPage {
    pub themes: Vec<SyncedThemeRecord>,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SyncClient {
    config: SyncProviderConfig,
    http: reqwest::Client,
}

impl SyncClient {
    pub fn new(config: SyncProviderConfig) -> Self {
        let _ = rustls::crypto::ring::default_provider().install_default();
        Self { config, http: reqwest::Client::new() }
    }

    fn build_url(&self, path: &str) -> String {
        format!("{}{path}", self.config.worker_base_url.trim_end_matches('/'))
    }

    async fn request_json(
        &self,
        path: &str,
        method: reqwest::Method,
        body: Option<Value>,
    ) -> Result<Value, SyncClientError> {
        let mut request = self
            .http
            .request(method, self.build_url(path))
            .header(reqwest::header::ACCEPT, "application/json")
            .header(reqwest::header::AUTHORIZATION, format!("Bearer {}", self.config.auth_token));
        if let Some(body) = body {
            request = request.header(reqwest::header::CONTENT_TYPE, "application/json").body(body.to_string());
        }
        let response = request.send().await.map_err(|_| SyncClientError::Transport)?;
        let status = response.status();
        if !status.is_success() {
            return Err(SyncClientError::Status { status: status.as_u16() });
        }
        if status == reqwest::StatusCode::NO_CONTENT {
            return Ok(Value::Null);
        }
        response.json::<Value>().await.map_err(|_| SyncClientError::InvalidJson)
    }

    pub async fn test_connection(&self) -> Result<WorkerHealthResponse, SyncClientError> {
        let value = self.request_json("/health", reqwest::Method::GET, None).await?;
        serde_json::from_value(value).map_err(|_| SyncClientError::InvalidJson)
    }

    pub async fn get_remote_state(&self) -> Result<Option<SyncRemoteState>, SyncClientError> {
        let value = self.request_json("/state", reqwest::Method::GET, None).await?;
        Ok(parse_sync_remote_state(&value))
    }

    pub async fn get_remote_theme_manifest(&self) -> Result<Option<SyncThemeManifest>, SyncClientError> {
        let value = self.request_json("/themes/manifest", reqwest::Method::GET, None).await?;
        Ok(parse_sync_theme_manifest(&value))
    }

    pub async fn get_remote_settings(&self) -> Result<Option<SyncedSettingsRecord>, SyncClientError> {
        let value = self.request_json("/settings", reqwest::Method::GET, None).await?;
        Ok(parse_synced_settings_record(&value))
    }

    pub async fn put_remote_settings(&self, record: &SyncedSettingsRecord) -> Result<(), SyncClientError> {
        let body = serde_json::to_value(record).map_err(|_| SyncClientError::InvalidJson)?;
        self.request_json("/settings", reqwest::Method::PUT, Some(body)).await?;
        Ok(())
    }

    pub async fn get_remote_themes(&self, fingerprints: &[String]) -> Result<Vec<SyncedThemeRecord>, SyncClientError> {
        let mut unique = Vec::new();
        for fingerprint in fingerprints.iter().filter(|fingerprint| !fingerprint.is_empty()) {
            if !unique.contains(fingerprint) {
                unique.push(fingerprint.clone());
            }
        }
        if unique.is_empty() {
            return Ok(Vec::new());
        }
        let response =
            self.request_json("/themes/get", reqwest::Method::POST, Some(json!({ "fingerprints": unique }))).await?;
        Ok(parse_synced_theme_records(response.get("themes").unwrap_or(&Value::Null)))
    }

    pub async fn put_remote_themes(&self, themes: &[SyncedThemeRecord]) -> Result<(), SyncClientError> {
        if themes.is_empty() {
            return Ok(());
        }
        let body = json!({ "themes": themes });
        self.request_json("/themes/put", reqwest::Method::POST, Some(body)).await?;
        Ok(())
    }

    pub async fn get_remote_themes_by_buckets(
        &self,
        bucket_ids: &[u32],
    ) -> Result<Vec<SyncedThemeRecord>, SyncClientError> {
        let mut ids = Vec::new();
        for id in bucket_ids {
            if !ids.contains(id) {
                ids.push(*id);
            }
        }
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let response =
            self.request_json("/themes/bucket", reqwest::Method::POST, Some(json!({ "bucketIds": ids }))).await?;
        Ok(parse_synced_theme_records(response.get("themes").unwrap_or(&Value::Null)))
    }

    pub async fn list_remote_themes(
        &self,
        cursor: Option<&str>,
        limit: Option<u32>,
    ) -> Result<ThemeListPage, SyncClientError> {
        let response = self
            .request_json(
                "/themes/list",
                reqwest::Method::POST,
                Some(json!({ "cursor": cursor, "limit": limit.unwrap_or(500) })),
            )
            .await?;
        let cursor =
            response.get("cursor").and_then(Value::as_str).filter(|cursor| !cursor.is_empty()).map(str::to_owned);
        Ok(ThemeListPage { themes: parse_synced_theme_records(response.get("themes").unwrap_or(&Value::Null)), cursor })
    }
}
