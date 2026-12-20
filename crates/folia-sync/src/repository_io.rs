use serde_json::Value;
use std::collections::HashMap;

use crate::repository::{
    ThemeSyncPlanInput, ThemeSyncPlanOutput, ThemeSyncWatermark, are_theme_buckets_equal,
    get_local_theme_registry_signature, is_remote_newer, is_theme_watermark_fresh, plan_missing_local_theme_sync,
};
use crate::{
    SyncClient, SyncClientError, SyncLibraryExportBundle, SyncProviderConfig, SyncRemoteState, SyncThemeBucketSummary,
    SyncedSettingsRecord, SyncedThemeRecord, SyncedThemeSource, ThemeBucketInput, ThemeSyncRegistryRecord,
    build_theme_bucket_summaries, build_theme_sync_record_for_song, create_legacy_netease_theme_sync_record,
    create_song_sync_fingerprint, create_song_sync_fingerprint_candidates, get_theme_cache_key_from_fingerprint,
    playback_song_key, sanitize_dual_theme,
};

#[derive(Debug, thiserror::Error)]
pub enum SyncRepositoryError {
    #[error(transparent)]
    Client(#[from] SyncClientError),
    #[error("Invalid sync state response")]
    InvalidRemoteState,
    #[error("Invalid theme manifest response")]
    InvalidThemeManifest,
    #[error("Invalid Folia sync export")]
    InvalidSyncExport,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SyncCacheEntry {
    pub key: String,
    pub timestamp_ms: f64,
}

/// Host storage hooks replacing upstream IndexedDB/localStorage. They are synchronous because the
/// native stores are local; network operations remain async on `SyncClient`.
pub trait SyncRepositoryHost {
    fn read_watermark(&mut self) -> Option<ThemeSyncWatermark>;
    fn write_watermark(&mut self, watermark: &ThemeSyncWatermark);
    fn cache_entries_by_prefix(&mut self, prefix: &str) -> Vec<SyncCacheEntry>;
    fn get_cache(&mut self, key: &str) -> Option<Value>;
    fn save_cache(&mut self, key: &str, value: Value);
    fn registry_records(&mut self) -> Vec<ThemeSyncRegistryRecord>;
    fn upsert_registry_records(&mut self, records: &[ThemeSyncRegistryRecord]);
    fn set_sync_success(&mut self, updated_at: &str);
}

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn client(config: &SyncProviderConfig) -> SyncClient {
    SyncClient::new(config.clone())
}

fn theme_value(theme: &crate::SyncDualTheme) -> Value {
    serde_json::to_value(theme).unwrap_or(Value::Null)
}

fn save_remote_theme_to_local_cache<H: SyncRepositoryHost + ?Sized>(
    host: &mut H,
    record: &SyncedThemeRecord,
    preferred_cache_key: Option<&str>,
    skip_registry_update: bool,
) -> ThemeSyncRegistryRecord {
    let cache_key = preferred_cache_key
        .map(str::to_owned)
        .unwrap_or_else(|| get_theme_cache_key_from_fingerprint(&record.fingerprint));
    let sanitized = sanitize_dual_theme(&theme_value(&record.theme));
    host.save_cache(&cache_key, serde_json::to_value(&sanitized).unwrap_or(Value::Null));
    let registry_record = ThemeSyncRegistryRecord {
        fingerprint: record.fingerprint.clone(),
        cache_key,
        updated_at: record.updated_at.clone(),
        source: record.source,
    };
    if !skip_registry_update {
        host.upsert_registry_records(std::slice::from_ref(&registry_record));
    }
    registry_record
}

pub async fn fetch_remote_sync_state(config: &SyncProviderConfig) -> Result<SyncRemoteState, SyncRepositoryError> {
    client(config).get_remote_state().await?.ok_or(SyncRepositoryError::InvalidRemoteState)
}

pub async fn fetch_remote_settings_if_newer(
    config: &SyncProviderConfig,
    local_updated_at: Option<&str>,
    remote_state: Option<&SyncRemoteState>,
) -> Result<Option<SyncedSettingsRecord>, SyncRepositoryError> {
    if let Some(state) = remote_state {
        if !is_remote_newer(state.settings_updated_at.as_deref(), local_updated_at) {
            return Ok(None);
        }
    }
    let remote_settings = client(config).get_remote_settings().await?;
    Ok(remote_settings.filter(|record| is_remote_newer(Some(&record.updated_at), local_updated_at)))
}

pub async fn push_remote_settings<H: SyncRepositoryHost + ?Sized>(
    config: &SyncProviderConfig,
    record: &SyncedSettingsRecord,
    host: &mut H,
) -> Result<(), SyncRepositoryError> {
    client(config).put_remote_settings(record).await?;
    host.set_sync_success(&now_iso());
    Ok(())
}

pub async fn get_synced_theme_for_song<H: SyncRepositoryHost + ?Sized>(
    config: &SyncProviderConfig,
    host: &mut H,
    song: Option<&Value>,
) -> Result<Option<crate::SyncDualTheme>, SyncRepositoryError> {
    let fingerprints = create_song_sync_fingerprint_candidates(song);
    if fingerprints.is_empty() {
        return Ok(None);
    }
    let records = client(config).get_remote_themes(&fingerprints).await?;
    let matched =
        fingerprints.iter().find_map(|fingerprint| records.iter().find(|record| &record.fingerprint == fingerprint));
    let Some(matched) = matched else { return Ok(None) };
    let theme = sanitize_dual_theme(&theme_value(&matched.theme));
    if let Some(song) = song.filter(|song| song.get("id").is_some_and(|value| !value.is_null())) {
        host.save_cache(
            &format!("dual_theme_{}", playback_song_key(song)),
            serde_json::to_value(&theme).unwrap_or(Value::Null),
        );
    }
    save_remote_theme_to_local_cache(host, matched, None, false);
    Ok(Some(theme))
}

pub async fn save_synced_theme_for_song<H: SyncRepositoryHost + ?Sized>(
    config: Option<&SyncProviderConfig>,
    host: &mut H,
    song: Option<&Value>,
    theme: &Value,
    source: SyncedThemeSource,
) -> Result<bool, SyncRepositoryError> {
    let fingerprint = create_song_sync_fingerprint(song);
    let updated_at = now_iso();
    if fingerprint.is_some() {
        if let Some(record) = build_theme_sync_record_for_song(song, source, &updated_at) {
            host.upsert_registry_records(&[record]);
        }
    }
    let (Some(config), Some(fingerprint)) = (config, fingerprint) else { return Ok(false) };
    let record =
        SyncedThemeRecord { fingerprint, theme: sanitize_dual_theme(theme), source, updated_at: updated_at.clone() };
    client(config).put_remote_themes(&[record]).await?;
    host.set_sync_success(&updated_at);
    Ok(true)
}

pub fn hydrate_legacy_netease_theme_sync_records<H: SyncRepositoryHost + ?Sized>(host: &mut H) {
    let entries = host.cache_entries_by_prefix("dual_theme_");
    let registry = host.registry_records();
    for entry in entries {
        if let Some(record) = create_legacy_netease_theme_sync_record(&entry.key, entry.timestamp_ms) {
            if !registry.iter().any(|existing| existing.fingerprint == record.fingerprint) {
                host.upsert_registry_records(&[record]);
            }
        }
    }
}

async fn get_remote_themes_for_buckets(
    config: &SyncProviderConfig,
    bucket_ids: &[u32],
) -> Result<Vec<SyncedThemeRecord>, SyncRepositoryError> {
    let client = client(config);
    let mut records = Vec::new();
    for chunk in bucket_ids.chunks(32) {
        records.extend(client.get_remote_themes_by_buckets(chunk).await?);
    }
    Ok(records)
}

fn collect_cache_themes<H: SyncRepositoryHost + ?Sized>(
    host: &mut H,
    records: &[ThemeSyncRegistryRecord],
) -> HashMap<String, Value> {
    records
        .iter()
        .filter_map(|record| host.get_cache(&record.cache_key).map(|theme| (record.cache_key.clone(), theme)))
        .collect()
}

/// Execute `pushMissingLocalThemesToRemote` around the fixture-verified pure decision core.
pub async fn push_missing_local_themes_to_remote<H: SyncRepositoryHost + ?Sized>(
    config: &SyncProviderConfig,
    host: &mut H,
    remote_state: Option<SyncRemoteState>,
) -> Result<ThemeSyncPlanOutput, SyncRepositoryError> {
    let state = match remote_state {
        Some(state) => state,
        None => fetch_remote_sync_state(config).await?,
    };
    hydrate_legacy_netease_theme_sync_records(host);
    let local_records = host.registry_records();
    let local_registry_signature = get_local_theme_registry_signature(&local_records);
    if is_theme_watermark_fresh(
        host.read_watermark().as_ref(),
        state.themes_updated_at.as_deref(),
        i64::from(state.theme_count),
        &local_registry_signature,
    ) {
        return Ok(plan_missing_local_theme_sync(&ThemeSyncPlanInput {
            configured: true,
            remote_themes_updated_at: state.themes_updated_at.clone(),
            remote_theme_count: i64::from(state.theme_count),
            watermark: host.read_watermark(),
            local_records,
            remote_buckets: Vec::new(),
            remote_records: Vec::new(),
            cache_themes: HashMap::new(),
        }));
    }

    let manifest =
        client(config).get_remote_theme_manifest().await?.ok_or(SyncRepositoryError::InvalidThemeManifest)?;
    let local_inputs = local_records
        .iter()
        .map(|record| ThemeBucketInput {
            fingerprint: record.fingerprint.clone(),
            updated_at: record.updated_at.clone(),
        })
        .collect::<Vec<_>>();
    let local_buckets = build_theme_bucket_summaries(&local_inputs);
    let remote_bucket_map =
        manifest.buckets.iter().map(|bucket| (bucket.bucket_id, bucket.clone())).collect::<HashMap<_, _>>();
    let diff_bucket_ids = local_buckets
        .iter()
        .filter(|bucket| {
            let empty = SyncThemeBucketSummary {
                bucket_id: bucket.bucket_id,
                count: 0,
                hash: "0".to_owned(),
                updated_at: None,
            };
            !are_theme_buckets_equal(bucket, remote_bucket_map.get(&bucket.bucket_id).unwrap_or(&empty))
        })
        .map(|bucket| bucket.bucket_id)
        .collect::<Vec<_>>();
    let remote_records = if diff_bucket_ids.is_empty() {
        Vec::new()
    } else {
        get_remote_themes_for_buckets(config, &diff_bucket_ids).await?
    };
    let cache_themes = collect_cache_themes(host, &local_records);
    let output = plan_missing_local_theme_sync(&ThemeSyncPlanInput {
        configured: true,
        remote_themes_updated_at: state.themes_updated_at.clone(),
        remote_theme_count: i64::from(state.theme_count),
        watermark: host.read_watermark(),
        local_records,
        remote_buckets: manifest.buckets,
        remote_records,
        cache_themes,
    });

    for (cache_key, theme, _) in &output.downloads {
        host.save_cache(cache_key, serde_json::to_value(theme).unwrap_or(Value::Null));
    }
    if !output.registry_upserts.is_empty() {
        host.upsert_registry_records(&output.registry_upserts);
    }
    let client = client(config);
    for batch in &output.upload_batches {
        client.put_remote_themes(batch).await?;
    }
    if let Some(watermark) = &output.watermark_write {
        host.write_watermark(watermark);
    }
    if output.uploaded_count > 0 {
        host.set_sync_success(&now_iso());
    }
    Ok(output)
}

pub async fn list_all_remote_theme_records(
    config: &SyncProviderConfig,
) -> Result<Vec<SyncedThemeRecord>, SyncRepositoryError> {
    let client = client(config);
    let mut themes = Vec::new();
    let mut cursor = None;
    loop {
        let page = client.list_remote_themes(cursor.as_deref(), Some(500)).await?;
        themes.extend(page.themes);
        cursor = page.cursor;
        if cursor.is_none() {
            break;
        }
    }
    Ok(themes)
}

pub fn merge_local_themes_into_records<H: SyncRepositoryHost + ?Sized>(
    host: &mut H,
    remote_themes: &[SyncedThemeRecord],
) -> Vec<SyncedThemeRecord> {
    hydrate_legacy_netease_theme_sync_records(host);
    let remote_map =
        remote_themes.iter().map(|record| (record.fingerprint.clone(), record.clone())).collect::<HashMap<_, _>>();
    let local_records = host.registry_records();
    let cache_themes = collect_cache_themes(host, &local_records);
    let mut record_map = remote_map;
    for record in &local_records {
        let remote_record = record_map.get(&record.fingerprint).cloned();
        if let Some(remote_record) = &remote_record {
            if !is_remote_newer(Some(&record.updated_at), Some(&remote_record.updated_at)) {
                continue;
            }
        }
        let Some(theme) = cache_themes.get(&record.cache_key) else { continue };
        if let Some(remote_record) = &remote_record {
            if crate::are_dual_themes_equal(theme, &theme_value(&remote_record.theme)) {
                host.upsert_registry_records(&[ThemeSyncRegistryRecord {
                    updated_at: remote_record.updated_at.clone(),
                    source: remote_record.source,
                    ..record.clone()
                }]);
                continue;
            }
        }
        record_map.insert(
            record.fingerprint.clone(),
            SyncedThemeRecord {
                fingerprint: record.fingerprint.clone(),
                theme: sanitize_dual_theme(theme),
                source: record.source,
                updated_at: record.updated_at.clone(),
            },
        );
    }
    let mut records = record_map.into_values().collect::<Vec<_>>();
    records.sort_by(|left, right| left.fingerprint.encode_utf16().cmp(right.fingerprint.encode_utf16()));
    records
}

pub fn save_sync_library_bundle_to_local_cache<H: SyncRepositoryHost + ?Sized>(
    host: &mut H,
    bundle: &SyncLibraryExportBundle,
) {
    let records = bundle
        .themes
        .iter()
        .map(|record| save_remote_theme_to_local_cache(host, record, None, true))
        .collect::<Vec<_>>();
    if !records.is_empty() {
        host.upsert_registry_records(&records);
    }
}

pub async fn push_sync_library_bundle_to_remote<H: SyncRepositoryHost + ?Sized>(
    config: &SyncProviderConfig,
    host: &mut H,
    bundle: &SyncLibraryExportBundle,
) -> Result<bool, SyncRepositoryError> {
    let client = client(config);
    if let Some(settings) = &bundle.settings {
        client.put_remote_settings(settings).await?;
    }
    for chunk in bundle.themes.chunks(100) {
        client.put_remote_themes(chunk).await?;
    }
    host.set_sync_success(&now_iso());
    Ok(true)
}
